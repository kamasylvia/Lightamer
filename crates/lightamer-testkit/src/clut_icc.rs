// SPDX-License-Identifier: GPL-3.0-or-later
//! A minimal valid CLUT ICC profile, built byte by byte for the lcms2
//! fallback legs (`colorout` with a non-matrix output profile, the pipeline's
//! RGB/Lab lcms converter).
//!
//! The profile is a v2 monitor-class RGB profile with a Lab PCS and one
//! `B2A0` `lut16Type` table (no matrix/TRC tags), so `cmsIsMatrixShaper` is
//! false and `cmsIsCLUT(..., LCMS_USED_AS_OUTPUT)` is true. Values are
//! synthetic (a linear grid): the tests compare our path against the oracle
//! on the same bytes, not against a physical device.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use std::path::Path;

fn be32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn be16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn s15(out: &mut Vec<u8>, v: f64) {
    #[expect(clippy::cast_possible_truncation)]
    // ICC `s15Fixed16`: the scaled value fits i32 for the constants used here.
    let scaled = (v * 65536.0).round() as i32;
    be32(out, scaled as u32);
}

/// Builds the profile bytes.
///
/// # Panics
///
/// Never: the 128-byte header size check is a build-time constant shaped
/// by the literal writes above.
#[must_use]
pub fn clut_icc_bytes() -> Vec<u8> {
    // 'desc' textDescriptionType (v2).
    let mut desc = Vec::new();
    desc.extend_from_slice(b"desc");
    be32(&mut desc, 0);
    let text = b"clut probe\0";
    be32(&mut desc, text.len() as u32);
    desc.extend_from_slice(text);
    be32(&mut desc, 0); // unicode language code
    be32(&mut desc, 0); // unicode count
    be16(&mut desc, 0); // scriptcode code
    desc.push(0); // scriptcode count
    desc.extend_from_slice(&[0u8; 67]); // macintosh data

    // 'wtpt' XYZType: D50.
    let mut wtpt = Vec::new();
    wtpt.extend_from_slice(b"XYZ ");
    be32(&mut wtpt, 0);
    s15(&mut wtpt, 0.9642);
    s15(&mut wtpt, 1.0);
    s15(&mut wtpt, 0.8249);

    // 'B2A0' lut16Type: 3 inputs, 3 outputs, 2 grid points, identity matrix.
    let mut lut = Vec::new();
    lut.extend_from_slice(b"mft2");
    be32(&mut lut, 0);
    lut.push(3); // input channels
    lut.push(3); // output channels
    lut.push(2); // grid points
    lut.push(0); // pad to the 4-byte matrix alignment
    for v in [1.0f64, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] {
        s15(&mut lut, v);
    }
    be16(&mut lut, 2); // input table entries
    be16(&mut lut, 2); // output table entries
    for _ in 0..3 {
        be16(&mut lut, 0);
        be16(&mut lut, 65535);
    }
    for i in 0..8u16 {
        be16(&mut lut, if i & 1 != 0 { 65535 } else { 0 });
        be16(&mut lut, if i & 2 != 0 { 65535 } else { 0 });
        be16(&mut lut, if i & 4 != 0 { 65535 } else { 0 });
    }
    for _ in 0..3 {
        be16(&mut lut, 0);
        be16(&mut lut, 65535);
    }

    let tags: [(&[u8; 4], &[u8]); 3] = [(b"desc", &desc), (b"wtpt", &wtpt), (b"B2A0", &lut)];
    let count = tags.len() as u32;
    let table_end = 128 + 4 + 12 * count;
    let mut offsets = Vec::with_capacity(tags.len());
    let mut cursor = table_end;
    for (_, data) in tags {
        let pad = (4 - cursor % 4) % 4;
        cursor += pad;
        offsets.push(cursor);
        cursor += data.len() as u32;
    }
    let total = (cursor + 3) & !3;

    let mut out = Vec::with_capacity(total as usize);
    be32(&mut out, total);
    out.extend_from_slice(b"none"); // preferred CMM
    be32(&mut out, 0x0210_0000); // ICC v2.1
    out.extend_from_slice(b"mntr"); // device class
    out.extend_from_slice(b"RGB "); // data color space
    out.extend_from_slice(b"Lab "); // PCS
    be16(&mut out, 2026);
    be16(&mut out, 12);
    be16(&mut out, 2);
    be16(&mut out, 0);
    be16(&mut out, 0);
    be16(&mut out, 0);
    out.extend_from_slice(b"acsp");
    out.extend_from_slice(b"none"); // platform
    be32(&mut out, 0); // flags
    be32(&mut out, 0); // manufacturer
    be32(&mut out, 0); // model
    out.extend_from_slice(&[0u8; 8]); // attributes
    be32(&mut out, 0); // rendering intent
    s15(&mut out, 0.9642); // illuminant
    s15(&mut out, 1.0);
    s15(&mut out, 0.8249);
    be32(&mut out, 0); // creator
    out.extend_from_slice(&[0u8; 16]); // profile ID
    out.extend_from_slice(&[0u8; 28]); // reserved
    assert_eq!(out.len(), 128, "ICC header is 128 bytes");

    be32(&mut out, count);
    for (index, (sig, data)) in tags.iter().enumerate() {
        out.extend_from_slice(*sig);
        let offset = offsets.get(index).copied().unwrap_or(0);
        be32(&mut out, offset);
        be32(&mut out, data.len() as u32);
    }
    for (index, (_, data)) in tags.iter().enumerate() {
        let want = offsets.get(index).copied().unwrap_or(0);
        while out.len() < want as usize {
            out.push(0);
        }
        out.extend_from_slice(data);
    }
    while out.len() < total as usize {
        out.push(0);
    }
    out
}

/// Writes [`clut_icc_bytes`] to `path`.
///
/// # Errors
///
/// The filesystem error from [`std::fs::write`].
pub fn write_clut_icc(path: &Path) -> std::io::Result<()> {
    std::fs::write(path, clut_icc_bytes())
}
