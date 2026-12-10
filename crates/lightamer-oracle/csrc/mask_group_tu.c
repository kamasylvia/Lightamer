// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim flexi-group fold functions plus the imagebuf tail
// (`group.c`, `imagebuf.c`), with non-static pure forwarding wrappers for
// the two upstream functions that are `static` in this translation unit.
//
// The .inc fragments are byte-for-byte upstream (`0217b5f1d5`):
// `dt_masks_combine_maximum/minimum/difference/sum/exclusion/product/screen`
// and `both_positive` (`masks/group.c:643-785,905-964`),
// `_fold_first_maximum` (`:967-991`), and `dt_iop_image_fill/invert/mul_const`
// (`common/imagebuf.c:273-313,:399-425,:427-453`).
//
// `mask_shim.h` carries the pragma no-ops and glib's `MAX`/`MIN` (strict
// comparison, equal takes the second operand, like upstream). The imagebuf
// fragments also use `DT_OMP_SIMD`, which the shim does not define: it is
// the same no-op here.
#include <stddef.h>
#include <string.h>

#include "mask_shim.h"

#define DT_OMP_SIMD(...)

#include "mask_group_maximum.inc"
#include "mask_group_minimum.inc"
#include "mask_group_both_positive.inc"
#include "mask_group_difference.inc"
#include "mask_group_sum.inc"
#include "mask_group_exclusion.inc"
#include "mask_group_product.inc"
#include "mask_group_screen.inc"
#include "mask_group_fold_first.inc"
#include "mask_image_invert.inc"
#include "mask_image_mul_const.inc"

// Upstream's `_fold_first_maximum` is `static`: this wrapper only forwards,
// so the probes (and the check-oracle-symbols gate) can see it.
void oracle_mask_fold_first(float *buffer, const size_t n, const float opacity,
                            const int inverted)
{
  _fold_first_maximum(buffer, n, opacity, inverted);
}

// Upstream's `both_positive` is `static inline` for the vectorizer: this
// wrapper only forwards, so the probes can pin its `int` 0/1 contract.
int oracle_mask_both_positive(const float a, const float b)
{
  return both_positive(a, b);
}

// `dt_iop_image_fill` is compiled once, in `highlights_tu.c`
// (`upstream/highlights_fill.inc`, imagebuf.c:273-313 at the same pin): this
// TU links that definition rather than including the bytes a second time
// (duplicate global symbol otherwise).
void dt_iop_image_fill(float *const buf, const float fill_value, const size_t width,
                       const size_t height, const size_t ch);

// The seven combine functions and the three imagebuf functions are already
// non-static; these entries only fix the channel count at 1 (the mask
// planes are single-channel) and drop the `restrict` qualifiers the
// probes do not need.
void oracle_mask_combine_maximum(float *dest, const float *member, const size_t n,
                                 const float opacity, const int inverted)
{
  dt_masks_combine_maximum(dest, (float *)member, n, opacity, inverted);
}

void oracle_mask_combine_minimum(float *dest, const float *member, const size_t n,
                                 const float opacity, const int inverted)
{
  dt_masks_combine_minimum(dest, (float *)member, n, opacity, inverted);
}

void oracle_mask_combine_product(float *dest, const float *member, const size_t n,
                                 const float opacity, const int inverted)
{
  dt_masks_combine_product(dest, (float *)member, n, opacity, inverted);
}

void oracle_mask_combine_sum(float *dest, const float *member, const size_t n,
                             const float opacity, const int inverted)
{
  dt_masks_combine_sum(dest, (float *)member, n, opacity, inverted);
}

void oracle_mask_combine_difference(float *dest, const float *member, const size_t n,
                                    const float opacity, const int inverted)
{
  dt_masks_combine_difference(dest, (float *)member, n, opacity, inverted);
}

void oracle_mask_combine_exclusion(float *dest, const float *member, const size_t n,
                                   const float opacity, const int inverted)
{
  dt_masks_combine_exclusion(dest, (float *)member, n, opacity, inverted);
}

void oracle_mask_combine_screen(float *dest, const float *member, const size_t n,
                                const float opacity, const int inverted)
{
  dt_masks_combine_screen(dest, (float *)member, n, opacity, inverted);
}

void oracle_mask_image_fill(float *buf, const float fill_value, const size_t width,
                            const size_t height)
{
  dt_iop_image_fill(buf, fill_value, width, height, 1);
}

void oracle_mask_image_invert(float *buf, const float max_value, const size_t width,
                              const size_t height)
{
  dt_iop_image_invert(buf, max_value, width, height, 1);
}

void oracle_mask_image_mul_const(float *buf, const float mul_value, const size_t width,
                                 const size_t height)
{
  dt_iop_image_mul_const(buf, mul_value, width, height, 1);
}
