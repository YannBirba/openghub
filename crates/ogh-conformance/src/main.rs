//! `ogh-conformance`: replays the G HUB corpus against an agent.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{bail, Context};
use ogh_conformance::corpus::{default_corpus_dir, default_expectations_file};
use ogh_conformance::{
    diff, run, Corpus, Expectations, Level, PowerShellTarget, Report, RunOptions, Target, WsTarget,
};

const HELP: &str = "\
ogh-conformance — judge an agent against recorded G HUB behaviour

USAGE:
  ogh-conformance run  [--target URL | --in-process] [OPTIONS]
  ogh-conformance diff (--ghub-via-powershell | --ghub URL) [--ours URL] [OPTIONS]
  ogh-conformance list [--corpus DIR]

COMMANDS:
  run    replay the recorded corpus against --target (default ws://127.0.0.1:9110,
         or $OGH_AGENT_PORT) and compare with G HUB's recorded answers;
         --in-process starts Open G HUB's agent with a simulated G502 instead
  diff   send the corpus requests to a live G HUB and to --ours, compare live
  list   corpus size per category

OPTIONS:
  --corpus DIR          corpus directory [tests/corpus/ghub-2025.3]
  --expectations FILE   accepted differences [tests/corpus/expectations.toml]
  --level LEVEL         code | type | schema | value [expectations default, else schema]
  --filter GLOB         only cases whose id matches (repeatable)
  --map-device A=B      recorded device id A is B on the target (repeatable;
                        disables discovery through GET /devices/list)
  --timeout-ms N        answer timeout for GETs [3000]
  --junit FILE          write a JUnit XML report
  --json FILE           write a JSON report
  --max-failures N      failures listed in the summary [40]
  -h, --help            this help

Only GET, SUBSCRIBE and UNSUBSCRIBE are ever sent. Exit code: 0 when no case
fails unexpectedly, 1 otherwise, 2 on usage or connection errors.
";

fn main() -> ExitCode {
    match real_main() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn default_target() -> String {
    let port = std::env::var("OGH_AGENT_PORT").unwrap_or_else(|_| "9110".into());
    format!("ws://127.0.0.1:{port}")
}

#[cfg(feature = "agent")]
fn in_process_target() -> anyhow::Result<Box<dyn Target>> {
    Ok(Box::new(ogh_conformance::InProcessTarget::simulated()?))
}

#[cfg(not(feature = "agent"))]
fn in_process_target() -> anyhow::Result<Box<dyn Target>> {
    bail!("built without the `agent` feature")
}

fn real_main() -> anyhow::Result<bool> {
    let mut args = pico_args::Arguments::from_env();
    if args.contains(["-h", "--help"]) {
        print!("{HELP}");
        return Ok(true);
    }
    let cmd = args.subcommand()?.unwrap_or_else(|| "run".into());
    let corpus_dir: PathBuf = args
        .opt_value_from_str("--corpus")?
        .unwrap_or_else(default_corpus_dir);
    let exp_file: PathBuf = args
        .opt_value_from_str("--expectations")?
        .unwrap_or_else(default_expectations_file);
    let level: Option<Level> = args.opt_value_from_fn("--level", |s| s.parse::<Level>())?;
    let filter = args
        .values_from_str::<_, String>("--filter")?
        .iter()
        .map(|g| glob::Pattern::new(g).with_context(|| format!("bad glob {g}")))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let maps: Vec<String> = args.values_from_str("--map-device")?;
    let timeout = Duration::from_millis(args.opt_value_from_str("--timeout-ms")?.unwrap_or(3000));
    let junit: Option<PathBuf> = args.opt_value_from_str("--junit")?;
    let json: Option<PathBuf> = args.opt_value_from_str("--json")?;
    let max_failures: usize = args.opt_value_from_str("--max-failures")?.unwrap_or(40);
    let target_url: Option<String> = args.opt_value_from_str("--target")?;
    let ours_url: Option<String> = args.opt_value_from_str("--ours")?;
    let ghub_url: Option<String> = args.opt_value_from_str("--ghub")?;
    let via_ps = args.contains("--ghub-via-powershell");
    let in_process = args.contains("--in-process");
    let rest = args.finish();
    if !rest.is_empty() {
        bail!("unexpected arguments {rest:?} (see --help)");
    }

    let corpus = Corpus::load(&corpus_dir)?;
    if cmd == "list" {
        for (cat, n) in corpus.categories() {
            println!("{cat:<28} {n:>4}");
        }
        println!("{:<28} {:>4}", "TOTAL", corpus.cases.len());
        return Ok(true);
    }
    let expectations = if exp_file.exists() {
        Expectations::load(&exp_file)?
    } else {
        Expectations::default()
    };
    let device_map = if maps.is_empty() {
        None
    } else {
        let mut m = BTreeMap::new();
        for s in &maps {
            let (a, b) = s
                .split_once('=')
                .with_context(|| format!("--map-device {s}: expected A=B"))?;
            m.insert(a.to_string(), b.to_string());
        }
        Some(m)
    };
    let opts = RunOptions {
        level,
        filter,
        device_map,
        timeout,
        ..Default::default()
    };

    let report: Report = match cmd.as_str() {
        "run" => {
            let mut target: Box<dyn Target> = if in_process {
                in_process_target()?
            } else {
                Box::new(WsTarget::connect(
                    &target_url.unwrap_or_else(default_target),
                )?)
            };
            run(&corpus, &expectations, target.as_mut(), &opts)?
        }
        "diff" => {
            let mut reference: Box<dyn Target> = match (via_ps, ghub_url) {
                (true, None) => Box::new(PowerShellTarget::new()?),
                // A real G HUB: one request at a time.
                (false, Some(url)) => Box::new(WsTarget::connect(&url)?.sequential()),
                _ => bail!("diff needs exactly one of --ghub-via-powershell or --ghub URL"),
            };
            let url = ours_url.or(target_url).unwrap_or_else(default_target);
            let mut ours = WsTarget::connect(&url)?;
            diff(&corpus, &expectations, reference.as_mut(), &mut ours, &opts)?
        }
        other => bail!("unknown command `{other}` (see --help)"),
    };

    print!("{}", report.human(max_failures));
    if let Some(p) = junit {
        std::fs::write(&p, report.junit()).with_context(|| format!("writing {}", p.display()))?;
    }
    if let Some(p) = json {
        std::fs::write(&p, report.json()).with_context(|| format!("writing {}", p.display()))?;
    }
    Ok(!report.has_unexpected_failures())
}
