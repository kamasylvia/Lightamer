// SPDX-License-Identifier: GPL-3.0-or-later
//! Chain state: the facts modules pass along the pipe.
//!
//! Mirrors `dt_iop_buffer_dsc_t` (`src/develop/format.h:63-96` in
//! `refs/dt-master`), minus what this pipe does not need: `cst` lives in our
//! colorspace declarations ([`ColorRequirement`](super::ColorRequirement)).
//! The CFA pattern rides one enum ([`CfaPattern`]):
//! upstream's `filters` + `xtrans[6][6]` pair merges into a single value, so
//! an X-Trans table without an X-Trans pattern is unrepresentable.
//!
//! The pipe owns one value per render: it starts from
//! [`PipeState::from_image`], threads through every `commit` in chain order,
//! then evolves node by node through `process` (each node sees what the
//! previous node's processing left, like `pipe->dsc` at
//! `src/develop/pixelpipe_hb.c:2816`). Tiled nodes reset
//! [`PipeState::processed_maximum`] per tile from the node's entry value
//! (`src/develop/tiling.c:757-758`); every other field carries across tiles.
//! Cached planes store the post-node value beside them and restore it on a
//! hit, like upstream's per-cacheline `dsc`
//! (`src/develop/pixelpipe_cache.c:350-351`).
//!
//! Modules read and write this through `&mut` (never owned, never shared):
//! `channels`/`datatype` describe the current input buffer and only the pipe
//! writes them (from its format threading, like `output_format` feeding
//! `pipe->dsc` at `pixelpipe_hb.c:2006`); every other field is a module's to
//! read or write.

use std::sync::Arc;

use super::{CfaPattern, ImageInfo, PixelFormat, Roi};

/// The pipeline working profile a `colorin` commit resolved and published:
/// what the automatic RGB <-> Lab conversions use (upstream's
/// `pipe->work_profile_info`).
///
/// [`None`] until a commit publishes one, so a chain without `colorin` keeps
/// the typed "colorspace conversion unavailable" refusal. Built-in kinds
/// store the `dt_colorspaces_color_profile_type_t` value actually in effect
/// (including the linear Rec2020 fallback `4`); an ICC file stores its path
/// in a shared string, so cloning a chain state stays O(1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkProfile {
    /// No working profile published yet.
    None,
    /// Built-in profile type (`DT_COLORSPACE_*` value).
    Builtin(i32),
    /// ICC file profile, by path.
    File(Arc<str>),
}

/// Scalar type of the buffer flowing through the pipe: what `commit` and
/// `process` compare when they branch on it (rawprepare's `TYPE_UINT16` vs
/// `TYPE_FLOAT` legs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BufferDataType {
    /// 32-bit float lanes: everything this pipe allocates.
    Float,
    /// 16-bit integer lanes: unrepresentable in this pipe (decode feeds
    /// `f32`), kept so transcribed branches can name the upstream leg.
    Uint16,
}

/// White-balance facts the temperature module publishes and the highlights
/// module reads (`dsc.temperature`, `format.h:80-88`): the applied
/// multipliers and the enabled flag ride `dsc.temperature` (written by
/// temperature's processing), while the late-correction flag and the D65
/// pair ride `pipe->wb` (`pixelpipe_hb.h:247-250`, written by its commit).
/// The as-shot pair rides `dev->chroma` (`develop.h:171-178`), where
/// temperature's `reload_defaults` fill writes it; highlights no longer
/// reads it (only the applied multipliers enter the late legs now).
/// Camera reference never defers; a disabled piece applies nothing and
/// clears the flag.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemperatureState {
    /// Whether a temperature module published these values.
    pub enabled: bool,
    /// Per-channel multipliers, R/G/B/G2.
    pub coeffs: [f32; 4],
    /// Whether white balance defers full adaptation downstream (the params
    /// v5 checkbox, ignored in camera-reference mode and when disabled):
    /// commit writes it, highlights reads it.
    pub late_correction: bool,
    /// As-shot chroma pair (`chroma.as_shot`, green-normalized EXIF white
    /// balance or the `_find_coeffs` fallback chain): temperature's commit
    /// always publishes it for the gates; no processing leg reads it
    /// anymore. Doubles, like upstream.
    pub as_shot: [f64; 4],
    /// D65 chroma pair (`wb.D65coeffs`, bogus daylight from the camera
    /// matrix or ones): same publication, read by highlights' late legs
    /// beside [`Self::coeffs`].
    pub d65_coeffs: [f64; 4],
}

/// Output channel layout (`pipe->levels & IMAGEIO_CHANNEL_MASK`,
/// `src/imageio/imageio_common.h:54-56` @ `932be3daa`): what the export
/// target stores per pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OutputChannels {
    /// `IMAGEIO_RGB`: three channels.
    #[default]
    Rgb,
    /// `IMAGEIO_GRAY`: one channel.
    Gray,
}

/// Sensor black/white levels (`dsc.rawprepare`, `format.h:76-77`): the
/// integer mean black and the white point the head publisher's commit sealed.
/// [`None`] until a commit publishes one, so a chain without the publisher
/// reads the same zeros upstream's zero-initialized `dsc` carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SensorLevels {
    /// Integer mean of the four black levels.
    pub black: u16,
    /// White point after the at-or-below-black fallback.
    pub white: u16,
}

/// The linear pass one module published for downstream undo
/// (`dt_dev_pixelpipe_linear_t`, `pixelpipe_hb.h:72-80`): `out = (in -
/// offset) * scale`, plus the EV the module adds on its own on top of its
/// exposure setting. [`LinearPass::default`] is invalid, like upstream's
/// `init_pipe`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LinearPass {
    /// Whether the transform is known for the current params.
    pub valid: bool,
    /// Subtracted before scaling.
    pub offset: f32,
    /// Applied after the offset.
    pub scale: f32,
    /// EV the module adds on its own on top of its exposure setting.
    pub compensation: f32,
}

/// Output bit depth (`pipe->levels & IMAGEIO_PREC_MASK`,
/// `src/imageio/imageio_common.h:45-52` @ `932be3daa`): what the export
/// target quantizes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OutputPrecision {
    /// `IMAGEIO_INT8`: 8-bit integer.
    #[default]
    Int8,
    /// `IMAGEIO_INT10`: 10-bit integer.
    Int10,
    /// `IMAGEIO_INT12`: 12-bit integer.
    Int12,
    /// `IMAGEIO_INT16`: 16-bit integer.
    Int16,
    /// `IMAGEIO_BW`: 1-bit black and white.
    Bw,
    /// `IMAGEIO_INT32`: 32-bit integer.
    Int32,
    /// `IMAGEIO_FLOAT`: 32-bit float.
    Float,
}

/// Export target levels (`pipe->levels`): the channel layout plus the bit
/// depth the export quantizes to. Only dither's `FSAUTO` arm reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct OutputLevels {
    /// Channel layout of the export target.
    pub channels: OutputChannels,
    /// Bit depth of the export target.
    pub precision: OutputPrecision,
}

/// Facts modules pass along the chain: plain data. [`Clone`], not [`Copy`]:
/// the published [`WorkProfile`] may hold a shared ICC path, whose clone is
/// one atomic increment.
#[derive(Debug, Clone, PartialEq)]
pub struct PipeState {
    /// CFA layout of the current buffer (Bayer cells already crop-adjusted
    /// by rawprepare's processing, like `pipe->dsc.filters`).
    pub cfa: CfaPattern,
    /// Channels of the current input buffer (1 mono, 4 RGBA). Written by
    /// the pipe from its format threading, read by modules.
    pub channels: u32,
    /// Scalar type of the current input buffer. Written by the pipe, read
    /// by modules; always [`BufferDataType::Float`] on this pipe.
    pub datatype: BufferDataType,
    /// Per-channel sensor saturation propagated through the modules
    /// (`dsc.processed_maximum`).
    pub processed_maximum: [f32; 4],
    /// White-balance facts (`dsc.temperature`).
    pub temperature: TemperatureState,
    /// The working profile a `colorin` commit resolved, for the automatic
    /// RGB <-> Lab conversions (`pipe->work_profile_info`).
    pub work_profile: WorkProfile,
    /// The output profile a `colorout` commit resolved, for the clipping
    /// indicators downstream (`pipe->output_profile_info`): the `type` (or
    /// sRGB substitution) actually in effect, [`WorkProfile::None`] for the
    /// Lab and leave-out legs.
    pub output_profile: WorkProfile,
    /// Export target levels (`pipe->levels`): the channel layout plus the
    /// bit depth the export quantizes to. Only dither's `FSAUTO` reads it.
    pub output_levels: OutputLevels,
    /// Committed sensor black/white levels, once their publisher commits.
    pub sensor_levels: Option<SensorLevels>,
    /// The linear pass one module published for downstream undo.
    pub linear_pass: LinearPass,
    /// This node's full-frame input anchor (`piece->buf_in`, the dimensions
    /// row record of `src/develop/pixelpipe_hb.c:4072`): what the node is fed
    /// before its own crop, unlike the render's region. The pipe rewrites it
    /// per node; [`PipeState::from_image`] starts it at the whole image so
    /// direct module calls keep working. Only flip reads it so far (its
    /// mirror axes and input regions are measured against the full frame).
    pub buf_in: Roi,
}

impl PipeState {
    /// Starting value for an image: CFA from its RAW facts (none without
    /// them), channels from its buffer format, float lanes, unit maxima,
    /// unpublished white balance.
    ///
    /// Unit maxima match upstream's non-RAW init
    /// (`pixelpipe_hb.c:332-335`); RAW captures inherit their load-time value
    /// there, but rawprepare's processing unconditionally resets to 1.0
    /// (`src/iop/rawprepare.c:447`), so nothing downstream can tell. Levels
    /// start at RGB + 8-bit like the pipe init (`pixelpipe_hb.c:306`).
    #[must_use]
    pub fn from_image(image: &ImageInfo) -> Self {
        Self {
            buf_in: Roi::new(
                0,
                0,
                i32::try_from(image.width).unwrap_or(i32::MAX),
                i32::try_from(image.height).unwrap_or(i32::MAX),
                1.0,
            ),
            cfa: image.raw.map_or(CfaPattern::None, |raw| raw.cfa),
            channels: image.format.channel_count(),
            datatype: BufferDataType::Float,
            processed_maximum: [1.0; 4],
            temperature: TemperatureState {
                enabled: false,
                coeffs: [1.0; 4],
                late_correction: false,
                // `dt_dev_init_chroma` (`develop.c`): unit pairs, flag clear.
                as_shot: [1.0; 4],
                d65_coeffs: [1.0; 4],
            },
            work_profile: WorkProfile::None,
            output_profile: WorkProfile::None,
            output_levels: OutputLevels::default(),
            sensor_levels: None,
            linear_pass: LinearPass::default(),
        }
    }

    /// Points the input-buffer descriptor at `format`: the pipe calls this
    /// before every node's processing, so modules always read the descriptor
    /// of the buffer they are actually given.
    pub fn set_input(&mut self, format: PixelFormat) {
        self.channels = format.channel_count();
        self.datatype = BufferDataType::Float;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::super::{CfaColor, ColorSpace, RawFacts};
    use super::{BufferDataType, CfaPattern, ImageInfo, PipeState, PixelFormat, WorkProfile};

    fn raw_info(cfa: CfaPattern) -> ImageInfo {
        ImageInfo::new(64, 64, ColorSpace::Raw)
            .with_format(PixelFormat::MonoF32)
            .with_raw(RawFacts {
                black: [0; 4],
                white: 1,
                wb: [1.0; 4],
                xyz_to_cam_d65: None,
                cam_to_xyz_d65: None,
                cfa,
                crop_x: 0,
                crop_y: 0,
                p_width: 64,
                p_height: 64,
                uncropped_width: 64,
                uncropped_height: 64,
                linear_response_limit: 1.0,
                iso: 0.0,
                hdr: false,
                four_bayer: false,
                s_raw: false,
                monochrome: false,
                monochrome_bayer: false,
                load_ok: true,
                camera_missing_sample: false,
            })
    }

    #[test]
    fn starts_from_image_facts() {
        let bayer = CfaPattern::Bayer([
            CfaColor::Red,
            CfaColor::Green,
            CfaColor::Green,
            CfaColor::Blue,
        ]);
        let state = PipeState::from_image(&raw_info(bayer));
        assert_eq!(state.cfa, bayer);
        assert_eq!(state.channels, 1);
        assert_eq!(state.datatype, BufferDataType::Float);
        assert_eq!(state.processed_maximum, [1.0; 4]);
        assert!(!state.temperature.enabled);
        assert_eq!(state.temperature.coeffs, [1.0; 4]);
        assert_eq!(state.work_profile, WorkProfile::None);
    }

    #[test]
    fn starts_patternless_without_raw_facts() {
        let state = PipeState::from_image(&ImageInfo::new(8, 8, ColorSpace::Rgb));
        assert_eq!(state.cfa, CfaPattern::None);
        assert_eq!(state.channels, 4);
    }

    #[test]
    fn input_descriptor_follows_the_format() {
        let mut state = PipeState::from_image(&ImageInfo::new(8, 8, ColorSpace::Rgb));
        state.set_input(PixelFormat::MonoF32);
        assert_eq!(state.channels, 1);
        assert_eq!(state.datatype, BufferDataType::Float);
    }

    #[test]
    fn levels_start_rgb_8bit_like_the_pipe_init() {
        use super::{OutputChannels, OutputLevels, OutputPrecision};
        let state = PipeState::from_image(&ImageInfo::new(8, 8, ColorSpace::Rgb));
        assert_eq!(
            state.output_levels,
            OutputLevels {
                channels: OutputChannels::Rgb,
                precision: OutputPrecision::Int8,
            }
        );
        assert_eq!(OutputLevels::default(), state.output_levels);
    }

    #[test]
    fn stays_stack_sized() {
        // Two shared work-profile slots (24 bytes each on 64-bit); the rest
        // stays stack-resident. The full-frame input anchor (`Roi`, five
        // fields = 20 bytes) rides along for flip's mirror axes: 220 -> 240
        // with alignment.
        assert!(
            size_of::<PipeState>() <= 240,
            "{} bytes",
            size_of::<PipeState>()
        );
    }
}
