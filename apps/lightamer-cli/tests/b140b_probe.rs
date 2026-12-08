// SPDX-License-Identifier: GPL-3.0-or-later
//! B14-0b step-1 probe (temporary): does the self-built baseline accept a
//! v15 bare `dt_develop_blend_params_t` (`mask_mode = 1`, `opacity = 50`,
//! `NORMAL2`) on `exposure`, which blend leg does `-d pipe` report, and does
//! `mask_mode = 17` render the same bytes?
//!
//! `#[ignore]` on purpose: two 22 MP baseline renders. Run explicitly:
//!
//! ```text
//! Scripts/machine-guard.sh
//! cargo test --release -p lightamer-cli --test b140b_probe -- --ignored --nocapture
//! ```
//! The 420-byte blob is hand-rolled here; the production writer is
//! `xmp::BlendParams` (pinned against the verbatim struct by
//! `blend_params_tu.c`). The design section cites this file's readings.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
use lightamer_cli::xmp::DtParamsEncoder as _;

use std::path::{Path, PathBuf};
use std::process::Command;

use lightamer_cli::cmp;
use lightamer_cli::xmp::{ExposureParams, hex_lower};
const DNG22: &str = "5G4A9394-compressed-lossless.DNG";

/// Field offsets of `dt_develop_blend_params_t` (v15) per `blend.h:187-238`:
/// scalars, then `blendif_parameters[64]`, `boost[16]`, `char[20]`, `int`,
/// `int32`, `gboolean(int)`. Tower's hand count: 420 bytes, no padding.
fn blend_blob(mask_mode: u32, opacity: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity(420);
    let u = |v: u32| v.to_le_bytes();
    let f = |v: f32| v.to_le_bytes();
    let i = |v: i32| v.to_le_bytes();
    out.extend_from_slice(&u(mask_mode)); // 0
    out.extend_from_slice(&i(3)); // 4 blend_cst = RGB_DISPLAY (workflow=none)
    out.extend_from_slice(&u(0x18)); // 8 blend_mode = NORMAL2
    out.extend_from_slice(&f(0.0)); // 12 blend_parameter
    out.extend_from_slice(&f(opacity)); // 16 opacity
    out.extend_from_slice(&u(0)); // 20 mask_combine = NORM_EXCL
    out.extend_from_slice(&i(0)); // 24 mask_id
    out.extend_from_slice(&u(0)); // 28 blendif
    out.extend_from_slice(&f(0.0)); // 32 feathering_radius
    out.extend_from_slice(&u(5)); // 36 feathering_guide = IN_AFTER_BLUR
    out.extend_from_slice(&f(0.0)); // 40 blur_radius
    out.extend_from_slice(&f(0.0)); // 44 contrast
    out.extend_from_slice(&f(0.0)); // 48 brightness
    out.extend_from_slice(&f(0.0)); // 52 details
    out.extend_from_slice(&u(1)); // 56 feather_version
    out.extend_from_slice(&u(0)); // 60 mask_lock
    out.extend_from_slice(&i(0)); // 64 blend_mask_id = NO_MASKID
    for _ in 0..16 {
        // 68 + ch*16: blendif_parameters per channel {0, 0, 1, 1}
        out.extend_from_slice(&f(0.0));
        out.extend_from_slice(&f(0.0));
        out.extend_from_slice(&f(1.0));
        out.extend_from_slice(&f(1.0));
    }
    for _ in 0..16 {
        out.extend_from_slice(&f(0.0)); // 324 boost
    }
    out.extend_from_slice(&[0u8; 20]); // 388 raster_mask_source
    out.extend_from_slice(&i(0)); // 408 raster_mask_instance
    out.extend_from_slice(&i(-1)); // 412 raster_mask_id = INVALID_MASKID
    out.extend_from_slice(&i(0)); // 416 raster_mask_invert FALSE
    assert_eq!(out.len(), 420);
    out
}

fn xmp_with_blend(sample_file: &str, mask_mode: u32, opacity: f32) -> String {
    let params = hex_lower(&ExposureParams::manual_plus_1ev().encode_le());
    let blob = hex_lower(&blend_blob(mask_mode, opacity));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"XMP Core 4.4.0-Exiv2\">\n\
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
         <rdf:Description rdf:about=\"\"\n\
         xmlns:exif=\"http://ns.adobe.com/exif/1.0/\"\n\
         xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n\
         xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\"\n\
         xmlns:darktable=\"http://darktable.sf.net/\"\n\
         exif:DateTimeOriginal=\"2026:11:25 00:00:00\"\n\
         xmp:Rating=\"0\"\n\
         xmpMM:DerivedFrom=\"{sample_file}\"\n\
         darktable:xmp_version=\"4\"\n\
         darktable:raw_params=\"0\"\n\
         darktable:auto_presets_applied=\"0\"\n\
         darktable:history_end=\"1\">\n\
         <darktable:masks_history>\n\
         <rdf:Seq/>\n\
         </darktable:masks_history>\n\
         <darktable:history>\n\
         <rdf:Seq>\n\
         <rdf:li\n\
         darktable:num=\"0\"\n\
         darktable:operation=\"exposure\"\n\
         darktable:enabled=\"1\"\n\
         darktable:modversion=\"7\"\n\
         darktable:params=\"{params}\"\n\
         darktable:multi_name=\"\"\n\
         darktable:multi_priority=\"0\"\n\
         darktable:blendop_version=\"15\"\n\
         darktable:blendop_params=\"{blob}\"/>\n\
         </rdf:Seq>\n\
         </darktable:history>\n\
         </rdf:Description>\n\
         </rdf:RDF>\n\
         </x:xmpmeta>\n"
    )
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

fn baseline_binary() -> Option<PathBuf> {
    let text = std::fs::read_to_string(repo_root().join("Scripts/oracle-baseline.lock")).ok()?;
    text.lines()
        .filter_map(|line| line.strip_prefix("binary="))
        .map(PathBuf::from)
        .next_back()
        .filter(|path| path.is_file())
}

fn export_prefs(path: &Path) {
    let status = Command::new("defaults")
        .args(["export", "org.darktable"])
        .arg(path)
        .status()
        .expect("run defaults");
    assert!(
        status.success(),
        "defaults export org.darktable failed ({status}); refusing to run darktable"
    );
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary and the CC0 22 MP DNG (two baseline renders)"]
fn probe_uniform_blend_pipe_leg() {
    let binary = baseline_binary();
    assert!(binary.is_some(), "no baseline binary");
    let Some(binary) = binary else { return };
    let home = std::env::var_os("HOME").expect("HOME");
    let sample = PathBuf::from(home)
        .join("Library/Application Support/Lightamer/TestRAW")
        .join(DNG22);
    assert!(sample.is_file(), "missing CC0 sample {DNG22}");
    let work = std::env::temp_dir().join(format!(
        "b140b-probe-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    std::fs::create_dir_all(&work).expect("work dir");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);

    for (tag, mask_mode) in [("mask1", 1u32), ("mask17", 17u32)] {
        let xmp = work.join(format!("{tag}.xmp"));
        std::fs::write(&xmp, xmp_with_blend(DNG22, mask_mode, 50.0)).expect("write xmp");
        let out = work.join(format!("{tag}.png"));
        let config = work.join(format!("cfg-{tag}"));
        let cache = work.join(format!("cache-{tag}"));
        let tmp = work.join(format!("tmp-{tag}"));
        let xdg = work.join(format!("xdg-{tag}"));
        for dir in [&config, &cache, &tmp, &xdg] {
            std::fs::create_dir_all(dir).expect("isolation dir");
        }
        let output = Command::new(&binary)
            .arg(&sample)
            .arg(&xmp)
            .arg(&out)
            .args(["--out-ext", "png", "--core", "--threads", "1"])
            .args(["-d", "pipe"])
            .arg("--configdir")
            .arg(&config)
            .arg("--cachedir")
            .arg(&cache)
            .arg("--tmpdir")
            .arg(&tmp)
            .args(["--conf", "plugins/imageio/format/png/bpp=16"])
            .args(["--conf", "plugins/darkroom/workflow=none"])
            .args(["--conf", "plugins/darkroom/chromatic-adaptation=legacy"])
            .env("XDG_DATA_HOME", &xdg)
            .output()
            .expect("run darktable-cli");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "baseline failed ({tag}): {stderr}");
        assert!(
            !stderr.contains("can't open XMP"),
            "baseline refused the XMP ({tag}): {stderr}"
        );
        eprintln!("--- {tag} blend lines ---");
        for line in stdout.lines().filter(|l| l.contains("blend")) {
            eprintln!("{tag}: {line}");
        }
        // A `blend_cst = 0` blob makes `dt_develop_blend_process` fall through
        // both switch arms and pass the module through unmixed. The pipe log
        // is the cheap witness that the stored colorspace reached the blend.
        let blend_line = stdout.lines().find(|l| l.contains("blend without form"));
        assert!(
            blend_line.is_some(),
            "no blend line in -d pipe ({tag}): {stderr}"
        );
        let blend_line = blend_line.unwrap_or_default();
        assert!(
            blend_line.contains("IOP_CS_RGB, BLEND_CS_RGB_DISPLAY"),
            "blend ran outside RGB display ({tag}): {blend_line}"
        );
        assert!(
            !stdout.contains("BLEND_CS_NONE"),
            "baseline skipped blending ({tag}): CS_NONE passes the module through"
        );
        eprintln!("--- {tag} exposure lines ---");
        for line in stdout.lines().filter(|l| l.contains("exposure")) {
            eprintln!("{tag}: {line}");
        }
    }

    export_prefs(&prefs_after);
    let before = std::fs::read(&prefs_before).expect("read prefs before");
    let after = std::fs::read(&prefs_after).expect("read prefs after");
    assert_eq!(before, after, "org.darktable preferences changed");

    // PNG containers carry nondeterministic chunks; the comparison is on
    // decoded pixels, not bytes (the gate's `cmp` contract).
    let mask1 = cmp::read_png(&work.join("mask1.png")).expect("decode mask1");
    let mask17 = cmp::read_png(&work.join("mask17.png")).expect("decode mask17");
    eprintln!(
        "mask1={}x{} mask17={}x{}",
        mask1.width, mask1.height, mask17.width, mask17.height
    );
    assert_eq!(
        (mask1.width, mask1.height),
        (mask17.width, mask17.height),
        "sizes"
    );
    assert_eq!(
        mask1.samples, mask17.samples,
        "mask_mode 1 vs 17 pixels differ"
    );
    std::fs::remove_dir_all(&work).ok();
}
