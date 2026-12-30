//! The way in for an agent to a program that is already running: a Unix socket in a folder only
//! its owner can enter, with a key in a file only its owner can read.
//!
//! `serve_local` is called by the program that holds the session (the window). It makes the
//! folder, the key and the socket, and serves MCP to whoever connects and says the key. The
//! agent's side is `sf-mcp --attach`, which [`attach`] implements: it connects, says the key and
//! then passes bytes between its own standard input and output and the socket, so any MCP client
//! that can start a program can use it.

use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rmcp::ServiceExt;
use sf_core::host::SessionHost;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::Notify;

use crate::ForgeServer;
use crate::gate::Gate;

pub const SOCKET_NAME: &str = "session.sock";
/// Written after the key by a client that wants every command listed as a tool.
const ALL_TOOLS: &str = " all-tools";
pub const KEY_NAME: &str = "session.key";

/// Where a running program keeps its socket and key unless told otherwise: a folder named for the
/// program in the user's runtime folder (or, without one, in the cache folder).
pub fn default_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("SF_RUN_DIR") {
        return PathBuf::from(d);
    }
    if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR") {
        return Path::new(&d).join(sf_core::names::BINARY);
    }
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
    home.join(".cache").join(sf_core::names::BINARY)
}

/// A socket's path is limited to 107 bytes on Linux: say so in words.
fn check_length(socket: &Path) -> io::Result<()> {
    let n = socket.as_os_str().len();
    if n > 100 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "the socket's path is {n} bytes and a socket's path can be at most 107: use a shorter folder (set SF_RUN_DIR): {}",
                socket.display()
            ),
        ));
    }
    Ok(())
}

/// A random key as text: 32 bytes from the system's source of them.
fn new_key() -> io::Result<String> {
    use std::io::Read;
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Equal without stopping at the first difference.
fn same_key(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

pub struct LocalServer {
    pub dir: PathBuf,
    pub socket: PathBuf,
    pub key_file: PathBuf,
    runtime: Option<tokio::runtime::Runtime>,
    stop: Arc<Notify>,
}

impl LocalServer {
    /// Stop listening and cut every connection.
    pub fn shutdown(&mut self) {
        self.stop.notify_waiters();
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_timeout(std::time::Duration::from_secs(2));
        }
        let _ = std::fs::remove_file(&self.socket);
        let _ = std::fs::remove_file(&self.key_file);
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Make the folder for the socket and the key (mode 0700, also when it already existed), or say in
/// words why it cannot be used (a path too long for a socket, a folder that cannot be made). The
/// program checks this before it starts, so a bad `--run-dir` is an error message, not a crash.
pub fn prepare_dir(dir: &Path) -> io::Result<()> {
    check_length(&dir.join(SOCKET_NAME))?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| io::Error::new(e.kind(), format!("cannot make {}: {e}", dir.display())))?;
    // a folder that already existed may have been made with other modes
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

/// Start serving. The folder is made with mode 0700, the key file 0600 and the socket 0600; a
/// socket or key left by an earlier run is replaced.
pub fn serve_local(host: Arc<SessionHost>, gate: Gate, dir: &Path) -> io::Result<LocalServer> {
    prepare_dir(dir)?;
    let socket = dir.join(SOCKET_NAME);
    let key_file = dir.join(KEY_NAME);
    let _ = std::fs::remove_file(&socket);
    let _ = std::fs::remove_file(&key_file);
    let key = new_key()?;
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&key_file)?;
        f.write_all(key.as_bytes())?;
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("mcp-local")
        .enable_all()
        .build()?;
    let listener = {
        let _guard = runtime.enter();
        let l = UnixListener::bind(&socket)?;
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
        l
    };
    let stop = Arc::new(Notify::new());
    let accept_stop = Arc::clone(&stop);
    runtime.spawn(async move {
        loop {
            tokio::select! {
                _ = accept_stop.notified() => break,
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else { continue };
                    let (host, gate, key) = (Arc::clone(&host), gate.clone(), key.clone());
                    let stop = Arc::clone(&accept_stop);
                    tokio::spawn(async move {
                        let _ = serve_one(stream, host, gate, &key, stop).await;
                    });
                }
            }
        }
    });
    Ok(LocalServer {
        dir: dir.to_owned(),
        socket,
        key_file,
        runtime: Some(runtime),
        stop,
    })
}

async fn serve_one(
    stream: UnixStream,
    host: Arc<SessionHost>,
    gate: Gate,
    key: &str,
    stop: Arc<Notify>,
) -> io::Result<()> {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    // the first line must be the key, within a few seconds
    let mut line = String::new();
    let first =
        tokio::time::timeout(std::time::Duration::from_secs(5), read.read_line(&mut line)).await;
    let Ok(Ok(n)) = first else { return Ok(()) };
    let said = line.trim_end().strip_prefix("KEY ").unwrap_or("");
    // after the key the client may ask for every command as a tool
    let (said, all_tools) = match said.strip_suffix(ALL_TOOLS) {
        Some(key) => (key, true),
        None => (said, false),
    };
    if n == 0 || !same_key(said, key) {
        let _ = write.write_all(b"DENIED\n").await;
        return Ok(());
    }
    write.write_all(b"OK\n").await?;
    let cut = Arc::new(Notify::new());
    let id = {
        let cut = Arc::clone(&cut);
        gate.register(move || cut.notify_one())
    };
    let who = format!("agent#{id}");
    let server = ForgeServer::shared(host, gate.clone(), &who).with_all_tools(all_tools);
    let running = server
        .serve((read, write))
        .await
        .map_err(|e| io::Error::other(e.to_string()))?;
    let cancel = running.cancellation_token();
    tokio::select! {
        _ = running.waiting() => {}
        () = cut.notified() => cancel.cancel(),
        () = stop.notified() => cancel.cancel(),
    }
    gate.unregister(id);
    Ok(())
}

/// [`attach`] for a caller with no async runtime of its own (the window program's `--mcp-stdio`).
pub fn attach_blocking(dir: &Path) -> Result<(), String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?
        .block_on(attach(dir))
}

/// The agent's side: connect to a running program and pass bytes between this program's standard
/// input and output and it. Returns when either side closes. An error says what to do.
///
/// The short tool list, unless the environment variable `NORSE_PARACAD_MCP_ALL_TOOLS` is `1`.
pub async fn attach(dir: &Path) -> Result<(), String> {
    let all = std::env::var("NORSE_PARACAD_MCP_ALL_TOOLS").is_ok_and(|v| v == "1");
    attach_with(dir, all).await
}

/// As [`attach`], saying whether every command is to be listed as a tool.
pub async fn attach_with(dir: &Path, all_tools: bool) -> Result<(), String> {
    let socket = dir.join(SOCKET_NAME);
    check_length(&socket).map_err(|e| e.to_string())?;
    let key = std::fs::read_to_string(dir.join(KEY_NAME)).map_err(|_| {
        format!(
            "no running Norse ParaCAD found in {} (there is no key there). Start the program first.",
            dir.display()
        )
    })?;
    let stream = UnixStream::connect(&socket).await.map_err(|e| {
        format!(
            "could not connect to {}: {e}. Start the program, or start it again.",
            socket.display()
        )
    })?;
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    write
        .write_all(
            format!(
                "KEY {}{}\n",
                key.trim(),
                if all_tools { ALL_TOOLS } else { "" }
            )
            .as_bytes(),
        )
        .await
        .map_err(|e| e.to_string())?;
    let mut answer = String::new();
    read.read_line(&mut answer)
        .await
        .map_err(|e| e.to_string())?;
    if answer.trim_end() != "OK" {
        return Err("the running program did not accept the key. It may have been restarted: start this again.".into());
    }
    let mut stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let up = tokio::io::copy(&mut stdin, &mut write);
    let down = tokio::io::copy(&mut read, &mut stdout);
    tokio::select! {
        r = up => { r.map_err(|e| e.to_string())?; }
        r = down => { r.map_err(|e| e.to_string())?; }
    }
    Ok(())
}
