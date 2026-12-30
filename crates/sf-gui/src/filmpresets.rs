//! Film export presets: a named set of the choices of the film part of the Render window
//! (format, which kind of encoder, quality, size and frames a second). A few come with the program;
//! the ones a person saves are kept in `film_presets.json` beside the settings file. A preset
//! never names a codec the machine lacks: it asks for *the graphics card*, *the processor* or
//! *automatic*, and the window picks the first encoder of that kind that `video.encoders` found.

use eframe::egui::{self, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;
use crate::videoui::{FORMATS, QUALITY, SIZES, VideoUi, codec_table};

/// The file the saved presets are kept in, beside the settings file.
pub const PRESETS_FILE: &str = "film_presets.json";

/// The most saved presets kept (a damaged file cannot grow the list without end).
pub const MAX_USER: usize = 40;

/// Which kind of encoder a preset wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefer {
    /// The first encoder on offer.
    Auto,
    /// The first encoder that runs on the graphics card, else automatic.
    GraphicsCard,
    /// The first encoder that runs on the processor, else automatic.
    Processor,
}

impl Prefer {
    pub fn word(self) -> &'static str {
        match self {
            Prefer::Auto => "auto",
            Prefer::GraphicsCard => "gpu",
            Prefer::Processor => "cpu",
        }
    }
    pub fn from_word(w: &str) -> Prefer {
        match w {
            "gpu" => Prefer::GraphicsCard,
            "cpu" => Prefer::Processor,
            _ => Prefer::Auto,
        }
    }
}

/// One preset. `size` and `fps` are `None` for "as the pictures" and "as the animation".
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub name: String,
    /// The ending of the container (`mp4`, `webm`, ...).
    pub format: String,
    pub prefer: Prefer,
    /// The constant quality number (as in `QUALITY`).
    pub crf: u32,
    pub size: Option<(u32, u32)>,
    pub fps: Option<f64>,
}

/// The presets that come with the program.
pub fn builtin() -> Vec<Preset> {
    let p = |name: &str, format: &str, prefer, crf, size, fps| Preset {
        name: name.to_owned(),
        format: format.to_owned(),
        prefer,
        crf,
        size,
        fps,
    };
    vec![
        p(
            "Web 1080p",
            "mp4",
            Prefer::Auto,
            23,
            Some((1920, 1080)),
            Some(30.0),
        ),
        p(
            "Web 720p, small file",
            "mp4",
            Prefer::Auto,
            28,
            Some((1280, 720)),
            Some(30.0),
        ),
        p(
            "Fast, graphics card",
            "mp4",
            Prefer::GraphicsCard,
            23,
            Some((1920, 1080)),
            Some(30.0),
        ),
        p(
            "Archive, high quality",
            "mkv",
            Prefer::Processor,
            18,
            None,
            None,
        ),
        p(
            "Vertical short",
            "mp4",
            Prefer::Auto,
            23,
            Some((1080, 1920)),
            Some(30.0),
        ),
        p(
            "Square post",
            "mp4",
            Prefer::Auto,
            23,
            Some((1080, 1080)),
            Some(30.0),
        ),
        p(
            "WebM for a page",
            "webm",
            Prefer::Processor,
            28,
            Some((1280, 720)),
            Some(30.0),
        ),
        p(
            "Small GIF",
            "gif",
            Prefer::Auto,
            23,
            Some((854, 480)),
            Some(15.0),
        ),
    ]
}

/// The index in `SIZES` of a size (0, "same as the pictures", for none or one not in the list).
pub fn size_index(size: Option<(u32, u32)>) -> usize {
    SIZES.iter().position(|(_, s)| *s == size).unwrap_or(0)
}

/// The index in `QUALITY` of the nearest quality number.
pub fn quality_index(crf: u32) -> usize {
    (0..QUALITY.len())
        .min_by_key(|&i| QUALITY[i].1.abs_diff(crf))
        .unwrap_or(1)
}

/// The index in `FORMATS` of an ending (0 when unknown).
pub fn format_index(ext: &str) -> usize {
    FORMATS.iter().position(|(_, e)| *e == ext).unwrap_or(0)
}

/// The encoder choice (0 automatic, else 1 + the place in `choices`) a preset wants, given the
/// encoders on offer for its container (`codec`, `label`).
pub fn encoder_choice(prefer: Prefer, ext: &str, offered: &[(&str, &str)]) -> usize {
    let wanted_hw = match prefer {
        Prefer::Auto => return 0,
        Prefer::GraphicsCard => true,
        Prefer::Processor => false,
    };
    for (i, (codec, _)) in offered.iter().enumerate() {
        let hw = codec_table(ext)
            .iter()
            .find(|(c, _, _)| c == codec)
            .is_some_and(|(_, _, hw)| *hw);
        if hw == wanted_hw {
            return i + 1;
        }
    }
    0
}

/// Put a preset into the choices of the film part. `offered` are the encoders `video.encoders`
/// found for the preset's container. Sound, volume and file are left alone.
pub fn apply(
    v: &mut VideoUi,
    p: &Preset,
    offered: &dyn Fn(&str) -> Vec<(&'static str, &'static str)>,
) {
    v.format = format_index(&p.format);
    v.encoder = encoder_choice(p.prefer, &p.format, &offered(&p.format));
    v.quality = quality_index(p.crf);
    v.size = size_index(p.size);
    v.fps_text = p.fps.map(|f| format!("{f}")).unwrap_or_default();
}

/// What the choices say now, as a preset of the given name. `offered` as for [`apply`].
pub fn capture(name: &str, v: &VideoUi, offered: &[(&str, &str)]) -> Preset {
    let (_, ext) = FORMATS[v.format.min(FORMATS.len() - 1)];
    let prefer = match v.encoder.checked_sub(1).and_then(|i| offered.get(i)) {
        None => Prefer::Auto,
        Some((codec, _)) => {
            let hw = codec_table(ext)
                .iter()
                .find(|(c, _, _)| c == codec)
                .is_some_and(|(_, _, hw)| *hw);
            if hw {
                Prefer::GraphicsCard
            } else {
                Prefer::Processor
            }
        }
    };
    Preset {
        name: name.trim().to_owned(),
        format: ext.to_owned(),
        prefer,
        crf: QUALITY[v.quality.min(QUALITY.len() - 1)].1,
        size: SIZES[v.size.min(SIZES.len() - 1)].1,
        fps: crate::sculptwin::parse_number(&v.fps_text).filter(|f| (1.0..=240.0).contains(f)),
    }
}

impl Preset {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name, "format": self.format, "encoder": self.prefer.word(),
            "crf": self.crf, "size": self.size.map(|(w, h)| json!([w, h])), "fps": self.fps,
        })
    }

    /// `None` for an entry that is not understood (the rest of the file still loads).
    pub fn from_json(v: &Value) -> Option<Preset> {
        let name = v["name"].as_str()?.trim().to_owned();
        let format = v["format"].as_str()?.to_owned();
        if name.is_empty() || !FORMATS.iter().any(|(_, e)| *e == format) {
            return None;
        }
        let size = match v["size"].as_array() {
            Some(a) if a.len() == 2 => {
                let w = u32::try_from(a[0].as_u64()?).ok()?;
                let h = u32::try_from(a[1].as_u64()?).ok()?;
                Some((w, h)).filter(|s| SIZES.iter().any(|(_, k)| *k == Some(*s)))
            }
            _ => None,
        };
        Some(Preset {
            name,
            format,
            prefer: Prefer::from_word(v["encoder"].as_str().unwrap_or("auto")),
            crf: u32::try_from(v["crf"].as_u64().unwrap_or(23))
                .ok()?
                .clamp(0, 51),
            size,
            fps: v["fps"].as_f64().filter(|f| (1.0..=240.0).contains(f)),
        })
    }
}

/// Read the saved presets of a file (a missing or damaged file is an empty list).
pub fn load(file: &std::path::Path) -> Vec<Preset> {
    let v: Value = std::fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    v["presets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Preset::from_json)
        .take(MAX_USER)
        .collect()
}

/// Write the saved presets (quietly: a folder that cannot be written loses only the memory).
pub fn save(file: &std::path::Path, presets: &[Preset]) {
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let v = json!({"presets": presets.iter().map(Preset::to_json).collect::<Vec<_>>()});
    let _ = crate::recovery::write_atomically(file, v.to_string().as_bytes());
}

/// Put a preset in a list: a name already there is replaced (without regard to case), else it is
/// added. A built-in name is refused so the ones that come with the program stay what they are.
pub fn put(list: &mut Vec<Preset>, p: Preset) -> Result<(), String> {
    if p.name.is_empty() {
        return Err("Type a name for the preset.".into());
    }
    if builtin()
        .iter()
        .any(|b| b.name.eq_ignore_ascii_case(&p.name))
    {
        return Err("That name belongs to a preset that comes with the program.".into());
    }
    if let Some(old) = list
        .iter_mut()
        .find(|o| o.name.eq_ignore_ascii_case(&p.name))
    {
        *old = p;
        return Ok(());
    }
    if list.len() >= MAX_USER {
        return Err("There are too many saved presets: delete one first.".into());
    }
    list.push(p);
    Ok(())
}

impl Shell {
    fn presets_file(&self) -> Option<std::path::PathBuf> {
        self.settings_path
            .as_ref()
            .map(|p| p.with_file_name(PRESETS_FILE))
    }

    /// All presets on offer: the built-in ones, then the saved ones.
    pub fn film_presets(&self) -> Vec<Preset> {
        let mut all = builtin();
        all.extend(self.video.user_presets.iter().cloned());
        all
    }

    /// Choose a preset by its place in [`Shell::film_presets`].
    pub fn film_preset_apply(&mut self, index: usize) {
        let all = self.film_presets();
        let Some(p) = all.get(index).cloned() else {
            return;
        };
        let usable = self.video.usable.clone().unwrap_or_default();
        apply(&mut self.video, &p, &|ext| {
            crate::videoui::choices(ext, &usable)
        });
        self.video.preset = Some(p.name);
        self.video.preset_state = self.video.choice_state();
        self.video.preset_note = None;
    }

    /// Save the choices under the typed name.
    pub fn film_preset_save(&mut self) {
        let offered = self.video_choices();
        let p = capture(&self.video.preset_name, &self.video, &offered);
        let name = p.name.clone();
        match put(&mut self.video.user_presets, p) {
            Ok(()) => {
                if let Some(f) = self.presets_file() {
                    save(&f, &self.video.user_presets);
                }
                self.video.preset = Some(name.clone());
                self.video.preset_state = self.video.choice_state();
                self.video.preset_note = Some(format!("Saved the preset {name}."));
            }
            Err(e) => self.video.preset_note = Some(e),
        }
    }

    /// Delete the saved preset in use (the built-in ones stay).
    pub fn film_preset_delete(&mut self) {
        let Some(name) = self.video.preset.clone() else {
            return;
        };
        let before = self.video.user_presets.len();
        self.video.user_presets.retain(|p| p.name != name);
        if self.video.user_presets.len() != before {
            if let Some(f) = self.presets_file() {
                save(&f, &self.video.user_presets);
            }
            self.video.preset = None;
            self.video.preset_note = Some(format!("Deleted the preset {name}."));
        }
    }

    /// The row of presets in the film part: a list to choose from, a name box and Save, Delete.
    pub fn film_presets_ui(&mut self, ui: &mut egui::Ui) {
        if !self.video.presets_loaded {
            self.video.presets_loaded = true;
            if let Some(f) = self.presets_file() {
                self.video.user_presets = load(&f);
            }
        }
        // a choice changed by hand after a preset is no longer that preset
        if self.video.preset.is_some() && self.video.preset_state != self.video.choice_state() {
            self.video.preset = None;
        }
        let all = self.film_presets();
        let mut pick = None;
        let mut save_now = false;
        let mut delete_now = false;
        ui.horizontal(|ui| {
            ui.label("Preset");
            let cur = self
                .video
                .preset
                .clone()
                .unwrap_or_else(|| "Custom".to_owned());
            let r = egui::ComboBox::from_id_salt("film_preset")
                .selected_text(cur)
                .show_ui(ui, |ui| {
                    let n_builtin = builtin().len();
                    for (i, p) in all.iter().enumerate() {
                        if i == n_builtin {
                            ui.separator();
                        }
                        let on = self.video.preset.as_deref() == Some(&p.name);
                        if ui.selectable_label(on, &p.name).clicked() {
                            pick = Some(i);
                        }
                    }
                });
            let r = crate::tips::on(r.response, "video:Film preset", "Film preset", None);
            r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Film preset"));
        });
        ui.horizontal(|ui| {
            let n = ui.add(
                egui::TextEdit::singleline(&mut self.video.preset_name)
                    .desired_width(150.0)
                    .hint_text("name"),
            );
            n.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Film preset name"));
            crate::tips::on(n, "video:Preset name", "Preset name", None);
            let can = !self.video.preset_name.trim().is_empty();
            let s = ui.add_enabled(can, egui::Button::new("Save preset"));
            s.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Save film preset"));
            if crate::tips::on(s, "video:Save preset", "Save preset", None).clicked() {
                save_now = true;
            }
            let mine = self
                .video
                .preset
                .as_ref()
                .is_some_and(|n| self.video.user_presets.iter().any(|p| &p.name == n));
            let d = ui.add_enabled(mine, egui::Button::new("Delete preset"));
            d.widget_info(|| WidgetInfo::labeled(WidgetType::Button, mine, "Delete film preset"));
            if crate::tips::on(d, "video:Delete preset", "Delete preset", None).clicked() {
                delete_now = true;
            }
        });
        if let Some(note) = &self.video.preset_note {
            ui.label(egui::RichText::new(note).weak());
        }
        if let Some(i) = pick {
            self.film_preset_apply(i);
        }
        if save_now {
            self.film_preset_save();
        }
        if delete_now {
            self.film_preset_delete();
        }
    }
}
