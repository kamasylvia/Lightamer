// SPDX-License-Identifier: GPL-3.0-or-later
//! `check-oracle-symbols`: one definition per external in the oracle libs.
//!
//! B111F: `rgbcurve_tu.c` re-included the `curve_tools.c` bodies already
//! compiled in `curves_tu.c`, so 9 externals ended up defined twice. The
//! local linker only warned; another linker fails, and which definition
//! wins depends on link order. This gate rebuilds the oracle crate and
//! fails when one global symbol is defined in more than one object file
//! of the oracle static libs.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use super::{cargo_program, iop_order};

/// Archive filename shape the oracle build script emits (glue C, verbatim
/// C, C++): `liblightamer_oracle_<which>.a`.
const LIB_PREFIX: &str = "liblightamer_oracle_";
const LIB_SUFFIX: &str = ".a";

/// A `nm` type letter that counts as "defines storage here". Skipped:
/// `U` (undefined, not a definition), `W`/`V` (weak: `shiftDcrawFilter`
/// is a deliberate weak definition shared with the decode crate),
/// `C` (commons merge by language rule), lowercase (TU-local).
fn is_hard_definition(kind: char) -> bool {
    matches!(kind, 'A' | 'B' | 'D' | 'G' | 'R' | 'S' | 'T')
}

/// Parses `nm -g --defined-only <archive>`: member header lines look like
/// `1d1ea73a2512983e-predicates_tu.o:`, symbol lines like
/// `0000000000000018 T _dt_image_is_raw`.
fn parse_nm(text: &str) -> BTreeMap<String, Vec<(char, String)>> {
    let mut members: BTreeMap<String, Vec<(char, String)>> = BTreeMap::new();
    let mut member = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.ends_with(':') && !line.contains(' ') {
            member.clear();
            member.push_str(line.strip_suffix(':').unwrap_or(line));
            continue;
        }
        let mut parts = line.split_whitespace();
        let parsed = (parts.next(), parts.next(), parts.next(), parts.next());
        let (Some(_addr), Some(kind), Some(sym), None) = parsed else {
            continue;
        };
        let Some(kind) = kind.chars().next() else {
            continue;
        };
        members
            .entry(member.clone())
            .or_default()
            .push((kind, sym.to_owned()));
    }
    members
}

/// Groups `(path, mtime)` candidates by archive basename, keeping the
/// newest each: fingerprint dirs accumulate, only the just-built copy
/// counts (B111F design review #3).
fn newest_by_name(cands: Vec<(PathBuf, SystemTime)>) -> BTreeMap<String, PathBuf> {
    let mut newest: BTreeMap<String, (SystemTime, PathBuf)> = BTreeMap::new();
    for (path, mtime) in cands {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let replace = newest.get(name).is_none_or(|(t, _)| mtime >= *t);
        if replace {
            newest.insert(name.to_owned(), (mtime, path));
        }
    }
    newest
        .into_iter()
        .map(|(name, (_, path))| (name, path))
        .collect()
}

/// Recursively collects oracle archives under `target/`, with mtimes.
fn collect_archives(dir: &Path, out: &mut Vec<(PathBuf, SystemTime)>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|err| format!("scan {}: {err}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("scan {}: {err}", dir.display()))?;
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|err| format!("scan {}: {err}", path.display()))?;
        if kind.is_dir() {
            collect_archives(&path, out)?;
        } else if kind.is_file() {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with(LIB_PREFIX) && name.ends_with(LIB_SUFFIX) {
                let mtime = entry
                    .metadata()
                    .map_err(|err| format!("stat {}: {err}", path.display()))?
                    .modified()
                    .map_err(|err| format!("mtime {}: {err}", path.display()))?;
                out.push((path, mtime));
            }
        }
    }
    Ok(())
}

/// Reads `"target_directory"` out of `cargo metadata` stdout (the value
/// already honours `CARGO_TARGET_DIR`).
fn target_dir_from_metadata(text: &str) -> Result<PathBuf, String> {
    let key = "\"target_directory\"";
    let start = text
        .find(key)
        .ok_or_else(|| "metadata: no target_directory".to_owned())?;
    let rest = text[start + key.len()..].trim_start();
    let rest = rest
        .strip_prefix(':')
        .ok_or_else(|| "metadata: bad target_directory".to_owned())?
        .trim_start();
    let rest = rest
        .strip_prefix('"')
        .ok_or_else(|| "metadata: bad target_directory".to_owned())?;
    let mut value = String::new();
    let mut escaped = false;
    for ch in rest.chars() {
        if escaped {
            value.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Ok(PathBuf::from(value));
        } else {
            value.push(ch);
        }
    }
    Err("metadata: unterminated target_directory".to_owned())
}

/// Runs the gate; `Err` text is the failure report.
pub(crate) fn run() -> Result<(), String> {
    let root = iop_order::workspace_root();
    let build = Command::new(cargo_program())
        .args(["build", "-p", "lightamer-oracle", "--locked"])
        .current_dir(&root)
        .output()
        .map_err(|err| format!("oracle build: {err}"))?;
    if !build.status.success() {
        return Err(format!(
            "oracle build failed:\n{}",
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    let meta = Command::new(cargo_program())
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(&root)
        .output()
        .map_err(|err| format!("cargo metadata: {err}"))?;
    if !meta.status.success() {
        return Err(format!(
            "cargo metadata failed:\n{}",
            String::from_utf8_lossy(&meta.stderr)
        ));
    }
    let meta = String::from_utf8(meta.stdout)
        .map_err(|err| format!("cargo metadata: bad UTF-8: {err}"))?;
    let target = target_dir_from_metadata(&meta)?;
    let mut cands = Vec::new();
    collect_archives(&target, &mut cands)?;
    let libs = newest_by_name(cands);
    if libs.is_empty() {
        return Err(format!(
            "no {LIB_PREFIX}*{LIB_SUFFIX} under {}",
            target.display()
        ));
    }
    // symbol -> object files defining it (`lib(member)`).
    let mut defined: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (lib, path) in &libs {
        let nm = Command::new("nm")
            .args(["-g", "--defined-only"])
            .arg(path)
            .output()
            .map_err(|err| format!("nm {}: {err}", path.display()))?;
        if !nm.status.success() {
            return Err(format!(
                "nm {} failed:\n{}",
                path.display(),
                String::from_utf8_lossy(&nm.stderr)
            ));
        }
        let text = String::from_utf8(nm.stdout)
            .map_err(|err| format!("nm {}: bad UTF-8: {err}", path.display()))?;
        for (member, syms) in parse_nm(&text) {
            let where_ = format!("{lib}({member})");
            for (kind, sym) in syms {
                if is_hard_definition(kind) {
                    defined.entry(sym).or_default().insert(where_.clone());
                }
            }
        }
    }
    let dups: Vec<(&String, &BTreeSet<String>)> = defined
        .iter()
        .filter(|(_, owners)| owners.len() > 1)
        .collect();
    if dups.is_empty() {
        println!(
            "oracle-symbols OK: {} archives, {} global symbols, no duplicates",
            libs.len(),
            defined.len()
        );
        return Ok(());
    }
    let mut report = format!("{} duplicate symbols:", dups.len());
    for (sym, owners) in dups.iter().take(20) {
        let owners: Vec<&str> = owners.iter().map(String::as_str).collect();
        let _ = writeln!(report, "\n  {sym} in {}", owners.join(", "));
    }
    if dups.len() > 20 {
        let _ = writeln!(report, "\n  ... and {} more", dups.len() - 20);
    }
    Err(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\n\
        abc123-curves_tu.o:\n\
        0000000000000000 T _CurveDataSample\n\
        0000000000000048 C _TentativeMerge\n\
        \n\
        abc123-rgbcurve_tu.o:\n\
        0000000000000000 T _CurveDataSample\n\
        0000000000000000 T _oracle_rgbcurve_commit\n\
        0000000000000000 W _weak_shared\n\
        0000000000000000 t _static_local\n\
        \n\
        abc123-other.o:\n\
        0000000000000000 W _weak_shared\n";

    fn owners_of(text: &str) -> BTreeMap<String, BTreeSet<String>> {
        let mut defined: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (member, syms) in parse_nm(text) {
            for (kind, sym) in syms {
                if is_hard_definition(kind) {
                    defined.entry(sym).or_default().insert(member.clone());
                }
            }
        }
        defined
    }

    #[test]
    fn duplicate_across_members_flagged() {
        let defined = owners_of(SAMPLE);
        let dups: Vec<&str> = defined
            .iter()
            .filter(|(_, o)| o.len() > 1)
            .map(|(s, _)| s.as_str())
            .collect();
        assert_eq!(dups, ["_CurveDataSample"]);
    }

    #[test]
    fn weak_common_and_local_never_flagged() {
        let defined = owners_of(SAMPLE);
        // `_weak_shared` is weak in two members: skipped, so absent.
        assert!(!defined.contains_key("_weak_shared"));
        // `_TentativeMerge` is a common: skipped, so absent.
        assert!(!defined.contains_key("_TentativeMerge"));
        // `_static_local` is lowercase: skipped, so absent.
        assert!(!defined.contains_key("_static_local"));
        // The single-definition probe stays single.
        assert_eq!(defined["_oracle_rgbcurve_commit"].len(), 1);
    }

    #[test]
    fn newest_basename_wins() {
        use std::time::Duration;
        let base = SystemTime::UNIX_EPOCH;
        let libs = newest_by_name(vec![
            (
                PathBuf::from("old/out/liblightamer_oracle_verbatim.a"),
                base,
            ),
            (
                PathBuf::from("new/out/liblightamer_oracle_verbatim.a"),
                base + Duration::from_secs(60),
            ),
            (
                PathBuf::from("new/out/liblightamer_oracle_glue.a"),
                base + Duration::from_secs(60),
            ),
        ]);
        assert_eq!(libs.len(), 2);
        assert_eq!(
            libs["liblightamer_oracle_verbatim.a"],
            PathBuf::from("new/out/liblightamer_oracle_verbatim.a")
        );
    }

    #[test]
    fn target_dir_parses() {
        let meta = r#"{"packages":[],"target_directory":"/tmp/T/my target","version":1}"#;
        assert_eq!(
            target_dir_from_metadata(meta).expect("parses"),
            PathBuf::from("/tmp/T/my target")
        );
    }
}
