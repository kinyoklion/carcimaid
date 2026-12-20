//! Compliance suite runner.
//!
//! For each corpus diagram, render with carcimaid and with the mermaid CLI
//! oracle, structurally diff the two SVGs, write artifacts, and print a summary.
//!
//! Usage:
//!   compliance [--corpus DIR] [--artifacts DIR] [--filter SUBSTR]
//!              [--tolerance N] [--no-oracle] [--reuse-oracle] [-v]
//!              [--baseline FILE] [--write-baseline FILE]
//!   compliance --print-oracle-image
//!
//! `--baseline FILE` checks every case against the recorded per-case diff
//! counts (see [`compliance::baseline`]) and exits non-zero if any case got
//! worse — or better without the baseline being updated. `--write-baseline
//! FILE` records this run's counts into FILE (only the cases this run
//! covered change).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use compliance::baseline::{self, Baseline, Outcome};
use compliance::{corpus, oracle::Oracle, svgdiff};

struct Args {
    corpus: PathBuf,
    artifacts: PathBuf,
    filter: Option<String>,
    tolerance: f64,
    use_oracle: bool,
    /// Reuse an existing `oracle.svg` in the artifacts dir instead of
    /// re-rendering it (the oracle is deterministic per input + mermaid
    /// version). Lets CI cache the slow oracle passes.
    reuse_oracle: bool,
    /// Check the run against this baseline file.
    baseline: Option<PathBuf>,
    /// Record the run's outcomes into this baseline file.
    write_baseline: Option<PathBuf>,
    verbose: bool,
}

impl Args {
    fn parse() -> Args {
        let mut a = Args {
            corpus: PathBuf::from("corpus"),
            artifacts: PathBuf::from("artifacts"),
            filter: None,
            tolerance: 1.0,
            use_oracle: true,
            reuse_oracle: false,
            baseline: None,
            write_baseline: None,
            verbose: false,
        };
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--corpus" => a.corpus = it.next().expect("--corpus needs a path").into(),
                "--artifacts" => a.artifacts = it.next().expect("--artifacts needs a path").into(),
                "--filter" => a.filter = it.next(),
                "--tolerance" => {
                    a.tolerance = it
                        .next()
                        .and_then(|s| s.parse().ok())
                        .expect("--tolerance N")
                }
                "--no-oracle" => a.use_oracle = false,
                "--reuse-oracle" => a.reuse_oracle = true,
                "--baseline" => {
                    a.baseline = Some(it.next().expect("--baseline needs a path").into())
                }
                "--write-baseline" => {
                    a.write_baseline =
                        Some(it.next().expect("--write-baseline needs a path").into())
                }
                "--print-oracle-image" => {
                    println!("{}", compliance::oracle::ORACLE_IMAGE);
                    std::process::exit(0);
                }
                "-v" | "--verbose" => a.verbose = true,
                other => {
                    eprintln!("unknown argument: {other}");
                }
            }
        }
        a
    }
}

fn main() -> ExitCode {
    let args = Args::parse();
    let cases = match corpus::discover(&args.corpus) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("failed to read corpus at {}: {e}", args.corpus.display());
            return ExitCode::FAILURE;
        }
    };
    let cases: Vec<_> = cases
        .into_iter()
        .filter(|c| args.filter.as_ref().is_none_or(|f| c.id.contains(f)))
        .collect();

    if cases.is_empty() {
        eprintln!("no corpus cases found under {}", args.corpus.display());
        return ExitCode::FAILURE;
    }

    let oracle = Oracle::default();
    let oracle_ready = args.use_oracle && oracle.is_available();
    if args.use_oracle && !oracle_ready {
        eprintln!(
            "warning: oracle image `{}` not available; rendering carcimaid only",
            oracle.image
        );
    }

    let opts = svgdiff::Options {
        numeric_tolerance: args.tolerance,
        ..Default::default()
    };

    // Baseline bookkeeping: diff counts are uncapped so a regression inside a
    // case that already has many differences still shows.
    let baseline_mode = args.baseline.is_some() || args.write_baseline.is_some();
    if baseline_mode && !oracle_ready && !args.reuse_oracle {
        eprintln!("error: a baseline needs the oracle, and it is not available");
        return ExitCode::FAILURE;
    }
    let uncapped = svgdiff::Options {
        max_differences: usize::MAX,
        ..opts.clone()
    };
    let covered: Vec<String> = cases.iter().map(|c| c.id.clone()).collect();
    let mut current = Baseline::default();

    let mut passed = 0usize;
    let mut compared = 0usize;
    let mut errored = 0usize;

    println!(
        "{:<40} {:>10} {:>8} {:>8}",
        "case", "tag-sim", "diffs", "result"
    );
    println!("{}", "-".repeat(70));

    for case in &cases {
        let out_dir = args.artifacts.join(&case.id);
        let _ = std::fs::create_dir_all(&out_dir);

        // Obtain the oracle reference first, independently of whether carcimaid
        // can render the case yet. This keeps the cached oracle SVGs complete:
        // when support for a new diagram type lands, its references are already
        // on hand instead of being missing from a cache keyed only on the corpus.
        //
        // Reuse a cached oracle.svg if present (deterministic output); this lets
        // CI restore the slow oracle passes from cache and skip docker entirely.
        let oracle_svg = out_dir.join("oracle.svg");
        let cached = if args.reuse_oracle {
            std::fs::read_to_string(&oracle_svg)
                .ok()
                .filter(|s| !s.trim().is_empty())
        } else {
            None
        };
        // When the oracle drew it: gantt charts read the clock (the today
        // marker, dates without a day), so carcimaid renders at the same time.
        let rendered_at_file = out_dir.join("oracle-rendered-at");
        let mut rendered_at = None;
        let reference: Result<Option<String>, String> = if let Some(svg) = cached {
            rendered_at = oracle_time(&rendered_at_file, &oracle_svg);
            Ok(Some(svg))
        } else if !oracle_ready {
            Ok(None)
        } else {
            let started = SystemTime::now();
            match oracle.render(&case.source, &out_dir.join("oracle")) {
                Ok(svg) => {
                    let _ = std::fs::write(&oracle_svg, &svg);
                    if let Ok(d) = started.duration_since(UNIX_EPOCH) {
                        let _ = std::fs::write(&rendered_at_file, d.as_millis().to_string());
                    }
                    rendered_at = Some(started);
                    Ok(Some(svg))
                }
                Err(e) => Err(e.to_string()),
            }
        };

        let options = carcimaid::RenderOptions {
            now: rendered_at,
            ..Default::default()
        };
        let ours = match carcimaid::render_to_svg_with(&case.source, &options) {
            Ok(svg) => svg,
            Err(e) => {
                println!(
                    "{:<40} {:>10} {:>8} {:>8}",
                    trunc(&case.id),
                    "-",
                    "-",
                    "ERR"
                );
                if args.verbose {
                    println!("    carcimaid error: {e}");
                }
                current.0.insert(case.id.clone(), Outcome::Error);
                errored += 1;
                continue;
            }
        };
        let _ = std::fs::write(out_dir.join("carcimaid.svg"), &ours);

        let reference = match reference {
            Ok(Some(svg)) => svg,
            Ok(None) => {
                println!(
                    "{:<40} {:>10} {:>8} {:>8}",
                    trunc(&case.id),
                    "-",
                    "-",
                    "ours"
                );
                continue;
            }
            Err(e) => {
                println!(
                    "{:<40} {:>10} {:>8} {:>8}",
                    trunc(&case.id),
                    "-",
                    "-",
                    "ORACLE-ERR"
                );
                if args.verbose {
                    println!("    {e}");
                }
                errored += 1;
                continue;
            }
        };

        let report = match (svgdiff::parse(&reference), svgdiff::parse(&ours)) {
            (Ok(r), Ok(c)) => {
                let report = svgdiff::compare(&r, &c, &opts);
                if baseline_mode {
                    let n = svgdiff::compare(&r, &c, &uncapped).differences.len();
                    current.0.insert(case.id.clone(), Outcome::Diffs(n));
                }
                report
            }
            _ => {
                println!(
                    "{:<40} {:>10} {:>8} {:>8}",
                    trunc(&case.id),
                    "-",
                    "-",
                    "PARSE-ERR"
                );
                current.0.insert(case.id.clone(), Outcome::Error);
                errored += 1;
                continue;
            }
        };
        compared += 1;
        let result = if report.is_match() {
            passed += 1;
            "PASS"
        } else {
            "diff"
        };
        println!(
            "{:<40} {:>10.3} {:>8} {:>8}",
            trunc(&case.id),
            report.tag_similarity,
            report.differences.len(),
            result
        );
        if args.verbose {
            for d in report.differences.iter().take(10) {
                println!("    {} : {:?}", d.path, d.kind);
            }
        }
        write_report(&out_dir, &report);
    }

    println!("{}", "-".repeat(70));
    println!(
        "{} cases | {} compared | {} pass | {} errors",
        cases.len(),
        compared,
        passed,
        errored
    );

    let mut failed = false;
    if let Some(path) = &args.baseline {
        failed = !check_baseline(path, &current, &covered);
    }
    if let Some(path) = &args.write_baseline {
        let old = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| Baseline::parse(&t).ok())
            .unwrap_or_default();
        let new = baseline::updated(&old, &current, &covered);
        if let Err(e) = std::fs::write(path, new.to_tsv()) {
            eprintln!("failed to write {}: {e}", path.display());
            return ExitCode::FAILURE;
        }
        println!("wrote baseline {} ({} cases)", path.display(), new.0.len());
    }
    if failed {
        return ExitCode::FAILURE;
    }

    // The harness ran to completion. Per-case errors (unsupported diagram types,
    // oracle-unrenderable inputs) are expected while coverage grows and are
    // reported in the summary above — they are not a process failure. Only fatal
    // problems (e.g. an unreadable corpus, handled earlier) exit non-zero.
    ExitCode::SUCCESS
}

/// Check `current` against the baseline at `path`, printing every change.
/// Returns whether the run matches it.
fn check_baseline(path: &Path, current: &Baseline, covered: &[String]) -> bool {
    let base = match std::fs::read_to_string(path).map(|t| Baseline::parse(&t)) {
        Ok(Ok(b)) => b,
        Ok(Err(e)) => {
            eprintln!("bad baseline {}: {e}", path.display());
            return false;
        }
        Err(e) => {
            eprintln!("cannot read baseline {}: {e}", path.display());
            return false;
        }
    };
    let check = baseline::check(&base, current, covered);
    let section = |title: &str, items: Vec<String>| {
        if !items.is_empty() {
            println!("\n{title} ({}):", items.len());
            for i in items {
                println!("  {i}");
            }
        }
    };
    let show = |v: &[baseline::Change]| v.iter().map(|c| c.to_string()).collect();
    section("REGRESSIONS (diffs went up)", show(&check.regressions));
    section(
        "improvements (not yet in the baseline)",
        show(&check.improvements),
    );
    section("new cases (not in the baseline)", show(&check.added));
    section(
        "baseline cases with no comparison this run",
        check.missing.clone(),
    );
    if check.is_clean() {
        println!("\nbaseline {}: no changes", path.display());
        return true;
    }
    if check.regressions.is_empty() {
        println!(
            "\nNo regressions, but the baseline is out of date. Record the new counts with:\n  \
             cargo run --release -p compliance -- --write-baseline {}",
            path.display()
        );
    } else {
        println!(
            "\n{} case(s) regressed against {}.",
            check.regressions.len(),
            path.display()
        );
    }
    false
}

/// When a cached oracle SVG was drawn: the time recorded beside it, else
/// the SVG's modification time.
fn oracle_time(rendered_at: &Path, svg: &Path) -> Option<SystemTime> {
    if let Some(ms) = std::fs::read_to_string(rendered_at)
        .ok()
        .and_then(|t| t.trim().parse::<u64>().ok())
    {
        return Some(UNIX_EPOCH + Duration::from_millis(ms));
    }
    std::fs::metadata(svg).and_then(|m| m.modified()).ok()
}

fn write_report(dir: &Path, report: &svgdiff::Report) {
    let mut s = String::new();
    s.push_str(&format!("tag_similarity: {:.4}\n", report.tag_similarity));
    s.push_str(&format!("reference_size: {}\n", report.reference_size));
    s.push_str(&format!("candidate_size: {}\n", report.candidate_size));
    s.push_str(&format!("differences: {}\n\n", report.differences.len()));
    for d in &report.differences {
        s.push_str(&format!("{} : {:?}\n", d.path, d.kind));
    }
    let _ = std::fs::write(dir.join("report.txt"), s);
}

fn trunc(s: &str) -> String {
    if s.len() <= 40 {
        s.to_string()
    } else {
        format!("…{}", &s[s.len() - 39..])
    }
}
