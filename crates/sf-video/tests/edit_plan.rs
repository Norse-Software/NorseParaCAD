#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Clip editing and overlays, planned: the filter graph, the timeline arithmetic, the split and
//! the checks. No ffmpeg is needed: the sources are described by a fixed table.

mod common;

use common::{png, scratch};
use sf_video::VideoError;
use sf_video::edit::{
    Clip, EditOptions, EditPlan, Layout, SourceInfo, Track, Transition, TransitionKind, split,
    timeline,
};
use sf_video::overlay::{
    Anchor, ColorCorrection, Logo, Overlay, SubtitleLine, Subtitles, TextBand, Watermark,
    parse_srt, quote_value,
};
use sf_video::plan::AudioInput;
use std::path::Path;

/// Every source is `secs` long, 640 x 360, with sound unless its name has "mute" in it.
fn table(secs: f64) -> impl FnMut(&Path) -> Result<SourceInfo, VideoError> {
    move |p: &Path| {
        Ok(SourceInfo {
            duration: secs,
            has_audio: !p.to_string_lossy().contains("mute"),
            size: Some((640, 360)),
        })
    }
}

fn clip(name: &str, a: f64, b: Option<f64>) -> Clip {
    let mut c = Clip::new(name);
    c.trim_start = a;
    c.trim_end = b;
    c
}

fn with(mut c: Clip, kind: TransitionKind, d: f64) -> Clip {
    c.transition = Some(Transition { kind, duration: d });
    c
}

fn opts(dir: &Path, tracks: Vec<Track>) -> EditOptions {
    let mut e = EditOptions::new(tracks, dir.join("out.mp4"));
    e.fps = 10.0;
    e
}

fn plan(e: &EditOptions) -> EditPlan {
    EditPlan::new(e, &mut table(5.0)).unwrap()
}

fn err(e: &EditOptions) -> String {
    EditPlan::new(e, &mut table(5.0)).unwrap_err().message
}

#[test]
fn trimmed_clips_with_a_cut_have_the_summed_length_and_the_seek_arguments() {
    let d = scratch("ed-cut");
    let e = opts(
        &d,
        vec![Track::new(vec![
            clip("a.mp4", 1.0, Some(3.0)),
            clip("b.mp4", 0.0, Some(1.5)),
        ])],
    );
    let p = plan(&e);
    // 2 s + 1.5 s at 10 a second
    assert_eq!(p.timeline.frames, 35);
    assert!((p.plan.duration - 3.5).abs() < 1e-9);
    let a = &p.plan.args;
    let i = a.iter().position(|x| x == "a.mp4").unwrap();
    assert_eq!(&a[i - 5..i], ["-ss", "1", "-t", "2", "-i"]);
    let j = a.iter().position(|x| x == "b.mp4").unwrap();
    assert_eq!(&a[j - 3..j], ["-t", "1.5", "-i"]);
    assert!(
        p.graph.contains(
            "[0:v]setpts=PTS-STARTPTS,fps=10,tpad=stop=-1:stop_mode=clone,trim=end_frame=20,"
        ),
        "{}",
        p.graph
    );
    assert!(p.graph.contains("[v0_0][v0_1]concat=n=2:v=1:a=0[m1]"));
    assert!(p.graph.contains("[a0_0][a0_1]concat=n=2:v=0:a=1[am1]"));
    assert!(p.graph.contains("[m1]trim=end_frame=35[base]"));
    assert!(
        p.graph
            .contains("[am1]apad=whole_dur=3.5,atrim=end=3.5[aout]")
    );
    assert!(p.plan.has_audio);
    assert_eq!(p.plan.size, Some((640, 360)));
    // the placed clips
    let c = &p.timeline.clips;
    assert_eq!((c[0].start, c[0].end), (0.0, 2.0));
    assert_eq!((c[1].start, c[1].end), (2.0, 3.5));
}

#[test]
fn a_crossfade_overlaps_the_clips_and_sets_the_offset() {
    let d = scratch("ed-xf");
    let e = opts(
        &d,
        vec![Track::new(vec![
            clip("a.mp4", 0.0, Some(2.0)),
            with(
                clip("b.mp4", 0.0, Some(2.0)),
                TransitionKind::Crossfade,
                1.0,
            ),
            with(
                clip("c.mp4", 0.0, Some(2.0)),
                TransitionKind::FadeBlack,
                0.5,
            ),
        ])],
    );
    let p = plan(&e);
    // 20 + 20 + 20 pictures less 10 and 5 of overlap
    assert_eq!(p.timeline.frames, 45);
    assert!(
        p.graph
            .contains("[v0_0][v0_1]xfade=transition=fade:duration=1:offset=1[m1]"),
        "{}",
        p.graph
    );
    // the second offset: 30 pictures so far, less 5
    assert!(p.graph.contains(&format!(
        "[m1][v0_2]xfade=transition=custom:expr={}:duration=0.5:offset=2.5[m2]",
        quote_value(sf_video::edit::FADE_BLACK)
    )));
    assert!(
        p.graph
            .contains("[a0_0][a0_1]acrossfade=d=1:c1=tri:c2=tri[am1]")
    );
    let c = &p.timeline.clips;
    assert_eq!((c[1].start, c[1].end, c[1].overlap), (1.0, 3.0, 10));
    assert_eq!((c[2].start, c[2].end, c[2].overlap), (2.5, 4.5, 5));
}

#[test]
fn transitions_are_checked() {
    let d = scratch("ed-xf-bad");
    let first = opts(
        &d,
        vec![Track::new(vec![with(
            clip("a.mp4", 0.0, Some(2.0)),
            TransitionKind::Crossfade,
            1.0,
        )])],
    );
    assert!(err(&first).contains("first clip"), "{}", err(&first));
    let long = opts(
        &d,
        vec![Track::new(vec![
            clip("a.mp4", 0.0, Some(1.0)),
            with(
                clip("b.mp4", 0.0, Some(3.0)),
                TransitionKind::Crossfade,
                1.0,
            ),
        ])],
    );
    assert!(err(&long).contains("as long as a clip"), "{}", err(&long));
    // a cut into the first clip is fine
    let cut = opts(
        &d,
        vec![Track::new(vec![with(
            clip("a.mp4", 0.0, Some(1.0)),
            TransitionKind::Cut,
            1.0,
        )])],
    );
    assert_eq!(plan(&cut).timeline.frames, 10);
}

#[test]
fn trims_are_checked_against_the_source() {
    let d = scratch("ed-trim-bad");
    let past = opts(&d, vec![Track::new(vec![clip("a.mp4", 1.0, Some(6.0))])]);
    assert!(err(&past).contains("after the end"), "{}", err(&past));
    let back = opts(&d, vec![Track::new(vec![clip("a.mp4", 3.0, Some(2.0))])]);
    assert!(err(&back).contains("must come after"), "{}", err(&back));
    let empty = opts(&d, vec![]);
    assert!(err(&empty).contains("main track"));
    // no trim_end: to the end of the source (5 s)
    let all = opts(&d, vec![Track::new(vec![clip("a.mp4", 1.0, None)])]);
    assert_eq!(plan(&all).timeline.frames, 40);
}

#[test]
fn a_still_picture_is_looped_for_its_seconds() {
    let d = scratch("ed-still");
    let title = d.join("title.png");
    std::fs::write(&title, png(4, 4, [10, 20, 30])).unwrap();
    let mut t = Clip::new(&title);
    t.trim_end = Some(1.5);
    let e = opts(&d, vec![Track::new(vec![t, clip("a.mp4", 0.0, Some(1.0))])]);
    let p = plan(&e);
    assert_eq!(p.timeline.frames, 25);
    let a = &p.plan.args;
    let i = a
        .iter()
        .position(|x| *x == title.display().to_string())
        .unwrap();
    assert_eq!(
        &a[i - 7..i],
        ["-loop", "1", "-framerate", "10", "-t", "1.5", "-i"]
    );
    // the picture has no sound: silence of its length is put in its place
    assert!(
        p.graph
            .contains("anullsrc=r=48000:cl=stereo,atrim=end=1.5,"),
        "{}",
        p.graph
    );
}

#[test]
fn an_upper_track_is_laid_on_at_its_start_with_scale_and_opacity() {
    let d = scratch("ed-pip");
    let mut up = Track::new(vec![{
        let mut c = clip("pip.mp4", 0.0, Some(1.0));
        c.start = Some(0.5);
        c
    }]);
    up.layout = Some(Layout {
        anchor: Anchor::TopLeft,
        margin: 8,
        scale: 0.25,
        opacity: 0.5,
    });
    up.volume = 0.5;
    let e = opts(
        &d,
        vec![Track::new(vec![clip("a.mp4", 0.0, Some(2.0))]), up],
    );
    let p = plan(&e);
    assert_eq!(p.timeline.frames, 20);
    assert!(
        p.graph.contains(
            "scale=160:-2:flags=lanczos,setsar=1,format=rgba,colorchannelmixer=aa=0.5,setpts=PTS+0.5/TB[v1_0]"
        ),
        "{}",
        p.graph
    );
    assert!(p.graph.contains(&format!(
        "[v0_0][v1_0]overlay=x=8:y=8:eof_action=pass:format=auto:enable={}[u1_0]",
        quote_value("between(t,0.5,1.45)")
    )));
    // its sound is delayed to its start and mixed with the main track
    assert!(
        p.graph.contains("volume=0.5,adelay=500:all=1[a1_0]"),
        "{}",
        p.graph
    );
    assert!(
        p.graph
            .contains("[a0_0][a1_0]amix=inputs=2:duration=longest:normalize=0,")
    );
    let c = &p.timeline.clips[1];
    assert_eq!((c.track, c.start, c.end), (1, 0.5, 1.5));
}

#[test]
fn a_clip_on_an_upper_track_after_the_film_is_refused() {
    let d = scratch("ed-pip-late");
    let mut c = clip("pip.mp4", 0.0, Some(1.0));
    c.start = Some(3.0);
    let e = opts(
        &d,
        vec![
            Track::new(vec![clip("a.mp4", 0.0, Some(2.0))]),
            Track::new(vec![c]),
        ],
    );
    assert!(err(&e).contains("after the film ends"), "{}", err(&e));
}

#[test]
fn the_mixer_mutes_and_sets_volumes_and_adds_sound_tracks() {
    let d = scratch("ed-mix");
    let music = d.join("music.wav");
    std::fs::write(&music, b"x").unwrap();
    let mut a = clip("a.mp4", 0.0, Some(2.0));
    a.volume = 2.0;
    let mut main = Track::new(vec![a]);
    main.volume = 0.5;
    let mut e = opts(&d, vec![main.clone()]);
    let p = plan(&e);
    // 2 x 0.5 = 1: no volume filter
    assert!(!p.graph.contains("volume="), "{}", p.graph);
    main.volume = 0.25;
    e.tracks = vec![main.clone()];
    assert!(plan(&e).graph.contains(",volume=0.5[a0_0]"));
    // muted, no other sound: no sound in the film
    main.mute = true;
    e.tracks = vec![main];
    let p = plan(&e);
    assert!(!p.plan.has_audio);
    assert!(!p.plan.args.iter().any(|x| x == "[aout]"));
    // a sound track alone
    let mut m = AudioInput::new(&music);
    m.volume = 0.8;
    e.audio = vec![m];
    let p = plan(&e);
    assert!(p.plan.has_audio);
    assert!(
        p.graph.contains("[1:a]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,volume=0.8[t0];[t0]apad=whole_dur=2,atrim=end=2[aout]"),
        "{}",
        p.graph
    );
    // clips without sound on the main track: silence only when another clip has sound
    let e2 = opts(&d, vec![Track::new(vec![clip("mute.mp4", 0.0, Some(1.0))])]);
    assert!(!plan(&e2).plan.has_audio);
}

#[test]
fn colour_correction_per_clip_and_for_the_film() {
    let d = scratch("ed-color");
    let mut a = clip("a.mp4", 0.0, Some(1.0));
    a.color = Some(ColorCorrection {
        brightness: 0.1,
        contrast: 1.2,
        saturation: 0.0,
    });
    let mut e = opts(&d, vec![Track::new(vec![a])]);
    e.color = Some(ColorCorrection {
        brightness: -0.05,
        ..ColorCorrection::default()
    });
    let p = plan(&e);
    assert!(
        p.graph
            .contains("trim=end_frame=10,eq=brightness=0.1:contrast=1.2:saturation=0,scale=")
    );
    assert!(
        p.graph
            .contains("[v0_0]trim=end_frame=10,eq=brightness=-0.05:contrast=1:saturation=1[base]")
    );
    // neutral: no filter
    e.color = Some(ColorCorrection::default());
    assert!(plan(&e).graph.contains("[v0_0]trim=end_frame=10[base]"));
    e.color = Some(ColorCorrection {
        contrast: 4.0,
        ..ColorCorrection::default()
    });
    assert!(
        err(&e).contains("contrast 4 must be from 0 to 3"),
        "{}",
        err(&e)
    );
}

#[test]
fn overlays_draw_in_order_with_their_inputs_after_the_sound() {
    let d = scratch("ed-ov");
    let logo = d.join("logo.png");
    std::fs::write(&logo, png(8, 8, [255, 0, 0])).unwrap();
    let music = d.join("m.wav");
    std::fs::write(&music, b"x").unwrap();
    let font = d.join("f.ttf");
    std::fs::write(&font, b"x").unwrap();
    let mut e = opts(&d, vec![Track::new(vec![clip("a.mp4", 0.0, Some(2.0))])]);
    e.audio = vec![AudioInput::new(&music)];
    e.overlays = vec![
        Overlay::Logo(Logo {
            path: logo.clone(),
            anchor: Anchor::BottomRight,
            margin: 4,
            scale: 0.1,
            opacity: 0.5,
            start: Some(0.5),
            end: None,
        }),
        Overlay::TextBand(TextBand {
            text: "Part 1: the box".into(),
            position: sf_video::overlay::BandPosition::Bottom,
            height: 0.1,
            band_color: "#102030".into(),
            band_opacity: 0.6,
            text_color: "#FFFFFF".into(),
            font_size: None,
            font_file: Some(font.clone()),
            start: None,
            end: Some(1.0),
        }),
        Overlay::Subtitles(Subtitles {
            lines: vec![SubtitleLine {
                start: 0.2,
                end: 0.8,
                text: "It's 5:30, ok".into(),
            }],
            srt: None,
            font_size: Some(20),
            text_color: "#ffff00".into(),
            box_opacity: 0.0,
            bottom_margin: 0.05,
            font_file: Some(font.clone()),
        }),
        Overlay::Watermark(Watermark {
            text: Some("DRAFT".into()),
            path: None,
            anchor: Anchor::Center,
            margin: 0,
            opacity: 0.25,
            scale: 0.2,
            font_size: Some(40),
            text_color: "#ffffff".into(),
            font_file: Some(font.clone()),
        }),
    ];
    let p = plan(&e);
    let g = &p.graph;
    // inputs: the clip 0, the music 1, the logo 2
    let a = &p.plan.args;
    let li = a
        .iter()
        .position(|x| *x == logo.display().to_string())
        .unwrap();
    let mi = a
        .iter()
        .position(|x| *x == music.display().to_string())
        .unwrap();
    assert!(mi < li);
    assert!(
        g.contains("[2:v]scale=64:-2:flags=lanczos,format=rgba,colorchannelmixer=aa=0.5[img2]"),
        "{g}"
    );
    assert!(g.contains(&format!(
        "[base][img2]overlay=x=W-w-4:y=H-h-4:format=auto:enable={}[ov1]",
        quote_value("between(t,0.5,1e9)")
    )));
    // band 36 px high at the bottom of 360, text 19 px (11/20 of the band)
    assert!(g.contains(&format!(
        "[ov1]drawbox=x=0:y=324:w=640:h=36:color=0x102030@0.6:t=fill:enable={en},drawtext=fontfile={f}:expansion=none:text={t}:fontsize=19:fontcolor=0xffffff@1:x=(w-text_w)/2:y=324+(36-text_h)/2:enable={en}[ov2]",
        en = quote_value("between(t,0,1)"),
        f = quote_value(&font.display().to_string()),
        t = quote_value("Part 1: the box"),
    )), "{g}");
    assert!(g.contains(&format!(
        "[ov2]drawtext=fontfile={f}:expansion=none:text={t}:fontsize=20:fontcolor=0xffff00@1:x=(w-text_w)/2:y=h-text_h-18:enable={en}[ov3]",
        f = quote_value(&font.display().to_string()),
        t = quote_value("It's 5:30, ok"),
        en = quote_value("between(t,0.2,0.8)"),
    )), "{g}");
    assert!(g.contains(":fontsize=40:fontcolor=0xffffff@0.25:x=(w-text_w)/2:y=(h-text_h)/2[ov]"));
    assert!(g.contains("[ov]format=yuv420p[vout]"));
}

#[test]
fn overlays_are_checked() {
    let d = scratch("ed-ov-bad");
    let mut e = opts(&d, vec![Track::new(vec![clip("a.mp4", 0.0, Some(2.0))])]);
    e.overlays = vec![Overlay::Logo(Logo {
        path: d.join("nope.png"),
        anchor: Anchor::TopRight,
        margin: 0,
        scale: 0.1,
        opacity: 1.0,
        start: None,
        end: None,
    })];
    assert!(err(&e).contains("Overlay 1 (logo)"), "{}", err(&e));
    let font = d.join("f.ttf");
    std::fs::write(&font, b"x").unwrap();
    e.overlays = vec![Overlay::Subtitles(Subtitles {
        lines: vec![SubtitleLine {
            start: 3.0,
            end: 4.0,
            text: "late".into(),
        }],
        srt: None,
        font_size: None,
        text_color: "#ffffff".into(),
        box_opacity: 0.5,
        bottom_margin: 0.06,
        font_file: Some(font.clone()),
    })];
    assert!(err(&e).contains("line 1"), "{}", err(&e));
    e.overlays = vec![Overlay::Watermark(Watermark {
        text: Some("x".into()),
        path: None,
        anchor: Anchor::Center,
        margin: 0,
        opacity: 0.3,
        scale: 0.2,
        font_size: None,
        text_color: "red".into(),
        font_file: Some(font),
    })];
    assert!(err(&e).contains("#rrggbb"), "{}", err(&e));
}

#[test]
fn the_json_form_reads_with_kinds_and_defaults() {
    let v = serde_json::json!({
        "tracks": [{"clips": [{"path": "a.mp4", "trim_end": 2},
                              {"path": "b.mp4", "transition": {"kind": "fade_black"}}]}],
        "overlays": [{"kind": "logo", "path": "l.png"},
                     {"kind": "subtitles", "lines": [{"start": 0, "end": 1, "text": "hi"}]},
                     {"kind": "watermark", "text": "x"}],
        "output": "o.mp4"
    });
    let e: EditOptions = serde_json::from_value(v).unwrap();
    assert_eq!(e.fps, 30.0);
    let t = e.tracks[0].clips[1].transition.unwrap();
    assert_eq!((t.kind, t.duration), (TransitionKind::FadeBlack, 0.5));
    match &e.overlays[0] {
        Overlay::Logo(l) => assert_eq!(
            (l.anchor, l.scale, l.opacity),
            (Anchor::TopRight, 0.15, 1.0)
        ),
        o => panic!("{o:?}"),
    }
    match &e.overlays[2] {
        Overlay::Watermark(w) => assert_eq!((w.anchor, w.opacity), (Anchor::BottomRight, 0.3)),
        o => panic!("{o:?}"),
    }
    let bad = serde_json::json!({"tracks": [], "output": "o.mp4", "overlays": [{"kind": "logo", "path": "l.png", "colour": 1}]});
    assert!(serde_json::from_value::<EditOptions>(bad).is_err());
}

#[test]
fn split_cuts_a_clip_on_a_picture_and_keeps_the_length() {
    let d = scratch("ed-split");
    let mut e = opts(
        &d,
        vec![Track::new(vec![
            clip("a.mp4", 1.0, Some(4.0)),
            with(
                clip("b.mp4", 0.0, Some(2.0)),
                TransitionKind::Crossfade,
                0.5,
            ),
        ])],
    );
    let infos = vec![vec![
        SourceInfo {
            duration: 5.0,
            has_audio: true,
            size: Some((64, 48))
        };
        2
    ]];
    let before = timeline(&e, &infos).unwrap();
    // 1.24 s falls on picture 12
    let k = split(&mut e, &infos, 0, 1.24).unwrap();
    assert_eq!(k, 1);
    let c = &e.tracks[0].clips;
    assert_eq!(c.len(), 3);
    assert_eq!((c[0].trim_start, c[0].trim_end), (1.0, Some(2.2)));
    assert_eq!((c[1].trim_start, c[1].trim_end), (2.2, Some(4.0)));
    assert_eq!(c[1].transition, None);
    assert_eq!(c[2].transition.unwrap().kind, TransitionKind::Crossfade);
    let infos3 = vec![vec![infos[0][0]; 3]];
    let after = timeline(&e, &infos3).unwrap();
    assert_eq!(after.frames, before.frames);
    // inside the crossfade (2.5 to 3 s) it is refused
    let mut e2 = e.clone();
    assert!(
        split(&mut e2, &infos3, 0, 2.8)
            .unwrap_err()
            .message
            .contains("inside a transition")
    );
    assert!(
        split(&mut e2, &infos3, 0, 9.0)
            .unwrap_err()
            .message
            .contains("No clip")
    );
}

#[test]
fn srt_files_are_read() {
    let l = parse_srt(
        "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\nHello\r\nthere\r\n\r\n2\r\n00:01:00,250 --> 00:01:01,000 X1:0\r\nBye\r\n",
    )
    .unwrap();
    assert_eq!(l.len(), 2);
    assert_eq!(
        (l[0].start, l[0].end, l[0].text.as_str()),
        (1.0, 2.5, "Hello\nthere")
    );
    assert_eq!((l[1].start, l[1].end), (60.25, 61.0));
    assert!(parse_srt("1\nno time\n").is_err());
}

#[test]
fn values_are_quoted_for_both_parsers() {
    assert_eq!(quote_value("a"), "\\'a\\'");
    assert_eq!(quote_value("x,y"), "\\'x\\,y\\'");
    assert_eq!(quote_value("it's"), "\\'it\\'\\\\\\'\\'s\\'");
    assert_eq!(quote_value("[a];b"), "\\'\\[a\\]\\;b\\'");
}

#[test]
fn the_edit_needs_a_film_container_and_a_known_size() {
    let d = scratch("ed-misc");
    let mut e = opts(&d, vec![Track::new(vec![clip("a.mp4", 0.0, Some(1.0))])]);
    e.output = d.join("o.gif");
    assert!(err(&e).contains("mp4, mkv, webm or mov"));
    e.output = d.join("o.mp4");
    e.width = Some(321);
    let p = plan(&e);
    // 321 x 181 (shape of 640 x 360, rounded) up to even
    assert_eq!(p.plan.size, Some((322, 182)));
    assert!(p.plan.warnings[0].contains("rounded up"));
    e.width = None;
    let none = EditPlan::new(&e, &mut |_: &Path| {
        Ok(SourceInfo {
            duration: 5.0,
            has_audio: false,
            size: None,
        })
    });
    assert!(none.unwrap_err().message.contains("width and height"));
}

// ------------------------------------------------------------------ overlays on a picture folder

fn frames_rig(label: &str, n: u32) -> (std::path::PathBuf, std::path::PathBuf) {
    let d = scratch(label);
    let f = d.join("frames");
    std::fs::create_dir_all(&f).unwrap();
    for k in 1..=n {
        std::fs::write(f.join(format!("frame_{k:04}.png")), png(64, 48, [1, 2, 3])).unwrap();
    }
    (d, f)
}

fn logo_at(path: &Path, anchor: Anchor) -> Overlay {
    Overlay::Logo(Logo {
        path: path.to_owned(),
        anchor,
        margin: 0,
        scale: 0.25,
        opacity: 1.0,
        start: None,
        end: None,
    })
}

#[test]
fn a_picture_folder_film_takes_colour_and_overlays() {
    use sf_video::plan::{Codec, Options, Plan};
    let (d, f) = frames_rig("ov-frames", 5);
    let logo = d.join("logo.png");
    std::fs::write(&logo, png(8, 8, [255, 0, 0])).unwrap();
    // colour alone stays a simple -vf chain
    let mut o = Options::new(&f, d.join("o.mp4"));
    o.color = Some(ColorCorrection {
        saturation: 0.0,
        ..ColorCorrection::default()
    });
    let p = Plan::new(&o).unwrap();
    let vf = p.args.iter().position(|x| x == "-vf").unwrap();
    assert_eq!(p.args[vf + 1], "eq=brightness=0:contrast=1:saturation=0");
    // a logo: the picture is an input after the sound, the graph ends in [vout]
    let music = d.join("m.wav");
    std::fs::write(&music, b"x").unwrap();
    o.audio = vec![AudioInput::new(&music)];
    o.width = Some(128);
    o.overlays = vec![logo_at(&logo, Anchor::TopLeft)];
    let p = Plan::new(&o).unwrap();
    let a = &p.args;
    assert!(!a.iter().any(|x| x == "-vf"));
    let fc = a.iter().position(|x| x == "-filter_complex").unwrap();
    assert_eq!(
        &a[fc - 2..fc],
        ["-i".to_owned(), logo.display().to_string()]
    );
    assert_eq!(
        a[fc + 1],
        "[0:v]scale=128:-2:flags=lanczos,eq=brightness=0:contrast=1:saturation=0[pre];\
         [2:v]scale=32:-2:flags=lanczos,format=rgba[img2];\
         [pre][img2]overlay=x=0:y=0:format=auto[ov];[ov]null[vout];\
         [1:a]anull[a1];[a1]apad=whole_dur=0.167,atrim=end=0.167[aout]"
    );
    assert_eq!(&a[fc + 2..fc + 6], ["-map", "[vout]", "-map", "[aout]"]);
    // a gif gets its palette after the overlays
    let mut g = Options::new(&f, d.join("o.gif"));
    g.overlays = vec![logo_at(&logo, Anchor::Center)];
    let p = Plan::new(&g).unwrap();
    let fc = p.args.iter().position(|x| x == "-filter_complex").unwrap();
    assert!(p.args[fc + 1].starts_with("[0:v]null[pre];[1:v]scale=16:-2"));
    assert!(p.args[fc + 1].ends_with(
        "[ov]split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=5[vout]"
    ));
    // copy cannot be drawn on
    let mut c = Options::new(&f, d.join("o.mkv"));
    c.codec = Some(Codec::Copy);
    c.overlays = vec![logo_at(&logo, Anchor::Center)];
    assert!(
        Plan::new(&c)
            .unwrap_err()
            .message
            .contains("no colour correction or overlays")
    );
}
