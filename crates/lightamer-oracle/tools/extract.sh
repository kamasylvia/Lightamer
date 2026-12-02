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
# UP1-c retired every wait, so --pincheck now asserts all dt lines at
# NEW_PIN with zero pending markers (the next re-pin reuses the mechanism).
NEW_PIN=679d594f5d
manifest_for() {
  case "$1" in
    rawprepare)
      cat <<'EOF'
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|40-55,57-64,66-87|rawprepare_types.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|200-206|rawprepare_crop.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|258-291|rawprepare_roi.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|306-325|rawprepare_cfa.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|327-492|rawprepare_process.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|650-661|rawprepare_normalized.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|663-703|rawprepare_rawcrops.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|705-795|rawprepare_gainmaps.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|797-907|rawprepare_commit.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|909-918|rawprepare_pipe.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|920-944|rawprepare_defaults.inc
dt|679d594f5d|src/common/image.c|f6f2e34e379f45d0eccab22d346e06e535433206|178-181,188-192,267-270|image_predicates.inc
dt|679d594f5d|src/imageio/imageio_rawspeed.cc|178eb830190f128cd577d635b3bcc8fa21495a48|144-152|rawspeed_crop.inc
dt|679d594f5d|src/common/dng_opcode.h|48019419db7fdda3a59610c2d308ceacdcebefac|27-45|dng_gainmap_struct.inc
rs|0c16fee7772594e98897bded01fc31bc3409b4cb|src/librawspeed/metadata/ColorFilterArray.cpp|f349c81a96650bb187ecc4bdd2e0e30034fcff8d|143-170|shift_dcraw.inc
EOF
      ;;
    hotpixels)
      cat <<'EOF'
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|36-42,44-51,53-62|hotpixels_types.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|111-164|hotpixels_bayer.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|167-222|hotpixels_mono.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|225-331|hotpixels_xtrans.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|333-364|hotpixels_process.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|464-472|hotpixels_defaults.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|474-491|hotpixels_commit.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|493-502|hotpixels_pipe.inc
dt|679d594f5d|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|203-215|hotpixels_fcn.inc
dt|679d594f5d|src/develop/pixelpipe_hb.c|ee2e1eab84ce298033214f542e905656bc01bf13|1682-1697|piece_cfa.inc
dt|679d594f5d|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|369-380|pipe_predicates.inc
dt|679d594f5d|src/develop/pixelpipe.h|104e17760cb9232b1c5056581da0a2a850f2bb9d|41-60|pipe_type_enum.inc
EOF
      ;;
    temperature)
      cat <<'EOF'
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|47-62|temperature_defs.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|66-74,76-98,100-103|temperature_types.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|215-229|temperature_array.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|231-266|temperature_ignore.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|311-433|temperature_spectrum.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|436-532|temperature_convert.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|534-728|temperature_process.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|776-817|temperature_commit.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|819-832|temperature_pipe.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|1484-1613|temperature_coeffs.inc
dt|679d594f5d|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|162-165,203-215|temperature_fcn.inc
dt|679d594f5d|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|57-57,67-67,89-109|temperature_simd.inc
dt|679d594f5d|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|226-254|temperature_colormatrix.inc
dt|679d594f5d|src/common/math.h|ff243dc67bcf9f41de972b7d4ead33bb8b947b75|114-117|temperature_isnormal.inc
dt|679d594f5d|src/common/math.h|ff243dc67bcf9f41de972b7d4ead33bb8b947b75|127-132|temperature_feqf.inc
dt|679d594f5d|src/common/colorspaces.h|3c265cc1b60acbb3c8980d0aca0002a8fd23aeee|37-40|temperature_d65.inc
dt|679d594f5d|src/common/colorspaces_inline_conversions.h|60a9c8fc68cf7e0697bef5f5f1cb4952cda76cba|121-206|colorspaces_apply.inc
dt|679d594f5d|src/common/colorspaces_inline_conversions.h|60a9c8fc68cf7e0697bef5f5f1cb4952cda76cba|439-470|colorspaces_prophoto.inc
dt|679d594f5d|src/common/colorspaces_inline_conversions.h|60a9c8fc68cf7e0697bef5f5f1cb4952cda76cba|583-610|colorspaces_labprofile.inc
dt|679d594f5d|src/common/colorspaces_inline_conversions.h|60a9c8fc68cf7e0697bef5f5f1cb4952cda76cba|245-269|colorspaces_xy.inc
dt|679d594f5d|src/common/colorspaces_inline_conversions.h|60a9c8fc68cf7e0697bef5f5f1cb4952cda76cba|613-755|colorspaces_hsv.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|2637-2782|temperature_matrices.inc
dt|679d594f5d|src/common/image.c|f6f2e34e379f45d0eccab22d346e06e535433206|261-265|temperature_matrix_pred.inc
dt|679d594f5d|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|389-392|temperature_preview_pred.inc
dt|679d594f5d|src/develop/develop.c|7dd6090a999378bad5668cc749b06586bb62dbb3|4382-4388|temperature_equal_chroma.inc
dt|679d594f5d|src/develop/develop.c|7dd6090a999378bad5668cc749b06586bb62dbb3|4431-4440|temperature_wb_neutral.inc
dt|679d594f5d|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|32-39|temperature_wb_struct.inc
dt|679d594f5d|src/external/cie_colorimetric_tables.c|051340d06de32e69f2609496dc42cef33f51675d|1-230|temperature_cie_tables.inc
EOF
      ;;
    highlights)
      cat <<'EOF'
dt|679d594f5d|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|56-56|highlights_magics.inc
dt|679d594f5d|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|58-103,105-117,119-139|highlights_types.inc
dt|679d594f5d|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|371-417|highlights_roi.inc
dt|679d594f5d|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|751-802|highlights_clip.inc
dt|679d594f5d|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|859-1049|highlights_process.inc
dt|679d594f5d|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|1051-1099|highlights_commit.inc
dt|679d594f5d|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|1182-1191|highlights_pipe.inc
dt|679d594f5d|src/iop/hlreconstruct/lch.c|c48534785541bc320a22241f1f190595bbddc21f|1-270|highlights_lch.inc
dt|679d594f5d|src/iop/hlreconstruct/opposed.c|3593faccc05a756d1d275f991919860b7d260201|1-822|highlights_opposed.inc
dt|679d594f5d|src/iop/hlreconstruct/inpaint.c|a3ec401bbd6d100209e18e516c10d016a0e3c38b|1-287|highlights_inpaint.inc
dt|679d594f5d|src/iop/hlreconstruct/segbased.c|907a527d98ecc313dac8339124ac8fc3dc6a8bc5|196-232|highlights_refavg.inc
dt|679d594f5d|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|162-180,203-215,218-225|highlights_fcn.inc
dt|679d594f5d|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|43-51,56-57,65-67,89-109,261-269|highlights_simd.inc
dt|679d594f5d|src/common/darktable.h|03c428c23aa2216f36b7d9e029dabd59bbcd5e92|613-678|highlights_alloc.inc
dt|679d594f5d|src/common/darktable.h|03c428c23aa2216f36b7d9e029dabd59bbcd5e92|838-839,841-851|highlights_hash.inc
dt|679d594f5d|src/common/darktable.c|aa176b4fedcce9ade0ddc027bd20396ae9d99037|2971-2999|highlights_aligned.inc
dt|679d594f5d|src/common/imagebuf.c|0791c030cb15feaf78c203a8d562aea8cedb2255|143-242|highlights_copy.inc
dt|679d594f5d|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|365-368|highlights_fast_pred.inc
dt|679d594f5d|src/iop/highlights.c|3cd89703b1a986003a404447c2a3828f7573ce9f|46-48|highlights_ds.inc
dt|679d594f5d|src/iop/hlreconstruct/laplacian.c|fec9f2bf1bc17e26c4362783e2cb9f0e41bfe14c|1-692|highlights_laplacian.inc
dt|679d594f5d|src/common/bspline.h|6f70b239d1421ae420a97698068357f07cdd5165|28-52,69-139,178-220|highlights_bspline.inc
dt|679d594f5d|src/common/dwt.h|67704f3664dffe88ffa47a73da957ececb94c908|78-98|highlights_dwt.inc
dt|679d594f5d|src/common/fast_guided_filter.h|1419acd65267fbd4dd1a716194e14af2e3bccd6d|92-151|highlights_bilinear.inc
dt|679d594f5d|src/develop/noise_generator.h|b3451f1a45ead25b75d193ea3a45b4f4c1913bb5|22-27,30-66,135-267|highlights_noise.inc
dt|679d594f5d|src/common/box_filters.h|8df4d1166318b2aa5131de3351c0eef595a75abb|1-57|highlights_boxfilters.inc
dt|679d594f5d|src/common/box_filters.cc|a3fb57b58f37e442a9882c12de512eef66486922|19-25,32-42,47-131,183-386|highlights_boxmean_tpl.inc
dt|679d594f5d|src/common/box_filters.cc|a3fb57b58f37e442a9882c12de512eef66486922|602-631|highlights_boxmean.inc
dt|679d594f5d|src/common/imagebuf.c|0791c030cb15feaf78c203a8d562aea8cedb2255|28-140|highlights_imgbuf.inc
dt|679d594f5d|src/common/darktable.h|03c428c23aa2216f36b7d9e029dabd59bbcd5e92|811-818,829-836,860-869,879-883,899-900|highlights_thread.inc
dt|679d594f5d|src/common/math.h|ff243dc67bcf9f41de972b7d4ead33bb8b947b75|314-322|highlights_math.inc
dt|679d594f5d|src/iop/hlreconstruct/segmentation.c|770a736dc329f1b8d056f31b192e2bf81e307aa5|1-665|highlights_segmentation.inc
dt|679d594f5d|src/iop/hlreconstruct/segbased.c|907a527d98ecc313dac8339124ac8fc3dc6a8bc5|62-194|highlights_segcand.inc
dt|679d594f5d|src/iop/hlreconstruct/segbased.c|907a527d98ecc313dac8339124ac8fc3dc6a8bc5|234-776|highlights_segbased.inc
dt|679d594f5d|src/common/distance_transform.h|bda4b16ad7cb9c340b463735b7c64bc94b36037e|1-38|highlights_distance_h.inc
dt|679d594f5d|src/common/distance_transform.c|07eed9e1b820a02615a21d50759f1959750750fe|59-155|highlights_distance.inc
dt|679d594f5d|src/common/gaussian.c|04a6e8ab50bdd09e3df943f93536bd129ebf95c6|90-125,550-622,625-704,706-785,787-811|highlights_gauss.inc
dt|679d594f5d|src/develop/noise_generator.h|b3451f1a45ead25b75d193ea3a45b4f4c1913bb5|95-108|highlights_poisson.inc
dt|679d594f5d|src/common/math.h|ff243dc67bcf9f41de972b7d4ead33bb8b947b75|80-80,127-132,135-138,406-423,425-438|highlights_segmath.inc
dt|679d594f5d|src/common/imagebuf.c|0791c030cb15feaf78c203a8d562aea8cedb2255|273-313|highlights_fill.inc
dt|679d594f5d|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|41-55|highlights_wb_correction.inc
dt|679d594f5d|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|98-108|highlights_wb_late.inc
EOF
      ;;
    demosaic)
      cat <<'EOF'
dt|679d594f5d|src/iop/demosaic.c|34ab7258d519d9645d9c11dfd2d978e78fdf2674|53-54,56-78,117-174,176-201,291-307|demosaic_types.inc
dt|679d594f5d|src/iop/demosaic.c|34ab7258d519d9645d9c11dfd2d978e78fdf2674|80-115|demosaic_methodstr.inc
dt|679d594f5d|src/iop/demosaic.c|34ab7258d519d9645d9c11dfd2d978e78fdf2674|309-332|demosaic_fullscale.inc
dt|679d594f5d|src/iop/demosaic.c|34ab7258d519d9645d9c11dfd2d978e78fdf2674|612-634|demosaic_roi.inc
dt|679d594f5d|src/iop/demosaic.c|34ab7258d519d9645d9c11dfd2d978e78fdf2674|636-757|demosaic_tiling.inc
dt|679d594f5d|src/iop/demosaic.c|34ab7258d519d9645d9c11dfd2d978e78fdf2674|763-788|demosaic_gainmap.inc
dt|679d594f5d|src/iop/demosaic.c|34ab7258d519d9645d9c11dfd2d978e78fdf2674|811-1133|demosaic_process.inc
dt|679d594f5d|src/iop/demosaic.c|34ab7258d519d9645d9c11dfd2d978e78fdf2674|1736-1829|demosaic_commit.inc
dt|679d594f5d|src/iop/demosaic.c|34ab7258d519d9645d9c11dfd2d978e78fdf2674|1831-1840|demosaic_pipe.inc
dt|679d594f5d|src/iop/demosaic.c|34ab7258d519d9645d9c11dfd2d978e78fdf2674|1842-1873|demosaic_defaults.inc
dt|679d594f5d|src/iop/demosaicing/basics.c|7154e8a94e3ad099c74548cb4255c0eb58f1d610|19-24,26-147,149-234|demosaic_basics.inc
dt|679d594f5d|src/iop/demosaicing/passthrough.c|b2ac3e83b08941411ed11ee8615680daf3ecfe39|20-59|demosaic_passthrough.inc
dt|679d594f5d|src/iop/demosaicing/ppg.c|466be37678822750b65445b117ede39f7b63ad51|20-225|demosaic_ppg.inc
dt|679d594f5d|src/iop/demosaicing/rcd.c|6ab796c4bf732db9c0ac1d74779a9ef95d5473dc|63-422|demosaic_rcd.inc
dt|679d594f5d|src/iop/demosaicing/capture.c|1a104d85c37bf717384f4cd03bff098291ef1854|49-77|demosaic_variance.inc
dt|679d594f5d|src/common/image.c|f6f2e34e379f45d0eccab22d346e06e535433206|183-186|demosaic_monopred.inc
dt|679d594f5d|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|162-180,203-226|demosaic_fcn.inc
dt|679d594f5d|src/common/math.h|ff243dc67bcf9f41de972b7d4ead33bb8b947b75|127-145|demosaic_math.inc
dt|679d594f5d|src/common/darktable.h|03c428c23aa2216f36b7d9e029dabd59bbcd5e92|285-287,318-322|demosaic_rcddefs.inc
dt|679d594f5d|src/common/darktable.h|03c428c23aa2216f36b7d9e029dabd59bbcd5e92|644-648,654-659|demosaic_alloc.inc
dt|679d594f5d|src/common/imagebuf.h|85c95405bbe51d5547431e6c8428ff7fe403eb59|26-32|demosaic_imagealloc.inc
dt|679d594f5d|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|43-51,57-57,65-67,89-109,261-270|demosaic_simd.inc
dt|679d594f5d|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|409-412|demosaic_pipepred.inc
EOF
      ;;
    colorin)
      cat <<'EOF'
dt|679d594f5d|src/iop/colorin.c|adbf178cf899b344417e9f9ae970ce0202498337|62-68,74-81,83-94|colorin_types.inc
dt|679d594f5d|src/iop/colorin.c|adbf178cf899b344417e9f9ae970ce0202498337|111-141|colorin_data.inc
dt|679d594f5d|src/iop/colorin.c|adbf178cf899b344417e9f9ae970ce0202498337|159-216|colorin_desc.inc
dt|679d594f5d|src/iop/colorin.c|adbf178cf899b344417e9f9ae970ce0202498337|219-324|colorin_hsm.inc
dt|679d594f5d|src/iop/colorin.c|adbf178cf899b344417e9f9ae970ce0202498337|326-366|colorin_commit_hsm.inc
dt|679d594f5d|src/iop/colorin.c|adbf178cf899b344417e9f9ae970ce0202498337|795-842|colorin_tonecurve.inc
dt|679d594f5d|src/iop/colorin.c|adbf178cf899b344417e9f9ae970ce0202498337|1063-2042|colorin_process.inc
dt|679d594f5d|src/iop/colorin.c|adbf178cf899b344417e9f9ae970ce0202498337|2044-2087|colorin_pipe.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|48-97|colorspaces_const.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|99-251|colorspaces_matrix.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|252-333|colorspaces_create.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|334-383|colorspaces_hdr.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|384-482|colorspaces_stdprofiles.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|483-634|colorspaces_dtprofiles.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|635-784|colorspaces_xyzlin.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|947-998|colorspaces_xyzmatrix.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|999-1101|colorspaces_profiles_io.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|2454-2488|colorspaces_equal.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|2603-2635|colorspaces_registry.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|2852-2927|colorspaces_primaries.inc
dt|679d594f5d|src/common/iop_profile.c|2d56f158ee07519570d024d9e3203fd7d6b40a13|37-70|iopprofile_statics.inc
dt|679d594f5d|src/common/iop_profile.c|2d56f158ee07519570d024d9e3203fd7d6b40a13|328-361|iopprofile_unbounded.inc
dt|679d594f5d|src/common/iop_profile.c|2d56f158ee07519570d024d9e3203fd7d6b40a13|449-595|iopprofile_init.inc
dt|679d594f5d|src/common/iop_profile.c|2d56f158ee07519570d024d9e3203fd7d6b40a13|596-700|iopprofile_list.inc
dt|679d594f5d|src/common/iop_profile.c|2d56f158ee07519570d024d9e3203fd7d6b40a13|745-771|iopprofile_workpipe.inc
dt|679d594f5d|src/common/iop_profile.h|6ddfb9c087c5ac65eb339161d24ccdfc47e710f5|327-405|iopprofile_inline.inc
dt|679d594f5d|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|113-224|padded_matrix.inc
dt|679d594f5d|src/common/math.h|ff243dc67bcf9f41de972b7d4ead33bb8b947b75|491-521,723-783|vector_ops.inc
dt|679d594f5d|src/common/matrices.c|ce0f0450dd0e448227c090723b1065daaba64437|22-88|mat3inverse.inc
dt|679d594f5d|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|100-145|estimate_exp.inc
dt|679d594f5d|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|162-180|processed_max.inc
dt|679d594f5d|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|41-56|wb_correction.inc
dt|679d594f5d|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|98-108|wb_late.inc
dt|679d594f5d|src/develop/pixelpipe.h|104e17760cb9232b1c5056581da0a2a850f2bb9d|41-60|pipe_type_enum.inc
dt|679d594f5d|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|389-408|pipe_final_pred.inc
dt|679d594f5d|src/common/colorspaces.h|3c265cc1b60acbb3c8980d0aca0002a8fd23aeee|37-40|temperature_d65.inc
dt|679d594f5d|src/common/colorspaces_inline_conversions.h|60a9c8fc68cf7e0697bef5f5f1cb4952cda76cba|121-206|colorspaces_apply.inc
dt|679d594f5d|src/common/colorspaces_inline_conversions.h|60a9c8fc68cf7e0697bef5f5f1cb4952cda76cba|439-470|colorspaces_prophoto.inc
dt|679d594f5d|src/common/colorspaces_inline_conversions.h|60a9c8fc68cf7e0697bef5f5f1cb4952cda76cba|583-610|colorspaces_labprofile.inc
dt|679d594f5d|src/common/colorspaces_inline_conversions.h|60a9c8fc68cf7e0697bef5f5f1cb4952cda76cba|245-269|colorspaces_xy.inc
dt|679d594f5d|src/common/colorspaces_inline_conversions.h|60a9c8fc68cf7e0697bef5f5f1cb4952cda76cba|613-755|colorspaces_hsv.inc
dt|679d594f5d|src/common/darktable.h|03c428c23aa2216f36b7d9e029dabd59bbcd5e92|915-919|copy_pixel.inc
dt|679d594f5d|src/common/utility.c|9cb7dc544c87a94ff4e4f36630cdabed32a53626|365-376|strlcpy_fixed.inc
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
  if [ "$n" != "162" ]; then echo "extract.sh: manifest has $n lines, want 162" >&2; exit 1; fi
  if [ "$mod" = "--pins" ]; then
    echo "fragments by version:"
    cut -d'|' -f2,3 <"$tmp/all.txt" | sort | uniq -c | awk '{printf "  %s: %d\n", $2, $1}'
    echo "fragments by module and version:"
    cut -d'|' -f1,2,3 <"$tmp/all.txt" | sort | uniq -c | awk '{printf "  %s: %d\n", $2, $1}'
    exit 0
  fi
  fail=0
  while IFS='|' read -r m repo rev _path _blob _ranges dest pending; do
    if [ "$repo" != "dt" ]; then continue; fi
    if [ -n "$pending" ]; then
      echo "PINCHECK FAIL: $m/$dest still waits on '$pending' (UP1-c retired all waits)" >&2
      fail=1
      continue
    fi
    if [ "$rev" != "$NEW_PIN" ]; then
      echo "PINCHECK FAIL: $m/$dest pinned at $rev, want $NEW_PIN" >&2
      fail=1
    fi
  done <"$tmp/all.txt"
  if [ "$fail" != "0" ]; then exit 1; fi
  echo "PINCHECK OK: all dt fragments at $NEW_PIN"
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
