//! Talk to a Wayland compositor about what it offers and, if it is a wlroots one, set the scale
//! of its output (to try fractional scaling on a nested compositor that has no tool for it).
//!
//!     outputctl globals              the protocols the compositor offers
//!     outputctl scale <factor>       set the scale of every output

use std::collections::HashMap;

use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1,
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::ZwlrOutputModeV1,
};

#[derive(Default)]
struct State {
    globals: Vec<(String, u32)>,
    manager: Option<ZwlrOutputManagerV1>,
    serial: u32,
    heads: Vec<ZwlrOutputHeadV1>,
    names: HashMap<u32, String>,
    result: Option<bool>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(state: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = event {
            if interface == "zwlr_output_manager_v1" {
                state.manager = Some(registry.bind::<ZwlrOutputManagerV1, _, _>(name, version.min(4), qh, ()));
            }
            state.globals.push((interface, version));
        }
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for State {
    fn event(state: &mut Self, _: &ZwlrOutputManagerV1, event: zwlr_output_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwlr_output_manager_v1::Event::Head { head } => state.heads.push(head),
            zwlr_output_manager_v1::Event::Done { serial } => state.serial = serial,
            _ => {}
        }
    }
    event_created_child!(State, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for State {
    fn event(state: &mut Self, head: &ZwlrOutputHeadV1, event: zwlr_output_head_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let zwlr_output_head_v1::Event::Name { name } = event {
            state.names.insert(head.id().protocol_id(), name);
        }
    }
    event_created_child!(State, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for State {
    fn event(_: &mut Self, _: &ZwlrOutputModeV1, _: wayland_protocols_wlr::output_management::v1::client::zwlr_output_mode_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrOutputConfigurationV1, ()> for State {
    fn event(state: &mut Self, _: &ZwlrOutputConfigurationV1, event: zwlr_output_configuration_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwlr_output_configuration_v1::Event::Succeeded => state.result = Some(true),
            zwlr_output_configuration_v1::Event::Failed | zwlr_output_configuration_v1::Event::Cancelled => state.result = Some(false),
            _ => {}
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ()> for State {
    fn event(_: &mut Self, _: &ZwlrOutputConfigurationHeadV1, _: wayland_protocols_wlr::output_management::v1::client::zwlr_output_configuration_head_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let conn = Connection::connect_to_env().expect("a Wayland compositor to talk to (WAYLAND_DISPLAY)");
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    let _registry = conn.display().get_registry(&qh, ());
    let mut state = State::default();
    queue.roundtrip(&mut state).unwrap();
    queue.roundtrip(&mut state).unwrap();
    match args.get(1).map(String::as_str) {
        Some("globals") => {
            for (name, version) in &state.globals {
                println!("{name} v{version}");
            }
        }
        Some("scale") => {
            let factor: f64 = args.get(2).and_then(|s| s.parse().ok()).expect("a scale factor");
            let Some(manager) = state.manager.clone() else {
                eprintln!("the compositor has no zwlr_output_manager_v1");
                std::process::exit(2);
            };
            queue.roundtrip(&mut state).unwrap();
            let config = manager.create_configuration(state.serial, &qh, ());
            for head in state.heads.clone() {
                let h = config.enable_head(&head, &qh, ());
                h.set_scale(factor);
            }
            config.apply();
            while state.result.is_none() {
                queue.blocking_dispatch(&mut state).unwrap();
            }
            println!("{}", if state.result == Some(true) { "scale set" } else { "the compositor refused" });
            if state.result != Some(true) {
                std::process::exit(3);
            }
        }
        _ => eprintln!("usage: outputctl globals | scale <factor>"),
    }
}
