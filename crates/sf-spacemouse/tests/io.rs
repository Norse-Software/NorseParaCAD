#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The machine's side with pretend hardware: a sysfs tree with a puck in it, a named pipe that
//! stands for its `/dev/hidraw`, a daemon that is a socket in a temporary folder, and the service
//! reading all of it.

use std::io::Write;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::Command;

use sf_spacemouse::io::{HidDevice, enumerate, find_devices};
use sf_spacemouse::poll::Event;
use sf_spacemouse::service::SpaceMouse;
use sf_spacemouse::settings::Settings;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-sm-io-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn record(kind: i32, v: [i32; 6]) -> Vec<u8> {
    let mut r = vec![kind];
    r.extend(v);
    r.push(16);
    r.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

#[test]
fn the_system_list_of_hid_interfaces_is_read_from_sysfs() {
    let sys = scratch("sysfs");
    for (name, id, product, iface) in [
        (
            "hidraw3",
            "0003:0000256F:0000C62E",
            "3Dconnexion SpaceMouse Wireless",
            Some("00"),
        ),
        (
            "hidraw4",
            "0003:0000256F:0000C62E",
            "3Dconnexion SpaceMouse Wireless",
            Some("01"),
        ),
        (
            "hidraw5",
            "0003:0000046D:0000C52B",
            "Logitech USB Receiver",
            None,
        ),
        (
            "hidraw6",
            "0003:0000256F:0000C635",
            "3Dconnexion CadMouse Pro",
            None,
        ),
    ] {
        let dev = sys.join(name).join("device");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::write(
            dev.join("uevent"),
            format!("DRIVER=hid\nHID_ID={id}\nHID_NAME={product}\n"),
        )
        .unwrap();
        if let Some(i) = iface {
            std::fs::write(sys.join(name).join("bInterfaceNumber"), format!("{i}\n")).unwrap();
        }
    }
    std::fs::create_dir_all(sys.join("other")).unwrap();
    let all = enumerate(&sys);
    assert_eq!(all.len(), 4);
    assert_eq!(all[0].path, PathBuf::from("/dev/hidraw3"));
    assert_eq!((all[0].vendor_id, all[0].product_id), (0x256F, 0xC62E));
    assert_eq!(all[0].product, "3Dconnexion SpaceMouse Wireless");
    assert_eq!(all[1].interface, Some(1));
    assert_eq!(all[2].interface, None);
    // the real machine's own list must at least be readable
    let _ = find_devices();
}

#[test]
fn a_raw_interface_is_read_one_report_at_a_time_without_waiting() {
    let dir = scratch("hidraw");
    let pipe = dir.join("hidraw9");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    // a writer first, so that opening for reading does not wait and the pipe does not end
    let mut writer = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&pipe)
        .unwrap();
    let mut dev = HidDevice::open(&pipe).unwrap();
    assert_eq!(dev.read().unwrap(), None, "nothing yet: no waiting");
    writer.write_all(&[1, 0x64, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(dev.read().unwrap(), Some(vec![1, 0x64, 0, 0, 0, 0, 0]));
    assert_eq!(dev.read().unwrap(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_daemon_that_speaks_moves_the_service_and_one_that_goes_away_ends_it() {
    let dir = scratch("daemon");
    let path = dir.join("spnav.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let mut m = SpaceMouse::new(None);
    m.set_spnav_paths(vec![path.to_string_lossy().into_owned()]);
    assert!(!m.is_connected());
    assert!(m.rescan(), "newly connected");
    assert!(m.summary().contains("spacenavd"), "{}", m.summary());
    let (mut peer, _) = listener.accept().unwrap();
    let settings = Settings::default();
    // nothing said: nothing moves
    assert!(m.poll(&settings).moved.is_none());
    // a push to the right, a button, and a record that is no business of ours
    let mut bytes = record(0, [350, 0, 0, 0, 0, 0]);
    bytes.extend(record(1, [5, 0, 0, 0, 0, 0]));
    bytes.extend(record(2, [5, 0, 0, 0, 0, 0]));
    bytes.extend(record(7, [1, 2, 3, 4, 5, 6]));
    peer.write_all(&bytes).unwrap();
    peer.flush().unwrap();
    let mut got = None;
    let mut events = Vec::new();
    for _ in 0..200 {
        let out = m.poll(&settings);
        events.extend(out.events);
        if out.moved.is_some() {
            got = out.moved;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let moved = got.expect("the push arrived");
    // the daemon's x is the puck's slide to the right: full deflection, past the dead zone and
    // through the curve, is 1
    assert!((moved[0] - 1.0).abs() < 1e-12, "{moved:?}");
    assert!(moved[1..].iter().all(|v| *v == 0.0));
    assert!(events.contains(&Event::Button(5)));
    assert!(m.traffic().contains("via spacenavd"), "{}", m.traffic());
    // the daemon goes away: the service is not connected any more
    drop(peer);
    for _ in 0..200 {
        m.poll(&settings);
        if !m.is_connected() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!m.is_connected());
    assert_eq!(m.traffic(), "Nothing open.");
    let _ = std::fs::remove_dir_all(dir);
}
