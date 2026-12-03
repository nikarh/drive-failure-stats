//! Downloads Backblaze's Drive Stats archives into a cache and aggregates them into one JSON file: failure rates
//! per drive model and per range of generic SMART measures.

mod archives;
mod dates;
mod day;
mod fetch;
mod measures;
mod model;
mod output;
mod stats;

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use rayon::prelude::*;
use tracing::{error, info, warn};

use crate::archives::Archive;
use crate::fetch::{Cache, Fetcher, Outcome};

const HELP: &str = "\
drive-failure-stats: Backblaze Drive Stats, aggregated into one JSON file

Usage:
  drive-failure-stats [options]          fetch, then build
  drive-failure-stats fetch [options]    download the archives missing from the cache
  drive-failure-stats build [options]    build the JSON from the cache (no network)
  drive-failure-stats --version

Options:
  --cache <dir>           The archives [default: $XDG_CACHE_HOME/drive-failure-stats]
  --out <file>            The JSON [default: drive-failure-stats.json]
  --report <file>         Also a Markdown report of each measure's spread per model
  --archives <names>      Only these, comma-separated (data_2015,data_Q3_2026) [default: all published]
  --recheck               fetch: ask the server whether cached archives changed, and download changed ones
  --verify                fetch: hash cached archives again and compare with what was verified
  --jobs <n>              Days read at once [default: the number of cores, at most 8]
  --min-drive-days <n>    Models with fewer drive days are left out [default: 10000]
  --pretty                Indented JSON
  -h, --help              This help

Logging: RUST_LOG (default info).
";

#[expect(clippy::struct_excessive_bools, reason = "command-line switches")]
struct Args {
    fetch: bool,
    build: bool,
    cache: PathBuf,
    out: PathBuf,
    report: Option<PathBuf>,
    archives: Option<Vec<Archive>>,
    recheck: bool,
    verify: bool,
    jobs: usize,
    min_drive_days: u64,
    pretty: bool,
}

fn default_cache() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("drive-failure-stats")
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut args = pico_args::Arguments::from_env();
    if args.contains(["-h", "--help"]) {
        print(HELP);
        return Ok(None);
    }
    if args.contains(["-V", "--version"]) {
        print(&format!(
            "drive-failure-stats {}\n",
            env!("CARGO_PKG_VERSION")
        ));
        return Ok(None);
    }
    let e = |e: pico_args::Error| e.to_string();
    let command: Option<String> = args.subcommand().map_err(e)?;
    let (fetch, build) = match command.as_deref() {
        None => (true, true),
        Some("fetch") => (true, false),
        Some("build") => (false, true),
        Some(other) => return Err(format!("unknown command {other:?} (see --help)")),
    };
    let archives: Option<String> = args.opt_value_from_str("--archives").map_err(e)?;
    let archives = archives
        .map(|list| {
            list.split(',')
                .map(|n| Archive::parse(n.trim()).ok_or_else(|| format!("not an archive: {n:?}")))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let parsed = Args {
        fetch,
        build,
        cache: args
            .opt_value_from_str("--cache")
            .map_err(e)?
            .unwrap_or_else(default_cache),
        out: args
            .opt_value_from_str("--out")
            .map_err(e)?
            .unwrap_or_else(|| PathBuf::from("drive-failure-stats.json")),
        report: args.opt_value_from_str("--report").map_err(e)?,
        archives,
        recheck: args.contains("--recheck"),
        verify: args.contains("--verify"),
        jobs: args
            .opt_value_from_str("--jobs")
            .map_err(e)?
            .unwrap_or(cores.min(8))
            .max(1),
        min_drive_days: args
            .opt_value_from_str("--min-drive-days")
            .map_err(e)?
            .unwrap_or(10_000),
        pretty: args.contains("--pretty"),
    };
    let rest = args.finish();
    if !rest.is_empty() {
        return Err(format!("unexpected arguments: {rest:?}"));
    }
    Ok(Some(parsed))
}

fn print(text: &str) {
    use std::io::Write as _;
    let _ = std::io::stdout().write_all(text.as_bytes());
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    match parse_args().and_then(|args| args.map_or(Ok(()), |a| run(&a))) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<(), String> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(args.jobs)
        .build_global()
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&args.cache).map_err(|e| format!("{}: {e}", args.cache.display()))?;
    let current = archives::quarter_of(dates::today());
    let selected = args
        .archives
        .clone()
        .unwrap_or_else(|| archives::until(current));
    let cache = Cache {
        dir: args.cache.clone(),
    };
    let cache = if args.fetch {
        let fetcher = Fetcher::new(cache);
        if args.verify {
            let bad = fetcher.cache.verify(&selected).map_err(|e| e.to_string())?;
            if bad > 0 {
                warn!(bad, "archives no longer match: downloading them again");
            }
        }
        for &a in &selected {
            match fetcher.fetch(a, args.recheck).map_err(|e| e.to_string())? {
                Outcome::Ready => {}
                // Backblaze publishes a quarter a month or two after it ends.
                Outcome::Missing if a >= current.previous() => {
                    info!(archive = %a, "not published yet");
                }
                Outcome::Missing => warn!(archive = %a, "not on the server"),
            }
        }
        fetcher.cache
    } else {
        cache
    };
    if args.build {
        build(&cache, &selected, args)?;
    }
    Ok(())
}

/// The day files of an archive: (day, index), in order. macOS' resource files and folders are skipped.
fn day_entries(path: &Path) -> Result<Vec<(i64, usize)>, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let zip = zip::ZipArchive::new(BufReader::new(file))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut days: Vec<(i64, usize)> = zip
        .file_names()
        .enumerate()
        .filter_map(|(i, name)| {
            let name = name.ok()?;
            if name.contains("__MACOSX") {
                return None;
            }
            let base = name.rsplit('/').next()?;
            Some((dates::parse(base.strip_suffix(".csv")?)?, i))
        })
        .collect();
    days.sort_unstable();
    Ok(days)
}

fn read_day(
    zip: &mut Result<zip::ZipArchive<BufReader<File>>, String>,
    path: &Path,
    (day, index): (i64, usize),
) -> Result<day::Day, String> {
    let what = || format!("{} {}", path.display(), dates::format(day));
    let zip = zip.as_mut().map_err(|e| e.clone())?;
    let entry = zip
        .by_index(index)
        .map_err(|e| format!("{}: {e}", what()))?;
    day::read(BufReader::with_capacity(1 << 20, entry), day).map_err(|e| format!("{}: {e}", what()))
}

fn build(cache: &Cache, selected: &[Archive], args: &Args) -> Result<(), String> {
    let started = Instant::now();
    let mut agg = stats::Aggregate::new();
    let mut used = Vec::new();
    for &a in selected {
        let Some(record) = cache.verified(a) else {
            if args.archives.is_some() || a < archives::quarter_of(dates::today()).previous() {
                warn!(archive = %a, "not in the cache: left out");
            }
            continue;
        };
        let path = cache.path(a);
        let entries = day_entries(&path)?;
        let open = || {
            let file = File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            zip::ZipArchive::new(BufReader::new(file))
                .map_err(|e| format!("{}: {e}", path.display()))
        };
        let mut duplicate = 0;
        for chunk in entries.chunks(args.jobs) {
            let days: Vec<Result<day::Day, String>> = chunk
                .par_iter()
                .map_init(open, |zip, &entry| read_day(zip, &path, entry))
                .collect();
            for day in days {
                duplicate += usize::from(!agg.add(day?));
            }
        }
        if duplicate > 0 {
            warn!(archive = %a, duplicate, "days already read from another archive: skipped");
        }
        info!(archive = %a, days = entries.len(), drives_days = agg.pooled.iter().map(|s| s.drive_days).sum::<u64>(), "read");
        used.push(output::ArchiveOut {
            name: a.to_string(),
            size: record.size,
            sha1: record.sha1,
        });
    }
    if used.is_empty() {
        return Err("no archives in the cache: run fetch first".into());
    }
    let out = output::build(&agg, used, args.min_drive_days);
    let json = if args.pretty {
        serde_json::to_vec_pretty(&out)
    } else {
        serde_json::to_vec(&out)
    }
    .map_err(|e| e.to_string())?;
    std::fs::write(&args.out, &json).map_err(|e| format!("{}: {e}", args.out.display()))?;
    info!(
        out = %args.out.display(),
        bytes = json.len(),
        models = out.models.len(),
        days = agg.days(),
        after_failure = agg.after_failure,
        implausible_hours = agg.implausible_hours,
        secs = started.elapsed().as_secs(),
        "written"
    );
    if let Some(report) = &args.report {
        std::fs::write(report, output::report(&agg, args.min_drive_days))
            .map_err(|e| format!("{}: {e}", report.display()))?;
        info!(report = %report.display(), "report written");
    }
    Ok(())
}
