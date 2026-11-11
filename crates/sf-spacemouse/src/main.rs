//! `sf-spacemouse`: the tools round the SpaceMouse support.
//!
//! ```text
//! sf-spacemouse calibrate [--show | --reset | --dry-run]   measure how this puck reports its axes
//! sf-spacemouse probe [seconds]                            show what the device is sending, if anything
//! ```

use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

use sf_spacemouse::axes::AxisMap;
use sf_spacemouse::calibrate::{self, Device, HOLD_MS};
use sf_spacemouse::config;
use sf_spacemouse::io::{describe, find_devices};
use sf_spacemouse::poll::{Backend, Event};
use sf_spacemouse::service::SpaceMouse;
use sf_spacemouse::settings::Settings;

/// The real puck for the calibration.
struct Live {
    mouse: SpaceMouse,
}

impl Device for Live {
    fn start(&mut self) -> bool {
        self.mouse.rescan();
        self.mouse.is_connected()
    }

    fn summary(&self) -> String {
        self.mouse.summary()
    }

    fn record_gesture(&mut self, index: usize, text: &str) -> Vec<(Backend, [f64; 6])> {
        print!(
            "\n{}/6  Next: {text}.\n      Press Enter, then do it for 3 seconds... ",
            index + 1
        );
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let _ = std::io::stdin().lock().read_line(&mut line);
        let settings = Settings::default();
        let mut frames = Vec::new();
        let end = Instant::now() + Duration::from_millis(HOLD_MS);
        while Instant::now() < end {
            for e in self.mouse.poll(&settings).events {
                if let Event::Raw(b, r) = e {
                    frames.push((b, r));
                }
            }
            std::thread::sleep(Duration::from_millis(sf_spacemouse::POLL_MS));
        }
        frames
    }

    fn profile_file(&self) -> std::path::PathBuf {
        config::profile_file()
    }

    fn set_profile(&mut self, backend: Backend, map: AxisMap) -> bool {
        self.mouse.set_profile(backend, map)
    }
}

fn probe(seconds: f64) -> i32 {
    println!("== devices the system lists ==");
    let found = find_devices();
    if found.is_empty() {
        println!("  no 3Dconnexion or Logitech multi-axis interface under /sys/class/hidraw");
    }
    for e in &found {
        println!(
            "  {}  {:04x}:{:04x}  {}",
            e.path.display(),
            e.vendor_id,
            e.product_id,
            describe(e)
        );
    }
    let mut m = SpaceMouse::new(Some(config::profile_file()));
    m.rescan();
    println!("\n== {} ==", m.summary());
    if !m.is_connected() {
        println!(
            "  nothing could be opened: no device (or one another program holds, or one this user may not read: see the udev rule) and no spacenavd socket"
        );
        return 2;
    }
    println!("  move the puck, {seconds:.0} seconds...");
    let settings = Settings::default();
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    let mut shown = 0;
    while Instant::now() < end {
        let out = m.poll(&settings);
        for e in out.events {
            match e {
                Event::Raw(b, r) if shown < 40 => {
                    shown += 1;
                    let v: Vec<String> = r.iter().map(|x| format!("{x:+7.3}")).collect();
                    println!("    {:<5} {}", b.key(), v.join(" "));
                }
                Event::Button(n) => println!("    button {n}"),
                Event::Raw(..) => {}
            }
        }
        std::thread::sleep(Duration::from_millis(sf_spacemouse::POLL_MS));
    }
    println!("  {}", m.traffic());
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("calibrate") => {
            let mut live = Live {
                mouse: SpaceMouse::new(Some(config::profile_file())),
            };
            calibrate::run(&args[1..], &mut live, &mut std::io::stdout())
        }
        Some("probe") => probe(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20.0)),
        _ => {
            eprintln!(
                "sf-spacemouse calibrate [--show | --reset | --dry-run]\nsf-spacemouse probe [seconds]"
            );
            64
        }
    };
    std::process::exit(code);
}
