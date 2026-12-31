//! A video of the PLC running the Plating Line on the model built from library meshes, in two passes.
//!
//! `record`: transport requests are sent to the PLC (PLCSIM Advanced, through `SimRw.exe` as the PLC self-tests do: a station
//! and `go`, then `lower`, `raise`) and the PLC's TransportGoto drives its simulated axes AX AZ BX BZ; their positions are read
//! over OPC UA ten times a second and written to a CSV with a line per request (`# t text`).
//! `render`: the recording is played into a running Solidcraft that holds the design's model: one `joint.drive` per axis and
//! frame, the testing look's state colours on the moving parts' mesh bodies (green while an axis moves, their own look when
//! it stands), the camera along the keyframes of a JSON file, and one `ui.render` per frame (no screen recording needed).
//! usage: plcvideo record <opc.tcp://ip:4840> <SimRw.exe> <instance> <out.csv> [seconds]
//!        plcvideo render <design folder> <control port> <recording.csv> <camera.json> <frames folder> [fps] [first frame]
use ittoot_bridge::devices::{MOVING_GREEN, hex};
use ittoot_bridge::driver::{PlcDriver, Value};
use ittoot_opcua::{OpcUaConfig, OpcUaDriver};
use serde_json::{Value as Json, json};
use std::io::Write;
use std::time::{Duration, Instant};

fn app() -> solidcraft_control::auth::App {
    solidcraft_control::auth::App { name: "Solidcraft", data_dir: || None, env: |_| None, utc: |s| s.to_string(), default_port: 0 }
}

const T: &str = "Transport_01_Live_t";

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("record") => record(&args[2..]),
        Some("render") => render(&args[2..]),
        _ => Err("usage: plcvideo record <opc url> <SimRw.exe> <instance> <out.csv> [seconds] | render <design folder> <port> <csv> <camera.json> <frames folder> [fps] [first frame]".into()),
    }
}

/// One step of the run: what is asked of the PLC, and what has to be true before the next step.
enum Step {
    Go(usize, i64),
    Lower(usize),
    Raise(usize),
    WaitAt(usize, i64),
    WaitZ(usize, f64, bool),
    Dwell(f64),
}

fn record(a: &[String]) -> Result<(), String> {
    let url = a.first().ok_or("no endpoint")?;
    let simrw = a.get(1).ok_or("no SimRw.exe")?.clone();
    let inst = a.get(2).ok_or("no instance")?.clone();
    let out = a.get(3).ok_or("no output file")?;
    let limit: f64 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(90.0);
    let mut plc =
        OpcUaDriver::new(OpcUaConfig::new(url.clone(), std::env::temp_dir().join("ittoot-opcua-plcvideo-pki"))).map_err(|e| e.to_string())?;
    plc.connect().map_err(|e| e.to_string())?;
    let keys: Vec<String> = (0..4)
        .map(|i| format!("{T}.axes[{i}].drive.status.actualPosition"))
        .chain((0..2).map(|i| format!("{T}.transports[{i}].control.status.atStation")))
        .collect();
    let set = |tag: String, v: &str| -> Result<(), String> {
        let o = std::process::Command::new(&simrw).args([inst.as_str(), "set", tag.as_str(), v]).output().map_err(|e| format!("SimRw: {e}"))?;
        if o.status.success() { Ok(()) } else { Err(format!("SimRw set {tag}: {}", String::from_utf8_lossy(&o.stdout))) }
    };
    // the axes on (the mode chain is not in the project yet: the test rows stand in, as in the transport self-test)
    for i in 0..4 {
        set(format!("{T}.axes[{i}].control.cmd.enable"), "1")?;
    }
    // stations are rows: T6 = 5, T12 = 11, T23 = 22, T18 = 17, T3 = 2, T26 = 25 (A serves T1..T14, B T16..T27 in the model)
    use Step::*;
    let steps = vec![
        Go(0, 5),
        Go(1, 22),
        WaitAt(0, 5),
        WaitAt(1, 22),
        Lower(0),
        Lower(1),
        WaitZ(0, 1360.0, true),
        WaitZ(1, 1360.0, true),
        Dwell(3.0),
        Raise(0),
        Raise(1),
        WaitZ(0, 160.0, false),
        WaitZ(1, 160.0, false),
        Go(0, 11),
        Go(1, 17),
        WaitAt(0, 11),
        WaitAt(1, 17),
        Lower(0),
        WaitZ(0, 1360.0, true),
        Dwell(2.0),
        Raise(0),
        Lower(1),
        WaitZ(0, 160.0, false),
        WaitZ(1, 1360.0, true),
        Dwell(2.0),
        Raise(1),
        WaitZ(1, 160.0, false),
        Go(0, 2),
        Go(1, 25),
        WaitAt(0, 2),
        WaitAt(1, 25),
        Dwell(1.5),
    ];
    let mut f = std::fs::File::create(out).map_err(|e| e.to_string())?;
    writeln!(f, "t,ax,az,bx,bz").map_err(|e| e.to_string())?;
    let name = |tr: usize| if tr == 0 { "A" } else { "B" };
    let start = Instant::now();
    let mut k = 0;
    let mut dwell_until: Option<f64> = None;
    let mut cur = [0.0f64; 4];
    let mut at = [-1i64; 2];
    while k <= steps.len() && start.elapsed().as_secs_f64() < limit {
        let t = start.elapsed().as_secs_f64();
        if let Ok(vals) = plc.read(&keys) {
            for (i, v) in vals.iter().enumerate() {
                let n = match v {
                    Some(Value::Real(r)) => *r,
                    Some(Value::Int(n)) => *n as f64,
                    _ => continue,
                };
                if i < 4 { cur[i] = n } else { at[i - 4] = n as i64 }
            }
        }
        writeln!(f, "{t:.2},{:.1},{:.1},{:.1},{:.1}", cur[0], cur[1], cur[2], cur[3]).map_err(|e| e.to_string())?;
        // run every step whose condition holds now
        while let Some(s) = steps.get(k) {
            let done = match s {
                Go(tr, row) => {
                    set(format!("{T}.transports[{tr}].control.cmd.go"), "0")?;
                    set(format!("{T}.transports[{tr}].control.cmd.station"), &row.to_string())?;
                    set(format!("{T}.transports[{tr}].control.cmd.go"), "1")?;
                    writeln!(f, "# {t:.2} PLC: transporter {} go to T{}", name(*tr), row + 1).map_err(|e| e.to_string())?;
                    true
                }
                Lower(tr) | Raise(tr) => {
                    let (cmd, other) = if matches!(s, Lower(_)) { ("lower", "raise") } else { ("raise", "lower") };
                    set(format!("{T}.transports[{tr}].control.cmd.{other}"), "0")?;
                    set(format!("{T}.transports[{tr}].control.cmd.go"), "0")?;
                    set(format!("{T}.transports[{tr}].control.cmd.{cmd}"), "1")?;
                    writeln!(f, "# {t:.2} PLC: transporter {} {cmd}", name(*tr)).map_err(|e| e.to_string())?;
                    true
                }
                WaitAt(tr, row) => at[*tr] == *row,
                WaitZ(tr, z, down) => {
                    let v = cur[tr * 2 + 1];
                    if *down { v >= *z } else { v <= *z }
                }
                Dwell(s) => {
                    let until = *dwell_until.get_or_insert(t + s);
                    if t >= until {
                        dwell_until = None;
                        true
                    } else {
                        false
                    }
                }
            };
            if !done {
                break;
            }
            k += 1;
        }
        if k == steps.len() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100).saturating_sub(Duration::from_secs_f64((start.elapsed().as_secs_f64() - t).min(0.1))));
    }
    for tr in 0..2 {
        for c in ["go", "lower", "raise"] {
            let _ = set(format!("{T}.transports[{tr}].control.cmd.{c}"), "0");
        }
    }
    println!("recorded {:.1} s, {} of {} steps", start.elapsed().as_secs_f64(), k, steps.len());
    Ok(())
}

struct Sample {
    t: f64,
    p: [f64; 4],
}

fn lerp(a: f64, b: f64, k: f64) -> f64 {
    a + (b - a) * k
}

/// Smooth in and out between two keyframes.
fn ease(k: f64) -> f64 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

fn render(a: &[String]) -> Result<(), String> {
    let dir = a.first().ok_or("no design folder")?;
    let port = a.get(1).ok_or("no control port")?;
    let csv = a.get(2).ok_or("no recording")?;
    let cam_file = a.get(3).ok_or("no camera file")?;
    let frames = a.get(4).ok_or("no frames folder")?;
    let fps: f64 = a.get(5).and_then(|s| s.parse().ok()).unwrap_or(12.0);
    // resume after a stop: the first frame to render (the ones before it are already in the folder)
    let first: usize = a.get(6).and_then(|s| s.parse().ok()).unwrap_or(0);
    let design: Json =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/design.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let cams: Vec<Json> = serde_json::from_str(&std::fs::read_to_string(cam_file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(csv).map_err(|e| e.to_string())?;
    let samples: Vec<Sample> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with('t'))
        .filter_map(|l| {
            let v: Vec<f64> = l.split(',').filter_map(|x| x.parse().ok()).collect();
            (v.len() == 5).then(|| Sample { t: v[0], p: [v[1], v[2], v[3], v[4]] })
        })
        .collect();
    let end = samples.last().map(|s| s.t).ok_or("empty recording")?;
    let at = |t: f64| -> [f64; 4] {
        let i = samples.partition_point(|s| s.t <= t);
        match (samples.get(i.wrapping_sub(1)), samples.get(i)) {
            (Some(a), Some(b)) if b.t > a.t => {
                let k = (t - a.t) / (b.t - a.t);
                [0, 1, 2, 3].map(|j| lerp(a.p[j], b.p[j], k))
            }
            (Some(a), _) => a.p,
            (None, Some(b)) => b.p,
            _ => [0.0; 4],
        }
    };
    // joint values: A's X runs east from 0, B's west from the far end; the hoists from the PLC's "up" height (150 mm)
    let b_start = design["geometry"]["joints"]
        .as_array()
        .and_then(|js| js.iter().find(|j| j["name"] == "Transporter B X"))
        .map(|j| j["origin"][0].as_f64().unwrap_or(0.0))
        .unwrap_or(0.0);
    let joints = |p: [f64; 4]| -> [(String, f64); 4] {
        [
            ("Transporter A X".into(), p[0]),
            ("Transporter A Z".into(), (p[1] - 150.0).clamp(0.0, 1220.0)),
            ("Transporter B X".into(), b_start - p[2]),
            ("Transporter B Z".into(), (p[3] - 150.0).clamp(0.0, 1220.0)),
        ]
    };
    // the mesh bodies of each moving part, with their own looks (design.json `visual`)
    let looks = |part: &str| -> Vec<(String, String, f64, f64)> {
        design["visual"]["parts"][part]["bodies"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|b| {
                Some((
                    b["name"].as_str()?.to_string(),
                    b["color"].as_str()?.to_string(),
                    b["metallic"].as_f64().unwrap_or(0.0),
                    b["roughness"].as_f64().unwrap_or(0.55),
                ))
            })
            .collect()
    };
    let groups: Vec<(usize, Vec<(String, String, f64, f64)>)> = vec![
        (0, [looks("Transporter A bridge"), looks("Transporter A trolley")].concat()),
        (1, looks("Transporter A hook")),
        (2, [looks("Transporter B bridge"), looks("Transporter B trolley")].concat()),
        (3, looks("Transporter B hook")),
    ];
    let token = std::fs::read_to_string(format!("{}/SolidCraft/control/{port}.token", std::env::var("LOCALAPPDATA").unwrap_or_default()))
        .map_err(|e| format!("no token: {e}"))?;
    let mut conn = solidcraft_control::client::Connection::new(app(), &format!("127.0.0.1:{port}"), Some(token.trim()));
    let mut run = |m: &str, p: Json| conn.ask(m, p).map_err(|e| format!("{m}: {e}"));
    std::fs::create_dir_all(frames).map_err(|e| e.to_string())?;
    let n = (end * fps).floor() as usize;
    let mut moving_was = [None::<bool>; 4];
    let mut sent = [None::<f64>; 4];
    let t0 = Instant::now();
    for f in first..=n {
        let t = f as f64 / fps;
        let p = at(t);
        // a drive re-evaluates the model: an axis that stands is not sent again
        for (k, (j, v)) in joints(p).into_iter().enumerate() {
            if sent[k].is_some_and(|s: f64| (s - v).abs() < 0.5) {
                continue;
            }
            sent[k] = Some(v);
            run("engine.execute", json!({"command": "joint.drive", "params": {"joint": j, "value": v, "quiet": true}}))?;
        }
        // an axis is moving when it went more than 15 mm in the last 0.2 s
        let before = at((t - 0.2).max(0.0));
        for (axis, bodies) in &groups {
            let moving = (p[*axis] - before[*axis]).abs() > 15.0;
            if moving_was[*axis] == Some(moving) || bodies.is_empty() {
                continue;
            }
            moving_was[*axis] = Some(moving);
            if moving {
                let names: Vec<&String> = bodies.iter().map(|b| &b.0).collect();
                run("engine.execute", json!({"command": "appearance.assign", "params": {"bodies": names, "color": hex(MOVING_GREEN)}}))?;
            } else {
                // one command per look (bodies of the same colour and finish together)
                let mut by: Vec<(&String, f64, f64, Vec<&String>)> = Vec::new();
                for (name, colour, metallic, roughness) in bodies {
                    match by.iter_mut().find(|g| g.0 == colour && g.1 == *metallic && g.2 == *roughness) {
                        Some(g) => g.3.push(name),
                        None => by.push((colour, *metallic, *roughness, vec![name])),
                    }
                }
                for (colour, metallic, roughness, names) in by {
                    run(
                        "engine.execute",
                        json!({"command": "appearance.assign", "params": {"bodies": names, "color": colour, "opacity": 1.0, "pbr": {"metallic": metallic, "roughness": roughness, "dielectric_ior": 1.5}}}),
                    )?;
                }
            }
        }
        // the camera: keyframes {t, target, yaw, pitch, distance}, or {"follow": "A"|"B"} to keep that transporter's X in the middle
        let i = cams.partition_point(|c| c["t"].as_f64().unwrap_or(0.0) <= t);
        let (c0, c1) = (cams.get(i.saturating_sub(1)).cloned().unwrap_or(json!({})), cams.get(i).cloned());
        let target_of = |c: &Json| -> [f64; 3] {
            let mut tg = [0, 1, 2].map(|k| c["target"][k].as_f64().unwrap_or(0.0));
            match c["follow"].as_str() {
                Some("A") => tg[0] = p[0],
                Some("B") => tg[0] = p[2],
                _ => {}
            }
            tg
        };
        let num = |c: &Json, k: &str| c[k].as_f64().unwrap_or(0.0);
        let (tg, yaw, pitch, dist) = match &c1 {
            Some(c1) => {
                let (ta, tb) = (num(&c0, "t"), num(c1, "t"));
                let k = ease(if tb > ta { (t - ta) / (tb - ta) } else { 1.0 });
                let (g0, g1) = (target_of(&c0), target_of(c1));
                (
                    [0, 1, 2].map(|j| lerp(g0[j], g1[j], k)),
                    lerp(num(&c0, "yaw"), num(c1, "yaw"), k),
                    lerp(num(&c0, "pitch"), num(c1, "pitch"), k),
                    lerp(num(&c0, "distance"), num(c1, "distance"), k),
                )
            }
            None => (target_of(&c0), num(&c0, "yaw"), num(&c0, "pitch"), num(&c0, "distance")),
        };
        run("ui.camera", json!({"target": tg, "yaw": yaw, "pitch": pitch, "distance": dist}))?;
        run("ui.render", json!({"path": format!("{frames}/frame_{f:05}.png"), "width": 1280, "height": 720, "grid": false, "axes": false}))?;
        if f % 60 == 0 {
            println!("frame {f}/{n} (t {t:.1} s) after {:.0} s", t0.elapsed().as_secs_f64());
        }
    }
    println!("{} frames at {fps} fps in {frames}", n + 1);
    Ok(())
}
