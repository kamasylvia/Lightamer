// SPDX-License-Identifier: GPL-3.0-or-later
//! Pin gates: the submodule commit, its SSH URL, and the shipped database
//! manifest. Any re-pin or database change must update this file (and the
//! §29 adoption record) in the same commit.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::Command;

/// Pinned lensfun commit (`v0.3.4`, same tarball the Homebrew formula builds).
const LENSFUN_PIN: &str = "101c745e847a5de4a1e569a94368ce2027198598";

/// Shipped database manifest: (file name, sha256). 56 files, 4249590 bytes.
/// Regenerate with `shasum -a 256 external/lensfun/data/db/*`.
const DB_MANIFEST: &[(&str, &str)] = &[
    (
        "6x6.xml",
        "705556ebf86073e693306a9b76fc92f4d0d185c1ce6a7280185f09598742e0f3",
    ),
    (
        "actioncams.xml",
        "9ca88f7564a375447b9aa62e534a85221feb0eb62fcc1c89ddfdea7cead4f974",
    ),
    (
        "compact-canon.xml",
        "6830d3f03e32b583362e7b49197f3f38fd363e9d7354cefd2e897c51a32563da",
    ),
    (
        "compact-casio.xml",
        "d72a081e17cf298686d9c6e1e9db0cd2e4db811ef4b151c51ae153f15c43a9cd",
    ),
    (
        "compact-fujifilm.xml",
        "4c621baac6a35832e439a51c812b40160cb0ca8a3cf793d411e2d8c826bd7486",
    ),
    (
        "compact-kodak.xml",
        "c051290a596d5b1db04b33ff822e33b29476476367c21fbf983a760ab46b6425",
    ),
    (
        "compact-konica-minolta.xml",
        "ea0494fc573118dec5cdd3f450d12b07b8a5c53c2e5f6df9926ea331f6cf666f",
    ),
    (
        "compact-leica.xml",
        "a872209755a8adeb0faefd1f3206983ad4fbad4ac623b39c14fbb371a1aadc57",
    ),
    (
        "compact-nikon.xml",
        "b72d2870458c4a6e6773e49f0e8d227b787209ee57fe111080b8e38cfe9f3986",
    ),
    (
        "compact-olympus.xml",
        "edd7690f8e23ca408598940adccf77ffc909eae790f2e343ae2a7cafcd86fd58",
    ),
    (
        "compact-panasonic.xml",
        "4cd139ca41bb4e6a3ae8668200f1363a8ce788fee73ad12f72c4787ff6f8a4f6",
    ),
    (
        "compact-pentax.xml",
        "0d200c0fb347176c2176a6c45a562cda8c01d5753f610d237050c2e196546488",
    ),
    (
        "compact-ricoh.xml",
        "f76e715d45ddf12b3f608337fab0768113f68442e781c518b743d6aefed6c199",
    ),
    (
        "compact-samsung.xml",
        "dc1dc1707d9454a27fd25255d356a65d086bf52a80e01130287f60716841f2cf",
    ),
    (
        "compact-sigma.xml",
        "08120df55607c0953bd0daf1a689de37ff0c9627c79060b5697b5ee548283948",
    ),
    (
        "compact-sony.xml",
        "2412aebd9989ad8815ec97aa94a4c307ddd328bb9aa0163c49d278c8d27d40c1",
    ),
    (
        "contax.xml",
        "2148fe843a2ec89a28a01362dddae30ba754b376936b5008cd609331616e2f93",
    ),
    (
        "generic.xml",
        "49c52a6925d5b1e75d158b3b71f8dbb775918f7ff8596012f95f67303a8d752e",
    ),
    (
        "mil-canon.xml",
        "7211ebe3fbf0008238a8eb2c208bebdc453a6e732be68113a0a4b3c67b051390",
    ),
    (
        "mil-fujifilm.xml",
        "67528a72763a5a963f111ff4817b67e23dbc450030085147ec7d397a9ee98b86",
    ),
    (
        "mil-leica.xml",
        "4a87987ae0e3689cfde9a5f6069980ff8c15587f83d512d626c700494a107b2f",
    ),
    (
        "mil-nikon.xml",
        "3ae6181df2234790da99d08ef8f3b0fd22af713700a65c12042c761cd6c33b53",
    ),
    (
        "mil-olympus.xml",
        "b105fe9343501e27936c881c1547e7606b6d10f5c4b39794a94b9f92aaa693be",
    ),
    (
        "mil-panasonic.xml",
        "7e09f63153f181338299e524509af8af294443959110b4fa8e8892847f4b04c9",
    ),
    (
        "mil-pentax.xml",
        "cd2f11b0f64c705524345168e013159284faa200cb5634e2807e63c98a000d58",
    ),
    (
        "mil-samsung.xml",
        "9149bbe2592cba6fb2bd7a21c3b57f3b11275b601a54a2cedbf278bf8e6d2666",
    ),
    (
        "mil-samyang.xml",
        "ff5293088e692ffbc8b2ae543b608428149b9fec2110a07a2df76336522a37c5",
    ),
    (
        "mil-sigma.xml",
        "269b71656a3c9c5ede225311d234590d657d3c4fa7f7ff775702e963076b47f3",
    ),
    (
        "mil-sony.xml",
        "27a036b9b7570cf88b78ef23d52f330cbe1d4fd734b9bb7fbee4792e8f4ceb7a",
    ),
    (
        "mil-tamron.xml",
        "d815f8796afc7ff07a8218f68e0ade08a17708c11fb33ffecd0bb8964342798b",
    ),
    (
        "mil-tokina.xml",
        "ba2bc58e87a4af2ead9aa0111a08f5daa4caacf615eb19a6a4e3516d69bd91c8",
    ),
    (
        "mil-zeiss.xml",
        "a067f81c783e994a793a5c5ac1db3dff80d66282b2918e49af83735b849b6d23",
    ),
    (
        "misc.xml",
        "b7bb19f4802161d9035610b6f9e9365afc5a8762bcca7ba33fde54017138c202",
    ),
    (
        "om-system.xml",
        "837d1d5a20e1e3c7eddd2e183c0833fc4604cc3a325618e132bef5773ee99394",
    ),
    (
        "rf-leica.xml",
        "2f3ec14638ef063f2f5f6c63f67c8c7046cc9027d004b9cbd71424884fc6d8d5",
    ),
    (
        "slr-canon.xml",
        "d62ea07fb08deed381306b3503205371ccddb34803a764aa406267168894ca5c",
    ),
    (
        "slr-hasselblad.xml",
        "c66fefb90c1e4c09e3f4e8ab56ee8328558f7a820552534adf65e9faedfde7e2",
    ),
    (
        "slr-konica-minolta.xml",
        "a92bc15add521515646821a2dc69dd1b8813aadd7bb164b1f6de911edc83c643",
    ),
    (
        "slr-leica.xml",
        "5193b7be8e016db99eef2efc789546b5f3d4a052393533c9cf84232712bf8c09",
    ),
    (
        "slr-nikon.xml",
        "372ad5fcef7b47b0fae0514d9c50cf685543cb2951f288207ff3e19cf88d3209",
    ),
    (
        "slr-olympus.xml",
        "c5cda42bfd67cbc13b470d2a98632b65cb9d654beb8fca2970609c9ad3555c19",
    ),
    (
        "slr-panasonic.xml",
        "cb3a2f42759b08e10ce1c9b13b1ef84bac1ef1a4e915559221c938edf536cb40",
    ),
    (
        "slr-pentax.xml",
        "07dcb5fc9315cac94633b263755a4c6e8bd4526a8756a4e8bd52c6ff6260f907",
    ),
    (
        "slr-ricoh.xml",
        "e17317d9900ae6f22783ba13864959b778565777709b95b7a09b2f761dafa57d",
    ),
    (
        "slr-samsung.xml",
        "c334d354bfb4c492168d1d6ea0f1fc466bfd467244c18804eacaf8b472f20639",
    ),
    (
        "slr-samyang.xml",
        "5149d0445723f50fd863f14e45f4dbb7116cd5147d68ef5bc8e20e9576dc708f",
    ),
    (
        "slr-schneider.xml",
        "5a5f353788b890973ac622cbfb3685214474da0f36270dc44305b962e8b65e87",
    ),
    (
        "slr-sigma.xml",
        "73cc85dbf1399d8fdca4c2ac4af8d41fa321c371fbefc7863d51e437a2ba61d6",
    ),
    (
        "slr-soligor.xml",
        "d9387f7f4cd37f6d89f4bf9a904d2de30b7c555ae2a49cdd65c7acd3ba9777fe",
    ),
    (
        "slr-sony.xml",
        "0d15db1aa1b3228654ade7a3506296283e1f33c87d6cfb104ab3c38458eaf4cf",
    ),
    (
        "slr-tamron.xml",
        "961336ff6f26ce7446324a7cc84c529d32facd4801856c073cf181cc15607276",
    ),
    (
        "slr-tokina.xml",
        "c178fe799605a62e81711a221f43d93f0ce960809865aaae29a9071653bae3fd",
    ),
    (
        "slr-ussr.xml",
        "d978323dd8c965682953239a4e4ffcc9965e85eb1ca3de53fe987b2551c050c6",
    ),
    (
        "slr-vivitar.xml",
        "853975ed7ac50c379b72483278f54ba7570f2b218f68e4c5be3b9671213e217e",
    ),
    (
        "slr-zeiss.xml",
        "8c40e837c89629ad6a2af48c4f091db2289d2deaf1c08e5183dc5de95217c00a",
    ),
    (
        "timestamp.txt",
        "eee4e8c4254239a599e69841355d407831abd1048d9a64a198197401a59f5d2f",
    ),
];

/// Workspace root derived from this crate's manifest dir.
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .unwrap()
}

#[test]
fn submodule_pin_matches() {
    let root = workspace_root();
    // The gitlink recorded at HEAD must be the pinned commit.
    let ls = Command::new("git")
        .args(["ls-tree", "HEAD", "external/lensfun"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(ls.status.success(), "git ls-tree failed");
    let line = String::from_utf8(ls.stdout).unwrap();
    assert!(
        line.contains(LENSFUN_PIN),
        "HEAD gitlink is not the pin {LENSFUN_PIN}: {line}"
    );
    // The working-tree checkout must be there too (no detached drift).
    let rev = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root.join("external").join("lensfun"))
        .output()
        .unwrap();
    assert!(rev.status.success(), "git rev-parse failed");
    assert_eq!(
        String::from_utf8(rev.stdout).unwrap().trim(),
        LENSFUN_PIN,
        "submodule checkout drifted from the pin"
    );
    // SSH form (repo discipline: no HTTPS+PAT remotes, no credential leaks).
    let url = Command::new("git")
        .args([
            "config",
            "--file",
            ".gitmodules",
            "--get",
            "submodule.external/lensfun.url",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(url.status.success(), "git config .gitmodules failed");
    assert_eq!(
        String::from_utf8(url.stdout).unwrap().trim(),
        "git@github.com:lensfun/lensfun.git",
        ".gitmodules URL is not the SSH form"
    );
    // Branch name must track the release line the pin is actually on (the
    // pin is not on `master`, which has forked away).
    let branch = Command::new("git")
        .args([
            "config",
            "--file",
            ".gitmodules",
            "--get",
            "submodule.external/lensfun.branch",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(branch.status.success(), "git config .gitmodules failed");
    assert_eq!(
        String::from_utf8(branch.stdout).unwrap().trim(),
        "release_0.3.x",
        ".gitmodules branch does not track the pin's release line"
    );
    // The pin must be an ancestor of that branch (else the branch name lies).
    let ancestor = Command::new("git")
        .args([
            "-C",
            "external/lensfun",
            "merge-base",
            "--is-ancestor",
            LENSFUN_PIN,
            "origin/release_0.3.x",
        ])
        .current_dir(&root)
        .status()
        .unwrap();
    assert!(
        ancestor.success(),
        "pin {LENSFUN_PIN} is not on origin/release_0.3.x"
    );
}

#[test]
fn shipped_database_manifest_matches() {
    let dir = workspace_root()
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db");
    assert_db_dir_matches_manifest(&dir, "shipped db");
}

/// Assert one database directory's file set and per-file sha256 equal
/// `DB_MANIFEST` (`why` labels failures; two callers below).
fn assert_db_dir_matches_manifest(dir: &std::path::Path, why: &str) {
    // Exact file set (no additions, no removals).
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut want: Vec<String> = DB_MANIFEST.iter().map(|(n, _)| (*n).to_owned()).collect();
    want.sort();
    assert_eq!(names, want, "{why}: file set changed");
    // One `shasum` pass over the manifest order, then compare.
    let mut cmd = Command::new("shasum");
    cmd.arg("-a").arg("256");
    for (name, _) in DB_MANIFEST {
        cmd.arg(dir.join(name));
    }
    let out = cmd
        .output()
        .expect("shasum -a 256 must run (macOS ships it)");
    assert!(out.status.success(), "shasum failed");
    let text = String::from_utf8(out.stdout).unwrap();
    for (line, (name, want_hash)) in text.lines().zip(DB_MANIFEST.iter()) {
        let got = line.split_whitespace().next().unwrap();
        assert_eq!(got, *want_hash, "{why}: hash drift in {name}");
    }
}

#[test]
fn homebrew_baked_database_matches_pin() {
    // Only a hash comparison: no file here is opened for content.
    let dir = PathBuf::from("/opt/homebrew/opt/lensfun/share/lensfun/version_1");
    if !dir.is_dir() {
        eprintln!("SKIP: Homebrew lensfun baked database absent");
        return;
    }
    assert_db_dir_matches_manifest(
        &dir,
        "Homebrew baked database drifted from the pin: the baseline oracle \
         binary falls back to this copy when the user update dir is hidden, \
         so lens-bearing oracle gates would compare against different data \
         and cannot be trusted — re-evaluate the pin",
    );
}

#[test]
fn shipped_database_loads_and_finds() {
    let mut db = lightamer_lensfun::LensfunDb::open().unwrap();
    let dir = workspace_root()
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db");
    db.load_dir(&dir).unwrap();
    // Known-good entries (also the probe's fixtures): a miss here means the
    // load silently dropped files.
    let cams = db
        .find_cameras(Some("Canon"), Some("Canon EOS R5"))
        .unwrap();
    assert!(!cams.is_empty(), "EOS R5 must be found");
    let lenses = db
        .find_lenses(Some(&cams[0]), None, Some("Canon RF 50mm F1.8 STM"))
        .unwrap();
    assert!(!lenses.is_empty(), "RF 50/1.8 must be found");
    // A nonsense query finds nothing (and must not error).
    let none = db
        .find_cameras(Some("NoSuchMaker"), Some("NoSuchModel"))
        .unwrap();
    assert!(none.is_empty(), "nonsense query must find nothing");
}
