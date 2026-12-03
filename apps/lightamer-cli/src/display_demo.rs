// SPDX-License-Identifier: GPL-3.0-or-later
//! `display-demo`: the B6 clipping indicator on a synthetic session.
//!
//! Plants a throwaway session with two synthetic photos (dark `0.001`,
//! mid `0.5`, bright `0.95` bands), walks five steps: a quiet Full render
//! (no assist: zero marked pixels), `display.set` switching the indicator
//! on (`upper = 90`, the bright band paints red, the dark band blue, mid
//! gray untouched) with the history untouched, a tightened `upper = 40`
//! (mid gray joins the marked set, strictly more marks), the same
//! thresholds on the second photo (session-wide: switching keeps them), and
//! an Export render (bitwise the quiet baseline: assists never export).
//! Every step prints; any violated expectation fails the command.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use lightamer_engine::{Engine, Event, InputError, InputSource, RenderInput, RenderKind};
use lightamer_iop_traits::{ColorSpace, ImageInfo, SharedModule};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::json;

use crate::render_demo::{ask, drain_until_generation};
use crate::util::Error;

/// How long one step waits for its render before failing instead of hanging.
const STEP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Synthetic input: dark/mid/bright horizontal bands, stable across renders.
struct DemoInput {
    size: u32,
}

impl InputSource for DemoInput {
    fn fetch(&self, _photo: &str) -> Result<RenderInput, InputError> {
        let width = self.size;
        let mut buf = Vec::with_capacity(width as usize * width as usize * 4);
        for y in 0..width {
            let band = if y < width / 3 {
                0.001f32
            } else if y < 2 * width / 3 {
                0.5
            } else {
                0.95
            };
            for _ in 0..width {
                buf.extend_from_slice(&[band, band, band, 1.0]);
            }
        }
        let frame = Frame::from_parts(
            buf,
            FrameExtent::new(0, 0, width, width),
            PixelFormat::RgbaF32Premul,
        )
        .map_err(|err| InputError::new(err.to_string()))?;
        Ok(RenderInput {
            frame,
            image: ImageInfo::new(width, width, ColorSpace::Rgb),
            input_id: u64::from(width),
        })
    }
}

fn lookup(id: &str) -> Option<SharedModule> {
    lightamer_iop_display::lookup_implemented(id)
}

/// One Full/Export render of one photo, returning its pixels.
fn render_pixels(
    engine: &mut Engine,
    seen: &RefCell<Vec<Event>>,
    photo: &str,
    kind: &str,
) -> Result<Vec<f32>, Error> {
    let (generation, _) = ask(engine, photo, kind)?;
    drain_until_generation(engine, seen, photo, kind, generation, STEP_TIMEOUT)?;
    let render_kind = RenderKind::parse(kind).ok_or_else(|| Error::new("bad kind"))?;
    let image = engine
        .rendered_image(photo, render_kind)
        .ok_or_else(|| Error::new(format!("{kind} render left no image")))?;
    Ok(image.to_vec())
}

/// Counts pixels equal to `color` (bitwise) and pixels equal to the band
/// value they came from (untouched).
fn count_marks(pixels: &[f32], size: u32) -> (usize, usize, usize) {
    fn bits(px: &[f32; 4]) -> [u32; 4] {
        [
            px[0].to_bits(),
            px[1].to_bits(),
            px[2].to_bits(),
            px[3].to_bits(),
        ]
    }
    let mut red = 0;
    let mut blue = 0;
    let mut same = 0;
    let red_px = bits(&[1.0f32, 0.0, 0.0, 1.0]);
    let blue_px = bits(&[0.0f32, 0.0, 1.0, 1.0]);
    let third = size as usize / 3;
    for (i, px) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let y = i / size as usize;
        let band = if y < third {
            0.001f32
        } else if y < 2 * third {
            0.5
        } else {
            0.95
        };
        let got = bits(px);
        if got == red_px {
            red += 1;
        } else if got == blue_px {
            blue += 1;
        }
        if got == bits(&[band, band, band, 1.0]) {
            same += 1;
        }
    }
    (red, blue, same)
}

/// Runs the five-step demo, printing each step. Fails on any violated
/// expectation or timeout.
///
/// # Errors
///
/// Returns [`Error`] when the session, a command, a drain, or an
/// expectation fails.
pub fn display_demo(size: u32, out: &mut dyn FnMut(&str)) -> Result<(), Error> {
    if !(8..=1024).contains(&size) {
        return Err(Error::new(format!(
            "display-demo: --size wants 8..=1024, got {size}"
        )));
    }
    let tmp = crate::util::make_temp_dir("lightamer-display-demo")?;
    let result = display_demo_inner(size, &tmp, out);
    crate::util::remove_dir_quiet(&tmp);
    result
}

#[expect(clippy::too_many_lines)] // a linear demo script; splitting would scatter the step order
fn display_demo_inner(
    size: u32,
    tmp: &std::path::Path,
    out: &mut dyn FnMut(&str),
) -> Result<(), Error> {
    out(&format!(
        "step 1: plant a session with two synthetic photos ({size}x{size} bands)"
    ));
    let setup = crate::bench::bench_setup(tmp, "Demo", 2)?;
    let mut engine = Engine::new();
    engine.set_param_lookup(|_| Some(lightamer_iop_traits::ParamsDesc::unset()));
    engine.set_input_source(Arc::new(DemoInput { size }));
    let assist = lookup("overexposed").ok_or_else(|| Error::new("overexposed not implemented"))?;
    let table = HashMap::from([(assist.id().to_owned(), assist)]);
    engine.set_module_source(Arc::new(table));
    engine
        .execute(
            "session.open",
            &json!({"path": setup.root.to_string_lossy()}),
        )
        .map_err(|err| Error::new(err.to_string()))?;
    let photos = engine.photo_ids();
    let (Some(first), Some(second)) = (photos.first(), photos.get(1)) else {
        return Err(Error::new("demo session holds fewer than two photos"));
    };
    let first = first.clone();
    let second = second.clone();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    engine.subscribe(Rc::new(move |event, _| {
        sink.borrow_mut().push(event.clone());
    }));
    out("step 2: quiet Full render (assist off) — zero marks, the baseline");
    let quiet = render_pixels(&mut engine, &seen, &first, "full")?;
    let (red, blue, same) = count_marks(&quiet, size);
    out(&format!(
        "  red={red} blue={blue} untouched={same} steps={}",
        engine.photo_len(&first).unwrap_or(0)
    ));
    if red != 0 || blue != 0 || same != size as usize * size as usize {
        return Err(Error::new(format!(
            "quiet Full must mark nothing, got red={red} blue={blue} untouched={same}"
        )));
    }

    out("step 3: display.set switches the indicator on (upper=90, red/blue)");
    engine
        .execute(
            "display.set",
            &json!({"module": "overexposed", "enabled": true,
                    "patch": {"mode": {"type": "enum", "value": "anyrgb"},
                              "colorscheme": {"type": "enum", "value": "redblue"},
                              "lower": {"type": "float", "value": -6.0},
                              "upper": {"type": "float", "value": 90.0}}}),
        )
        .map_err(|err| Error::new(err.to_string()))?;
    let steps = engine.photo_len(&first).unwrap_or(0);
    out(&format!("  history steps after display.set: {steps}"));
    if steps != 1 {
        return Err(Error::new("display.set must not write history"));
    }
    let marked = render_pixels(&mut engine, &seen, &first, "full")?;
    let (red, blue, same) = count_marks(&marked, size);
    out(&format!("  red={red} blue={blue} untouched={same}"));
    let band_rows = size as usize / 3;
    let want_red = (size as usize - 2 * band_rows) * size as usize;
    let want_blue = band_rows * size as usize;
    let want_same = band_rows * size as usize;
    if red != want_red || blue != want_blue || same != want_same {
        return Err(Error::new(format!(
            "want red={want_red} blue={want_blue} untouched={want_same}, got red={red} blue={blue} untouched={same}"
        )));
    }

    out("step 4: tighten upper to 40 — mid gray joins, strictly more marks");
    engine
        .execute(
            "display.set",
            &json!({"module": "overexposed",
                    "patch": {"upper": {"type": "float", "value": 40.0}}}),
        )
        .map_err(|err| Error::new(err.to_string()))?;
    let steps = engine.photo_len(&first).unwrap_or(0);
    out(&format!("  history steps after display.set: {steps}"));
    if steps != 1 {
        return Err(Error::new("display.set must not write history"));
    }
    let tighter = render_pixels(&mut engine, &seen, &first, "full")?;
    let (red2, blue2, same2) = count_marks(&tighter, size);
    out(&format!("  red={red2} blue={blue2} untouched={same2}"));
    if red2 + blue2 <= red + blue {
        return Err(Error::new(format!(
            "tighter threshold must mark strictly more ({} vs {})",
            red2 + blue2,
            red + blue
        )));
    }
    if same2 != 0 {
        return Err(Error::new(format!(
            "mid gray must join the marks, untouched={same2}"
        )));
    }

    out("step 5: second photo keeps the same thresholds (session-wide)");
    let other = render_pixels(&mut engine, &seen, &second, "full")?;
    let (red3, blue3, _) = count_marks(&other, size);
    out(&format!("  photo2 red={red3} blue={blue3}"));
    if red3 != red2 || blue3 != blue2 {
        return Err(Error::new("thresholds must survive the photo switch"));
    }

    out("step 6: Export render is the quiet baseline, bitwise (no export marks)");
    let export = render_pixels(&mut engine, &seen, &first, "export")?;
    if export != quiet {
        let diffs = export
            .iter()
            .zip(quiet.iter())
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        return Err(Error::new(format!(
            "export must equal the quiet baseline, {diffs} lanes differ"
        )));
    }
    out("  export == quiet baseline: ok");

    out("step 7: history commands still refuse the assist module");
    for cmd in ["develop.set", "develop.updateInteraction"] {
        let params = if cmd == "develop.set" {
            json!({"ids": [first.clone()], "module": "overexposed", "patch": {}})
        } else {
            engine
                .execute("develop.beginInteraction", &json!({"id": first.clone()}))
                .map_err(|err| Error::new(err.to_string()))?;
            json!({"id": first.clone(), "module": "overexposed", "patch": {}})
        };
        let err = engine
            .execute(cmd, &params)
            .err()
            .ok_or_else(|| Error::new(format!("{cmd} must refuse the assist module")))?;
        out(&format!("  {cmd}: refused ({err})"));
        if cmd == "develop.updateInteraction" {
            engine
                .execute("develop.cancelInteraction", &json!({"id": first.clone()}))
                .map_err(|err| Error::new(err.to_string()))?;
        }
    }

    out("step 8: close and reopen — thresholds and switch survive");
    engine
        .execute("session.close", &json!({}))
        .map_err(|err| Error::new(err.to_string()))?;
    engine
        .execute(
            "session.open",
            &json!({"path": setup.root.to_string_lossy()}),
        )
        .map_err(|err| Error::new(err.to_string()))?;
    let entry = engine
        .display_aux_for("overexposed")
        .ok_or_else(|| Error::new("reopen lost the display entry"))?;
    out(&format!(
        "  reopened: enabled={} upper={:?}",
        entry.enabled,
        entry.params.get("upper")
    ));
    if !entry.enabled {
        return Err(Error::new("reopen lost the switch"));
    }
    engine
        .execute("session.close", &json!({}))
        .map_err(|err| Error::new(err.to_string()))?;
    let dropped = engine.display_aux_for("overexposed");
    if dropped.is_some() {
        return Err(Error::new("close must clear the display entry"));
    }

    out("demo: ALL GREEN");
    Ok(())
}
