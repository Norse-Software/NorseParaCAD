#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bed's size beside its drop-down in the Print tab's docked sidebar ("256 x 256 x 256 mm")
//! stays in one piece. In the real window (run 3 of the alpha check, 1600 x 900) it did not fit
//! beside the drop-down and was cut after "256 x", the rest on the next line. Now it goes to the
//! next line whole: it is one line high and starts at the left of the sidebar, under the "Bed"
//! label, or it stands beside the drop-down.

use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::reach;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

#[test]
fn the_bed_size_beside_the_bed_drop_down_is_never_cut_in_two() {
    let dir = std::env::temp_dir().join(format!("sf-print-bed-line-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    sf_print::bed::set_file(Some(dir.join("print-beds.json")));
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.show_print = true;
    shell.live = Some(Live::start(
        Some(dir.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.get_by_label("Print").click();
    h.run_steps(3);
    reach(&mut h, Role::Button, "Print Setup").click();
    h.run_steps(3);
    settle(&mut h, "the recipe and the bed list", |a| {
        a.shell.print.state.is_some() && a.shell.print.bed.list.is_some()
    });
    h.run_steps(5);
    let combo = reach(&mut h, Role::ComboBox, "Bed profile").rect();
    let size = h.get_by_label("256 x 256 x 256 mm").rect();
    let line = h.ctx.global_style().text_styles[&egui::TextStyle::Body].size;
    assert!(
        size.height() < 1.6 * line,
        "the bed size is {:.1} points high ({:.1} a line): cut over two lines",
        size.height(),
        line
    );
    let beside = (size.center().y - combo.center().y).abs() < 0.5 * combo.height()
        && size.left() >= combo.right();
    let under = size.top() >= combo.bottom() - 1.0;
    assert!(
        beside || under,
        "the bed size {size:?} is neither beside the drop-down {combo:?} nor under it"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
