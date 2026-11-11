//! Which tablets does the Wayland compositor offer a client? No window is opened.
//!
//! Connects to `$WAYLAND_DISPLAY`, reports whether the compositor advertises the tablet protocol
//! (`zwp_tablet_manager_v2`, stable "tablet-v2"), binds it for the first seat and prints every
//! tablet, tool and pad the compositor announces, with all their description events (name, USB
//! ids, device path, tool type, capabilities such as pressure and tilt, pad buttons, rings, strips
//! and dials, mode groups). It listens for `--listen SECONDS` (default 1) and exits.
//!
//! Tool motion, pressure and tilt only go to a surface that has the tool's focus, and this
//! program has no surface, so it sees the description events only. A tool may be announced only
//! after it has first come into proximity of the tablet; hover the pen once before running it.
//!
//! It also shows the one trap of the protocol in Rust: the seat, pad and pad-group events create
//! new objects, so their `Dispatch` impls must name the child type of each such event
//! (`event_created_child!`), or the client panics when a pad is plugged in.

use std::time::{Duration, Instant};

use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols::wp::tablet::zv2::client::{
    zwp_tablet_manager_v2::ZwpTabletManagerV2,
    zwp_tablet_pad_dial_v2::ZwpTabletPadDialV2,
    zwp_tablet_pad_group_v2::{self, ZwpTabletPadGroupV2},
    zwp_tablet_pad_ring_v2::ZwpTabletPadRingV2,
    zwp_tablet_pad_strip_v2::ZwpTabletPadStripV2,
    zwp_tablet_pad_v2::{self, ZwpTabletPadV2},
    zwp_tablet_seat_v2::{self, ZwpTabletSeatV2},
    zwp_tablet_tool_v2::ZwpTabletToolV2,
    zwp_tablet_v2::ZwpTabletV2,
};

#[derive(Default)]
struct State {
    seat: Option<wl_seat::WlSeat>,
    manager: Option<(ZwpTabletManagerV2, u32)>,
    tablets: usize,
    tools: usize,
    pads: usize,
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_seat" if state.seat.is_none() => {
                    state.seat = Some(registry.bind(name, version.min(5), qh, ()));
                }
                "zwp_tablet_manager_v2" => {
                    println!("compositor advertises zwp_tablet_manager_v2, version {version}");
                    state.manager = Some((registry.bind(name, version.min(2), qh, ()), version));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        println!("seat: {event:?}");
    }
}

impl Dispatch<ZwpTabletManagerV2, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpTabletManagerV2,
        _: <ZwpTabletManagerV2 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpTabletSeatV2, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpTabletSeatV2,
        event: zwp_tablet_seat_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match &event {
            zwp_tablet_seat_v2::Event::TabletAdded { .. } => state.tablets += 1,
            zwp_tablet_seat_v2::Event::ToolAdded { .. } => state.tools += 1,
            zwp_tablet_seat_v2::Event::PadAdded { .. } => state.pads += 1,
            _ => {}
        }
        println!("tablet seat: {event:?}");
    }

    event_created_child!(State, ZwpTabletSeatV2, [
        zwp_tablet_seat_v2::EVT_TABLET_ADDED_OPCODE => (ZwpTabletV2, ()),
        zwp_tablet_seat_v2::EVT_TOOL_ADDED_OPCODE => (ZwpTabletToolV2, ()),
        zwp_tablet_seat_v2::EVT_PAD_ADDED_OPCODE => (ZwpTabletPadV2, ()),
    ]);
}

impl Dispatch<ZwpTabletPadV2, ()> for State {
    fn event(
        _: &mut Self,
        pad: &ZwpTabletPadV2,
        event: zwp_tablet_pad_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        println!("pad {}: {event:?}", pad.id());
    }

    event_created_child!(State, ZwpTabletPadV2, [
        zwp_tablet_pad_v2::EVT_GROUP_OPCODE => (ZwpTabletPadGroupV2, ()),
    ]);
}

impl Dispatch<ZwpTabletPadGroupV2, ()> for State {
    fn event(
        _: &mut Self,
        group: &ZwpTabletPadGroupV2,
        event: zwp_tablet_pad_group_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        println!("pad group {}: {event:?}", group.id());
    }

    event_created_child!(State, ZwpTabletPadGroupV2, [
        zwp_tablet_pad_group_v2::EVT_RING_OPCODE => (ZwpTabletPadRingV2, ()),
        zwp_tablet_pad_group_v2::EVT_STRIP_OPCODE => (ZwpTabletPadStripV2, ()),
        zwp_tablet_pad_group_v2::EVT_DIAL_OPCODE => (ZwpTabletPadDialV2, ()),
    ]);
}

/// The objects without children: print every event.
macro_rules! print_events {
    ($($ty:ty => $what:literal),* $(,)?) => {$(
        impl Dispatch<$ty, ()> for State {
            fn event(_: &mut Self, obj: &$ty, event: <$ty as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                println!("{} {}: {event:?}", $what, obj.id());
            }
        }
    )*};
}

print_events!(
    ZwpTabletV2 => "tablet",
    ZwpTabletToolV2 => "tool",
    ZwpTabletPadRingV2 => "ring",
    ZwpTabletPadStripV2 => "strip",
    ZwpTabletPadDialV2 => "dial",
);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let listen = match args.as_slice() {
        [flag, secs] if flag == "--listen" => secs.parse::<u64>().unwrap_or(1),
        _ => 1,
    };
    let conn = match Connection::connect_to_env() {
        Ok(c) => c,
        Err(e) => {
            println!("no Wayland compositor reachable ({e}); on X11 use `xinput list` instead");
            return;
        }
    };
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    let mut state = State::default();
    conn.display().get_registry(&qh, ());
    if let Err(e) = queue.roundtrip(&mut state) {
        println!("roundtrip failed: {e}");
        return;
    }
    let (Some(seat), Some((manager, _))) = (state.seat.clone(), state.manager.clone()) else {
        println!(
            "no wl_seat or no zwp_tablet_manager_v2: the compositor offers no tablet protocol"
        );
        return;
    };
    manager.get_tablet_seat(&seat, &qh, ());
    let end = Instant::now() + Duration::from_secs(listen);
    while Instant::now() < end {
        if let Err(e) = queue.roundtrip(&mut state) {
            println!("roundtrip failed: {e}");
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!(
        "summary: {} tablet(s), {} tool(s), {} pad(s)",
        state.tablets, state.tools, state.pads
    );
}
