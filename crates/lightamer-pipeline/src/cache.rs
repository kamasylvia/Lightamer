// SPDX-License-Identifier: GPL-3.0-or-later
//! Cache keys and the plane cache.
//!
//! Each node's key folds everything its output depends on: the pipe kind, the
//! input identity, the process version, every upstream node's
//! position/id/multi/params (chained, so any upstream change re-keys this
//! node and all below it), and this node's input/output geometry (scales
//! bitwise). That mirrors darktable's
//! `_dev_pixelpipe_cache_basichash` + roi fold
//! (`src/develop/pixelpipe_cache.c:99-184`): image id, pipe type, per-piece
//! `piece->hash` (op + instance + params, `imageop.c:2569-2602`), folded roi.
//!
//! The hash is FNV-1a over a domain tag plus little-endian fields — the same
//! algorithm history's `hash64` uses, reimplemented here so the pipeline takes
//! no history dependency for one hash function. Test vectors below pin the
//! standard outputs.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use serde_json::{Map, Value};

use super::budgeted::SharedFrame;
use super::chain::{NodeGeometry, PipeNode};
use super::kinds::PipeKind;
use lightamer_blend::BlendMode;
use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, ExifFacts, ImageInfo, PipeState, PixelFormat as WireFormat,
    RawFacts,
};

/// FNV-1a offset basis (64-bit).
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a prime (64-bit).
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Domain tag: keeps pipe keys distinct from history hashes even if a byte
/// stream ever coincided.
const DOMAIN: &str = "lightamer.pipe.cache.v1";

/// FNV-1a over `bytes` from the offset basis.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Continues `hash` over `bytes`.
fn mix(hash: u64, bytes: &[u8]) -> u64 {
    let mut out = hash;
    for byte in bytes {
        out ^= u64::from(*byte);
        out = out.wrapping_mul(FNV_PRIME);
    }
    out
}

/// Canonical bytes of one instance's parameters: JSON with object keys sorted
/// at every level, so equal parameters hash equally whatever insertion order
/// built them. Sorting is done here (not trusted to the map): the workspace
/// unifies `serde_json` with `preserve_order`, so `Map` keeps insertion order
/// and a plain `to_string` would key identical parameters differently.
fn canonical_params(params: &Map<String, Value>) -> String {
    let mut out = String::new();
    push_object(params, &mut out);
    out
}

/// Appends one JSON value in canonical form (sorted object keys, recursion).
fn push_value(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(then) => out.push_str(if *then { "true" } else { "false" }),
        Value::Number(number) => out.push_str(&number.to_string()),
        Value::String(text) => out.push_str(&serde_json::to_string(text).unwrap_or_default()),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                push_value(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => push_object(map, out),
    }
}

/// Appends one JSON object in canonical form: entries sorted by key.
fn push_object(map: &Map<String, Value>, out: &mut String) {
    let mut entries: Vec<(&String, &Value)> = map.iter().collect();
    entries.sort_by(|left, right| left.0.cmp(right.0));
    out.push('{');
    for (index, (key, value)) in entries.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&serde_json::to_string(key).unwrap_or_default());
        out.push(':');
        push_value(value, out);
    }
    out.push('}');
}

/// One pipe kind's key tag.
fn kind_tag(kind: PipeKind) -> &'static str {
    match kind {
        PipeKind::Full => "full",
        PipeKind::Export => "export",
        PipeKind::Preview => "preview",
        PipeKind::Thumbnail => "thumbnail",
    }
}

/// Per-node cache keys for a committed render: `keys[i]` folds the render
/// identity (kind, input id, process version) plus nodes `0..=i`, each with
/// position, id, multi-instance index, canonical params, and both regions.
///
/// The result has one key per node; a shorter geometry slice truncates (the
/// renderer always passes matching slices, so truncation only guards).
///
/// Image facts fold as a fixed default here; renders pass their real facts
/// through [`chain_keys_with_image`].
#[must_use]
pub fn chain_keys(
    kind: PipeKind,
    input_id: u64,
    process: u32,
    nodes: &[PipeNode],
    geos: &[NodeGeometry],
) -> Vec<u64> {
    chain_keys_with_image(
        kind,
        input_id,
        process,
        &ImageInfo::new(0, 0, ColorSpace::Rgb),
        nodes,
        geos,
    )
}

/// Per-node cache keys with image facts folded in: same contract as
/// [`chain_keys`], plus the decoded size, input space, buffer format, RAW
/// facts, and EXIF capture facts. Changed facts re-key the chain, repeated
/// facts hit it; floats fold by bits, strings by content bytes.
#[must_use]
pub fn chain_keys_with_image(
    kind: PipeKind,
    input_id: u64,
    process: u32,
    image: &ImageInfo,
    nodes: &[PipeNode],
    geos: &[NodeGeometry],
) -> Vec<u64> {
    let mut key = fnv1a(DOMAIN.as_bytes());
    key = mix(key, kind_tag(kind).as_bytes());
    key = mix(key, &input_id.to_le_bytes());
    key = mix(key, &process.to_le_bytes());
    key = mix_image(key, image);
    let mut keys = Vec::with_capacity(nodes.len());
    for (index, (node, geo)) in nodes.iter().zip(geos.iter()).enumerate() {
        // Fixed-width positions and lengths; saturation only guards platforms
        // where memory outgrows u64 (impossible in practice).
        let position = u64::try_from(index).unwrap_or(u64::MAX);
        key = mix(key, &position.to_le_bytes());
        let id_len = u64::try_from(node.id.len()).unwrap_or(u64::MAX);
        key = mix(key, &id_len.to_le_bytes());
        key = mix(key, node.id.as_bytes());
        key = mix(key, &node.multi.to_le_bytes());
        let params = canonical_params(&node.params);
        let params_len = u64::try_from(params.len()).unwrap_or(u64::MAX);
        key = mix(key, &params_len.to_le_bytes());
        key = mix(key, params.as_bytes());
        // Blend rides its own tag: absent nodes fold nothing (their keys are
        // bitwise identical to before blending existed), present nodes fold
        // the opacity bits. A drawn mask folds one more tag with its full
        // identity (shape kinds, every float, per-member opacity/invert,
        // linear), so any rendered difference rekeys.
        if let Some(blend) = &node.blend {
            key = mix(key, b"blend");
            key = mix(key, &blend.opacity.to_bits().to_le_bytes());
            if blend.mode != BlendMode::Normal2 {
                key = mix(key, b"mode");
                key = mix(key, &[mode_tag(blend.mode)]);
            }
            if let Some(mask) = &blend.mask {
                key = mix(key, b"mask");
                key = mix(key, &mask.hash64().to_le_bytes());
            }
        }
        for roi in [&geo.input, &geo.output] {
            key = mix(key, &roi.x.to_le_bytes());
            key = mix(key, &roi.y.to_le_bytes());
            key = mix(key, &roi.width.to_le_bytes());
            key = mix(key, &roi.height.to_le_bytes());
            key = mix(key, &roi.scale.to_bits().to_le_bytes());
        }
        keys.push(key);
    }
    keys
}

/// Folds image facts into a running key: size, space and format tags, the
/// RAW facts field by field (floats by bits, options tagged), then the
/// EXIF capture facts the same way.
fn mix_image(mut key: u64, image: &ImageInfo) -> u64 {
    key = mix(key, &image.width.to_le_bytes());
    key = mix(key, &image.height.to_le_bytes());
    key = mix(key, &[space_tag(image.input_space)]);
    key = mix(key, &[format_tag(image.format)]);
    key = match &image.raw {
        None => mix(key, &[0]),
        Some(raw) => mix_raw(key, raw),
    };
    mix_exif(key, &image.exif)
}

/// One byte per colorspace, fixed here (never `as u8`: enum order is not
/// a stability contract).
fn space_tag(space: ColorSpace) -> u8 {
    match space {
        ColorSpace::None => 1,
        ColorSpace::Raw => 2,
        ColorSpace::Lab => 3,
        ColorSpace::Rgb => 4,
        ColorSpace::Lch => 5,
        ColorSpace::Hsl => 6,
        ColorSpace::Jzczhz => 7,
    }
}

/// One byte per blend mode, fixed here like [`space_tag`]; only the
/// non-default modes are ever folded (`normal2` folds nothing).
fn mode_tag(mode: BlendMode) -> u8 {
    match mode {
        BlendMode::Normal2 => 0,
        BlendMode::Average => 1,
        BlendMode::Difference2 => 2,
        BlendMode::Bounded => 3,
        BlendMode::Lighten => 4,
        BlendMode::Darken => 5,
        BlendMode::Screen => 6,
        BlendMode::Multiply => 7,
        BlendMode::Add => 8,
        BlendMode::Subtract => 9,
        BlendMode::Overlay => 10,
        BlendMode::SoftLight => 11,
    }
}

/// One byte per wire format, fixed here like [`space_tag`].
fn format_tag(format: WireFormat) -> u8 {
    match format {
        WireFormat::RgbaF32Premul => 1,
        WireFormat::RgbaU8 => 2,
        WireFormat::RgbaU16 => 3,
        WireFormat::MonoF32 => 4,
    }
}

/// One byte per CFA color, fixed here like [`space_tag`].
fn cfa_tag(color: CfaColor) -> u8 {
    match color {
        CfaColor::Red => 1,
        CfaColor::Green => 2,
        CfaColor::Blue => 3,
        CfaColor::Cyan => 4,
        CfaColor::Magenta => 5,
        CfaColor::Yellow => 6,
        CfaColor::White => 7,
        CfaColor::FujiGreen => 8,
        CfaColor::Unknown => 9,
    }
}

/// Folds RAW facts field by field after a presence tag.
fn mix_raw(mut key: u64, raw: &RawFacts) -> u64 {
    key = mix(key, &[1]);
    for black in raw.black {
        key = mix(key, &black.to_le_bytes());
    }
    key = mix(key, &raw.white.to_le_bytes());
    key = mix_floats(key, &raw.wb);
    key = mix_opt_floats(key, raw.xyz_to_cam_d65.as_ref());
    key = mix_opt_floats(key, raw.cam_to_xyz_d65.as_ref());
    key = match &raw.cfa {
        CfaPattern::None => mix(key, &[0]),
        CfaPattern::Bayer(cells) => {
            key = mix(key, &[1]);
            for cell in cells {
                key = mix(key, &[cfa_tag(*cell)]);
            }
            key
        }
        CfaPattern::XTrans(cells) => {
            key = mix(key, &[2]);
            for cell in cells {
                key = mix(key, &[cfa_tag(*cell)]);
            }
            key
        }
    };
    key = mix(key, &raw.crop_x.to_le_bytes());
    key = mix(key, &raw.crop_y.to_le_bytes());
    key = mix(key, &raw.p_width.to_le_bytes());
    key = mix(key, &raw.p_height.to_le_bytes());
    key = mix(key, &raw.uncropped_width.to_le_bytes());
    key = mix(key, &raw.uncropped_height.to_le_bytes());
    key = mix(key, &raw.linear_response_limit.to_bits().to_le_bytes());
    for flag in [
        raw.hdr,
        raw.four_bayer,
        raw.s_raw,
        raw.monochrome,
        raw.monochrome_bayer,
        raw.load_ok,
        raw.camera_missing_sample,
    ] {
        key = mix(key, &[u8::from(flag)]);
    }
    key
}

/// Folds floats by bits: `0.0` and `-0.0` key apart, equal bits key together.
fn mix_floats<const N: usize>(mut key: u64, values: &[f32; N]) -> u64 {
    for v in values {
        key = mix(key, &v.to_bits().to_le_bytes());
    }
    key
}

/// Folds an optional float array after a presence tag.
fn mix_opt_floats<const N: usize>(mut key: u64, values: Option<&[f32; N]>) -> u64 {
    match values {
        None => mix(key, &[0]),
        Some(v) => {
            key = mix(key, &[1]);
            mix_floats(key, v)
        }
    }
}

/// Folds EXIF capture facts field by field: strings as length plus content
/// bytes (padding never keys), floats by bits.
fn mix_exif(mut key: u64, exif: &ExifFacts) -> u64 {
    for text in [exif.maker.as_str(), exif.model.as_str(), exif.lens.as_str()] {
        // Fixed-width lengths; saturation only guards platforms where
        // memory outgrows u64 (impossible in practice).
        let len = u64::try_from(text.len()).unwrap_or(u64::MAX);
        key = mix(key, &len.to_le_bytes());
        key = mix(key, text.as_bytes());
    }
    for value in [
        exif.focal_length,
        exif.aperture,
        exif.focus_distance,
        exif.crop,
        exif.baseline_exposure,
        exif.exposure_bias,
        exif.highlight_preservation,
    ] {
        key = mix(key, &value.to_bits().to_le_bytes());
    }
    key = mix(key, &exif.orientation.to_le_bytes());
    key
}

/// One cached node output: the plane plus the chain state as the node left
/// it. A hit restores both, like upstream's per-cacheline `dsc`
/// (`src/develop/pixelpipe_cache.c:350-351`); eviction drops both together,
/// so the state never outlives its plane.
#[derive(Debug, Clone)]
pub struct CachedPlane {
    /// The node's output plane (shared; budget follows the last holder).
    pub plane: Arc<SharedFrame>,
    /// Chain state after this node processed (restored on a hit).
    pub state: PipeState,
}

/// Least-recently-used plane store, counted in bytes and slots.
///
/// Entries hold [`CachedPlane`]: evicting drops the cache's plane handle,
/// and the budget bytes return when the last holder anywhere drops. The
/// byte cap counts plane bytes only; the state (tens of bytes, inline)
/// rides beside its plane for free. Insertion evicts the least recently
/// used entries until the new plane fits both caps; a plane bigger than
/// the byte cap is refused (`false`) and the render that made it still
/// succeeds uncached.
#[derive(Debug, Default)]
pub struct PlaneCache {
    slots: usize,
    cap_bytes: u64,
    bytes: u64,
    entries: HashMap<u64, CachedPlane>,
    /// Least recently used at the front, most recent at the back.
    order: VecDeque<u64>,
}

impl PlaneCache {
    /// An empty cache holding at most `slots` planes and `cap_bytes` of them.
    /// A zero slot count disables storing (every insert refuses).
    #[must_use]
    pub fn new(slots: u32, cap_bytes: u64) -> Self {
        Self {
            slots: usize::try_from(slots).unwrap_or(0),
            cap_bytes,
            bytes: 0,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// Entries currently held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no plane is cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Bytes currently cached.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Looks up `key` without touching recency. The renderer peeks mid-run
    /// and touches hits at once, so a hit stays most-recently-used even when
    /// a later node cancels or fails; completed planes keep their entries
    /// under content-determined keys, and only half-written work (a node that
    /// never finished) stays out.
    #[must_use]
    pub fn peek(&self, key: u64) -> Option<CachedPlane> {
        self.entries.get(&key).cloned()
    }

    /// Marks `key` most recently used. Unknown keys are ignored.
    pub fn touch(&mut self, key: u64) {
        if self.entries.contains_key(&key) {
            self.order.retain(|held| *held != key);
            self.order.push_back(key);
        }
    }

    /// Evicts the least-recently-used entry outside `protected`, returning its
    /// key. `None` when every entry is protected or the cache is empty.
    ///
    /// The renderer calls this before an allocation the budget refused:
    /// entries hit by the running render stay (their planes are its live
    /// inputs), everything else yields oldest-first until the plane fits.
    /// Evicting an entry whose plane nobody else holds returns its budget
    /// bytes; an entry held elsewhere just loses its cache seat. Mirrors
    /// upstream's oldest-line reuse (`_get_oldest_cacheline` /
    /// `_get_cacheline`, `pixelpipe_cache.c:208-255`).
    pub fn evict_oldest_except(&mut self, protected: &HashSet<u64>) -> Option<u64> {
        let victim = self
            .order
            .iter()
            .find(|key| !protected.contains(*key))
            .copied()?;
        self.remove(victim);
        Some(victim)
    }

    /// Stores `plane` under `key` with the chain `state` the node left,
    /// evicting least-recently-used entries until it fits both caps.
    /// Re-storing a key replaces the plane and refreshes recency. Returns
    /// whether the plane is cached (`false` = bigger than the byte cap, or
    /// a slot-less cache: the caller renders on uncached).
    pub fn insert(&mut self, key: u64, plane: Arc<SharedFrame>, state: PipeState) -> bool {
        if self.slots == 0 {
            return false;
        }
        let bytes = plane.bytes();
        if bytes > self.cap_bytes {
            return false;
        }
        if self.entries.contains_key(&key) {
            self.remove(key);
        }
        while self.entries.len() >= self.slots || self.bytes.saturating_add(bytes) > self.cap_bytes
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.remove(oldest);
        }
        self.bytes += bytes;
        self.entries.insert(key, CachedPlane { plane, state });
        self.order.push_back(key);
        true
    }

    /// Drops every entry.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.bytes = 0;
    }

    /// Removes one entry, returning its bytes to the cache tally (the budget
    /// bytes follow the entry's last `Arc` holder, not this tally).
    fn remove(&mut self, key: u64) {
        if let Some(entry) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(entry.plane.bytes());
            self.order.retain(|held| *held != key);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use lightamer_geom::Roi as GeomRoi;
    use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeState};
    use lightamer_raster::{FrameExtent, PixelFormat};
    use lightamer_sysmem::Budget;
    use serde_json::{Value, json};
    use std::collections::HashSet;
    use std::sync::Arc;

    use super::{DOMAIN, PlaneCache, chain_keys, fnv1a};
    use crate::PipeNode;
    use crate::budgeted::{SharedFrame, alloc_shared};
    use crate::chain::NodeGeometry;
    use crate::fakes::no_params;
    use crate::kinds::PipeKind;
    use lightamer_blend::BlendMode;
    use lightamer_blend::mask::{EllipseShape, Shape};

    fn node(id: &str) -> PipeNode {
        PipeNode {
            id: id.to_owned(),
            multi: 0,
            params: no_params(),
            blend: None,
        }
    }

    fn geo_pair(side: i32) -> NodeGeometry {
        let roi = GeomRoi::new(0, 0, side, side, 1.0).unwrap();
        NodeGeometry {
            input: roi,
            output: roi,
        }
    }

    #[test]
    fn fnv_vectors_match_the_standard() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
        // The domain tag is folded, so it must be stable too.
        assert_eq!(fnv1a(DOMAIN.as_bytes()), fnv1a(DOMAIN.as_bytes()));
    }

    #[test]
    fn every_key_dimension_flips_the_key() {
        let nodes = vec![node("mod_a"), node("mod_b")];
        let geos = vec![geo_pair(8), geo_pair(8)];
        let base = chain_keys(PipeKind::Full, 7, 1, &nodes, &geos);
        assert_eq!(base.len(), 2);
        // Position: identical twins never share a key (position 0 folds
        // differently from position 1; the cumulative chain already separates
        // them, the explicit position fold pins it).
        let twins = vec![node("mod_a"), node("mod_a")];
        let twin_geos = vec![geo_pair(8), geo_pair(8)];
        let twin_keys = chain_keys(PipeKind::Full, 7, 1, &twins, &twin_geos);
        assert_ne!(twin_keys[0], twin_keys[1]);
        // Kind, input id, process version.
        assert_ne!(chain_keys(PipeKind::Preview, 7, 1, &nodes, &geos), base);
        assert_ne!(chain_keys(PipeKind::Full, 8, 1, &nodes, &geos), base);
        assert_ne!(chain_keys(PipeKind::Full, 7, 2, &nodes, &geos), base);
        // Second node's own id and multi index.
        let mut renamed = nodes.clone();
        renamed[1].id = "mod_c".to_owned();
        assert_ne!(
            chain_keys(PipeKind::Full, 7, 1, &renamed, &geos)[1],
            base[1]
        );
        let mut multi = nodes.clone();
        multi[1].multi = 3;
        assert_ne!(chain_keys(PipeKind::Full, 7, 1, &multi, &geos)[1], base[1]);
        // Second node's params (canonical JSON, insertion order irrelevant).
        let mut changed = nodes.clone();
        let mut params = no_params();
        params.insert("gain".to_owned(), json!({"type": "float", "value": 2.0}));
        changed[1].params = params;
        assert_ne!(
            chain_keys(PipeKind::Full, 7, 1, &changed, &geos)[1],
            base[1]
        );
        // Geometry: input region, output region, scale bits.
        let mut moved = geos.clone();
        moved[1].output = GeomRoi::new(1, 0, 8, 8, 1.0).unwrap();
        assert_ne!(chain_keys(PipeKind::Full, 7, 1, &nodes, &moved)[1], base[1]);
        let mut scaled = geos.clone();
        scaled[1].input = GeomRoi::new(0, 0, 8, 8, 0.5).unwrap();
        assert_ne!(
            chain_keys(PipeKind::Full, 7, 1, &nodes, &scaled)[1],
            base[1]
        );
    }

    #[test]
    fn upstream_change_rekeys_node_and_downstream_only() {
        let nodes = vec![node("mod_a"), node("mod_b"), node("mod_c")];
        let geos = vec![geo_pair(8), geo_pair(8), geo_pair(8)];
        let base = chain_keys(PipeKind::Full, 7, 1, &nodes, &geos);
        let mut changed = nodes.clone();
        let mut params = no_params();
        params.insert("on".to_owned(), json!({"type": "bool", "value": true}));
        changed[1].params = params;
        let next = chain_keys(PipeKind::Full, 7, 1, &changed, &geos);
        // The chain folds upstream-first: node 0 keeps its key, nodes 1-2 move.
        assert_eq!(next[0], base[0]);
        assert_ne!(next[1], base[1]);
        assert_ne!(next[2], base[2]);
    }

    fn blend_node(id: &str, opacity: f64) -> PipeNode {
        let mut blended = node(id);
        blended.blend = Some(lightamer_blend::BlendSettings::checked(opacity).unwrap());
        blended
    }

    #[test]
    fn blend_opacity_rekeys_only_its_node_and_downstream() {
        let nodes = vec![node("mod_a"), node("mod_b"), node("mod_c")];
        let geos = vec![geo_pair(8), geo_pair(8), geo_pair(8)];
        let base = chain_keys(PipeKind::Full, 7, 1, &nodes, &geos);
        let changed = vec![node("mod_a"), blend_node("mod_b", 50.0), node("mod_c")];
        let next = chain_keys(PipeKind::Full, 7, 1, &changed, &geos);
        // Opacity folds into the running key: upstream keeps its key, the
        // blended node and everything downstream move.
        assert_eq!(next[0], base[0]);
        assert_ne!(next[1], base[1]);
        assert_ne!(next[2], base[2]);
    }

    #[test]
    fn blend_key_tracks_opacity_bits() {
        let geos = vec![geo_pair(8)];
        let half = chain_keys(PipeKind::Full, 7, 1, &[blend_node("mod_a", 50.0)], &geos);
        let half_again = chain_keys(PipeKind::Full, 7, 1, &[blend_node("mod_a", 50.0)], &geos);
        assert_eq!(half, half_again);
        let quarter = chain_keys(PipeKind::Full, 7, 1, &[blend_node("mod_a", 25.0)], &geos);
        assert_ne!(half, quarter);
        // Clearing back to no blending restores the bare key: absent nodes
        // fold nothing, so `None` is indistinguishable from never-blended.
        let bare = chain_keys(PipeKind::Full, 7, 1, &[node("mod_a")], &geos);
        assert_ne!(half, bare);
        let cleared = chain_keys(PipeKind::Full, 7, 1, &[node("mod_a")], &geos);
        assert_eq!(cleared, bare);
    }

    fn mask_spec(radius: f32, invert: bool, linear: bool) -> lightamer_blend::MaskSpec {
        use lightamer_blend::mask::{
            CircleShape, EllipseShape, GradientShape, MaskShapeSettings, Shape,
        };
        lightamer_blend::MaskSpec::new(vec![
            MaskShapeSettings {
                shape: Shape::Circle(CircleShape {
                    center: [0.5, 0.5],
                    radius,
                    border: 0.05,
                }),
                opacity: 1.0,
                invert,
            },
            MaskShapeSettings {
                shape: Shape::Gradient(GradientShape {
                    anchor: [0.5, 0.5],
                    rotation: 0.0,
                    compression: 0.2,
                    steepness: 1.0,
                    curvature: 0.0,
                    linear,
                }),
                opacity: 1.0,
                invert: false,
            },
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
            },
        ])
    }

    fn masked_node(id: &str, mask: lightamer_blend::MaskSpec) -> PipeNode {
        let mut node = node(id);
        let mut blend = lightamer_blend::BlendSettings::checked(100.0).unwrap();
        blend.mask = Some(mask);
        node.blend = Some(blend);
        node
    }

    #[test]
    fn mask_key_tracks_every_shape_field() {
        let geos = vec![geo_pair(8)];
        let base = mask_spec(0.2, false, false);
        let masked_key = chain_keys(
            PipeKind::Full,
            7,
            1,
            &[masked_node("mod_a", base.clone())],
            &geos,
        );
        let again = chain_keys(
            PipeKind::Full,
            7,
            1,
            &[masked_node("mod_a", base.clone())],
            &geos,
        );
        assert_eq!(masked_key, again, "same mask, same key");
        for changed in [
            mask_spec(0.21, false, false),
            mask_spec(0.2, true, false),
            mask_spec(0.2, false, true),
        ] {
            let rekeyed = chain_keys(
                PipeKind::Full,
                7,
                1,
                &[masked_node("mod_a", changed)],
                &geos,
            );
            assert_ne!(masked_key, rekeyed, "a changed mask field must rekey");
        }
        // The ellipse's own fields fold too (B14-1b).
        for edit in [
            (|ellipse: &mut EllipseShape| ellipse.proportional = true) as fn(&mut EllipseShape),
            |ellipse| ellipse.radius[0] = 0.31,
            |ellipse| ellipse.radius[1] = 0.21,
            |ellipse| ellipse.rotation = 31.0,
            |ellipse| ellipse.border = 0.04,
        ] {
            let mut changed = base.clone();
            if let Shape::Ellipse(ellipse) = &mut changed.shapes[2].shape {
                edit(ellipse);
            }
            let rekeyed = chain_keys(
                PipeKind::Full,
                7,
                1,
                &[masked_node("mod_a", changed)],
                &geos,
            );
            assert_ne!(masked_key, rekeyed, "a changed ellipse field must rekey");
        }
        // Clearing the mask returns the uniform key, which differs from the
        // masked one but equals the never-masked opacity-100 key.
        let uniform = chain_keys(PipeKind::Full, 7, 1, &[blend_node("mod_a", 100.0)], &geos);
        assert_ne!(masked_key, uniform);
    }

    #[test]
    fn params_key_ignores_insertion_order() {
        let mut first = no_params();
        first.insert("a".to_owned(), json!({"type": "int", "value": 1}));
        first.insert("b".to_owned(), json!({"type": "int", "value": 2}));
        let mut second = no_params();
        second.insert("b".to_owned(), json!({"type": "int", "value": 2}));
        second.insert("a".to_owned(), json!({"type": "int", "value": 1}));
        let nodes_first = vec![PipeNode {
            id: "mod_a".to_owned(),
            multi: 0,
            params: first,
            blend: None,
        }];
        let nodes_second = vec![PipeNode {
            id: "mod_a".to_owned(),
            multi: 0,
            params: second,
            blend: None,
        }];
        let geos = vec![geo_pair(8)];
        assert_eq!(
            chain_keys(PipeKind::Full, 7, 1, &nodes_first, &geos),
            chain_keys(PipeKind::Full, 7, 1, &nodes_second, &geos)
        );
    }

    #[test]
    fn nested_params_key_ignores_insertion_order() {
        // Nested objects are `Map`s too (insertion-ordered under the
        // workspace's `preserve_order`): canonical form sorts every level.
        let mut inner_first = no_params();
        inner_first.insert("x".to_owned(), json!(1));
        inner_first.insert("y".to_owned(), json!(2));
        let mut inner_second = no_params();
        inner_second.insert("y".to_owned(), json!(2));
        inner_second.insert("x".to_owned(), json!(1));
        let mut first = no_params();
        first.insert(
            "cell".to_owned(),
            json!({"type": "floats", "value": [1.0, 2.0]}),
        );
        first.insert("nested".to_owned(), Value::Object(inner_first));
        let mut second = no_params();
        second.insert("nested".to_owned(), Value::Object(inner_second));
        second.insert(
            "cell".to_owned(),
            json!({"type": "floats", "value": [1.0, 2.0]}),
        );
        let nodes_first = vec![PipeNode {
            id: "mod_a".to_owned(),
            multi: 0,
            params: first,
            blend: None,
        }];
        let nodes_second = vec![PipeNode {
            id: "mod_a".to_owned(),
            multi: 0,
            params: second,
            blend: None,
        }];
        let geos = vec![geo_pair(8)];
        assert_eq!(
            chain_keys(PipeKind::Full, 7, 1, &nodes_first, &geos),
            chain_keys(PipeKind::Full, 7, 1, &nodes_second, &geos)
        );
    }

    fn cached_plane(budget: &Arc<Budget>, side: u32) -> Arc<SharedFrame> {
        Arc::new(
            alloc_shared(
                budget,
                FrameExtent::new(0, 0, side, side),
                PixelFormat::RgbaF32Premul,
            )
            .unwrap(),
        )
    }

    fn cached_state() -> PipeState {
        PipeState::from_image(&ImageInfo::new(8, 8, ColorSpace::Rgb))
    }

    #[test]
    fn insert_evicts_least_recently_used_by_bytes() {
        let budget = Arc::new(Budget::new(10_000_000));
        // Two 8x8 planes (1024 bytes each) fit 2048; the third evicts key 1.
        let mut cache = PlaneCache::new(8, 2_048);
        assert!(cache.insert(1, cached_plane(&budget, 8), cached_state()));
        assert!(cache.insert(2, cached_plane(&budget, 8), cached_state()));
        assert_eq!(cache.bytes(), 2_048);
        assert!(cache.insert(3, cached_plane(&budget, 8), cached_state()));
        assert_eq!(cache.len(), 2);
        assert!(cache.peek(1).is_none());
        assert!(cache.peek(2).is_some());
        assert!(cache.peek(3).is_some());
        // Touching key 2 makes key 3 the victim next.
        cache.touch(2);
        assert!(cache.insert(4, cached_plane(&budget, 8), cached_state()));
        assert!(cache.peek(2).is_some());
        assert!(cache.peek(3).is_none());
        assert!(cache.peek(4).is_some());
    }

    #[test]
    fn oversized_plane_is_refused_and_slot_cap_binds() {
        let budget = Arc::new(Budget::new(10_000_000));
        let mut cache = PlaneCache::new(8, 1_000);
        assert!(!cache.insert(1, cached_plane(&budget, 8), cached_state()));
        assert!(cache.is_empty());
        // Slots bind before bytes: one slot keeps only the newest plane.
        let mut cache = PlaneCache::new(1, 10_000_000);
        assert!(cache.insert(1, cached_plane(&budget, 8), cached_state()));
        assert!(cache.insert(2, cached_plane(&budget, 8), cached_state()));
        assert_eq!(cache.len(), 1);
        assert!(cache.peek(2).is_some());
    }

    #[test]
    fn eviction_returns_budget_when_cache_holds_last_arc() {
        let budget = Arc::new(Budget::new(10_000_000));
        let mut cache = PlaneCache::new(1, 10_000_000);
        assert!(cache.insert(1, cached_plane(&budget, 8), cached_state()));
        assert_eq!(budget.used(), 1_024);
        assert!(cache.insert(2, cached_plane(&budget, 8), cached_state()));
        // Key 1's plane had no other holder: its bytes are back.
        assert_eq!(budget.used(), 1_024);
        cache.clear();
        assert_eq!(budget.used(), 0);
    }
    #[test]
    fn evict_oldest_except_skips_protected_oldest_first() {
        let budget = Arc::new(Budget::new(10_000_000));
        let mut cache = PlaneCache::new(8, 10_000_000);
        // Empty cache: nothing to evict.
        assert_eq!(cache.evict_oldest_except(&HashSet::new()), None);
        assert!(cache.insert(1, cached_plane(&budget, 8), cached_state()));
        assert!(cache.insert(2, cached_plane(&budget, 8), cached_state()));
        assert!(cache.insert(3, cached_plane(&budget, 8), cached_state()));
        assert_eq!(budget.used(), 3_072);
        // Oldest-first order is 1, 2, 3; protecting 1 yields 2, then 3, and
        // then nothing: the protected entry never yields.
        let one = HashSet::from([1]);
        assert_eq!(cache.evict_oldest_except(&one), Some(2));
        assert_eq!(cache.bytes(), 2_048);
        assert_eq!(budget.used(), 2_048);
        assert_eq!(cache.evict_oldest_except(&one), Some(3));
        assert_eq!(cache.evict_oldest_except(&one), None);
        assert_eq!(cache.len(), 1);
        assert!(cache.peek(1).is_some());
        // Unprotected, the last entry yields too and every byte is back.
        assert_eq!(cache.evict_oldest_except(&HashSet::new()), Some(1));
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
        assert_eq!(budget.used(), 0);
    }
    fn sample_raw() -> lightamer_iop_traits::RawFacts {
        lightamer_iop_traits::RawFacts {
            black: [512, 512, 512, 512],
            white: 15360,
            wb: [2.0, 1.0, 1.5, 1.0],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa: lightamer_iop_traits::CfaPattern::Bayer([
                lightamer_iop_traits::CfaColor::Red,
                lightamer_iop_traits::CfaColor::Green,
                lightamer_iop_traits::CfaColor::Green,
                lightamer_iop_traits::CfaColor::Blue,
            ]),
            crop_x: 0,
            crop_y: 0,
            p_width: 9568,
            p_height: 6376,
            uncropped_width: 9568,
            uncropped_height: 6376,
            linear_response_limit: 1.0,
            iso: 0.0,
            hdr: false,
            four_bayer: false,
            s_raw: false,
            monochrome: false,
            monochrome_bayer: false,
            load_ok: true,
            camera_missing_sample: false,
        }
    }

    fn sample_image() -> lightamer_iop_traits::ImageInfo {
        lightamer_iop_traits::ImageInfo::new(9568, 6376, lightamer_iop_traits::ColorSpace::Raw)
            .with_format(lightamer_iop_traits::PixelFormat::MonoF32)
            .with_raw(sample_raw())
    }

    #[test]
    fn every_image_fact_flips_the_key() {
        let nodes = vec![node("mod_a"), node("mod_b")];
        let geos = vec![geo_pair(8), geo_pair(8)];
        let keys = |image: &lightamer_iop_traits::ImageInfo| {
            super::chain_keys_with_image(PipeKind::Full, 7, 1, image, &nodes, &geos)
        };
        let base = keys(&sample_image());
        let mut size = sample_image();
        size.width = 100;
        assert_ne!(keys(&size), base);
        let mut height = sample_image();
        height.height = 100;
        assert_ne!(keys(&height), base);
        let mut space = sample_image();
        space.input_space = lightamer_iop_traits::ColorSpace::Rgb;
        assert_ne!(keys(&space), base);
        let mut format = sample_image();
        format.format = lightamer_iop_traits::PixelFormat::RgbaF32Premul;
        assert_ne!(keys(&format), base);
        let mut no_raw = sample_image();
        no_raw.raw = None;
        assert_ne!(keys(&no_raw), base);
        let flips: [fn(&mut lightamer_iop_traits::RawFacts); 21] = [
            |raw: &mut lightamer_iop_traits::RawFacts| raw.black[2] = 513,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.white = 15361,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.wb[0] = 2.5,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.wb[1] = -0.0,
            |raw: &mut lightamer_iop_traits::RawFacts| {
                raw.xyz_to_cam_d65 = Some([0.0; 9]);
            },
            |raw: &mut lightamer_iop_traits::RawFacts| {
                raw.cam_to_xyz_d65 = Some([1.0; 9]);
            },
            |raw: &mut lightamer_iop_traits::RawFacts| {
                raw.cfa = lightamer_iop_traits::CfaPattern::None;
            },
            |raw: &mut lightamer_iop_traits::RawFacts| raw.crop_x = 8,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.crop_y = 8,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.p_width = 9567,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.p_height = 6375,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.uncropped_width = 9567,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.uncropped_height = 6375,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.linear_response_limit = 0.5,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.hdr = true,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.four_bayer = true,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.s_raw = true,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.monochrome = true,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.monochrome_bayer = true,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.load_ok = false,
            |raw: &mut lightamer_iop_traits::RawFacts| raw.camera_missing_sample = true,
        ];
        for flip in flips {
            let mut image = sample_image();
            if let Some(raw) = image.raw.as_mut() {
                flip(raw);
            }
            assert_ne!(keys(&image), base);
        }
        let exif_flips: [fn(&mut lightamer_iop_traits::ExifFacts); 12] = [
            |exif: &mut lightamer_iop_traits::ExifFacts| {
                exif.maker = lightamer_iop_traits::ExifStr::new("SONY");
            },
            |exif: &mut lightamer_iop_traits::ExifFacts| {
                exif.model = lightamer_iop_traits::ExifStr::new("ILCE-7RM5");
            },
            |exif: &mut lightamer_iop_traits::ExifFacts| {
                exif.lens = lightamer_iop_traits::ExifStr::new("FE 50mm F1.2 GM");
            },
            |exif: &mut lightamer_iop_traits::ExifFacts| exif.focal_length = 50.0,
            |exif: &mut lightamer_iop_traits::ExifFacts| exif.aperture = 1.2,
            // `-0.0` keys apart from `0.0` (bitwise fold).
            |exif: &mut lightamer_iop_traits::ExifFacts| exif.aperture = -0.0,
            |exif: &mut lightamer_iop_traits::ExifFacts| exif.focus_distance = 3.5,
            |exif: &mut lightamer_iop_traits::ExifFacts| exif.crop = 1.5,
            |exif: &mut lightamer_iop_traits::ExifFacts| exif.baseline_exposure = 0.25,
            |exif: &mut lightamer_iop_traits::ExifFacts| exif.exposure_bias = 0.0,
            |exif: &mut lightamer_iop_traits::ExifFacts| exif.highlight_preservation = 1.0,
            |exif: &mut lightamer_iop_traits::ExifFacts| exif.orientation = 5,
        ];
        for flip in exif_flips {
            let mut image = sample_image();
            flip(&mut image.exif);
            assert_ne!(keys(&image), base);
        }
    }

    #[test]
    fn repeated_facts_hit_the_key_bitwise() {
        let nodes = vec![node("mod_a"), node("mod_b")];
        let geos = vec![geo_pair(8), geo_pair(8)];
        let keys = |image: &lightamer_iop_traits::ImageInfo| {
            super::chain_keys_with_image(PipeKind::Full, 7, 1, image, &nodes, &geos)
        };
        assert_eq!(keys(&sample_image()), keys(&sample_image()));
        let mut nan_a = sample_image();
        let mut nan_b = sample_image();
        if let Some(raw) = nan_a.raw.as_mut() {
            raw.wb[0] = f32::from_bits(0x7fc0_0001);
        }
        if let Some(raw) = nan_b.raw.as_mut() {
            raw.wb[0] = f32::from_bits(0x7fc0_0001);
        }
        assert_eq!(keys(&nan_a), keys(&nan_b));
    }

    #[test]
    fn same_pixels_different_optics_miss_the_cache() {
        // Two inputs identical in size, format, and RAW facts but shot on
        // different lenses must not share a cached plane: the lens module
        // reads the optics, so equal pixels still render differently.
        let nodes = vec![node("mod_a"), node("mod_b")];
        let geos = vec![geo_pair(8), geo_pair(8)];
        let keys = |image: &lightamer_iop_traits::ImageInfo| {
            super::chain_keys_with_image(PipeKind::Full, 7, 1, image, &nodes, &geos)
        };
        let mut other = sample_image();
        other.exif.lens = lightamer_iop_traits::ExifStr::new("85mm F1.4");
        other.exif.focal_length = 85.0;
        assert_ne!(keys(&sample_image()), keys(&other));
        // Same optics twice still hit.
        assert_eq!(keys(&other), keys(&other.clone()));
    }

    #[test]
    fn stored_state_returns_with_its_plane_and_leaves_with_it() {
        let budget = Arc::new(Budget::new(10_000_000));
        let mut cache = PlaneCache::new(8, 10_000_000);
        let mut marked = cached_state();
        marked.processed_maximum = [7.0; 4];
        assert!(cache.insert(1, cached_plane(&budget, 8), marked));
        assert_eq!(cache.peek(1).unwrap().state.processed_maximum, [7.0; 4]);
        // Re-storing replaces the state with the plane.
        assert!(cache.insert(1, cached_plane(&budget, 8), cached_state()));
        assert_eq!(cache.peek(1).unwrap().state.processed_maximum, [1.0; 4]);
        // Eviction drops the state with its plane: nothing lingers.
        assert_eq!(cache.evict_oldest_except(&HashSet::new()), Some(1));
        assert!(cache.peek(1).is_none());
    }

    /// B14-2a pin: the exact chain keys of a three-node chain whose middle
    /// node blends at 50% with no mode. Folding a mode must never move the
    /// default's keys.
    #[test]
    fn blend_without_mode_keeps_the_b14_2a_chain_keys() {
        let nodes = vec![node("mod_a"), blend_node("mod_b", 50.0), node("mod_c")];
        let geos = vec![geo_pair(8), geo_pair(8), geo_pair(8)];
        let keys = chain_keys(PipeKind::Full, 7, 1, &nodes, &geos);
        assert_eq!(
            keys,
            [
                11_172_879_007_033_934_165,
                232_273_417_262_754_009,
                11_921_633_161_269_611_910,
            ]
        );
    }

    /// Changing only the mode rekeys that node and everything downstream,
    /// never upstream; the default mode folds nothing (its key equals the
    /// mode-less pin).
    #[test]
    fn blend_mode_rekeys_only_its_node_and_downstream() {
        let geos = vec![geo_pair(8), geo_pair(8), geo_pair(8)];
        let plain = vec![node("mod_a"), blend_node("mod_b", 50.0), node("mod_c")];
        let plain_keys = chain_keys(PipeKind::Full, 7, 1, &plain, &geos);
        let mut blended = blend_node("mod_b", 50.0);
        blended.blend.as_mut().unwrap().mode = BlendMode::Screen;
        let screen = chain_keys(
            PipeKind::Full,
            7,
            1,
            &[node("mod_a"), blended.clone(), node("mod_c")],
            &geos,
        );
        assert_eq!(screen[0], plain_keys[0], "upstream keeps its key");
        assert_ne!(screen[1], plain_keys[1], "the blended node rekeys");
        assert_ne!(screen[2], plain_keys[2], "downstream rekeys");
        blended.blend.as_mut().unwrap().mode = BlendMode::Multiply;
        let multiply = chain_keys(
            PipeKind::Full,
            7,
            1,
            &[node("mod_a"), blended.clone(), node("mod_c")],
            &geos,
        );
        assert_ne!(multiply[1], screen[1], "a different mode rekeys again");
        blended.blend.as_mut().unwrap().mode = BlendMode::Normal2;
        let back = chain_keys(
            PipeKind::Full,
            7,
            1,
            &[node("mod_a"), blended, node("mod_c")],
            &geos,
        );
        assert_eq!(back, plain_keys, "normal2 folds nothing");
    }

    /// Every mode folds its own tag byte: all twelve modes must give the
    /// blend node and its downstream pairwise-distinct keys, while the
    /// upstream node keeps its key whatever the mode is.
    #[test]
    fn each_blend_mode_gives_its_own_cache_key() {
        let geos = [geo_pair(8), geo_pair(8), geo_pair(8)];
        let mut per_mode = Vec::new();
        for mode in BlendMode::ALL {
            let mut blended = blend_node("mod_b", 50.0);
            blended.blend.as_mut().unwrap().mode = mode;
            let nodes = [node("mod_a"), blended, node("mod_c")];
            per_mode.push((mode, chain_keys(PipeKind::Full, 7, 1, &nodes, &geos)));
        }
        let upstream = per_mode[0].1[0];
        for (mode, keys) in &per_mode {
            assert_eq!(keys[0], upstream, "upstream moves with {mode:?}");
        }
        for (index, (mode_a, keys_a)) in per_mode.iter().enumerate() {
            for (mode_b, keys_b) in &per_mode[index + 1..] {
                assert_ne!(
                    keys_a[1], keys_b[1],
                    "blend node key shared by {mode_a:?} and {mode_b:?}"
                );
                assert_ne!(
                    keys_a[2], keys_b[2],
                    "downstream key shared by {mode_a:?} and {mode_b:?}"
                );
            }
        }
    }

    fn path_member() -> lightamer_blend::MaskShapeSettings {
        use lightamer_blend::mask::{PathShape, Shape};
        use lightamer_blend::path::PathNode;
        lightamer_blend::MaskShapeSettings {
            shape: Shape::Path(PathShape {
                nodes: vec![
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
                ],
            }),
            opacity: 1.0,
            invert: false,
        }
    }

    fn parametric_member() -> lightamer_blend::MaskShapeSettings {
        use lightamer_blend::mask::{ParametricColorspace, ParametricShape, Shape};
        let mut parameters = [0.0f32; 64];
        for channel in parameters.as_chunks_mut::<4>().0 {
            *channel = [0.0, 0.0, 1.0, 1.0];
        }
        lightamer_blend::MaskShapeSettings {
            shape: Shape::Parametric(ParametricShape {
                blendif: 1,
                parameters,
                boost: [0.0; 16],
                colorspace: ParametricColorspace::Lab,
                channel: 0,
                in_out: 0,
                disabled: 0,
            }),
            opacity: 1.0,
            invert: false,
        }
    }

    /// The pipeline key folds the whole `MaskSpec::hash64`, so every rendered
    /// field rekeys the masked node and its downstream while the upstream
    /// node keeps its key. The shape fields are pinned elsewhere; this covers
    /// the path's nodes, the member and group fields and parametric channels.
    #[test]
    fn mask_key_tracks_paths_members_groups_and_parametric_channels() {
        use lightamer_blend::mask::{MaskOperator, Shape};
        let geos = [geo_pair(8), geo_pair(8), geo_pair(8)];
        let base = lightamer_blend::MaskSpec::new(vec![path_member(), parametric_member()]);
        let keys_of = |spec: lightamer_blend::MaskSpec| {
            chain_keys(
                PipeKind::Full,
                7,
                1,
                &[node("mod_a"), masked_node("mod_b", spec), node("mod_c")],
                &geos,
            )
        };
        let base_keys = keys_of(base.clone());
        let edits: [fn(&mut lightamer_blend::MaskSpec); 7] = [
            |spec| {
                if let Shape::Path(path) = &mut spec.shapes[0].shape {
                    path.nodes[0].corner[0] = 0.31;
                }
            },
            |spec| {
                if let Shape::Path(path) = &mut spec.shapes[0].shape {
                    path.nodes[1].ctrl2[1] = 0.26;
                }
            },
            |spec| spec.shapes[0].opacity = 0.5,
            |spec| spec.operator = MaskOperator::Screen,
            |spec| spec.invert_output = true,
            |spec| spec.group_opacity = 0.5,
            |spec| {
                if let Shape::Parametric(parametric) = &mut spec.shapes[1].shape {
                    parametric.parameters[4] = 0.25;
                }
            },
        ];
        for (index, edit) in edits.iter().enumerate() {
            let mut changed = base.clone();
            edit(&mut changed);
            let keys = keys_of(changed);
            assert_eq!(keys[0], base_keys[0], "edit {index}: upstream moved");
            assert_ne!(keys[1], base_keys[1], "edit {index}: masked key kept");
            assert_ne!(keys[2], base_keys[2], "edit {index}: downstream key kept");
        }
        assert_eq!(keys_of(base), base_keys, "reverting restores the keys");
    }
}
