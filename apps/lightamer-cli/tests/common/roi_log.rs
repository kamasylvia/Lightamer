// SPDX-License-Identifier: GPL-3.0-or-later
//! Baseline `-d pipe` ROI lines: parsing shared by the geometry gates.
//!
//! Upstream prints one `modified/identical roi IN` line per module whose
//! `modify_roi_in` differs from the default (`pixelpipe_hb.c:2568-2584`):
//! the first triple is the module's wanted output (`roi`), the second (after
//! `-->`) its needed input (`roo`); `same;` means input == output. A tiled
//! pipe repeats lines per tile, so a `[T…]` name is an error, never a skip.

/// One region as five numbers `(x, y, w, h, scale)`.
pub type Roi5 = (i32, i32, i32, i32, f32);

/// One parsed `modified/identical roi IN` line.
#[derive(Debug, Clone, PartialEq)]
pub struct RoiLine {
    /// Module operation name (`flip`, `crop`, ...).
    pub op: String,
    /// The module's wanted output `(x, y, w, h, scale)`.
    pub output: Roi5,
    /// The module's needed input `(x, y, w, h, scale)`.
    pub input: Roi5,
}

/// Parses `(x/y)` + `WxH` + `sc=S` triples out of `tokens` at `pos`.
fn parse_roi_triple(tokens: &[&str], pos: usize, line: &str) -> Result<(Roi5, usize), String> {
    if tokens.len() < pos + 3 {
        return Err(format!("roi triple truncated in {line:?}"));
    }
    let origin = tokens[pos]
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .ok_or_else(|| format!("bad roi origin in {line:?}"))?;
    let (x, y) = origin
        .split_once('/')
        .ok_or_else(|| format!("bad roi origin in {line:?}"))?;
    let (w, h) = tokens[pos + 1]
        .split_once('x')
        .ok_or_else(|| format!("bad roi size in {line:?}"))?;
    // The output triple's scale ends the token; the input triple's ends
    // with `;` (upstream's `roo` format) — both parse the same.
    let scale = tokens[pos + 2]
        .strip_prefix("sc=")
        .map(|rest| rest.trim_end_matches(';'))
        .ok_or_else(|| format!("bad roi scale in {line:?}"))?;
    let bad = |what: &str| format!("bad roi {what} in {line:?}");
    let triple = (
        x.parse::<i32>().map_err(|_| bad("x"))?,
        y.parse::<i32>().map_err(|_| bad("y"))?,
        w.parse::<i32>().map_err(|_| bad("w"))?,
        h.parse::<i32>().map_err(|_| bad("h"))?,
        scale.parse::<f32>().map_err(|_| bad("scale"))?,
    );
    Ok((triple, pos + 3))
}

/// Parses baseline `-d pipe` stdout into per-module ROI lines. Any line
/// that names `modified/identical roi IN` but does not parse fails: there
/// is no skip branch.
pub fn parse_roi_lines(stdout: &str) -> Result<Vec<RoiLine>, String> {
    let mut lines = Vec::new();
    for line in stdout.lines() {
        let anchor = if line.contains("modified roi IN") {
            "modified roi IN"
        } else if line.contains("identical roi IN") {
            "identical roi IN"
        } else {
            continue;
        };
        let rest = line.split_once(anchor).expect("anchor present").1;
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        // The `[`-led token anchors the pipe name (the device token is
        // absent for CPU runs); the `(`-led token anchors the roi triple
        // (names left of it may carry spaces). Anything unshaped fails.
        let pname = tokens
            .iter()
            .position(|token| token.starts_with('['))
            .ok_or_else(|| format!("no pipe name in {line:?}"))?;
        if tokens[pname].contains('T') {
            return Err(format!(
                "tiled pipe in {line:?}: per-module lines repeat per tile"
            ));
        }
        let triple = tokens
            .iter()
            .position(|token| token.starts_with('('))
            .ok_or_else(|| format!("no roi triple in {line:?}"))?;
        if triple < pname + 3 {
            return Err(format!("short header in {line:?}"));
        }
        let order_at = triple - 1;
        let op_end = if tokens[order_at - 1] == "NEG" {
            order_at - 1
        } else {
            order_at
        };
        let op = tokens[pname + 1..op_end].join(" ");
        if op.is_empty() {
            return Err(format!("no module in {line:?}"));
        }
        let (output, pos) = parse_roi_triple(&tokens, triple, line)?;
        let input = match tokens.get(pos) {
            Some(token) if *token == "-->" => {
                let (input, _) = parse_roi_triple(&tokens, pos + 1, line)?;
                input
            }
            Some(token) if token.ends_with("same;") => output,
            other => return Err(format!("no input roi in {line:?} (at {other:?})")),
        };
        lines.push(RoiLine { op, output, input });
    }
    if lines.is_empty() {
        return Err("no roi lines parsed (is -d pipe on?)".to_owned());
    }
    Ok(lines)
}
