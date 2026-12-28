//! The twin as the plant of ONE PLC through its physical I/O only (rule IO-01, projects built the v2.0 way).
//!
//! `ittoot-bridge --twin-io <twin_io.json> --twin-plc PL --twin-instance <PLCSIM Advanced instance>` reads the PLC's outputs (%Q) and
//! writes its inputs (%I) by address through `SimIo.exe serve` (the PLCSIM Advanced runtime API), with the field rows of the contract
//! (`ittoot_bridge::twinio`). It writes no data block: the PLC must be in PRODUCTION. Projects with a plant block (`--site`, v0.2) keep
//! their own route (`fieldsite.rs`).
//!
//! Options: `--twin-simio <SimIo.exe>` (else found above the contract), `--twin-ms 100`, `--twin-seconds N` (0: until the stop file),
//! `--twin-watch name,name` (report every write of these rows), `--twin-set <address|name|member>=<value>` (hold an input; repeatable),
//! `--twin-stop-file <path>` (the run ends when it exists), `--twin-quiet-outputs` (no output-change lines), `--twin-log <file>`.

use ittoot_bridge::twinio::{Contract, IoField, RunOptions, SimIoPort, find_simio, run};
use std::io::Write;
use std::path::{Path, PathBuf};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// Run from the command line; the exit code (0: ran, 2: wrong arguments or no I/O).
pub fn cli(args: &[String]) -> i32 {
    let Some(path) = arg(args, "--twin-io") else { return 2 };
    let mut log_file = arg(args, "--twin-log").and_then(|p| std::fs::File::create(p).ok());
    let mut say = |s: String| {
        println!("{s}");
        if let Some(f) = log_file.as_mut() {
            let _ = writeln!(f, "{s}");
        }
    };
    let contract = match Contract::read(Path::new(&path)) {
        Ok(c) => c,
        Err(e) => {
            say(format!("refused: {e}"));
            return 2;
        }
    };
    let plc = arg(args, "--twin-plc").unwrap_or_else(|| "PL".into());
    let Some(instance) = arg(args, "--twin-instance") else {
        say("refused: --twin-instance <PLCSIM Advanced instance> is needed".into());
        return 2;
    };
    let mut field = match IoField::new(&contract, &plc) {
        Ok(f) => f,
        Err(e) => {
            say(format!("refused: {e}"));
            return 2;
        }
    };
    for s in args.iter().enumerate().filter(|(_, a)| *a == "--twin-set").filter_map(|(i, _)| args.get(i + 1)) {
        let held = s.split_once('=').and_then(|(k, v)| v.trim().parse::<f64>().ok().map(|v| (k.trim(), v)));
        match held.map(|(k, v)| (k, v, field.hold(k, Some(v)))) {
            Some((k, v, Ok(()))) => say(format!("held {k} = {v}")),
            Some((_, _, Err(e))) => say(format!("refused: {e}")),
            None => say(format!("refused: --twin-set {s} (want <address|name|member>=<value>)")),
        }
    }
    let exe = arg(args, "--twin-simio").map(PathBuf::from).or_else(|| find_simio(Path::new(&path)));
    let Some(exe) = exe else {
        say("refused: no SimIo.exe (give --twin-simio)".into());
        return 2;
    };
    let mut port = match SimIoPort::start(&exe, &instance) {
        Ok(p) => p,
        Err(e) => {
            say(format!("refused: {e}"));
            return 2;
        }
    };
    say(format!("{plc} on PLCSIM Advanced instance {instance} through {}", exe.display()));
    let num = |k: &str, d: f64| arg(args, k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(d);
    let opts = RunOptions {
        cycle_ms: num("--twin-ms", 100.0).clamp(10.0, 10_000.0) as u64,
        seconds: num("--twin-seconds", 0.0),
        watch: arg(args, "--twin-watch").map(|w| w.split(',').map(str::to_string).filter(|s| !s.is_empty()).collect()).unwrap_or_default(),
        show_outputs: !args.iter().any(|a| a == "--twin-quiet-outputs"),
    };
    let stop_file = arg(args, "--twin-stop-file").map(PathBuf::from);
    let stop = || stop_file.as_ref().is_some_and(|p| p.exists());
    run(&mut port, &mut field, &opts, &mut say, &stop);
    port.stop();
    0
}
