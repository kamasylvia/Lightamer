// SPDX-License-Identifier: GPL-3.0-or-later
//! `crop-demo`: B9 crop-ratio evidence on the 22 MP DNG.
//!
//! Renders the develop-probe export chain plus one `crop` node in four
//! fixed variants — freehand, 16:9, 3:1, and an aligner-trim case — and
//! writes four 16-bit RGB PNGs. Two runs are byte-identical (no
//! timestamps, no metadata). Expected sizes are hand-derived from the
//! crop commit clamp plus `roi_out` truncation (`Scripts/rust-b9-crop-demo.sh`
//! asserts them); the ratios only feed the export aligner trim, since the
//! upstream ratio-baking dialog (`_commit_box`) is not ported.

use std::path::PathBuf;

use lightamer_decode::decode_file;
use lightamer_pipeline::PipeKind;

use crate::develop_probe::{self, render_chain};
use crate::util::Error;
use crate::xmp::CropParams;

/// One `crop-demo` request.
pub struct CropRequest {
    /// RAW input file (the 22 MP DNG).
    pub input: PathBuf,
    /// Destination directory for the four PNGs (created).
    pub out_dir: PathBuf,
}

/// What one run wrote, for callers that want the numbers back.
#[derive(Debug, Clone)]
pub struct CropReport {
    /// Per-variant `(name, width, height)` in render order.
    pub variants: Vec<(String, u32, u32)>,
    /// Written files in the same order.
    pub files: Vec<PathBuf>,
}

/// The four fixed variants: `(file stem, box)`.
fn variants() -> [(&'static str, CropParams); 4] {
    let free = CropParams {
        cx: 0.25,
        cy: 0.25,
        cw: 0.75,
        ch: 0.75,
        ratio_n: -1,
        ratio_d: -1,
    };
    let wide = CropParams {
        cx: 0.0,
        cy: 0.078_125,
        cw: 1.0,
        ch: 0.921_875,
        ratio_n: -1,
        ratio_d: -1,
    };
    let strip = CropParams {
        cx: 0.0,
        cy: 0.25,
        cw: 1.0,
        ch: 0.75,
        ratio_n: -1,
        ratio_d: -1,
    };
    let aligner = CropParams {
        cx: 0.125,
        cy: 0.125,
        cw: 0.875,
        ch: 0.875,
        ratio_n: 5,
        ratio_d: 7,
    };
    [
        ("free", free),
        ("16x9", wide),
        ("3x1", strip),
        ("aligner", aligner),
    ]
}

/// Runs the demo and prints its one-line-per-variant summary.
///
/// # Errors
///
/// Decode, chain-commit, render, or PNG-write failures.
pub fn run(req: &CropRequest) -> Result<CropReport, Error> {
    let decoded =
        decode_file(&req.input).map_err(|err| Error(format!("crop-demo: decode failed: {err}")))?;
    let extent = lightamer_raster::FrameExtent::new(0, 0, decoded.meta.width, decoded.meta.height);
    let (input, image) = decoded
        .pipe_input(extent)
        .map_err(|err| Error(format!("crop-demo: pipe input failed: {err}")))?;
    let base = lightamer_geom::Roi::new(
        0,
        0,
        i32::try_from(image.width).map_err(|_| Error("crop-demo: width overflows".into()))?,
        i32::try_from(image.height).map_err(|_| Error("crop-demo: height overflows".into()))?,
        1.0,
    )
    .map_err(|err| Error(format!("crop-demo: bad output region: {err}")))?;
    std::fs::create_dir_all(&req.out_dir)
        .map_err(|err| Error(format!("crop-demo: cannot create out dir: {err}")))?;
    let mut report = CropReport {
        variants: Vec::with_capacity(4),
        files: Vec::with_capacity(4),
    };
    for (name, box_params) in variants() {
        let nodes = develop_probe::chain(
            &image,
            false,
            false,
            None,
            Some(box_params),
            None,
            None,
            None,
            None,
            None,
        );
        let final_out = lightamer_pipeline::final_frame_for(
            &develop_probe::lookup,
            &nodes,
            &image,
            PipeKind::Export,
            &base,
        )
        .map_err(|err| Error(format!("crop-demo: final frame failed: {err}")))?;
        let out = render_chain(&image, &input, &nodes, final_out, "crop-demo")?;
        let path = req.out_dir.join(format!("crop_{name}.png"));
        develop_probe::write_rgb16_png(&path, &out.frame)?;
        let size = out.frame.extent();
        println!("crop-demo: variant {name} {}x{}", size.width, size.height);
        report
            .variants
            .push((name.to_owned(), size.width, size.height));
        report.files.push(path);
    }
    Ok(report)
}
