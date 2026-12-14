// SPDX-License-Identifier: GPL-3.0-or-later
//! Drawn masks: the circle, ellipse, gradient and path shape models and their
//! rasterizers (B14-1a; ellipse B14-1b; path B14-1b′-4a; Lab L parametric
//! member B14-1c-c-1).
//!
//! Upstream counterpart: one flexi mask group whose members are the shapes
//! listed here (`_group_get_mask_roi_flexi`, `src/develop/masks/group.c:1001`)
//! folded with one of the seven operators (maximum by default), plus the
//! group's output invert and opacity and the four shape rasterizers
//! (`_circle_get_mask_roi`, `src/develop/masks/circle.c:1151`;
//! `_ellipse_get_mask_roi`, `src/develop/masks/ellipse.c:1790` with
//! `_fill_mask`, `:1472`; `_gradient_get_mask_roi`,
//! `src/develop/masks/gradient.c:1238`; `_path_get_mask_roi`,
//! `src/develop/masks/path.c:5466`). Shapes are
//! stored in input-image normalized coordinates, darktable's unit: centers and
//! anchors are fractions of width/height, radii and borders fractions of
//! `min(width, height)`, rotations in degrees.
//!
//! Shapes normalize against the uncropped pipe input, like upstream
//! (`pipe->iwidth/iheight` is the whole raw buffer). The pipeline models the
//! loader crop with [`CropSpace`]; every other module transform (flip/crop/
//! ashift/lens ahead) reaches the rasterizers through [`MaskSpace`]'s batch
//! methods, which the pipeline implements over its committed chain.
//!
//! Rasterization is not pixel-exact algebra: upstream evaluates the shapes on
//! a sparse grid and bilinearly interpolates, so every expression below keeps
//! the C operation order (left-associative multiplies, `f * f`, the
//! `(grid - ii) * (grid - jj)` grouping) and the C macro semantics for
//! `CLIP`/`MAX` (a NaN passes through `MAX`'s comparison, which Rust's
//! `f32::max` would not do). The `mask_oracle` gate compares every sample's
//! bits against the verbatim upstream functions.

// Pixel geometry stays far below 2^24 and the C casts are truncations by
// design (the verbatim expressions do the same), so both casts are exact in
// the domain the pipeline feeds.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use serde::{Deserialize, Serialize};

use crate::blendif;
use crate::path::{PathNode, path_mask_roi, sincos_f32};
use crate::{BlendError, mask_ffi};

// The blendif Lab transcription is exercised directly by the `mask_oracle`
// gate; re-exported here because `blendif` is a private module of this crate.
pub use crate::blendif::{compute_factor, make_mask_lab, process_parameters};

/// One circle form (`dt_masks_point_circle_t`, `masks.h:232-238`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CircleShape {
    /// Center `[x, y]`, fractions of the image width/height.
    pub center: [f32; 2],
    /// Hard radius, fraction of the smaller image side.
    pub radius: f32,
    /// Feathering width outside the hard radius, same unit.
    pub border: f32,
}

/// One gradient form (`dt_masks_point_gradient_t`, `masks.h:289-298`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientShape {
    /// Anchor `[x, y]`, fractions of the image width/height.
    pub anchor: [f32; 2],
    /// Rotation in degrees; the renderer evaluates `-rotation`.
    pub rotation: f32,
    /// Compression (the sigmoid width); the renderer floors it at 0.001.
    pub compression: f32,
    /// Steepness, stored but unused by the ROI renderer.
    pub steepness: f32,
    /// Curvature of the falloff line.
    pub curvature: f32,
    /// `dt_masks_gradient_states_t`: `true` = linear, `false` = sigmoidal.
    pub linear: bool,
}

/// One ellipse form (`dt_masks_point_ellipse_t`, `masks.h:240-247`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EllipseShape {
    /// Center `[x, y]`, fractions of the image width/height.
    pub center: [f32; 2],
    /// Hard radii `[x, y]`, fractions of the smaller image side.
    pub radius: [f32; 2],
    /// Rotation in degrees; the ROI renderer uses it as-is (no 90° shift).
    pub rotation: f32,
    /// Feathering width outside the hard radii, same unit as `radius`.
    pub border: f32,
    /// `DT_MASKS_ELLIPSE_PROPORTIONAL`: the border is a fraction of the
    /// radius instead of the smaller image side.
    #[serde(default)]
    pub proportional: bool,
}

/// The colorspace a parametric member's channel bits were made in
/// (`dt_masks_point_parametric_t.colorspace`, `blend.h:241-254`).
///
/// This wave only reaches `DEVELOP_BLEND_CS_LAB = 2`: the pipeline's
/// parametric transcription is the Lab make-mask, and `ParametricShape::validate`
/// admits only `channel == 0` (the Lab L row). The enum carries the upstream
/// numeric code so the hash and a future XMP reader stay wire-faithful; a
/// second colorspace is a new variant, not a new field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParametricColorspace {
    /// `DEVELOP_BLEND_CS_LAB` (2).
    #[default]
    Lab,
}

impl ParametricColorspace {
    /// The upstream numeric code, folded by [`MaskSpec::hash64`].
    fn code(self) -> u32 {
        match self {
            Self::Lab => 2,
        }
    }
}

/// Serde for the fixed-size range / boost arrays: serde's built-in impls stop
/// at 32 elements, so both fields travel as JSON arrays and read back through
/// an exact-length check. The wire shape is what a plain `[f32; N]` would
/// produce.
mod array_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S, const N: usize>(value: &[f32; N], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        value.as_slice().serialize(serializer)
    }

    pub fn deserialize<'de, D, const N: usize>(deserializer: D) -> Result<[f32; N], D::Error>
    where
        D: Deserializer<'de>,
    {
        let values = Vec::<f32>::deserialize(deserializer)?;
        let len = values.len();
        let array: [f32; N] = values
            .try_into()
            .map_err(|_| serde::de::Error::invalid_length(len, &"an array of the fixed length"))?;
        Ok(array)
    }
}

/// One parametric (blendif) member: `dt_masks_point_parametric_t`
/// (`blend.h:241-254`, 340 bytes).
///
/// A parametric member has no geometry. Its mask is the module's input /
/// output pixels filtered through the member's own ranges; upstream fills
/// the member's plane with 1.0 and lets `blendif_lab_make_mask` multiply the
/// channel responses into it (`_parametric_get_mask_roi`,
/// `src/develop/masks/parametric.c:166-269`). Both the input and the output
/// range of the channel refine the mask; `in_out` only picks which slider the
/// panel shows, so it is stored and never read here (same treatment as
/// [`PathNode::state`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParametricShape {
    /// Active channel bits plus their polarity bits at `16..`
    /// (`DEVELOP_BLENDIF_L_in = 0`, `_L_out = 4`; polarity
    /// `1 << (channel + 16)`). Validated to those four bits only.
    pub blendif: u32,
    /// Raw ranges, four per channel (`DEVELOP_BLENDIF_SIZE = 16` channels):
    /// low-start, low-end, high-start, high-end, each 0..1.
    #[serde(with = "array_serde")]
    pub parameters: [f32; 64],
    /// Per-channel range boost (`exp2f` gain). Validated to all zeros this
    /// wave: a non-zero boost is a libm `exp2f` input that needs its own
    /// bit gate before it can be admitted.
    #[serde(with = "array_serde")]
    pub boost: [f32; 16],
    /// The colorspace the ranges were made in; Lab only.
    #[serde(default)]
    pub colorspace: ParametricColorspace,
    /// Index into the colorspace's channel table; only 0 (Lab L) is admitted.
    pub channel: u32,
    /// GUI-only slider choice upstream (`dt_masks_param_view_t` low bits);
    /// stored, never read.
    pub in_out: u32,
    /// Bit 0: the input range is off; bit 1: the output range is off. Old
    /// edits still carry these (`blend_gui.c:14466-14469`), so they are
    /// honored rather than refused: the bits are cleared from `blendif`
    /// before `make_mask`.
    pub disabled: u32,
}

/// A drawn shape, tagged by `"kind"` on the wire.
// The parametric variant carries the upstream 340-byte point struct; it is a
// member-level value, not a hot per-pixel enum, so the size spread is fine.
#[expect(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    /// A circle with quadratic falloff.
    Circle(CircleShape),
    /// A rotated, optionally curved gradient.
    Gradient(GradientShape),
    /// A rotated ellipse with per-axis radii.
    Ellipse(EllipseShape),
    /// A free-form Bezier outline with per-node feathering.
    Path(PathShape),
    /// A pixel-value (blendif) member with no geometry.
    Parametric(ParametricShape),
}

/// One path form: the node list of one upstream path shape
/// (`dt_masks_point_path_t`, `masks.h:266-274`), in form order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathShape {
    /// Outline nodes in form order. Each node carries one
    /// `dt_masks_point_path_t`: `corner`/`ctrl1`/`ctrl2` are fractions of
    /// the image width/height, `border` fractions of the smaller side, and
    /// `state` (normal/user) is stored but never read by the renderer.
    pub nodes: Vec<PathNode>,
}

impl Shape {
    fn tag(&self) -> u8 {
        match self {
            Shape::Circle(_) => 0,
            Shape::Gradient(_) => 1,
            Shape::Ellipse(_) => 2,
            Shape::Path(_) => 3,
            Shape::Parametric(_) => 4,
        }
    }

    /// Appends every float this shape carries (for the finiteness gate and
    /// the cache hash). Visit order is the hash order; the path arm walks
    /// node by node (`corner`, `ctrl1`, `ctrl2`, `border`), so reordering it
    /// would move the cache key.
    fn for_each_float(&self, mut f: impl FnMut(f32)) {
        match self {
            Shape::Circle(circle) => {
                for value in [
                    circle.center[0],
                    circle.center[1],
                    circle.radius,
                    circle.border,
                ] {
                    f(value);
                }
            }
            Shape::Gradient(gradient) => {
                for value in [
                    gradient.anchor[0],
                    gradient.anchor[1],
                    gradient.rotation,
                    gradient.compression,
                    gradient.steepness,
                    gradient.curvature,
                ] {
                    f(value);
                }
            }
            Shape::Ellipse(ellipse) => {
                for value in [
                    ellipse.center[0],
                    ellipse.center[1],
                    ellipse.radius[0],
                    ellipse.radius[1],
                    ellipse.rotation,
                    ellipse.border,
                ] {
                    f(value);
                }
            }
            Shape::Path(path) => {
                for node in &path.nodes {
                    for value in [
                        node.corner[0],
                        node.corner[1],
                        node.ctrl1[0],
                        node.ctrl1[1],
                        node.ctrl2[0],
                        node.ctrl2[1],
                        node.border[0],
                        node.border[1],
                    ] {
                        f(value);
                    }
                }
            }
            Shape::Parametric(parametric) => {
                for value in &parametric.parameters {
                    f(*value);
                }
                for value in &parametric.boost {
                    f(*value);
                }
            }
        }
    }
}

/// One member shape plus its fold settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaskShapeSettings {
    /// The shape, flattened onto this struct (`kind` picks the variant).
    #[serde(flatten)]
    pub shape: Shape,
    /// Fold opacity, 0..1, default 1.
    #[serde(default = "unit_opacity")]
    pub opacity: f32,
    /// `DT_MASKS_STATE_INVERSE`: fold `1 - value` instead of `value`.
    #[serde(default)]
    pub invert: bool,
}

fn unit_opacity() -> f32 {
    1.0
}

/// How a mask's members fold together: the flexi group's operator.
///
/// Each variant is one `DT_MASKS_STATE_FLEXI_*` bit of the group marker
/// (`group.c:1031-1036`); none set is [`Maximum`](Self::Maximum), the default.
/// The variant names the verbatim `dt_masks_combine_*` the members fold
/// through (`src/develop/masks/group.c`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskOperator {
    /// `dt_masks_combine_maximum` (`:643-667`), union: no state bit.
    #[default]
    Maximum,
    /// `DT_MASKS_STATE_FLEXI_SCREEN` (`1 << 9`):
    /// `dt_masks_combine_screen` (`:935-964`), the soft union `a + b - a*b`.
    Screen,
    /// `DT_MASKS_STATE_FLEXI_MINIMUM` (`1 << 12`):
    /// `dt_masks_combine_minimum` (`:669-693`).
    Minimum,
    /// `DT_MASKS_STATE_FLEXI_PRODUCT` (`1 << 15`):
    /// `dt_masks_combine_product` (`:905-932`).
    Product,
    /// `DT_MASKS_STATE_FLEXI_SUM` (`1 << 19`): `dt_masks_combine_sum`
    /// (`:728-752`), `min(1, a + b)`.
    Sum,
    /// `DT_MASKS_STATE_FLEXI_DIFFERENCE` (`1 << 20`): the first member less
    /// the others, `dt_masks_combine_difference` (`:702-726`).
    Difference,
    /// `DT_MASKS_STATE_FLEXI_EXCLUSION` (`1 << 21`):
    /// `dt_masks_combine_exclusion` (`:754-785`).
    Exclusion,
}

impl MaskOperator {
    /// The byte [`MaskSpec::hash64`] folds for this operator.
    fn tag(self) -> u8 {
        match self {
            Self::Maximum => 0,
            Self::Screen => 1,
            Self::Minimum => 2,
            Self::Product => 3,
            Self::Sum => 4,
            Self::Difference => 5,
            Self::Exclusion => 6,
        }
    }

    /// Whether the seed fills 1.0 rather than 0.0 (`group.c:1048-1050`:
    /// minimum and product do). In-place folding is decided separately by
    /// `first_in_place`, which is false for these two
    /// and for screen, sum and exclusion.
    fn seeds_one(self) -> bool {
        matches!(self, Self::Minimum | Self::Product)
    }

    fn first_in_place(self) -> bool {
        !matches!(
            self,
            Self::Minimum | Self::Product | Self::Screen | Self::Sum | Self::Exclusion
        )
    }
}

/// A drawn mask: its members in fold order, the fold operator, and the
/// group's two finishing settings.
///
/// Mirrors the flexi group's marker (`dt_masks_point_group_t`,
/// `masks.h:325-342`): `operator` is its `DT_MASKS_STATE_FLEXI_*` bits,
/// `invert_output` its `DT_MASKS_STATE_OP_INVERT` bit and `group_opacity` its
/// `group_opacity` field. All three default to the pre-B14-1c spelling and
/// are skipped when default, so an old spec's JSON and [`MaskSpec::hash64`]
/// stay byte-identical.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaskSpec {
    /// Member shapes, folded in this order.
    pub shapes: Vec<MaskShapeSettings>,
    /// How the members fold together; `maximum` (union) when absent.
    #[serde(default, skip_serializing_if = "is_default_operator")]
    pub operator: MaskOperator,
    /// `DT_MASKS_STATE_OP_INVERT`: invert the folded mask
    /// (`group.c:1187-1188`), before the group opacity.
    #[serde(default, skip_serializing_if = "is_false")]
    pub invert_output: bool,
    /// Multiplicative gain on the finished mask (`group.c:1195-1196`),
    /// applied after `invert_output`; 1 when absent.
    #[serde(default = "unit_opacity", skip_serializing_if = "is_unit_opacity")]
    pub group_opacity: f32,
}

// serde's `skip_serializing_if` predicates take a reference even for a
// one-byte field (the signature is serde's, not ours).
#[expect(clippy::trivially_copy_pass_by_ref)]
fn is_default_operator(operator: &MaskOperator) -> bool {
    *operator == MaskOperator::Maximum
}

#[expect(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

// The comparison is exact on purpose: the default must round-trip bit for bit.
#[expect(clippy::trivially_copy_pass_by_ref, clippy::float_cmp)]
fn is_unit_opacity(value: &f32) -> bool {
    *value == 1.0
}

impl MaskSpec {
    /// Builds a mask from its members, with the default operator, no output
    /// inversion and unit group opacity.
    #[must_use]
    pub fn new(shapes: Vec<MaskShapeSettings>) -> Self {
        Self {
            shapes,
            operator: MaskOperator::Maximum,
            invert_output: false,
            group_opacity: 1.0,
        }
    }

    /// Rejects a mask that could not render: no shapes, a non-finite number,
    /// a negative radius/border, an empty path, a parametric member with a
    /// channel or boost this wave cannot render, a member opacity or a group
    /// opacity outside 0..1.
    ///
    /// # Errors
    ///
    /// [`BlendError::MaskInvalid`] for any of the above.
    pub fn validate(&self) -> Result<(), BlendError> {
        if self.shapes.is_empty() {
            return Err(BlendError::MaskInvalid);
        }
        if !self.group_opacity.is_finite() || self.group_opacity < 0.0 || self.group_opacity > 1.0 {
            return Err(BlendError::MaskInvalid);
        }
        for member in &self.shapes {
            if !member.opacity.is_finite() || member.opacity < 0.0 || member.opacity > 1.0 {
                return Err(BlendError::MaskInvalid);
            }
            if member.shape.has_non_finite() {
                return Err(BlendError::MaskInvalid);
            }
            if let Shape::Circle(circle) = &member.shape {
                // A zero-size circle has no outline to walk (upstream would
                // build zero points and read uninitialized bounds); reject
                // it instead of matching undefined behavior.
                if circle.radius < 0.0
                    || circle.border < 0.0
                    || circle.radius + circle.border <= 0.0
                {
                    return Err(BlendError::MaskInvalid);
                }
            }
            if let Shape::Ellipse(ellipse) = &member.shape {
                // Same rule as the circle, axis by axis: reject only when
                // neither axis has an outline (zero points, `l == 0`). One
                // degenerate axis is a drawable line segment, and a zero
                // radius with a positive equidistant border is a disc.
                let total = |radius: f32| {
                    if ellipse.proportional {
                        radius * (1.0 + ellipse.border)
                    } else {
                        radius + ellipse.border
                    }
                };
                if ellipse.radius[0] < 0.0
                    || ellipse.radius[1] < 0.0
                    || ellipse.border < 0.0
                    || (total(ellipse.radius[0]) <= 0.0 && total(ellipse.radius[1]) <= 0.0)
                {
                    return Err(BlendError::MaskInvalid);
                }
            }
            if let Shape::Path(path) = &member.shape {
                // An empty node list has no outline to walk: upstream returns
                // 0 and leaves the buffer alone (`NotEnoughPoints`), so the
                // mask contributes nothing, same as the other shapes'
                // zero-outline arms. Negative feather radii are accepted,
                // not clamped: the C border math is linear in the radius
                // (the segment p-array carries `cw * border * min(wd, ht)`,
                // `src/develop/masks/path.c:1605-1629`), so a negative value
                // mirrors the feather instead of breaking an invariant, and
                // the transcription reproduces the oracle bit for bit
                // (bit-for-bit pinned by `path_negative_border_matches_oracle` in
                // `crates/lightamer-pipeline/tests/mask_oracle.rs`: a sharp
                // quadrilateral, scale 1.0, identity space; the 12-group ad-hoc
                // probe during B14-1b'-4a agreed). Upstream's load-time
                // sanitize only repairs non-finite first-node borders
                // (`src/develop/masks/masks.c:2508-2522`); `state` is never
                // read by the renderer, so neither it nor the sign of
                // `border` is validated here.
                if path.nodes.is_empty() {
                    return Err(BlendError::MaskInvalid);
                }
            }
            if let Shape::Parametric(parametric) = &member.shape {
                // The admitted bits: Lab L input / output and their polarity
                // bits. Anything else is a channel this wave cannot render
                // (A/B/C/h), or a bit the upstream field never sets.
                if parametric.blendif & !0x0011_0011 != 0 {
                    return Err(BlendError::MaskInvalid);
                }
                if parametric.channel != 0 {
                    return Err(BlendError::MaskInvalid);
                }
                // A non-zero boost is refused: `exp2f` is a libm call and
                // needs its own bit gate first. The numeric test keeps -0.0
                // admitted, exactly like `exp2f(-0.0) == 1.0` upstream.
                if parametric.boost.iter().any(|boost| *boost != 0.0) {
                    return Err(BlendError::MaskInvalid);
                }
                // `disabled` is NOT rejected: old edits carry it
                // (`blend_gui.c:14466-14469`) and upstream still renders,
                // clearing the bit-selected range from `blendif`.
                // Non-finite ranges are caught by `has_non_finite` above.
            }
        }
        Ok(())
    }

    /// Whether any carried float is NaN or infinite: the settings writer
    /// refuses these (a JSON `null` would never read back the same mask).
    #[must_use]
    pub fn has_non_finite(&self) -> bool {
        !self.group_opacity.is_finite()
            || self
                .shapes
                .iter()
                .any(|member| !member.opacity.is_finite() || member.shape.has_non_finite())
    }

    /// Stable 64-bit identity of the mask (FNV-1a over every field, floats by
    /// bits): the pipeline folds it into the node's cache key, so two masks
    /// that differ in any rendered value must differ here.
    ///
    /// Fold order per member: the shape tag, the opacity bits, the invert
    /// flag, every float in `Shape::for_each_float` order, then the variant
    /// flags (`linear`, `proportional`). A path member folds two more words
    /// after its floats: the node count (`u64` little-endian, same width as
    /// the member count) and every node's `state` (`u32` little-endian, in
    /// node order). A parametric member folds five `u32` little-endian words
    /// after its 64 ranges and 16 boosts, in this fixed order: `blendif`,
    /// `disabled`, the colorspace code, `channel`, `in_out`. Earlier members'
    /// bytes never move, so pre-path and pre-parametric snapshots keep their
    /// keys bit for bit.
    ///
    /// After the members the group settings fold, **only when non-default**,
    /// in this fixed order: the operator tag byte `0x10` then the operator's
    /// own byte, the invert-output tag `0x11`, the group-opacity tag `0x12`
    /// then its bits. The bytes are fixed: none may collide with a shape tag
    /// (0-4), so every default spec keeps its pre-B14-1c key.
    #[must_use]
    pub fn hash64(&self) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        let mut fold = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        fold(&(self.shapes.len() as u64).to_le_bytes());
        for member in &self.shapes {
            fold(&[member.shape.tag()]);
            fold(&member.opacity.to_bits().to_le_bytes());
            fold(&[u8::from(member.invert)]);
            member.shape.for_each_float(|value| {
                fold(&value.to_bits().to_le_bytes());
            });
            if let Shape::Gradient(gradient) = &member.shape {
                fold(&[u8::from(gradient.linear)]);
            }
            if let Shape::Ellipse(ellipse) = &member.shape {
                fold(&[u8::from(ellipse.proportional)]);
            }
            if let Shape::Path(path) = &member.shape {
                fold(&(path.nodes.len() as u64).to_le_bytes());
                for node in &path.nodes {
                    fold(&node.state.to_le_bytes());
                }
            }
            if let Shape::Parametric(parametric) = &member.shape {
                // After the floats, in this fixed order: the active/polarity
                // bits, the disabled bits, the colorspace code, the channel
                // index and the GUI-only `in_out`.
                fold(&parametric.blendif.to_le_bytes());
                fold(&parametric.disabled.to_le_bytes());
                fold(&parametric.colorspace.code().to_le_bytes());
                fold(&parametric.channel.to_le_bytes());
                fold(&parametric.in_out.to_le_bytes());
            }
        }
        if self.operator != MaskOperator::Maximum {
            fold(&[0x10, self.operator.tag()]);
        }
        if self.invert_output {
            fold(&[0x11]);
        }
        if self.group_opacity.to_bits() != 1.0f32.to_bits() {
            fold(&[0x12]);
            fold(&self.group_opacity.to_bits().to_le_bytes());
        }
        hash
    }
}

impl Shape {
    fn has_non_finite(&self) -> bool {
        let mut bad = false;
        self.for_each_float(|value| {
            if !value.is_finite() {
                bad = true;
            }
        });
        bad
    }
}

/// The rectangle a rasterizer touched, `[x0, x1) x [y0, y1)`: upstream's
/// `dt_masks_extent_t` (`masks.h:361-364`), the optional output the ROI
/// rasterizers fill so the caller can fold only the written window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskExtent {
    /// Left edge (inclusive).
    pub x0: i32,
    /// Top edge (inclusive).
    pub y0: i32,
    /// Right edge (exclusive).
    pub x1: i32,
    /// Bottom edge (exclusive).
    pub y1: i32,
}

/// The region a mask is rasterized over, plus the facts its coordinates need.
///
/// `x`/`y`/`width`/`height` are the module's output region in pipe pixels,
/// `scale` its resolution factor, `image_width`/`image_height` the uncropped
/// pipe input (upstream `piece->pipe->iwidth/iheight`, which is the whole raw
/// buffer: the loader crops *inside* the pipe, `imageio_rawspeed.cc:323-324`).
/// Shapes normalize against these, not against the active area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoiGeometry {
    /// Left edge of the region.
    pub x: i32,
    /// Top edge of the region.
    pub y: i32,
    /// Region width in pixels.
    pub width: i32,
    /// Region height in pixels.
    pub height: i32,
    /// Resolution relative to the input image.
    pub scale: f32,
    /// Uncropped pipe input width.
    pub image_width: u32,
    /// Uncropped pipe input height.
    pub image_height: u32,
}

/// Maps between the module's input pixels and the input image's.
///
/// Upstream's `dt_dev_distort_transform_plus` / `_backtransform_plus` chain
/// every distortion module up to and including the blended one
/// (`DT_DEV_TRANSFORM_DIR_BACK_INCL`; kernel `develop.c:3229-3299`).
/// Both hook points work in full-resolution input pixels: the rasterizer
/// divides region pixels by `RoiGeometry::scale` before calling this trait,
/// exactly like the C rasterizers (`(grid * i + px) * iscale`).
pub trait MaskSpace {
    /// Module input pixel → input-image pixel (`backtransform_plus`).
    fn roi_to_input(&self, point: [f32; 2]) -> [f32; 2];
    /// Input-image pixel → module input pixel (`transform_plus`).
    fn input_to_roi(&self, point: [f32; 2]) -> [f32; 2];

    /// Batch [`MaskSpace::roi_to_input`] over flat xy pairs
    /// (upstream `dt_dev_distort_backtransform_plus`,
    /// `src/develop/develop.c:4227-4239`).
    ///
    /// The rasterizers hand every point array over once, like the C call
    /// sites (`src/develop/masks/circle.c:1305-1307`): a chain walks each
    /// module with the whole array, so a corrected `lens` builds its
    /// modifier once instead of once per point. The default runs
    /// [`MaskSpace::roi_to_input`] point by point; a trailing odd value
    /// stays untouched.
    fn roi_to_input_points(&self, points: &mut [f32]) {
        for pair in points.as_chunks_mut::<2>().0 {
            *pair = self.roi_to_input(*pair);
        }
    }

    /// Batch [`MaskSpace::input_to_roi`] over flat xy pairs
    /// (upstream `dt_dev_distort_transform_plus`, `develop.c:4212-4224`).
    ///
    /// Same contract as [`MaskSpace::roi_to_input_points`]: one call per
    /// point array, the default point by point, a trailing odd value stays
    /// untouched.
    fn input_to_roi_points(&self, points: &mut [f32]) {
        for pair in points.as_chunks_mut::<2>().0 {
            *pair = self.input_to_roi(*pair);
        }
    }
}

/// The identity space: no geometry module before the blended module.
#[derive(Clone, Copy, Debug, Default)]
pub struct IdentitySpace;

impl MaskSpace for IdentitySpace {
    fn roi_to_input(&self, point: [f32; 2]) -> [f32; 2] {
        point
    }

    fn input_to_roi(&self, point: [f32; 2]) -> [f32; 2] {
        point
    }
}

/// The loader's crop translation: upstream's rawprepare `distort_*` for the
/// crop the decoder applied before the pipe (`iop/rawprepare.c:208-256`).
///
/// The offsets are whole input pixels. Upstream scales them by
/// `piece->buf_in.scale / piece->iscale`, which is 1 for this pipeline: the
/// theoretical full buffer starts at scale 1 (`pixelpipe_hb.c:4060`) and the
/// pipe input is the uncropped frame at full resolution. Subtracting on the
/// way into the pipe and adding back on the way out keeps the mask in the
/// uncropped frame the shapes normalize against.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CropSpace {
    /// Horizontal crop offset (`rawprepare` `left`).
    pub crop_x: f32,
    /// Vertical crop offset (`rawprepare` `top`).
    pub crop_y: f32,
}

impl CropSpace {
    /// Builds the space for a loader crop (`crop_x`/`crop_y` from the sensor
    /// facts; the C expression casts each to `f32` before adding).
    #[must_use]
    pub fn new(crop_x: i32, crop_y: i32) -> Self {
        // Pixel offsets stay far below 2^24, so both casts are exact.
        #[expect(clippy::cast_precision_loss)]
        Self {
            crop_x: crop_x as f32,
            crop_y: crop_y as f32,
        }
    }
}

impl MaskSpace for CropSpace {
    fn roi_to_input(&self, point: [f32; 2]) -> [f32; 2] {
        [point[0] + self.crop_x, point[1] + self.crop_y]
    }

    fn input_to_roi(&self, point: [f32; 2]) -> [f32; 2] {
        [point[0] - self.crop_x, point[1] - self.crop_y]
    }
}

/// C `MAX` (glib): a NaN operand passes through, unlike `f32::max`.
#[inline]
fn max_c(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// C `MIN` (glib).
#[inline]
fn min_c(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// glib `CLAMP`: a NaN operand passes through (both comparisons false),
/// which is what upstream's `CLAMP(ratio, 0.0f, 1.0f)` does at a zero-width
/// feather (`border == 0` on the rim).
#[inline]
fn clamp_c(x: f32, low: f32, high: f32) -> f32 {
    if x > high {
        high
    } else if x < low {
        low
    } else {
        x
    }
}

/// glib `CLAMP` on integers.
#[inline]
fn clamp_i(x: i32, low: i32, high: i32) -> i32 {
    if x > high {
        high
    } else if x < low {
        low
    } else {
        x
    }
}

/// Upstream `CLIP` (`common/math.h:86-87`): NaN compares false and lands on
/// `0.0`. Deliberately not [`clamp_c`]: glib's `CLAMP` passes NaN through,
/// which the circle's rim ratio needs; the ellipse's `0/0` feather ratio
/// must give zero instead.
#[inline]
fn clip_c(x: f32) -> f32 {
    if x >= 0.0 {
        if x <= 1.0 { x } else { 1.0 }
    } else {
        0.0
    }
}

/// Upstream's scale-dependent grid step
/// (`CLAMP((10.0f * roi->scale + 2.0f) / 3.0f, 1, 4)` assigned to `int`).
fn grid_of(scale: f32) -> i32 {
    let value = (10.0f32 * scale + 2.0f32) / 3.0f32;
    // `scale` is validated finite and positive, so `clamp` and the C
    // macro sequence agree; the assignment truncates toward zero.
    value.clamp(1.0, 4.0) as i32
}

/// `dt_masks_roundup` (`masks.h:1846-1851`).
fn roundup(num: i32, mult: i32) -> i32 {
    let rem = num % mult;
    if rem == 0 { num } else { num + mult - rem }
}

/// Guide images for a parametric member: the module's input and output
/// planes in the blend colorspace (Lab this wave), four channels per pixel,
/// row-major (`piece->blend_refine_guide_in` / `_out`).
///
/// The guides cover exactly the region the rasterizer writes: `width ×
/// height` pixels, `width × height × 4` lanes each. A parametric member has
/// no geometry, so its values are read by pixel index, unlike the drawn
/// shapes, which normalize against the image.
#[derive(Clone, Copy, Debug)]
pub struct ParametricGuides<'a> {
    /// Module input pixels.
    pub input: &'a [f32],
    /// Module output pixels.
    pub output: &'a [f32],
    /// Region width in pixels.
    pub width: usize,
    /// Region height in pixels.
    pub height: usize,
}

/// Rasterizes `spec` over `roi` into `out` (row-major, one value per pixel),
/// with no guide images: a parametric member renders as a plane of 1.0
/// (upstream's "no guide image available, mask = 1",
/// `parametric.c:184-189`). Drawn shapes are unaffected.
///
/// The loop is `_group_get_mask_roi_flexi` (`src/develop/masks/group.c`
/// `:1001-1199`) without the extent channel: the seed follows the operator
/// (`:1048-1050`), the first member folds in place only for maximum and
/// difference (`:1061`, `:1137-1138`, `_fold_first_maximum`), every other
/// member draws into a cleared scratch plane and folds through its operator's
/// `dt_masks_combine_*` (`:1139-1153`), then the output inverts (`:1187-1188`)
/// and the group opacity scales it (`:1195-1196`).
///
/// The extent channel (`_fold_extent`, `:818-888`) is deliberately not
/// transcribed: upstream's comment and every arm give bit-for-bit the same
/// plane as the whole-frame fold (outside the drawn rectangle a member is 0,
/// and minimum/product/seed folds clear or keep the row exactly as the
/// whole-frame expression does), and the 22 MP gate of B14-1c-b checks the
/// whole-frame form against the baseline binary, which does take that path.
///
/// The empty-group fallback (`group.c:1165-1174` fills the plane with 1.0
/// and returns 0) is reachable since the parametric member arrived: a spec
/// whose members are all neutral parametric ranges folds to zero counted
/// members. It fills 1.0 and returns before the group invert and opacity,
/// like the upstream early return.
///
/// # Errors
///
/// [`BlendError::MaskInvalid`] for an invalid spec or region;
/// [`BlendError::ShapeMismatch`] when `out` is not `width * height` long.
pub fn rasterize(
    spec: &MaskSpec,
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    out: &mut [f32],
) -> Result<(), BlendError> {
    rasterize_with_guides(spec, roi, space, None, out)
}

/// Rasterizes with the module's input / output planes available to parametric
/// members.
///
/// `guides` is `None` for a chain that has no guide images (the parametric
/// member's plane stays 1.0); `Some` must match the output region exactly.
/// Drawn shapes ignore the guides.
///
/// # Errors
///
/// [`BlendError::MaskInvalid`] for an invalid spec or region, and for a
/// parametric member whose channels this wave cannot render;
/// [`BlendError::ShapeMismatch`] when `out` is not `width * height` long or
/// the guides are not `width × height` four-channel pixels.
pub fn rasterize_with_guides(
    spec: &MaskSpec,
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    guides: Option<&ParametricGuides<'_>>,
    out: &mut [f32],
) -> Result<(), BlendError> {
    spec.validate()?;
    if roi.width < 0 || roi.height < 0 || !roi.scale.is_finite() || roi.scale <= 0.0 {
        return Err(BlendError::MaskInvalid);
    }
    let width = usize::try_from(roi.width).map_err(|_| BlendError::MaskInvalid)?;
    let height = usize::try_from(roi.height).map_err(|_| BlendError::MaskInvalid)?;
    let pixels = width.checked_mul(height).ok_or(BlendError::MaskInvalid)?;
    if out.len() != pixels {
        return Err(BlendError::ShapeMismatch);
    }
    if let Some(guides) = guides {
        let lanes = pixels.checked_mul(4).ok_or(BlendError::MaskInvalid)?;
        if guides.width != width
            || guides.height != height
            || guides.input.len() != lanes
            || guides.output.len() != lanes
        {
            return Err(BlendError::ShapeMismatch);
        }
    }
    if pixels == 0 {
        return Ok(());
    }
    // `group.c:1048-1050`: minimum and product seed 1.0 (everything), the
    // rest 0.0 (nothing); maximum and difference then copy their first member
    // onto that zero seed.
    let operator = spec.operator;
    let first_in_place = operator.first_in_place();
    out.fill(if operator.seeds_one() { 1.0 } else { 0.0 });
    // Upstream allocates the scratch plane on the first member that cannot
    // fold in place (`group.c:1062-1067`), so a one-member maximum allocates
    // nothing.
    let mut scratch: Option<Vec<f32>> = None;
    // `nb_folded` / `nb_members` (`group.c:1056-1057`): every member renders
    // (parametric no-ops included), only the count differs.
    let mut counted = 0usize;
    for (folded, member) in spec.shapes.iter().enumerate() {
        let in_place = first_in_place && folded == 0;
        if in_place {
            draw_member(&member.shape, roi, space, guides, out)?;
            fold_shape(out, member.opacity, member.invert);
        } else {
            let plane = scratch.get_or_insert_with(|| vec![0.0f32; pixels]);
            plane.fill(0.0);
            draw_member(&member.shape, roi, space, guides, plane)?;
            fold_into(operator, out, plane, member.opacity, member.invert);
        }
        if member_counts(&member.shape, member.invert) {
            counted += 1;
        }
    }
    if counted == 0 {
        // `group.c:1165-1174`: "no active mask element" renders as a fully
        // opaque mask. Upstream returns 0 right here, before the group
        // invert and the group opacity, and so do we.
        out.fill(1.0);
        return Ok(());
    }
    // `group.c:1187-1188`: the true group invert, on the finished fold.
    if spec.invert_output {
        for value in out.iter_mut() {
            *value = 1.0f32 - *value;
        }
    }
    // `group.c:1195-1196`: group opacity, after the invert. Upstream compares
    // `!= 1.0f` exactly; the bits are the same test for every value `validate`
    // lets through, and the hash folds the same bits.
    if spec.group_opacity.to_bits() != 1.0f32.to_bits() {
        for value in out.iter_mut() {
            *value *= spec.group_opacity;
        }
    }
    Ok(())
}

/// The member mask at one pixel: upstream's `opacity * (inverted ? 1 - new :
/// new)`, computed inside every `dt_masks_combine_*`.
#[inline]
fn member_mask(raw: f32, opacity: f32, invert: bool) -> f32 {
    if invert {
        opacity * (1.0f32 - raw)
    } else {
        opacity * raw
    }
}

/// `both_positive` (`group.c:695-700`): upstream returns an `int` that the
/// folds multiply as 0.0 / 1.0.
#[inline]
fn both_positive(a: f32, b: f32) -> f32 {
    if a > 0.0 && b > 0.0 { 1.0 } else { 0.0 }
}

/// First member fold (`_fold_first_maximum`, `group.c:967-991`): in place.
fn fold_shape(out: &mut [f32], opacity: f32, invert: bool) {
    for value in out.iter_mut() {
        let mask = member_mask(*value, opacity, invert);
        *value = max_c(0.0, mask);
    }
}

/// Whether a folded member counts as a contributor (`nb_members`,
/// `group.c:1161`): upstream does not count a parametric member at its full
/// range, because it restricts nothing (`dt_masks_parametric_is_noop`,
/// `parametric.c:62-77`), while an inverted one selects nothing and does
/// count. Every drawn form counts. The member is drawn and folded either
/// way; only the all-neutral fallback depends on this.
fn member_counts(shape: &Shape, invert: bool) -> bool {
    let Shape::Parametric(parametric) = shape else {
        return true;
    };
    if invert {
        return true;
    }
    !parametric_is_noop(parametric)
}

/// `dt_masks_parametric_is_noop` (`parametric.c:62-77`) for the Lab L row:
/// no polarity bit on either channel-table entry (`param_channels = {0, 4}`)
/// and both raw ranges exactly `{0, 0, 1, 1}`. `disabled` is not consulted
/// upstream and not consulted here: a disabled range still counts.
#[expect(clippy::indexing_slicing, clippy::float_cmp)] // fixed table offsets; exact zero/one is upstream's test
fn parametric_is_noop(parametric: &ParametricShape) -> bool {
    for channel in [0usize, 4] {
        if parametric.blendif & (1 << (channel + 16)) != 0 {
            return false;
        }
        let base = 4 * channel;
        let range = &parametric.parameters[base..base + 4];
        if range[0] != 0.0 || range[1] != 0.0 || range[2] != 1.0 || range[3] != 1.0 {
            return false;
        }
    }
    true
}

/// The later-member fold, dispatched once per member like upstream's
/// `else if` chain (`group.c:1139-1153`).
fn fold_into(operator: MaskOperator, out: &mut [f32], member: &[f32], opacity: f32, invert: bool) {
    match operator {
        MaskOperator::Maximum => combine_maximum(out, member, opacity, invert),
        MaskOperator::Minimum => combine_minimum(out, member, opacity, invert),
        MaskOperator::Screen => combine_screen(out, member, opacity, invert),
        MaskOperator::Product => combine_product(out, member, opacity, invert),
        MaskOperator::Sum => combine_sum(out, member, opacity, invert),
        MaskOperator::Difference => combine_difference(out, member, opacity, invert),
        MaskOperator::Exclusion => combine_exclusion(out, member, opacity, invert),
    }
}

/// `dt_masks_combine_maximum` (`group.c:643-667`): `dest = MAX(dest, mask)`.
fn combine_maximum(out: &mut [f32], member: &[f32], opacity: f32, invert: bool) {
    for (value, raw) in out.iter_mut().zip(member) {
        *value = max_c(*value, member_mask(*raw, opacity, invert));
    }
}

/// `dt_masks_combine_minimum` (`group.c:669-693`):
/// `dest = MIN(MAX(dest, 0), MAX(mask, 0))`.
fn combine_minimum(out: &mut [f32], member: &[f32], opacity: f32, invert: bool) {
    for (value, raw) in out.iter_mut().zip(member) {
        let mask = member_mask(*raw, opacity, invert);
        *value = min_c(max_c(*value, 0.0), max_c(mask, 0.0));
    }
}

/// `dt_masks_combine_screen` (`group.c:935-964`): `dest = d + mask - d * mask`.
fn combine_screen(out: &mut [f32], member: &[f32], opacity: f32, invert: bool) {
    for (value, raw) in out.iter_mut().zip(member) {
        let mask = member_mask(*raw, opacity, invert);
        let d = *value;
        *value = d + mask - d * mask;
    }
}

/// `dt_masks_combine_product` (`group.c:905-932`): `dest *= mask`.
fn combine_product(out: &mut [f32], member: &[f32], opacity: f32, invert: bool) {
    for (value, raw) in out.iter_mut().zip(member) {
        *value *= member_mask(*raw, opacity, invert);
    }
}

/// `dt_masks_combine_sum` (`group.c:728-752`): `dest = MIN(1, dest + mask)`.
fn combine_sum(out: &mut [f32], member: &[f32], opacity: f32, invert: bool) {
    for (value, raw) in out.iter_mut().zip(member) {
        let mask = member_mask(*raw, opacity, invert);
        *value = min_c(1.0, *value + mask);
    }
}

/// `dt_masks_combine_difference` (`group.c:702-726`):
/// `dest *= 1 - mask * both_positive(dest, mask)`.
fn combine_difference(out: &mut [f32], member: &[f32], opacity: f32, invert: bool) {
    for (value, raw) in out.iter_mut().zip(member) {
        let mask = member_mask(*raw, opacity, invert);
        *value *= 1.0f32 - mask * both_positive(*value, mask);
    }
}

/// `dt_masks_combine_exclusion` (`group.c:754-785`): with
/// `pos = both_positive(dest, mask)` and `neg = 1 - pos`,
/// `dest = pos * MAX((1 - dest) * mask, dest * (1 - mask)) + neg * MAX(dest,
/// mask)`.
fn combine_exclusion(out: &mut [f32], member: &[f32], opacity: f32, invert: bool) {
    for (value, raw) in out.iter_mut().zip(member) {
        let mask = member_mask(*raw, opacity, invert);
        let pos = both_positive(*value, mask);
        let neg = 1.0f32 - pos;
        let b1 = *value;
        *value = pos * max_c((1.0 - b1) * mask, b1 * (1.0 - mask)) + neg * max_c(b1, mask);
    }
}

/// Draws one member's raw plane: a drawn shape through its rasterizer, a
/// parametric member through `blendif_lab_make_mask`.
///
/// The caller sizes `out` to the region and has already validated it. A
/// parametric member with no guides keeps upstream's prefill
/// (`parametric.c:176-189`: "no guide image available, mask = 1"); the group
/// fold then applies the member's opacity and inversion like any other.
fn draw_member(
    shape: &Shape,
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    guides: Option<&ParametricGuides<'_>>,
    out: &mut [f32],
) -> Result<(), BlendError> {
    if let Shape::Parametric(parametric) = shape {
        match guides {
            None => {
                out.fill(1.0);
                Ok(())
            }
            Some(guides) => parametric_plane(parametric, guides, out),
        }
    } else {
        rasterize_shape(shape, roi, space, out)
    }
}

/// `_parametric_get_mask_roi` (`parametric.c:166-269`) for the Lab colorspace:
/// prefill 1.0, copy the member's own ranges over the module's empty ones,
/// clear the ranges its `disabled` bits switch off, force full opacity and
/// `ENABLED | CONDITIONAL`, keep the module's `mask_combine` (zero in this
/// model), and call the Lab make-mask.
///
/// The zero `mask_combine` is the model's: `_parametric_get_mask_roi` copies
/// the module's own (`tmp = *saved`, `parametric.c:219`), and this pipeline's
/// `MaskSpec` has no combine bits yet. A 1c-c-2 XMP load that meets
/// `DEVELOP_COMBINE_INV` / `_INCL` must carry them into the spec or refuse
/// the edit typed; dropping them silently would render a different mask than
/// upstream.
fn parametric_plane(
    parametric: &ParametricShape,
    guides: &ParametricGuides<'_>,
    out: &mut [f32],
) -> Result<(), BlendError> {
    out.fill(1.0);
    // Lab channel table `param_channels = {L_in = 0, L_out = 4}`; the only
    // admissible `channel` is 0, so both table entries are the L pair.
    let mut blendif = parametric.blendif;
    if parametric.disabled & 1 != 0 {
        blendif &= !(1 << 0);
    }
    if parametric.disabled & 2 != 0 {
        blendif &= !(1 << 4);
    }
    blendif::make_mask_lab(
        blendif,
        &parametric.parameters,
        &parametric.boost,
        // DEVELOP_MASK_ENABLED | DEVELOP_MASK_CONDITIONAL
        1 | (1 << 2),
        0,
        100.0,
        guides.input,
        guides.output,
        guides.width,
        guides.height,
        out,
    )
}

/// Rasterizes one shape into `out` (already zeroed; only the shape's drawn
/// rectangle is written).
///
/// The path arm passes `None` for the extent: this rasterizer pre-zeroes the
/// whole plane and folds the full plane, which is exactly the NULL-extent
/// contract (pinned by `roi_half_prefill_no_extent_matches_oracle`). The
/// outcome is discarded: `NotEnoughPoints` only fires on an empty node list,
/// which `validate` rejects before `rasterize` ever runs.
fn rasterize_shape(
    shape: &Shape,
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    out: &mut [f32],
) -> Result<(), BlendError> {
    match shape {
        Shape::Circle(circle) => rasterize_circle(circle, roi, space, out),
        Shape::Gradient(gradient) => rasterize_gradient(gradient, roi, space, out),
        Shape::Ellipse(ellipse) => rasterize_ellipse(ellipse, roi, space, out),
        Shape::Path(path) => path_mask_roi(&path.nodes, roi, space, out, None).map(|_| ()),
        // `draw_member` dispatches parametric members before this point; the
        // arm exists so the match stays exhaustive.
        Shape::Parametric(_) => Err(BlendError::MaskInvalid),
    }
}

/// `_circle_get_mask_roi` (`masks/circle.c:1151-1374`).
#[expect(
    clippy::similar_names,
    clippy::too_many_lines,
    clippy::indexing_slicing
)]
fn rasterize_circle(
    circle: &CircleShape,
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    out: &mut [f32],
) -> Result<(), BlendError> {
    let width = roi.width;
    let height = roi.height;
    let px = roi.x;
    let py = roi.y;
    let iscale = 1.0f32 / roi.scale;
    let grid = grid_of(roi.scale);
    let gw = (width + grid - 1) / grid + 1;
    let gh = (height + grid - 1) / grid + 1;

    let wi = i32::try_from(roi.image_width).map_err(|_| BlendError::MaskInvalid)?;
    let hi = i32::try_from(roi.image_height).map_err(|_| BlendError::MaskInvalid)?;
    let centerx = circle.center[0] * wi as f32;
    let centery = circle.center[1] * hi as f32;
    let mindim = wi.min(hi);
    let mindim_f = mindim as f32;
    // Left-associative, like the C expression: r*mindim*r*mindim.
    let radius2 = circle.radius * mindim_f * circle.radius * mindim_f;
    let total = (circle.radius + circle.border) * mindim_f;
    let total2 = total * total;
    let border2 = total2 - radius2;

    let raw_points = min_c(360.0, std::f32::consts::TAU * total2);
    // The cast to int truncates; the value is clamped to 360 above.
    let circpts = roundup(raw_points as i32, 8) as usize;

    let mut circ = vec![0.0f32; circpts * 2];
    for n in 0..circpts / 8 {
        let phi = (std::f32::consts::TAU * n as f32) / circpts as f32;
        let x = total * phi.cos();
        let y = total * phi.sin();
        let ix = 2 * n * 8;
        circ[ix] = centerx + x;
        circ[ix + 1] = centery + y;
        circ[ix + 2] = centerx + x;
        circ[ix + 3] = centery - y;
        circ[ix + 4] = centerx - x;
        circ[ix + 5] = centery + y;
        circ[ix + 6] = centerx - x;
        circ[ix + 7] = centery - y;
        circ[ix + 8] = centerx + y;
        circ[ix + 9] = centery + x;
        circ[ix + 10] = centerx + y;
        circ[ix + 11] = centery - x;
        circ[ix + 12] = centerx - y;
        circ[ix + 13] = centery + x;
        circ[ix + 14] = centerx - y;
        circ[ix + 15] = centery - x;
    }
    // One batch per point array, like `circle.c:1229-1231`.
    space.input_to_roi_points(&mut circ);

    let mut xmin = f32::MAX;
    let mut ymin = f32::MAX;
    let mut xmax = f32::MIN_POSITIVE;
    let mut ymax = f32::MIN_POSITIVE;
    for n in 0..circpts {
        let (x, y) = (circ[2 * n], circ[2 * n + 1]);
        if !(x.is_normal() && y.is_normal()) {
            continue;
        }
        xmin = min_c(xmin, x);
        ymin = min_c(ymin, y);
        xmax = max_c(xmax, x);
        ymax = max_c(ymax, y);
    }

    let bbxm = clamp_i(
        (xmin / iscale - px as f32).floor() as i32 / grid - 1,
        0,
        gw - 1,
    );
    let bb_xmax = clamp_i(
        (xmax / iscale - px as f32).ceil() as i32 / grid + 2,
        0,
        gw - 1,
    );
    let bbym = clamp_i(
        (ymin / iscale - py as f32).floor() as i32 / grid - 1,
        0,
        gh - 1,
    );
    let bb_ymax = clamp_i(
        (ymax / iscale - py as f32).ceil() as i32 / grid + 2,
        0,
        gh - 1,
    );
    let bbw = bb_xmax - bbxm + 1;
    let bbh = bb_ymax - bbym + 1;
    if bbw <= 1 || bbh <= 1 {
        return Ok(());
    }

    let count = usize::try_from(bbw * bbh).map_err(|_| BlendError::MaskInvalid)?;
    let mut points = vec![0.0f32; count * 2];
    for j in bbym..=bb_ymax {
        for i in bbxm..=bb_xmax {
            let index = ((j - bbym) * bbw + i - bbxm) as usize;
            points[index * 2] = (grid * i + px) as f32 * iscale;
            points[index * 2 + 1] = (grid * j + py) as f32 * iscale;
        }
    }
    // One batch per point array, like `circle.c:1305-1307`.
    space.roi_to_input_points(&mut points);

    for j in 0..bbh {
        for i in 0..bbw {
            let index = (j * bbw + i) as usize;
            let dx = points[2 * index] - centerx;
            let dy = points[2 * index + 1] - centery;
            let l2 = dx * dx + dy * dy;
            let ratio = (total2 - l2) / border2;
            let f = clamp_c(ratio, 0.0, 1.0);
            points[2 * index] = f * f;
        }
    }

    let endx = width.min(bb_xmax * grid);
    let endy = height.min(bb_ymax * grid);
    for j in (bbym * grid)..endy {
        let jj = j % grid;
        let mj = j / grid - bbym;
        for i in (bbxm * grid)..endx {
            let ii = i % grid;
            let mi = i / grid - bbxm;
            let mindex = (mj * bbw + mi) as usize;
            let value = (points[mindex * 2] * (grid - ii) as f32 * (grid - jj) as f32
                + points[(mindex + 1) * 2] * ii as f32 * (grid - jj) as f32
                + points[(mindex + bbw as usize) * 2] * (grid - ii) as f32 * jj as f32
                + points[(mindex + bbw as usize + 1) * 2] * ii as f32 * jj as f32)
                / ((grid * grid) as f32);
            out[(j * width + i) as usize] = value;
        }
    }
    Ok(())
}

/// `_gradient_get_mask_roi` (`masks/gradient.c:1238-1386`) with
/// `dt_gradient_lookup` (`:1069-1078`).
#[expect(clippy::indexing_slicing)]
fn rasterize_gradient(
    gradient: &GradientShape,
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    out: &mut [f32],
) -> Result<(), BlendError> {
    let width = roi.width;
    let height = roi.height;
    let px = roi.x;
    let py = roi.y;
    let iscale = 1.0f32 / roi.scale;
    let grid = grid_of(roi.scale);
    let gw = (width + grid - 1) / grid + 1;
    let gh = (height + grid - 1) / grid + 1;

    let count = usize::try_from(gw * gh).map_err(|_| BlendError::MaskInvalid)?;
    let mut points = vec![0.0f32; count * 2];
    for j in 0..gh {
        for i in 0..gw {
            let index = (j * gw + i) as usize;
            points[index * 2] = (grid * i + px) as f32 * iscale;
            points[index * 2 + 1] = (grid * j + py) as f32 * iscale;
        }
    }
    // One batch per point array, like `gradient.c:1279-1282`.
    space.roi_to_input_points(&mut points);

    let wd = roi.image_width as f32;
    let ht = roi.image_height as f32;
    let hwscale = 1.0f32 / (wd * wd + ht * ht).sqrt();
    let ihwscale = 1.0f32 / hwscale;
    let v = (-gradient.rotation) * std::f32::consts::PI / 180.0f32;
    // One fused call like the TU (`__sincosf_stret`): separate calls round
    // some rotations 1 ulp away and move falloff samples (see `sincos_f32`).
    let (sinv, cosv) = sincos_f32(v);
    let xoffset = cosv * gradient.anchor[0] * wd + sinv * gradient.anchor[1] * ht;
    let yoffset = sinv * gradient.anchor[0] * wd - cosv * gradient.anchor[1] * ht;
    let compression = if gradient.compression > 0.001f32 {
        gradient.compression
    } else {
        0.001f32
    };
    let normf = 1.0f32 / compression;

    let lutmax = (4.0f32 * compression * ihwscale).ceil() as i32;
    let lutsize = usize::try_from(2 * lutmax + 2).map_err(|_| BlendError::MaskInvalid)?;
    let mut lut = vec![0.0f32; lutsize];
    for (n, slot) in lut.iter_mut().enumerate() {
        let n_i = i32::try_from(n).map_err(|_| BlendError::MaskInvalid)?;
        let distance = (n_i - lutmax) as f32 * hwscale;
        let value = 0.5f32
            + 0.5f32
                * if gradient.linear {
                    normf * distance
                } else {
                    mask_ffi::erf(distance / compression)
                };
        *slot = value.clamp(0.0, 1.0);
    }

    for j in 0..gh {
        for i in 0..gw {
            let index = (j * gw + i) as usize;
            let x = points[index * 2];
            let y = points[index * 2 + 1];
            let x0 = (cosv * x + sinv * y - xoffset) * hwscale;
            let y0 = (sinv * x - cosv * y - yoffset) * hwscale;
            let distance = y0 - gradient.curvature * x0 * x0;
            let value = if distance <= -4.0f32 * compression {
                0.0f32
            } else if distance >= 4.0f32 * compression {
                1.0f32
            } else {
                let scaled = distance * ihwscale;
                let bin0 = scaled.floor() as i32;
                let bin1 = bin0 + 1;
                let f = scaled - bin0 as f32;
                // `clut = lut + lutmax`: the centered table shifts both bins.
                let hi = usize::try_from(bin1 + lutmax).map_err(|_| BlendError::MaskInvalid)?;
                let lo = usize::try_from(bin0 + lutmax).map_err(|_| BlendError::MaskInvalid)?;
                lut[hi] * f + lut[lo] * (1.0f32 - f)
            };
            points[index * 2] = value;
        }
    }

    for j in 0..height {
        let jj = j % grid;
        let mj = j / grid;
        let grid_jj = grid - jj;
        for i in 0..width {
            let ii = i % grid;
            let mi = i / grid;
            let grid_ii = grid - ii;
            let mindex = (mj * gw + mi) as usize;
            out[(j * width + i) as usize] = (points[mindex * 2] * grid_ii as f32 * grid_jj as f32
                + points[(mindex + 1) * 2] * ii as f32 * grid_jj as f32
                + points[(mindex + gw as usize) * 2] * grid_ii as f32 * jj as f32
                + points[(mindex + gw as usize + 1) * 2] * ii as f32 * jj as f32)
                / ((grid * grid) as f32);
        }
    }
    Ok(())
}

/// `_ellipse_get_mask_roi` (`masks/ellipse.c:1790-1998`) with `_fill_mask`
/// (`:1472-1537`): the outline point walk, the sparse grid `_fill_mask`
/// evaluates, and the bilinear replay.
#[expect(
    clippy::similar_names,
    clippy::too_many_lines,
    clippy::indexing_slicing
)]
fn rasterize_ellipse(
    ellipse: &EllipseShape,
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    out: &mut [f32],
) -> Result<(), BlendError> {
    let width = roi.width;
    let height = roi.height;
    let px = roi.x;
    let py = roi.y;
    let iscale = 1.0f32 / roi.scale;
    let grid = grid_of(roi.scale);
    let gw = (width + grid - 1) / grid + 1;
    let gh = (height + grid - 1) / grid + 1;

    let wi = i32::try_from(roi.image_width).map_err(|_| BlendError::MaskInvalid)?;
    let hi = i32::try_from(roi.image_height).map_err(|_| BlendError::MaskInvalid)?;
    let mindim_f = wi.min(hi) as f32;
    let centerx = ellipse.center[0] * wi as f32;
    let centery = ellipse.center[1] * hi as f32;
    let radius_x = ellipse.radius[0] * mindim_f;
    let radius_y = ellipse.radius[1] * mindim_f;
    // `flags & PROPORTIONAL` changes `total` only; the hard radii never move.
    let total_x = if ellipse.proportional {
        ellipse.radius[0] * (1.0f32 + ellipse.border)
    } else {
        ellipse.radius[0] + ellipse.border
    } * mindim_f;
    let total_y = if ellipse.proportional {
        ellipse.radius[1] * (1.0f32 + ellipse.border)
    } else {
        ellipse.radius[1] + ellipse.border
    } * mindim_f;

    let alpha = ellipse.rotation * std::f32::consts::PI / 180.0f32;
    let cosa = alpha.cos();
    let sina = alpha.sin();

    // `l` runs in double (`M_PI`) and truncates to int; the `3 * lambda * lambda`
    // grouping is C's left-associative product.
    let lambda = (total_x - total_y) / (total_x + total_y);
    let three_l2 = 3.0f32 * lambda * lambda;
    let frac = three_l2 / (10.0f32 + (4.0f32 - three_l2).sqrt());
    let outline_count =
        (std::f64::consts::PI * f64::from(total_x + total_y) * f64::from(1.0f32 + frac)) as i32;
    let ellpts = outline_count.min(360);

    let mut ell = vec![0.0f32; ellpts as usize * 2];
    for n in 0..ellpts {
        let phi = (std::f32::consts::TAU * n as f32) / ellpts as f32;
        let cosp = phi.cos();
        let sinp = phi.sin();
        ell[2 * n as usize] = centerx + total_x * cosa * cosp - total_y * sina * sinp;
        ell[2 * n as usize + 1] = centery + total_x * sina * cosp + total_y * cosa * sinp;
    }
    // One batch per point array, like `ellipse.c:1864-1866`.
    space.input_to_roi_points(&mut ell);

    let mut xmin = f32::MAX;
    let mut ymin = f32::MAX;
    let mut xmax = f32::MIN_POSITIVE;
    let mut ymax = f32::MIN_POSITIVE;
    for n in 0..ellpts as usize {
        let (x, y) = (ell[2 * n], ell[2 * n + 1]);
        if !(x.is_normal() && y.is_normal()) {
            continue;
        }
        xmin = min_c(xmin, x);
        ymin = min_c(ymin, y);
        xmax = max_c(xmax, x);
        ymax = max_c(ymax, y);
    }

    let bbxm = clamp_i(
        (xmin / iscale - px as f32).floor() as i32 / grid - 1,
        0,
        gw - 1,
    );
    let bb_xmax = clamp_i(
        (xmax / iscale - px as f32).ceil() as i32 / grid + 2,
        0,
        gw - 1,
    );
    let bbym = clamp_i(
        (ymin / iscale - py as f32).floor() as i32 / grid - 1,
        0,
        gh - 1,
    );
    let bb_ymax = clamp_i(
        (ymax / iscale - py as f32).ceil() as i32 / grid + 2,
        0,
        gh - 1,
    );
    let bbw = bb_xmax - bbxm + 1;
    let bbh = bb_ymax - bbym + 1;
    if bbw <= 1 || bbh <= 1 {
        return Ok(());
    }

    let count = usize::try_from(bbw * bbh).map_err(|_| BlendError::MaskInvalid)?;
    let mut points = vec![0.0f32; count * 2];
    for j in bbym..=bb_ymax {
        for i in bbxm..=bb_xmax {
            let index = ((j - bbym) * bbw + i - bbxm) as usize;
            points[index * 2] = (grid * i + px) as f32 * iscale;
            points[index * 2 + 1] = (grid * j + py) as f32 * iscale;
        }
    }
    // One batch per point array, like `ellipse.c:1941-1943`.
    space.roi_to_input_points(&mut points);

    // `_fill_mask` with `out_scale == 1`: results overwrite the points in
    // place, and `CLIP` (not `CLAMP`) sends the rim's `0/0` to zero.
    let a2 = radius_x * radius_x;
    let b2 = radius_y * radius_y;
    let ta2 = total_x * total_x;
    let tb2 = total_y * total_y;
    // One fused call like the TU (`__sincosf_stret`): separate calls round
    // some rotations 1 ulp away and move rim samples (see `sincos_f32`).
    let (sin_alpha, cos_alpha) = sincos_f32(alpha);
    for index in 0..count {
        let x = points[2 * index] - centerx;
        let y = points[2 * index + 1] - centery;
        let l2 = x * x + y * y;
        let dist = l2.sqrt();
        let x_norm = if dist == 0.0 { 0.0 } else { x / dist };
        let y_norm = if dist == 0.0 { 1.0 } else { y / dist };
        let x_rot = x_norm * cos_alpha + y_norm * sin_alpha;
        let y_rot = -x_norm * sin_alpha + y_norm * cos_alpha;
        let cosv2 = x_rot * x_rot;
        let sinv2 = y_rot * y_rot;
        let radius2 = a2 * b2 / (a2 * sinv2 + b2 * cosv2);
        let total2 = ta2 * tb2 / (ta2 * sinv2 + tb2 * cosv2);
        let ratio = (total2 - l2) / (total2 - radius2);
        let f = clip_c(ratio);
        points[2 * index] = f * f;
    }

    let endx = width.min(bb_xmax * grid);
    let endy = height.min(bb_ymax * grid);
    for j in (bbym * grid)..endy {
        let jj = j % grid;
        let mj = j / grid - bbym;
        for i in (bbxm * grid)..endx {
            let ii = i % grid;
            let mi = i / grid - bbxm;
            let mindex = (mj * bbw + mi) as usize;
            let value = (points[mindex * 2] * (grid - ii) as f32 * (grid - jj) as f32
                + points[(mindex + 1) * 2] * ii as f32 * (grid - jj) as f32
                + points[(mindex + bbw as usize) * 2] * (grid - ii) as f32 * jj as f32
                + points[(mindex + bbw as usize + 1) * 2] * ii as f32 * jj as f32)
                / ((grid * grid) as f32);
            out[(j * width + i) as usize] = value;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{
        CircleShape, EllipseShape, GradientShape, IdentitySpace, MaskOperator, MaskShapeSettings,
        MaskSpace, MaskSpec, PathShape, RoiGeometry, Shape, max_c, min_c, rasterize,
    };
    use crate::BlendError;
    use crate::path::PathNode;

    fn circle(radius: f32) -> MaskShapeSettings {
        MaskShapeSettings {
            shape: Shape::Circle(CircleShape {
                center: [0.5, 0.5],
                radius,
                border: 0.05,
            }),
            opacity: 1.0,
            invert: false,
        }
    }

    fn gradient() -> MaskShapeSettings {
        MaskShapeSettings {
            shape: Shape::Gradient(GradientShape {
                anchor: [0.5, 0.5],
                rotation: 12.0,
                compression: 0.3,
                steepness: 1.0,
                curvature: 0.2,
                linear: false,
            }),
            opacity: 1.0,
            invert: false,
        }
    }

    fn ellipse_member() -> MaskShapeSettings {
        MaskShapeSettings {
            shape: Shape::Ellipse(EllipseShape {
                center: [0.5, 0.5],
                radius: [0.3, 0.2],
                rotation: 30.0,
                border: 0.05,
                proportional: false,
            }),
            opacity: 1.0,
            invert: false,
        }
    }

    #[test]
    fn validate_refuses_unrenderable_masks() {
        assert_eq!(
            MaskSpec::new(vec![]).validate(),
            Err(BlendError::MaskInvalid)
        );
        let mut member = circle(0.2);
        member.opacity = 1.5;
        assert_eq!(
            MaskSpec::new(vec![member]).validate(),
            Err(BlendError::MaskInvalid)
        );
        let mut member = circle(0.2);
        member.opacity = f32::NAN;
        assert_eq!(
            MaskSpec::new(vec![member]).validate(),
            Err(BlendError::MaskInvalid)
        );
        let mut member = circle(0.2);
        if let Shape::Circle(ref mut circle) = member.shape {
            circle.radius = -0.1;
        }
        assert_eq!(
            MaskSpec::new(vec![member]).validate(),
            Err(BlendError::MaskInvalid)
        );
        let mut member = circle(0.0);
        if let Shape::Circle(ref mut circle) = member.shape {
            circle.border = 0.0;
        }
        assert_eq!(
            MaskSpec::new(vec![member]).validate(),
            Err(BlendError::MaskInvalid)
        );
        // border = 0 with a real radius is legal: upstream's CLIP handles the
        // resulting 0/0 at the rim (NaN compares false and gives 0).
        let mut member = circle(0.2);
        if let Shape::Circle(ref mut circle) = member.shape {
            circle.border = 0.0;
        }
        assert_eq!(MaskSpec::new(vec![member]).validate(), Ok(()));
    }

    #[test]
    fn hash_tracks_every_rendered_field() {
        let base = MaskSpec::new(vec![circle(0.2), gradient()]);
        let mut seen = std::collections::HashSet::new();
        assert!(seen.insert(base.hash64()));
        let mut variants = Vec::new();
        let mut m = base.clone();
        m.shapes[0].opacity = 0.5;
        variants.push(m);
        let mut m = base.clone();
        m.shapes[0].invert = true;
        variants.push(m);
        let mut m = base.clone();
        if let Shape::Circle(ref mut c) = m.shapes[0].shape {
            c.center[0] = 0.4;
        }
        variants.push(m);
        let mut m = base.clone();
        if let Shape::Circle(ref mut c) = m.shapes[0].shape {
            c.radius = 0.21;
        }
        variants.push(m);
        let mut m = base.clone();
        if let Shape::Circle(ref mut c) = m.shapes[0].shape {
            c.border = 0.04;
        }
        variants.push(m);
        let mut m = base.clone();
        if let Shape::Gradient(ref mut g) = m.shapes[1].shape {
            g.linear = true;
        }
        variants.push(m);
        let mut m = base.clone();
        if let Shape::Gradient(ref mut g) = m.shapes[1].shape {
            g.rotation = 13.0;
        }
        variants.push(m);
        let mut m = base.clone();
        if let Shape::Gradient(ref mut g) = m.shapes[1].shape {
            g.compression = 0.31;
        }
        variants.push(m);
        let mut m = base.clone();
        if let Shape::Gradient(ref mut g) = m.shapes[1].shape {
            g.curvature = 0.21;
        }
        variants.push(m);
        let mut m = base.clone();
        if let Shape::Gradient(ref mut g) = m.shapes[1].shape {
            g.anchor[1] = 0.6;
        }
        variants.push(m);
        for variant in variants {
            assert!(
                seen.insert(variant.hash64()),
                "two different masks hash alike"
            );
        }
        assert_eq!(base.hash64(), base.clone().hash64());
    }

    #[test]
    fn ellipse_validate_refuses_negative_or_empty_shapes() {
        for edit in [
            (|ellipse: &mut EllipseShape| ellipse.radius[0] = -0.1) as fn(&mut EllipseShape),
            |ellipse| ellipse.radius[1] = -0.1,
            |ellipse| ellipse.border = -0.01,
        ] {
            let mut member = ellipse_member();
            if let Shape::Ellipse(value) = &mut member.shape {
                edit(value);
            }
            assert_eq!(
                MaskSpec::new(vec![member]).validate(),
                Err(BlendError::MaskInvalid)
            );
        }
        // Both axes empty: the outline has zero points (upstream's `l == 0`).
        let mut member = ellipse_member();
        if let Shape::Ellipse(value) = &mut member.shape {
            value.radius = [0.0, 0.0];
            value.border = 0.0;
        }
        assert_eq!(
            MaskSpec::new(vec![member]).validate(),
            Err(BlendError::MaskInvalid)
        );
        // Proportional scales the border by the radius, so a zero radius
        // stays empty even with a positive border.
        let mut member = ellipse_member();
        if let Shape::Ellipse(value) = &mut member.shape {
            value.radius = [0.0, 0.0];
            value.border = 0.05;
            value.proportional = true;
        }
        assert_eq!(
            MaskSpec::new(vec![member]).validate(),
            Err(BlendError::MaskInvalid)
        );
        // One degenerate axis is a drawable segment; a zero radius with an
        // equidistant border is a disc.
        for edit in [
            (|ellipse: &mut EllipseShape| ellipse.radius = [0.0, 0.2]) as fn(&mut EllipseShape),
            |ellipse| {
                ellipse.radius = [0.0, 0.0];
                ellipse.border = 0.05;
            },
        ] {
            let mut member = ellipse_member();
            if let Shape::Ellipse(value) = &mut member.shape {
                edit(value);
            }
            assert_eq!(MaskSpec::new(vec![member]).validate(), Ok(()));
        }
    }

    #[test]
    fn ellipse_validate_single_axis_degenerate() {
        // Both axes empty under a wide proportional feather: each `total`
        // is `0 * 1.5`, so the outline still has zero points.
        let mut member = ellipse_member();
        if let Shape::Ellipse(value) = &mut member.shape {
            value.radius = [0.0, 0.0];
            value.border = 0.5;
            value.proportional = true;
        }
        assert_eq!(
            MaskSpec::new(vec![member]).validate(),
            Err(BlendError::MaskInvalid)
        );
        // One dead axis is a drawable segment, not an empty outline: the
        // totals are {0.25, 0}, so exactly one axis stays positive.
        let mut member = ellipse_member();
        if let Shape::Ellipse(value) = &mut member.shape {
            value.radius = [0.25, 0.0];
            value.border = 0.0;
        }
        assert_eq!(MaskSpec::new(vec![member]).validate(), Ok(()));
        // Near-zero axis with a feather: both totals stay positive.
        let mut member = ellipse_member();
        if let Shape::Ellipse(value) = &mut member.shape {
            value.radius = [0.25, 1e-6];
            value.border = 0.05;
        }
        assert_eq!(MaskSpec::new(vec![member]).validate(), Ok(()));
    }

    #[test]
    fn ellipse_hash_tracks_every_rendered_field() {
        let base = MaskSpec::new(vec![ellipse_member()]);
        let mut seen = std::collections::HashSet::new();
        assert!(seen.insert(base.hash64()));
        for edit in [
            (|ellipse: &mut EllipseShape| ellipse.center[0] = 0.4) as fn(&mut EllipseShape),
            |ellipse| ellipse.center[1] = 0.6,
            |ellipse| ellipse.radius[0] = 0.31,
            |ellipse| ellipse.radius[1] = 0.21,
            |ellipse| ellipse.rotation = 31.0,
            |ellipse| ellipse.border = 0.04,
            |ellipse| ellipse.proportional = true,
        ] {
            let mut variant = base.clone();
            if let Shape::Ellipse(value) = &mut variant.shapes[0].shape {
                edit(value);
            }
            assert!(
                seen.insert(variant.hash64()),
                "two different ellipses hash alike"
            );
        }
    }

    #[test]
    fn ellipse_snapshot_hash_is_pinned() {
        // The ellipse fold order (len, tag 2, opacity, invert, center x/y,
        // radius x/y, rotation, border, proportional flag) pinned by value:
        // `ellipse_hash_tracks_every_rendered_field` only proves variants
        // differ from each other, so a changed shape tag would still pass it.
        assert_eq!(
            MaskSpec::new(vec![ellipse_member()]).hash64(),
            0x8bc6_93f1_c6e9_30df
        );
    }

    #[test]
    fn old_circle_snapshot_hash_is_pinned() {
        // B14-1a's fold order (len, tag, opacity, invert, four floats); the
        // ellipse addition must not move it, so old snapshots keep their
        // pipeline cache keys bit for bit.
        assert_eq!(
            MaskSpec::new(vec![circle(0.2)]).hash64(),
            0xa3bc_09d7_b097_7e4a
        );
    }

    #[test]
    fn rasterize_refuses_a_wrong_sized_plane() {
        let roi = RoiGeometry {
            x: 0,
            y: 0,
            width: 4,
            height: 3,
            scale: 1.0,
            image_width: 5760,
            image_height: 3840,
        };
        let mut short = vec![0.0f32; 11];
        assert_eq!(
            rasterize(
                &MaskSpec::new(vec![circle(0.2)]),
                &roi,
                &IdentitySpace,
                &mut short
            ),
            Err(BlendError::ShapeMismatch)
        );
    }

    #[test]
    fn batch_matches_pointwise_bitwise() {
        use super::CropSpace;
        let space = CropSpace::new(-37, 91);
        let origin = [
            -5.5f32,
            2.25,
            0.0,
            -0.75,
            65_536.5,
            70_000.25,
            1.0 / 3.0,
            -1.0 / 7.0,
        ];
        let mut batch = origin;
        space.roi_to_input_points(&mut batch);
        let mut pointwise = origin;
        for pair in pointwise.as_chunks_mut::<2>().0 {
            *pair = space.roi_to_input(*pair);
        }
        assert!(
            batch
                .iter()
                .zip(pointwise.iter())
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "backtransform batch differs from pointwise"
        );
        let mut batch = origin;
        space.input_to_roi_points(&mut batch);
        let mut pointwise = origin;
        for pair in pointwise.as_chunks_mut::<2>().0 {
            *pair = space.input_to_roi(*pair);
        }
        assert!(
            batch
                .iter()
                .zip(pointwise.iter())
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "forward batch differs from pointwise"
        );
    }

    #[test]
    fn batch_leaves_a_trailing_odd_value_alone() {
        use super::CropSpace;
        let space = CropSpace::new(7, -3);
        let mut points = [1.0f32, 2.0, 3.0];
        space.roi_to_input_points(&mut points);
        assert_eq!(points[0].to_bits(), 8.0f32.to_bits());
        assert_eq!(points[1].to_bits(), (-1.0f32).to_bits());
        assert_eq!(points[2].to_bits(), 3.0f32.to_bits());
        let mut points = [1.0f32, 2.0, 3.0];
        space.input_to_roi_points(&mut points);
        assert_eq!(points[0].to_bits(), (-6.0f32).to_bits());
        assert_eq!(points[1].to_bits(), 5.0f32.to_bits());
        assert_eq!(points[2].to_bits(), 3.0f32.to_bits());
    }

    /// A space whose batch methods are the only permitted entry points: the
    /// point-by-point methods count as failures, the batch calls tally.
    #[derive(Default)]
    struct BatchCountingSpace {
        batch_calls: std::cell::Cell<usize>,
        point_calls: std::cell::Cell<usize>,
    }

    impl super::MaskSpace for BatchCountingSpace {
        fn roi_to_input(&self, point: [f32; 2]) -> [f32; 2] {
            self.point_calls.set(self.point_calls.get() + 1);
            point
        }

        fn input_to_roi(&self, point: [f32; 2]) -> [f32; 2] {
            self.point_calls.set(self.point_calls.get() + 1);
            point
        }

        fn roi_to_input_points(&self, _points: &mut [f32]) {
            self.batch_calls.set(self.batch_calls.get() + 1);
        }

        fn input_to_roi_points(&self, _points: &mut [f32]) {
            self.batch_calls.set(self.batch_calls.get() + 1);
        }
    }

    /// Every rasterizer hands each point array over once: circle outline +
    /// grid, gradient grid, ellipse outline + grid, path points + border.
    #[test]
    fn every_shape_batches_its_point_arrays_once() {
        let roi = RoiGeometry {
            x: 0,
            y: 0,
            width: 32,
            height: 32,
            scale: 1.0,
            image_width: 64,
            image_height: 64,
        };
        let cases: [(MaskShapeSettings, usize, &str); 4] = [
            (circle(0.4), 2, "circle"),
            (gradient(), 1, "gradient"),
            (ellipse_member(), 2, "ellipse"),
            (path_member(), 2, "path"),
        ];
        for (member, expected, label) in cases {
            let space = BatchCountingSpace::default();
            let mut out = vec![0.0f32; 32 * 32];
            rasterize(&MaskSpec::new(vec![member]), &roi, &space, &mut out).unwrap();
            assert_eq!(
                space.point_calls.get(),
                0,
                "{label}: a rasterizer went point by point"
            );
            assert_eq!(space.batch_calls.get(), expected, "{label}: batch calls");
        }
    }

    fn gradient_linear() -> MaskShapeSettings {
        MaskShapeSettings {
            shape: Shape::Gradient(GradientShape {
                anchor: [0.5, 0.5],
                rotation: 0.0,
                compression: 0.1,
                steepness: 1.0,
                curvature: 0.0,
                linear: true,
            }),
            opacity: 0.5,
            invert: false,
        }
    }

    fn gradient_sigmoid() -> MaskShapeSettings {
        MaskShapeSettings {
            shape: Shape::Gradient(GradientShape {
                anchor: [0.4, 0.6],
                rotation: 10.0,
                compression: 0.2,
                steepness: 1.0,
                curvature: 0.1,
                linear: false,
            }),
            opacity: 1.0,
            invert: true,
        }
    }

    fn ellipse_proportional() -> MaskShapeSettings {
        MaskShapeSettings {
            shape: Shape::Ellipse(EllipseShape {
                center: [0.5, 0.5],
                radius: [0.18, 0.3],
                rotation: -20.0,
                border: 0.05,
                proportional: true,
            }),
            opacity: 0.75,
            invert: true,
        }
    }

    /// Five-member pre-path snapshot (B141BP4A nail): the full-spec hash plus
    /// each member alone. The path wave must not move any of these bytes; a
    /// deliberate migration would re-pin them, drift may not.
    #[test]
    fn five_member_snapshot_hash_is_pinned() {
        let spec = MaskSpec::new(vec![
            circle(0.2),
            gradient_linear(),
            gradient_sigmoid(),
            ellipse_member(),
            ellipse_proportional(),
        ]);
        assert_eq!(spec.hash64(), 0xafff_9d54_06d1_bfa8);
        let singles = [
            0xa3bc_09d7_b097_7e4a,
            0x2f47_228d_fc12_6e3c,
            0x0305_b2f7_7f5b_ade0,
            0x8bc6_93f1_c6e9_30df,
            0x52c1_7f07_0260_c907,
        ];
        for (member, pinned) in spec.shapes.iter().zip(singles) {
            assert_eq!(
                MaskSpec::new(vec![member.clone()]).hash64(),
                pinned,
                "single-member hash moved"
            );
        }
    }

    fn path_nodes() -> Vec<PathNode> {
        vec![
            PathNode {
                corner: [0.3, 0.3],
                ctrl1: [0.3, 0.3],
                ctrl2: [0.35, 0.25],
                border: [0.01, 0.01],
                state: 1,
            },
            PathNode {
                corner: [0.7, 0.3],
                ctrl1: [0.65, 0.25],
                ctrl2: [0.7, 0.3],
                border: [0.02, 0.015],
                state: 1,
            },
            PathNode {
                corner: [0.5, 0.7],
                ctrl1: [0.5, 0.7],
                ctrl2: [0.5, 0.7],
                border: [0.01, 0.01],
                state: 2,
            },
        ]
    }

    fn path_member() -> MaskShapeSettings {
        MaskShapeSettings {
            shape: Shape::Path(PathShape {
                nodes: path_nodes(),
            }),
            opacity: 1.0,
            invert: false,
        }
    }

    /// The path hash nail: one pinned value, plus the arms that must move it.
    #[test]
    fn path_member_hash_pins_nodes_and_states() {
        let spec = MaskSpec::new(vec![path_member()]);
        assert_eq!(spec.hash64(), 0x4750_bf9f_2954_d8dc);
        // The second node's feather and the third node's state both fold:
        // changing either moves the key.
        let mut feather = path_member();
        if let Shape::Path(path) = &mut feather.shape {
            path.nodes[1].border = [0.03, 0.015];
        }
        assert_ne!(
            MaskSpec::new(vec![feather]).hash64(),
            spec.hash64(),
            "feather must fold"
        );
        let mut state = path_member();
        if let Shape::Path(path) = &mut state.shape {
            path.nodes[2].state = 1;
        }
        assert_ne!(
            MaskSpec::new(vec![state]).hash64(),
            spec.hash64(),
            "state must fold"
        );
        let mut reversed = path_member();
        if let Shape::Path(path) = &mut reversed.shape {
            path.nodes.reverse();
        }
        assert_ne!(
            MaskSpec::new(vec![reversed]).hash64(),
            spec.hash64(),
            "node order must fold"
        );
    }

    #[test]
    fn path_validate_covers_empty_nonfinite_and_signed_feather() {
        let empty = MaskSpec::new(vec![MaskShapeSettings {
            shape: Shape::Path(PathShape { nodes: vec![] }),
            opacity: 1.0,
            invert: false,
        }]);
        assert_eq!(empty.validate(), Err(BlendError::MaskInvalid));
        let mut bad = path_member();
        if let Shape::Path(path) = &mut bad.shape {
            path.nodes[0].corner[0] = f32::NAN;
        }
        assert_eq!(
            MaskSpec::new(vec![bad]).validate(),
            Err(BlendError::MaskInvalid)
        );
        // A negative feather mirrors upstream instead of breaking it
        // (B141BP4A probe): accepted.
        let mut negative = path_member();
        if let Shape::Path(path) = &mut negative.shape {
            for node in &mut path.nodes {
                node.border = [-0.02, -0.02];
            }
        }
        assert_eq!(MaskSpec::new(vec![negative]).validate(), Ok(()));
        // `state` is stored, never rendered: any value validates.
        let mut any_state = path_member();
        if let Shape::Path(path) = &mut any_state.shape {
            for node in &mut path.nodes {
                node.state = 999;
            }
        }
        assert_eq!(MaskSpec::new(vec![any_state]).validate(), Ok(()));
        // The opacity gate still applies to path members.
        let mut over = path_member();
        over.opacity = 1.5;
        assert_eq!(
            MaskSpec::new(vec![over]).validate(),
            Err(BlendError::MaskInvalid)
        );
    }

    // -----------------------------------------------------------------------
    // Flexi group operators, output invert and group opacity (B14-1c-a).
    // -----------------------------------------------------------------------

    /// A circle far larger than the probe region, with no feather: every pixel
    /// of the region is inside the hard radius, so the raw member value is
    /// exactly 1.0 and the folded value is exactly `opacity`.
    fn full_cover(opacity: f32, invert: bool) -> MaskShapeSettings {
        MaskShapeSettings {
            shape: Shape::Circle(CircleShape {
                center: [0.5, 0.5],
                radius: 1.0,
                border: 0.0,
            }),
            opacity,
            invert,
        }
    }

    fn small_roi() -> RoiGeometry {
        RoiGeometry {
            x: 2876,
            y: 1917,
            width: 8,
            height: 6,
            scale: 1.0,
            image_width: 5760,
            image_height: 3840,
        }
    }

    fn with_operator(operator: MaskOperator, shapes: Vec<MaskShapeSettings>) -> MaskSpec {
        let mut spec = MaskSpec::new(shapes);
        spec.operator = operator;
        spec
    }

    fn render(spec: &MaskSpec) -> Vec<f32> {
        let roi = small_roi();
        let mut out = vec![0.0f32; (roi.width * roi.height) as usize];
        rasterize(spec, &roi, &IdentitySpace, &mut out).unwrap();
        out
    }

    fn assert_all_bits(plane: &[f32], expected: f32, label: &str) {
        for (index, value) in plane.iter().enumerate() {
            assert_eq!(
                value.to_bits(),
                expected.to_bits(),
                "{label}: pixel {index} is {value}, want {expected}"
            );
        }
    }

    #[test]
    fn full_cover_members_are_exactly_one() {
        // Every hand-computed expectation below assumes the members' raw
        // value is 1.0 everywhere in the probe region; prove it first.
        assert_all_bits(
            &render(&MaskSpec::new(vec![full_cover(1.0, false)])),
            1.0,
            "cover",
        );
        assert_all_bits(
            &render(&MaskSpec::new(vec![full_cover(1.0, true)])),
            0.0,
            "cover inverted",
        );
    }

    #[test]
    fn operators_fold_two_full_members_by_hand() {
        let a = 0.8f32;
        let b = 0.5f32;
        // Hand-computed upstream expressions (`group.c:643-964`), in the same
        // f32 order the C uses, independent of the implementation's helpers.
        let maximum = max_c(max_c(0.0, a), b);
        let minimum = min_c(min_c(max_c(1.0, 0.0), max_c(a, 0.0)), max_c(b, 0.0));
        let product = 1.0f32 * a * b;
        let screen_before_b = 0.0f32 + a - 0.0f32 * a;
        let screen = screen_before_b + b - screen_before_b * b;
        let sum = min_c(1.0, min_c(1.0, 0.0f32 + a) + b);
        let difference = max_c(0.0, a) * (1.0f32 - b * 1.0f32);
        let exclude_pos = if a > 0.0 && b > 0.0 { 1.0f32 } else { 0.0 };
        let exclusion = exclude_pos * max_c((1.0f32 - a) * b, a * (1.0f32 - b))
            + (1.0f32 - exclude_pos) * max_c(a, b);
        assert_eq!(
            [
                maximum, minimum, product, screen, sum, difference, exclusion
            ],
            [0.8, 0.5, 0.4, 0.9, 1.0, 0.4, 0.4],
            "the hand computation itself drifted"
        );
        for (operator, expected) in [
            (MaskOperator::Maximum, maximum),
            (MaskOperator::Minimum, minimum),
            (MaskOperator::Product, product),
            (MaskOperator::Screen, screen),
            (MaskOperator::Sum, sum),
            (MaskOperator::Difference, difference),
            (MaskOperator::Exclusion, exclusion),
        ] {
            let spec = with_operator(operator, vec![full_cover(a, false), full_cover(b, false)]);
            assert_all_bits(&render(&spec), expected, "two-member operator");
        }
    }

    #[test]
    fn sum_only_differs_from_union_below_full_opacity() {
        let pair = |opacity_b: f32| {
            with_operator(
                MaskOperator::Sum,
                vec![full_cover(0.8, false), full_cover(opacity_b, false)],
            )
        };
        let union = |opacity_b: f32| {
            with_operator(
                MaskOperator::Maximum,
                vec![full_cover(0.8, false), full_cover(opacity_b, false)],
            )
        };
        // Feathered/partial members: sum clamps at 1, union stops at 0.8.
        assert_all_bits(&render(&pair(0.5)), 1.0, "sum of two");
        assert_all_bits(&render(&union(0.5)), 0.8, "union of two");
        // Full-opacity members: both reach 1, the difference needs the
        // partials above.
        assert_all_bits(&render(&pair(1.0)), 1.0, "sum full");
        assert_all_bits(&render(&union(1.0)), 1.0, "union full");
    }

    #[test]
    fn inverted_member_contributes_nothing_to_a_difference() {
        // The second member's raw 1.0 inverts to `0.5 * (1 - 1) = 0`, which
        // difference multiplies the accumulator by without touching it.
        let spec = with_operator(
            MaskOperator::Difference,
            vec![full_cover(0.8, false), full_cover(0.5, true)],
        );
        assert_all_bits(&render(&spec), 0.8, "difference with inverted second");
    }

    #[test]
    fn output_invert_precedes_group_opacity() {
        // Product of 0.8 and 0.5 is exactly 0.4 in f32.
        let base = || vec![full_cover(0.8, false), full_cover(0.5, false)];
        let mut both = with_operator(MaskOperator::Product, base());
        both.invert_output = true;
        both.group_opacity = 0.7;
        assert_all_bits(
            &render(&both),
            0.7f32 * (1.0f32 - 0.4f32),
            "invert then scale",
        );
        let mut invert_only = with_operator(MaskOperator::Product, base());
        invert_only.invert_output = true;
        assert_all_bits(&render(&invert_only), 1.0f32 - 0.4f32, "invert only");
        let mut opacity_only = with_operator(MaskOperator::Product, base());
        opacity_only.group_opacity = 0.7;
        assert_all_bits(&render(&opacity_only), 0.4f32 * 0.7f32, "opacity only");
        // The reversed order would give 1 - 0.7 * 0.4 = 0.72.
        assert_ne!(
            (0.7f32 * (1.0f32 - 0.4f32)).to_bits(),
            (1.0f32 - 0.7f32 * 0.4f32).to_bits(),
            "the two orders must be distinguishable"
        );
    }

    #[test]
    fn single_member_seeds_reproduce_the_member_mask() {
        // A single member with mask 0.8 must land on 0.8 for every operator:
        // minimum/product seed 1.0 and the rest seed 0.0, and each combine
        // copies its first member onto that seed.
        for operator in [
            MaskOperator::Maximum,
            MaskOperator::Screen,
            MaskOperator::Minimum,
            MaskOperator::Product,
            MaskOperator::Sum,
            MaskOperator::Difference,
            MaskOperator::Exclusion,
        ] {
            let spec = with_operator(operator, vec![full_cover(0.8, false)]);
            assert_all_bits(&render(&spec), 0.8, "single member");
        }
    }

    #[test]
    fn validate_and_non_finite_cover_group_opacity() {
        for value in [1.5, -0.1, f32::NAN, f32::INFINITY] {
            let mut spec = MaskSpec::new(vec![circle(0.2)]);
            spec.group_opacity = value;
            assert_eq!(spec.validate(), Err(BlendError::MaskInvalid));
            assert_eq!(
                spec.has_non_finite(),
                !value.is_finite(),
                "the writer gate sees {value}"
            );
        }
        let mut ok = MaskSpec::new(vec![circle(0.2)]);
        ok.group_opacity = 0.0;
        assert_eq!(ok.validate(), Ok(()));
    }

    #[test]
    fn group_settings_move_the_hash() {
        let base = MaskSpec::new(vec![circle(0.2)]);
        let mut seen = std::collections::HashSet::new();
        assert!(seen.insert(base.hash64()));
        for operator in [
            MaskOperator::Screen,
            MaskOperator::Minimum,
            MaskOperator::Product,
            MaskOperator::Sum,
            MaskOperator::Difference,
            MaskOperator::Exclusion,
        ] {
            let mut variant = base.clone();
            variant.operator = operator;
            assert!(seen.insert(variant.hash64()), "operator moved no byte");
        }
        let mut inverted = base.clone();
        inverted.invert_output = true;
        assert!(seen.insert(inverted.hash64()), "invert moved no byte");
        let mut scaled = base.clone();
        scaled.group_opacity = 0.5;
        assert!(seen.insert(scaled.hash64()), "group opacity moved no byte");
        // Non-default triple, pinned by value: the fold order and bytes are
        // part of the cache identity, not just their presence.
        let mut pinned = base;
        pinned.operator = MaskOperator::Screen;
        pinned.invert_output = true;
        pinned.group_opacity = 0.7;
        assert_eq!(pinned.hash64(), 0xe47b_2e10_0d4a_59b2);
    }
}

#[cfg(test)]
mod parametric_tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{
        CircleShape, MaskShapeSettings, MaskSpec, ParametricColorspace, ParametricGuides,
        ParametricShape, RoiGeometry, Shape, rasterize, rasterize_with_guides,
    };
    use crate::BlendError;

    fn area() -> RoiGeometry {
        RoiGeometry {
            x: 0,
            y: 0,
            width: 16,
            height: 16,
            scale: 1.0,
            image_width: 16,
            image_height: 16,
        }
    }

    fn parametric(blendif: u32, input: [f32; 4], output: [f32; 4]) -> ParametricShape {
        let mut parameters = [0.0f32; 64];
        parameters[0..4].copy_from_slice(&input);
        parameters[16..20].copy_from_slice(&output);
        ParametricShape {
            blendif,
            parameters,
            boost: [0.0; 16],
            colorspace: ParametricColorspace::Lab,
            channel: 0,
            in_out: 0,
            disabled: 0,
        }
    }

    fn member(shape: Shape, opacity: f32, invert: bool) -> MaskShapeSettings {
        MaskShapeSettings {
            shape,
            opacity,
            invert,
        }
    }

    /// 16x16 four-channel guides with the L lane set per pixel.
    fn guides(l_value: f32) -> (Vec<f32>, Vec<f32>) {
        let mut input = vec![0.0f32; 16 * 16 * 4];
        for pixel in input.as_chunks_mut::<4>().0 {
            pixel[0] = l_value;
        }
        (input.clone(), input)
    }

    fn rasterize_guided(
        spec: &MaskSpec,
        input: &[f32],
        output: &[f32],
    ) -> Result<Vec<f32>, BlendError> {
        let roi = area();
        let mut out = vec![0.0f32; 16 * 16];
        rasterize_with_guides(
            spec,
            &roi,
            &super::IdentitySpace,
            Some(&ParametricGuides {
                input,
                output,
                width: 16,
                height: 16,
            }),
            &mut out,
        )?;
        Ok(out)
    }

    #[test]
    fn parametric_member_applies_its_opacity_and_invert() {
        // Range [0.2, 0.4, 0.6, 0.8], L = 50: the plateau, a member mask of 1.
        let shape = Shape::Parametric(parametric(1, [0.2, 0.4, 0.6, 0.8], [0.0; 4]));
        let (input, output) = guides(50.0);
        let spec = MaskSpec::new(vec![member(shape.clone(), 0.5, false)]);
        let plane = rasterize_guided(&spec, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0x3f00_0000));
        let spec = MaskSpec::new(vec![member(shape, 0.5, true)]);
        let plane = rasterize_guided(&spec, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0));
    }

    #[test]
    fn neutral_parametric_member_is_drawn_but_not_counted() {
        // Full ranges [0, 0, 1, 1]: a no-op, so the all-neutral fallback
        // fires and the plane is 1.0 whatever the member opacity is.
        let neutral =
            || Shape::Parametric(parametric(1, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]));
        let (input, output) = guides(90.0);
        for opacity in [0.5f32, 1.0] {
            for operator in [super::MaskOperator::Maximum, super::MaskOperator::Minimum] {
                let mut spec = MaskSpec::new(vec![member(neutral(), opacity, false)]);
                spec.operator = operator;
                let plane = rasterize_guided(&spec, &input, &output).unwrap();
                assert!(
                    plane.iter().all(|value| value.to_bits() == 0x3f80_0000),
                    "opacity {opacity}, operator {operator:?}"
                );
            }
        }
        // The fallback returns before the group invert and opacity
        // (`group.c:1165-1174`): the settings must not touch the 1.0 plane.
        let mut settings = MaskSpec::new(vec![member(neutral(), 1.0, false)]);
        settings.invert_output = true;
        settings.group_opacity = 0.5;
        let plane = rasterize_guided(&settings, &input, &output).unwrap();
        assert!(
            plane.iter().all(|value| value.to_bits() == 0x3f80_0000),
            "the early return must skip the group settings"
        );
    }

    #[test]
    fn parametric_member_counts_unless_neutral_and_not_inverted() {
        let (input, output) = guides(90.0);
        // Inverted neutral: counts, the member mask becomes 0 everywhere.
        let inverted = MaskSpec::new(vec![member(
            Shape::Parametric(parametric(1, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0])),
            1.0,
            true,
        )]);
        let plane = rasterize_guided(&inverted, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0));
        // Polarity bit on a neutral range: counts too.
        let polarized = MaskSpec::new(vec![member(
            Shape::Parametric(parametric(
                1 | (1 << 16),
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, 1.0, 1.0],
            )),
            1.0,
            false,
        )]);
        let plane = rasterize_guided(&polarized, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0));
        // A non-neutral range that selects nothing at L = 90: counts and
        // folds to 0, where the fallback would have said 1.
        let narrowed = MaskSpec::new(vec![member(
            Shape::Parametric(parametric(1, [0.0, 0.0, 0.2, 0.4], [0.0; 4])),
            1.0,
            false,
        )]);
        let plane = rasterize_guided(&narrowed, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0));
        // `disabled` does not enter the no-op test: still the fallback.
        let mut disabled = parametric(1, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
        disabled.disabled = 3;
        let spec = MaskSpec::new(vec![member(Shape::Parametric(disabled), 1.0, false)]);
        let plane = rasterize_guided(&spec, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0x3f80_0000));
    }

    #[test]
    fn disabled_bits_clear_the_selected_range() {
        // Input neutral, output selects nothing above L 0.4: with both bits
        // active the plane is 0; switching the output range off leaves only
        // the input range, which selects everything.
        let mut shape = parametric(
            (1 << 0) | (1 << 4),
            [0.0, 0.0, 1.0, 1.0],
            [0.0, 0.0, 0.2, 0.4],
        );
        let (input, output) = guides(90.0);
        let active = MaskSpec::new(vec![member(Shape::Parametric(shape), 1.0, false)]);
        let plane = rasterize_guided(&active, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0));
        shape.disabled = 2;
        let off = MaskSpec::new(vec![member(Shape::Parametric(shape), 1.0, false)]);
        let plane = rasterize_guided(&off, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0x3f80_0000));
    }

    #[test]
    fn both_ranges_disabled_reach_the_upstream_early_paths() {
        let (input, output) = guides(50.0);
        // No polarity bits left after the clear: no active channel, the
        // first upstream path keeps the prefilled plane.
        let mut plain = parametric(
            (1 << 0) | (1 << 4),
            [0.0, 0.0, 1.0, 1.0],
            [0.0, 0.0, 0.2, 0.4],
        );
        plain.disabled = 3;
        let spec = MaskSpec::new(vec![member(Shape::Parametric(plain), 1.0, false)]);
        let plane = rasterize_guided(&spec, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0x3f80_0000));
        // Polarity bits survive the clear, so the channels cancel and the
        // second path fills one constant (0 with `mask_combine = 0`).
        let mut polarized = parametric(
            (1 << 16) | (1 << 20),
            [0.0, 0.0, 1.0, 1.0],
            [0.0, 0.0, 0.2, 0.4],
        );
        polarized.disabled = 3;
        let spec = MaskSpec::new(vec![member(Shape::Parametric(polarized), 1.0, false)]);
        let plane = rasterize_guided(&spec, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0));
    }

    #[test]
    fn no_guides_render_a_parametric_member_as_one() {
        let spec = MaskSpec::new(vec![member(
            Shape::Parametric(parametric(1, [0.2, 0.4, 0.6, 0.8], [0.0; 4])),
            1.0,
            false,
        )]);
        let roi = area();
        let mut out = vec![0.0f32; 16 * 16];
        rasterize(&spec, &roi, &super::IdentitySpace, &mut out).unwrap();
        assert!(out.iter().all(|value| value.to_bits() == 0x3f80_0000));
    }

    #[test]
    fn guide_region_mismatch_is_typed() {
        let spec = MaskSpec::new(vec![member(
            Shape::Parametric(parametric(1, [0.2, 0.4, 0.6, 0.8], [0.0; 4])),
            1.0,
            false,
        )]);
        let roi = area();
        let short = vec![0.0f32; 16 * 16 * 4 - 4];
        let full = vec![0.0f32; 16 * 16 * 4];
        let mut out = vec![0.0f32; 16 * 16];
        let wrong_len = rasterize_with_guides(
            &spec,
            &roi,
            &super::IdentitySpace,
            Some(&ParametricGuides {
                input: &short,
                output: &full,
                width: 16,
                height: 16,
            }),
            &mut out,
        );
        assert_eq!(wrong_len, Err(BlendError::ShapeMismatch));
        let wrong_dims = rasterize_with_guides(
            &spec,
            &roi,
            &super::IdentitySpace,
            Some(&ParametricGuides {
                input: &full,
                output: &full,
                width: 8,
                height: 32,
            }),
            &mut out,
        );
        assert_eq!(wrong_dims, Err(BlendError::ShapeMismatch));
    }

    #[test]
    fn parametric_validate_admits_only_the_l_channel() {
        let base = || {
            MaskSpec::new(vec![member(
                Shape::Parametric(parametric(1, [0.0; 4], [0.0; 4])),
                1.0,
                false,
            )])
        };
        assert_eq!(base().validate(), Ok(()));
        let mut allowed = base();
        if let Shape::Parametric(p) = &mut allowed.shapes[0].shape {
            p.blendif = 0x0011_0011;
            p.disabled = 3;
        }
        assert_eq!(allowed.validate(), Ok(()));
        let mut bad_channel = base();
        if let Shape::Parametric(p) = &mut bad_channel.shapes[0].shape {
            p.blendif = 1 << 1;
        }
        assert_eq!(bad_channel.validate(), Err(BlendError::MaskInvalid));
        let mut bad_index = base();
        if let Shape::Parametric(p) = &mut bad_index.shapes[0].shape {
            p.channel = 1;
        }
        assert_eq!(bad_index.validate(), Err(BlendError::MaskInvalid));
        let mut bad_boost = base();
        if let Shape::Parametric(p) = &mut bad_boost.shapes[0].shape {
            p.boost[0] = 1.0;
        }
        assert_eq!(bad_boost.validate(), Err(BlendError::MaskInvalid));
        let mut negative_boost = base();
        if let Shape::Parametric(p) = &mut negative_boost.shapes[0].shape {
            p.boost[0] = -0.5;
        }
        assert_eq!(negative_boost.validate(), Err(BlendError::MaskInvalid));
        // `exp2f(-0.0) == 1.0` upstream, so a negative-zero boost is neutral.
        let mut negative_zero_boost = base();
        if let Shape::Parametric(p) = &mut negative_zero_boost.shapes[0].shape {
            p.boost[0] = -0.0;
        }
        assert_eq!(negative_zero_boost.validate(), Ok(()));
        let mut bad_range = base();
        if let Shape::Parametric(p) = &mut bad_range.shapes[0].shape {
            p.parameters[0] = f32::NAN;
        }
        assert_eq!(bad_range.validate(), Err(BlendError::MaskInvalid));
    }

    #[test]
    fn neutral_member_still_folds_with_drawn_shapes() {
        let mut spec = MaskSpec::new(vec![
            member(
                Shape::Parametric(parametric(1, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0])),
                1.0,
                false,
            ),
            member(
                Shape::Circle(CircleShape {
                    center: [0.5, 0.5],
                    radius: 0.25,
                    border: 0.1,
                }),
                1.0,
                false,
            ),
        ]);
        let roi = area();
        let (input, output) = guides(90.0);
        // Maximum: the neutral member's 1.0 wins everywhere.
        let plane = rasterize_guided(&spec, &input, &output).unwrap();
        assert!(plane.iter().all(|value| value.to_bits() == 0x3f80_0000));
        // Minimum: the circle alone decides.
        spec.operator = super::MaskOperator::Minimum;
        let plane = rasterize_guided(&spec, &input, &output).unwrap();
        let circle = MaskSpec::new(vec![spec.shapes[1].clone()]);
        let mut solo = vec![0.0f32; 16 * 16];
        rasterize(&circle, &roi, &super::IdentitySpace, &mut solo).unwrap();
        assert_eq!(plane, solo);
        assert!(
            solo.iter().any(|value| value.to_bits() != 0x3f80_0000),
            "the circle must not cover the whole region"
        );
    }

    #[test]
    fn parametric_hash_pins_the_member() {
        let spec = MaskSpec::new(vec![member(
            Shape::Parametric(parametric(
                1 | (1 << 4),
                [0.2, 0.4, 0.6, 0.8],
                [0.0, 0.0, 0.45, 0.6],
            )),
            0.5,
            true,
        )]);
        let pinned = spec.hash64();
        assert_eq!(pinned, 7_747_209_611_076_075_471);
        let mut changed_bits = spec.clone();
        if let Shape::Parametric(parametric) = &mut changed_bits.shapes[0].shape {
            parametric.blendif ^= 1 << 4;
        }
        assert_ne!(changed_bits.hash64(), pinned, "a channel bit moved no byte");
        let mut changed_range = spec.clone();
        if let Shape::Parametric(parametric) = &mut changed_range.shapes[0].shape {
            parametric.parameters[16] = 0.5;
        }
        assert_ne!(
            changed_range.hash64(),
            pinned,
            "a range value moved no byte"
        );
        let mut changed_disabled = spec.clone();
        if let Shape::Parametric(parametric) = &mut changed_disabled.shapes[0].shape {
            parametric.disabled = 1;
        }
        assert_ne!(
            changed_disabled.hash64(),
            pinned,
            "the disabled bits moved no byte"
        );
    }
}
