use image::{Rgba, RgbaImage};
use serde_json::Value;
use std::process::{Command, Output};

const SOURCE: &str = "tests/fixtures/before.png";
const AFTER: &str = "tests/fixtures/after.png";
fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agent-snip"))
        .args(args)
        .env("AGENT", "1")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .unwrap()
}
fn json(args: &[&str]) -> Value {
    let o = run(args);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}
#[test]
fn sizing_and_crops() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("out.png");
    let out = p.to_str().unwrap();
    let v = json(&[
        "image",
        "fit",
        SOURCE,
        "--dpi-scale",
        "2",
        "--max-edge",
        "110",
        "-o",
        out,
    ]);
    assert_eq!(v["original"], serde_json::json!([440, 240]));
    assert_eq!(v["height"], 60);
    assert_eq!(v["scale"], 0.25);
    assert_eq!(v["estimated_tokens"], 12);
    let tall = d.path().join("tall.png");
    RgbaImage::from_pixel(8, 80, Rgba([0, 0, 0, 255]))
        .save(&tall)
        .unwrap();
    let v = json(&[
        "image",
        "fit",
        tall.to_str().unwrap(),
        "--max-edge",
        "4",
        "--tile-height",
        "16",
        "--overlap",
        "4",
        "-o",
        out,
    ]);
    assert_eq!(v["height"], 40);
    assert_eq!(v["tiles"][2]["y"], 24);
    let v = json(&[
        "image",
        "crop",
        SOURCE,
        "--box",
        "20,102,12,12",
        "--nearest",
        "--zoom",
        "3",
        "-o",
        out,
    ]);
    assert_eq!(v["width"], 36);
    let orig = image::open(SOURCE).unwrap().into_rgba8();
    let crop = image::open(out).unwrap().into_rgba8();
    for (x, y, px) in crop.enumerate_pixels() {
        assert_eq!(*px, orig[(20 + x / 3, 102 + y / 3)])
    }
    for filter in ["triangle", "lanczos3"] {
        json(&[
            "image", "crop", SOURCE, "--box", "2,2,3,3", "--zoom", "2", "--filter", filter, "-o",
            out,
        ]);
    }
}
#[test]
fn overlays_and_order() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("sample.png");
    let src = p.to_str().unwrap();
    std::fs::copy(SOURCE, src).unwrap();
    let v = json(&["image", "grid", src, "--step", "50"]);
    assert_eq!(v["width"], 475);
    let spec = d.path().join("ops.json");
    std::fs::write(
        &spec,
        r##"[{"tool":"color","value":"#12ff00"},{"tool":"box","value":"125,125,20,20"}]"##,
    )
    .unwrap();
    json(&[
        "image",
        "mark",
        src,
        "--box",
        "10,10,20,20",
        "--color",
        "blue",
        "--box",
        "60,60,20,20",
        "--circle",
        "30,30,40,40",
        "--arrow",
        "100,10,120,20",
        "--step",
        "200,60",
        "--step",
        "240,60",
        "--text",
        "14,50,check",
        "--blur",
        "320,170,40,30",
        "--spec",
        spec.to_str().unwrap(),
    ]);
    let marked = image::open(d.path().join("sample.marked.png"))
        .unwrap()
        .into_rgba8();
    for (x, y, rgb) in [
        (12, 10, [230, 57, 70]),
        (75, 60, [40, 101, 219]),
        (132, 125, [18, 255, 0]),
    ] {
        assert_eq!(marked[(x, y)].0[..3], rgb)
    }
    assert_eq!(marked[(320, 170)], marked[(330, 180)]);
}
#[test]
fn differences_and_measurements() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("diff.png");
    let out = p.to_str().unwrap();
    let v = json(&[
        "image",
        "diff",
        SOURCE,
        SOURCE,
        "-o",
        out,
        "--max-failed-pixels",
        "0",
    ]);
    assert_eq!(v["analysis"]["diffCount"], 0);
    let o = run(&[
        "image",
        "diff",
        SOURCE,
        AFTER,
        "--stack",
        "--crops-dir",
        d.path().to_str().unwrap(),
        "--max-failed-pixels",
        "0",
        "-o",
        out,
    ]);
    assert_eq!(o.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v["crops"].as_array().unwrap().len() >= 2);
    for r in v["analysis"]["regions"].as_array().unwrap() {
        assert!(r["pixelCount"].as_u64().unwrap() > 0);
        assert!(r["changeType"].is_string())
    }
    assert_eq!(
        json(&["image", "probe", "--contrast", "#000000", "#ffffff"])["contrast"],
        21.0
    );
    assert_eq!(
        json(&["image", "probe", "--contrast", "#000000,#ffffff"])["contrast"],
        21.0
    );
    let o = run(&["image", "probe", "--contrast", "#000000"]);
    assert_ne!(o.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&o.stderr).contains("exactly two"));
    let v = json(&["image", "probe", SOURCE, "--at", "0,0"]);
    assert_eq!(v["hex"], "#1E3047");
    let v = json(&["image", "probe", SOURCE, "--box", "0,0,400,45"]);
    assert_eq!(v["background"], "#1E3047");
    assert!(v["horizontal_span"][0].as_u64().unwrap() > 0);
    assert!(json(&["image", "probe", SOURCE, "--box", "0,0,1,1"])["vertical_span"].is_null());
}
#[test]
fn diff_excludes_antialiased_edges_from_regions() {
    let d = tempfile::tempdir().unwrap();
    let before = d.path().join("before.png");
    let after = d.path().join("after.png");
    let out = d.path().join("diff.png");
    for (path, edge, added) in [(&before, 64, false), (&after, 192, true)] {
        RgbaImage::from_fn(160, 64, |x, y| {
            let gray = if (90..120).contains(&x) && (20..44).contains(&y) {
                match (added, x < 105) {
                    (false, true) => 255,
                    (true, false) => 128,
                    _ => 0,
                }
            } else if x < 20 {
                255
            } else if x == 20 {
                edge
            } else {
                0
            };
            Rgba([gray, gray, gray, 255])
        })
        .save(path)
        .unwrap();
    }
    let v = json(&[
        "image",
        "diff",
        before.to_str().unwrap(),
        after.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(v["analysis"]["diffCount"], 720);
    let regions = v["analysis"]["regions"].as_array().unwrap();
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0]["pixelCount"], 720);

    let pixels_only = json(&[
        "image",
        "diff",
        before.to_str().unwrap(),
        after.to_str().unwrap(),
        "--pixels-only",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(pixels_only["analysis"], v["analysis"]);
    let mut rendered = image::open(out).unwrap().into_rgba8();
    let diff_panel = image::imageops::crop(&mut rendered, 320, 28, 160, 64).to_image();
    for (x, y, pixel) in diff_panel.enumerate_pixels() {
        let expected = if (90..120).contains(&x) && (20..44).contains(&y) {
            if x < 105 { 252 } else { 203 }
        } else {
            0
        };
        assert_eq!(*pixel, Rgba([expected, expected, expected, 255]));
    }
}
#[test]
fn diff_matches_moved_content_and_preserves_edits() {
    let d = tempfile::tempdir().unwrap();
    let before = d.path().join("before.png");
    let after = d.path().join("after.png");
    let out = d.path().join("diff.png");
    let before_path = before.to_str().unwrap();
    let after_path = after.to_str().unwrap();
    let out_path = out.to_str().unwrap();
    let black = Rgba([0, 0, 0, 255]);
    let white = Rgba([255, 255, 255, 255]);
    let red = Rgba([255, 0, 0, 255]);
    let mut a = RgbaImage::from_pixel(112, 80, black);
    let mut b = a.clone();
    for y in 12..26 {
        for x in 12..28 {
            a[(x, y)] = white;
            b[(x + 36, y + 18)] = white;
        }
    }
    b[(14, 14)] = red;
    b[(49, 31)] = red;
    a.save(&before).unwrap();
    b.save(&after).unwrap();

    let args = [
        "image",
        "diff",
        before_path,
        after_path,
        "--match-moves",
        "--pixels-only",
        "-o",
        out_path,
    ];
    let result = json(&args);
    assert_eq!(result["moves"].as_array().unwrap().len(), 1);
    assert_eq!(result["moves"][0]["dx"], 36);
    assert_eq!(result["moves"][0]["dy"], 18);
    assert_eq!(result["rawDiffCount"], 448);
    assert_eq!(result["analysis"]["diffCount"], 3);
    let output = image::open(&out).unwrap().into_rgba8();
    assert_eq!(output[(224 + 12, 28 + 12)], black);
    assert_eq!(output[(224 + 48, 28 + 30)], black);
    assert!(output[(224 + 14, 28 + 14)][0] >= 155);
    assert!(output[(224 + 49, 28 + 31)][0] >= 155);

    let budget = run(&[args.as_slice(), &["--max-failed-pixels", "3"]].concat());
    assert_eq!(budget.status.code(), Some(1));

    b[(14, 14)] = black;
    b[(49, 31)] = white;
    b.save(&after).unwrap();
    let moved_only = json(&args);
    assert_eq!(moved_only["moves"].as_array().unwrap().len(), 1);
    assert_eq!(moved_only["analysis"]["diffCount"], 0);

    json(&[
        "image",
        "diff",
        before_path,
        after_path,
        "--match-moves",
        "-o",
        out_path,
    ]);
    let output = image::open(&out).unwrap().into_rgba8();
    let cyan = Rgba([52, 196, 235, 255]);
    assert_eq!(output[(224 + 56, 28 + 30)], cyan);
    assert_eq!(output[(224 + 56, 28 + 31)], cyan);
    assert_ne!(output[(224 + 56, 28 + 32)], cyan);

    for y in 12..26 {
        for x in 12..28 {
            b[(x + 65, y + 18)] = white;
        }
    }
    b.save(&after).unwrap();
    let ambiguous = json(&args);
    assert!(ambiguous["moves"].as_array().unwrap().is_empty());
    assert_eq!(
        ambiguous["analysis"]["diffCount"],
        ambiguous["rawDiffCount"]
    );
}

#[test]
fn error_paths_and_modes() {
    for args in [
        vec!["image", "crop", SOURCE, "--box", "439,0,2,3"],
        vec!["image", "fit", SOURCE, "--scale", "NaN"],
        vec!["image", "grid", SOURCE, "--step", "0"],
        vec!["image", "mark", SOURCE, "--color", "bad"],
        vec!["image", "probe", SOURCE, "--at", "999,2"],
        vec!["image", "mark", SOURCE, "--blur", "0,0,-1,2"],
        vec![
            "image",
            "fit",
            SOURCE,
            "--tile-height",
            "4",
            "--overlap",
            "4",
        ],
        vec!["skill", "nonsense"],
    ] {
        assert!(!run(&args).status.success(), "{args:?}");
    }
    #[cfg(target_os = "linux")]
    for args in [vec!["screen", "capture"], vec!["window", "list"]] {
        let o = run(&args);
        assert!(!o.status.success());
        assert!(String::from_utf8(o.stderr).unwrap().contains("DISPLAY"));
    }
    let agent = run(&["skill"]);
    let human = Command::new(env!("CARGO_BIN_EXE_agent-snip"))
        .arg("skill")
        .env_remove("AGENT")
        .output()
        .unwrap();
    assert_eq!(agent.stdout, human.stdout);
    assert!(
        String::from_utf8(agent.stdout)
            .unwrap()
            .contains("alexgorbatchev/agent-snip")
    );
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("out.png");
    let args = ["image", "fit", SOURCE, "-o", p.to_str().unwrap()];
    for json in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_agent-snip"));
        cmd.env_remove("AGENT").env("HOME", dir.path()).args(args);
        if json {
            cmd.arg("--json");
        }
        let o = cmd.output().unwrap();
        assert!(o.status.success());
        let s = String::from_utf8(o.stdout).unwrap();
        assert!(s.contains("~/out.png"));
        assert_eq!(s.starts_with('{'), json);
    }
}

#[test]
fn clipped_text_fails_and_suggests_a_working_anchor() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out.png");
    let out = dest.to_str().unwrap();
    let spec = dir.path().join("marks.json");
    for (x, y) in [(430, 30), (20, 237), (500, 300), (-4, -9), (0, 0)] {
        let label = format!("{x},{y},jÁgy, Apply");
        std::fs::write(&dest, b"original").unwrap();
        std::fs::write(
            &spec,
            serde_json::json!([{"tool":"step","value":"35,35"},{"tool":"text","value":label}])
                .to_string(),
        )
        .unwrap();
        for (flag, value) in [
            ("--text", label.as_str()),
            ("--spec", spec.to_str().unwrap()),
        ] {
            let failed = run(&["image", "mark", SOURCE, flag, value, "-o", out]);
            assert_eq!(failed.status.code(), Some(2), "{label}");
            assert_eq!(std::fs::read(&dest).unwrap(), b"original");
            let msg = String::from_utf8(failed.stderr).unwrap();
            let pos = msg.trim().split_once("suggested coordinates: ").unwrap().1;
            let fixed = format!("{pos},jÁgy, Apply");
            assert!(
                run(&["image", "mark", SOURCE, "--text", &fixed, "-o", out])
                    .status
                    .success()
            );
            std::fs::write(&dest, b"original").unwrap();
        }
    }
    std::fs::remove_file(&dest).unwrap();
    let long = format!("0,0,{}", "A".repeat(100));
    let failed = run(&["image", "mark", SOURCE, "--text", &long, "-o", out]);
    assert_eq!(failed.status.code(), Some(2));
    assert!(
        String::from_utf8(failed.stderr)
            .unwrap()
            .contains("cannot fit anywhere")
    );
    assert!(!dest.exists());
}

#[test]
fn diff_handles_mismatched_dimensions() {
    let d = tempfile::tempdir().unwrap();
    let before = d.path().join("before.png");
    let after = d.path().join("after.png");
    let out = d.path().join("diff.png");
    let crops = d.path().join("crops");
    let before_path = before.to_str().unwrap();
    let after_path = after.to_str().unwrap();
    let out_path = out.to_str().unwrap();
    let crops_path = crops.to_str().unwrap();

    let black = Rgba([0, 0, 0, 255]);
    let white = Rgba([255, 255, 255, 255]);
    let blue = Rgba([30, 80, 200, 255]);

    // Mismatched heights: 100x120 vs 100x80 with a changed block inside overlap.
    let mut a = RgbaImage::from_pixel(100, 120, black);
    let mut b = RgbaImage::from_pixel(100, 80, black);
    for y in 10..26 {
        for x in 10..26 {
            b[(x, y)] = blue;
        }
    }
    a.save(&before).unwrap();
    b.save(&after).unwrap();

    let v = json(&[
        "image",
        "diff",
        before_path,
        after_path,
        "--crops-dir",
        crops_path,
        "-o",
        out_path,
    ]);
    assert_eq!(v["before_size"], serde_json::json!([100, 120]));
    assert_eq!(v["after_size"], serde_json::json!([100, 80]));
    assert_eq!(v["canvas_size"], serde_json::json!([100, 120]));
    assert_eq!(v["width"], 300);
    assert_eq!(v["height"], 148);
    assert_eq!(v["analysis"]["diffCount"], 256);
    assert_eq!(v["analysis"]["paddedPixels"], 4000);
    assert_eq!(v["analysis"]["beforeOnlyPixels"], 4000);
    assert_eq!(v["analysis"]["afterOnlyPixels"], 0);
    assert_eq!(v["analysis"]["paddedRegions"].as_array().unwrap().len(), 1);
    assert_eq!(v["analysis"]["paddedRegions"][0]["source"], "before");
    assert_eq!(
        v["analysis"]["paddedRegions"][0]["box"],
        serde_json::json!([0, 80, 100, 40])
    );
    assert_eq!(v["crops"].as_array().unwrap().len(), 1);

    let composite = image::open(&out).unwrap().into_rgba8();
    // Padded-only area in Diff panel (third panel starts at x=200, y=28) is hatched warm slate.
    let pad_px = composite[(200 + 10, 28 + 90)];
    assert!(pad_px == Rgba([76, 44, 54, 255]) || pad_px == Rgba([54, 34, 42, 255]));

    // --stack lays the three panels vertically.
    let stacked = json(&[
        "image",
        "diff",
        before_path,
        after_path,
        "--stack",
        "-o",
        out_path,
    ]);
    assert_eq!(stacked["width"], 100);
    assert_eq!(stacked["height"], (120 + 28) * 3);

    // --pixels-only distinguishes padded-only area (gray 48/72) from unchanged (0) and changed (>=155).
    let po = json(&[
        "image",
        "diff",
        before_path,
        after_path,
        "--pixels-only",
        "-o",
        out_path,
    ]);
    assert_eq!(po["analysis"]["paddedPixels"], 4000);
    let po_img = image::open(&out).unwrap().into_rgba8();
    assert_eq!(po_img[(200 + 50, 28 + 50)], Rgba([0, 0, 0, 255]));
    assert!(po_img[(200 + 15, 28 + 15)][0] >= 155);
    let po_pad = po_img[(200 + 10, 28 + 90)][0];
    assert!(po_pad == 48 || po_pad == 72);

    // --max-failed-pixels accounts for padded pixels even when overlap matches.
    let same_overlap = RgbaImage::from_pixel(100, 80, black);
    same_overlap.save(&after).unwrap();
    let exceeded = run(&[
        "image",
        "diff",
        before_path,
        after_path,
        "--max-failed-pixels",
        "0",
        "-o",
        out_path,
    ]);
    assert_eq!(exceeded.status.code(), Some(1));

    // Mismatched widths and opposite heights (120x70 vs 90x100) produce before-only, after-only, and empty corner.
    let wide = RgbaImage::from_pixel(120, 70, black);
    let tall = RgbaImage::from_pixel(90, 100, black);
    wide.save(&before).unwrap();
    tall.save(&after).unwrap();
    let crossed = json(&["image", "diff", before_path, after_path, "-o", out_path]);
    assert_eq!(crossed["before_size"], serde_json::json!([120, 70]));
    assert_eq!(crossed["after_size"], serde_json::json!([90, 100]));
    assert_eq!(crossed["canvas_size"], serde_json::json!([120, 100]));
    assert_eq!(crossed["analysis"]["beforeOnlyPixels"], 30 * 70);
    assert_eq!(crossed["analysis"]["afterOnlyPixels"], 90 * 30);
    assert_eq!(crossed["analysis"]["paddedPixels"], 30 * 70 + 90 * 30);
    let crossed_img = image::open(&out).unwrap().into_rgba8();
    // Bottom-right corner outside both images uses dark canvas chrome.
    assert_eq!(crossed_img[(240 + 110, 28 + 90)], Rgba([31, 38, 52, 255]));
    // After-only strip uses cool teal slate hatch.
    let after_pad = crossed_img[(240 + 10, 28 + 85)];
    assert!(after_pad == Rgba([40, 70, 78, 255]) || after_pad == Rgba([30, 52, 60, 255]));
    json(&[
        "image",
        "diff",
        before_path,
        after_path,
        "--pixels-only",
        "-o",
        out_path,
    ]);
    let crossed_po = image::open(&out).unwrap().into_rgba8();
    assert_eq!(crossed_po[(240 + 110, 28 + 90)], Rgba([0, 0, 0, 255]));

    // --match-moves works inside overlap when dimensions differ.
    a = RgbaImage::from_pixel(112, 100, black);
    b = RgbaImage::from_pixel(112, 80, black);
    for y in 12..26 {
        for x in 12..28 {
            a[(x, y)] = white;
            b[(x + 36, y + 18)] = white;
        }
    }
    a.save(&before).unwrap();
    b.save(&after).unwrap();
    let moved = json(&[
        "image",
        "diff",
        before_path,
        after_path,
        "--match-moves",
        "-o",
        out_path,
    ]);
    assert_eq!(moved["moves"].as_array().unwrap().len(), 1);
    assert_eq!(moved["moves"][0]["dx"], 36);
    assert_eq!(moved["moves"][0]["dy"], 18);
    assert_eq!(moved["analysis"]["diffCount"], 0);
    assert_eq!(moved["analysis"]["paddedPixels"], 112 * 20);
}

#[test]
fn probe_box_reports_color_palette_and_contrast() {
    let d = tempfile::tempdir().unwrap();
    let img_path = d.path().join("palette.png");
    let p = img_path.to_str().unwrap();

    // 20x10 box (200 px):
    // - background: white #FFFFFF (140 px)
    // - text/body block: dark gray #202020 (30 px)
    // - badge fill: blue #1E64D2 (20 px)
    // - 1px thin border: mid gray #767676 (10 px)
    let mut img = RgbaImage::from_pixel(20, 10, Rgba([255, 255, 255, 255]));
    for y in 2..5 {
        for x in 2..12 {
            img[(x, y)] = Rgba([0x20, 0x20, 0x20, 255]);
        }
    }
    for y in 6..8 {
        for x in 2..12 {
            img[(x, y)] = Rgba([0x1E, 0x64, 0xD2, 255]);
        }
    }
    for x in 0..10 {
        img[(x, 9)] = Rgba([0x76, 0x76, 0x76, 255]);
    }
    img.save(&img_path).unwrap();

    // Default (--colors 8) returns all 4 opaque colors ordered by frequency.
    let v = json(&["image", "probe", p, "--box", "0,0,20,10"]);
    assert_eq!(v["background"], "#FFFFFF");
    assert_eq!(v["foreground"], "#202020");
    let palette = v["palette"].as_array().unwrap();
    assert_eq!(palette.len(), 4);
    assert_eq!(palette[0]["hex"], "#FFFFFF");
    assert_eq!(palette[0]["rgb"], serde_json::json!([255, 255, 255]));
    assert_eq!(palette[0]["pixels"], 140);
    assert!((palette[0]["share"].as_f64().unwrap() - 0.70).abs() < 1e-9);
    assert!((palette[0]["contrast"].as_f64().unwrap() - 1.0).abs() < 1e-9);

    assert_eq!(palette[1]["hex"], "#202020");
    assert_eq!(palette[1]["pixels"], 30);
    assert!((palette[1]["share"].as_f64().unwrap() - 0.15).abs() < 1e-9);
    assert!(
        (palette[1]["contrast"].as_f64().unwrap() - v["contrast"].as_f64().unwrap()).abs() < 1e-9
    );

    assert_eq!(palette[2]["hex"], "#1E64D2");
    assert_eq!(palette[2]["pixels"], 20);
    assert_eq!(palette[3]["hex"], "#767676");
    assert_eq!(palette[3]["pixels"], 10);
    assert!((palette[3]["share"].as_f64().unwrap() - 0.05).abs() < 1e-9);
    // WCAG contrast of #767676 on #FFFFFF is ~4.54:1.
    let border_contrast = palette[3]["contrast"].as_f64().unwrap();
    assert!(
        border_contrast > 4.5 && border_contrast < 4.6,
        "{border_contrast}"
    );

    // --colors truncates palette to top N entries.
    let top2 = json(&["image", "probe", p, "--box", "0,0,20,10", "--colors", "2"]);
    assert_eq!(top2["palette"].as_array().unwrap().len(), 2);
    assert_eq!(top2["palette"][1]["hex"], "#202020");

    // Single-color box returns 1 palette entry with share=1.0 and contrast=1.0.
    let single = json(&["image", "probe", p, "--box", "15,0,5,5"]);
    let single_pal = single["palette"].as_array().unwrap();
    assert_eq!(single_pal.len(), 1);
    assert_eq!(single_pal[0]["hex"], "#FFFFFF");
    assert_eq!(single_pal[0]["pixels"], 25);
    assert_eq!(single_pal[0]["share"], 1.0);
    assert_eq!(single_pal[0]["contrast"], 1.0);

    // --colors 0 is rejected with exit code 2.
    let bad = run(&["image", "probe", p, "--box", "0,0,20,10", "--colors", "0"]);
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn probe_spec_batch_and_alignment_deltas() {
    use std::io::Write;
    use std::process::Stdio;

    let d = tempfile::tempdir().unwrap();
    let img_path = d.path().join("layout.png");
    let p = img_path.to_str().unwrap();

    // 120x60 white canvas with:
    // - icon ink at [12..24, 14..26] (12x12, center [18.0, 20.0])
    // - title ink at [34..94, 16..24] (60x8, center [64.0, 20.0]) -> horizontal_gap=10, dy_center=0.0
    // - subtitle ink at [34..74, 34..42] (40x8, center [54.0, 38.0]) -> dx_left=0 with title, vertical_gap=10
    let mut img = RgbaImage::from_pixel(120, 60, Rgba([255, 255, 255, 255]));
    for y in 14..26 {
        for x in 12..24 {
            img[(x, y)] = Rgba([0x10, 0x40, 0xA0, 255]);
        }
    }
    for y in 16..24 {
        for x in 34..94 {
            img[(x, y)] = Rgba([0x20, 0x20, 0x20, 255]);
        }
    }
    for y in 34..42 {
        for x in 34..74 {
            img[(x, y)] = Rgba([0x60, 0x60, 0x60, 255]);
        }
    }
    img.save(&img_path).unwrap();

    // Single --box reports ink_box and ink_center; solid box reports null.
    let single = json(&["image", "probe", p, "--box", "10,10,20,20"]);
    assert_eq!(single["ink_box"], serde_json::json!([12, 14, 12, 12]));
    assert_eq!(single["ink_center"], serde_json::json!([18.0, 20.0]));
    let blank = json(&["image", "probe", p, "--box", "0,0,8,8"]);
    assert!(blank["ink_box"].is_null());
    assert!(blank["ink_center"].is_null());

    // Batch spec from file with array & string coords, per-probe colors, and compare pairs.
    let spec_file = d.path().join("probe.json");
    let spec_json = serde_json::json!({
        "probes": [
            {"name": "bg", "at": [0, 0]},
            {"name": "icon_px", "at": "15,15"},
            {"name": "icon", "box": [10, 10, 20, 20], "colors": 2},
            {"name": "title", "box": "30,12,70,16"},
            {"name": "subtitle", "box": [30, 30, 50, 16]},
            {"name": "empty", "box": [0, 0, 8, 8]}
        ],
        "compare": [
            {"name": "icon_to_title", "a": "icon", "b": "title"},
            {"name": "title_to_sub", "a": "title", "b": "subtitle"},
            {"a": "icon", "b": "empty"}
        ]
    });
    std::fs::write(&spec_file, spec_json.to_string()).unwrap();

    let v = json(&["image", "probe", p, "--spec", spec_file.to_str().unwrap()]);
    assert_eq!(v["probes"]["bg"]["hex"], "#FFFFFF");
    assert_eq!(v["probes"]["icon_px"]["hex"], "#1040A0");
    assert_eq!(
        v["probes"]["icon"]["ink_box"],
        serde_json::json!([12, 14, 12, 12])
    );
    assert_eq!(
        v["probes"]["icon"]["ink_center"],
        serde_json::json!([18.0, 20.0])
    );
    assert_eq!(v["probes"]["icon"]["palette"].as_array().unwrap().len(), 2);
    assert_eq!(
        v["probes"]["title"]["ink_box"],
        serde_json::json!([34, 16, 60, 8])
    );
    assert_eq!(
        v["probes"]["title"]["ink_center"],
        serde_json::json!([64.0, 20.0])
    );

    let cmp = v["compare"].as_array().unwrap();
    assert_eq!(cmp.len(), 3);
    assert_eq!(cmp[0]["name"], "icon_to_title");
    assert_eq!(cmp[0]["dx_center"], 46.0);
    assert_eq!(cmp[0]["dy_center"], 0.0);
    assert_eq!(cmp[0]["dx_left"], 22);
    assert_eq!(cmp[0]["dx_right"], 70);
    assert_eq!(cmp[0]["dy_top"], 2);
    assert_eq!(cmp[0]["dy_bottom"], -2);
    assert_eq!(cmp[0]["horizontal_gap"], 10);
    assert_eq!(cmp[0]["vertical_gap"], -8);

    assert_eq!(cmp[1]["name"], "title_to_sub");
    assert_eq!(cmp[1]["dx_left"], 0);
    assert_eq!(cmp[1]["vertical_gap"], 10);
    assert_eq!(cmp[1]["horizontal_gap"], -40);

    // Solid-background probe produces null deltas without failing the batch.
    assert!(cmp[2]["dx_center"].is_null());
    assert!(cmp[2]["horizontal_gap"].is_null());

    // Stdin spec (--spec -) works identically.
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent-snip"))
        .args(["image", "probe", p, "--spec", "-", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(spec_json.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdin_v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(stdin_v, v);

    // Malformed / invalid specs exit 2.
    for bad_spec in [
        r#"not json"#,
        r#"{"probes":[]}"#,
        r#"{"probes":[{"name":"","at":[0,0]}]}"#,
        r#"{"probes":[{"name":"a","at":[0,0]},{"name":"a","at":[1,1]}]}"#,
        r#"{"probes":[{"name":"a"}]}"#,
        r#"{"probes":[{"name":"a","at":[0,0],"box":[0,0,2,2]}]}"#,
        r#"{"probes":[{"name":"a","at":[0,0],"colors":2}]}"#,
        r#"{"probes":[{"name":"a","box":[0,0,2,2],"colors":0}]}"#,
        r#"{"probes":[{"name":"a","at":[999,0]}]}"#,
        r#"{"probes":[{"name":"a","box":[100,0,50,10]}]}"#,
        r#"{"probes":[{"name":"a","at":[0,0]}],"compare":[{"a":"a","b":"missing"}]}"#,
        r#"{"probes":[{"name":"a","at":[0,0]}],"extra":1}"#,
    ] {
        std::fs::write(&spec_file, bad_spec).unwrap();
        let failed = run(&["image", "probe", p, "--spec", spec_file.to_str().unwrap()]);
        assert_eq!(failed.status.code(), Some(2), "{bad_spec}");
    }
}

#[test]
fn image_info_reports_metadata_and_validates_inputs() {
    let d = tempfile::tempdir().unwrap();
    let rgb_path = d.path().join("rgb.png");
    image::RgbImage::from_pixel(30, 15, image::Rgb([10, 20, 30]))
        .save(&rgb_path)
        .unwrap();
    let expected_source_bytes = std::fs::metadata(SOURCE).unwrap().len();
    let expected_rgb_bytes = std::fs::metadata(&rgb_path).unwrap().len();

    // Single file JSON with default scale 1.
    let single = json(&["image", "info", SOURCE]);
    assert_eq!(single["path"], SOURCE);
    assert_eq!(single["width"], 440);
    assert_eq!(single["height"], 240);
    assert_eq!(single["bytes"], expected_source_bytes);
    assert!(single["color_type"].as_str().unwrap().starts_with("Rgb"));
    assert_eq!(single["scale"], 1.0);
    assert_eq!(single["logical_width"], 440.0);
    assert_eq!(single["logical_height"], 240.0);

    // Multi-file JSON with --scale 2.
    let multi = json(&[
        "image",
        "info",
        SOURCE,
        rgb_path.to_str().unwrap(),
        "--scale",
        "2",
    ]);
    let arr = multi.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["width"], 440);
    assert_eq!(arr[0]["logical_width"], 220.0);
    assert_eq!(arr[0]["logical_height"], 120.0);
    assert_eq!(arr[0]["scale"], 2.0);
    assert_eq!(arr[1]["width"], 30);
    assert_eq!(arr[1]["height"], 15);
    assert_eq!(arr[1]["bytes"], expected_rgb_bytes);
    assert_eq!(arr[1]["color_type"], "Rgb8");
    assert_eq!(arr[1]["logical_width"], 15.0);
    assert_eq!(arr[1]["logical_height"], 7.5);

    // Plain human-readable output for single and multiple files.
    let human_single = Command::new(env!("CARGO_BIN_EXE_agent-snip"))
        .args(["image", "info", SOURCE, "--scale", "2"])
        .env_remove("AGENT")
        .output()
        .unwrap();
    assert!(human_single.status.success());
    let single_text = String::from_utf8(human_single.stdout).unwrap();
    assert!(single_text.contains("440 × 240 px"));
    assert!(single_text.contains("220 × 120 pt @2x"));
    assert!(single_text.contains(&format!("{expected_source_bytes} B")));

    let human_multi = Command::new(env!("CARGO_BIN_EXE_agent-snip"))
        .args([
            "image",
            "info",
            SOURCE,
            rgb_path.to_str().unwrap(),
            "--scale",
            "2",
        ])
        .env_remove("AGENT")
        .output()
        .unwrap();
    assert!(human_multi.status.success());
    let multi_text = String::from_utf8(human_multi.stdout).unwrap();
    assert_eq!(multi_text.lines().count(), 2);
    assert!(multi_text.contains("15 × 7.50 pt @2x"));

    // Invalid inputs exit 2: missing file, non-PNG file, non-positive / NaN scale.
    let not_png = d.path().join("text.txt");
    std::fs::write(&not_png, b"not a png").unwrap();
    let missing = d.path().join("missing.png");
    for args in [
        vec!["image", "info", missing.to_str().unwrap()],
        vec!["image", "info", not_png.to_str().unwrap()],
        vec!["image", "info", SOURCE, "--scale", "0"],
        vec!["image", "info", SOURCE, "--scale", "-2"],
        vec!["image", "info", SOURCE, "--scale", "NaN"],
    ] {
        let failed = run(&args);
        assert_eq!(failed.status.code(), Some(2), "{args:?}");
    }
}

#[cfg(unix)]
#[test]
fn screen_capture_adb_and_error_paths() {
    use std::os::unix::fs::PermissionsExt;

    let d = tempfile::tempdir().unwrap();
    let bin_dir = d.path().join("bin");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let args_log = d.path().join("adb-args.txt");
    let mode_file = d.path().join("adb-mode.txt");
    let big_png = d.path().join("big.png");
    RgbaImage::from_pixel(2000, 1000, Rgba([20, 40, 80, 255]))
        .save(&big_png)
        .unwrap();

    let fake_adb = bin_dir.join("adb");
    let script = format!(
        r#"#!/bin/sh
printf '%s\n' "$*" > "{args_log}"
mode=$(cat "{mode_file}")
case "$mode" in
  ok) cat "{source}" ;;
  multiple_displays)
    # exec-out merges the remote stderr stream into stdout.
    case " $* " in *" exec-out "*) exec 2>&1 ;; esac
    echo '[Warning] Multiple displays were found, but no display id was specified!' >&2
    cat "{source}" ;;
  big) cat "{big_png}" ;;
  no_device) echo "error: no devices/emulators found" >&2; exit 1 ;;
  missing_serial) echo "error: device 'missing-1' not found" >&2; exit 1 ;;
  multi) echo "error: more than one device/emulator" >&2; exit 1 ;;
  generic) echo "daemon failure" >&2; exit 1 ;;
  stdout_error) echo "transport closed"; exit 1 ;;
  interrupted) printf '\211PNG\r\n\032\n\000\000\000\015IHDRpartial-frame'; exit 255 ;;
  interrupted_error) printf '\211PNG\r\n\032\npartial-frame'; echo "transport disconnected" >&2; exit 1 ;;
  silent_fail) exit 1 ;;
  empty) ;;
  not_png) printf 'not a png payload' ;;
esac
"#,
        args_log = args_log.display(),
        mode_file = mode_file.display(),
        source = std::fs::canonicalize(SOURCE).unwrap().display(),
        big_png = big_png.display(),
    );
    std::fs::write(&fake_adb, script).unwrap();
    std::fs::set_permissions(&fake_adb, std::fs::Permissions::from_mode(0o755)).unwrap();

    let path_env = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let run_adb = |args: &[&str], custom_path: &str| -> Output {
        Command::new(env!("CARGO_BIN_EXE_agent-snip"))
            .args(args)
            .env("AGENT", "1")
            .env("PATH", custom_path)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .unwrap()
    };

    // Capture without serial.
    std::fs::write(&mode_file, "ok").unwrap();
    let out_png = d.path().join("adb.png");
    let o = run_adb(
        &[
            "screen",
            "capture",
            "--adb",
            "-o",
            out_png.to_str().unwrap(),
        ],
        &path_env,
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["width"], 440);
    assert_eq!(v["height"], 240);
    assert_eq!(v["scale"], 1.0);
    assert_eq!(
        std::fs::read_to_string(&args_log).unwrap().trim(),
        "shell -T screencap -p"
    );

    // Capture with explicit serial.
    let o = run_adb(
        &[
            "screen",
            "capture",
            "--adb",
            "emulator-5554",
            "-o",
            out_png.to_str().unwrap(),
        ],
        &path_env,
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        std::fs::read_to_string(&args_log).unwrap().trim(),
        "-s emulator-5554 shell -T screencap -p"
    );

    // A diagnostic on the device must not become part of the PNG.
    std::fs::write(&mode_file, "multiple_displays").unwrap();
    let fold_png = d.path().join("fold.png");
    let o = run_adb(
        &[
            "screen",
            "capture",
            "--adb",
            "-o",
            fold_png.to_str().unwrap(),
        ],
        &path_env,
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        image::open(fold_png).unwrap().to_rgba8(),
        image::open(SOURCE).unwrap().to_rgba8()
    );

    // Capture with --small downscales a large device screenshot.
    std::fs::write(&mode_file, "big").unwrap();
    let o = run_adb(
        &[
            "screen",
            "capture",
            "--adb",
            "--small",
            "-o",
            out_png.to_str().unwrap(),
        ],
        &path_env,
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["width"], 1568);
    assert_eq!(v["height"], 784);
    assert!((v["scale"].as_f64().unwrap() - (1568.0 / 2000.0)).abs() < 1e-6);

    // Capture with default temp-dir destination (scoped to test tempdir for cleanup).
    std::fs::write(&mode_file, "ok").unwrap();
    let capture_tmp = d.path().join("tmp");
    std::fs::create_dir_all(&capture_tmp).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_agent-snip"))
        .args(["screen", "capture", "--adb"])
        .env("AGENT", "1")
        .env("PATH", &path_env)
        .env("TMPDIR", &capture_tmp)
        .env_remove("HOME")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let default_path = std::path::PathBuf::from(v["path"].as_str().unwrap());
    assert!(default_path.starts_with(capture_tmp.join("agent-snip")));
    assert!(default_path.exists());

    // Missing adb binary on PATH.
    let missing = run_adb(&["screen", "capture", "--adb"], "");
    assert_eq!(missing.status.code(), Some(2));
    assert!(
        String::from_utf8(missing.stderr)
            .unwrap()
            .contains("adb not found on PATH")
    );

    // Error paths from adb output.
    for (mode, args, needle) in [
        (
            "no_device",
            vec!["screen", "capture", "--adb"],
            "no adb device connected",
        ),
        (
            "missing_serial",
            vec!["screen", "capture", "--adb", "missing-1"],
            "adb device 'missing-1' not found",
        ),
        (
            "multi",
            vec!["screen", "capture", "--adb"],
            "multiple adb devices attached",
        ),
        (
            "generic",
            vec!["screen", "capture", "--adb"],
            "daemon failure",
        ),
        (
            "stdout_error",
            vec!["screen", "capture", "--adb"],
            "transport closed",
        ),
        (
            "interrupted",
            vec!["screen", "capture", "--adb"],
            "exit status: 255",
        ),
        (
            "interrupted_error",
            vec!["screen", "capture", "--adb"],
            "transport disconnected",
        ),
        (
            "silent_fail",
            vec!["screen", "capture", "--adb"],
            "adb screencap failed",
        ),
        ("empty", vec!["screen", "capture", "--adb"], "empty output"),
        ("not_png", vec!["screen", "capture", "--adb"], "non-PNG"),
    ] {
        std::fs::write(&mode_file, mode).unwrap();
        let failed = run_adb(&args, &path_env);
        assert_eq!(failed.status.code(), Some(2), "{mode}");
        assert!(failed.stdout.is_empty(), "mode={mode}");
        let err = String::from_utf8(failed.stderr).unwrap();
        assert!(
            !err.contains("partial-frame"),
            "leaked partial image: {mode}"
        );
        assert!(err.contains(needle), "mode={mode}, err={err}");
    }

    // Mutually exclusive with desktop targets.
    for conflict in [
        vec!["screen", "capture", "--adb", "--window", "1"],
        vec!["screen", "capture", "--adb", "--app", "Demo"],
        vec!["screen", "capture", "--adb", "--screen", "0"],
        vec!["screen", "capture", "--adb", "--region", "0,0,10,10"],
    ] {
        let failed = run(&conflict);
        assert_eq!(failed.status.code(), Some(2), "{conflict:?}");
    }

    // JPEG format inference from extension, explicit format override, and quality control.
    std::fs::write(&mode_file, "ok").unwrap();
    let inferred_jpg = d.path().join("adb.jpg");
    let o = run_adb(
        &[
            "screen",
            "capture",
            "--adb",
            "-o",
            inferred_jpg.to_str().unwrap(),
        ],
        &path_env,
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["format"], "jpeg");
    assert_eq!(v["width"], 440);
    assert_eq!(v["height"], 240);
    let jpg_bytes = std::fs::read(&inferred_jpg).unwrap();
    assert!(jpg_bytes.starts_with(&[0xff, 0xd8, 0xff]));
    let decoded = image::load_from_memory(&jpg_bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (440, 240));

    let upper_jpeg = d.path().join("adb.JPEG");
    let o = run_adb(
        &[
            "screen",
            "capture",
            "--adb",
            "--quality",
            "20",
            "-o",
            upper_jpeg.to_str().unwrap(),
        ],
        &path_env,
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let low_q_bytes = std::fs::read(&upper_jpeg).unwrap();
    assert!(low_q_bytes.starts_with(&[0xff, 0xd8, 0xff]));
    assert!(low_q_bytes.len() < jpg_bytes.len());

    let forced_png = d.path().join("forced.jpg");
    let o = run_adb(
        &[
            "screen",
            "capture",
            "--adb",
            "--format",
            "png",
            "-o",
            forced_png.to_str().unwrap(),
        ],
        &path_env,
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["format"], "png");
    assert!(
        std::fs::read(&forced_png)
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );

    // Default temp-dir destination uses .jpg when --format jpeg is set.
    let o = Command::new(env!("CARGO_BIN_EXE_agent-snip"))
        .args(["screen", "capture", "--adb", "--format", "jpeg"])
        .env("AGENT", "1")
        .env("PATH", &path_env)
        .env("TMPDIR", &capture_tmp)
        .env_remove("HOME")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["format"], "jpeg");
    let default_jpg = std::path::PathBuf::from(v["path"].as_str().unwrap());
    assert_eq!(
        default_jpg.extension().and_then(|e| e.to_str()),
        Some("jpg")
    );
    assert!(
        std::fs::read(&default_jpg)
            .unwrap()
            .starts_with(&[0xff, 0xd8, 0xff])
    );

    // Raw binary stdout streaming (-o -) in PNG and JPEG (must stay binary even with AGENT=1).
    let o = run_adb(&["screen", "capture", "--adb", "-o", "-"], &path_env);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(o.stdout.starts_with(b"\x89PNG\r\n\x1a\n"));
    let streamed_png = image::load_from_memory(&o.stdout).unwrap().into_rgba8();
    assert_eq!(streamed_png, image::open(SOURCE).unwrap().into_rgba8());

    let o = run_adb(
        &[
            "screen",
            "capture",
            "--adb",
            "--format",
            "jpeg",
            "--quality",
            "75",
            "--output",
            "-",
        ],
        &path_env,
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(o.stdout.starts_with(&[0xff, 0xd8, 0xff]));
    let streamed_jpg = image::load_from_memory(&o.stdout).unwrap();
    assert_eq!((streamed_jpg.width(), streamed_jpg.height()), (440, 240));

    // --json conflicts with -o -.
    let conflict_json = run_adb(
        &["screen", "capture", "--adb", "-o", "-", "--json"],
        &path_env,
    );
    assert_eq!(conflict_json.status.code(), Some(2));
    assert!(
        String::from_utf8(conflict_json.stderr)
            .unwrap()
            .contains("--json")
    );

    // --cursor fails clearly on --adb.
    let adb_cursor = run_adb(&["screen", "capture", "--adb", "--cursor"], &path_env);
    assert_eq!(adb_cursor.status.code(), Some(2));
    assert!(
        String::from_utf8(adb_cursor.stderr)
            .unwrap()
            .contains("--cursor is not supported with --adb")
    );

    // Invalid --quality and --format values exit 2.
    for invalid in [
        vec!["screen", "capture", "--quality", "0"],
        vec!["screen", "capture", "--quality", "101"],
        vec!["screen", "capture", "--format", "webp"],
    ] {
        let failed = run(&invalid);
        assert_eq!(failed.status.code(), Some(2), "{invalid:?}");
    }
}

#[cfg(unix)]
#[test]
fn screen_record_adb_and_error_paths() {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::Path,
        process::Stdio,
        time::{Duration, Instant},
    };

    let d = tempfile::tempdir().unwrap();
    let at = |name: &str| d.path().join(name);
    let video = fs::canonicalize("tests/fixtures/motion.mp4").unwrap();
    for (name, w, h) in [("screen.png", 64, 48), ("larger.png", 100, 80)] {
        RgbaImage::from_pixel(w, h, Rgba([20, 40, 80, 255]))
            .save(at(name))
            .unwrap();
    }
    let install = |dir: &str, name: &str, body: String| {
        fs::create_dir_all(at(dir)).unwrap();
        let path = at(dir).join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    let base = d.path().display();
    let video = video.display();
    install(
        "bin",
        "adb",
        format!(
            r#"mode=$(cat "{base}/mode")
case "$*" in
  *screencap*)
    case "$mode" in
      larger) cat "{base}/larger.png" ;;
      *) cat "{base}/screen.png" ;;
    esac ;;
  *screenrecord*)
    printf '%s\n' "$*" > "{base}/adb-args"
    case "$mode" in
      refused) echo "unable to configure encoder" >&2; exit 1 ;;
      broken) printf 'not a video' ;;
      endless) echo $$ > "{base}/pid"; exec sleep 60 ;;
      *) cat "{video}" ;;
    esac ;;
esac
"#
        ),
    );
    install(
        "bin",
        "ffmpeg",
        format!(
            r#"case "$*" in *-encoders*) echo " V....D libx264  H.264"; exit ;; esac
printf '%s\n' "$*" > "{base}/ffmpeg-args"
if [ "$(cat "{base}/mode")" = encoder ]; then echo "disk full" >&2; exit 1; fi
for last; do :; done
cat "{video}" > "$last"
"#
        ),
    );
    install("no-x264", "ffmpeg", "echo ' V....D mpeg4'\n".into());
    // Only the fakes and the basic tools they use, never a real ffmpeg.
    let path = |dir: &str| format!("{}:/usr/bin:/bin", at(dir).display());
    let command = |args: &[&str], path: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_agent-snip"));
        command
            .args(["screen", "record"])
            .args(args)
            .env("AGENT", "1")
            .env("PATH", path)
            .env("TMPDIR", at("tmp"))
            .env_remove("HOME")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY");
        command
    };
    let mode = |name: &str| fs::write(at("mode"), name).unwrap();
    let entries = |dir: &Path| fs::read_dir(dir).unwrap().count();
    fs::create_dir_all(at("tmp")).unwrap();
    fs::create_dir_all(at("out")).unwrap();
    let out = at("out/clip.mp4");
    let out = out.to_str().unwrap();

    // The report describes the finished file.
    mode("ok");
    let o = command(
        &[
            "--adb",
            "emulator-5554",
            "--duration",
            "1.5",
            "--fps",
            "30",
            "-o",
            out,
        ],
        &path("bin"),
    )
    .output()
    .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["path"], out);
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(64), Some(48))
    );
    assert_eq!(v["bytes"], fs::metadata(out).unwrap().len());
    assert_eq!(v["duration"], 1.0);
    assert_eq!(v["fps"], 30.0);
    assert_eq!(v["frames"], 30);
    assert_eq!(v["missed_frames"], Value::Null);
    assert_eq!(v["box"], serde_json::json!([0, 0, 64, 48]));
    assert_eq!(v["padding"], serde_json::json!([0, 0]));
    assert_eq!(entries(&at("out")), 1, "helper files left behind");
    let sent = fs::read_to_string(at("adb-args")).unwrap();
    assert!(sent.starts_with("-s emulator-5554 shell -T "), "{sent}");
    // Whole seconds with room to trim, and the file's name removed on the device.
    assert!(sent.contains("screenrecord --time-limit 3 "), "{sent}");
    assert!(sent.contains("rm -f $f"), "{sent}");
    let encoded = fs::read_to_string(at("ffmpeg-args")).unwrap();
    assert!(encoded.contains("fps=30:eof_action=pass,"), "{encoded}");
    assert!(encoded.contains("-frames:v 45 "), "{encoded}");

    // A box is cropped at full resolution, with odd sizes padded by a pixel.
    let o = command(
        &["--adb", "--duration", "180", "--box", "3,5,21,12"],
        &path("bin"),
    )
    .env("AGENT", "0")
    .output()
    .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let line = String::from_utf8(o.stdout).unwrap();
    assert!(line.starts_with("64 × 48 px  1 s  30 fps  "), "{line}");
    let default = Path::new(line.trim().rsplit("  ").next().unwrap());
    assert!(default.starts_with(at("tmp/agent-snip")), "{line}");
    assert!(default.exists());
    assert_eq!(entries(&at("tmp/agent-snip")), 1);
    let encoded = fs::read_to_string(at("ffmpeg-args")).unwrap();
    assert!(encoded.contains("crop=21:12:3:5,pad=22:12"), "{encoded}");
    assert!(encoded.contains("-frames:v 10800 "), "{encoded}");
    // The device's own limit is 180 seconds.
    let sent = fs::read_to_string(at("adb-args")).unwrap();
    assert!(sent.contains("--time-limit 180 "), "{sent}");

    // Failures name their cause, keep an earlier video and leave nothing new.
    let kept = fs::read(out).unwrap();
    let ok = path("bin");
    let unready = path("no-x264");
    let adb = ["--adb", "--duration", "1", "-o", out];
    let with = |extra: &[&'static str]| -> Vec<&str> {
        adb.iter().copied().chain(extra.iter().copied()).collect()
    };
    for (name, args, path, needle) in [
        ("refused", with(&[]), &ok, "unable to configure encoder"),
        ("broken", with(&[]), &ok, "unreadable video"),
        ("larger", with(&[]), &ok, "instead of its full 100 × 80 px"),
        ("encoder", with(&[]), &ok, "disk full"),
        (
            "ok",
            with(&["--box", "60,0,5,5"]),
            &ok,
            "--box 60,0,5,5 is outside the 64 × 48 px target",
        ),
        ("ok", with(&["--box", "1,2,3"]), &ok, "invalid --box"),
        ("ok", with(&["--cursor"]), &ok, "--cursor is not supported"),
        ("ok", with(&[]), &unready, "no libx264 encoder"),
        ("ok", with(&[]), &String::new(), "ffmpeg not found on PATH"),
    ] {
        mode(name);
        let failed = command(&args, path).output().unwrap();
        let err = String::from_utf8(failed.stderr).unwrap();
        assert_eq!(failed.status.code(), Some(2), "{needle}: {err}");
        assert!(failed.stdout.is_empty(), "{needle}");
        assert!(err.contains(needle), "{needle}: {err}");
        assert_eq!(fs::read(out).unwrap(), kept, "{needle}");
        assert_eq!(entries(&at("out")), 1, "{needle}");
    }

    // Interruption stops the helper process and removes unfinished files.
    mode("endless");
    let child = command(&["--adb", "--duration", "60"], &ok)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while fs::read_to_string(at("pid"))
        .unwrap_or_default()
        .trim()
        .is_empty()
    {
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(20));
    }
    let signal = |args: &[&str]| Command::new("kill").args(args).output().unwrap().status;
    assert!(signal(&["-TERM", &child.id().to_string()]).success());
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("recording interrupted"));
    assert!(started.elapsed() < Duration::from_secs(30));
    let pid = fs::read_to_string(at("pid")).unwrap();
    assert!(!signal(&["-0", pid.trim()]).success(), "adb still runs");
    assert_eq!(entries(&at("tmp/agent-snip")), 1);

    // A caller that ignores hangups, such as nohup, keeps its recording.
    fs::remove_file(at("pid")).unwrap();
    let mut child = Command::new("/bin/sh")
        .args(["-c", "trap '' HUP; exec \"$0\" \"$@\""])
        .arg(env!("CARGO_BIN_EXE_agent-snip"))
        .args(["screen", "record", "--adb", "--duration", "60"])
        .env("PATH", &ok)
        .env("TMPDIR", at("tmp"))
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while !at("pid").exists() {
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(20));
    }
    let id = child.id().to_string();
    assert!(signal(&["-HUP", &id]).success());
    std::thread::sleep(Duration::from_millis(300));
    assert!(child.try_wait().unwrap().is_none(), "ended by a hangup");
    assert!(signal(&["-TERM", &id]).success());
    assert_eq!(child.wait().unwrap().code(), Some(2));
}

#[test]
fn screen_record_rejects_invalid_arguments() {
    for (args, needle) in [
        (vec![], "--duration"),
        (vec!["--duration", "0"], "0.1 to 180"),
        (vec!["--duration", "181"], "0.1 to 180"),
        (vec!["--duration", "NaN"], "0.1 to 180"),
        (vec!["--duration", "1", "--fps", "0"], "--fps"),
        (vec!["--duration", "1", "--fps", "61"], "--fps"),
        (vec!["--duration", "1", "-o", "clip.webm"], ".mp4"),
        (vec!["--duration", "1", "-o", "-"], ".mp4"),
        (
            vec!["--duration", "1", "--adb", "--window", "1"],
            "--window",
        ),
        (
            vec!["--duration", "1", "-o", "missing-directory/clip.mp4"],
            "cannot write to",
        ),
    ] {
        let failed = run(&[vec!["screen", "record"], args.clone()].concat());
        assert_eq!(failed.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8(failed.stderr).unwrap();
        assert!(err.contains(needle), "{args:?}: {err}");
    }
}
