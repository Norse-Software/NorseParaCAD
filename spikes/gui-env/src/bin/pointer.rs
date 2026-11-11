//! A virtual pointer for a wlroots compositor (`zwlr_virtual_pointer_v1`), so that a test can give
//! a window real pointer events from the compositor, not events made up inside the program.
//!
//! ```text
//! pointer <width> <height> <command>...        positions are in pixels of an output of that size
//!   move X Y                       the pointer goes there
//!   click X Y [left|right|middle]  press and release there
//!   down X Y [button] / up X Y [button]
//!   drag X1 Y1 X2 Y2 [button]      press, move in small steps, release
//!   scroll X Y N                   N wheel notches (negative: the other way)
//!   sleep MS
//! ```

use std::time::{Duration, Instant};

use wayland_client::protocol::{wl_pointer, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

#[derive(Default)]
struct State {
    seat: Option<wl_seat::WlSeat>,
    manager: Option<ZwlrVirtualPointerManagerV1>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(state: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = event {
            match interface.as_str() {
                "wl_seat" if state.seat.is_none() => state.seat = Some(registry.bind(name, version.min(5), qh, ())),
                "zwlr_virtual_pointer_manager_v1" => state.manager = Some(registry.bind(name, version.min(2), qh, ())),
                _ => {}
            }
        }
    }
}
impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZwlrVirtualPointerManagerV1, ()> for State {
    fn event(_: &mut Self, _: &ZwlrVirtualPointerManagerV1, _: <ZwlrVirtualPointerManagerV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZwlrVirtualPointerV1, ()> for State {
    fn event(_: &mut Self, _: &ZwlrVirtualPointerV1, _: <ZwlrVirtualPointerV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

fn button(name: Option<&String>) -> u32 {
    match name.map(String::as_str) {
        Some("right") => BTN_RIGHT,
        Some("middle") => BTN_MIDDLE,
        _ => BTN_LEFT,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("pointer <width> <height> <command>...");
        std::process::exit(64);
    }
    let (w, h): (u32, u32) = (args[0].parse().expect("width"), args[1].parse().expect("height"));
    let conn = Connection::connect_to_env().expect("no Wayland compositor");
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    let mut state = State::default();
    conn.display().get_registry(&qh, ());
    queue.roundtrip(&mut state).expect("roundtrip");
    let manager = state.manager.clone().expect("the compositor has no zwlr_virtual_pointer_manager_v1");
    let ptr = manager.create_virtual_pointer(state.seat.as_ref(), &qh, ());
    let t0 = Instant::now();
    let now = || t0.elapsed().as_millis() as u32;
    let at = |x: f64, y: f64, ptr: &ZwlrVirtualPointerV1| {
        ptr.motion_absolute(now(), x as u32, y as u32, w, h);
        ptr.frame();
    };
    let num = |i: usize| -> f64 { args[i].parse().expect("number") };
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "move" => {
                at(num(i + 1), num(i + 2), &ptr);
                i += 3;
            }
            "click" | "down" | "up" => {
                let cmd = args[i].clone();
                at(num(i + 1), num(i + 2), &ptr);
                let b = button(args.get(i + 3).filter(|a| ["left", "right", "middle"].contains(&a.as_str())));
                let used = if args.get(i + 3).is_some_and(|a| ["left", "right", "middle"].contains(&a.as_str())) { 4 } else { 3 };
                queue.roundtrip(&mut state).ok();
                std::thread::sleep(Duration::from_millis(60));
                if cmd != "up" {
                    ptr.button(now(), b, wl_pointer::ButtonState::Pressed);
                    ptr.frame();
                }
                if cmd == "click" {
                    queue.roundtrip(&mut state).ok();
                    std::thread::sleep(Duration::from_millis(60));
                }
                if cmd != "down" {
                    ptr.button(now(), b, wl_pointer::ButtonState::Released);
                    ptr.frame();
                }
                i += used;
            }
            "drag" => {
                let (x1, y1, x2, y2) = (num(i + 1), num(i + 2), num(i + 3), num(i + 4));
                let named = args.get(i + 5).is_some_and(|a| ["left", "right", "middle"].contains(&a.as_str()));
                let b = button(if named { args.get(i + 5) } else { None });
                at(x1, y1, &ptr);
                queue.roundtrip(&mut state).ok();
                std::thread::sleep(Duration::from_millis(80));
                ptr.button(now(), b, wl_pointer::ButtonState::Pressed);
                ptr.frame();
                for k in 1..=12 {
                    std::thread::sleep(Duration::from_millis(40));
                    let t = f64::from(k) / 12.0;
                    at(x1 + (x2 - x1) * t, y1 + (y2 - y1) * t, &ptr);
                    queue.roundtrip(&mut state).ok();
                }
                std::thread::sleep(Duration::from_millis(80));
                ptr.button(now(), b, wl_pointer::ButtonState::Released);
                ptr.frame();
                i += if named { 6 } else { 5 };
            }
            "scroll" => {
                at(num(i + 1), num(i + 2), &ptr);
                queue.roundtrip(&mut state).ok();
                std::thread::sleep(Duration::from_millis(60));
                let n = num(i + 3) as i32;
                for _ in 0..n.abs() {
                    ptr.axis_discrete(now(), wl_pointer::Axis::VerticalScroll, f64::from(n.signum() * 15), n.signum());
                    ptr.frame();
                    queue.roundtrip(&mut state).ok();
                    std::thread::sleep(Duration::from_millis(40));
                }
                i += 4;
            }
            "sleep" => {
                std::thread::sleep(Duration::from_millis(num(i + 1) as u64));
                i += 2;
            }
            other => {
                eprintln!("unknown command {other}");
                std::process::exit(64);
            }
        }
        queue.roundtrip(&mut state).ok();
    }
    queue.roundtrip(&mut state).ok();
    ptr.destroy();
    queue.roundtrip(&mut state).ok();
}
