// SPDX-License-Identifier: GPL-3.0-or-later
//! The object-safe module trait.

use std::any::Any;
use std::sync::Arc;

use serde_json::{Map, Value};

use super::{
    ColorSpace, ImageInfo, ModuleDesc, ModuleFlags, PipeError, PipeKind, PipeState, PixelFormat,
    Plane, PlaneMut, RenderNotice, Roi, RoiCtx, TilingReq,
};

/// Opaque per-instance commit product: `commit` seals it, only the module
/// that made it knows how to open it again (downcast).
///
/// `Arc` shares it across the threads a tiled run spreads over.
pub type CommitData = Arc<dyn Any + Send + Sync>;

/// One discovered module behind a shared pointer: the registry table holds
/// these, mixing every module kind in a single `Vec`.
pub type SharedModule = Arc<dyn IopModule>;

/// Per-image defaults one module reports: the parameter cells that differ
/// per image plus whether the module is enabled by default for it. See
/// [`IopModule::image_defaults`].
#[derive(Debug, Clone, Default)]
pub struct ImageDefaults {
    /// Default parameter cells (`{"type": ..., "value": ...}` each); only
    /// cells that differ per image need listing.
    pub params: Map<String, Value>,
    /// Whether the module is enabled by default for this image.
    pub enabled: bool,
}

/// One implemented module behind its id: what domain `IMPLEMENTED` tables hold.
pub type ImplementedModule = (&'static str, fn() -> SharedModule);

/// What every pipeline module implements.
///
/// Object-safe by construction (only `&self` receivers, no generics, no
/// associated types): the CORE-DESIGN §1 sketch used `Params`/`Piece`
/// associated types, which cannot sit behind one `dyn` table — auto-
/// discovery needs exactly that table, so parameters arrive as the JSON
/// object the history model stores and commit products travel as
/// [`CommitData`].
///
/// Callback map to `src/iop/iop_api.h` in `refs/dt-master`:
/// `desc` → `op`/`flags()`; `colorspaces` → `default/input/output_colorspace`
/// (`iop_api.h:97-110`, defaulting to `default_colorspace` per
/// `src/develop/format.c:81-93`); `commit` → `commit_params` (`:199`);
/// `image_defaults` → `reload_defaults` via `dt_iop_reload_defaults`
/// (`src/develop/imageop.c:1551-1582`, empty params + not enabled by default);
/// `output_format` → no upstream counterpart (our declaration: per-node
/// plane formats, like `stats` below); `prepare_full_stats` → no upstream
/// counterpart (our scheduling: whole-chain-input statistics once per run,
/// where upstream prepares them lazily inside the module's processing);
/// `roi_out`/`roi_in` → `modify_roi_out`/`modify_roi_in` (`:213-243`,
/// identity by default per `src/develop/imageop.c:108-125`); `tiling` →
/// `tiling_callback` (`:119-124`, default per `src/develop/tiling.c:1903-1921`);
/// `distort_transform`/`distort_backtransform` → `distort_transform`/
/// `distort_backtransform` (`:301-309`, never distort by default);
/// `process` → `process`.
pub trait IopModule: Send + Sync {
    /// This module's self-description: id, flags, colorspace contract.
    fn desc(&self) -> &ModuleDesc;

    /// Module id, from the description.
    fn id(&self) -> &str {
        self.desc().id
    }

    /// Capability flags; an unfilled description means no flags.
    fn flags(&self) -> ModuleFlags {
        self.desc().flags.unwrap_or_else(ModuleFlags::empty)
    }

    /// Expected input and produced output colorspaces.
    ///
    /// A filled description wins; otherwise (Rgb, Rgb): this pipeline's
    /// working space is linear RGB and its buffers are RGBA, so an
    /// undescribed module is assumed RGB-native on both sides.
    fn colorspaces(&self) -> (ColorSpace, ColorSpace) {
        self.desc()
            .colorspaces
            .map_or((ColorSpace::Rgb, ColorSpace::Rgb), |req| {
                (req.input, req.output)
            })
    }

    /// Colorspaces of this *committed instance*, for arms whose spaces depend
    /// on parameters (colorin's legacy Lab input/output).
    ///
    /// Negotiation calls this after `commit`; the static description above
    /// stays the default and the pre-commit answer. Modules whose spaces
    /// never vary keep the default.
    fn colorspaces_for(&self, data: &CommitData) -> (ColorSpace, ColorSpace) {
        let _ = data;
        self.colorspaces()
    }

    /// Seals this instance's parameters into opaque per-instance data.
    ///
    /// `params` is the instance's JSON object (`{"type": ..., "value": ...}`
    /// cells); `image` carries the decoded size and input colorspace. Reads
    /// belong to the [`get_float`](super::get_float)-family helpers.
    /// `state` is the chain state so far: commits run in chain order sharing
    /// one value, so a commit reads what earlier commits wrote (upstream
    /// commits instead read a synch-time snapshot of `pipe->dsc`). `kind`
    /// is the render this commit serves (upstream's `pipe->type`):
    /// kind-gated behavior (hotpixels' `markfixed`) reads it here.
    ///
    /// # Errors
    ///
    /// [`PipeError::InvalidParams`] for malformed parameters.
    fn commit(
        &self,
        params: &Map<String, Value>,
        image: &ImageInfo,
        state: &mut PipeState,
        kind: PipeKind,
    ) -> Result<CommitData, PipeError>;

    /// Per-image default parameters and default-enabled state.
    ///
    /// Upstream counterpart: `dt_iop_reload_defaults` plus the module's
    /// `reload_defaults` (`src/develop/imageop.c:1551-1582` in
    /// `refs/dt-master`), which refills `default_params` from the current
    /// image and copies them over the instance params. Here the same
    /// decision is a pure function: `image` carries the capture facts,
    /// `first_instance` marks the chain's first node with this module's id
    /// (upstream's `dt_iop_is_first_instance`, `:4529`), `kind` is the
    /// running pipe (some answers are kind-gated, like `commit`'s own
    /// kind reads), and the result only lists cells that differ per
    /// image — absent keys keep whatever fallback the module's `commit`
    /// already applies to missing keys.
    ///
    /// The engine asks this for every module the photo settings do not
    /// name and renders an enabled default instance for each `true`
    /// answer; `false` adds nothing. The default says nothing (empty
    /// params, not enabled): modules whose defaults never vary with the
    /// image keep it. "No opinion" and "off by default" read identically
    /// to the engine — both add nothing — so the answer stays a `bool`.
    fn image_defaults(
        &self,
        image: &ImageInfo,
        first_instance: bool,
        kind: PipeKind,
    ) -> ImageDefaults {
        let _ = image;
        let _ = first_instance;
        let _ = kind;
        ImageDefaults::default()
    }

    /// Pixel format this module outputs for `input`.
    ///
    /// Identity by default: most modules keep the format they are given.
    /// The pipe threads this from the input frame to size every node plane;
    /// a module that changes format (mosaic in, RGBA out) overrides it.
    fn output_format(&self, input: PixelFormat) -> PixelFormat {
        input
    }

    /// Output region this module produces for input region `rin`.
    /// Identity by default.
    fn roi_out(&self, data: &CommitData, rin: Roi) -> Roi {
        let _ = data;
        rin
    }

    /// Input region this module needs to produce output region `rout`.
    /// Identity by default. `ctx` is the dimensions row's record for this
    /// node (`piece->buf_in` / `piece->buf_out`): modules whose input needs
    /// depend on the full frame (upstream's `flip`/`crop`/`lens` read the
    /// buffers here) take their anchors from it instead of the render's
    /// own regions.
    fn roi_in(&self, data: &CommitData, rout: Roi, ctx: RoiCtx) -> Roi {
        let _ = data;
        let _ = ctx;
        rout
    }

    /// Memory/overlap/alignment needs; darktable's default callback unless
    /// overridden.
    fn tiling(&self, data: &CommitData, rin: &Roi, rout: &Roi) -> TilingReq {
        let _ = data;
        TilingReq::default_for(rin, rout, self.flags())
    }

    /// Forward distortion of point pairs, in place.
    ///
    /// `pts` holds xy pairs in full-frame pixels (upstream's `distort_transform`).
    /// `ctx` is the dimensions row's record for this node: the transform
    /// reads its frame anchors from `ctx.buf_in` (upstream's `flip`
    /// and `lens` do exactly that) instead of the render's own regions.
    /// Returns whether the transform ran; the default never distorts. An odd
    /// point count refuses (`false`): there is no typed channel here, and a
    /// silent misalignment would be worse than a no-op.
    fn distort_transform(&self, data: &CommitData, pts: &mut [f32], ctx: RoiCtx) -> bool {
        let _ = data;
        let _ = pts;
        let _ = ctx;
        false
    }

    /// Backward distortion of point pairs, in place.
    ///
    /// Same contract as [`Self::distort_transform`] for the inverse direction
    /// (upstream's `distort_backtransform`).
    fn distort_backtransform(&self, data: &CommitData, pts: &mut [f32], ctx: RoiCtx) -> bool {
        let _ = data;
        let _ = pts;
        let _ = ctx;
        false
    }

    /// What whole-image statistics this module needs before it renders.
    ///
    /// [`StatsNeeds::Local`](super::StatsNeeds) by default: output pixels
    /// depend only on their support region, so the module streams band by
    /// band with no extra help.
    fn stats(&self) -> super::StatsNeeds {
        super::StatsNeeds::Local
    }
    /// Prepares this instance's whole-chain-input statistics before it renders.
    ///
    /// Only nodes whose `stats()` is not [`StatsNeeds::Local`](super::StatsNeeds::Local)
    /// get this call, once per render: the whole-frame run calls it on a cache
    /// miss before `process`, the streaming run once after planning (fetching
    /// the full input extent a single time for every such node). `input` is the
    /// chain's full input frame (not this node's input), `image` the decoded
    /// facts, `state` the chain state to read upstream publications from —
    /// the whole-frame run passes the evolved value (prior nodes' processing
    /// mutations included), the streaming run the pristine commit state, so
    /// the hook reads commit-stable publications only. The module seals the
    /// result into its own commit product (interior mutability), so `process`
    /// stays streaming.
    ///
    /// No-op by default: `Local` modules never need it. A `WholeImage` module
    /// implements it and treats an unset result in `process` as "statistics
    /// unavailable" (like upstream's NULL-histogram path).
    ///
    /// # Errors
    ///
    /// [`PipeError`] when the statistics cannot be prepared; the whole-frame
    /// run fails the node like a `process` failure.
    fn prepare_full_stats(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        image: &ImageInfo,
        state: &PipeState,
    ) -> Result<(), PipeError> {
        let _ = data;
        let _ = input;
        let _ = image;
        let _ = state;
        Ok(())
    }

    /// Typed remarks this commit renders with: substitutions the caller
    /// should know about (demosaic's X-Trans fallback). Empty by default;
    /// the pipeline collects them into its per-node report beside the id.
    fn notices(&self, data: &CommitData) -> Vec<RenderNotice> {
        let _ = data;
        Vec::new()
    }

    /// Renders `rin` of `input` into `rout` of `output`.
    ///
    /// `state` is the chain state as the previous node's processing left it
    /// (upstream's `pipe->dsc` at process time): read upstream facts from it,
    /// publish downstream facts into it. Tiled runs reset
    /// [`PipeState::processed_maximum`](super::PipeState::processed_maximum)
    /// per tile from the node's entry value; every other field carries.
    ///
    /// # Errors
    ///
    /// [`PipeError::RoiMismatch`] for misaligned regions;
    /// [`PipeError::Backend`] when the commit product is foreign.
    fn process(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        output: &mut PlaneMut<'_>,
        rin: Roi,
        rout: Roi,
        state: &mut PipeState,
    ) -> Result<(), PipeError>;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use std::sync::Arc;

    use serde_json::{Map, Value};

    use super::{CommitData, IopModule};
    use crate::{
        ColorSpace, ImageInfo, ModuleDesc, OrderKey, PipeError, PipeKind, PipeState, Plane,
        PlaneMut, Roi, RoiCtx,
    };

    /// Minimal local module: multiplies every pixel by a gain.
    struct Doubler {
        desc: ModuleDesc,
    }

    struct DoublerCommit {
        gain: f32,
    }

    impl IopModule for Doubler {
        fn desc(&self) -> &ModuleDesc {
            &self.desc
        }

        fn commit(
            &self,
            params: &Map<String, Value>,
            _image: &ImageInfo,
            _state: &mut PipeState,
            _kind: PipeKind,
        ) -> Result<CommitData, PipeError> {
            // Test gains are small; the downcast cannot lose them.
            #[expect(clippy::cast_possible_truncation)]
            let gain = crate::get_float(params, "gain").unwrap_or(2.0) as f32;
            Ok(Arc::new(DoublerCommit { gain }))
        }

        fn process(
            &self,
            data: &CommitData,
            input: &Plane<'_>,
            output: &mut PlaneMut<'_>,
            rin: Roi,
            rout: Roi,
            _state: &mut PipeState,
        ) -> Result<(), PipeError> {
            let commit = data
                .downcast_ref::<DoublerCommit>()
                .ok_or_else(|| PipeError::Backend("doubler opened a foreign commit".to_owned()))?;
            if rin.width != rout.width || rin.height != rout.height {
                return Err(PipeError::RoiMismatch(
                    "doubler needs equal shapes".to_owned(),
                ));
            }
            for y in 0..rout.height.max(0).cast_unsigned() {
                let src = input.row(y)?;
                let dst = output.row_mut(y)?;
                for (to, from) in dst.iter_mut().zip(src.iter()) {
                    *to = *from * commit.gain;
                }
            }
            Ok(())
        }
    }

    fn stub_desc(id: &'static str) -> ModuleDesc {
        ModuleDesc::stub(
            id,
            OrderKey {
                priority: 1.0,
                tie: 0,
            },
            OrderKey {
                priority: 1.0,
                tie: 0,
            },
        )
    }

    fn image() -> ImageInfo {
        ImageInfo::new(4, 2, ColorSpace::Rgb)
    }

    /// Second local module: fills the output with zeros.
    struct Zeroer {
        desc: ModuleDesc,
    }

    struct ZeroerCommit;

    impl IopModule for Zeroer {
        fn desc(&self) -> &ModuleDesc {
            &self.desc
        }

        fn commit(
            &self,
            _params: &Map<String, Value>,
            _image: &ImageInfo,
            _state: &mut PipeState,
            _kind: PipeKind,
        ) -> Result<CommitData, PipeError> {
            Ok(Arc::new(ZeroerCommit))
        }

        fn process(
            &self,
            data: &CommitData,
            _input: &Plane<'_>,
            output: &mut PlaneMut<'_>,
            _rin: Roi,
            rout: Roi,
            _state: &mut PipeState,
        ) -> Result<(), PipeError> {
            if data.downcast_ref::<ZeroerCommit>().is_none() {
                return Err(PipeError::Backend(
                    "zeroer opened a foreign commit".to_owned(),
                ));
            }
            for y in 0..rout.height.max(0).cast_unsigned() {
                output.row_mut(y)?.fill(0.0);
            }
            Ok(())
        }
    }

    #[test]
    fn two_different_modules_share_one_dyn_table() {
        // Object safety proof: two local modules of different types, one
        // Vec, dispatched through `dyn`. (The testkit identity joins the
        // same table shape in the pipeline tests; a dev-dependency here
        // would cycle the crates and split the trait type.)
        let doubler = Doubler {
            desc: stub_desc("test_doubler"),
        };
        let zeroer = Zeroer {
            desc: stub_desc("test_zeroer"),
        };
        let table: Vec<Arc<dyn IopModule>> = vec![Arc::new(doubler), Arc::new(zeroer)];
        assert_eq!(table[0].id(), "test_doubler");
        assert_eq!(table[1].id(), "test_zeroer");

        let params: Map<String, Value> =
            serde_json::from_str(r#"{"gain": {"type": "float", "value": 3.0}}"#).unwrap();
        let mut state = PipeState::from_image(&image());
        let commits: Vec<CommitData> = table
            .iter()
            .map(|module| {
                module
                    .commit(&params, &image(), &mut state, PipeKind::Full)
                    .unwrap()
            })
            .collect();

        let rin = Roi::new(0, 0, 4, 2, 1.0);
        let ctx = RoiCtx::new(rin, rin);
        for (module, data) in table.iter().zip(&commits) {
            // Default roi pair and tiling: identity and dt's default factor.
            assert_eq!(module.roi_out(data, rin), rin);
            assert_eq!(module.roi_in(data, rin, ctx), rin);
            assert_eq!(module.tiling(data, &rin, &rin).factor, 2.0);
        }

        // Each module processes through the same `dyn` call shape.
        let backing = vec![1.0f32; 4 * 2 * 4];
        let input = Plane::from_slice(&backing, 4, 2, 16).unwrap();
        let mut out_a = vec![0.0f32; 4 * 2 * 4];
        {
            let mut plane_a = PlaneMut::from_slice(&mut out_a, 4, 2, 16).unwrap();
            table[0]
                .process(&commits[0], &input, &mut plane_a, rin, rin, &mut state)
                .unwrap();
        }
        assert!(out_a.iter().all(|v| v.to_bits() == 3.0f32.to_bits()));

        let mut out_b = vec![9.0f32; 4 * 2 * 4];
        {
            let mut plane_b = PlaneMut::from_slice(&mut out_b, 4, 2, 16).unwrap();
            table[1]
                .process(&commits[1], &input, &mut plane_b, rin, rin, &mut state)
                .unwrap();
        }
        assert!(out_b.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn foreign_commit_is_a_backend_error() {
        let doubler = Doubler {
            desc: stub_desc("test_doubler"),
        };
        let foreign: CommitData = Arc::new(7u32);
        let backing = vec![1.0f32; 4];
        let input = Plane::from_slice(&backing, 1, 1, 4).unwrap();
        let mut out = vec![0.0f32; 4];
        let mut plane = PlaneMut::from_slice(&mut out, 1, 1, 4).unwrap();
        let roi = Roi::new(0, 0, 1, 1, 1.0);
        let mut state = PipeState::from_image(&image());
        let err = doubler
            .process(&foreign, &input, &mut plane, roi, roi, &mut state)
            .unwrap_err();
        assert!(matches!(err, PipeError::Backend(_)));
    }

    #[test]
    fn undescribed_module_defaults_to_rgb_pair_and_no_flags() {
        let doubler = Doubler {
            desc: stub_desc("test_doubler"),
        };
        assert_eq!(doubler.colorspaces(), (ColorSpace::Rgb, ColorSpace::Rgb));
        assert_eq!(doubler.flags(), crate::ModuleFlags::empty());
    }
    #[test]
    fn default_output_format_is_identity() {
        let doubler = Doubler {
            desc: stub_desc("test_doubler"),
        };
        assert_eq!(
            doubler.output_format(crate::PixelFormat::RgbaF32Premul),
            crate::PixelFormat::RgbaF32Premul
        );
        assert_eq!(
            doubler.output_format(crate::PixelFormat::MonoF32),
            crate::PixelFormat::MonoF32
        );
    }

    /// Fake with per-image defaults: tags RAW captures, follows the flag.
    struct PerImage {
        desc: ModuleDesc,
    }

    impl IopModule for PerImage {
        fn desc(&self) -> &ModuleDesc {
            &self.desc
        }

        fn image_defaults(
            &self,
            image: &ImageInfo,
            first_instance: bool,
            kind: PipeKind,
        ) -> crate::ImageDefaults {
            let _ = kind;
            let mut params = Map::new();
            params.insert(
                "tag".to_owned(),
                serde_json::json!({"type": "int", "value": i32::from(image.is_raw())}),
            );
            crate::ImageDefaults {
                params,
                enabled: first_instance,
            }
        }

        fn commit(
            &self,
            _params: &Map<String, Value>,
            _image: &ImageInfo,
            _state: &mut PipeState,
            _kind: PipeKind,
        ) -> Result<CommitData, PipeError> {
            Ok(Arc::new(ZeroerCommit))
        }

        fn process(
            &self,
            _data: &CommitData,
            _input: &Plane<'_>,
            _output: &mut PlaneMut<'_>,
            _rin: Roi,
            _rout: Roi,
            _state: &mut PipeState,
        ) -> Result<(), PipeError> {
            Ok(())
        }
    }

    fn raw_image() -> ImageInfo {
        use crate::{CfaColor, CfaPattern, RawFacts};
        ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(RawFacts {
            black: [0; 4],
            white: 16383,
            wb: [1.0; 4],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa: CfaPattern::Bayer([
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ]),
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
    fn default_image_defaults_say_nothing() {
        let doubler = Doubler {
            desc: stub_desc("test_doubler"),
        };
        for (facts, first) in [
            (image(), true),
            (image(), false),
            (raw_image(), true),
            (raw_image(), false),
        ] {
            let defaults = doubler.image_defaults(&facts, first, PipeKind::Full);
            assert!(defaults.params.is_empty());
            assert!(!defaults.enabled);
        }
    }

    #[test]
    fn hook_reports_per_image_defaults() {
        let module = PerImage {
            desc: stub_desc("test_per_image"),
        };
        let raw_first = module.image_defaults(&raw_image(), true, PipeKind::Full);
        assert_eq!(crate::get_int(&raw_first.params, "tag").unwrap(), 1);
        assert!(raw_first.enabled);
        let rgb_later = module.image_defaults(&image(), false, PipeKind::Full);
        assert_eq!(crate::get_int(&rgb_later.params, "tag").unwrap(), 0);
        assert!(!rgb_later.enabled);
        // Same image twice reads the same defaults (pure function).
        let again = module.image_defaults(&raw_image(), true, PipeKind::Full);
        assert_eq!(again.params, raw_first.params);
    }
}
