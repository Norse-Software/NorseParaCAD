#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Letting go of the bridge ends its thread before the drop returns: a program that leaves while a
//! thread still holds the session can hang in the destructors of the geometry library (seen as a
//! test program that printed its result and never exited, one run in three). The session's own
//! thread is not counted: threads the geometry library starts inherit its name. This file has one
//! test so that the threads it counts are its own.

use std::sync::Arc;

use serde_json::json;
use sf_bridge::Bridge;
use sf_mcp::start_session;

/// How many threads of this process have this name.
fn threads_named(name: &str) -> usize {
    std::fs::read_dir("/proc/self/task")
        .unwrap()
        .filter_map(|t| std::fs::read_to_string(t.unwrap().path().join("comm")).ok())
        .filter(|c| c.trim() == name)
        .count()
}

/// Wait until exactly `n` threads have this name. A thread that was joined can still be listed
/// for a moment while the kernel finishes it, and on a busy machine (other builds, games) that
/// moment grows, so this waits for the real condition rather than looking once.
fn wait_for_threads(name: &str, n: usize, what: &str) {
    let begun = std::time::Instant::now();
    let limit = std::time::Duration::from_secs(30);
    while threads_named(name) != n {
        assert!(
            begun.elapsed() < limit,
            "{what}: {} thread(s) named {name:?} after {:?}, wanted {n}",
            threads_named(name),
            limit
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn dropping_the_bridge_and_the_session_ends_their_threads_even_in_the_middle_of_work() {
    for round in 0..6 {
        let project =
            std::env::temp_dir().join(format!("sf-bridge-shutdown-{}-{round}", std::process::id()));
        std::fs::create_dir_all(&project).unwrap();
        let host = Arc::new(start_session(Some(project)));
        let bridge = Bridge::start(Arc::clone(&host), || {});
        // the thread takes its name when it starts, a moment after `start` returns (and the one
        // of the round before may still be on its way out)
        wait_for_threads(
            "bridge",
            1,
            &format!("round {round}: the bridge has started"),
        );
        for (name, args) in [
            ("part.new", json!({})),
            ("feature.add_primitive", json!({"kind": "box"})),
            ("feature.add_primitive", json!({"kind": "sphere", "a": 30})),
        ] {
            assert_eq!(host.call(name, args)["ok"], json!(true));
        }
        // the session is busy for a while, and the bridge has asked it for a scene and waits
        bridge.refresh();
        std::thread::scope(|scope| {
            // (borrowed, not shared: the only other holder of the session is the bridge's thread)
            let busy = &host;
            let sleeper = scope.spawn(move || {
                busy.run(|_, _| std::thread::sleep(std::time::Duration::from_millis(200)));
            });
            std::thread::sleep(std::time::Duration::from_millis(40));
            // let go while the bridge waits for it
            drop(bridge);
            // the bridge's thread has ended when the drop returns: it no longer holds the session
            assert_eq!(
                Arc::strong_count(&host),
                1,
                "round {round}: the bridge's thread still holds the session after the drop"
            );
            sleeper.join().unwrap();
        });
        wait_for_threads(
            "bridge",
            0,
            &format!("round {round}: the bridge's thread is gone"),
        );
        drop(host);
    }
}
