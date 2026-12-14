#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Re-extracts verbatim upstream fragments into ../upstream/ (default), or
# verifies the committed copies byte-for-byte (--check).
#
# Usage: tools/extract.sh <module> [--check]
#        tools/extract.sh --pins        (list pin versions + fragment counts)
#        tools/extract.sh --pincheck    (assert non-waiting dt pins == NEW_PIN)
#
# The darktable reference clone arrives via LIGHTAMER_DT_REF (read-only; the
# script never writes there). rawspeed comes from the workspace submodule
# external/rawspeed. Either missing -> SKIP (exit 0), never a failure: the
# committed copies are the build input, extraction is only provenance.
set -eu

mod="${1:?usage: extract.sh (<module> [--check] | --pins | --pincheck)}"
mode="${2:-}"
here="$(cd "$(dirname "$0")" && pwd)"
crate_dir="$(cd "$here/.." && pwd)"
ws_root="$(cd "$crate_dir/../.." && pwd)"
tmp=
trap 'rm -rf "$tmp"' EXIT

# Manifest: repo|rev|path|blob|ranges|dest[|pending=<wave>]
# repo dt = $LIGHTAMER_DT_REF, rs = workspace external/rawspeed.
# Each line carries its own rev (a tag or a commit: git rev-parse takes
# either). Lines not yet re-pinned carry pending=<wave> naming the wave that
# moves them; --pincheck asserts every other dt line is at NEW_PIN.
# Re-pin rule (see README): a fragment moves only when its bytes are
# identical at both pins, or every module consuming it moves in the same wave.
# UP3-2 (932be3daa) leaves five flip fragments on the old pin until UP3-3
# re-transcribes them: --pincheck admits exactly those (`pending=UP3-3`),
# counts them, and asserts every other dt line is at NEW_PIN.
NEW_PIN=932be3daa
manifest_for() {
  case "$1" in
    rawprepare)
      cat <<'EOF'
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|40-55,57-64,66-87|rawprepare_types.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|200-206|rawprepare_crop.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|258-291|rawprepare_roi.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|306-325|rawprepare_cfa.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|327-492|rawprepare_process.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|650-661|rawprepare_normalized.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|663-703|rawprepare_rawcrops.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|705-795|rawprepare_gainmaps.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|797-907|rawprepare_commit.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|909-918|rawprepare_pipe.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|920-944|rawprepare_defaults.inc
dt|932be3daa|src/common/image.c|c5f19866ed56de767b6d540bba7c7aae1b668d24|178-181,188-192,267-270|image_predicates.inc
dt|932be3daa|src/imageio/imageio_rawspeed.cc|178eb830190f128cd577d635b3bcc8fa21495a48|144-152|rawspeed_crop.inc
dt|932be3daa|src/common/dng_opcode.h|48019419db7fdda3a59610c2d308ceacdcebefac|27-45|dng_gainmap_struct.inc
rs|0247e2382cabbb3bb3f74b482e208e027a6c41b8|src/librawspeed/metadata/ColorFilterArray.cpp|f349c81a96650bb187ecc4bdd2e0e30034fcff8d|143-170|shift_dcraw.inc
EOF
      ;;
    hotpixels)
      cat <<'EOF'
dt|932be3daa|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|36-42,44-51,53-62|hotpixels_types.inc
dt|932be3daa|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|111-164|hotpixels_bayer.inc
dt|932be3daa|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|167-222|hotpixels_mono.inc
dt|932be3daa|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|225-331|hotpixels_xtrans.inc
dt|932be3daa|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|333-364|hotpixels_process.inc
dt|932be3daa|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|464-472|hotpixels_defaults.inc
dt|932be3daa|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|474-491|hotpixels_commit.inc
dt|932be3daa|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|493-502|hotpixels_pipe.inc
dt|932be3daa|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|203-215|hotpixels_fcn.inc
dt|932be3daa|src/develop/pixelpipe_hb.c|3a60dc621cb28f7df72a923d9a9cbe2ea70f3907|1682-1697|piece_cfa.inc
dt|932be3daa|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|369-380|pipe_predicates.inc
dt|932be3daa|src/develop/pixelpipe.h|104e17760cb9232b1c5056581da0a2a850f2bb9d|41-60|pipe_type_enum.inc
EOF
      ;;
    temperature)
      cat <<'EOF'
dt|932be3daa|src/iop/temperature.c|c5df57e481da985446194e421f815024ed2e868c|47-62|temperature_defs.inc
dt|932be3daa|src/iop/temperature.c|c5df57e481da985446194e421f815024ed2e868c|66-74,76-98,100-103|temperature_types.inc
dt|932be3daa|src/iop/temperature.c|c5df57e481da985446194e421f815024ed2e868c|215-229|temperature_array.inc
dt|932be3daa|src/iop/temperature.c|c5df57e481da985446194e421f815024ed2e868c|231-266|temperature_ignore.inc
dt|932be3daa|src/iop/temperature.c|c5df57e481da985446194e421f815024ed2e868c|311-433|temperature_spectrum.inc
dt|932be3daa|src/iop/temperature.c|c5df57e481da985446194e421f815024ed2e868c|436-532|temperature_convert.inc
dt|932be3daa|src/iop/temperature.c|c5df57e481da985446194e421f815024ed2e868c|534-728|temperature_process.inc
dt|932be3daa|src/iop/temperature.c|c5df57e481da985446194e421f815024ed2e868c|776-817|temperature_commit.inc
dt|932be3daa|src/iop/temperature.c|c5df57e481da985446194e421f815024ed2e868c|819-832|temperature_pipe.inc
dt|932be3daa|src/iop/temperature.c|c5df57e481da985446194e421f815024ed2e868c|1484-1613|temperature_coeffs.inc
dt|932be3daa|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|162-165,203-215|temperature_fcn.inc
dt|932be3daa|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|57-57,67-67,89-109|temperature_simd.inc
dt|932be3daa|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|226-254|temperature_colormatrix.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|128-131|temperature_isnormal.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|141-146|temperature_feqf.inc
dt|932be3daa|src/common/colorspaces.h|fe8c98fab8c1e850af19230c07aca9cc69e5c5e6|43-46|temperature_d65.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|26-111|colorspaces_apply.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|344-375|colorspaces_prophoto.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|488-515|colorspaces_labprofile.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|150-174|colorspaces_xy.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|518-660|colorspaces_hsv.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|2637-2782|temperature_matrices.inc
dt|932be3daa|src/common/image.c|c5f19866ed56de767b6d540bba7c7aae1b668d24|261-265|temperature_matrix_pred.inc
dt|932be3daa|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|389-392|temperature_preview_pred.inc
dt|932be3daa|src/develop/develop.c|c25934e8c9b66874ee38807c32b10e9ef676e626|4494-4500|temperature_equal_chroma.inc
dt|932be3daa|src/develop/develop.c|c25934e8c9b66874ee38807c32b10e9ef676e626|4543-4552|temperature_wb_neutral.inc
dt|932be3daa|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|32-39|temperature_wb_struct.inc
dt|932be3daa|src/external/cie_colorimetric_tables.c|051340d06de32e69f2609496dc42cef33f51675d|1-230|temperature_cie_tables.inc
EOF
      ;;
    highlights)
      cat <<'EOF'
dt|932be3daa|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|56-56|highlights_magics.inc
dt|932be3daa|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|58-103,105-117,119-139|highlights_types.inc
dt|932be3daa|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|371-417|highlights_roi.inc
dt|932be3daa|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|751-802|highlights_clip.inc
dt|932be3daa|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|859-1049|highlights_process.inc
dt|932be3daa|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|1051-1099|highlights_commit.inc
dt|932be3daa|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|1182-1191|highlights_pipe.inc
dt|932be3daa|src/iop/hlreconstruct/lch.c|c48534785541bc320a22241f1f190595bbddc21f|1-270|highlights_lch.inc
dt|932be3daa|src/iop/hlreconstruct/opposed.c|3593faccc05a756d1d275f991919860b7d260201|1-822|highlights_opposed.inc
dt|932be3daa|src/iop/hlreconstruct/inpaint.c|a3ec401bbd6d100209e18e516c10d016a0e3c38b|1-287|highlights_inpaint.inc
dt|932be3daa|src/iop/hlreconstruct/segbased.c|907a527d98ecc313dac8339124ac8fc3dc6a8bc5|196-232|highlights_refavg.inc
dt|932be3daa|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|162-180,203-215,218-225|highlights_fcn.inc
dt|932be3daa|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|43-51,56-57,65-67,89-109,261-269|highlights_simd.inc
dt|932be3daa|src/common/darktable.h|b77cc71b9e1e1e9ef46f4eb8914c21b5139830e4|621-686|highlights_alloc.inc
dt|932be3daa|src/common/darktable.h|b77cc71b9e1e1e9ef46f4eb8914c21b5139830e4|846-847,849-859|highlights_hash.inc
dt|932be3daa|src/common/imagebuf.c|0791c030cb15feaf78c203a8d562aea8cedb2255|143-242|highlights_copy.inc
dt|932be3daa|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|365-368|highlights_fast_pred.inc
dt|932be3daa|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|46-48|highlights_ds.inc
dt|932be3daa|src/iop/hlreconstruct/laplacian.c|0b104a59610a7204d565fdc703ca0854731e5311|1-691|highlights_laplacian.inc
dt|932be3daa|src/common/bspline.h|23edcc2fcc20f2d5c36539bb3a05458574e95e78|28-52,69-139,178-220|highlights_bspline.inc
dt|932be3daa|src/common/dwt.h|67704f3664dffe88ffa47a73da957ececb94c908|78-98|highlights_dwt.inc
dt|932be3daa|src/common/fast_guided_filter.h|dfc7a0a8c95fb2c94edd1437caa2dca83b5c750a|91-150|highlights_bilinear.inc
dt|932be3daa|src/develop/noise_generator.h|b3451f1a45ead25b75d193ea3a45b4f4c1913bb5|22-27,30-66,135-267|highlights_noise.inc
dt|932be3daa|src/common/box_filters.h|8df4d1166318b2aa5131de3351c0eef595a75abb|1-57|highlights_boxfilters.inc
dt|932be3daa|src/common/box_filters.cc|eb0864d927c97f1f76ae57cabf30426650dd3761|19-20,28-38,43-127,179-382|highlights_boxmean_tpl.inc
dt|932be3daa|src/common/box_filters.cc|eb0864d927c97f1f76ae57cabf30426650dd3761|598-627|highlights_boxmean.inc
dt|932be3daa|src/common/imagebuf.c|0791c030cb15feaf78c203a8d562aea8cedb2255|28-140|highlights_imgbuf.inc
dt|932be3daa|src/common/darktable.h|b77cc71b9e1e1e9ef46f4eb8914c21b5139830e4|819-826,837-844,868-877,887-891,907-908|highlights_thread.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|350-358|highlights_math.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|154-161|mixf.inc
dt|932be3daa|src/iop/hlreconstruct/segmentation.c|770a736dc329f1b8d056f31b192e2bf81e307aa5|1-665|highlights_segmentation.inc
dt|932be3daa|src/iop/hlreconstruct/segbased.c|907a527d98ecc313dac8339124ac8fc3dc6a8bc5|62-194|highlights_segcand.inc
dt|932be3daa|src/iop/hlreconstruct/segbased.c|907a527d98ecc313dac8339124ac8fc3dc6a8bc5|234-776|highlights_segbased.inc
dt|932be3daa|src/common/distance_transform.h|bda4b16ad7cb9c340b463735b7c64bc94b36037e|1-38|highlights_distance_h.inc
dt|932be3daa|src/common/distance_transform.c|07eed9e1b820a02615a21d50759f1959750750fe|59-155|highlights_distance.inc
dt|932be3daa|src/common/gaussian.c|04a6e8ab50bdd09e3df943f93536bd129ebf95c6|90-125,550-622,625-704,706-785,787-811|highlights_gauss.inc
dt|932be3daa|src/develop/noise_generator.h|b3451f1a45ead25b75d193ea3a45b4f4c1913bb5|95-108|highlights_poisson.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|94-94,141-146,149-152,443-449,451-464|highlights_segmath.inc
dt|932be3daa|src/common/imagebuf.c|0791c030cb15feaf78c203a8d562aea8cedb2255|273-313|highlights_fill.inc
dt|932be3daa|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|41-55|highlights_wb_correction.inc
dt|932be3daa|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|98-108|highlights_wb_late.inc
EOF
      ;;
    demosaic)
      cat <<'EOF'
dt|932be3daa|src/iop/demosaic.c|26ac1aba63cfa80f1ea46c9d85dbae07137de55c|53-54,56-78,117-174,176-201,285-301|demosaic_types.inc
dt|932be3daa|src/iop/demosaic.c|26ac1aba63cfa80f1ea46c9d85dbae07137de55c|80-115|demosaic_methodstr.inc
dt|932be3daa|src/iop/demosaic.c|26ac1aba63cfa80f1ea46c9d85dbae07137de55c|303-326|demosaic_fullscale.inc
dt|932be3daa|src/iop/demosaic.c|26ac1aba63cfa80f1ea46c9d85dbae07137de55c|606-628|demosaic_roi.inc
dt|932be3daa|src/iop/demosaic.c|26ac1aba63cfa80f1ea46c9d85dbae07137de55c|630-756|demosaic_tiling.inc
dt|932be3daa|src/iop/demosaic.c|26ac1aba63cfa80f1ea46c9d85dbae07137de55c|762-787|demosaic_gainmap.inc
dt|932be3daa|src/iop/demosaic.c|26ac1aba63cfa80f1ea46c9d85dbae07137de55c|810-1132|demosaic_process.inc
dt|932be3daa|src/iop/demosaic.c|26ac1aba63cfa80f1ea46c9d85dbae07137de55c|1723-1816|demosaic_commit.inc
dt|932be3daa|src/iop/demosaic.c|26ac1aba63cfa80f1ea46c9d85dbae07137de55c|1818-1827|demosaic_pipe.inc
dt|932be3daa|src/iop/demosaic.c|26ac1aba63cfa80f1ea46c9d85dbae07137de55c|1829-1860|demosaic_defaults.inc
dt|932be3daa|src/iop/demosaicing/basics.c|7154e8a94e3ad099c74548cb4255c0eb58f1d610|19-24,26-147,149-234|demosaic_basics.inc
dt|932be3daa|src/iop/demosaicing/passthrough.c|b2ac3e83b08941411ed11ee8615680daf3ecfe39|20-59|demosaic_passthrough.inc
dt|932be3daa|src/iop/demosaicing/ppg.c|466be37678822750b65445b117ede39f7b63ad51|20-225|demosaic_ppg.inc
dt|932be3daa|src/iop/demosaicing/rcd.c|fea2566a25abf60bbd6380192af56935f45c2869|47-396|demosaic_rcd.inc
dt|932be3daa|src/iop/demosaicing/capture.c|57b4d74a5881eee3b0289b7d491028c31e650106|44-72|demosaic_variance.inc
dt|932be3daa|src/common/image.c|c5f19866ed56de767b6d540bba7c7aae1b668d24|183-186|demosaic_monopred.inc
dt|932be3daa|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|162-180,203-226|demosaic_fcn.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|141-146,148-152,154-161|demosaic_math.inc
dt|932be3daa|src/common/darktable.h|b77cc71b9e1e1e9ef46f4eb8914c21b5139830e4|301-303|demosaic_rcddefs.inc
dt|932be3daa|src/common/darktable.h|b77cc71b9e1e1e9ef46f4eb8914c21b5139830e4|652-656,662-667|demosaic_alloc.inc
dt|932be3daa|src/common/imagebuf.h|85c95405bbe51d5547431e6c8428ff7fe403eb59|26-32|demosaic_imagealloc.inc
dt|932be3daa|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|43-51,57-57,65-67,89-109,261-270|demosaic_simd.inc
dt|932be3daa|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|409-412|demosaic_pipepred.inc
EOF
      ;;
    colorout)
      cat <<'EOF'
dt|932be3daa|src/iop/colorout.c|043546beff8535dbbbfb2128fbaf86703cb383f0|44-45|colorout_defs.inc
dt|932be3daa|src/iop/colorout.c|043546beff8535dbbbfb2128fbaf86703cb383f0|51-81|colorout_data.inc
dt|932be3daa|src/iop/colorout.c|043546beff8535dbbbfb2128fbaf86703cb383f0|89-94|colorout_types.inc
dt|932be3daa|src/iop/colorout.c|043546beff8535dbbbfb2128fbaf86703cb383f0|119-159|colorout_desc.inc
dt|932be3daa|src/iop/colorout.c|043546beff8535dbbbfb2128fbaf86703cb383f0|307-331|colorout_lerp.inc
dt|932be3daa|src/iop/colorout.c|043546beff8535dbbbfb2128fbaf86703cb383f0|457-595|colorout_process.inc
dt|932be3daa|src/iop/colorout.c|043546beff8535dbbbfb2128fbaf86703cb383f0|598-768|colorout_tooutput.inc
dt|932be3daa|src/iop/colorout.c|043546beff8535dbbbfb2128fbaf86703cb383f0|807-927|colorout_build.inc
dt|932be3daa|src/iop/colorout.c|043546beff8535dbbbfb2128fbaf86703cb383f0|1306-1320|colorout_unbounded.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|54-85|iopprofile_hdr.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|114-141|colorspaces_lablinear.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|87-168|iopprofile_lcms2rgb.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|263-297|iopprofile_lcms2.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|345-379|iopprofile_matrix.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|403-429|iopprofile_matrixdispatch.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|1147-1227|iopprofile_transform.inc
dt|932be3daa|src/develop/imageop.c|b01329ce78678e0a1bd8059b96d1c6b6cb6856ad|4560-4565|iop_instance_id.inc
dt|932be3daa|src/develop/imageop.c|b01329ce78678e0a1bd8059b96d1c6b6cb6856ad|4633-4653|iop_colorspace_name.inc
EOF
      ;;
    gamma)
      cat <<'EOF'
dt|932be3daa|src/iop/gamma.c|18f7bb234d06b5187fb2a6a5f6525c9004a96cbe|35-38|gamma_types.inc
dt|932be3daa|src/iop/gamma.c|18f7bb234d06b5187fb2a6a5f6525c9004a96cbe|45-63|gamma_desc.inc
dt|932be3daa|src/iop/gamma.c|18f7bb234d06b5187fb2a6a5f6525c9004a96cbe|262-274|gamma_copy.inc
EOF
      ;;
    colorin)
      cat <<'EOF'
dt|932be3daa|src/iop/colorin.c|0f25a99dd0a92d7d398e268a2b9c719db23c36ce|63-69,75-82,84-95|colorin_types.inc
dt|932be3daa|src/iop/colorin.c|0f25a99dd0a92d7d398e268a2b9c719db23c36ce|112-142|colorin_data.inc
dt|932be3daa|src/iop/colorin.c|0f25a99dd0a92d7d398e268a2b9c719db23c36ce|160-217|colorin_desc.inc
dt|932be3daa|src/iop/colorin.c|0f25a99dd0a92d7d398e268a2b9c719db23c36ce|220-325|colorin_hsm.inc
dt|932be3daa|src/iop/colorin.c|0f25a99dd0a92d7d398e268a2b9c719db23c36ce|327-367|colorin_commit_hsm.inc
dt|932be3daa|src/iop/colorin.c|0f25a99dd0a92d7d398e268a2b9c719db23c36ce|796-843|colorin_tonecurve.inc
dt|932be3daa|src/iop/colorin.c|0f25a99dd0a92d7d398e268a2b9c719db23c36ce|1064-2043|colorin_process.inc
dt|932be3daa|src/iop/colorin.c|0f25a99dd0a92d7d398e268a2b9c719db23c36ce|2045-2088|colorin_pipe.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|154-161|mixf.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|31-42|sum3f.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|48-97|colorspaces_const.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|99-251|colorspaces_matrix.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|252-333|colorspaces_create.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|334-383|colorspaces_hdr.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|384-482|colorspaces_stdprofiles.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|483-634|colorspaces_dtprofiles.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|635-784|colorspaces_xyzlin.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|947-998|colorspaces_xyzmatrix.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|999-1101|colorspaces_profiles_io.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|2454-2488|colorspaces_equal.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|2603-2635|colorspaces_registry.inc
dt|932be3daa|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|2852-2927|colorspaces_primaries.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|38-53|iopprofile_statics.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|311-344|iopprofile_unbounded.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|432-578|iopprofile_init.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|579-683|iopprofile_list.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|728-754|iopprofile_workpipe.inc
dt|932be3daa|src/common/iop_profile.h|8e4824d89416994cbc974d5ae7b68e312aa9967e|334-431|iopprofile_inline.inc
dt|932be3daa|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|113-224|padded_matrix.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|516-538,734-794|vector_ops.inc
dt|932be3daa|src/common/matrices.c|ce0f0450dd0e448227c090723b1065daaba64437|22-88|mat3inverse.inc
dt|932be3daa|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|100-145|estimate_exp.inc
dt|932be3daa|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|162-180|processed_max.inc
dt|932be3daa|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|41-56|wb_correction.inc
dt|932be3daa|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|98-108|wb_late.inc
dt|932be3daa|src/develop/pixelpipe.h|104e17760cb9232b1c5056581da0a2a850f2bb9d|41-60|pipe_type_enum.inc
dt|932be3daa|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|389-408|pipe_final_pred.inc
dt|932be3daa|src/common/colorspaces.h|fe8c98fab8c1e850af19230c07aca9cc69e5c5e6|43-46|temperature_d65.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|26-111|colorspaces_apply.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|344-375|colorspaces_prophoto.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|488-515|colorspaces_labprofile.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|150-174|colorspaces_xy.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|518-660|colorspaces_hsv.inc
dt|932be3daa|src/common/darktable.h|b77cc71b9e1e1e9ef46f4eb8914c21b5139830e4|923-927|copy_pixel.inc
dt|932be3daa|src/common/utility.c|68829bcec4f685435fb0db1a35e7c1788b8cc6be|365-376|strlcpy_fixed.inc
EOF
      ;;
    interpolation)
      cat <<'EOF'
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|30-46|interpolation_border.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|47-64|interpolation_show.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|66-151|interpolation_clip.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|153-376|interpolation_maketaps.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|378-408|interpolation_table.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|410-482|interpolation_kernels.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|484-500|interpolation_mirror.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|502-574|interpolation_compute_sample.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|576-680|interpolation_pixel4c.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|682-751|interpolation_new.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|753-976|interpolation_plan.inc
dt|932be3daa|src/common/interpolation.c|226be3cbfa17b3b3e0e53cf6c895d63574545fee|978-1220|interpolation_resample.inc
dt|932be3daa|src/common/interpolation.h|ec8561a4d9033f2e3312363036be9375f5968003|26-55|interpolation_types.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|797-828|vector_sin.inc
dt|932be3daa|src/common/darktable.h|b77cc71b9e1e1e9ef46f4eb8914c21b5139830e4|652-656|alloc_align_float.inc
EOF
      ;;
    finalscale)
      cat <<'EOF'
dt|932be3daa|src/iop/finalscale.c|4c7df7195f1e4531dbb827123a9d07e5030202d6|28-33|finalscale_types.inc
dt|932be3daa|src/iop/finalscale.c|4c7df7195f1e4531dbb827123a9d07e5030202d6|59-63|finalscale_gui.inc
dt|932be3daa|src/iop/finalscale.c|4c7df7195f1e4531dbb827123a9d07e5030202d6|65-73|finalscale_factor.inc
dt|932be3daa|src/iop/finalscale.c|4c7df7195f1e4531dbb827123a9d07e5030202d6|96-157|finalscale_roi.inc
dt|932be3daa|src/iop/finalscale.c|4c7df7195f1e4531dbb827123a9d07e5030202d6|210-229|finalscale_process.inc
dt|932be3daa|src/iop/finalscale.c|4c7df7195f1e4531dbb827123a9d07e5030202d6|231-239|finalscale_commit.inc
dt|932be3daa|src/iop/finalscale.c|4c7df7195f1e4531dbb827123a9d07e5030202d6|241-254|finalscale_pipe.inc
dt|932be3daa|src/develop/imageop_math.c|11438b70beb0f210c77e238e9a9ac483b65d97a8|148-204|clip_zoom.inc
dt|932be3daa|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|381-388|pipe_canvas_pred.inc
EOF
      ;;
    dither)
      cat <<'EOF'
dt|932be3daa|src/iop/dither.c|ba3675d5faa6c2773f9f4005bab87c635bfb95d2|45-65,67-67,69-79,90-99|dither_types.inc
dt|932be3daa|src/iop/dither.c|ba3675d5faa6c2773f9f4005bab87c635bfb95d2|188-265|dither_quant.inc
dt|932be3daa|src/iop/dither.c|ba3675d5faa6c2773f9f4005bab87c635bfb95d2|267-299|dither_poster_levels.inc
dt|932be3daa|src/iop/dither.c|ba3675d5faa6c2773f9f4005bab87c635bfb95d2|301-396|dither_parameters.inc
dt|932be3daa|src/iop/dither.c|ba3675d5faa6c2773f9f4005bab87c635bfb95d2|398-577|dither_fs.inc
dt|932be3daa|src/iop/dither.c|ba3675d5faa6c2773f9f4005bab87c635bfb95d2|579-615|dither_random.inc
dt|932be3daa|src/iop/dither.c|ba3675d5faa6c2773f9f4005bab87c635bfb95d2|617-650|dither_posterize.inc
dt|932be3daa|src/iop/dither.c|ba3675d5faa6c2773f9f4005bab87c635bfb95d2|653-676|dither_process.inc
dt|932be3daa|src/iop/dither.c|ba3675d5faa6c2773f9f4005bab87c635bfb95d2|729-744|dither_commit.inc
dt|932be3daa|src/iop/dither.c|ba3675d5faa6c2773f9f4005bab87c635bfb95d2|746-755|dither_pipe.inc
dt|932be3daa|src/common/tea.h|6823f5b88a0a055ef6eae4e76ff219e47687b1e6|49-77|tea.inc
dt|932be3daa|src/imageio/imageio_common.h|55f7df6f6c07c13b77dbab69bf2209881c94957c|43-58|imageio_levels.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|113-116,424-432|dither_math.inc
EOF
      ;;
    overexposed)
      cat <<'EOF'
dt|932be3daa|src/iop/overexposed.c|8d6b6bcefc2098a29dec52469c9b4bfbb6b89305|35-75|overexposed_colors.inc
dt|932be3daa|src/iop/overexposed.c|8d6b6bcefc2098a29dec52469c9b4bfbb6b89305|81-96|overexposed_desc.inc
dt|932be3daa|src/iop/overexposed.c|8d6b6bcefc2098a29dec52469c9b4bfbb6b89305|115-307|overexposed_process.inc
dt|932be3daa|src/iop/overexposed.c|8d6b6bcefc2098a29dec52469c9b4bfbb6b89305|382-393|overexposed_tiling.inc
dt|932be3daa|src/iop/overexposed.c|8d6b6bcefc2098a29dec52469c9b4bfbb6b89305|413-417|overexposed_commit.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|381-401|iopprofile_matrixrgb.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|968-991|iopprofile_current.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|936-950|iopprofile_pipeget.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|170-261,299-308|iopprofile_rgb2rgb.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|856-887|iopprofile_outpipe.inc
dt|932be3daa|src/common/iop_profile.c|d869afe16603e1835093d933acec92bc32609dcb|1229-1321|iopprofile_rgb.inc
dt|932be3daa|src/develop/develop.h|42fb9b3a414273c886054a11b92bcae12c4bdffb|51-56,92-98|overexposed_devtypes.inc
dt|932be3daa|src/common/colorspaces.h|fe8c98fab8c1e850af19230c07aca9cc69e5c5e6|216-228|colorspaces_encoding.inc
dt|932be3daa|src/common/darktable.h|b77cc71b9e1e1e9ef46f4eb8914c21b5139830e4|637-641|alloc1_align_type.inc
EOF
      ;;
    gaussian)
      cat <<'EOF'
dt|932be3daa|src/common/gaussian.h|5ab7828a88642a3a32340d42a48c156dc17cf0f7|24-29,32-40,42-43,52-56|gaussian_types.inc
dt|932be3daa|src/common/gaussian.c|04a6e8ab50bdd09e3df943f93536bd129ebf95c6|29-88|gaussian_params.inc
dt|932be3daa|src/common/gaussian.c|04a6e8ab50bdd09e3df943f93536bd129ebf95c6|157-196|gaussian_init.inc
dt|932be3daa|src/common/gaussian.c|04a6e8ab50bdd09e3df943f93536bd129ebf95c6|199-351|gaussian_blur.inc
dt|932be3daa|src/common/gaussian.c|04a6e8ab50bdd09e3df943f93536bd129ebf95c6|353-502|gaussian_blur4c.inc
dt|932be3daa|src/common/gaussian.c|04a6e8ab50bdd09e3df943f93536bd129ebf95c6|541-548|gaussian_free.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|94-94|gaussian_clampf.inc
EOF
      ;;
    cacorrect)
      cat <<'EOF'
dt|932be3daa|src/iop/cacorrect.c|c46c89183920735d04ef4a846e5cd5282e1f136f|40-47,49-53,61-65|cacorrect_types.inc
dt|932be3daa|src/iop/cacorrect.c|c46c89183920735d04ef4a846e5cd5282e1f136f|170-253|cacorrect_lineq.inc
dt|932be3daa|src/iop/cacorrect.c|c46c89183920735d04ef4a846e5cd5282e1f136f|257-1222|cacorrect_process.inc
dt|932be3daa|src/iop/cacorrect.c|c46c89183920735d04ef4a846e5cd5282e1f136f|1692-1722|cacorrect_roi.inc
dt|932be3daa|src/iop/cacorrect.c|c46c89183920735d04ef4a846e5cd5282e1f136f|1724-1732|cacorrect_defaults.inc
dt|932be3daa|src/iop/cacorrect.c|c46c89183920735d04ef4a846e5cd5282e1f136f|1734-1745|cacorrect_commit.inc
dt|932be3daa|src/iop/cacorrect.c|c46c89183920735d04ef4a846e5cd5282e1f136f|1747-1757|cacorrect_pipe.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|360-393|cacorrect_median9.inc
dt|932be3daa|src/common/imagebuf.c|0791c030cb15feaf78c203a8d562aea8cedb2255|244-271|cacorrect_scaled_copy.inc
dt|932be3daa|src/common/image.c|c5f19866ed56de767b6d540bba7c7aae1b668d24|194-200|cacorrect_bayer_pred.inc
EOF
      ;;
    cacorrectrgb)
      cat <<'EOF'
dt|932be3daa|src/iop/cacorrectrgb.c|c79e952561ce3c4c6b32b49882a26ad434e2221f|133-154|cacorrectrgb_types.inc
dt|932be3daa|src/iop/cacorrectrgb.c|c79e952561ce3c4c6b32b49882a26ad434e2221f|207-261,263-508,510-577,579-635,637-670|cacorrectrgb_fcn.inc
dt|932be3daa|src/iop/cacorrectrgb.c|c79e952561ce3c4c6b32b49882a26ad434e2221f|672-694|cacorrectrgb_process.inc
dt|932be3daa|src/iop/cacorrectrgb.c|c79e952561ce3c4c6b32b49882a26ad434e2221f|696-718|cacorrectrgb_tiling.inc
dt|932be3daa|src/iop/cacorrectrgb.c|c79e952561ce3c4c6b32b49882a26ad434e2221f|889-897,909-909|cacorrectrgb_defaults.inc
EOF
      ;;
    exposure)
      cat <<'EOF'
dt|932be3daa|src/iop/exposure.c|4c8975c63dbde45222bd7869db97e4217cf2e892|44-44,49-53,62-75,101-111|exposure_types.inc
dt|932be3daa|src/iop/exposure.c|4c8975c63dbde45222bd7869db97e4217cf2e892|346-385|exposure_defaults.inc
dt|932be3daa|src/iop/exposure.c|4c8975c63dbde45222bd7869db97e4217cf2e892|387-424|exposure_histprep.inc
dt|932be3daa|src/iop/exposure.c|4c8975c63dbde45222bd7869db97e4217cf2e892|426-475|exposure_ev.inc
dt|932be3daa|src/iop/exposure.c|4c8975c63dbde45222bd7869db97e4217cf2e892|479-518|exposure_setup.inc
dt|932be3daa|src/iop/exposure.c|4c8975c63dbde45222bd7869db97e4217cf2e892|550-575|exposure_process.inc
dt|932be3daa|src/iop/exposure.c|4c8975c63dbde45222bd7869db97e4217cf2e892|578-638|exposure_bias.inc
dt|932be3daa|src/iop/exposure.c|4c8975c63dbde45222bd7869db97e4217cf2e892|651-683|exposure_commit.inc
dt|932be3daa|src/iop/exposure.c|4c8975c63dbde45222bd7869db97e4217cf2e892|685-701|exposure_pipe.inc
dt|932be3daa|src/common/histogram.c|8e8f0d44d1ba42c60fd7c62c5688bdc349f3837c|30-50,54-70,74-160,164-199,204-305|exposure_histogram.inc
dt|932be3daa|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|74-80|exposure_linear.inc
dt|932be3daa|src/develop/pixelpipe.h|104e17760cb9232b1c5056581da0a2a850f2bb9d|100-106,109-119|exposure_hist_types.inc
dt|932be3daa|src/common/histogram.h|7a502efa0c6951f07cc22afaa0b21b842407db42|34-37|exposure_hist_roi.inc
dt|932be3daa|src/common/image.h|93bb2cd5d32c0369bc8a3429340cbf42e0434f1a|137-137|exposure_exif_sentinel.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|69-69|exposure_sqrt2.inc
EOF
      ;;
    lens)
      cat <<'EOF'
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|51-52,67-284|lens_types.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|330-380,405-428|lens_helpers.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|1012-1057|lens_modifier.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|1059-1102|lens_autoscale.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|1104-1394|lens_grid.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|1396-1645|lens_process.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|1836-1849|lens_tiling_lf.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|1851-1890|lens_distort.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|1892-1930|lens_backtransform.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|1933-2013|lens_distort_mask.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|2015-2121|lens_modroi.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|2123-2240|lens_commit_lf.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|2243-2308|lens_vignette.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|2933-2946|lens_commit_vig.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|2961-2972|lens_tiling_vg.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|3348-3355|lens_modroi_vg.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|3358-3404|lens_process_dispatch.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|3507-3601|lens_dispatch.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|3605-3673|lens_commit.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|3675-3697|lens_pipe.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|3785-3814|lens_sanitize.inc
dt|932be3daa|src/iop/lens.cc|451876408baa3a44a110d47f86c7be9850a68aa6|3816-3934|lens_defaults.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|195-218|lens_hypot.inc
dt|932be3daa|src/common/utility.c|68829bcec4f685435fb0db1a35e7c1788b8cc6be|359-363|lens_strlcpy.inc
EOF
      ;;
    tiling)
      cat <<'EOF'
dt|932be3daa|src/develop/tiling.c|f726c4873d2eedf8b306f1048dc246c9364cd86a|36-36|tiling_reserve.inc
dt|932be3daa|src/develop/tiling.c|f726c4873d2eedf8b306f1048dc246c9364cd86a|59-72|tiling_align.inc
dt|932be3daa|src/develop/tiling.c|f726c4873d2eedf8b306f1048dc246c9364cd86a|81-84|tiling_maximum.inc
dt|932be3daa|src/develop/tiling.c|f726c4873d2eedf8b306f1048dc246c9364cd86a|105-504|tiling_nm.inc
dt|932be3daa|src/develop/tiling.c|f726c4873d2eedf8b306f1048dc246c9364cd86a|507-531|tiling_nm_fit.inc
dt|932be3daa|src/develop/tiling.c|f726c4873d2eedf8b306f1048dc246c9364cd86a|538-578|tiling_fit.inc
dt|932be3daa|src/develop/tiling.c|f726c4873d2eedf8b306f1048dc246c9364cd86a|582-833|tiling_ptp.inc
dt|932be3daa|src/develop/tiling.c|f726c4873d2eedf8b306f1048dc246c9364cd86a|839-1170|tiling_roi.inc
dt|932be3daa|src/develop/tiling.c|f726c4873d2eedf8b306f1048dc246c9364cd86a|1179-1193|tiling_dispatch.inc
dt|932be3daa|src/develop/tiling.c|f726c4873d2eedf8b306f1048dc246c9364cd86a|1914-1932|tiling_callback.inc
dt|932be3daa|src/develop/format.c|4e4880eea05363e18074bece0b6b927a338cfa81|22-40|tiling_bpp.inc
EOF
      ;;
    flip)
      cat <<'EOF'
dt|932be3daa|src/iop/flip.c|b1f85be50f5d5e9312f31fce1b47cb321c53cb59|44-49|flip_types.inc
dt|0217b5f1d5|src/iop/flip.c|79518546fd542d5c6775e1fd4eb4629697d9b27a|56-69|flip_corners.inc|pending=UP3-3
dt|0217b5f1d5|src/iop/flip.c|79518546fd542d5c6775e1fd4eb4629697d9b27a|183-212|flip_backtransform.inc|pending=UP3-3
dt|0217b5f1d5|src/iop/flip.c|79518546fd542d5c6775e1fd4eb4629697d9b27a|214-281|flip_distort.inc|pending=UP3-3
dt|932be3daa|src/iop/flip.c|b1f85be50f5d5e9312f31fce1b47cb321c53cb59|384-398|flip_roi_out.inc
dt|0217b5f1d5|src/iop/flip.c|79518546fd542d5c6775e1fd4eb4629697d9b27a|315-350|flip_roi_in.inc|pending=UP3-3
dt|0217b5f1d5|src/iop/flip.c|79518546fd542d5c6775e1fd4eb4629697d9b27a|354-370|flip_process.inc|pending=UP3-3
dt|932be3daa|src/iop/flip.c|b1f85be50f5d5e9312f31fce1b47cb321c53cb59|483-498|flip_commit.inc
dt|932be3daa|src/iop/flip.c|b1f85be50f5d5e9312f31fce1b47cb321c53cb59|500-513|flip_pipe.inc
dt|932be3daa|src/imageio/imageio.c|1cfc959931defb46a8d01229ed5f0011ea786495|881-929|flip_buffers.inc
dt|932be3daa|src/common/image.h|93bb2cd5d32c0369bc8a3429340cbf42e0434f1a|139-155,644-647|flip_orientation.inc
EOF
      ;;
    cropgeom)
      cat <<'EOF'
dt|932be3daa|src/iop/crop.c|b9972ac25d8f407b43ec04b421d7e87bfec4914d|45-45,60-68,111-117|cropgeom_types.inc
dt|932be3daa|src/iop/crop.c|b9972ac25d8f407b43ec04b421d7e87bfec4914d|304-321|cropgeom_reduce.inc
dt|932be3daa|src/iop/crop.c|b9972ac25d8f407b43ec04b421d7e87bfec4914d|454-464|cropgeom_offset.inc
dt|932be3daa|src/iop/crop.c|b9972ac25d8f407b43ec04b421d7e87bfec4914d|466-508|cropgeom_distort.inc
dt|932be3daa|src/iop/crop.c|b9972ac25d8f407b43ec04b421d7e87bfec4914d|520-577|cropgeom_roi_out.inc
dt|932be3daa|src/iop/crop.c|b9972ac25d8f407b43ec04b421d7e87bfec4914d|579-595|cropgeom_roi_in.inc
dt|932be3daa|src/iop/crop.c|b9972ac25d8f407b43ec04b421d7e87bfec4914d|597-605|cropgeom_process.inc
dt|932be3daa|src/iop/crop.c|b9972ac25d8f407b43ec04b421d7e87bfec4914d|620-659|cropgeom_commit.inc
dt|932be3daa|src/iop/crop.c|b9972ac25d8f407b43ec04b421d7e87bfec4914d|716-729|cropgeom_pipe.inc
dt|932be3daa|src/common/image.c|c5f19866ed56de767b6d540bba7c7aae1b668d24|1510-1515|cropgeom_sensor.inc
EOF
      ;;
    ashift)
      cat <<'EOF'
dt|932be3daa|src/iop/ashift.c|9d41ed8142dbfdb78d5944c562c34261681efea8|87-87,94-94,169-173,242-253,272-291,431-444|ashift_types.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|255-268,269-288,834-837|ashift_math.inc
dt|932be3daa|src/iop/ashift.c|9d41ed8142dbfdb78d5944c562c34261681efea8|652-662|ashift_fma.inc
dt|932be3daa|src/iop/ashift.c|9d41ed8142dbfdb78d5944c562c34261681efea8|811-1037|ashift_homography.inc
dt|932be3daa|src/iop/ashift.c|9d41ed8142dbfdb78d5944c562c34261681efea8|1042-1056|ashift_neutral.inc
dt|932be3daa|src/iop/ashift.c|9d41ed8142dbfdb78d5944c562c34261681efea8|1059-1132|ashift_distort.inc
dt|932be3daa|src/iop/ashift.c|9d41ed8142dbfdb78d5944c562c34261681efea8|1199-1342|ashift_roi.inc
dt|932be3daa|src/iop/ashift.c|9d41ed8142dbfdb78d5944c562c34261681efea8|3496-3503,3506-3507,3549-3603|ashift_process.inc
dt|932be3daa|src/iop/ashift.c|9d41ed8142dbfdb78d5944c562c34261681efea8|5617-5655|ashift_commit.inc
dt|932be3daa|src/iop/ashift.c|9d41ed8142dbfdb78d5944c562c34261681efea8|5686-5719|ashift_defaults.inc
dt|932be3daa|src/iop/ashift.c|9d41ed8142dbfdb78d5944c562c34261681efea8|5657-5671|ashift_pipe.inc
EOF
      ;;
    dims)
      cat <<'EOF'
dt|932be3daa|src/develop/pixelpipe_hb.c|3a60dc621cb28f7df72a923d9a9cbe2ea70f3907|4052-4102|dims_get.inc
dt|932be3daa|src/develop/pixelpipe_hb.c|3a60dc621cb28f7df72a923d9a9cbe2ea70f3907|2300-2307|dims_skip.inc
EOF
      ;;
    curves)
      cat <<'EOF'
dt|932be3daa|src/common/curve_tools.h|73d558c6121f45bb29e20df5b69ffe0428226c6d|27-86|curve_tools_header.inc
dt|932be3daa|src/common/curve_tools.c|5882231db56cc0ba493c608cb912988822920ca7|29-44,95-132|curve_tools_solve.inc
dt|932be3daa|src/common/curve_tools.c|5882231db56cc0ba493c608cb912988822920ca7|245-379|curve_tools_cubic.inc
dt|932be3daa|src/common/curve_tools.c|5882231db56cc0ba493c608cb912988822920ca7|393-452|curve_tools_monotone.inc
dt|932be3daa|src/common/curve_tools.c|5882231db56cc0ba493c608cb912988822920ca7|467-499|curve_tools_catmull.inc
dt|932be3daa|src/common/curve_tools.c|5882231db56cc0ba493c608cb912988822920ca7|501-512|curve_tools_dispatch.inc
dt|932be3daa|src/common/curve_tools.c|5882231db56cc0ba493c608cb912988822920ca7|527-561|curve_tools_hermite_val.inc
dt|932be3daa|src/common/curve_tools.c|5882231db56cc0ba493c608cb912988822920ca7|619-656|curve_tools_cubic_val.inc
dt|932be3daa|src/common/curve_tools.c|5882231db56cc0ba493c608cb912988822920ca7|667-743|curve_tools_sample.inc
dt|932be3daa|src/gui/draw.h|b493bade2a5ed19e975eb7bd6bffb07925273af3|41-46|draw_curve_struct.inc
dt|932be3daa|src/gui/draw.h|b493bade2a5ed19e975eb7bd6bffb07925273af3|605-627|draw_curve_life.inc
dt|932be3daa|src/gui/draw.h|b493bade2a5ed19e975eb7bd6bffb07925273af3|629-637,736-744|draw_curve_points.inc
dt|932be3daa|src/gui/draw.h|b493bade2a5ed19e975eb7bd6bffb07925273af3|639-671|draw_curve_calc.inc
dt|932be3daa|src/common/rgb_norms.h|58b25822a3a160c62ea7a3335af79f6d33c19644|23-32,34-73|rgb_norms.inc
dt|932be3daa|src/common/iop_profile.h|8e4824d89416994cbc974d5ae7b68e312aa9967e|433-460|iopprofile_luminance.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|713-716|colorspaces_luminance.inc
dt|932be3daa|src/common/iop_profile.h|8e4824d89416994cbc974d5ae7b68e312aa9967e|590-605|iopprofile_uncompensate.inc
EOF
      ;;
    rgbcurve)
      cat <<'EOF'
dt|932be3daa|src/iop/rgbcurve.c|ab68ace1efdf168c94f472549791debd65322bfc|43-72|rgbcurve_params.inc
dt|932be3daa|src/iop/rgbcurve.c|ab68ace1efdf168c94f472549791debd65322bfc|98-110|rgbcurve_data.inc
dt|932be3daa|src/iop/rgbcurve.c|ab68ace1efdf168c94f472549791debd65322bfc|358-362|rgbcurve_nodes.inc
dt|932be3daa|src/iop/rgbcurve.c|ab68ace1efdf168c94f472549791debd65322bfc|1640-1653|rgbcurve_init.inc
dt|932be3daa|src/iop/rgbcurve.c|ab68ace1efdf168c94f472549791debd65322bfc|1673-1744|rgbcurve_lut.inc
dt|932be3daa|src/iop/rgbcurve.c|ab68ace1efdf168c94f472549791debd65322bfc|1746-1774|rgbcurve_commit.inc
dt|932be3daa|src/iop/rgbcurve.c|ab68ace1efdf168c94f472549791debd65322bfc|1872-1946|rgbcurve_process.inc
dt|932be3daa|src/common/iop_profile.h|8e4824d89416994cbc974d5ae7b68e312aa9967e|576-588|iopprofile_compensate.inc
EOF
      ;;
    rgblevels)
      cat <<'EOF'
dt|932be3daa|src/iop/rgblevels.c|ef3a8a2bb743b01b81a5ff5f3339df822ccf3329|40-59|rgblevels_params.inc
dt|932be3daa|src/iop/rgblevels.c|ef3a8a2bb743b01b81a5ff5f3339df822ccf3329|86-91|rgblevels_data.inc
dt|932be3daa|src/iop/rgblevels.c|ef3a8a2bb743b01b81a5ff5f3339df822ccf3329|181-216|rgblevels_compute.inc
dt|932be3daa|src/iop/rgblevels.c|ef3a8a2bb743b01b81a5ff5f3339df822ccf3329|834-863|rgblevels_commit.inc
dt|932be3daa|src/iop/rgblevels.c|ef3a8a2bb743b01b81a5ff5f3339df822ccf3329|909-923|rgblevels_init.inc
dt|932be3daa|src/iop/rgblevels.c|ef3a8a2bb743b01b81a5ff5f3339df822ccf3329|1239-1369|rgblevels_process.inc
EOF
      ;;
    tonecurve)
      cat <<'EOF'
dt|932be3daa|src/iop/tonecurve.c|66bade6de90e2afc8ede9c21d2757e775d9b4859|73-112|tonecurve_params.inc
dt|932be3daa|src/iop/tonecurve.c|66bade6de90e2afc8ede9c21d2757e775d9b4859|137-148|tonecurve_data.inc
dt|932be3daa|src/iop/tonecurve.c|66bade6de90e2afc8ede9c21d2757e775d9b4859|191-303|tonecurve_legacy.inc
dt|932be3daa|src/iop/tonecurve.c|66bade6de90e2afc8ede9c21d2757e775d9b4859|384-506|tonecurve_process.inc
dt|932be3daa|src/iop/tonecurve.c|66bade6de90e2afc8ede9c21d2757e775d9b4859|727-731|tonecurve_nodes.inc
dt|932be3daa|src/iop/tonecurve.c|66bade6de90e2afc8ede9c21d2757e775d9b4859|733-852|tonecurve_commit.inc
dt|932be3daa|src/iop/tonecurve.c|66bade6de90e2afc8ede9c21d2757e775d9b4859|861-887|tonecurve_initpipe.inc
dt|932be3daa|src/iop/tonecurve.c|66bade6de90e2afc8ede9c21d2757e775d9b4859|932-949|tonecurve_init.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|488-503|tonecurve_prophoto.inc
EOF
      ;;
    mask)
      cat <<'EOF'
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|208-231|mask_rawprepare_transform.inc
dt|932be3daa|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|233-256|mask_rawprepare_backtransform.inc
dt|932be3daa|src/develop/masks/circle.c|c3f95eb49a0d8ee92ca50b4efafc9943e76e7a18|1151-1374|mask_circle_roi.inc
dt|932be3daa|src/develop/masks/ellipse.c|b4b99a2e4a7222fffadacb7d596eea96230f5da4|1472-1537|mask_ellipse_fill.inc
dt|932be3daa|src/develop/masks/ellipse.c|b4b99a2e4a7222fffadacb7d596eea96230f5da4|1790-1998|mask_ellipse_roi.inc
dt|932be3daa|src/develop/masks/gradient.c|d33485b51ea07a0c6fb7fd48c29cc8daad4aebad|1069-1078|mask_gradient_lookup.inc
dt|932be3daa|src/develop/masks/gradient.c|d33485b51ea07a0c6fb7fd48c29cc8daad4aebad|1238-1386|mask_gradient_roi.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|171-175,266-274,670-670|mask_path_point.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|551-557,1497-1709|mask_dynbuf.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|559-565,1739-1822|mask_intbuf.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|141-146|mask_feqf.inc
dt|932be3daa|src/common/darktable.h|b77cc71b9e1e1e9ef46f4eb8914c21b5139830e4|933-946,954-958|mask_glist.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|55-91|mask_path_centroid.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|114-134|mask_path_get_xy.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|258-272|mask_path_angle_2d.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|136-255|mask_path_border_get_xy.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|633-654|mask_path_is_clockwise.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|656-714|mask_path_fill_gaps.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|716-821|mask_path_fill_border_gaps.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|823-896|mask_path_recurs.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|899-1123|mask_path_intersection_helpers.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|1126-1132|mask_path_nb_wctrl.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|1134-1432|mask_path_self_intersection.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|1434-1937|mask_path_pts_border.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|4881-4926|mask_path_bounding_box.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|5271-5428|mask_path_crop_roi.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|5430-5462|mask_path_falloff_roi.inc
dt|932be3daa|src/develop/masks/path.c|61f2481b6ab1c5a824344e5355ff936b0c545ca0|5464-5826|mask_path_get_mask_roi.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|86-87|mask_clip.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|128-131|mask_isnormal.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|349-354|mask_sqf.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|443-449|mask_fast_hypot.inc
dt|932be3daa|src/common/math.h|93c0356db6ba3e5d8c044d5dd06a4948fb74f8dc|834-837|mask_deg2rad.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|177-181|mask_gradient_state.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|200-204|mask_ellipse_flags.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|231-237|mask_circle_point.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|240-247|mask_ellipse_point.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|289-297|mask_gradient_point.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|310-319|mask_refinement.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|325-342|mask_group_point.inc
dt|932be3daa|src/develop/masks.h|d85fafce87a5e857b98092209983a5a97e9ac7e6|1845-1851|mask_roundup.inc
dt|932be3daa|src/develop/masks/group.c|7cff2f2cb79222b81f02cc4316e15b612b21b8d7|643-667|mask_group_maximum.inc
dt|932be3daa|src/develop/masks/group.c|7cff2f2cb79222b81f02cc4316e15b612b21b8d7|669-693|mask_group_minimum.inc
dt|932be3daa|src/develop/masks/group.c|7cff2f2cb79222b81f02cc4316e15b612b21b8d7|695-700|mask_group_both_positive.inc
dt|932be3daa|src/develop/masks/group.c|7cff2f2cb79222b81f02cc4316e15b612b21b8d7|702-726|mask_group_difference.inc
dt|932be3daa|src/develop/masks/group.c|7cff2f2cb79222b81f02cc4316e15b612b21b8d7|728-752|mask_group_sum.inc
dt|932be3daa|src/develop/masks/group.c|7cff2f2cb79222b81f02cc4316e15b612b21b8d7|754-785|mask_group_exclusion.inc
dt|932be3daa|src/develop/masks/group.c|7cff2f2cb79222b81f02cc4316e15b612b21b8d7|905-932|mask_group_product.inc
dt|932be3daa|src/develop/masks/group.c|7cff2f2cb79222b81f02cc4316e15b612b21b8d7|935-964|mask_group_screen.inc
dt|932be3daa|src/develop/masks/group.c|7cff2f2cb79222b81f02cc4316e15b612b21b8d7|967-991|mask_group_fold_first.inc
dt|932be3daa|src/common/imagebuf.c|0791c030cb15feaf78c203a8d562aea8cedb2255|399-425|mask_image_invert.inc
dt|932be3daa|src/common/imagebuf.c|0791c030cb15feaf78c203a8d562aea8cedb2255|427-453|mask_image_mul_const.inc
dt|932be3daa|src/develop/blend.c|d241317e8edc632075a122bd602d5a457d32a63c|162-217|blendif_process_parameters.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|60-92|blendif_lab_factor.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|94-105|blendif_lab_l.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|107-118|blendif_lab_a.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|120-131|blendif_lab_b.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|133-150|blendif_lab_lch.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|152-189|blendif_lab_combine_channels.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|191-324|blendif_lab_make_mask.inc
dt|932be3daa|src/common/colorspaces_inline_conversions.h|bb8028c4261e901485fc45c99a5b5e01368eb59b|689-702|blendif_lab_to_lch.inc
dt|932be3daa|src/develop/openmp_maths.h|5db7b3acc5b4e531a663d252c15a4a2b5576499d|83-87|blendif_clamp_simd.inc
dt|932be3daa|src/develop/blend.h|f96a17de1f3e34da782ddb50ab6c82aaff969233|41-48,99-121,886-886|blendif_mask_modes.inc
EOF
      ;;
    blend)
      cat <<'EOF'
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|387-403|blend_rgb_normal_unbounded.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|371-394|blend_lab_normal_unbounded.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|327-341|blend_lab_scale.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|369-384|blend_rgb_normal_bounded.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|405-420|blend_rgb_lighten.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|423-438|blend_rgb_darken.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|441-456|blend_rgb_multiply.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|459-474|blend_rgb_average.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|477-492|blend_rgb_add.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|495-510|blend_rgb_subtract.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|513-528|blend_rgb_difference.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|531-548|blend_rgb_screen.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|551-573|blend_rgb_overlay.inc
dt|932be3daa|src/develop/blends/blendif_rgb_hsl.c|1c534b62091018e17292c892cbf40ae4d0a3b3f4|576-598|blend_rgb_softlight.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|345-368|blend_lab_normal_bounded.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|397-423|blend_lab_lighten.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|426-452|blend_lab_darken.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|455-480|blend_lab_multiply.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|483-506|blend_lab_average.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|509-532|blend_lab_add.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|535-559|blend_lab_subtract.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|593-620|blend_lab_difference2.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|623-656|blend_lab_screen.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|659-696|blend_lab_overlay.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|699-735|blend_lab_softlight.inc
dt|932be3daa|src/develop/blends/blendif_lab.c|72e387ad01208cc56b7fb0b7f89ce8de55f48306|48-52|blendif_lab_clamp.inc
dt|932be3daa|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|261-264|blend_max3f.inc
dt|932be3daa|src/develop/blend.h|f96a17de1f3e34da782ddb50ab6c82aaff969233|50-97|blend_mode_enum.inc
EOF
      ;;
    blend-params)
      cat <<'EOF'
dt|932be3daa|src/develop/blend.h|f96a17de1f3e34da782ddb50ab6c82aaff969233|31-31|blend_version.inc
dt|932be3daa|src/develop/blend.h|f96a17de1f3e34da782ddb50ab6c82aaff969233|131-183|blend_blendif_channels.inc
dt|932be3daa|src/develop/blend.h|f96a17de1f3e34da782ddb50ab6c82aaff969233|187-236|blend_params_struct.inc
dt|932be3daa|src/develop/blend.h|f96a17de1f3e34da782ddb50ab6c82aaff969233|241-254|blend_parametric_point.inc
dt|932be3daa|src/common/darktable.h|b77cc71b9e1e1e9ef46f4eb8914c21b5139830e4|218-218|blend_mask_id_type.inc
dt|932be3daa|src/control/settings.h|374cea26e41ae7c5b1c8668d61fe89affbd35d8b|40-40|blend_operation_type.inc
EOF
      ;;
     *) echo "extract.sh: unknown module '$1'" >&2; exit 2 ;;
  esac
}

# Prints one sed program for a comma-separated range list ("40-55,65-82").
sed_prog() {
  echo "$1" | tr ',' '\n' | sed 's/^\([0-9][0-9]*\)-\([0-9][0-9]*\)$/\1,\2p;/g' | tr -d '\n'
}

tmp="$(mktemp -d)"
if [ "$mod" = "--pins" ] || [ "$mod" = "--pincheck" ]; then
  # Module list derived from manifest_for's own case labels (which must stay
  # `    name)` shaped), so a future module cannot silently escape --pins.
  mods="$(sed -n 's/^    \([a-z][a-z0-9-]*\))$/\1/p' "$0")"
  if [ -z "$mods" ]; then echo "extract.sh: no modules parsed from $0" >&2; exit 1; fi
  for m in $mods; do
    manifest_for "$m" | sed "s/^/$m|/"
  done >"$tmp/all.txt"
  # Total-guard: a mis-shaped new label would silently drop a module above.
  n="$(wc -l <"$tmp/all.txt" | tr -d ' ')"
  if [ "$n" != "479" ]; then echo "extract.sh: manifest has $n lines, want 479" >&2; exit 1; fi
  if [ "$mod" = "--pins" ]; then
    echo "fragments by version:"
    cut -d'|' -f2,3 <"$tmp/all.txt" | sort | uniq -c | awk '{printf "  %s: %d\n", $2, $1}'
    echo "fragments by module and version:"
    cut -d'|' -f1,2,3 <"$tmp/all.txt" | sort | uniq -c | awk '{printf "  %s: %d\n", $2, $1}'
    exit 0
  fi
  fail=0
  waiting=0
  while IFS='|' read -r m repo rev _path _blob _ranges dest pending; do
    if [ "$repo" != "dt" ]; then continue; fi
    if [ -n "$pending" ]; then
      if [ "$pending" = "pending=UP3-3" ]; then
        waiting=$((waiting + 1))
        continue
      fi
      echo "PINCHECK FAIL: $m/$dest waits on '$pending', only pending=UP3-3 is allowed" >&2
      fail=1
      continue
    fi
    if [ "$rev" != "$NEW_PIN" ]; then
      echo "PINCHECK FAIL: $m/$dest pinned at $rev, want $NEW_PIN" >&2
      fail=1
    fi
  done <"$tmp/all.txt"
  if [ "$fail" != "0" ]; then exit 1; fi
  if [ "$waiting" != "5" ]; then echo "PINCHECK FAIL: $waiting waiting fragments, want 5" >&2; exit 1; fi
  echo "PINCHECK OK: all non-waiting dt fragments at $NEW_PIN (5 waiting on UP3-3)"
  exit 0
fi
manifest_for "$mod" >"$tmp/manifest.txt"
while IFS='|' read -r repo rev path blob ranges dest pending; do
  if [ "$repo" = "dt" ]; then
    if [ -z "${LIGHTAMER_DT_REF:-}" ] || [ ! -d "${LIGHTAMER_DT_REF:-}" ]; then
      echo "SKIP: LIGHTAMER_DT_REF unset or missing ($dest)"
      continue
    fi
    src="$LIGHTAMER_DT_REF"
  else
    src="$ws_root/external/rawspeed"
    if [ ! -d "$src/.git" ] && [ ! -f "$src/.git" ]; then
      echo "SKIP: $src not a checkout ($dest)"
      continue
    fi
  fi
  # Guard against tag/submodule drift before reading a single line.
  actual="$(git -C "$src" rev-parse "$rev:$path" 2>/dev/null || true)"
  if [ "$actual" != "$blob" ]; then
    echo "MISMATCH: $path @$rev blob is $actual, manifest wants $blob" >&2
    exit 1
  fi
  git -C "$src" show "$rev:$path" | sed -n "$(sed_prog "$ranges")" >"$tmp/$dest"
  want="$crate_dir/upstream/$dest"
  if [ "$mode" = "--check" ]; then
    if cmp -s "$tmp/$dest" "$want"; then
      echo "OK: $dest"
    else
      echo "DIFFERS: $dest" >&2
      exit 1
    fi
  else
    cp "$tmp/$dest" "$want"
    echo "wrote: $dest"
  fi
done <"$tmp/manifest.txt"
