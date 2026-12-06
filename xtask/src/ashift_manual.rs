// SPDX-License-Identifier: GPL-3.0-or-later
//! `check-ashift-manual`: the ashift settings table holds exactly the manual
//! controls. Automatic cropping and line-fitting cells must not reappear.

use super::iop_order;
use std::fmt::Write as _;
use std::path::Path;

/// The thirteen manual cells (`ashift.c:272-291`, UI-only cells excluded).
pub(crate) const EXPECTED: [&str; 13] = [
    "rotation",
    "lensshift_v",
    "lensshift_h",
    "shear",
    "f_length",
    "crop_factor",
    "orthocorr",
    "aspect",
    "mode",
    "cl",
    "cr",
    "ct",
    "cb",
];

/// Fails unless the ashift settings table is exactly [`EXPECTED`].
pub(crate) fn run() -> Result<(), String> {
    let root = iop_order::workspace_root();
    let path = root.join("crates/lightamer-iop-geom/src/modules/ashift/mod.rs");
    let text = std::fs::read_to_string(&path)
        .map_err(|err| iop_order::io_err("read", Path::new(&path), &err))?;
    let names = field_names(&text)?;
    check(&names)
}

/// Collects `ParamField { … name: "…" }` names in occurrence order, skipping
/// line comments. Handles both multi-line and single-line field literals.
pub(crate) fn field_names(source: &str) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut in_block = false;
    let mut depth = 0i32;
    let mut found = false;
    let uncommented = strip_block_comments(source);
    for (lineno, line) in uncommented.lines().enumerate() {
        let code = line.split("//").next().unwrap_or("");
        let trimmed = code.trim();
        if !in_block {
            let opens_field =
                trimmed.starts_with("ParamField {") || trimmed.starts_with("ParamField{");
            if !opens_field {
                continue;
            }
            in_block = true;
            depth = 0;
            found = false;
        }
        let opens = i32::try_from(code.matches('{').count()).unwrap_or(0);
        let closes = i32::try_from(code.matches('}').count()).unwrap_or(0);
        depth += opens - closes;
        if let Some(name) = quoted_name(code) {
            names.push(name);
            found = true;
        }
        if depth <= 0 {
            if !found {
                return Err(format!("line {}: ParamField without a name", lineno + 1));
            }
            in_block = false;
        }
    }
    if in_block {
        return Err("unterminated ParamField block".to_owned());
    }
    Ok(names)
}

/// Blanks `/* … */` spans so a commented field never counts.
fn strip_block_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let bytes = source.as_bytes();
    let mut i = 0usize;
    let mut in_block = false;
    while i < bytes.len() {
        if in_block {
            if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                in_block = false;
                i += 2;
            } else {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
        } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            in_block = true;
            i += 2;
        } else {
            out.push(char::from(bytes[i]));
            i += 1;
        }
    }
    out
}

/// The first `name: "…"` payload on one line.
fn quoted_name(line: &str) -> Option<String> {
    let rest = line.split_once("name:")?.1;
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

/// Asserts the collected names are exactly [`EXPECTED`], each once.
pub(crate) fn check(names: &[String]) -> Result<(), String> {
    let mut problems = String::new();
    if names.len() != EXPECTED.len() {
        let _ = writeln!(
            problems,
            "ashift settings has {} fields, want {}",
            names.len(),
            EXPECTED.len()
        );
    }
    for expected in EXPECTED {
        match names.iter().filter(|n| n.as_str() == expected).count() {
            1 => {}
            0 => {
                let _ = writeln!(problems, "missing field '{expected}'");
            }
            n => {
                let _ = writeln!(problems, "field '{expected}' listed {n} times");
            }
        }
    }
    for name in names {
        if !EXPECTED.contains(&name.as_str()) {
            let _ = writeln!(problems, "unexpected field '{name}'");
        }
    }
    if problems.is_empty() {
        println!(
            "check-ashift-manual: OK ({} manual fields, no auto-crop cells)",
            EXPECTED.len()
        );
        Ok(())
    } else {
        Err(problems)
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::{EXPECTED, check, field_names};

    fn table(extra: &str) -> String {
        let mut text = String::from("static FIELDS: &[ParamField] = &[\n");
        for name in EXPECTED {
            let _ = write!(
                text,
                "    ParamField {{\n        name: \"{name}\",\n        ty: ParamType::Float,\n    }},\n"
            );
        }
        text.push_str(extra);
        text.push_str("];\n");
        text
    }

    #[test]
    fn accepts_the_thirteen_manual_fields() {
        let names = field_names(&table("")).expect("parse");
        assert_eq!(names, EXPECTED);
        check(&names).expect("exact table");
    }

    #[test]
    fn accepts_the_single_line_form() {
        let text = "ParamField { name: \"rotation\", ty: ParamType::Float },\n";
        assert_eq!(field_names(text).expect("parse"), ["rotation"]);
    }

    #[test]
    fn ignores_commented_fields() {
        let text = format!("{}\n    // name: \"cropmode\",\n", table(""));
        let names = field_names(&text).expect("parse");
        assert_eq!(names, EXPECTED);
    }

    #[test]
    fn ignores_block_commented_fields() {
        let text = format!("{}\n    /* name: \"cropmode\", */\n", table(""));
        let names = field_names(&text).expect("parse");
        assert_eq!(names, EXPECTED);
    }

    #[test]
    fn rejects_an_extra_field() {
        let names = field_names(&table(
            "    ParamField {\n        name: \"cropmode\",\n        ty: ParamType::Int,\n    },\n",
        ))
        .expect("parse");
        let err = check(&names).expect_err("extra rejected");
        assert!(err.contains("unexpected field 'cropmode'"), "{err}");
    }

    #[test]
    fn rejects_a_missing_field() {
        let text = table("").replace(
            "    ParamField {\n        name: \"cb\",\n        ty: ParamType::Float,\n    },\n",
            "",
        );
        let names = field_names(&text).expect("parse");
        let err = check(&names).expect_err("missing rejected");
        assert!(err.contains("missing field 'cb'"), "{err}");
    }

    #[test]
    fn rejects_a_duplicate_field() {
        let names = field_names(&table(
            "    ParamField {\n        name: \"rotation\",\n        ty: ParamType::Float,\n    },\n",
        ))
        .expect("parse");
        let err = check(&names).expect_err("duplicate rejected");
        assert!(err.contains("'rotation' listed 2 times"), "{err}");
    }
}
