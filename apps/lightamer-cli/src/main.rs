// SPDX-License-Identifier: GPL-3.0-or-later
//! Arg parsing + exit codes for lightamer-cli (hand-rolled; no arg-parser dep).
//!
//! Exit codes: 0 ok; 1 check failed (gates, verify, prefs, selftest); 2 usage/IO error.
// Binary entry shim: fallible work lives in the library and maps to an exit
// code here, so the entry itself takes the developer-tool exemption.
#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

// EPIPE-safe `println!`/`print!`: the standard macros panic when stdout is
// a closed pipe (`lightamer-cli ... | head -1`); these exit quietly instead
// (see `util::print_stdout`). Textually scoped: shadows `std` for this
// binary crate only, with identical formatting syntax.
macro_rules! println {
    ($($arg:tt)*) => {
        lightamer_cli::util::print_stdout_line(&format!($($arg)*))
    };
}
macro_rules! print {
    ($($arg:tt)*) => {
        lightamer_cli::util::print_stdout(&format!($($arg)*))
    };
}

use lightamer_blend::BlendMode;
use lightamer_cli::{
    ashift_demo, bench, blend_demo, ca_demo, capabilities, cmp, commands, crop_demo, curve_demo,
    decode, develop_probe, display_demo, fetch, lens_demo, mask_demo, render, render_demo,
    selftest, stream_demo, util, xmp,
};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

enum Failure {
    Check(String),
    Usage(String),
}

impl From<util::Error> for Failure {
    fn from(err: util::Error) -> Self {
        Self::Usage(err.0)
    }
}

const HELP: &str = "lightamer-cli: darktable oracle tool\n\
     \n\
     fetch   --lock P [--cache-dir D]                    download + verify DMG\n\
     render  --image I [--xmp X] --out O [--backend cpu|opencl]\n\
             [--lock P] [--cache-dir D] [--log L] [--keep-tmp]\n\
     cmp     A.png B.png [--tol F] [--max-mean F] [--min-in-tol F] [--mirror-x] [--worst N] [--radius R]\n\
     emit-xmp --image I [--exposure-ev F] [--flip-x] [--output O]\n\
     selftest [--lock P] [--cache-dir D] [--sample S] [--workdir W]\n\
     capabilities
     commands [ID]                                       list engine commands
     run --file F [--photos a,b] [--hold S]              run JSONL calls (draft, or real sessions)
     session new --name N --parent D               create a session package and open it
     session open --path P                         open a session (its scan job drains first)
     session close --path P                        checkpoint the session at P, then release its lock
     session verify --path P                       read-only findings for the session at P
     session backup --path P --dest D [--include-trash[=B]]  back the session up (job drains first)
     session restore --backup B --dest D           restore a backup package and open it
     template save --path P --name N               save album/favorite structure as a template
     (--path locates the session: close/verify/backup/save open it, run, then close;
     --include-trash bare means true, =false excludes Trash, absent means the engine default (true))
     bench setup --parent D --name N --photos K          plant K empty photos (dev tool, not import)
     bench paste --session S --photos K [--runs R]       time one paste over K photos, R rounds (dev tool)
     render-demo [--size N]                              B1 render pipeline demo on synthetic pixels
     display-demo [--size N]                             B6 clipping indicator demo on synthetic pixels
     stream-demo [--mp N] [--only strip|block]           B1d streaming demo on synthetic pixels
     decode --dump F [--thumb O] [--repeat N]         B2 decode probe: fields + timings + raster + thumb (dev tool)
    develop-probe --input RAW --out PNG [--with-gamma] [--with-lens] [--flip N] [--crop CX,CY,CW,CH[,N,D]]
                    [--ashift R,LV,LH,SHEAR,F,CF,ORTHO,ASPECT,MODE,CL,CR,CT,CB] [--rgbcurve R;G;B;T;A;P[;C]]
                    [--rgblevels MODE;TRIPLET[;TRIPLET;TRIPLET];P] [--tonecurve L;A;B;T;M;U;P]
                    [--exposure EV] [--blend MOD:OPACITY[:MODE] ...]
                    [--mask-circle CX,CY,R,B ...] [--mask-gradient AX,AY,ROT,COMP,CURV,LINEAR ...]
                    [--mask-ellipse CX,CY,RX,RY,ROT,B,PROP ...]
                    [--mask-path NODES ...] (NODES = X,Y[;...] or X,Y,C1X,C1Y,C2X,C2Y,B0,B1[;...])
                    [--mask-parametric RANGES ...] (RANGES = in:P0,P1,P2,P3[;out:P0,P1,P2,P3])
                    [--mask-op NAME] [--mask-invert-output] [--mask-opacity V]
                     group: NAME = maximum/screen/minimum/product/sum/difference/exclusion
                     (default maximum); V in 0..1 (default 1) scales the folded mask
                     export chain -> 16-bit RGB PNG (dev tool)
     ca-demo --input RAW --out DIR [--crop X,Y,W,H] [--size N]
                                                   B7 CA before/after evidence (dev tool)
     lens-demo --input RAW --out DIR               B8-4c lens distortion before/after evidence (dev tool)
     crop-demo --input RAW --out DIR               B9 crop-ratio evidence (dev tool)
     ashift-demo --input RAW --out DIR [--evidence DIR]
                                                   B10 perspective before/after evidence (dev tool)
     curve-demo --input RAW --out DIR [--evidence DIR]
                                                   B11-5 curve before/after evidence (dev tool)
     blend-demo --input RAW --out DIR [--evidence DIR]
                                                   B14-0b blend opacity evidence (dev tool)
     mask-demo --input RAW --out DIR [--evidence DIR]
                                                   B14-1c-d drawn-mask evidence (dev tool)
     run on a real session prints the file's photo ids shortened to 8 chars
     \n\
     exit: 0 ok; 1 check failed; 2 usage/IO error";

/// Split `--flag value` / `--flag=value` / `--bool` / positionals.
struct Args {
    flags: Vec<(String, Option<String>)>,
    positionals: Vec<String>,
}

fn split_args(raw: &[String]) -> Args {
    let mut flags = Vec::new();
    let mut positionals = Vec::new();
    let mut iter = raw.iter().peekable();
    while let Some(arg) = iter.next() {
        if arg == "--" {
            positionals.extend(iter.cloned());
            break;
        }
        if let Some(name) = arg.strip_prefix("--") {
            if let Some((key, value)) = name.split_once('=') {
                flags.push((format!("--{key}"), Some(value.to_owned())));
            } else if iter.peek().is_some_and(|next| !next.starts_with("--")) {
                let value = iter.next().cloned();
                flags.push((format!("--{name}"), value));
            } else {
                flags.push((format!("--{name}"), None));
            }
        } else {
            positionals.push(arg.clone());
        }
    }
    Args { flags, positionals }
}

impl Args {
    fn value(&self, flag: &str) -> Result<Option<String>, Failure> {
        for (key, value) in &self.flags {
            if key == flag {
                return value.clone().map_or_else(
                    || Err(Failure::Usage(format!("{flag} wants a value"))),
                    |v| Ok(Some(v)),
                );
            }
        }
        Ok(None)
    }

    fn present(&self, flag: &str) -> bool {
        self.flags.iter().any(|(key, _)| key == flag)
    }

    /// Every occurrence of a repeatable flag, in order (`--blend` rides this).
    /// Values of several flags in command-line order (a shape list must
    /// follow the order the user wrote it).
    fn values_in_order(&self, wanted: &[&str]) -> Result<Vec<(String, String)>, Failure> {
        let mut out = Vec::new();
        for (key, value) in &self.flags {
            if wanted.contains(&key.as_str()) {
                let Some(text) = value.clone() else {
                    return Err(Failure::Usage(format!("{key} wants a value")));
                };
                out.push((key.clone(), text));
            }
        }
        Ok(out)
    }

    fn values(&self, flag: &str) -> Result<Vec<String>, Failure> {
        let mut out = Vec::new();
        for (key, value) in &self.flags {
            if key == flag {
                let Some(text) = value.clone() else {
                    return Err(Failure::Usage(format!("{flag} wants a value")));
                };
                out.push(text);
            }
        }
        Ok(out)
    }
    fn check_only(&self, allowed: &[&str]) -> Result<(), Failure> {
        for (key, _) in &self.flags {
            if !allowed.contains(&key.as_str()) {
                return Err(Failure::Usage(format!("unknown flag {key}")));
            }
        }
        Ok(())
    }
}

fn lock_arg(args: &Args) -> Result<PathBuf, Failure> {
    Ok(args
        .value("--lock")?
        .map_or_else(|| PathBuf::from("Scripts/oracle.lock"), PathBuf::from))
}

fn cache_arg(args: &Args) -> Result<Option<PathBuf>, Failure> {
    Ok(args.value("--cache-dir")?.map(PathBuf::from))
}

fn cmd_fetch(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--lock", "--cache-dir"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("fetch takes no positionals".to_owned()));
    }
    let lock = fetch::read_lock(&lock_arg(args)?)?;
    let cache = fetch::cache_dir(cache_arg(args)?.as_deref())?;
    let dmg = fetch::ensure_dmg(&lock, &cache)?;
    println!(
        "fetch: {} {} bytes sha256={}",
        dmg.display(),
        lock.size_bytes,
        lock.sha256
    );
    Ok(())
}

fn cmd_render(args: &Args) -> Result<(), Failure> {
    args.check_only(&[
        "--image",
        "--xmp",
        "--out",
        "--backend",
        "--lock",
        "--cache-dir",
        "--log",
        "--keep-tmp",
    ])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("render takes no positionals".to_owned()));
    }
    let image = args
        .value("--image")?
        .ok_or_else(|| Failure::Usage("render wants --image".to_owned()))?;
    let out = args
        .value("--out")?
        .ok_or_else(|| Failure::Usage("render wants --out".to_owned()))?;
    let backend = render::Backend::parse(&args.value("--backend")?.unwrap_or("cpu".to_owned()))?;
    let report = render::render(&render::Options {
        image: PathBuf::from(image),
        xmp: args.value("--xmp")?.map(PathBuf::from),
        out: PathBuf::from(out),
        backend,
        lock_path: lock_arg(args)?,
        cache_override: cache_arg(args)?,
        log_path: args.value("--log")?.map(PathBuf::from),
        keep_tmp: args.present("--keep-tmp"),
    })
    .map_err(|e| Failure::Check(e.0))?;
    println!(
        "render: out={} ({}x{} 16-bit)",
        report.out_path.display(),
        report.png_width,
        report.png_height
    );
    println!("render: log={}", report.log_path.display());
    println!("render: proof={}", report.backend_proof);
    println!(
        "render: prefs identical={} bytes={}",
        report.prefs.identical, report.prefs.before_bytes
    );
    Ok(())
}

fn parse_f64(flag: &str, value: Option<String>) -> Result<Option<f64>, Failure> {
    value
        .map(|v| {
            v.parse::<f64>()
                .map_err(|_| Failure::Usage(format!("{flag} wants a number")))
                .and_then(|n| {
                    if n.is_finite() {
                        Ok(n)
                    } else {
                        Err(Failure::Usage(format!("{flag} wants a finite number")))
                    }
                })
        })
        .transpose()
}

fn cmd_cmp(args: &Args) -> Result<(), Failure> {
    args.check_only(&[
        "--tol",
        "--max-mean",
        "--min-in-tol",
        "--mirror-x",
        "--worst",
        "--radius",
    ])?;
    if args.positionals.len() != 2 {
        return Err(Failure::Usage("cmp wants exactly 2 PNGs".to_owned()));
    }
    // Display-only flags parse before any image reads, so flag misuse fails
    // fast without touching the PNGs.
    let worst =
        cmp::parse_worst_count("--worst", args.value("--worst")?).map_err(Failure::Usage)?;
    let radius = cmp::parse_radius("--radius", args.value("--radius")?).map_err(Failure::Usage)?;
    if radius.is_some() && worst.is_none() {
        return Err(Failure::Usage("--radius needs --worst".to_owned()));
    }
    let opts = cmp::Options {
        tol: parse_f64("--tol", args.value("--tol")?)?.unwrap_or(cmp::DEFAULT_TOL),
        max_mean_lsb: parse_f64("--max-mean", args.value("--max-mean")?)?,
        min_in_tol: parse_f64("--min-in-tol", args.value("--min-in-tol")?)?,
        mirror_x_b: args.present("--mirror-x"),
    };
    let stats = cmp::compare(
        Path::new(&args.positionals[0]),
        Path::new(&args.positionals[1]),
        &opts,
    )?;
    println!(
        "{}",
        cmp::format_stats(&stats, &args.positionals[0], &args.positionals[1])
    );
    let violations = cmp::check_gates(&stats, &opts);
    if let Some(n) = worst {
        // Same pair, decoded once more for the dump only; the stats path
        // above is untouched.
        let a = cmp::read_png(Path::new(&args.positionals[0]))?;
        let b = cmp::read_png(Path::new(&args.positionals[1]))?;
        let samples = cmp::worst_samples(&a, &b, opts.mirror_x_b, n)?;
        print!("{}", cmp::format_worst_section(&samples, n));
        if let Some(r) = radius {
            match samples.first() {
                Some(top) => print!(
                    "{}",
                    cmp::format_neighborhood(&a, &b, opts.mirror_x_b, top.x, top.y, r)
                ),
                None => println!("neighborhood: none (empty worst list)"),
            }
        }
    }
    if violations.is_empty() {
        println!("cmp: gates PASS");
        Ok(())
    } else {
        Err(Failure::Check(format!(
            "gates FAIL: {}",
            violations.join("; ")
        )))
    }
}

#[expect(clippy::cast_possible_truncation)] // CLI EV is f32 by format design
fn cmd_emit_xmp(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--image", "--exposure-ev", "--flip-x", "--output"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("emit-xmp takes no positionals".to_owned()));
    }
    let image = args
        .value("--image")?
        .ok_or_else(|| Failure::Usage("emit-xmp wants --image".to_owned()))?;
    let mut entries: Vec<Box<dyn xmp::DtParamsEncoder>> = Vec::new();
    if let Some(ev) = parse_f64("--exposure-ev", args.value("--exposure-ev")?)? {
        entries.push(Box::new(xmp::ExposureParams {
            mode: 0,
            black: 0.0,
            exposure: ev as f32,
            percentile: 50.0,
            target_level: -4.0,
            compensate_bias: false,
            compensate_highlight: true,
        }));
    }
    if args.present("--flip-x") {
        entries.push(Box::new(xmp::FlipParams::horizontal()));
    }
    let refs: Vec<&dyn xmp::DtParamsEncoder> =
        entries.iter().map(std::convert::AsRef::as_ref).collect();
    let image_path = PathBuf::from(&image);
    let derived = image_path
        .file_name()
        .map_or(image.clone(), |n| n.to_string_lossy().into_owned());
    let doc = xmp::emit_xmp(&derived, &refs);
    let out = args
        .value("--output")?
        .map_or_else(|| PathBuf::from(format!("{image}.xmp")), PathBuf::from);
    util::write_file(&out, doc.as_bytes())?;
    println!(
        "emit-xmp: {} entries={} -> {}",
        derived,
        refs.len(),
        out.display()
    );
    Ok(())
}

fn cmd_capabilities(args: &Args) -> Result<(), Failure> {
    args.check_only(&[])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage(
            "capabilities takes no positionals".to_owned(),
        ));
    }
    println!("{}", capabilities::render());
    Ok(())
}

fn cmd_selftest(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--lock", "--cache-dir", "--sample", "--workdir"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("selftest takes no positionals".to_owned()));
    }
    let opts = selftest::Options {
        lock_path: lock_arg(args)?,
        cache_override: cache_arg(args)?,
        sample: args.value("--sample")?.map(PathBuf::from),
        workdir: args.value("--workdir")?.map(PathBuf::from),
    };
    match selftest::run(&opts) {
        Ok(report) => {
            print!("{report}");
            Ok(())
        }
        Err(e) => Err(Failure::Check(e.0)),
    }
}

fn cmd_commands(args: &Args) -> Result<(), Failure> {
    args.check_only(&[])?;
    if args.positionals.len() > 1 {
        return Err(Failure::Usage("commands takes at most one ID".to_owned()));
    }
    match args.positionals.first() {
        None => print!("{}", commands::describe_all()),
        Some(id) => match commands::describe_one(id) {
            Some(text) => print!("{text}"),
            None => return Err(Failure::Usage(format!("unknown command {id}"))),
        },
    }
    Ok(())
}

fn parse_count(flag: &str, value: Option<String>) -> Result<usize, Failure> {
    let Some(text) = value else {
        return Err(Failure::Usage(format!("{flag} is required")));
    };
    match text.parse::<usize>() {
        Ok(n) if n > 0 => Ok(n),
        _ => Err(Failure::Usage(format!(
            "{flag} wants a count of at least 1"
        ))),
    }
}

fn cmd_bench(args: &Args) -> Result<(), Failure> {
    let Some(action) = args.positionals.first() else {
        return Err(Failure::Usage("bench wants setup or paste".to_owned()));
    };
    if args.positionals.len() != 1 {
        return Err(Failure::Usage("bench takes one action".to_owned()));
    }
    match action.as_str() {
        "setup" => {
            args.check_only(&["--parent", "--name", "--photos"])?;
            let parent = args
                .value("--parent")?
                .ok_or_else(|| Failure::Usage("--parent is required".to_owned()))?;
            let name = args
                .value("--name")?
                .ok_or_else(|| Failure::Usage("--name is required".to_owned()))?;
            let photos = parse_count("--photos", args.value("--photos")?)?;
            let report = bench::bench_setup(Path::new(&parent), &name, photos)?;
            println!(
                "bench setup: session {} database {} registered {} photos",
                report.root.display(),
                report.database.display(),
                report.registered
            );
            Ok(())
        }
        "paste" => {
            args.check_only(&["--session", "--photos", "--runs"])?;
            let session = args
                .value("--session")?
                .ok_or_else(|| Failure::Usage("--session is required".to_owned()))?;
            let photos = parse_count("--photos", args.value("--photos")?)?;
            let runs = match args.value("--runs")? {
                None => 3,
                Some(text) => parse_count("--runs", Some(text))?,
            };
            let forced = std::env::var_os(bench::BENCH_IGNORE_BUSY_ENV).is_some_and(|v| v == "1");
            let report = if forced {
                bench::bench_paste_with_probe(Path::new(&session), photos, runs, || None)?
            } else {
                bench::bench_paste(Path::new(&session), photos, runs)?
            };
            match report {
                bench::PasteReport::Measured {
                    runs_ms,
                    median_ms,
                    phases_ms,
                    phase_medians_ms,
                    events,
                    photos,
                    passed,
                } => {
                    for (round, ((ms, got), thirds)) in runs_ms
                        .iter()
                        .zip(events.iter())
                        .zip(phases_ms.iter())
                        .enumerate()
                    {
                        let &[read_ms, compute_ms, write_ms] = thirds;
                        println!(
                            "bench paste: round {}: {ms:.1}ms read={read_ms:.1} compute={compute_ms:.1} write={write_ms:.1} events={got}",
                            round + 1
                        );
                    }
                    let rounds: Vec<String> = events
                        .iter()
                        .map(std::string::ToString::to_string)
                        .collect();
                    let [median_read_ms, median_compute_ms, median_write_ms] = phase_medians_ms;
                    println!(
                        "bench paste: {photos} photos x {} runs: median {median_ms:.1}ms (read {median_read_ms:.1} compute {median_compute_ms:.1} write {median_write_ms:.1}) events=[{}] gate=1000ms {}",
                        runs_ms.len(),
                        rounds.join(","),
                        if passed { "PASS" } else { "FAIL" }
                    );
                    if passed {
                        Ok(())
                    } else {
                        Err(Failure::Check(format!(
                            "median {median_ms:.1}ms over the 1000ms gate"
                        )))
                    }
                }
                bench::PasteReport::Skipped { load_one, cpus } => {
                    println!(
                        "bench paste: UNRELIABLE (load {load_one:.2} on {cpus} cpus); skipping, neither pass nor fail"
                    );
                    Ok(())
                }
            }
        }
        other => Err(Failure::Usage(format!("unknown bench action {other}"))),
    }
}

fn cmd_run(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--file", "--photos", "--hold"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("run takes no positionals".to_owned()));
    }
    let file = args
        .value("--file")?
        .ok_or_else(|| Failure::Usage("--file is required".to_owned()))?;
    let photos = args.value("--photos")?.map(|list| {
        list.split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    });
    let hold = match args.value("--hold")? {
        None => 0,
        Some(text) => text
            .parse::<u64>()
            .map_err(|_| Failure::Usage("--hold wants seconds".to_owned()))?,
    };
    let mut print = |line: &str| {
        println!("{line}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
    };
    let report = commands::run_file(Path::new(&file), photos, hold, &mut print)?;
    if report.failed > 0 {
        return Err(Failure::Check(format!(
            "{} of {} lines failed",
            report.failed,
            report.lines.len()
        )));
    }
    Ok(())
}

/// Maps a single/session-call report to the process exit: any failed line is
/// a check failure, worded exactly like `cmd_run`.
fn finish_session_report(report: &commands::RunReport) -> Result<(), Failure> {
    if report.failed > 0 {
        return Err(Failure::Check(format!(
            "{} of {} lines failed",
            report.failed,
            report.lines.len()
        )));
    }
    Ok(())
}

/// Reads `--include-trash`: absent means the engine default (true), a bare
/// flag means true, otherwise an explicit boolean.
fn include_trash_opt(args: &Args) -> Result<Option<bool>, Failure> {
    if !args.present("--include-trash") {
        return Ok(None);
    }
    match args.value("--include-trash") {
        Ok(Some(text)) => match text.to_ascii_lowercase().as_str() {
            "true" => Ok(Some(true)),
            "false" => Ok(Some(false)),
            _ => Err(Failure::Usage(
                "--include-trash wants true or false".to_owned(),
            )),
        },
        Ok(None) => Ok(None),
        Err(_) => Ok(Some(true)),
    }
}

/// One required string flag.
fn required_flag(args: &Args, flag: &str) -> Result<String, Failure> {
    args.value(flag)?
        .ok_or_else(|| Failure::Usage(format!("{flag} is required")))
}

fn cmd_session(args: &Args) -> Result<(), Failure> {
    let Some(verb) = args.positionals.first() else {
        return Err(Failure::Usage(
            "session wants new/open/close/verify/backup/restore".to_owned(),
        ));
    };
    if args.positionals.len() != 1 {
        return Err(Failure::Usage("session takes one verb".to_owned()));
    }
    let mut print = |line: &str| {
        println!("{line}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
    };
    match verb.as_str() {
        "new" => {
            args.check_only(&["--name", "--parent"])?;
            let params = serde_json::json!({
                "name": required_flag(args, "--name")?,
                "parent": required_flag(args, "--parent")?,
            });
            let report = commands::run_single_call("session.new", params, &mut print)?;
            finish_session_report(&report)
        }
        "open" => {
            args.check_only(&["--path"])?;
            let params = serde_json::json!({"path": required_flag(args, "--path")?});
            let report = commands::run_single_call("session.open", params, &mut print)?;
            finish_session_report(&report)
        }
        "close" => {
            args.check_only(&["--path"])?;
            let path = required_flag(args, "--path")?;
            let (report, _) = commands::run_session_call(
                Path::new(&path),
                "session.close",
                serde_json::json!({}),
                &mut print,
            )?;
            finish_session_report(&report)
        }
        "verify" => {
            args.check_only(&["--path"])?;
            let path = required_flag(args, "--path")?;
            let (report, outcome) = commands::run_session_call(
                Path::new(&path),
                "session.verify",
                serde_json::json!({}),
                &mut print,
            )?;
            finish_session_report(&report)?;
            let errors = outcome.map_or(0, |value| commands::count_error_findings(&value));
            if errors > 0 {
                return Err(Failure::Check(format!(
                    "session verify reported {errors} error-severity finding{}",
                    if errors == 1 { "" } else { "s" }
                )));
            }
            Ok(())
        }
        "backup" => {
            args.check_only(&["--path", "--dest", "--include-trash"])?;
            let path = required_flag(args, "--path")?;
            let dest = required_flag(args, "--dest")?;
            let mut params = serde_json::json!({"dest": dest});
            if let Some(include_trash) = include_trash_opt(args)? {
                params["include_trash"] = serde_json::json!(include_trash);
            }
            let (report, _) =
                commands::run_session_call(Path::new(&path), "session.backup", params, &mut print)?;
            finish_session_report(&report)
        }
        "restore" => {
            args.check_only(&["--backup", "--dest"])?;
            let params = serde_json::json!({
                "backup": required_flag(args, "--backup")?,
                "dest": required_flag(args, "--dest")?,
            });
            let report = commands::run_single_call("session.restore", params, &mut print)?;
            finish_session_report(&report)
        }
        other => Err(Failure::Usage(format!("unknown session verb {other}"))),
    }
}

fn cmd_template(args: &Args) -> Result<(), Failure> {
    let Some(verb) = args.positionals.first() else {
        return Err(Failure::Usage("template wants save".to_owned()));
    };
    if args.positionals.len() != 1 {
        return Err(Failure::Usage("template takes one verb".to_owned()));
    }
    if verb != "save" {
        return Err(Failure::Usage(format!("unknown template verb {verb}")));
    }
    args.check_only(&["--path", "--name"])?;
    let path = required_flag(args, "--path")?;
    let params = serde_json::json!({"name": required_flag(args, "--name")?});
    let mut print = |line: &str| {
        println!("{line}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
    };
    let (report, _) =
        commands::run_session_call(Path::new(&path), "template.save", params, &mut print)?;
    finish_session_report(&report)
}

fn cmd_render_demo(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--size"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage(
            "render-demo takes no positionals".to_owned(),
        ));
    }
    let size = match args.value("--size")? {
        None => 256,
        Some(text) => text
            .parse::<u32>()
            .map_err(|_| Failure::Usage("--size wants pixels".to_owned()))?,
    };
    let mut print = |line: &str| {
        println!("{line}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
    };
    render_demo::render_demo(size, &mut print)?;
    Ok(())
}

fn cmd_display_demo(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--size"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage(
            "display-demo takes no positionals".to_owned(),
        ));
    }
    let size = match args.value("--size")? {
        None => 96,
        Some(text) => text
            .parse::<u32>()
            .map_err(|_| Failure::Usage("--size wants pixels".to_owned()))?,
    };
    let mut print = |line: &str| {
        println!("{line}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
    };
    display_demo::display_demo(size, &mut print)?;
    Ok(())
}

fn cmd_stream_demo(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--only", "--mp"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage(
            "stream-demo takes no positionals".to_owned(),
        ));
    }
    let mp = match args.value("--mp")? {
        None => 120,
        Some(text) => text
            .parse::<u32>()
            .map_err(|_| Failure::Usage("--mp wants megapixels".to_owned()))?,
    };
    let only = match args.value("--only")? {
        None => None,
        Some(text) if text == "strip" => Some(stream_demo::StreamOnly::Strip),
        Some(text) if text == "block" => Some(stream_demo::StreamOnly::Block),
        Some(_) => {
            return Err(Failure::Usage("--only wants strip or block".to_owned()));
        }
    };
    let mut print = |line: &str| {
        println!("{line}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
    };
    stream_demo::stream_demo(mp, only, &mut print)?;
    Ok(())
}

fn cmd_develop_probe(args: &Args) -> Result<(), Failure> {
    args.check_only(&[
        "--input",
        "--out",
        "--with-gamma",
        "--with-lens",
        "--flip",
        "--crop",
        "--ashift",
        "--rgbcurve",
        "--rgblevels",
        "--tonecurve",
        "--exposure",
        "--blend",
        "--mask-circle",
        "--mask-gradient",
        "--mask-ellipse",
        "--mask-path",
        "--mask-parametric",
        "--mask-op",
        "--mask-invert-output",
        "--mask-opacity",
    ])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage(
            "develop-probe takes no positionals".to_owned(),
        ));
    }
    let input = args
        .value("--input")?
        .ok_or_else(|| Failure::Usage("--input <RAW> is required".to_owned()))?;
    let out = args
        .value("--out")?
        .ok_or_else(|| Failure::Usage("--out <PNG> is required".to_owned()))?;
    let flip = flip_opt(args)?;
    let crop = crop_opt(args)?;
    let ashift = match args.value("--ashift")? {
        None => None,
        Some(text) => Some(parse_ashift(&text)?),
    };
    let rgbcurve = match args.value("--rgbcurve")? {
        None => None,
        Some(text) => Some(parse_rgbcurve(&text)?),
    };
    let rgblevels = match args.value("--rgblevels")? {
        None => None,
        Some(text) => Some(parse_rgblevels(&text)?),
    };
    let tonecurve = tonecurve_opt(args)?;
    let exposure = exposure_opt(args)?;
    let blends = blends_opt(args)?;
    let mask = mask_opt(args)?;
    develop_probe::run(&develop_probe::ProbeRequest {
        input: PathBuf::from(input),
        out: PathBuf::from(out),
        with_gamma: args.present("--with-gamma"),
        with_lens: args.present("--with-lens"),
        flip,
        crop,
        ashift,
        rgbcurve,
        rgblevels,
        tonecurve,
        exposure,
        blends,
        mask,
    })?;
    Ok(())
}

/// Reads the optional `--exposure` flag (split out so `cmd_develop_probe`
/// stays under the line-count lint).
fn exposure_opt(args: &Args) -> Result<Option<f32>, Failure> {
    match args.value("--exposure")? {
        None => Ok(None),
        Some(text) => {
            let ev: f32 = text
                .parse()
                .map_err(|_| Failure::Usage("--exposure wants EV".to_owned()))?;
            if !ev.is_finite() {
                return Err(Failure::Usage("--exposure wants EV".to_owned()));
            }
            Ok(Some(ev))
        }
    }
}

/// Reads the repeatable `--blend` flag (split out so `cmd_develop_probe`
/// stays under the line-count lint).
fn blends_opt(args: &Args) -> Result<Vec<(String, f64, BlendMode)>, Failure> {
    let mut blends = Vec::new();
    for text in args.values("--blend")? {
        blends.push(parse_blend(&text)?);
    }
    Ok(blends)
}

/// Reads the optional `--flip` flag (split out so `cmd_develop_probe`
/// stays under the line-count lint).
fn flip_opt(args: &Args) -> Result<Option<u32>, Failure> {
    match args.value("--flip")? {
        None => Ok(None),
        Some(text) => {
            let bits = text
                .parse::<u32>()
                .map_err(|_| Failure::Usage("--flip wants 0..=7".to_owned()))?;
            if bits > 7 {
                return Err(Failure::Usage("--flip wants 0..=7".to_owned()));
            }
            Ok(Some(bits))
        }
    }
}

/// Reads the optional `--crop` flag (split out so `cmd_develop_probe`
/// stays under the line-count lint).
fn crop_opt(args: &Args) -> Result<Option<xmp::CropParams>, Failure> {
    match args.value("--crop")? {
        None => Ok(None),
        Some(text) => {
            let parts: Vec<&str> = text.split(',').collect();
            if parts.len() != 4 && parts.len() != 6 {
                return Err(Failure::Usage("--crop wants CX,CY,CW,CH[,N,D]".to_owned()));
            }
            let edges: Vec<f32> = parts[..4]
                .iter()
                .map(|part| {
                    part.parse::<f32>()
                        .map_err(|_| Failure::Usage("--crop wants CX,CY,CW,CH[,N,D]".to_owned()))
                })
                .collect::<Result<_, _>>()?;
            let (ratio_n, ratio_d) = if parts.len() == 6 {
                let pair: Vec<i32> = parts[4..]
                    .iter()
                    .map(|part| {
                        part.parse::<i32>().map_err(|_| {
                            Failure::Usage("--crop wants CX,CY,CW,CH[,N,D]".to_owned())
                        })
                    })
                    .collect::<Result<_, _>>()?;
                (pair[0], pair[1])
            } else {
                (-1, -1)
            };
            Ok(Some(xmp::CropParams {
                cx: edges[0],
                cy: edges[1],
                cw: edges[2],
                ch: edges[3],
                ratio_n,
                ratio_d,
            }))
        }
    }
}

/// Parses `--rgbcurve R;G;B;T;A;P[;C]`: three `x:y,...` node groups, three
/// comma-separated spline codes, autoscale, preservation, and the optional
/// middle-grey switch.
fn parse_rgbcurve(text: &str) -> Result<xmp::RgbCurveParams, Failure> {
    let usage = || Failure::Usage("--rgbcurve wants R;G;B;T;A;P[;C]".to_owned());
    let parts: Vec<&str> = text.split(';').collect();
    if parts.len() != 6 && parts.len() != 7 {
        return Err(usage());
    }
    let mut nodes = [[[0.0f32; 2]; 20]; 3];
    let mut num = [0i32; 3];
    for (ch, group) in parts[..3].iter().enumerate() {
        let mut count = 0;
        for pair in group.split(',') {
            let xy: Vec<&str> = pair.split(':').collect();
            if xy.len() != 2 {
                return Err(usage());
            }
            let x: f32 = xy[0].parse().map_err(|_| usage())?;
            let y: f32 = xy[1].parse().map_err(|_| usage())?;
            if !x.is_finite() || !y.is_finite() {
                return Err(usage());
            }
            if count >= 20 {
                return Err(usage());
            }
            nodes[ch][count] = [x, y];
            count += 1;
        }
        if count == 0 {
            return Err(usage());
        }
        num[ch] = i32::try_from(count).map_err(|_| usage())?;
    }
    let mut types = [0i32; 3];
    let codes: Vec<&str> = parts[3].split(',').collect();
    if codes.len() != 3 {
        return Err(usage());
    }
    for (ch, code) in codes.iter().enumerate() {
        let parsed: i32 = code.parse().map_err(|_| usage())?;
        if !(0..=2).contains(&parsed) {
            return Err(usage());
        }
        types[ch] = parsed;
    }
    let autoscale: i32 = parts[4].parse().map_err(|_| usage())?;
    if autoscale != 0 && autoscale != 1 {
        return Err(usage());
    }
    let preserve: i32 = parts[5].parse().map_err(|_| usage())?;
    if !(0..=6).contains(&preserve) {
        return Err(usage());
    }
    let compensate: i32 = if parts.len() == 7 {
        let parsed: i32 = parts[6].parse().map_err(|_| usage())?;
        if parsed != 0 && parsed != 1 {
            return Err(usage());
        }
        parsed
    } else {
        0
    };
    Ok(xmp::RgbCurveParams {
        nodes,
        num,
        types,
        autoscale,
        compensate,
        preserve,
    })
}

/// Parses `--rgblevels MODE;TRIPLET[;TRIPLET;TRIPLET];P`: `LINK` (one
/// `black,grey,white` triplet) or `IND` (three triplets), then the
/// preservation code 0..=6. Every lane must be finite, black strictly below
/// white, grey inside the closed range (the settings-layer refusal; the
/// module commit itself never refuses, like upstream).
fn parse_rgblevels(text: &str) -> Result<xmp::RgbLevelsParams, Failure> {
    let usage = || Failure::Usage("--rgblevels wants MODE;TRIPLET[;TRIPLET;TRIPLET];P".to_owned());
    let parts: Vec<&str> = text.split(';').collect();
    let linked = match parts.first().map(|mode| mode.to_ascii_uppercase()) {
        Some(mode) if mode == "LINK" => true,
        Some(mode) if mode == "IND" => false,
        _ => return Err(usage()),
    };
    let want = if linked { 3 } else { 5 };
    if parts.len() != want {
        return Err(usage());
    }
    let mut levels = [[0.0f32; 3]; 3];
    let groups = if linked { 1 } else { 3 };
    for (ch, group) in parts[1..=groups].iter().enumerate() {
        let lanes: Vec<&str> = group.split(',').collect();
        if lanes.len() != 3 {
            return Err(usage());
        }
        for (k, lane) in lanes.iter().enumerate() {
            let value: f32 = lane.parse().map_err(|_| usage())?;
            if !value.is_finite() {
                return Err(usage());
            }
            levels[ch][k] = value;
        }
        if !(levels[ch][0] < levels[ch][2]
            && levels[ch][1] >= levels[ch][0]
            && levels[ch][1] <= levels[ch][2])
        {
            return Err(usage());
        }
    }
    if linked {
        levels[1] = levels[0];
        levels[2] = levels[0];
    }
    let preserve: i32 = parts[want - 1].parse().map_err(|_| usage())?;
    if !(0..=6).contains(&preserve) {
        return Err(usage());
    }
    Ok(xmp::RgbLevelsParams {
        autoscale: i32::from(!linked),
        preserve,
        levels,
    })
}

/// Reads the optional `--tonecurve` flag (split out so `cmd_develop_probe`
/// stays under the line-count lint).
fn tonecurve_opt(args: &Args) -> Result<Option<xmp::ToneCurveParams>, Failure> {
    match args.value("--tonecurve")? {
        None => Ok(None),
        Some(text) => parse_tonecurve(&text).map(Some),
    }
}

/// Parses `--tonecurve L;A;B;T;M;U;P`: three `x:y,...` node groups (one per
/// channel), three comma-separated spline codes, the mode 0..=3, the unbound
/// switch 0/1, and the preservation code 0..=6. Every lane must be finite;
/// empty groups, bad codes, and non-finite lanes are usage errors (the
/// commit layer maps unordered nodes to identity without failing, like
/// rgbcurve).
fn parse_tonecurve(text: &str) -> Result<xmp::ToneCurveParams, Failure> {
    let usage = || Failure::Usage("--tonecurve wants L;A;B;T;M;U;P".to_owned());
    let parts: Vec<&str> = text.split(';').collect();
    if parts.len() != 7 {
        return Err(usage());
    }
    let mut nodes = [[[0.0f32; 2]; 20]; 3];
    let mut num = [0i32; 3];
    for (ch, group) in parts[..3].iter().enumerate() {
        let mut count = 0;
        for pair in group.split(',') {
            let xy: Vec<&str> = pair.split(':').collect();
            if xy.len() != 2 {
                return Err(usage());
            }
            let x: f32 = xy[0].parse().map_err(|_| usage())?;
            let y: f32 = xy[1].parse().map_err(|_| usage())?;
            if !x.is_finite() || !y.is_finite() {
                return Err(usage());
            }
            if count >= 20 {
                return Err(usage());
            }
            nodes[ch][count] = [x, y];
            count += 1;
        }
        if count == 0 {
            return Err(usage());
        }
        num[ch] = i32::try_from(count).map_err(|_| usage())?;
    }
    let mut types = [0i32; 3];
    let codes: Vec<&str> = parts[3].split(',').collect();
    if codes.len() != 3 {
        return Err(usage());
    }
    for (ch, code) in codes.iter().enumerate() {
        let parsed: i32 = code.parse().map_err(|_| usage())?;
        if !(0..=2).contains(&parsed) {
            return Err(usage());
        }
        types[ch] = parsed;
    }
    let mode: i32 = parts[4].parse().map_err(|_| usage())?;
    if !(0..=3).contains(&mode) {
        return Err(usage());
    }
    let unbound: i32 = parts[5].parse().map_err(|_| usage())?;
    if unbound != 0 && unbound != 1 {
        return Err(usage());
    }
    let preserve: i32 = parts[6].parse().map_err(|_| usage())?;
    if !(0..=6).contains(&preserve) {
        return Err(usage());
    }
    Ok(xmp::ToneCurveParams {
        nodes,
        num,
        types,
        autoscale: mode,
        preset: 0,
        unbound,
        preserve,
    })
}

/// Reads the repeatable mask flags into one mask (drawn and/or parametric), in flag order.
/// The mask hangs on the single `--blend` module (see `apply_mask`); with no
/// mask flag the request carries `None`.
fn mask_opt(args: &Args) -> Result<Option<lightamer_blend::MaskSpec>, Failure> {
    let mut shapes = Vec::new();
    for (flag, text) in args.values_in_order(&[
        "--mask-circle",
        "--mask-gradient",
        "--mask-ellipse",
        "--mask-path",
        "--mask-parametric",
    ])? {
        shapes.push(match flag.as_str() {
            "--mask-circle" => parse_mask_circle(&text)?,
            "--mask-gradient" => parse_mask_gradient(&text)?,
            "--mask-ellipse" => parse_mask_ellipse(&text)?,
            "--mask-path" => parse_mask_path(&text)?,
            "--mask-parametric" => parse_mask_parametric(&text)?,
            _ => return Err(Failure::Usage("unknown mask flag".to_owned())),
        });
    }
    let group = mask_group_opt(args)?;
    if shapes.is_empty() {
        if group.is_some() {
            return Err(Failure::Usage(
                "--mask-op, --mask-invert-output and --mask-opacity need a --mask-* shape"
                    .to_owned(),
            ));
        }
        return Ok(None);
    }
    let mut spec = lightamer_blend::MaskSpec::new(shapes);
    if let Some(group) = group {
        spec.operator = group.operator;
        spec.invert_output = group.invert_output;
        spec.group_opacity = group.group_opacity;
    }
    spec.validate()
        .map_err(|_| Failure::Usage("--mask-* is not renderable".to_owned()))?;
    Ok(Some(spec))
}

/// The group-level mask settings, applied to the whole group.
struct MaskGroupOpts {
    operator: lightamer_blend::mask::MaskOperator,
    invert_output: bool,
    group_opacity: f32,
}

/// Reads `--mask-op` / `--mask-invert-output` / `--mask-opacity`; `None`
/// when none is given, so the group keeps its pre-B14-1c spelling.
fn mask_group_opt(args: &Args) -> Result<Option<MaskGroupOpts>, Failure> {
    let mut present = false;
    let mut operator = lightamer_blend::mask::MaskOperator::Maximum;
    let ops = args.values("--mask-op")?;
    if ops.len() > 1 {
        return Err(Failure::Usage(
            "--mask-op takes exactly one name".to_owned(),
        ));
    }
    if let Some(text) = ops.first() {
        present = true;
        // The accepted names are the enum's serialized names: one source,
        // no second spelling table here.
        operator = serde_json::from_value::<lightamer_blend::mask::MaskOperator>(
            serde_json::Value::String(text.clone()),
        )
        .map_err(|_| {
            Failure::Usage(format!(
                "--mask-op wants maximum, screen, minimum, product, sum, difference or \
                 exclusion, got {text}"
            ))
        })?;
    }
    let invert_output = args.present("--mask-invert-output");
    present |= invert_output;
    let mut group_opacity = 1.0f32;
    if let Some(text) = args.value("--mask-opacity")? {
        present = true;
        let opacity: f32 = text.parse().map_err(|_| {
            Failure::Usage("--mask-opacity wants a finite number in 0..1".to_owned())
        })?;
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(Failure::Usage(
                "--mask-opacity wants a finite number in 0..1".to_owned(),
            ));
        }
        group_opacity = opacity;
    }
    Ok(present.then_some(MaskGroupOpts {
        operator,
        invert_output,
        group_opacity,
    }))
}

fn mask_member(shape: lightamer_blend::mask::Shape) -> lightamer_blend::MaskShapeSettings {
    lightamer_blend::MaskShapeSettings {
        shape,
        opacity: 1.0,
        invert: false,
    }
}

/// Parses `--mask-circle CX,CY,R,B`: normalized center, radius and border.
fn parse_mask_circle(text: &str) -> Result<lightamer_blend::MaskShapeSettings, Failure> {
    let usage = || Failure::Usage("--mask-circle wants CX,CY,R,B".to_owned());
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != 4 {
        return Err(usage());
    }
    let value =
        |index: usize| -> Result<f32, Failure> { parts[index].parse().map_err(|_| usage()) };
    Ok(mask_member(lightamer_blend::mask::Shape::Circle(
        lightamer_blend::mask::CircleShape {
            center: [value(0)?, value(1)?],
            radius: value(2)?,
            border: value(3)?,
        },
    )))
}

/// Parses `--mask-gradient AX,AY,ROT,COMP,CURV,LINEAR` (`LINEAR` 0 or 1).
fn parse_mask_gradient(text: &str) -> Result<lightamer_blend::MaskShapeSettings, Failure> {
    let usage = || Failure::Usage("--mask-gradient wants AX,AY,ROT,COMP,CURV,LINEAR".to_owned());
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != 6 {
        return Err(usage());
    }
    let value =
        |index: usize| -> Result<f32, Failure> { parts[index].parse().map_err(|_| usage()) };
    let linear = match parts[5] {
        "0" => false,
        "1" => true,
        _ => return Err(usage()),
    };
    Ok(mask_member(lightamer_blend::mask::Shape::Gradient(
        lightamer_blend::mask::GradientShape {
            anchor: [value(0)?, value(1)?],
            rotation: value(2)?,
            compression: value(3)?,
            steepness: 1.0,
            curvature: value(4)?,
            linear,
        },
    )))
}

/// Parses `--mask-ellipse CX,CY,RX,RY,ROT,B,PROP` (`PROP` = 0 equidistant,
/// 1 proportional).
fn parse_mask_ellipse(text: &str) -> Result<lightamer_blend::MaskShapeSettings, Failure> {
    let usage = || Failure::Usage("--mask-ellipse wants CX,CY,RX,RY,ROT,B,PROP".to_owned());
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != 7 {
        return Err(usage());
    }
    let value =
        |index: usize| -> Result<f32, Failure> { parts[index].parse().map_err(|_| usage()) };
    let proportional = match parts[6] {
        "0" => false,
        "1" => true,
        _ => return Err(usage()),
    };
    Ok(mask_member(lightamer_blend::mask::Shape::Ellipse(
        lightamer_blend::mask::EllipseShape {
            center: [value(0)?, value(1)?],
            radius: [value(2)?, value(3)?],
            rotation: value(4)?,
            border: value(5)?,
            proportional,
        },
    )))
}

/// Parses `--mask-path NODES`: `;`-separated nodes, each `X,Y` (a sharp node
/// with zero feather) or `X,Y,C1X,C1Y,C2X,C2Y,B0,B1` (explicit incoming and
/// outgoing controls plus per-side feathers). Every node takes state
/// `NORMAL` (1); the renderer never reads it.
fn parse_mask_path(text: &str) -> Result<lightamer_blend::MaskShapeSettings, Failure> {
    let usage = || {
        Failure::Usage("--mask-path wants X,Y[;...] or X,Y,C1X,C1Y,C2X,C2Y,B0,B1[;...]".to_owned())
    };
    let mut nodes = Vec::new();
    for part in text.split(';') {
        let fields: Vec<&str> = part.split(',').collect();
        let mut values = Vec::with_capacity(fields.len());
        for field in fields {
            values.push(field.parse::<f32>().map_err(|_| usage())?);
        }
        nodes.push(match values.len() {
            2 => lightamer_blend::path::PathNode {
                corner: [values[0], values[1]],
                ctrl1: [values[0], values[1]],
                ctrl2: [values[0], values[1]],
                border: [0.0, 0.0],
                state: 1,
            },
            8 => lightamer_blend::path::PathNode {
                corner: [values[0], values[1]],
                ctrl1: [values[2], values[3]],
                ctrl2: [values[4], values[5]],
                border: [values[6], values[7]],
                state: 1,
            },
            _ => return Err(usage()),
        });
    }
    Ok(mask_member(lightamer_blend::mask::Shape::Path(
        lightamer_blend::mask::PathShape { nodes },
    )))
}

/// Parses `--mask-parametric RANGES`: `in:P0,P1,P2,P3` and/or
/// `out:P0,P1,P2,P3`, `;`-joined, at least one range. The four numbers are
/// finite L/100 fractions; the upstream slider order is not enforced (the
/// range function is piecewise, so every order has a value), and a repeated
/// side takes its last value. The active bit follows the panel's own rule
/// (`blend_gui.c:14681-14685`): a range still reading `{0, 0, 1, 1}` leaves
/// it clear.
#[expect(clippy::float_cmp)] // upstream's exact-slider test (`p1 == 0 && p2 == 1`)
fn parse_mask_parametric(text: &str) -> Result<lightamer_blend::MaskShapeSettings, Failure> {
    let usage =
        || Failure::Usage("--mask-parametric wants in:P0,P1,P2,P3[;out:P0,P1,P2,P3]".to_owned());
    let mut input: Option<[f32; 4]> = None;
    let mut output: Option<[f32; 4]> = None;
    for part in text.split(';') {
        let (side, values) = part.split_once(':').ok_or_else(usage)?;
        let fields: Vec<&str> = values.split(',').collect();
        if fields.len() != 4 {
            return Err(usage());
        }
        let mut range = [0.0f32; 4];
        for (slot, field) in fields.iter().enumerate() {
            range[slot] = field.parse().map_err(|_| usage())?;
            if !range[slot].is_finite() {
                return Err(usage());
            }
        }
        match side {
            "in" => input = Some(range),
            "out" => output = Some(range),
            _ => return Err(usage()),
        }
    }
    if input.is_none() && output.is_none() {
        return Err(usage());
    }
    // Every channel keeps the module default {0, 0, 1, 1}; the Lab channel
    // table puts the L pair at slots 0 and 4, four floats each.
    let mut parameters = [0.0f32; 64];
    for channel in parameters.as_chunks_mut::<4>().0 {
        *channel = [0.0, 0.0, 1.0, 1.0];
    }
    let mut blendif = 0u32;
    for (range, channel, bit) in [(input, 0usize, 1u32), (output, 4usize, 1 << 4)] {
        let Some(range) = range else { continue };
        parameters[4 * channel..4 * channel + 4].copy_from_slice(&range);
        if !(range[1] == 0.0 && range[2] == 1.0) {
            blendif |= bit;
        }
    }
    Ok(mask_member(lightamer_blend::mask::Shape::Parametric(
        lightamer_blend::mask::ParametricShape {
            blendif,
            parameters,
            boost: [0.0; 16],
            colorspace: lightamer_blend::mask::ParametricColorspace::Lab,
            channel: 0,
            in_out: 0,
            disabled: 0,
        },
    )))
}

/// The legal `--blend` mode names, computed from [`BlendMode::ALL`]: the
/// enum's serde spelling is the single source, no table lives here.
fn blend_mode_names() -> String {
    BlendMode::ALL
        .iter()
        .filter_map(|mode| match serde_json::to_value(mode) {
            Ok(serde_json::Value::String(name)) => Some(name),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parses `--blend MOD:OPACITY[:MODE]`: the module id, a 0–100 opacity in
/// percent and an optional blend-mode wire name (default normal2).
/// Repeatable; repeats name the last opacity and mode (last-wins).
fn parse_blend(text: &str) -> Result<(String, f64, BlendMode), Failure> {
    let usage = || Failure::Usage("--blend wants MOD:OPACITY[:MODE]".to_owned());
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return Err(usage());
    }
    let module = parts[0];
    if module.is_empty() {
        return Err(usage());
    }
    let opacity: f64 = parts[1].parse().map_err(|_| usage())?;
    if !(0.0..=100.0).contains(&opacity) {
        return Err(usage());
    }
    let mode = match parts.get(2) {
        None => BlendMode::Normal2,
        Some(name) => {
            serde_json::from_value::<BlendMode>(serde_json::Value::String((*name).to_owned()))
                .map_err(|_| {
                    Failure::Usage(format!(
                        "--blend mode must be one of: {}",
                        blend_mode_names()
                    ))
                })?
        }
    };
    Ok((module.to_owned(), opacity, mode))
}

/// Parses `--ashift R,LV,LH,SHEAR,F,CF,ORTHO,ASPECT,MODE,CL,CR,CT,CB`.
fn parse_ashift(text: &str) -> Result<xmp::AshiftParams, Failure> {
    let usage = || {
        Failure::Usage("--ashift wants R,LV,LH,SHEAR,F,CF,ORTHO,ASPECT,MODE,CL,CR,CT,CB".to_owned())
    };
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != 13 {
        return Err(usage());
    }
    let value =
        |index: usize| -> Result<f32, Failure> { parts[index].parse::<f32>().map_err(|_| usage()) };
    let mode = parts[8].parse::<i32>().map_err(|_| usage())?;
    let params = xmp::AshiftParams {
        rotation: value(0)?,
        lensshift_v: value(1)?,
        lensshift_h: value(2)?,
        shear: value(3)?,
        f_length: value(4)?,
        crop_factor: value(5)?,
        orthocorr: value(6)?,
        aspect: value(7)?,
        mode,
        cl: value(9)?,
        cr: value(10)?,
        ct: value(11)?,
        cb: value(12)?,
    };
    for cell in [
        params.rotation,
        params.lensshift_v,
        params.lensshift_h,
        params.shear,
        params.f_length,
        params.crop_factor,
        params.orthocorr,
        params.aspect,
        params.cl,
        params.cr,
        params.ct,
        params.cb,
    ] {
        if !cell.is_finite() {
            return Err(usage());
        }
    }
    Ok(params)
}

fn cmd_ca_demo(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--input", "--out", "--crop", "--size"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("ca-demo takes no positionals".to_owned()));
    }
    let input = args
        .value("--input")?
        .ok_or_else(|| Failure::Usage("--input <RAW> is required".to_owned()))?;
    let out = args
        .value("--out")?
        .ok_or_else(|| Failure::Usage("--out <DIR> is required".to_owned()))?;
    let size = match args.value("--size")? {
        None => 400,
        Some(text) => text
            .parse::<u32>()
            .map_err(|_| Failure::Usage("--size wants pixels".to_owned()))?,
    };
    if size == 0 {
        return Err(Failure::Usage("--size wants pixels".to_owned()));
    }
    let crop = match args.value("--crop")? {
        None => None,
        Some(text) => {
            let parts: Vec<&str> = text.split(',').collect();
            if parts.len() != 4 {
                return Err(Failure::Usage("--crop wants X,Y,W,H".to_owned()));
            }
            let mut nums = [0u32; 4];
            for (slot, part) in nums.iter_mut().zip(parts) {
                *slot = part
                    .parse::<u32>()
                    .map_err(|_| Failure::Usage("--crop wants X,Y,W,H".to_owned()))?;
            }
            Some((nums[0], nums[1], nums[2], nums[3]))
        }
    };
    ca_demo::run(&ca_demo::CaRequest {
        input: PathBuf::from(input),
        out_dir: PathBuf::from(out),
        crop,
        size,
    })?;
    Ok(())
}

fn cmd_lens_demo(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--input", "--out"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("lens-demo takes no positionals".to_owned()));
    }
    let input = args
        .value("--input")?
        .ok_or_else(|| Failure::Usage("--input <RAW> is required".to_owned()))?;
    let out = args
        .value("--out")?
        .ok_or_else(|| Failure::Usage("--out <DIR> is required".to_owned()))?;
    lens_demo::run(&lens_demo::LensRequest {
        input: PathBuf::from(input),
        out_dir: PathBuf::from(out),
    })?;
    Ok(())
}

fn cmd_crop_demo(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--input", "--out"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("crop-demo takes no positionals".to_owned()));
    }
    let input = args
        .value("--input")?
        .ok_or_else(|| Failure::Usage("--input <RAW> is required".to_owned()))?;
    let out = args
        .value("--out")?
        .ok_or_else(|| Failure::Usage("--out <DIR> is required".to_owned()))?;
    crop_demo::run(&crop_demo::CropRequest {
        input: PathBuf::from(input),
        out_dir: PathBuf::from(out),
    })?;
    Ok(())
}

fn cmd_ashift_demo(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--input", "--out", "--evidence"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage(
            "ashift-demo takes no positionals".to_owned(),
        ));
    }
    let input = args
        .value("--input")?
        .ok_or_else(|| Failure::Usage("--input <RAW> is required".to_owned()))?;
    let out = args
        .value("--out")?
        .ok_or_else(|| Failure::Usage("--out <DIR> is required".to_owned()))?;
    ashift_demo::run(&ashift_demo::AshiftRequest {
        input: PathBuf::from(input),
        out_dir: PathBuf::from(out),
        evidence_dir: args.value("--evidence")?.map(PathBuf::from),
    })?;
    Ok(())
}

fn cmd_curve_demo(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--input", "--out", "--evidence"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("curve-demo takes no positionals".to_owned()));
    }
    let input = args
        .value("--input")?
        .ok_or_else(|| Failure::Usage("--input <RAW> is required".to_owned()))?;
    let out = args
        .value("--out")?
        .ok_or_else(|| Failure::Usage("--out <DIR> is required".to_owned()))?;
    curve_demo::run(&curve_demo::CurveRequest {
        input: PathBuf::from(input),
        out_dir: PathBuf::from(out),
        evidence_dir: args.value("--evidence")?.map(PathBuf::from),
    })?;
    Ok(())
}

fn cmd_blend_demo(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--input", "--out", "--evidence"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("blend-demo takes no positionals".to_owned()));
    }
    let input = args
        .value("--input")?
        .ok_or_else(|| Failure::Usage("--input <RAW> is required".to_owned()))?;
    let out = args
        .value("--out")?
        .ok_or_else(|| Failure::Usage("--out <DIR> is required".to_owned()))?;
    blend_demo::run(&blend_demo::BlendRequest {
        input: PathBuf::from(input),
        out_dir: PathBuf::from(out),
        evidence_dir: args.value("--evidence")?.map(PathBuf::from),
    })?;
    Ok(())
}

fn cmd_mask_demo(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--input", "--out", "--evidence"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("mask-demo takes no positionals".to_owned()));
    }
    let input = args
        .value("--input")?
        .ok_or_else(|| Failure::Usage("--input <RAW> is required".to_owned()))?;
    let out = args
        .value("--out")?
        .ok_or_else(|| Failure::Usage("--out <DIR> is required".to_owned()))?;
    mask_demo::run(&mask_demo::MaskRequest {
        input: PathBuf::from(input),
        out_dir: PathBuf::from(out),
        evidence_dir: args.value("--evidence")?.map(PathBuf::from),
    })?;
    Ok(())
}

fn cmd_decode(args: &Args) -> Result<(), Failure> {
    args.check_only(&["--dump", "--thumb", "--repeat"])?;
    if !args.positionals.is_empty() {
        return Err(Failure::Usage("decode takes no positionals".to_owned()));
    }
    let dump = args
        .value("--dump")?
        .ok_or_else(|| Failure::Usage("--dump <file> is required".to_owned()))?;
    let repeat = match args.value("--repeat")? {
        None => 1,
        Some(text) => text
            .parse::<usize>()
            .map_err(|_| Failure::Usage("--repeat wants 1..=16".to_owned()))?,
    };
    if !(1..=16).contains(&repeat) {
        return Err(Failure::Usage("--repeat wants 1..=16".to_owned()));
    }
    let thumb = args.value("--thumb")?.map(PathBuf::from);
    decode::dump(&decode::DumpRequest {
        file: PathBuf::from(dump),
        thumb,
        repeat,
    })?;
    Ok(())
}
fn run(raw: &[String]) -> Result<(), Failure> {
    if raw.is_empty() {
        return Err(Failure::Usage("want a subcommand (try help)".to_owned()));
    }
    let (sub, rest) = raw.split_at(1);
    match sub[0].as_str() {
        "fetch" => cmd_fetch(&split_args(rest)),
        "render" => cmd_render(&split_args(rest)),
        "cmp" => cmd_cmp(&split_args(rest)),
        "emit-xmp" => cmd_emit_xmp(&split_args(rest)),
        "selftest" => cmd_selftest(&split_args(rest)),
        "capabilities" => cmd_capabilities(&split_args(rest)),
        "commands" => cmd_commands(&split_args(rest)),
        "run" => cmd_run(&split_args(rest)),
        "session" => cmd_session(&split_args(rest)),
        "template" => cmd_template(&split_args(rest)),
        "bench" => cmd_bench(&split_args(rest)),
        "render-demo" => cmd_render_demo(&split_args(rest)),
        "display-demo" => cmd_display_demo(&split_args(rest)),
        "stream-demo" => cmd_stream_demo(&split_args(rest)),
        "decode" => cmd_decode(&split_args(rest)),
        "develop-probe" => cmd_develop_probe(&split_args(rest)),
        "ca-demo" => cmd_ca_demo(&split_args(rest)),
        "lens-demo" => cmd_lens_demo(&split_args(rest)),
        "crop-demo" => cmd_crop_demo(&split_args(rest)),
        "ashift-demo" => cmd_ashift_demo(&split_args(rest)),
        "curve-demo" => cmd_curve_demo(&split_args(rest)),
        "blend-demo" => cmd_blend_demo(&split_args(rest)),
        "mask-demo" => cmd_mask_demo(&split_args(rest)),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        "version" | "--version" => {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        other => Err(Failure::Usage(format!("unknown subcommand {other}"))),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Check(msg)) => {
            eprint!("lightamer-cli: check failed: {msg}");
            if !msg.ends_with('\n') {
                eprintln!();
            }
            ExitCode::from(1)
        }
        Err(Failure::Usage(msg)) => {
            eprintln!("lightamer-cli: error: {msg}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Args, BlendMode, Failure, blends_opt, exposure_opt, mask_opt, parse_blend};

    fn args(flags: &[(&str, Option<&str>)]) -> Args {
        Args {
            flags: flags
                .iter()
                .map(|&(key, value)| (key.to_owned(), value.map(ToOwned::to_owned)))
                .collect(),
            positionals: Vec::new(),
        }
    }

    fn ok<T>(result: Result<T, Failure>) -> T {
        match result {
            Ok(value) => value,
            Err(Failure::Usage(msg)) => panic!("unexpected usage error: {msg}"),
            Err(Failure::Check(msg)) => panic!("unexpected check error: {msg}"),
        }
    }

    fn assert_usage<T>(result: Result<T, Failure>) {
        match result {
            Err(Failure::Usage(_)) => {}
            Err(Failure::Check(msg)) => panic!("expected usage error, got check: {msg}"),
            Ok(_) => panic!("expected usage error, got Ok"),
        }
    }

    #[test]
    fn parse_blend_accepts_percentages() {
        assert_eq!(
            ok(parse_blend("exposure:0")),
            ("exposure".to_owned(), 0.0, BlendMode::Normal2)
        );
        assert_eq!(
            ok(parse_blend("exposure:50")),
            ("exposure".to_owned(), 50.0, BlendMode::Normal2)
        );
        assert_eq!(
            ok(parse_blend("tonecurve:100")),
            ("tonecurve".to_owned(), 100.0, BlendMode::Normal2)
        );
        assert_eq!(
            ok(parse_blend("exposure:12.5")),
            ("exposure".to_owned(), 12.5, BlendMode::Normal2)
        );
    }

    /// Every serde wire name parses; an unknown one is a usage error whose
    /// message lists the twelve legal names.
    #[test]
    fn parse_blend_takes_an_optional_mode() {
        for mode in BlendMode::ALL {
            let name = match serde_json::to_value(mode) {
                Ok(serde_json::Value::String(name)) => name,
                other => format!("unexpected wire form: {other:?}"),
            };
            assert_eq!(
                ok(parse_blend(&format!("exposure:50:{name}"))),
                ("exposure".to_owned(), 50.0, mode),
                "{name}"
            );
        }
        for text in [
            "exposure:50:Screen",
            "exposure:50:soft_light",
            "exposure:50:",
        ] {
            match parse_blend(text) {
                Err(Failure::Usage(message)) => {
                    assert!(message.contains("normal2"), "{text}: {message}");
                    assert!(message.contains("softlight"), "{text}: {message}");
                }
                Err(Failure::Check(_)) | Ok(_) => panic!("{text}: expected a usage error"),
            }
        }
        // Four segments are a usage error, as is a mode without a module.
        assert_usage(parse_blend("exposure:50:multiply:extra"));
        assert_usage(parse_blend(":50:multiply"));
    }

    /// The spellings pinned by the history crate's snapshot test used to be
    /// written out there; they live here because the four core crates must
    /// not hold a literal naming a baseline module (`overlay`), and these
    /// names are the `--blend` flag's user-facing surface.
    #[test]
    fn blend_mode_wire_names_are_pinned() {
        let names = [
            "normal2",
            "average",
            "difference2",
            "bounded",
            "lighten",
            "darken",
            "screen",
            "multiply",
            "add",
            "subtract",
            "overlay",
            "softlight",
        ];
        assert_eq!(names.len(), BlendMode::ALL.len());
        for (i, mode) in BlendMode::ALL.into_iter().enumerate() {
            assert_eq!(
                serde_json::to_value(mode).unwrap(),
                serde_json::json!(names[i]),
                "{mode:?}"
            );
            assert_eq!(
                serde_json::from_value::<BlendMode>(serde_json::json!(names[i])).unwrap(),
                BlendMode::ALL[i],
                "{}",
                names[i]
            );
        }
    }

    #[test]
    fn parse_blend_rejects_bad_forms() {
        for text in [
            "exposure",
            ":50",
            "exposure:x",
            "exposure:-1",
            "exposure:100.1",
            "exposure:NaN",
            "exposure:inf",
            "exposure:50:",
            "exposure:50:Screen",
            "exposure:50:soft_light",
            "exposure:50:multiply:extra",
        ] {
            assert_usage(parse_blend(text));
        }
    }

    #[test]
    fn exposure_flag_is_optional_and_finite() {
        assert_eq!(ok(exposure_opt(&args(&[]))), None);
        assert_eq!(
            ok(exposure_opt(&args(&[("--exposure", Some("-1.5"))]))),
            Some(-1.5)
        );
        assert_eq!(
            ok(exposure_opt(&args(&[("--exposure", Some("1.0"))]))),
            Some(1.0)
        );
        for text in ["NaN", "inf", "abc"] {
            assert_usage(exposure_opt(&args(&[("--exposure", Some(text))])));
        }
    }

    #[test]
    fn mask_shapes_keep_the_command_line_order() {
        use lightamer_blend::mask::Shape;
        let flags = args(&[
            ("--mask-gradient", Some("0.5,0.5,0,0.1,0,0")),
            ("--mask-circle", Some("0.5,0.5,0.2,0.05")),
            ("--mask-gradient", Some("0.4,0.6,10,0.2,0.1,1")),
        ]);
        let spec = ok(mask_opt(&flags)).expect("mask parses");
        let kinds: Vec<&str> = spec
            .shapes
            .iter()
            .map(|member| match &member.shape {
                Shape::Circle(_) => "circle",
                Shape::Gradient(_) => "gradient",
                Shape::Ellipse(_) => "ellipse",
                Shape::Path(_) => "path",
                Shape::Parametric(_) => "parametric",
            })
            .collect();
        assert_eq!(
            kinds,
            ["gradient", "circle", "gradient"],
            "flag order is kept"
        );
        assert!(ok(mask_opt(&args(&[]))).is_none(), "no flag, no mask");
    }

    /// The group flags ride the same spec: operator, output inversion and the
    /// group opacity, with the shape list untouched.
    #[test]
    fn mask_group_flags_read_the_group_settings() {
        use lightamer_blend::mask::MaskOperator;
        let flags = args(&[
            ("--mask-circle", Some("0.44,0.5,0.12,0.04")),
            ("--mask-ellipse", Some("0.56,0.5,0.12,0.08,20,0.04,0")),
            ("--mask-op", Some("difference")),
            ("--mask-invert-output", None),
            ("--mask-opacity", Some("0.6")),
        ]);
        let spec = ok(mask_opt(&flags)).expect("mask parses");
        assert_eq!(spec.operator, MaskOperator::Difference);
        assert!(spec.invert_output);
        assert_eq!(spec.group_opacity, 0.6);
        assert_eq!(spec.shapes.len(), 2, "the shapes are untouched");
    }

    /// Every operator name is its serialized name, and nothing else parses.
    #[test]
    fn mask_op_names_are_the_serialized_names() {
        use lightamer_blend::mask::MaskOperator;
        let shape = ("--mask-circle", Some("0.5,0.5,0.2,0.05"));
        for (name, operator) in [
            ("maximum", MaskOperator::Maximum),
            ("screen", MaskOperator::Screen),
            ("minimum", MaskOperator::Minimum),
            ("product", MaskOperator::Product),
            ("sum", MaskOperator::Sum),
            ("difference", MaskOperator::Difference),
            ("exclusion", MaskOperator::Exclusion),
        ] {
            let spec = ok(mask_opt(&args(&[shape, ("--mask-op", Some(name))]))).expect("operator");
            assert_eq!(spec.operator, operator, "{name}");
        }
        for name in ["Maximum", "max", "", "exclusion "] {
            assert_usage(mask_opt(&args(&[shape, ("--mask-op", Some(name))])));
        }
    }

    /// `--mask-op` twice cannot name one operator.
    #[test]
    fn mask_op_twice_is_a_usage_error() {
        assert_usage(mask_opt(&args(&[
            ("--mask-circle", Some("0.5,0.5,0.2,0.05")),
            ("--mask-op", Some("screen")),
            ("--mask-op", Some("sum")),
        ])));
    }

    /// Group settings without a shape describe nothing to fold.
    #[test]
    fn mask_group_settings_need_a_shape() {
        for flag in [
            ("--mask-op", Some("screen")),
            ("--mask-invert-output", None),
            ("--mask-opacity", Some("0.5")),
        ] {
            assert_usage(mask_opt(&args(&[flag])));
        }
    }

    /// The group opacity is a fraction: finite and inside 0..=1.
    #[test]
    fn mask_opacity_must_be_finite_and_in_range() {
        let shape = ("--mask-circle", Some("0.5,0.5,0.2,0.05"));
        for text in ["1.5", "-0.1", "NaN", "inf", "abc"] {
            assert_usage(mask_opt(&args(&[shape, ("--mask-opacity", Some(text))])));
        }
        for text in ["0", "1"] {
            let spec =
                ok(mask_opt(&args(&[shape, ("--mask-opacity", Some(text))]))).expect("range");
            assert_eq!(spec.group_opacity, text.parse::<f32>().expect("number"));
        }
    }

    /// An explicit `maximum` with default inversion and opacity must leave the
    /// mask byte for byte where the group without settings was: both the
    /// spec's serialized form and the XMP group marker.
    #[test]
    fn explicit_maximum_writes_the_same_bytes_as_no_group_flags() {
        let shape = ("--mask-circle", Some("0.5,0.5,0.2,0.05"));
        let explicit =
            ok(mask_opt(&args(&[shape, ("--mask-op", Some("maximum"))]))).expect("explicit");
        let implicit = ok(mask_opt(&args(&[shape]))).expect("implicit");
        assert_eq!(
            serde_json::to_vec(&explicit).expect("serialize explicit"),
            serde_json::to_vec(&implicit).expect("serialize implicit"),
            "explicit maximum must serialize identically to unset"
        );
        let marker = |spec: &lightamer_blend::MaskSpec| {
            lightamer_cli::xmp::MaskGroup {
                formid: 1,
                members: Vec::new(),
                operator: spec.operator,
                invert_output: spec.invert_output,
                group_opacity: spec.group_opacity,
            }
            .group_points_le()
        };
        assert_eq!(marker(&explicit), marker(&implicit), "marker bytes moved");
    }

    #[test]
    fn ellipse_mask_keeps_the_command_line_order_and_flags() {
        use super::parse_mask_ellipse;
        use lightamer_blend::mask::Shape;
        let flags = args(&[
            ("--mask-ellipse", Some("0.5,0.5,0.3,0.18,30,0.05,0")),
            ("--mask-circle", Some("0.5,0.5,0.2,0.05")),
            ("--mask-ellipse", Some("0.4,0.6,0.18,0.3,-20,0.05,1")),
        ]);
        let spec = ok(mask_opt(&flags)).expect("mask parses");
        let kinds: Vec<&str> = spec
            .shapes
            .iter()
            .map(|member| match &member.shape {
                Shape::Circle(_) => "circle",
                Shape::Gradient(_) => "gradient",
                Shape::Ellipse(_) => "ellipse",
                Shape::Path(_) => "path",
                Shape::Parametric(_) => "parametric",
            })
            .collect();
        assert_eq!(
            kinds,
            ["ellipse", "circle", "ellipse"],
            "flag order is kept"
        );
        match &spec.shapes[0].shape {
            Shape::Ellipse(ellipse) => {
                assert_eq!(ellipse.radius, [0.3, 0.18]);
                assert_eq!(ellipse.rotation, 30.0);
                assert!(!ellipse.proportional);
            }
            _ => panic!("first shape must be the ellipse"),
        }
        match &spec.shapes[2].shape {
            Shape::Ellipse(ellipse) => {
                assert_eq!(ellipse.radius, [0.18, 0.3]);
                assert!(ellipse.proportional);
            }
            _ => panic!("third shape must be the ellipse"),
        }
        for text in [
            "0.5,0.5,0.3,0.18,30,0.05",
            "0.5,0.5,0.3,0.18,30,0.05,2",
            "a,b,c,d,e,f,0",
        ] {
            assert_usage(parse_mask_ellipse(text));
        }
    }

    #[test]
    fn path_mask_parses_nodes_and_keeps_flag_order() {
        use super::parse_mask_path;
        use lightamer_blend::mask::Shape;
        let flags = args(&[
            ("--mask-path", Some("0.2,0.2;0.8,0.2;0.8,0.8;0.2,0.8")),
            ("--mask-circle", Some("0.5,0.5,0.2,0.05")),
            (
                "--mask-path",
                Some("0.5,0.15,0.5,0.15,0.6,0.2,0.01,0.02;0.85,0.75,0.8,0.7,0.85,0.75,0.02,0.01"),
            ),
        ]);
        let spec = ok(mask_opt(&flags)).expect("mask parses");
        let kinds: Vec<&str> = spec
            .shapes
            .iter()
            .map(|member| match &member.shape {
                Shape::Circle(_) => "circle",
                Shape::Gradient(_) => "gradient",
                Shape::Ellipse(_) => "ellipse",
                Shape::Path(_) => "path",
                Shape::Parametric(_) => "parametric",
            })
            .collect();
        assert_eq!(kinds, ["path", "circle", "path"], "flag order is kept");
        match &spec.shapes[0].shape {
            Shape::Path(path) => {
                assert_eq!(path.nodes.len(), 4);
                assert_eq!(path.nodes[0].corner, [0.2, 0.2]);
                assert_eq!(path.nodes[0].ctrl1, [0.2, 0.2]);
                assert_eq!(path.nodes[0].ctrl2, [0.2, 0.2]);
                assert_eq!(path.nodes[0].border, [0.0, 0.0]);
                assert_eq!(path.nodes[0].state, 1);
            }
            _ => panic!("first shape must be the path"),
        }
        match &spec.shapes[2].shape {
            Shape::Path(path) => {
                assert_eq!(path.nodes.len(), 2);
                assert_eq!(path.nodes[0].corner, [0.5, 0.15]);
                assert_eq!(path.nodes[0].ctrl1, [0.5, 0.15]);
                assert_eq!(path.nodes[0].ctrl2, [0.6, 0.2]);
                assert_eq!(path.nodes[0].border, [0.01, 0.02]);
                assert_eq!(path.nodes[1].border, [0.02, 0.01]);
                assert_eq!(path.nodes[1].state, 1);
            }
            _ => panic!("third shape must be the path"),
        }
        for text in [
            "0.5,0.5,0.2",
            "0.5,0.5,0.2,0.1,0.3",
            "0.2,0.2,0.1,0.2,0.3,0.4,0.01",
            "a,b",
            "0.5,x",
            "",
            "0.2,0.2;",
            ";",
            "0.2,0.2;;0.3,0.3",
        ] {
            assert_usage(parse_mask_path(text));
        }
    }

    #[test]
    fn parametric_mask_parses_ranges_and_keeps_flag_order() {
        use super::parse_mask_parametric;
        use lightamer_blend::mask::{ParametricColorspace, Shape};
        let flags = args(&[
            ("--mask-parametric", Some("in:0.4,0.6,1,1")),
            ("--mask-circle", Some("0.5,0.5,0.2,0.05")),
            ("--mask-parametric", Some("out:0,0,1,0.8;in:0.2,0.3,0.9,1")),
        ]);
        let spec = ok(mask_opt(&flags)).expect("mask parses");
        let kinds: Vec<&str> = spec
            .shapes
            .iter()
            .map(|member| match &member.shape {
                Shape::Circle(_) => "circle",
                Shape::Gradient(_) => "gradient",
                Shape::Ellipse(_) => "ellipse",
                Shape::Path(_) => "path",
                Shape::Parametric(_) => "parametric",
            })
            .collect();
        assert_eq!(
            kinds,
            ["parametric", "circle", "parametric"],
            "flag order is kept"
        );
        match &spec.shapes[0].shape {
            Shape::Parametric(parametric) => {
                assert_eq!(parametric.blendif, 1, "the L input bit is active");
                assert_eq!(&parametric.parameters[0..4], &[0.4, 0.6, 1.0, 1.0]);
                assert_eq!(
                    &parametric.parameters[4..8],
                    &[0.0, 0.0, 1.0, 1.0],
                    "an unused channel keeps the module default"
                );
                assert_eq!(parametric.boost, [0.0; 16]);
                assert_eq!(parametric.colorspace, ParametricColorspace::Lab);
                assert_eq!(parametric.channel, 0);
                assert_eq!(parametric.in_out, 0);
                assert_eq!(parametric.disabled, 0);
            }
            _ => panic!("first shape must be the parametric member"),
        }
        match &spec.shapes[2].shape {
            Shape::Parametric(parametric) => {
                // The input range 0.2/0.3/0.9/1 sets its bit; the output
                // range 0/0/1/0.8 still reads p1 == 0, p2 == 1, so the
                // panel's own rule leaves the output bit clear.
                assert_eq!(parametric.blendif, 1, "only the input side is active");
                assert_eq!(&parametric.parameters[0..4], &[0.2, 0.3, 0.9, 1.0]);
                assert_eq!(&parametric.parameters[16..20], &[0.0, 0.0, 1.0, 0.8]);
            }
            _ => panic!("third shape must be the parametric member"),
        }
        for text in [
            "",
            "in:",
            "in:0.1,0.2,0.3",
            "in:0.1,0.2,0.3,0.4,0.5",
            "x:0,0,1,1",
            "in:NaN,0,1,1",
            "in:inf,0,1,1",
            "in:0,0,1,1;out",
        ] {
            assert_usage(parse_mask_parametric(text));
        }
        // The same side repeated: the last range wins (the bits are computed
        // from the final range, not from each segment).
        let repeated = ok(mask_opt(&args(&[(
            "--mask-parametric",
            Some("in:0.9,1,1,1;in:0.4,0.6,1,1"),
        )])))
        .expect("mask parses");
        match &repeated.shapes[0].shape {
            Shape::Parametric(parametric) => {
                assert_eq!(&parametric.parameters[0..4], &[0.4, 0.6, 1.0, 1.0]);
                assert_eq!(parametric.blendif, 1, "the last range sets the bit");
            }
            _ => panic!("shape must be the parametric member"),
        }
    }

    #[test]
    fn blend_flag_keeps_every_occurrence_in_order() {
        assert_eq!(
            ok(blends_opt(&args(&[]))),
            Vec::<(String, f64, BlendMode)>::new()
        );
        let flags = args(&[
            ("--blend", Some("exposure:25")),
            ("--blend", Some("tonecurve:50:softlight")),
            ("--blend", Some("exposure:75:multiply")),
        ]);
        assert_eq!(
            ok(blends_opt(&flags)),
            vec![
                ("exposure".to_owned(), 25.0, BlendMode::Normal2),
                ("tonecurve".to_owned(), 50.0, BlendMode::SoftLight),
                ("exposure".to_owned(), 75.0, BlendMode::Multiply),
            ]
        );
        assert_usage(blends_opt(&args(&[("--blend", None)])));
    }

    /// The panel combo lists exactly the modes this wave ships, in the
    /// `ALL` order. `lightamer-iop-traits` cannot see the enum, so the count
    /// and the head label are asserted here, where both crates are in scope.
    #[test]
    fn blend_mode_combo_lists_every_mode() {
        use lightamer_iop_traits::{BLEND_CONTROLS, BLEND_MODE_KEY, Control};
        let combo = BLEND_CONTROLS
            .iter()
            .find_map(|control| match control {
                Control::Combo {
                    key,
                    options,
                    default,
                } if *key == BLEND_MODE_KEY => Some((*options, *default)),
                _ => None,
            })
            .expect("the panel carries the blend-mode combo");
        let (options, default) = combo;
        assert_eq!(options.len(), BlendMode::ALL.len());
        assert_eq!(options[0], "normal", "index 0 names normal2");
        assert_eq!(default, 0);
    }

    #[test]
    fn values_keeps_every_occurrence_and_rejects_a_bare_flag() {
        let flags = args(&[
            ("--blend", Some("a")),
            ("--other", Some("b")),
            ("--blend", Some("c")),
        ]);
        assert_eq!(
            ok(flags.values("--blend")),
            vec!["a".to_owned(), "c".to_owned()]
        );
        assert_eq!(ok(flags.values("--absent")), Vec::<String>::new());
        assert_usage(args(&[("--blend", None)]).values("--blend"));
    }
}
