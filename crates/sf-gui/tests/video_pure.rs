#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The plain numbers of the film part of the Render window, without a window: which encoders a
//! container is offered, what is sent for a choice, the words for a size. (F15.2.)

use serde_json::json;
use sf_gui::videoui::{
    FORMATS, QUALITY, SIZES, VideoUi, choices, codec_table, encode_args, parse_progress,
    percent_words, size_words, temp_files,
};

fn names(v: &[(&str, &str)]) -> Vec<String> {
    v.iter().map(|(c, _)| (*c).to_owned()).collect()
}

fn have(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn a_container_is_offered_only_the_encoders_that_work_and_that_it_can_hold() {
    let usable = have(&["h264", "h264_nvenc", "hevc_nvenc", "vp9", "av1"]);
    // best first: the graphics card's before the processor's, in the order of the table
    assert_eq!(
        names(&choices("mp4", &usable)),
        ["h264_nvenc", "h264", "hevc_nvenc", "av1", "vp9"]
    );
    // a web film holds VP9 and AV1, never H.264
    assert_eq!(names(&choices("webm", &usable)), ["vp9", "av1"]);
    // a MOV holds H.264 and H.265
    assert_eq!(
        names(&choices("mov", &usable)),
        ["h264_nvenc", "h264", "hevc_nvenc"]
    );
    // an encoder that does not work here is not offered
    assert_eq!(names(&choices("mp4", &have(&["h264"]))), ["h264"]);
    assert!(choices("mp4", &[]).is_empty());
    // a GIF needs no encoder of the list
    assert_eq!(names(&choices("gif", &[])), ["gif"]);
    // an unknown ending has nothing
    assert!(choices("avi", &usable).is_empty());
}

#[test]
fn the_table_says_which_encoders_are_the_graphics_cards() {
    for ext in ["mp4", "mkv", "mov", "webm"] {
        for (codec, label, gpu) in codec_table(ext) {
            let is_nvenc_or_vaapi = codec.ends_with("_nvenc") || codec.ends_with("_vaapi");
            assert_eq!(*gpu, is_nvenc_or_vaapi, "{ext} {codec}");
            assert_eq!(label.contains("graphics card"), *gpu, "{ext} {codec}");
        }
    }
    // the graphics card's encoder of a codec comes before the processor's
    let mp4: Vec<&str> = codec_table("mp4").iter().map(|(c, _, _)| *c).collect();
    let at = |c: &str| mp4.iter().position(|x| *x == c).unwrap();
    assert!(at("h264_nvenc") < at("h264"));
    assert!(at("hevc_nvenc") < at("hevc"));
    assert!(at("av1_nvenc") < at("av1"));
}

#[test]
fn the_quality_goes_as_a_constant_quality_number_and_a_gif_has_none() {
    let mut ui = VideoUi::default();
    let mp4 = FORMATS.iter().position(|f| f.1 == "mp4").unwrap();
    let gif = FORMATS.iter().position(|f| f.1 == "gif").unwrap();
    ui.format = mp4;
    for (i, (_, crf)) in QUALITY.iter().enumerate() {
        ui.quality = i;
        let a = encode_args(&ui, "frames", "film.mp4", 24.0, "h264").unwrap();
        assert_eq!(a["crf"], json!(crf));
    }
    assert_eq!(
        QUALITY.iter().map(|q| q.1).collect::<Vec<_>>(),
        [28, 23, 18]
    );
    let a = encode_args(&ui, "frames", "film.mp4", 24.0, "h264").unwrap();
    assert_eq!(a["frames_dir"], json!("frames"));
    assert_eq!(a["output"], json!("film.mp4"));
    assert_eq!(a["fps"], json!(24.0));
    assert_eq!(a["codec"], json!("h264"));
    assert_eq!(a["overwrite"], json!(false));
    assert_eq!(a["fallback"], json!(true));
    assert!(a.get("audio").is_none());
    ui.format = gif;
    let a = encode_args(&ui, "frames", "film.gif", 10.0, "gif").unwrap();
    assert!(a.get("crf").is_none());
    ui.replace = true;
    assert_eq!(
        encode_args(&ui, "f", "o.gif", 10.0, "gif").unwrap()["overwrite"],
        json!(true)
    );
}

#[test]
fn a_sound_file_goes_with_its_volume_as_a_factor_and_its_fade_out() {
    let mut ui = VideoUi {
        audio: "  /music/theme.flac ".into(),
        volume_text: "50".into(),
        fade_text: "0,5".into(),
        ..Default::default()
    };
    let a = encode_args(&ui, "f", "o.mp4", 30.0, "h264").unwrap();
    assert_eq!(a["audio"][0]["path"], json!("/music/theme.flac"));
    assert_eq!(a["audio"][0]["volume"], json!(0.5));
    assert_eq!(a["audio"][0]["fade_out"], json!(0.5));
    // a volume that is not a number, or too loud, or a negative fade is refused with words
    for (v, f, word) in [
        ("loud", "0", "volume"),
        ("2000", "0", "volume"),
        ("100", "-1", "fade"),
    ] {
        ui.volume_text = v.into();
        ui.fade_text = f.into();
        let e = encode_args(&ui, "f", "o.mp4", 30.0, "h264").unwrap_err();
        assert!(e.contains(word), "{e}");
    }
    // no sound file: the volume and the fade are not looked at
    ui.audio.clear();
    ui.volume_text = "loud".into();
    assert!(encode_args(&ui, "f", "o.mp4", 30.0, "h264").is_ok());
}

#[test]
fn sizes_are_told_in_the_unit_a_person_reads() {
    assert_eq!(size_words(0), "0 bytes");
    assert_eq!(size_words(1023), "1023 bytes");
    assert_eq!(size_words(1536), "1.5 kB");
    assert_eq!(size_words(3 * 1024 * 1024 + 512 * 1024), "3.5 MB");
}

#[test]
fn the_sizes_are_the_six_on_offer_and_only_the_first_leaves_the_size_alone() {
    let names: Vec<&str> = SIZES.iter().map(|s| s.0).collect();
    assert_eq!(
        names,
        [
            "Same as the pictures",
            "1920 x 1080",
            "1280 x 720",
            "854 x 480",
            "1080 x 1080 (square)",
            "1080 x 1920 (vertical)"
        ]
    );
    // the numbers in the names are the numbers sent
    for (name, size) in SIZES {
        match size {
            None => assert_eq!(*name, "Same as the pictures"),
            Some((w, h)) => assert!(name.starts_with(&format!("{w} x {h}")), "{name}"),
        }
    }
    let mut ui = VideoUi::default();
    let a = encode_args(&ui, "f", "o.mp4", 30.0, "h264").unwrap();
    for k in ["width", "height", "pad", "round_size"] {
        assert!(a.get(k).is_none(), "{k} is not sent for the same size");
    }
    for (i, (_, size)) in SIZES.iter().enumerate().skip(1) {
        ui.size = i;
        let a = encode_args(&ui, "f", "o.mp4", 30.0, "h264").unwrap();
        let (w, h) = size.unwrap();
        assert_eq!(a["width"], json!(w));
        assert_eq!(a["height"], json!(h));
        // the shape of the pictures is kept with bars, and an odd size is rounded
        assert_eq!(a["pad"], json!(true));
        assert_eq!(a["round_size"], json!(true));
    }
    // a size outside the table does not panic
    ui.size = 99;
    assert!(encode_args(&ui, "f", "o.mp4", 30.0, "h264").is_ok());
}

#[test]
fn the_progress_bar_says_whole_percent_and_the_file_is_read_with_care() {
    assert_eq!(percent_words(0.0), "0 %");
    assert_eq!(percent_words(37.4), "37 %");
    assert_eq!(percent_words(37.5), "38 %");
    assert_eq!(percent_words(100.0), "100 %");
    assert_eq!(percent_words(250.0), "100 %", "never more than 100");
    assert_eq!(percent_words(-3.0), "0 %");
    let p = parse_progress(
        "{\"frame\":12,\"percent\":40.0,\"fps\":25.0,\"speed\":null,\"out_time_s\":0.5,\"state\":\"running\"}\n",
    )
    .unwrap();
    assert_eq!(
        (p.frame, p.percent, p.state.as_str()),
        (12, 40.0, "running")
    );
    assert_eq!(
        parse_progress("{\"percent\":140.0,\"state\":\"done\"}")
            .unwrap()
            .percent,
        100.0
    );
    // half a file, nothing, or something else is not progress
    assert!(parse_progress("{\"frame\":12,\"perc").is_none());
    assert!(parse_progress("").is_none());
    assert!(parse_progress("{\"frame\":1,\"state\":\"running\"}").is_none());
    assert!(parse_progress("{\"percent\":1.0}").is_none());
}

#[test]
fn the_temporary_files_are_in_the_given_folder_with_the_process_number_in_the_name() {
    let (p, c) = temp_files(std::path::Path::new("/some/project"), 4242);
    assert_eq!(
        p,
        std::path::Path::new("/some/project/.norseparacad-film-4242.progress.json")
    );
    assert_eq!(
        c,
        std::path::Path::new("/some/project/.norseparacad-film-4242.cancel")
    );
    let (p2, _) = temp_files(std::path::Path::new("/some/project"), 7);
    assert_ne!(p, p2, "two programs do not share a file");
}
