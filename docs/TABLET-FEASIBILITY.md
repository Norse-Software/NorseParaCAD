# Pen tablets in Norse ParaCAD: what the input stack delivers (feasibility, 1 Nov 2026)

Companion to [`TABLET-DESIGN.md`](TABLET-DESIGN.md). This file holds the technical findings: what
a pen tablet sends, how it reaches a Rust program built on eframe/egui 0.36 and winit 0.30, what is
missing, and the options to get the full pen data. Everything marked **(read in source)** was read
in the exact crate versions of `Cargo.lock`; **(not verified)** means it was not seen on hardware,
because no tablet is attached to the development machine (section 6).

## 1. Summary

* **Today, with no new dependency, a pen is a mouse at best, and on this machine's compositor
  (Hyprland, native Wayland) it is probably not even that:** reading the compositor's source, a
  tablet tool moves the cursor (so hover reaches the program), but pressing the tip is sent only as
  a tablet-protocol event, which winit 0.30 never binds. No click and no drag would reach Norse
  ParaCAD. **(read in source, not verified)**
* **Two workarounds need no code:** run the program under Xwayland (`env -u WAYLAND_DISPLAY`), where
  Xwayland translates the tablet into an X11 pointer with clicks; or let OpenTabletDriver present the
  tablet as an absolute mouse. Both give a pen that clicks and drags, with no pressure in egui.
* **Pressure, tilt, eraser, barrel buttons and pads need the tablet protocol.** The recommended
  route on Linux is a small side channel on the program's own Wayland connection
  (`zwp_tablet_manager_v2` through `wayland-client`, which winit already links), feeding a
  program-wide pen layer through eframe's `raw_input_hook`. It needs two `unsafe` calls (a guard
  exception like the one for `sf-kernel`). The long-term route is winit 0.31 (pen events on Wayland,
  Windows and Web), once egui moves to it; egui's port is an unfinished draft today.
* **Windows** already gets a pen as a touch with pressure through winit 0.30 (no tilt, no buttons).
  **macOS** gets a pen as a plain mouse.

## 2. What a pen tablet sends

| Value | Typical range | Notes |
|---|---|---|
| Position | tablet units (often 0.005 to 0.01 mm), absolute | mapped by the compositor or driver to a screen or a region of it |
| Pressure (tip) | 0..1 normalised (hardware 2048 to 8192 levels) | the Wayland protocol scales it to 0..65535 |
| Distance / hover | 0..1, only while in proximity | the tool is "in proximity" a few millimetres above the surface |
| Tilt X/Y | about -60..+60 degrees | not on every pen |
| Rotation (twist) | 0..360 degrees | art pens and some pucks only |
| Slider / wheel | -1..1 / wheel clicks | airbrush slider, puck wheel |
| Barrel buttons | 1 to 3 | on X11 and Wayland they arrive as button codes (`BTN_STYLUS`, `BTN_STYLUS2`, `BTN_STYLUS3`) |
| Eraser end | a separate tool | the other end of the pen is reported as a tool of type eraser, with its own serial |
| Tool serial / id | 64-bit | tells two pens apart (useful for per-pen settings) |
| Pad: express keys | 4 to 18 buttons | on the tablet frame, not on the pen |
| Pad: ring / strip / dial | angle, position, or wheel delta | with mode groups (the ring's mode LEDs) |
| Touch (finger) | multi-touch contacts | some models; the system often disables touch while the pen is near (touch arbitration in libinput) |

Report rates are typically 100 to 266 samples per second (model dependent; check the model's data
sheet). That is more than a 60 Hz frame, so a pen layer must keep every sample of a frame, not
only the last.

## 3. How the data reaches a program on Linux

```text
 tablet ──USB/BT──> kernel driver (wacom, hid-wacom, hid-uclogic for other brands)
                      └─> evdev /dev/input/eventN  (ABS_X/Y, ABS_PRESSURE, ABS_TILT_X/Y, BTN_TOOL_PEN,
                                                    BTN_TOUCH, BTN_STYLUS..., pad as its own device)
                           ├─> libinput (+ libwacom device data)  inside the Wayland compositor
                           │     └─> Wayland: tablet-v2 protocol (zwp_tablet_*_v2) to clients that bind it
                           │                  + cursor motion (and, on some compositors, emulated clicks)
                           └─> X.org: xf86-input-wacom (or xf86-input-libinput)
                                 └─> XInput2 devices "stylus", "eraser", "pad", "touch" with valuators
   Xwayland binds tablet-v2 and serves X11 clients an XInput2 tablet with valuators.
   OpenTabletDriver (user space) reads the HID device itself and writes a virtual device (uinput):
   an absolute mouse, a relative mouse, or ("artist mode") a virtual pen with pressure.
```

**Wayland tablet protocol** (`tablet-v2`, now in the stable directory of wayland-protocols; file
`protocols/stable/tablet/tablet-v2.xml` of the `wayland-protocols` 0.32.13 crate, interfaces from
line 109): a client binds `zwp_tablet_manager_v2`, calls `get_tablet_seat(wl_seat)`, and gets
`tablet_added`, `tool_added` and `pad_added` events. A tool sends `proximity_in` (with the
`wl_surface` it is over), `down`/`up`, `motion` (surface-local), `pressure` and `distance`
(0..65535), `tilt` (degrees), `rotation`, `slider`, `wheel`, `button` (with the `BTN_*` code), and
`frame` to close a group. A pad sends `button` events, and its groups send `ring`, `strip` and (version 2)
`dial` events, with `mode_switch` and `set_feedback` for the labels the compositor may show. The
protocol registry lists Hyprland, Sway and niri at version 1 and Mutter, KWin and Jay at version 2.

**Pointer emulation is a compositor policy, and it is going away.** The protocol does not require
the compositor to turn a pen into a pointer for clients that do not bind it. KWin turned the
emulation off by default (merge request 6336, opt-in through an environment variable), and with
Plasma 6.3 (early 2025) users reported that programs without the protocol lost pen hover and clicks
(KDE bug 500309). **Hyprland
(read in its source, `src/managers/input/Tablets.cpp` on the main branch, last changed 29 Sep
2026; the machine runs 0.57.0):** `onTabletAxis` warps the cursor to the pen and calls
`simulateMouseMovement()` only while the tool is *not* down (`if (!PTOOL->m_isDown || dnd)`);
`onTabletTip` sends `PROTO::tablet->down/up` and nothing else; `CTabletV2Protocol::down` in
`src/protocols/Tablet.cpp` sends `down` only to tool resources of clients that bound the protocol.
So a client without tablet-v2 sees the cursor move while the pen hovers, and then nothing while the
tip is pressed and dragged. An Arch forum thread (a Hyprland user, pen moves the cursor but cannot
click in toolkit apps without tablet-v2) matches this reading. Express keys are sent as pad
protocol events (`PROTO::tablet->buttonPad`), not as keys. Hyprland's tablet settings are
`input:tablet:output`, `region_position`, `region_size`, `absolute_region_position`,
`relative_input`, `left_handed`, `active_area_position`, `active_area_size`, `transform` and
`enabled` (read in `CInputManager::setTabletConfigs`). Hyprland also does not send pressure 0 before
`up` (a reported difference from Sway, KWin and Mutter), so a client must not take the last pressure
as the lift pressure.

**X11 / Xwayland:** the pen arrives as an XInput2 slave device whose valuators are x, y, pressure,
tilt x, tilt y and wheel or rotation, and it also drives the core pointer, so clicks and drags work
in any program. Xwayland runs on this machine (`DISPLAY=:0`), so this path exists today.

**Express keys and rings** do not reach a program as keys unless something maps them: on X11
`xsetwacom`, on GNOME and KDE their settings, with OpenTabletDriver its bindings. On Hyprland they
are pad events; a program that does not bind the pad sees nothing.

## 4. What our stack exposes today (read in source)

Versions from `Cargo.lock`: eframe/egui/egui-winit/egui_kittest **0.36.2**, winit **0.30.13**,
wgpu 30.0.1, wayland-client 0.31.15, wayland-protocols 0.32.13, wayland-backend 0.3.17,
smithay-client-toolkit 0.19.2 (winit's). Paths are relative to the crate's source in the cargo
registry.

### 4.1 winit 0.30.13

* `src/event.rs:841` `struct Touch { device_id, phase, location, force: Option<Force>, id }`;
  `src/event.rs:861` `enum Force { Calibrated { force, max_possible_force, altitude_angle }, Normalized(f64) }`.
  The doc comment (line 850) says force is only available on iOS, Windows 8+, Web and Android.
* `src/event.rs:941` `enum MouseButton { Left, Right, Middle, Back, Forward, Other(u16) }`.
  No pen, eraser or barrel-button notion. No tablet event of any kind; `grep -ri tablet src` finds
  only an iOS idiom and changelogs.
* `src/event.rs:350` `TouchpadPressure` (macOS force-touch trackpads only) and `:353` `AxisMotion { device_id, axis, value }`.
* **Wayland backend:** binds no tablet protocol (`src/platform_impl/linux/wayland/state.rs` binds
  compositor, subcompositor, shm, xdg-shell, activation, fractional scale, viewporter, blur; the seat
  module has keyboard, pointer, touch, text input, relative pointer and pointer constraints only).
  Touch events are sent with `force: None` (`seat/touch/mod.rs:55, :98, :143`). Pointer buttons map
  `BTN_LEFT/RIGHT/MIDDLE/SIDE/EXTRA/FORWARD/BACK` (`seat/pointer/mod.rs:385-399`), so barrel buttons
  would only arrive if the compositor emulated them as mouse buttons.
* **X11 backend:** pen motion and clicks arrive through the XInput2 master pointer as
  `CursorMoved`/`MouseInput`. For the physical device, every valuator that is not a scroll axis is
  sent as `WindowEvent::AxisMotion` (`src/platform_impl/linux/x11/event_processor.rs:1169`): that
  is where pressure (axis 2) and tilt (3, 4) appear, as raw device values. Touch events have
  `force: None, // TODO` (`:1399`). Raw device motion assumes "every XInput2 device with analog axes
  is a pointing device emitting relative coordinates" (`:1451`), so for a tablet the absolute axes 0 and 1
  become mouse deltas and axes 2 and 3 (pressure, tilt x) scroll deltas in `DeviceEvent`s; harmless
  while nothing uses raw device events with a pen.
* **Windows backend:** `WM_POINTERDOWN/UPDATE/UP` (`src/platform_impl/windows/event_loop.rs:1985`)
  turns `PT_PEN` (`:2087`) and `PT_TOUCH` into `WindowEvent::Touch` with
  `force: Normalized(pressure / 1024)` (`normalize_pointer_pressure`, `:994`) and returns 0 (`:2128`),
  so the pen is a touch with pressure; tilt, rotation, barrel and eraser flags of `POINTER_PEN_INFO`
  are not read. **(not verified on Windows)**
* **macOS backend:** only `pressureChangeWithEvent:` for trackpads (`src/platform_impl/macos/view.rs:758`);
  tablet events are ordinary mouse events.
* winit enables `wayland-backend` with `client_system` (`Cargo.toml:275-279`): the program's Wayland
  connection is libwayland's, which makes a side channel on the same connection possible (5b).

### 4.2 egui-winit 0.36.2 and egui 0.36.2

* `egui-winit/src/lib.rs:878-936` `on_touch`: emits `egui::Event::Touch { device_id, id, phase, pos, force }`
  (force normalised to 0..1, `:890-898`) and, for the first touch, emulates the mouse: `PointerMoved`
  plus `PointerButton(Primary)` press and release, then `PointerGone` on lift so nothing stays hovered.
* `egui-winit/src/lib.rs:1436-1444` `translate_mouse_button`: Left, Right, Middle, Back, Forward
  become `Primary`, `Secondary`, `Middle`, `Extra1`, `Extra2`; `Other(_)` is dropped.
* `egui-winit/src/lib.rs:367` `TouchpadPressure` is a TODO; `:527` `AxisMotion` is "completely
  ignored". So the X11 pressure valuators never reach egui.
* `egui-winit/src/lib.rs:533-557` `PinchGesture`, `RotationGesture`, `PanGesture` become egui zoom,
  rotate and scroll (trackpad gestures, mostly macOS).
* `egui/src/data/input/event.rs:126-145` `Event::Touch { device_id: TouchDeviceId, id: TouchId, phase, pos, force: Option<f32> }`
  is the only place a pressure can stand. `PointerMoved`, `PointerButton`, `PointerGone` carry no
  pressure or device.
* `egui/src/data/input/pointer_button.rs:4-23` five buttons (`NUM_POINTER_BUTTONS = 5`).
* `egui/src/input_state/mod.rs:834` `multi_touch()` (`MultiTouchInfo`: `num_touches`, `zoom_delta`,
  `rotation_delta`, translation), `:840` `any_touches()`, `:845` `has_touch_screen()`: two-finger
  pan and pinch are available as soon as touches arrive.
* egui-winit 0.37.0 (in the cache, not used) still uses winit 0.30.13: no change for pens.

### 4.3 eframe 0.36.2

* `src/epi.rs:279` `App::raw_input_hook(&mut self, ctx, raw_input: &mut RawInput)`: the program may
  read and **add or change** input events before egui sees them each frame. This is the injection
  point for a pen layer (5b, 5c); it needs no fork.
* `src/epi.rs:101, :110, :701, :710`: `CreationContext` and `Frame` implement `HasWindowHandle` and
  `HasDisplayHandle` (raw-window-handle 0.6), giving the `wl_display` and `wl_surface` pointers on
  Wayland, the X11 window id on X11, the HWND on Windows.
* `src/epi.rs:351, :360`: `event_loop_builder` and `window_builder` hooks. There is no hook for raw
  winit `WindowEvent`s; `AxisMotion` cannot be read without replacing eframe's event loop.
* `ui.ctx().request_repaint()` may be called from another thread, which a side-channel reader needs.

### 4.4 egui_kittest 0.36.2

`Harness::event(egui::Event)` (`src/lib.rs:493`), `input_mut()` (`:463`), `hover_at`, `drag_at`:
synthetic `Touch` events with any `force`, `PointerMoved` and `PointerButton` can be fed to the
real app in tests, which is how the pen layer and the gestures can be tested without a tablet.

### 4.5 In the repository today

No code mentions a tablet, a stylus or a pen pressure (`grep -rn` over `crates/`). The 3D view
(`crates/sf-gui/src/shell.rs`, around line 2420-2510) uses Primary drag to orbit, Secondary drag
for the trackball or the radial quick menu, Middle drag and Shift+Primary to pan; tools that need
the left button (Sculpt brush, Print supports and brush, 3D sketch, assembly drag) take it first.

## 5. Options to get the full pen data

| | Option | Gives | Effort | Risk |
|---|---|---|---|---|
| a | Nothing new: pen as mouse (Xwayland, OpenTabletDriver absolute mode, X11 session) | clicks, drags, hover; pressure only on Windows (touch force) | none (documentation, a launcher switch) | Xwayland at fractional scale may be blurry; OTD replaces the kernel path for the user |
| b | **Wayland tablet side channel** on the program's own connection | everything: pressure, tilt, rotation, distance, eraser, barrel buttons, pads, rings, serials; surface-local positions | **M** (about 600 to 900 lines plus tests) | two `unsafe` calls; a reader thread; event order against winit's pointer events |
| c | evdev read of `/dev/input/event*` | raw pressure, tilt, buttons, pads, independent of compositor | M | needs the `input` group or a udev rule (the `input` group can read every keyboard: a security cost); positions are in tablet space and must be mapped to the window, which Wayland hides |
| d | Upstream: egui on winit 0.31 (or a winit 0.30 backport) | pen events in winit's own model on Wayland, Windows and Web | L, timing not ours | egui's port (draft pull request 7731) is far from done; winit 0.31 is in beta (0.31.0-beta.4, 24 Oct) |
| e | Fork egui-winit or wgpu | wgpu has nothing to do with input; a fork of egui-winit could forward `AxisMotion` (X11 pressure) as `Touch` force | S for the X11 forward, but a fork to maintain | forks drift; does not help native Wayland |

**(a) Today.** In the Print/Sculpt/Quick Model code, treat a Primary press as the pen tip and use
`Touch.force` when it exists. On Hyprland the program can be started with
`env -u WAYLAND_DISPLAY norseparacad` (X11 through Xwayland) to get clicks. A Settings note and,
later, a `--x11` switch in the launcher are enough. Pressure stays unavailable on Linux.

**(b) Wayland side channel (recommended for Linux).** How it fits our stack:

1. eframe gives `CreationContext::display_handle()` → `RawDisplayHandle::Wayland { display }` and
   `window_handle()` → `RawWindowHandle::Wayland { surface }`.
2. `wayland_backend::client::Backend::from_foreign_display(display)` (`unsafe`,
   `wayland-backend/src/sys/client_impl/mod.rs:271`) wraps libwayland's display that winit
   already uses (winit enables `client_system`), then `Connection::from_backend`. A *second*
   connection is not an option: a surface belongs to one connection, and tablet events name the
   surface.
3. On a new `EventQueue` of that connection: bind `wl_seat` and `zwp_tablet_manager_v2`, call
   `get_tablet_seat`, and implement `Dispatch` for the tablet, tool, pad, group, ring, strip and
   dial objects. Seat, pad and group events create objects, so their impls must declare the child
   types with `event_created_child!`; winit 0.31's betas panicked on exactly this when a pad was
   plugged in (winit issues 4493 and 4591, both closed). The spike's `tablet-probe` does it.
4. The tool's `proximity_in` names a `wl_surface`; compare it with our surface
   (`ObjectId::from_ptr` on the raw pointer, the second `unsafe` call) and keep only our window's
   samples.
5. A reader thread does `prepare_read` / poll / `read` / `dispatch_pending` on our queue (libwayland
   supports several queues and readers on one display) and pushes `PenSample`s into a channel, then
   calls `ctx.request_repaint()`. Without the thread, nothing would wake the window while the pen is
   down, because Hyprland then sends no pointer events.
6. In `raw_input_hook`, the pen layer drains the channel and, for each sample, adds `PointerMoved`,
   `PointerButton` (tip = Primary, barrel 1 and 2 as mapped in Settings) and a `Touch` with the
   pressure as force, so every existing widget works with the pen and the new tools read the full
   samples from the pen layer. Positions are surface-local logical pixels; divide by egui's zoom
   factor to get points.
7. Once a client binds the tablet seat, a compositor that emulates the pointer may stop doing it
   for that client; with Hyprland, hover still moves the cursor (motion events still arrive) and
   the side channel adds the rest. The layer must ignore emulated pointer events while a tool is in
   proximity, so hover is not counted twice.

The workspace forbids `unsafe_code`; `sf-kernel` is the one crate allowed `deny` instead
(`crates/sf-guards/tests/no_unsafe.rs`). The side channel would be a second, small crate
(`sf-pen`, Linux only, behind a Settings switch) with the same treatment and a guard that names it.
That exception is a decision for the owner.

**(c) evdev.** Reading `/dev/input/eventN` needs no `unsafe` (fixed-size `input_event` records from a
`File`, as `sf-spacemouse` reads `hidraw`), but querying axis ranges and grabbing need `ioctl`s (an
`evdev` or `nix` dependency). Devices are `root:input 0660`; the user here is not in `input`. A udev
rule could give the logged-in user the tablet only (`TAG+="uaccess"` for the tablet's vendor and
product ids, the same shape as the SpaceMouse rule the AppImage prints). Positions: the compositor
maps the tablet to an output; the window's place on the output is unknown on Wayland. A fit of
tablet coordinates to window coordinates from hover samples (where both pointer motion and evdev
arrive) would work until the window moves. Useful as a diagnostic, not recommended as the main path.

**(d) Upstream.** winit 0.31's pointer overhaul (in `winit-core/src/event.rs` on winit's master)
has `PointerSource::TabletTool { kind, data }`, `PointerKind::TabletTool(TabletToolKind)`,
`ButtonSource::TabletTool { kind, button, data }`, with `TabletToolKind` (pen, eraser, brush,
pencil, airbrush, finger, mouse, lens), `TabletToolData { force, tangential_force, twist, tilt,
angle }` and `TabletToolButton { Contact, Barrel, Other }`. The beta 1 changelog lists pen input on
Wayland, Windows and Web; later betas add iOS pencil data and fix X11 absolute devices. Pads are
not part of it. egui's move to winit 0.31 is a draft pull request (7731, opened Nov 2025, updated 22
Oct 2026) described by its author as needing much more work; egui's open issue 2104 (stylus
support, since 2022) notes that egui exposes pressure only on multi-touch events. When egui moves,
our pen layer changes its source from (b) to winit's events and keeps its interface.

**(e) Forks.** A local patch of egui-winit that forwards X11 `AxisMotion` pressure as a `Touch`
force would give pressure under Xwayland with a few lines, but it is a fork of a crate we update
with egui. Not recommended unless (b) is refused and pressure is wanted soon.

**Recommendation:** build the pen layer (a program-wide `PenSample` stream fed from egui's events)
now; ship (a) as the documented way on Hyprland until (b) is done; build (b) as the first
pen-specific step after the mouse MVP; switch the source to winit's events when egui gets winit
0.31. Do not build (c) or (e) except as diagnostics.

## 6. This machine (read-only checks, 1 Nov 2026)

* `/proc/bus/input/devices`: no Wacom or other tablet; the devices are the keyboard (with its
  mouse and media interfaces), a headset, power buttons, the video bus, PC speaker, HDMI audio, a
  hotkey device, and `ydotoold virtual device`.
* `/dev/input/by-id`: keyboard, mouse receiver, headset, LED controller and USB audio only.
* `lsusb`: no tablet on any bus. `lsmod`: neither `wacom` nor `hid_uclogic` loaded (both exist as
  modules for kernel 7.2.11).
* `hyprctl devices`: the section `Tablets:` is empty. No `tablet` entry in the Hyprland config.
* Installed: libwacom 2.20.0 (630 device files), libinput 1.32.0 (the `libinput` command-line tools
  are not installed, so `libinput list-devices` was not run), xf86-input-wacom 1.2.4, Hyprland
  0.57.0. `xinput` is not installed. The user is not in the `input` group. Xwayland runs.
* Session: Wayland (`WAYLAND_DISPLAY=wayland-1`), Hyprland. The spike's `tablet-probe` shows that
  the compositor advertises `zwp_tablet_manager_v2` version 1 and announces no tablet.
  **No tablet was detected.**

## 7. Windows and macOS (for the later ports)

**Windows.** Two APIs: Windows Ink pointer messages (`WM_POINTER*` with `GetPointerPenInfo`:
pressure 0..1024, tilt X/Y, rotation, barrel, eraser and inverted flags; `GetPointerPenInfoHistory`
for the samples between frames) and the older WinTab (`wintab32.dll` from the tablet driver: full
data, driver-dependent). winit 0.30 already reads pen pressure and sends a `Touch`; tilt and buttons
need winit 0.31 (`TabletToolData`), whose Windows backend has an open issue that pressure is
frame-locked (issue 4741). Plan: no own Windows code; use winit's events. Some drivers have a
"Windows Ink" checkbox; without it, only WinTab gets pressure.

**macOS.** Tablet data comes inside mouse events (`NSEvent` subtype tablet point:
`pressure`, `tilt`, `rotation`, `tangentialPressure`, `buttonMask`; tablet proximity events give
`pointingDeviceType` pen/eraser/cursor and the serial). winit 0.30 exposes none of it, and winit
0.31's notes do not list macOS pens. Plan: a small `NSEvent` reader would need Objective-C calls
(`objc2`), so wait for winit; until then a pen is a mouse there.

## 8. Latency, palm rejection, touch, hover, pressure curves

* **Latency:** the compositor and toolkit add one frame at most when the program repaints on each
  input. The pen layer must keep all samples (100 to 266 per second) and the stroke code must use
  them, not only the frame's last position; a stroke drawn from per-frame positions has corners at
  speed. Prediction (drawing a few milliseconds ahead) is not needed for CAD strokes.
* **Palm rejection:** on tablets with touch, libinput already disables touch while the pen is in
  proximity of the same device (touch arbitration). In the program: ignore touches while a pen is in
  proximity or for 300 ms after it leaves; use touches for navigation only (never to draw or pick).
* **Pen and touch together:** two fingers pan and pinch (egui's `multi_touch()`), one finger orbits;
  the pen draws and picks. On Linux this needs the touch device to reach the program (Wayland
  `wl_touch` arrives through winit today, with `force: None`).
* **Hover before click:** hover arrives on Hyprland and X11 as pointer motion while the pen is in
  proximity; with (b) it also has `distance`. Hover highlighting therefore works with (a) already.
* **Pressure curves:** apply in the program, per tool: a curve with a dead zone and a gamma (or a
  four-point Bezier), plus a separate tip threshold for what counts as a press (libinput fixes its
  own tip threshold at a few per cent of the range). Compositors offer only a pressure range, not a
  curve (libinput gained a pressure-range setting in 1.26; a curve is under discussion in libinput
  issue 952).
* **Settings page:** see `TABLET-DESIGN.md`, section 4.12. No position calibration in the program:
  mapping the tablet to a screen is the compositor's job (`input:tablet:output` and the region
  settings on Hyprland).

## 9. The spike (`spikes/pen-input/`)

Not part of the workspace (own `[workspace]` and `Cargo.lock`, like `spikes/gui-env`):

* `egui-events`: an eframe 0.36 window that prints every `RawInput` event (from `raw_input_hook`)
  to stderr and lists them on screen, with a drawing area whose stroke width follows `Touch.force`.
  It shows which backend eframe chose. Compiled only; it was not started (no window may be opened
  on the development machine). Run it on the tablet machine with `cargo run -p egui-events 2> log`.
* `tablet-probe`: no window. Lists whether the compositor offers `zwp_tablet_manager_v2`, and every
  tablet, tool and pad it announces, with the `event_created_child!` declarations the protocol needs.
  Run here (it opens no window and sends no input): `compositor advertises zwp_tablet_manager_v2,
  version 1`, seat `Hyprland` with `Pointer | Keyboard`, `0 tablet(s), 0 tool(s), 0 pad(s)`.

Both were built with `--offline -j2` against a copy of the workspace's `Cargo.lock` (same crate
versions): `tablet-probe` built (3 s), `egui-events` passed `cargo check` with no warnings (34 s).

## 10. Not verified

No tablet was available. Not seen on hardware: the Hyprland behaviour of section 3 (read in source
only), Xwayland's pen path, OpenTabletDriver, pressure ranges, tilt sign conventions, the Windows and
macOS behaviour, report rates, and the winit 0.31 statements (read in its master source and release
notes, not run).

## Sources (looked up 1 Nov 2026)

* Wayland tablet-v2 protocol and the compositor support table: <https://wayland.app/protocols/tablet-v2>;
  the protocol XML in the `wayland-protocols` 0.32.13 crate.
* Hyprland source, tablet input: <https://github.com/hyprwm/Hyprland/blob/main/src/managers/input/Tablets.cpp>
  (last commit 29 Sep 2026) and <https://github.com/hyprwm/Hyprland/blob/main/src/protocols/Tablet.cpp>;
  settings in `src/managers/input/InputManager.cpp` (`setTabletConfigs`).
* KWin, "Stop emulating tablet and touch input via pointer input": <https://invent.kde.org/plasma/kwin/-/merge_requests/6336>;
  KDE bug 500309 (apps without tablet-v2 after Plasma 6.3): <https://bugs.kde.org/show_bug.cgi?id=500309>.
* Hyprland user, pen moves the cursor but does not click (Arch forum): <https://bbs.archlinux.org/viewtopic.php?id=299709>.
* Wine bug report on Hyprland not resetting pressure on lift (WineHQ bug list):
  <https://list.winehq.org/mailman3/hyperkitty/list/wine-bugs@winehq.org/message/SAILFIQYUV7XDWEZPGKRAYM6QXHBQEJW>.
* winit releases (0.31.0-beta.1 to beta.4): <https://github.com/rust-windowing/winit/releases>;
  winit 0.31 pointer types: <https://github.com/rust-windowing/winit/blob/master/winit-core/src/event.rs>;
  winit issues 4493 and 4591 (pad crash), 4741 (Windows pressure frame-locked), 4701 (cursor grab and tablets):
  <https://github.com/rust-windowing/winit/issues>.
* egui issue 2104 (stylus support) and draft pull request 7731 (winit 0.31), egui's GitHub repository.
* libinput: tablet support documentation (touch arbitration, tip threshold) and issue 952 (pressure curves):
  <https://gitlab.freedesktop.org/libinput/libinput/-/issues/952>; pressure range in KWin:
  <https://invent.kde.org/plasma/kwin/-/merge_requests/6058>.
* OpenTabletDriver Linux FAQ (artist mode for pressure, uinput): <https://opentabletdriver.net/Wiki/FAQ/Linux>.
