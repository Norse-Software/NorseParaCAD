#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Light group of the Render window done with the mouse (F15.1a): the Lighting list, the
//! sun, sky and exposure controls of Custom, and the lamps. What is sent to the command is read
//! back (`last_args`) and the pictures are compared with what the choices mean, worked out here:
//! where a shadow falls from the sun's height and direction, how much brighter exposure +1 makes
//! the sky, what a lamp gives the floor under it. The window only offers 640 x 480 and up, so
//! every picture is drawn at 640 x 480 with one ray a pixel (Draft).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_viewport::OrbitCamera;

static N: AtomicUsize = AtomicUsize::new(0);

/// The index of the View tab among the tabs of a part.
const VIEW_TAB: usize = 4;

type V3 = [f64; 3];

/// A part with a small foot (2 x 2 x 1 mm at the origin, which sets the floor at z = 0) and a
/// plate (10 x 10 x 2 mm) floating over (50..60, 50..60) at heights 40 to 42.
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-light-gui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1100.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 2, "b": 2, "c": 1}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 2, "operation": "new", "origin": [50, 50, 40]}),
    );
    settle(&mut h, "the bodies", |a| a.shell.docs[0].bodies.len() == 2);
    h.run_steps(3);
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let v = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v
}

fn open_window(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = VIEW_TAB;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Render")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.picture_ui.open);
    choose(h, "Picture size", "640 x 480");
    choose(h, "Picture quality", "Draft (1 rays a pixel)");
    // dark corners are left off: they would darken the floor near the foot
    tick(h, "Dark corners");
}

/// A button of the window (the ribbon has a Render button too, at the top of the screen).
fn in_window<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap_or_else(|| panic!("the {label} button"))
}

/// Scroll the window so that the node can be seen (the settings of the window scroll above the
/// place of the picture, so most of them are out of sight at some time).
fn reveal(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    rest(h, |h| h.get_by_role_and_label(role, label).rect());
}

/// Step until the scroll that brings a control into view has come to rest: egui glides there
/// over a few frames (it puts the control in the middle of the settings), and a click sent
/// before then lands where the control was.
/// The glide may start a frame or two after it is asked for, so the place must stay the same for
/// a while (8 frames of 0.05 s, longer than egui's glide) before the control counts as at rest.
fn rest(h: &mut Harness<'static, App>, at: impl Fn(&Harness<'static, App>) -> egui::Rect) {
    let mut last = at(h);
    let mut still = 0;
    for _ in 0..80 {
        h.step();
        let now = at(h);
        still = if now == last { still + 1 } else { 0 };
        if still >= 8 {
            return;
        }
        last = now;
    }
    panic!("the window kept scrolling");
}

/// Press a button of the window.
fn press(h: &mut Harness<'static, App>, label: &str) {
    in_window(h, label).scroll_to_me();
    rest(h, |h| in_window(h, label).rect());
    in_window(h, label).click();
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    reveal(h, egui::accesskit::Role::ComboBox, list);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn tick(h: &mut Harness<'static, App>, label: &str) {
    reveal(h, egui::accesskit::Role::CheckBox, label);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    reveal(h, egui::accesskit::Role::TextInput, label);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    if text.is_empty() {
        h.key_press(egui::Key::Backspace);
    } else {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
            .type_text(text);
    }
    h.run_steps(3);
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

/// Click a slider a fraction of the way along it (0 and 1 are the ends: the value is cut to the
/// range there; between, the slider's own rail is a little shorter than its box, so what the
/// value comes to is read back from what is sent).
fn slide(h: &mut Harness<'static, App>, label: &str, t: f32) {
    reveal(h, egui::accesskit::Role::Slider, label);
    let r = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, label)
        .rect();
    // (between the ends the handle's centre travels the box less a handle's radius at each end:
    // the radius of egui's round handle is 2/5 of the slider's height, so at a taller control a
    // place given as a share of the whole box lands nearer the start)
    let inset = r.height() / 2.5;
    let x = match t {
        t if t <= 0.0 => r.left() + 1.0,
        t if t >= 1.0 => r.right() - 1.0,
        t => r.left() + inset + (r.width() - 2.0 * inset) * t,
    };
    click(h, egui::pos2(x, r.center().y));
}

fn custom(h: &mut Harness<'static, App>) {
    choose(h, "Lighting", "Custom");
    h.get_by_role_and_label(egui::accesskit::Role::Slider, "Sun height");
}

/// Press Render and wait for the picture (or the error).
fn render(h: &mut Harness<'static, App>) {
    let before = h.state().shell.picture_ui.answers;
    press(h, "Render");
    settle(h, "the picture", |a| a.shell.picture_ui.answers > before);
    h.run_steps(4);
}

struct Pic {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

impl Pic {
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.w + x) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    fn grey(&self, x: usize, y: usize) -> f64 {
        let p = self.at(x, y);
        (f64::from(p[0]) + f64::from(p[1]) + f64::from(p[2])) / 3.0
    }
}

fn picture(h: &Harness<'static, App>) -> Pic {
    let p = h
        .state()
        .shell
        .picture_ui
        .picture
        .as_ref()
        .expect("a picture");
    let icon = eframe::icon_data::from_png_bytes(&p.png).expect("a PNG");
    Pic {
        w: icon.width as usize,
        h: icon.height as usize,
        rgba: icon.rgba,
    }
}

fn args(h: &Harness<'static, App>) -> Value {
    h.state().shell.picture_ui.last_args.clone().unwrap()
}

/// The window's camera as sent (parallel), and where world points land in a 640 x 480 picture.
struct Cam {
    eye: V3,
    target: V3,
    up: V3,
    height: f64,
}

fn v3(v: &Value) -> V3 {
    [0, 1, 2].map(|k| v[k].as_f64().unwrap())
}

fn unit(v: V3) -> V3 {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / n)
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

impl Cam {
    fn sent(args: &Value) -> Cam {
        let v = &args["view"];
        Cam {
            eye: v3(&v["eye"]),
            target: v3(&v["target"]),
            up: v3(&v["up"]),
            height: v["ortho_height"].as_f64().expect("a parallel camera"),
        }
    }

    /// The place in the 640 x 480 picture (pixel centres at +0.5).
    fn project(&self, p: V3) -> (f64, f64) {
        let f = unit([0, 1, 2].map(|k| self.target[k] - self.eye[k]));
        let r = unit(cross(f, self.up));
        let u = cross(r, f);
        let rel = [0, 1, 2].map(|k| p[k] - self.target[k]);
        (
            (dot(rel, r) / (self.height * 640.0 / 480.0) + 0.5) * 640.0,
            (0.5 - dot(rel, u) / self.height) * 480.0,
        )
    }
}

/// Aim the window's camera, parallel, 120 mm tall, at `target` from the direction `towards`.
fn aim(h: &mut Harness<'static, App>, target: V3, towards: V3, up: V3) {
    let distance = 60.0 / 17.5f64.to_radians().tan();
    h.state_mut().shell.docs[0].camera = OrbitCamera {
        target,
        distance,
        towards: unit(towards),
        up,
        perspective: false,
        fov_deg: 35.0,
    };
    h.run_steps(2);
}

/// Seen from the south and 45 degrees up, so the floor under the plate is in view.
fn aim_slanted(h: &mut Harness<'static, App>) {
    aim(h, [50.0, 40.0, 0.0], [0.0, -1.0, 1.0], [0.0, 0.0, 1.0]);
}

/// The middle and number of the pixels that change when the shadows are switched off, between
/// two rows of the picture (to keep the foot's small shadow out).
fn shadow(h: &mut Harness<'static, App>, rows: (f64, f64)) -> (f64, f64, usize) {
    render(h);
    let on = picture(h);
    tick(h, "Shadows");
    render(h);
    let off = picture(h);
    tick(h, "Shadows");
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0usize);
    for y in 0..on.h {
        for x in 0..on.w {
            let (p, q) = (on.at(x, y), off.at(x, y));
            let diff: i32 = (0..3)
                .map(|k| (i32::from(p[k]) - i32::from(q[k])).abs())
                .sum();
            let yy = y as f64 + 0.5;
            if diff > 60 && yy > rows.0 && yy < rows.1 {
                sx += x as f64 + 0.5;
                sy += yy;
                n += 1;
            }
        }
    }
    assert!(n > 100, "only {n} pixels of shadow");
    (sx / n as f64, sy / n as f64, n)
}

// ------------------------------------------------------------------ the list

#[test]
fn the_lighting_list_sends_the_preset_and_custom_has_the_controls() {
    let (mut h, _) = window();
    open_window(&mut h);
    // the group is there, with the list at Daylight and none of the Custom controls
    h.get_by_label("Light");
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Lighting");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Slider, "Sun height")
            .is_none()
    );
    aim_slanted(&mut h);
    render(&mut h);
    assert_eq!(args(&h)["lighting"], json!({"preset": "daylight"}));
    for (entry, word) in [
        ("Studio", "studio"),
        ("Overcast", "overcast"),
        ("Night", "night"),
    ] {
        choose(&mut h, "Lighting", entry);
        render(&mut h);
        assert_eq!(args(&h)["lighting"], json!({"preset": word}), "{entry}");
        assert!(
            h.query_by_role_and_label(egui::accesskit::Role::Slider, "Sun height")
                .is_none()
        );
    }
    // Custom: the sun, the sky, the exposure and the lamps
    custom(&mut h);
    for label in [
        "Sun direction",
        "Sun height",
        "Sun strength",
        "Sun softness",
        "Sky strength",
    ] {
        h.get_by_role_and_label(egui::accesskit::Role::Slider, label);
    }
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Exposure");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add light");
    render(&mut h);
    let l = &args(&h)["lighting"];
    assert_eq!(l["preset"], "custom");
    let s = &h.state().shell.picture_ui.light;
    assert_eq!(l["sun"]["azimuth_deg"], json!(s.direction));
    assert_eq!(l["sun"]["elevation_deg"], json!(s.height));
    assert_eq!(l["sun"]["intensity"], json!(s.strength));
    assert_eq!(l["sun"]["softness"], json!(s.softness));
    assert_eq!(l["sky_intensity"], json!(s.sky));
    assert_eq!(l["exposure"], json!(0.0));
    assert_eq!(l["lights"], json!([]));
    // and the picture came back lit as the command says it was
    assert_eq!(picture(&h).w, 640);
}

#[test]
fn studio_changes_the_floor_and_overcast_weakens_the_shadow() {
    let (mut h, _) = window();
    open_window(&mut h);
    aim_slanted(&mut h);
    // the floor under the plate: a patch of 8 x 8 mm round (55, 55, 0)
    let patch = |h: &Harness<'static, App>, p: &Pic| {
        let cam = Cam::sent(&args(h));
        let (cx, cy) = cam.project([55.0, 55.0, 0.0]);
        let (mut s, mut n) = (0.0, 0.0);
        for y in (cy as usize - 12)..(cy as usize + 12) {
            for x in (cx as usize - 16)..(cx as usize + 16) {
                s += p.grey(x, y);
                n += 1.0;
            }
        }
        s / n
    };
    // how deep the shadows are: the mean change over the picture when they are switched off
    let strength = |h: &mut Harness<'static, App>| {
        render(h);
        let on = picture(h);
        tick(h, "Shadows");
        render(h);
        let off = picture(h);
        tick(h, "Shadows");
        (0..on.h)
            .flat_map(|y| (0..on.w).map(move |x| (x, y)))
            .map(|(x, y)| (on.grey(x, y) - off.grey(x, y)).abs())
            .sum::<f64>()
            / (on.w * on.h) as f64
    };
    render(&mut h);
    let day = picture(&h);
    let day_floor = patch(&h, &day);
    let day_depth = strength(&mut h);
    choose(&mut h, "Lighting", "Studio");
    render(&mut h);
    assert_eq!(args(&h)["lighting"]["preset"], "studio");
    let studio = picture(&h);
    let studio_floor = patch(&h, &studio);
    // the studio floor is a grey of 140 against the daylight's 226 under other lights: it is a
    // good deal darker (the studio's lights are a little brighter, so not in proportion)
    assert!(
        studio_floor < day_floor - 15.0,
        "floor {studio_floor} in the studio, {day_floor} in daylight"
    );
    assert_ne!(studio.rgba, day.rgba);
    choose(&mut h, "Lighting", "Overcast");
    let over_depth = strength(&mut h);
    assert_eq!(args(&h)["lighting"]["preset"], "overcast");
    // the overcast key is 0.3 against daylight's 0.78: the shadows are a good deal shallower
    assert!(day_depth > 0.5, "daylight shadows: {day_depth}");
    assert!(
        over_depth < 0.6 * day_depth,
        "shadows {over_depth} when overcast, {day_depth} in daylight"
    );
}

// ------------------------------------------------------------------ the sun

#[test]
fn custom_with_the_sun_straight_up_puts_the_shadow_under_the_plate() {
    let (mut h, _) = window();
    open_window(&mut h);
    aim_slanted(&mut h);
    custom(&mut h);
    slide(&mut h, "Sun height", 1.0);
    slide(&mut h, "Sun softness", 0.0);
    let (cx, cy, n) = shadow(&mut h, (0.0, 480.0));
    let a = args(&h);
    assert_eq!(a["lighting"]["sun"]["elevation_deg"], json!(90.0));
    assert_eq!(a["lighting"]["sun"]["softness"], json!(0.0));
    // straight above, the shadow is the plate's footprint (50..60 square) on the floor z = 0
    let cam = Cam::sent(&a);
    let (px, py) = cam.project([55.0, 55.0, 0.0]);
    // the 10 x 10 mm footprint seen at 45 degrees: 40 px wide, 40 sin 45 high
    let want = 40.0 * 40.0 * std::f64::consts::FRAC_1_SQRT_2;
    assert!(
        (n as f64 - want).abs() < 0.3 * want,
        "{n} pixels of shadow, expected about {want}"
    );
    // the middle of everything that changed is the footprint's middle (the foot's few pixels
    // pull it a little: allow one pixel)
    assert!(
        (cx - px).abs() <= 1.5 && (cy - py).abs() <= 1.5,
        "shadow at ({cx}, {cy}), expected ({px}, {py})"
    );
}

#[test]
fn the_sun_turned_and_lowered_throws_the_shadow_by_height_over_tan_of_its_height() {
    let (mut h, _) = window();
    open_window(&mut h);
    // the middle of the picture is at x = 10, so a shadow thrown to the west stays in view
    aim(&mut h, [10.0, 40.0, 0.0], [0.0, -1.0, 1.0], [0.0, 0.0, 1.0]);
    custom(&mut h);
    slide(&mut h, "Sun softness", 0.0);
    // a quarter of the way along the direction (about 90, a sun in the east) and a third of the
    // way up (about 30 degrees): what the sliders came to is what is sent
    slide(&mut h, "Sun direction", 0.25);
    slide(&mut h, "Sun height", 0.33);
    render(&mut h);
    let a = args(&h);
    let (az, el) = (
        a["lighting"]["sun"]["azimuth_deg"]
            .as_f64()
            .unwrap()
            .to_radians(),
        a["lighting"]["sun"]["elevation_deg"]
            .as_f64()
            .unwrap()
            .to_radians(),
    );
    assert!(
        (az.to_degrees() - 90.0).abs() < 25.0 && (el.to_degrees() - 30.0).abs() < 15.0,
        "the sliders gave {} and {}",
        az.to_degrees(),
        el.to_degrees()
    );
    // the plate's shadow lies away from the sun: by 41 / tan(height) along -(sin az, cos az),
    // the middle of the plate being 41 mm up
    let shift = 41.0 / el.tan();
    let centre = [55.0 - az.sin() * shift, 55.0 - az.cos() * shift, 0.0];
    let cam = Cam::sent(&a);
    let (px, py) = cam.project(centre);
    // rows of the picture where world y is above 20 keep the foot's shadow out
    let rows = (0.0, cam.project([centre[0], 20.0, 0.0]).1);
    let (cx, cy, _) = shadow(&mut h, rows);
    assert!(
        (cx - px).abs() <= 1.5 && (cy - py).abs() <= 1.5,
        "shadow at ({cx}, {cy}), expected ({px}, {py}) for azimuth {} and height {}",
        az.to_degrees(),
        el.to_degrees()
    );
}

// ------------------------------------------------------------------ the sky and exposure

#[test]
fn exposure_of_plus_one_doubles_the_sky() {
    let (mut h, _) = window();
    open_window(&mut h);
    // a level view along y: the corner sees the sky at the horizon, 0.92, 0.93, 0.95 of white
    aim(
        &mut h,
        [30.0, 30.0, 20.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
    );
    custom(&mut h);
    // the sky a little less than half strong, so that twice its light is not cut at white
    slide(&mut h, "Sky strength", 0.1);
    render(&mut h);
    let a = args(&h);
    let sky = a["lighting"]["sky_intensity"].as_f64().unwrap();
    assert!(sky > 0.1 && sky < 0.6, "the slider gave {sky}");
    assert_eq!(a["lighting"]["exposure"], json!(0.0));
    let base = picture(&h).at(2, 2);
    let horizon = [0.92, 0.93, 0.95];
    for k in 0..3 {
        let want = horizon[k] * sky * 255.0;
        assert!(
            (f64::from(base[k]) - want).abs() <= 1.0,
            "{base:?} for sky {sky}"
        );
    }
    // typed: plus one stop
    type_in(&mut h, "Exposure", "1");
    render(&mut h);
    assert_eq!(args(&h)["lighting"]["exposure"], json!(1.0));
    let up = picture(&h).at(2, 2);
    for k in 0..3 {
        let want = horizon[k] * sky * 255.0 * 2.0;
        assert!(
            (f64::from(up[k]) - want).abs() <= 0.02 * want + 0.5,
            "{up:?} against twice {base:?}"
        );
    }
    // and minus one halves it
    type_in(&mut h, "Exposure", "-1");
    render(&mut h);
    let down = picture(&h).at(2, 2);
    for k in 0..3 {
        let want = horizon[k] * sky * 255.0 / 2.0;
        assert!((f64::from(down[k]) - want).abs() <= 1.0, "{down:?}");
    }
    // a comma is taken for a point
    type_in(&mut h, "Exposure", "0,5");
    render(&mut h);
    assert_eq!(args(&h)["lighting"]["exposure"], json!(0.5));
}

// ------------------------------------------------------------------ lamps

#[test]
fn a_lamp_is_added_lights_the_floor_and_is_removed() {
    let (mut h, _) = window();
    open_window(&mut h);
    // looking straight down at the floor, 1/4 mm a pixel
    aim(&mut h, [30.0, 30.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
    custom(&mut h);
    // no sun and no sky: only a lamp is left to light the floor
    slide(&mut h, "Sun strength", 0.0);
    slide(&mut h, "Sky strength", 0.0);
    press(&mut h, "Add light");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Light 1 x");
    // a new lamp stands above and in front of the part: the middle of the part's box
    // (30, 30, 21) less 0.5, 0.7 and plus 0.9 of its diagonal (94.7)
    let lamp = &h.state().shell.picture_ui.light.lamps[0];
    assert_eq!(
        (
            lamp.x.as_str(),
            lamp.y.as_str(),
            lamp.z.as_str(),
            lamp.strength.as_str()
        ),
        ("-17.3", "-36.3", "106.2", "1")
    );
    type_in(&mut h, "Light 1 x", "30");
    type_in(&mut h, "Light 1 y", "30");
    type_in(&mut h, "Light 1 z", "60");
    type_in(&mut h, "Light 1 strength", "0.3");
    render(&mut h);
    let a = args(&h);
    assert_eq!(
        a["lighting"]["lights"],
        json!([{"kind": "point", "position": [30.0, 30.0, 60.0], "intensity": 0.3}])
    );
    assert_eq!(a["lighting"]["sun"]["intensity"], json!(0.0));
    assert_eq!(a["lighting"]["sky_intensity"], json!(0.0));
    // the floor under the lamp: the colour 226, 226, 230 times E = I (D / H)^2, D being the
    // diagonal of the part's box (60 x 60 x 42) and H the 60 mm from the lamp down
    let big_d = (60.0f64 * 60.0 + 60.0 * 60.0 + 42.0 * 42.0).sqrt();
    let e = 0.3 * (big_d / 60.0).powi(2);
    assert!(e < 1.0, "{e}");
    let cam = Cam::sent(&a);
    let (px, py) = cam.project([30.0, 30.0, 0.0]);
    let p = picture(&h).at(px as usize, py as usize);
    for (k, g) in [226.0, 226.0, 230.0].into_iter().enumerate() {
        let want = (g * e).round();
        assert!(
            (f64::from(p[k]) - want).abs() <= 1.5,
            "{p:?}, expected {want} in channel {k}"
        );
    }
    // a place 40 mm off to the side: (60^2 + 40^2) away, cos = 60 / that
    let (qx, qy) = cam.project([70.0, 30.0, 0.0]);
    let q = picture(&h).at(qx as usize, qy as usize);
    let d2 = 60.0f64 * 60.0 + 40.0 * 40.0;
    let want = 226.0 * 0.3 * big_d * big_d / d2 * 60.0 / d2.sqrt();
    assert!(
        (f64::from(q[0]) - want).abs() <= 1.5,
        "{q:?}, expected {want}"
    );
    // taken away, it is gone from the arguments and the floor is dark
    press(&mut h, "Remove light");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Light 1 x")
            .is_none()
    );
    render(&mut h);
    assert_eq!(args(&h)["lighting"]["lights"], json!([]));
    assert_eq!(&picture(&h).at(px as usize, py as usize)[..3], &[0, 0, 0]);
}

#[test]
fn there_can_be_four_lights_and_the_fifth_is_not_offered() {
    let (mut h, _) = window();
    open_window(&mut h);
    custom(&mut h);
    for k in 1..=4 {
        press(&mut h, "Add light");
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, &format!("Light {k} z"));
    }
    assert_eq!(h.state().shell.picture_ui.light.lamps.len(), 4);
    h.get_by_label("Up to 4 lights.");
    // pressing the button now does nothing
    press(&mut h, "Add light");
    assert_eq!(h.state().shell.picture_ui.light.lamps.len(), 4);
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Light 5 x")
            .is_none()
    );
    // taking the second one away makes room for another, and the others keep their places
    type_in(&mut h, "Light 1 x", "11");
    type_in(&mut h, "Light 3 x", "33");
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Remove light")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap()
        .scroll_to_me();
    rest(&mut h, |h| {
        h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Remove light")
            .map(|n| n.rect())
            .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
            .unwrap()
    });
    let mut rows: Vec<_> = h
        .get_all_by_role_and_label(egui::accesskit::Role::Button, "Remove light")
        .collect();
    rows.sort_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y));
    rows[1].click();
    h.run_steps(3);
    let xs: Vec<String> = h
        .state()
        .shell
        .picture_ui
        .light
        .lamps
        .iter()
        .map(|l| l.x.clone())
        .collect();
    assert_eq!(xs.len(), 3);
    assert_eq!((xs[0].as_str(), xs[1].as_str()), ("11", "33"), "{xs:?}");
    assert!(h.query_by_label("Up to 4 lights.").is_none());
    // all lamps reach the command (the new ones are above and in front of the part, a place that
    // works with no part measured too)
    render(&mut h);
    assert_eq!(args(&h)["lighting"]["lights"].as_array().unwrap().len(), 3);
}

// ------------------------------------------------------------------ a number that is not one

#[test]
fn a_bad_number_in_a_box_is_refused_with_a_message_and_nothing_is_sent() {
    let (mut h, _) = window();
    open_window(&mut h);
    aim_slanted(&mut h);
    custom(&mut h);
    press(&mut h, "Add light");
    render(&mut h);
    let answers = h.state().shell.picture_ui.answers;
    let sent = args(&h);
    for (label, text, said) in [
        ("Light 1 x", "abc", "Light 1 x must be a number"),
        (
            "Light 1 strength",
            "101",
            "Light 1 strength must be from 0 to 100",
        ),
        ("Light 1 strength", "", "Light 1 strength must be a number"),
        (
            "Exposure",
            "7",
            "Exposure must be from -4 to 4 stops, not `7`",
        ),
        ("Exposure", "half", "Exposure must be a number"),
    ] {
        // start from a good window each time
        type_in(&mut h, "Light 1 x", "10");
        type_in(&mut h, "Light 1 strength", "1");
        type_in(&mut h, "Exposure", "0");
        type_in(&mut h, label, text);
        // the message is in the window at once
        h.get_by_label_contains(said);
        press(&mut h, "Render");
        // nothing was asked for: no answer came and nothing new was sent
        assert!(h.state().shell.picture_ui.busy.is_none(), "{label} {text}");
        assert_eq!(
            h.state().shell.picture_ui.answers,
            answers,
            "{label} {text}"
        );
        assert_eq!(args(&h), sent, "{label} {text}");
        assert!(
            h.state().shell.status.contains(said),
            "{}",
            h.state().shell.status
        );
    }
    // mended, it goes
    type_in(&mut h, "Light 1 x", "10");
    type_in(&mut h, "Light 1 strength", "1");
    type_in(&mut h, "Exposure", "0");
    // (the status line at the foot of the screen still has the last message; the window has not)
    assert!(
        h.query_all_by_label_contains("must be")
            .all(|n| n.rect().min.x < 800.0)
    );
    render(&mut h);
    assert_eq!(h.state().shell.picture_ui.answers, answers + 1);
    assert_eq!(
        args(&h)["lighting"]["lights"][0]["position"][0],
        json!(10.0)
    );
    // a preset ignores the Custom boxes: a bad one does not stop it
    type_in(&mut h, "Exposure", "x");
    choose(&mut h, "Lighting", "Night");
    render(&mut h);
    assert_eq!(args(&h)["lighting"], json!({"preset": "night"}));
}

// ------------------------------------------------------------------ the frames

#[test]
fn the_frames_of_an_animation_are_asked_for_with_the_same_lighting() {
    let (mut h, project) = window();
    call(
        &h,
        "anim.create",
        json!({"name": "Look", "fps": 2, "duration": 1}),
    );
    call(
        &h,
        "anim.key_set",
        json!({"target": {"kind": "camera"}, "time": 0,
               "value": {"eye": [100, -100, 80], "target": [30, 30, 20], "up": [0, 0, 1], "fov_deg": 35}}),
    );
    h.run_steps(3);
    open_window(&mut h);
    settle(&mut h, "the animation list", |a| {
        !a.shell.anim.list.is_empty()
    });
    h.run_steps(3);
    choose(&mut h, "Lighting", "Studio");
    let folder = project.join("frames");
    type_in(&mut h, "Frames folder", &folder.display().to_string());
    tick(&mut h, "Quick look");
    press(&mut h, "Render frames");
    settle(&mut h, "the frames", |a| {
        a.shell.picture_ui.sequence.is_some() || a.shell.picture_ui.sequence_error.is_some()
    });
    h.run_steps(3);
    assert_eq!(h.state().shell.picture_ui.sequence_error, None);
    let sent = h.state().shell.picture_ui.sequence_args.clone().unwrap();
    assert_eq!(sent["lighting"], json!({"preset": "studio"}));
    assert!(folder.join("frame_0001.png").exists());
    // a Custom lighting with a bad number is not sent for the frames either
    choose(&mut h, "Lighting", "Custom");
    type_in(&mut h, "Exposure", "9");
    h.state_mut().shell.picture_ui.sequence = None;
    press(&mut h, "Render frames");
    assert!(h.state().shell.picture_ui.sequence_busy.eq(&false));
    assert_eq!(h.state().shell.picture_ui.sequence, None);
    assert_eq!(
        h.state().shell.picture_ui.sequence_args.clone().unwrap(),
        sent
    );
}

#[test]
fn each_slider_goes_from_one_end_of_its_range_to_the_other() {
    let (mut h, _) = window();
    open_window(&mut h);
    custom(&mut h);
    // the defaults, as the group says them
    let said = |h: &Harness<'static, App>| h.state().shell.picture_ui.light.lighting().unwrap();
    let l = said(&h);
    assert_eq!(
        (
            l["sun"]["azimuth_deg"].as_f64(),
            l["sun"]["elevation_deg"].as_f64(),
            l["sun"]["intensity"].as_f64(),
            l["sky_intensity"].as_f64(),
            l["exposure"].as_f64()
        ),
        (Some(200.0), Some(50.0), Some(1.0), Some(1.0), Some(0.0))
    );
    // one at a time to each end: the other values stay, and each lands in its own place
    for (slider, lo, hi, place) in [
        ("Sun direction", 0.0, 360.0, ["sun", "azimuth_deg"]),
        ("Sun height", 0.0, 90.0, ["sun", "elevation_deg"]),
        ("Sun strength", 0.0, 10.0, ["sun", "intensity"]),
        ("Sun softness", 0.0, 1.0, ["sun", "softness"]),
        ("Sky strength", 0.0, 4.0, ["sky_intensity", ""]),
    ] {
        let before = said(&h);
        let get = |v: &Value| {
            if place[1].is_empty() {
                v[place[0]].as_f64().unwrap()
            } else {
                v[place[0]][place[1]].as_f64().unwrap()
            }
        };
        slide(&mut h, slider, 1.0);
        let up = said(&h);
        assert_eq!(get(&up), hi, "{slider} to the right");
        slide(&mut h, slider, 0.0);
        let down = said(&h);
        assert_eq!(get(&down), lo, "{slider} to the left");
        // nothing else moved
        let mut same = down.clone();
        let mut was = before.clone();
        for v in [&mut same, &mut was] {
            if place[1].is_empty() {
                v[place[0]] = json!(0);
            } else {
                v[place[0]][place[1]] = json!(0);
            }
        }
        assert_eq!(same, was, "{slider} moved something else");
    }
    // the ends of the exposure box, and a step past them
    for (text, ok) in [("4", true), ("-4", true), ("4.01", false), ("-4.01", false)] {
        type_in(&mut h, "Exposure", text);
        assert_eq!(
            h.state().shell.picture_ui.light.lighting().is_ok(),
            ok,
            "exposure {text}"
        );
    }
}
