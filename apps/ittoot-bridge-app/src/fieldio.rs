//! The twin as the plant of ONE PLC through its physical I/O only (rule IO-01, projects built the v2.0 way).
//!
//! `ittoot-bridge --twin-io <twin_io.json> --twin-plc PL --twin-instance <PLCSIM Advanced instance>` reads the PLC's outputs (%Q) and
//! writes its inputs (%I) by address through `SimIo.exe serve` (the PLCSIM Advanced runtime API), with the field rows of the contract
//! (`ittoot_bridge::twinio`). It writes no data block: the PLC must be in PRODUCTION. Projects with a plant block (`--site`, v0.2) keep
//! their own route (`fieldsite.rs`).
//!
//! Options: `--twin-simio <SimIo.exe>` (else found above the contract), `--twin-ms 100`, `--twin-seconds N` (0: until the stop file),
//! `--twin-watch name,name` (report every write of these rows), `--twin-set <address|name|member>=<value>` (hold an input; repeatable),
//! `--twin-stop-file <path>` (the run ends when it exists), `--twin-quiet-outputs` (no output-change lines), `--twin-log <file>`,
//! `--twin-person <file>`: a PERSON'S requests, one a line, read as the file grows (`put T1`, `press T1`, `take T27`, `press T27`,
//! `unhook 0`). The twin never plays the operator (owner 2027-01-02): no jig comes or goes and no station pushbutton is pressed otherwise.
//!
//! The 3D model follows the PLC's real I/O: `--twin-solidcraft <control port> --twin-model <design.json> [--twin-map <model_map.json>]`
//! (`ittoot_bridge::twinmodel`). The transporters' joints follow the twin's drives (which answer the PLC's telegrams), the mapped parts
//! show running while their PLC output is on. The map is found beside the contract (`../twin/model_map_<PLC>.json`) when not given.
//! The model is sent from its own thread (only the latest state, one `engine.batch` at a time), so a slow window never slows the I/O.

use ittoot_bridge::twinio::{Contract, IoField, RunOptions, SimIoPort, find_simio, run_with};
use ittoot_bridge::twinmodel::{ModelMap, ModelPlan, ModelState};
use serde_json::{Value as Json, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// The model side: the plan, and the channel to the thread that talks to Solidcraft.
struct Model {
    plan: ModelPlan,
    tx: Sender<ModelState>,
    notes: Receiver<String>,
}

fn read_json(path: &Path) -> Result<Json, String> {
    let t = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&t).map_err(|e| format!("{}: {e}", path.display()))
}

/// Connect to a running Solidcraft and start the thread that keeps its model on the twin's state.
fn start_model(port: u16, design: &Path, map: &Path, field: &IoField, say: &mut dyn FnMut(String)) -> Result<Model, String> {
    let design = read_json(design)?;
    let map: ModelMap = serde_json::from_value(read_json(map)?).map_err(|e| format!("{}: {e}", map.display()))?;
    let (plan, notes) = ModelPlan::new(&design, &map, field);
    for n in notes {
        say(format!("model: {n}"));
    }
    let token = std::fs::read_to_string(format!("{}/SolidCraft/control/{port}.token", std::env::var("LOCALAPPDATA").unwrap_or_default()))
        .map_err(|e| format!("no Solidcraft on port {port}: {e}"))?;
    let (tx, rx) = channel::<ModelState>();
    let (ntx, notes) = channel::<String>();
    let worker = plan.clone();
    std::thread::spawn(move || {
        let mut conn = solidcraft_control::client::Connection::new(crate::fieldsite::sc_app(), &format!("127.0.0.1:{port}"), Some(token.trim()));
        let mut shown: Option<ModelState> = None;
        let (mut batches, mut errors) = (0u64, 0u64);
        while let Ok(mut now) = rx.recv() {
            // only the latest state matters: a window that is slower than the I/O skips the states in between
            while let Ok(later) = rx.try_recv() {
                now = later;
            }
            let steps = worker.commands(shown.as_ref(), &now, 0.5);
            if steps.is_empty() {
                continue;
            }
            // joints and looks in separate batches: a body the model lacks must never stop the transporters moving
            let (joints, looks): (Vec<Json>, Vec<Json>) = steps.into_iter().partition(|c| c["command"] == "joint.drive");
            let mut ok = true;
            for group in [joints, looks] {
                if group.is_empty() {
                    continue;
                }
                let n = group.len();
                let reply = conn.ask("engine.batch", json!({"commands": group, "rollback": false})).map_err(|e| e.to_string());
                match reply.and_then(|r| solidcraft_control::client::outcome(&r).map_err(|e| e.to_string())) {
                    Ok(_) => {
                        batches += 1;
                        if batches == 1 {
                            let _ = ntx.send(format!("model: first batch sent ({n} commands)"));
                        }
                    }
                    Err(e) => {
                        errors += 1;
                        ok &= group.first().is_some_and(|c| c["command"] != "joint.drive"); // a refused look is not sent again
                        if errors <= 5 {
                            let _ = ntx.send(format!("model: {e}"));
                        }
                    }
                }
            }
            if ok {
                shown = Some(now);
            } else {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        let _ = ntx.send(format!("model: {batches} batches sent, {errors} refused"));
    });
    Ok(Model { plan, tx, notes })
}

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
        person: arg(args, "--twin-person").map(PathBuf::from),
    };
    let stop_file = arg(args, "--twin-stop-file").map(PathBuf::from);
    let stop = || stop_file.as_ref().is_some_and(|p| p.exists());
    let mut model = None;
    if let Some(sc) = arg(args, "--twin-solidcraft") {
        let Ok(sc_port) = sc.parse::<u16>() else {
            say(format!("refused: --twin-solidcraft {sc} (want the control port)"));
            return 2;
        };
        let Some(design) = arg(args, "--twin-model").map(PathBuf::from) else {
            say("refused: --twin-solidcraft needs --twin-model <design.json>".into());
            return 2;
        };
        let map = arg(args, "--twin-map").map(PathBuf::from).unwrap_or_else(|| {
            Path::new(&path).parent().and_then(Path::parent).unwrap_or(Path::new(".")).join("twin").join(format!("model_map_{plc}.json"))
        });
        match start_model(sc_port, &design, &map, &field, &mut say) {
            Ok(m) => model = Some(m),
            Err(e) => {
                say(format!("refused: {e}"));
                return 2;
            }
        }
    }
    let mut on_cycle = |f: &IoField, say: &mut dyn FnMut(String)| {
        if let Some(m) = &model {
            let _ = m.tx.send(m.plan.state(f));
            while let Ok(n) = m.notes.try_recv() {
                say(n);
            }
        }
    };
    run_with(&mut port, &mut field, &opts, &mut say, &stop, &mut on_cycle);
    port.stop();
    if let Some(m) = model {
        let Model { tx, notes, .. } = m;
        drop(tx);
        if let Ok(n) = notes.recv_timeout(Duration::from_secs(10)) {
            say(n);
        }
        while let Ok(n) = notes.try_recv() {
            say(n);
        }
    }
    0
}
