// SPDX-License-Identifier: GPL-3.0-or-later
//! Render notices: typed per-node remarks a render carries home.
//!
//! A notice is neither an error nor a log line: the node rendered fine but
//! substituted something the caller should know about (demosaic rendering
//! passthrough on an X-Trans capture whose fallback it has not transcribed
//! yet). Modules report them from their commit product; the pipeline
//! attaches the node id by collecting them into its per-node report.

/// One typed remark from a node that rendered with a substitution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RenderNotice {
    /// X-Trans capture whose resolved method this pipe has not transcribed:
    /// upstream falls back to Markesteijn there, so the node renders the
    /// passthrough instead and says so. Codes are upstream
    /// `dt_iop_demosaic_method_t` values (`demosaic.c:56-78`).
    XTransDemosaicFallback {
        /// The method the parameters asked for.
        requested: i32,
        /// The method that rendered.
        applied: i32,
    },
    /// `colorout`'s requested output profile was missing or unsupported and
    /// sRGB replaced it (upstream logs and proceeds the same way).
    OutputProfileFallback {
        /// Requested `dt_colorspaces_color_profile_type_t` value (`0` = FILE).
        requested: i32,
    },
    /// The `lens` module found no correction database (the configured
    /// directory was absent or empty) and rendered the identity instead.
    CorrectionDatabaseMissing,
    /// The `lens` module found no camera or lens entry for its names and
    /// rendered the identity instead (upstream bypasses the same way when
    /// its lookups miss).
    CorrectionEntryUnmatched,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::RenderNotice;

    #[test]
    fn fallback_carries_requested_and_applied() {
        let notice = RenderNotice::XTransDemosaicFallback {
            requested: 5,
            applied: 3,
        };
        assert_eq!(
            notice,
            RenderNotice::XTransDemosaicFallback {
                requested: 5,
                applied: 3
            }
        );
    }
}
