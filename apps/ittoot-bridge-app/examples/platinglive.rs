//! The Plating Line PLC on its digital twin, live: every transporter of the PLC drives its own transporter of the design, through the physics of
//! both hooks, and the line's own data shows the jigs changing transporter at the hand-over stand.
//!
//! What it reads over OPC UA (PLCSIM Advanced or a real CPU):
//! - the transport data the PLC runs on: `Transport_01_t.transports[i]` (name, axisX/Y/Z: which axis rows each transporter has) and
//!   `Stations_01_t.stations[k]` (x, zUp, zDown). The bridge's own inference (`infer::carriers`, `infer::station_points`) and the design
//!   mapping (`designmodel::from_design_carriers`) turn them into the model's joints: nothing about the line is written in this file;
//! - live: `Transport_01_Live_t.axes[a].drive.status.actualPosition` (every axis row the transporters name);
//! - the line: `Transport_Links_01.rows[i]` (stations each transporter serves, jig on the hook), `Station_State_01.rows[k]` (jig in the station,
//!   job row) and `Jobs_01_Live.rows[j]` (state, station, transport, phase, target).
//!
//! Nothing is written to the PLC unless `--write` is given (then the physics flags, `Physics_01`, as the bridge writes them).
//! With `--solidcraft <port>` it is the live twin: the design's own model script is built in that running Solidcraft (skip with `--no-build`
//! when it is already there) and every joint the physics gives (both transporters' axes, swing, tanks) is driven in it as the PLC runs.
//! usage: platinglive <design folder> <opc.tcp://ip:4840> [seconds] [--csv out.csv] [--write] [--solidcraft <port> [--no-build]]
//! Prints PASS or FAIL for: the transporters found, both moving, the physics keeping them apart, a hand-over at the hand-over station.
use ittoot_bridge::designmodel::from_design_carriers;
use ittoot_bridge::driver::{PlcDriver, Value};
use ittoot_bridge::infer::{carriers, records_from_values, station_points};
use ittoot_bridge::model::ModelPlan;
use ittoot_bridge::physics::Physics;
use ittoot_bridge::runner::{Inputs, Runner, WriteVal};
use ittoot_opcua::{OpcUaConfig, OpcUaDriver};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::time::{Duration, Instant};

const TRANSPORT: &str = "Transport_01_t";
const LIVE: &str = "Transport_01_Live_t";
const STATIONS: &str = "Stations_01_t";

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Int(i) => Some(*i as f64),
        Value::Real(r) => Some(*r),
        Value::Text(_) => None,
    }
}

/// A value as the literal a data block's start value would have (text in quotes), for the inference.
fn literal(v: &Value) -> String {
    match v {
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Real(r) => format!("{r:?}"),
        Value::Text(t) => format!("'{t}'"),
    }
}

/// Read rows `prefix[0..]` with the given fields until a row does not answer (at most `max`), as (path, literal) pairs.
fn read_rows(plc: &mut OpcUaDriver, db: &str, array: &str, fields: &[&str], max: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for i in 0..max {
        let keys: Vec<String> = fields.iter().map(|f| format!("{db}.{array}[{i}].{f}")).collect();
        let Ok(vals) = plc.read(&keys) else { break };
        if vals.iter().all(Option::is_none) {
            break;
        }
        for (f, v) in fields.iter().zip(vals) {
            if let Some(v) = v {
                out.push((format!("{array}[{i}].{f}"), literal(&v)));
            }
        }
    }
    out
}

/// What is known of a job (a jig on the line) between samples.
#[derive(Default)]
struct JobSeen {
    /// The transport that last carried it.
    carrier: Option<i64>,
    /// It has been seen standing on the hand-over stand since that transport set it down (the job row in the stand's
    /// `Station_State_01` row, or the job in the stand's row with no transport).
    on_stand: bool,
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let dir = args.get(1).ok_or("usage: platinglive <design folder> <opc.tcp://ip:4840> [seconds] [--csv out.csv] [--write]")?;
    let url = args.get(2).ok_or("no endpoint")?;
    let secs: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(120.0);
    let csv_path = args.iter().position(|a| a == "--csv").and_then(|i| args.get(i + 1)).cloned();
    let write = args.iter().any(|a| a == "--write");
    let mut sc = match args.iter().position(|a| a == "--solidcraft").and_then(|i| args.get(i + 1)) {
        Some(port) => {
            let token = std::fs::read_to_string(format!("{}/SolidCraft/control/{port}.token", std::env::var("LOCALAPPDATA").unwrap_or_default()))
                .map_err(|e| format!("no Solidcraft on port {port}: {e}"))?;
            Some(solidcraft_control::client::Connection::new(sc_app(), &format!("127.0.0.1:{port}"), Some(token.trim())))
        }
        None => None,
    };
    let design: Json =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/design.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if let (Some(c), false) = (sc.as_mut(), args.iter().any(|a| a == "--no-build")) {
        let script: Vec<Json> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/model-script.json")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        println!("building the model in Solidcraft: {} commands", script.len());
        for cmd in &script {
            c.ask("engine.execute", json!({"command": cmd["command"], "params": cmd["params"]})).map_err(|e| format!("{}: {e}", cmd["command"]))?;
        }
    }
    let mut driven: BTreeMap<String, f64> = BTreeMap::new();
    let live_joints: Vec<String> =
        design["geometry"]["joints"].as_array().into_iter().flatten().filter_map(|j| j["name"].as_str().map(String::from)).collect();
    let mut plc =
        OpcUaDriver::new(OpcUaConfig::new(url.clone(), std::env::temp_dir().join("ittoot-opcua-platinglive-pki"))).map_err(|e| e.to_string())?;
    plc.connect().map_err(|e| e.to_string())?;
    println!("connected to {url}");

    // ---- the line as the PLC's data has it, through the bridge's inference
    let mut values = read_rows(&mut plc, TRANSPORT, "transports", &["name", "axisX", "axisY", "axisZ"], 16);
    values.extend(read_rows(&mut plc, STATIONS, "stations", &["name", "x", "zUp", "zDown"], 200));
    let records = records_from_values(TRANSPORT, &values);
    let cs = carriers(&records);
    let stations = station_points(&records);
    println!(
        "the PLC has {} transporters ({}) and {} stations",
        cs.len(),
        cs.iter().map(|c| format!("{} on axis rows {:?}", c.name, c.axes)).collect::<Vec<_>>().join("; "),
        stations.len()
    );
    let plan = from_design_carriers(&ModelPlan::default(), &design, Vec::new(), &stations, &cs)?;
    for n in &plan.notes {
        println!("  {n}");
    }
    let hooks = ittoot_bridge::physics::hook_axes(&design);
    let first = hooks.first().ok_or("the design has no hook")?;
    let axes = [first.x.clone(), first.y.clone(), first.z.clone()];
    let handover = design["geometry"]["stationX"].as_array().and_then(|st| st.iter().position(|s| s["role"] == "handover")).map(|i| i as i64);

    let links: Vec<String> =
        (0..cs.len()).flat_map(|i| ["firstStation", "lastStation", "jigOn", "busy"].map(|f| format!("Transport_Links_01.rows[{i}].{f}"))).collect();
    let jobs: Vec<String> = (0..8).flat_map(|j| ["state", "station", "transport", "target"].map(|f| format!("Jobs_01_Live.rows[{j}].{f}"))).collect();
    let stand_keys: Vec<String> =
        handover.map(|h| vec![format!("Station_State_01.rows[{h}].occupied"), format!("Station_State_01.rows[{h}].jobRow")]).unwrap_or_default();
    let pos_keys: Vec<(String, String)> =
        plan.joints.iter().map(|j| (j.name.clone(), format!("{LIVE}.axes[{}].drive.status.actualPosition", j.axis_index))).collect();

    // the links as the PLC has them: each transporter must serve the hand-over station
    if let Ok(v) = plc.read(&links) {
        for (i, c) in cs.iter().enumerate() {
            let n = |k: usize| v.get(i * 4 + k).cloned().flatten().as_ref().and_then(number).unwrap_or(-1.0);
            println!("Transport_Links_01.rows[{i}] ({}): stations {}..{}", c.name, n(0), n(1));
        }
    }
    let s = Physics { plc: if write { ittoot_bridge::physio::standard_links() } else { Default::default() }, ..Physics::default() };
    let mut runner = Runner::new();
    let mut csv = match &csv_path {
        Some(p) => {
            let mut f = std::fs::File::create(p).map_err(|e| e.to_string())?;
            writeln!(f, "t,{}", plan.joints.iter().map(|j| j.name.clone()).collect::<Vec<_>>().join(",")).map_err(|e| e.to_string())?;
            Some(f)
        }
        None => None,
    };
    let start = Instant::now();
    let mut last = start;
    let mut moved: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    let mut seen: Vec<JobSeen> = (0..8).map(|_| JobSeen::default()).collect();
    let mut handovers: Vec<String> = Vec::new();
    let mut worst_inside = 0.0_f64;
    let mut stopped = 0u32;
    let mut write_errors = 0;
    let mut stand_seen = false;
    let mut n = 0u64;
    let pos: Vec<String> = pos_keys.iter().map(|(_, k)| k.clone()).collect();
    let line_keys: Vec<String> = jobs.iter().cloned().chain(stand_keys.iter().cloned()).collect();
    while start.elapsed().as_secs_f64() < secs {
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f64().min(0.5);
        last = now;
        n += 1;
        // the axes every time; the jobs and the stand every second time (they change slowly, and each read takes a while)
        let Ok(vals) = plc.read(&pos) else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        let num_at = |i: usize| vals.get(i).cloned().flatten().as_ref().and_then(number);
        // the PLC's positions as the model's joints
        let mut commanded: BTreeMap<String, f64> = BTreeMap::new();
        for (i, j) in plan.joints.iter().enumerate() {
            if let Some(v) = num_at(i) {
                let jv = j.to_joint(v);
                commanded.insert(j.name.clone(), jv);
                let e = moved.entry(j.name.clone()).or_insert((jv, jv));
                *e = (e.0.min(jv), e.1.max(jv));
            }
        }
        if let (true, Some(h), Ok(lv)) = (n % 2 == 1, handover, if n % 2 == 1 { plc.read(&line_keys) } else { Ok(Vec::new()) }) {
            let ln = |i: usize| lv.get(i).cloned().flatten().as_ref().and_then(number);
            let stand_job = ln(33).map(|v| v as i64).unwrap_or(-1);
            if ln(32).is_some_and(|v| v > 0.5) {
                stand_seen = true;
            }
            for (jr, js) in seen.iter_mut().enumerate() {
                let g = |k: usize| ln(jr * 4 + k).map(|v| v as i64).unwrap_or(-1);
                let (state, station, transport) = (g(0), g(1), g(2));
                if state <= 0 {
                    *js = JobSeen::default();
                    continue;
                }
                if stand_job == jr as i64 || (transport < 0 && station == h) {
                    js.on_stand = true;
                }
                // a jig changes transporter: carried by one, now by another; it must have stood on the hand-over stand in between
                if transport >= 0 {
                    // the new transporter's pick starts from the station the jig stands in: the hand-over stand
                    if js.carrier.is_some_and(|c| c != transport) && station == h {
                        js.on_stand = true;
                    }
                    if let Some(c) = js.carrier.filter(|c| *c != transport) {
                        let at = if js.on_stand { "the hand-over stand" } else { "NOT seen on the stand" };
                        handovers.push(format!("t {:.1}: job {jr} from transport {c} to {transport} by way of {at}", start.elapsed().as_secs_f64()));
                        println!("{}", handovers.last().cloned().unwrap_or_default());
                    }
                    if js.carrier != Some(transport) {
                        js.on_stand = false;
                    }
                    js.carrier = Some(transport);
                }
            }
        }
        let inp = Inputs { dt, axes: Some(axes.clone()), commanded: &commanded, live_joints: Some(&live_joints), signal: &|_| None };
        let out = runner.step(&s, &design, 1, &inp);
        if write {
            for (key, v) in out.writes {
                let value = match v {
                    WriteVal::Bool(b) => Value::Bool(b),
                    WriteVal::Real(r) => Value::Real(r),
                };
                if plc.write(&key, value).is_err() {
                    write_errors += 1;
                    runner.forget(&key);
                }
            }
        }
        for w in runner.world.iter().chain(runner.others.iter()) {
            if let Some((_, d)) = w.inside_a_mover(0.0) {
                worst_inside = worst_inside.max(d);
            }
        }
        if runner.out.blocked[0] || runner.others_out.iter().flatten().any(|o| o.blocked[0]) {
            stopped += 1;
        }
        if let Some(c) = sc.as_mut() {
            for (joint, v) in &out.drives {
                if driven.get(joint).is_none_or(|p| (p - v).abs() > 0.5)
                    && live_joints.contains(joint)
                    && c.ask("engine.execute", json!({"command": "joint.drive", "params": {"joint": joint, "value": v, "quiet": true}})).is_ok()
                {
                    driven.insert(joint.clone(), *v);
                }
            }
        }
        if let Some(f) = csv.as_mut() {
            let shown: Vec<String> = plan
                .joints
                .iter()
                .map(|j| out.drives.iter().find(|(n, _)| *n == j.name).map(|(_, v)| format!("{v:.1}")).unwrap_or_default())
                .collect();
            let _ = writeln!(f, "{:.2},{}", start.elapsed().as_secs_f64(), shown.join(","));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!(
        "travel of each joint over the run (model mm): {}",
        moved.iter().map(|(k, (a, b))| format!("{k} {a:.0}..{b:.0}")).collect::<Vec<_>>().join(", ")
    );
    let check = |name: &str, ok: bool| println!("{} {name}", if ok { "PASS" } else { "FAIL" });
    check(&format!("the PLC's {} transporters each drive a transporter of the design", cs.len()), cs.len() >= 2 && hooks.len() >= cs.len());
    let xs: Vec<f64> = plan.joints.iter().filter(|j| j.letter == 'X').map(|j| moved.get(&j.name).map(|(a, b)| b - a).unwrap_or(0.0)).collect();
    check("every transporter moved along the rail (over 1000 mm)", !xs.is_empty() && xs.iter().all(|d| *d > 1000.0));
    check("the physics kept the transporters apart (no body of one inside the other's)", worst_inside < 0.01);
    check("a jig changed transporter at the hand-over stand", handovers.iter().any(|h| h.contains("the hand-over stand")));
    check("no jig changed transporter without standing on the stand", !handovers.iter().any(|h| h.contains("NOT seen")));
    println!("hand-over stand used: {stand_seen}; steps with a transporter stopped by a solid: {stopped}; write errors {write_errors}");
    Ok(())
}

fn sc_app() -> solidcraft_control::auth::App {
    solidcraft_control::auth::App { name: "Solidcraft", data_dir: || None, env: |_| None, utc: |s| s.to_string(), default_port: 0 }
}
