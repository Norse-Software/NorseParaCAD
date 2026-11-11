//! Full graphics memory. Another program can hold nearly all of the memory of the graphics card;
//! then creating a texture or a buffer fails with "out of memory". wgpu's own answer to an error
//! that nobody asked to catch is a panic. Here the device is given a handler that tells an
//! out-of-memory error from the rest: it is noted (and logged), the window stays, the autosave
//! copy is written, a window says what to do, and the 3D views are built again until the memory
//! is there. Errors that follow from the failed one (a texture that was never made is used a
//! moment later) are only logged for a while; any other error panics as before.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use eframe::wgpu;

use crate::shell::Shell;

/// What the window says.
pub const MESSAGE: &str =
    "The graphics memory is full. Close other programs that use the graphics card and try again.";

/// After an out-of-memory error, errors up to this long after the last one are taken as its
/// consequences (the failed object is used again) and do not stop the program.
pub const GRACE_MS: u64 = 10_000;

/// The seconds between two attempts to build the views again while the memory is full.
pub const RETRY_SECS: u64 = 3;

/// The seconds without a new error after an attempt before the program takes the memory as free.
pub const QUIET_SECS: u64 = 4;

/// What kind of error wgpu reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    OutOfMemory,
    Other,
}

/// What to do with one error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The memory is full: tell the person, save, try again later.
    Memory,
    /// An error right after a memory error, most likely caused by it: log only.
    FollowUp,
    /// Any other error: stop, as wgpu does without a handler.
    Fatal,
}

/// Which kind of error this is.
pub fn classify(err: &wgpu::Error) -> Kind {
    match err {
        wgpu::Error::OutOfMemory { .. } => Kind::OutOfMemory,
        _ => Kind::Other,
    }
}

/// What the errors seen so far add up to. Shared between the device's handler (which may run on
/// any thread) and the window.
#[derive(Debug, Default)]
pub struct Watch {
    /// A memory error nobody has taken yet.
    pending: AtomicBool,
    /// Memory errors in all.
    count: AtomicU32,
    /// When the last error of any kind came (ms; 0 = none yet).
    last_ms: AtomicU64,
}

impl Watch {
    pub fn new() -> Arc<Watch> {
        Arc::new(Watch::default())
    }

    /// An error came at `now_ms`: what to do with it.
    pub fn report(&self, kind: Kind, now_ms: u64) -> Verdict {
        let last = self.last_ms.load(Ordering::SeqCst);
        match kind {
            Kind::OutOfMemory => {
                self.count.fetch_add(1, Ordering::SeqCst);
                self.pending.store(true, Ordering::SeqCst);
                self.last_ms.store(now_ms.max(1), Ordering::SeqCst);
                Verdict::Memory
            }
            Kind::Other if last != 0 && now_ms.saturating_sub(last) < GRACE_MS => {
                // the chain goes on while the errors keep coming
                self.last_ms.store(now_ms.max(1), Ordering::SeqCst);
                Verdict::FollowUp
            }
            Kind::Other => Verdict::Fatal,
        }
    }

    /// A memory error that has not been taken, once.
    pub fn take_pending(&self) -> bool {
        self.pending.swap(false, Ordering::SeqCst)
    }

    /// How many memory errors there have been.
    pub fn count(&self) -> u32 {
        self.count.load(Ordering::SeqCst)
    }

    /// When the last error came (ms), if any did.
    pub fn last_ms(&self) -> Option<u64> {
        Some(self.last_ms.load(Ordering::SeqCst)).filter(|t| *t != 0)
    }
}

/// From now on the errors of `device` that nobody catches go to `watch` instead of a panic (but
/// for the ones that are not about memory).
pub fn install(device: &wgpu::Device, watch: &Arc<Watch>) {
    let watch = Arc::clone(watch);
    device.on_uncaptured_error(Arc::new(move |err: wgpu::Error| {
        handle(&watch, &err, crate::recovery::now_ms());
    }));
}

/// The handler's work, apart from the device so it can be tried with an error made by hand.
pub fn handle(watch: &Watch, err: &wgpu::Error, now_ms: u64) -> Verdict {
    let verdict = watch.report(classify(err), now_ms);
    match verdict {
        Verdict::Memory => crate::diagnostics::log(&format!("graphics memory is full: {err}")),
        Verdict::FollowUp => crate::diagnostics::log(&format!(
            "graphics error after a memory error (ignored): {err}"
        )),
        Verdict::Fatal => panic!("wgpu error: {err}\n"),
    }
    verdict
}

/// The window's state while the memory is full.
#[derive(Debug)]
pub struct Full {
    /// When the next attempt to build the views again is due.
    pub retry_at: Instant,
    /// The attempts so far.
    pub tries: u32,
    /// The memory errors seen when the last attempt was made.
    pub count_then: u32,
    /// The person asked for an attempt now.
    pub forced: bool,
}

impl Shell {
    /// Each frame: a new memory error is answered (save, window), and while the memory is full
    /// the views are built again now and then; when an attempt passes without an error the
    /// window goes.
    pub fn gpu_memory_tick(&mut self, ctx: &egui::Context) {
        if self.gpu_watch.take_pending() {
            if self.gpu_full.is_none() {
                // the copy first: if the program has to stop, the documents are there
                self.autosave_now();
                self.gpu_full = Some(Full {
                    retry_at: Instant::now() + Duration::from_secs(RETRY_SECS),
                    tries: 0,
                    count_then: self.gpu_watch.count(),
                    forced: false,
                });
                self.drop_views();
            }
            self.status = MESSAGE.into();
        }
        let Some(full) = &mut self.gpu_full else {
            return;
        };
        let now = Instant::now();
        if now < full.retry_at {
            ctx.request_repaint_after(full.retry_at - now);
            return;
        }
        if !full.forced && full.tries > 0 && self.gpu_watch.count() == full.count_then {
            // an attempt went by without a new error: the memory is there again
            self.gpu_full = None;
            self.status = "The graphics memory is available again.".into();
            return;
        }
        full.tries += 1;
        full.forced = false;
        full.count_then = self.gpu_watch.count();
        full.retry_at = now + Duration::from_secs(RETRY_SECS.max(QUIET_SECS));
        self.drop_views();
        for d in &mut self.docs {
            d.dirty = true;
        }
        ctx.request_repaint();
    }

    /// Let go of the 3D views' textures and buffers; the next frame builds them again.
    pub fn drop_views(&mut self) {
        let views = std::mem::take(&mut self.views);
        if let Some(render) = &self.render {
            for v in views.values() {
                render.renderer.write().free_texture(&v.texture_id());
            }
        }
    }

    /// The window that says what happened.
    pub fn gpu_memory_ui(&mut self, ctx: &egui::Context) {
        if self.gpu_full.is_none() {
            return;
        }
        let tries = self.gpu_full.as_ref().map_or(0, |f| f.tries);
        let (mut again, mut close) = (false, false);
        self.centred(egui::Window::new("Graphics memory is full"))
            .id(egui::Id::new("gpu-memory-full"))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(MESSAGE);
                ui.label(
                    RichText::new(
                        "Your documents are safe: a recovery copy was written. The program tries to draw again every few seconds.",
                    )
                    .weak(),
                );
                if tries > 0 {
                    ui.label(RichText::new(format!("Attempts so far: {tries}")).weak());
                }
                ui.horizontal(|ui| {
                    let b = ui.button("Try again");
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Try drawing again")
                    });
                    again = crate::tips::on(b, "gpumem:Try again", "Try again", None).clicked();
                    let o = ui.button("OK");
                    o.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Close the memory note")
                    });
                    close = crate::tips::on(o, "gpumem:OK", "OK", None).clicked();
                });
            });
        if again && let Some(f) = &mut self.gpu_full {
            f.retry_at = Instant::now();
            f.forced = true;
        }
        if close {
            // the note goes; a new memory error brings it back
            self.gpu_full = None;
        }
    }
}

/// The keys of the window's tips.
pub fn tip_keys() -> Vec<String> {
    vec!["gpumem:Try again".into(), "gpumem:OK".into()]
}
