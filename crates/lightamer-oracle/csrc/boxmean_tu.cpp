// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim box-mean path from upstream's box_filters.cc, compiled
// as C++17 exactly like upstream (it is a .cc file there, templates and
// all). The shim arrives with C linkage (declarations only, so the wrap is
// safe); the box-mean definition keeps C linkage the same way upstream's
// does — the verbatim header declares it inside `extern "C"` first.
extern "C" {
#include "dt_shim.h"
}

#include <cstddef>
#include <cstdint>
#include <cstdlib>

#include "highlights_simd.inc"
#include "highlights_boxfilters.inc"
#include "highlights_thread.inc"

// Upstream frees through `dt_free_align`, which on this platform is plain
// `free` (`src/common/darktable.h`, the non-Windows non-debug branch the C
// TU takes too). Defined here (not via the C TU's alloc fragment) so the
// C++ TU never sees a C++-linkage declaration of the C-defined symbols.
#define dt_free_align(A) free(A)

#include "highlights_boxmean_tpl.inc"
#include "highlights_boxmean.inc"
