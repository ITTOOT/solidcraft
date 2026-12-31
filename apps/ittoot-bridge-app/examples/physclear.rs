//! Checks that the physics keeps every solid hard against every other: no part of the drawn jig ever lies inside a drawn tank.
//! It builds the design's model in a running Solidcraft, runs the physics for some scenes and, after every step, asks the document itself
//! (`inspect.clearance`, exact faces) which of the jig's bodies overlap which of the tank's, and by how much.
//! usage: physclear <design folder> <control port> [scene]   (scene: rim | wall | all, default all; handover for a design of two transporters)
//! `handover` (chosen by itself for a design with two or more hooks): transporter A sets its jig down on the hand-over stand while B is
//! driven onto the same stand; B has to stop against A, then follows when A has gone. The physics of both transporters runs here
//! (`runner`), Solidcraft only draws it and measures: every pair of solids, the two transporters' included, must stay apart.
//! Prints the worst overlap of each scene (the deepest bounding-box extent of an overlap, mm) and every step that overlapped.
use serde_json::{Value, json};

fn app() -> solidcraft_control::auth::App {
    solidcraft_control::auth::App { name: "Solidcraft", data_dir: || None, env: |_| None, utc: |s| s.to_string(), default_port: 0 }
}

/// (seconds, X, Y, hoist) the PLC would command; straight lines between the keys.
type Key = (f64, f64, f64, f64);

const RIM: &[Key] =
    &[(0.0, 1800.0, 0.0, 0.0), (1.0, 1800.0, 0.0, 0.0), (3.0, 1800.0, 0.0, 1220.0), (5.0, 1800.0, 0.0, 1220.0), (6.0, 1800.0, 0.0, 0.0)];
const WALL: &[Key] = &[
    (0.0, 1500.0, 0.0, 0.0),
    (1.0, 1500.0, 0.0, 0.0),
    (3.0, 1500.0, 0.0, 1000.0),
    (4.0, 1500.0, 0.0, 1000.0),
    (6.0, 1800.0, 0.0, 1000.0),
    (8.0, 1800.0, 0.0, 1000.0),
];

fn at(keys: &[Key], t: f64) -> [f64; 3] {
    for w in keys.windows(2) {
        if t >= w[0].0 && t <= w[1].0 {
            let k = (t - w[0].0) / (w[1].0 - w[0].0);
            let l = |a: f64, b: f64| a + (b - a) * k;
            return [l(w[0].1, w[1].1), l(w[0].2, w[1].2), l(w[0].3, w[1].3)];
        }
    }
    let l = keys[keys.len() - 1];
    [l.1, l.2, l.3]
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let dir = args.get(1).ok_or("usage: physclear <design folder> <port> [rim|wall|all]")?;
    let port = args.get(2).ok_or("no control port")?;
    let which = args.get(3).map(String::as_str).unwrap_or("all");
    let design: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/design.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let script: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/model-script.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let token = std::fs::read_to_string(format!("{}/SolidCraft/control/{port}.token", std::env::var("LOCALAPPDATA").unwrap_or_default()))
        .map_err(|e| format!("no token: {e}"))?;
    let mut conn = solidcraft_control::client::Connection::new(app(), &format!("127.0.0.1:{port}"), Some(token.trim()));
    let mut run = |c: &str, p: Value| conn.ask("engine.execute", json!({"command": c, "params": p})).map_err(|e| format!("{c}: {e}"));
    println!("building the model: {} commands", script.len());
    for c in &script {
        run(c["command"].as_str().unwrap_or(""), c["params"].clone())?;
    }
    if std::env::var("PHYSCLEAR_BODIES").is_ok() {
        let m = run("inspect.measure", json!({}))?;
        for b in m["result"]["bodies"].as_array().into_iter().flatten() {
            let n = b["name"].as_str().unwrap_or("");
            if n.starts_with("Body") {
                println!("BODY {n}: {}", b.to_string().chars().take(330).collect::<String>());
            }
        }
    }
    if which == "handover" || (which == "all" && ittoot_bridge::physics::hook_axes(&design).len() > 1) {
        return handover(&design, &mut run);
    }
    let settings = json!({"plc": ittoot_bridge::physio::standard_links()});
    let axes = json!(["Gantry X", "Gantry Y", "Hoist Z"]);
    let mut worst_all = 0.0_f64;
    for (name, keys) in [("rim", RIM), ("wall", WALL)] {
        if which != "all" && which != name {
            continue;
        }
        let loaded = run("physics.load", json!({"design": design, "settings": settings, "axes": axes}))?;
        if loaded["ok"] == false {
            return Err(format!("physics.load: {loaded}"));
        }
        run("physics.settings", json!({"settings": {"mount_stiffness_knm": 30.0, "rock_damping": 0.08, "axis_force_max": 8000.0}}))?;
        let first = at(keys, 0.0);
        run("physics.step", json!({"dt": 0.0, "commanded": {"Gantry X": first[0], "Gantry Y": first[1], "Hoist Z": first[2]}, "signals": {}}))?;
        let mut baseline = std::collections::BTreeMap::new();
        let cl0 = run("inspect.clearance", json!({"min_volume": 0.0}))?;
        for o in cl0["result"]["overlaps"].as_array().cloned().unwrap_or_default() {
            baseline.insert(format!("{}|{}", o["a"].as_str().unwrap_or(""), o["b"].as_str().unwrap_or("")), o["volume_mm3"].as_f64().unwrap_or(0.0));
        }
        println!("{name}: {} overlaps before anything moves", baseline.len());
        let end = keys[keys.len() - 1].0;
        let dt: f64 = std::env::var("PHYSCLEAR_DT").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0 / 30.0);
        let (mut t, mut worst, mut bad_steps) = (0.0, 0.0_f64, 0);
        let mut first_seen = std::collections::BTreeSet::new();
        let mut most_rock = 0.0_f64;
        while t <= end {
            let c = at(keys, t);
            let step = run("physics.step", json!({"dt": dt, "commanded": {"Gantry X": c[0], "Gantry Y": c[1], "Hoist Z": c[2]}, "signals": {}}))?;
            if step["ok"] == false {
                return Err(format!("physics.step: {step}"));
            }
            // the document's own answer: which bodies of the jig overlap which of the tank's
            let cl = run("inspect.clearance", json!({"min_volume": 0.0}))?;
            let overlaps = cl["result"]["overlaps"].as_array().cloned().unwrap_or_default();
            let mut here = 0.0_f64;
            let mut what = String::new();
            for o in &overlaps {
                let (a, b) = (o["a"].as_str().unwrap_or(""), o["b"].as_str().unwrap_or(""));
                if a.contains("liquid") || b.contains("liquid") {
                    continue;
                }
                // the rope wraps its sheave by design: not the physics'
                // the rope, its sheave and the slack drivers and line carriers that draw it are one drawn mechanism, not solids the physics moves
                let drawn = |n: &str| ["rope", "sheave", "sag driver", "hoist line", "slack driver"].iter().any(|w| n.contains(w));
                if drawn(a) || drawn(b) {
                    continue;
                }
                let key = format!("{a}|{b}");
                let volume = o["volume_mm3"].as_f64().unwrap_or(0.0);
                // overlaps the model has before anything moves (parts modelled one inside another) are not the physics'
                let was = baseline.get(&key).copied();
                if was.is_some_and(|v| volume <= v * 1.01 + 1.0) {
                    continue;
                }
                let bb = &o["bbox"];
                let depth = (0..3).map(|k| bb["max"][k].as_f64().unwrap_or(0.0) - bb["min"][k].as_f64().unwrap_or(0.0)).fold(f64::MAX, f64::min);
                if depth > here {
                    here = depth;
                    let cat = |n: &str| {
                        if n.starts_with("Gantry") {
                            "load"
                        } else if n.starts_with("Tank") {
                            "tank"
                        } else {
                            "other"
                        }
                    };
                    what = format!("{} [{}] / {} [{}] volume {volume:.1} mm3", a, cat(a), b, cat(b));
                }
            }
            if here > 0.0 {
                bad_steps += 1;
                let cat = what.split(' ').find(|w| w.starts_with('[')).unwrap_or("[?]").to_string();
                let key = format!("{cat} {}", what.split(" volume").next().unwrap_or(""));
                if !first_seen.contains(&key) {
                    first_seen.insert(key);
                    println!("FIRST {name} t {t:5.2}: overlap {here:.2} mm {what}");
                }
            }
            if here > 0.0 && std::env::var("PHYSCLEAR_ALL").is_ok() {
                println!(
                    "{name} t {t:5.2} cmd x {:6.0} z {:6.0}: overlap {here:.2} mm ({what}) blocked {} rock {}",
                    c[0],
                    c[2],
                    step["result"]["blocked"],
                    step["result"]["drives"]
                        .as_array()
                        .map(|d| d
                            .iter()
                            .filter(|x| x["joint"].as_str().is_some_and(|j| j.contains("Rock")))
                            .map(|x| format!("{:.2}", x["value"].as_f64().unwrap_or(0.0)))
                            .collect::<Vec<_>>()
                            .join(","))
                        .unwrap_or_default()
                );
            }
            if std::env::var("PHYSCLEAR_WALLE").is_ok()
                && step["result"]["drives"]
                    .as_array()
                    .is_some_and(|d| d.iter().any(|x| x["joint"] == "Tank T2 Rock Ry" && x["value"].as_f64().unwrap_or(0.0).abs() > 0.05))
            {
                let m = run("inspect.measure", json!({}))?;
                let ry = step["result"]["drives"]
                    .as_array()
                    .and_then(|d| d.iter().find(|x| x["joint"] == "Tank T2 Rock Ry"))
                    .map(|x| x["value"].as_f64().unwrap_or(0.0))
                    .unwrap_or(0.0);
                if let Some(b) = m["result"]["bodies"].as_array().and_then(|a| a.iter().find(|b| b["name"] == "Body39")) {
                    println!(
                        "WALLE t {t:.2} rockRy {ry:.3} deg: drawn wall E bbox x {:.1}..{:.1} z {:.1}..{:.1}",
                        b["bbox"]["min"][0].as_f64().unwrap_or(0.0),
                        b["bbox"]["max"][0].as_f64().unwrap_or(0.0),
                        b["bbox"]["min"][2].as_f64().unwrap_or(0.0),
                        b["bbox"]["max"][2].as_f64().unwrap_or(0.0)
                    );
                }
            }
            for x in step["result"]["drives"].as_array().into_iter().flatten().filter(|x| x["joint"].as_str().is_some_and(|j| j.contains("Rock"))) {
                most_rock = most_rock.max(x["value"].as_f64().unwrap_or(0.0).abs());
            }
            worst = worst.max(here);
            t += dt;
        }
        println!("scene {name}: worst overlap {worst:.2} mm over {bad_steps} steps; the tanks rocked up to {most_rock:.2} degrees");
        worst_all = worst_all.max(worst);
    }
    if worst_all > 0.0 {
        return Err(format!("the jig overlapped a tank by up to {worst_all:.2} mm"));
    }
    println!("PASS: no overlap in any scene");
    Ok(())
}

/// The two transporters at the hand-over: (seconds, A's X on the rail, A's hoist, B's X on the rail, B's hoist), straight lines between.
fn handover_keys(h: f64) -> Vec<(f64, f64, f64, f64, f64)> {
    vec![
        (0.0, h - 3000.0, 0.0, h + 4500.0, 0.0),
        (6.0, h, 0.0, h + 3000.0, 0.0),
        // A lowers the jig onto the stand while B is sent onto the same stand: B must stop against A
        (9.0, h, 1000.0, h + 1500.0, 0.0),
        (13.0, h, 1000.0, h, 0.0),
        (16.0, h, 0.0, h, 0.0),
        // A leaves; B follows onto the stand, lowers, lifts and carries on east
        (22.0, h - 3000.0, 0.0, h, 0.0),
        (25.0, h - 3000.0, 0.0, h, 1000.0),
        (28.0, h - 3000.0, 0.0, h, 0.0),
        (33.0, h - 3000.0, 0.0, h + 3000.0, 0.0),
    ]
}

fn handover(design: &Value, run: &mut dyn FnMut(&str, Value) -> Result<Value, String>) -> Result<(), String> {
    use ittoot_bridge::physics::{Physics, hook_axes};
    use ittoot_bridge::runner::{Inputs, Runner};
    let hooks = hook_axes(design);
    let (Some(a), Some(b)) = (hooks.first(), hooks.get(1)) else { return Err("the design has no second transporter".into()) };
    let joints_j = design["geometry"]["joints"].as_array().cloned().unwrap_or_default();
    let joint = |n: &str| joints_j.iter().find(|j| j["name"] == n).cloned().unwrap_or(Value::Null);
    // a place on the rail as each X joint's value
    let on_rail = |n: &str, x: f64| {
        let j = joint(n);
        (x - j["origin"][0].as_f64().unwrap_or(0.0)) * if j["axis"][0].as_f64().unwrap_or(1.0) < 0.0 { -1.0 } else { 1.0 }
    };
    let stand = design["geometry"]["stationX"]
        .as_array()
        .and_then(|st| st.iter().find(|s| s["role"] == "handover"))
        .and_then(|s| s["x"].as_f64())
        .ok_or("the design has no hand-over station")?;
    let keys = handover_keys(stand);
    let at = |t: f64| -> [f64; 4] {
        for w in keys.windows(2) {
            if t >= w[0].0 && t <= w[1].0 {
                let k = (t - w[0].0) / (w[1].0 - w[0].0);
                let l = |p: f64, q: f64| p + (q - p) * k;
                return [l(w[0].1, w[1].1), l(w[0].2, w[1].2), l(w[0].3, w[1].3), l(w[0].4, w[1].4)];
            }
        }
        let l = keys[keys.len() - 1];
        [l.1, l.2, l.3, l.4]
    };
    let live: Vec<String> = joints_j.iter().filter_map(|j| j["name"].as_str().map(String::from)).collect();
    let s = Physics { plc: Default::default(), ..Physics::default() };
    let mut r = Runner::new();
    let dt: f64 = std::env::var("PHYSCLEAR_DT").ok().and_then(|v| v.parse().ok()).unwrap_or(0.1);
    let axes = [a.x.clone(), a.y.clone(), a.z.clone()];
    let drive_all = |run: &mut dyn FnMut(&str, Value) -> Result<Value, String>, drives: &[(String, f64)]| -> Result<(), String> {
        for (j, v) in drives {
            if live.contains(j) {
                run("joint.drive", json!({"joint": j, "value": v, "quiet": true}))?;
            }
        }
        Ok(())
    };
    let step = |r: &mut Runner, t: f64, dt: f64| {
        let c = at(t);
        let cmd: std::collections::BTreeMap<String, f64> =
            [(a.x.clone(), on_rail(&a.x, c[0])), (a.z.clone(), c[1]), (b.x.clone(), on_rail(&b.x, c[2])), (b.z.clone(), c[3])].into_iter().collect();
        let inp = Inputs { dt, axes: Some(axes.clone()), commanded: &cmd, live_joints: Some(&live), signal: &|_| None };
        r.step(&s, design, 1, &inp)
    };
    let first = step(&mut r, 0.0, 0.0);
    drive_all(run, &first.drives)?;
    let mut baseline = std::collections::BTreeMap::new();
    for o in run("inspect.clearance", json!({"min_volume": 0.0}))?["result"]["overlaps"].as_array().cloned().unwrap_or_default() {
        baseline.insert(format!("{}|{}", o["a"].as_str().unwrap_or(""), o["b"].as_str().unwrap_or("")), o["volume_mm3"].as_f64().unwrap_or(0.0));
    }
    // the overlaps before anything moves, sorted: (a) fitted one into the other on purpose, by pair type; (b) anything else is a fault
    let mut fitted: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    let mut faults: Vec<(f64, String)> = Vec::new();
    for o in run("inspect.clearance", json!({"min_volume": 0.0}))?["result"]["overlaps"].as_array().cloned().unwrap_or_default() {
        let (oa, ob) = (o["a"].as_str().unwrap_or(""), o["b"].as_str().unwrap_or(""));
        match fitted_rule(oa, ob) {
            Some(rule) => *fitted.entry(rule).or_default() += 1,
            None => {
                let bb = &o["bbox"];
                let depth = (0..3).map(|k| bb["max"][k].as_f64().unwrap_or(0.0) - bb["min"][k].as_f64().unwrap_or(0.0)).fold(f64::MAX, f64::min);
                faults.push((depth, format!("{oa} / {ob}")));
            }
        }
    }
    faults.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("handover at x {stand:.0}: {} overlaps before anything moves", baseline.len());
    println!(
        "  (a) fitted on purpose: {} ({})",
        fitted.values().sum::<usize>(),
        fitted.iter().map(|(k, v)| format!("{v} {k}")).collect::<Vec<_>>().join("; ")
    );
    println!("  (b) faults: {}, the largest {:.2} mm", faults.len(), faults.first().map(|f| f.0).unwrap_or(0.0));
    for (d, w) in faults.iter().take(40) {
        println!("    {d:.2} mm {w}");
    }
    // PHYSCLEAR_BASELINE=<file>: every overlap before anything moves, with its size, for sorting fitted-on-purpose from faults
    if let Ok(path) = std::env::var("PHYSCLEAR_BASELINE") {
        let all = run("inspect.clearance", json!({"min_volume": 0.0}))?;
        std::fs::write(&path, all["result"]["overlaps"].to_string()).map_err(|e| e.to_string())?;
        println!("the overlaps before anything moves are in {path}");
        if std::env::var("PHYSCLEAR_BASELINE_ONLY").is_ok() {
            return Ok(());
        }
    }
    let end = keys[keys.len() - 1].0;
    let (mut t, mut worst, mut bad) = (0.0, 0.0_f64, 0);
    let (mut b_stopped, mut closest) = (false, f64::MAX);
    let (mut a_min, mut a_max, mut b_min, mut b_max) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    while t <= end + 1e-9 {
        let out = step(&mut r, t, dt);
        drive_all(run, &out.drives)?;
        let ax = r.world.as_ref().map(|w| w.st.carrier[0]).unwrap_or(0.0);
        let bx = r.others.first().map(|w| w.st.carrier[0]).unwrap_or(0.0);
        let (wa, wb) = (on_rail(&a.x, ax), on_rail(&b.x, bx));
        (a_min, a_max, b_min, b_max) = (a_min.min(wa), a_max.max(wa), b_min.min(wb), b_max.max(wb));
        closest = closest.min(wb - wa);
        b_stopped |= r.others_out.first().and_then(|o| o.as_ref()).is_some_and(|o| o.blocked[0]);
        let cl = run("inspect.clearance", json!({"min_volume": 0.0}))?;
        let mut here = 0.0_f64;
        let mut what = String::new();
        for o in cl["result"]["overlaps"].as_array().cloned().unwrap_or_default() {
            let (oa, ob) = (o["a"].as_str().unwrap_or(""), o["b"].as_str().unwrap_or(""));
            let drawn = |n: &str| ["liquid", "rope", "sheave", "sag driver", "hoist line", "slack driver", "chain"].iter().any(|w| n.contains(w));
            if drawn(oa) || drawn(ob) {
                continue;
            }
            // one crane is one articulated assembly: its hook block hangs on its swing pins under its trolley (the design agent's clash
            // check joins them the same way); two different transporters are never joined
            if crane_of(oa).is_some() && crane_of(oa) == crane_of(ob) {
                continue;
            }
            let volume = o["volume_mm3"].as_f64().unwrap_or(0.0);
            if baseline.get(&format!("{oa}|{ob}")).is_some_and(|v| volume <= v * 1.01 + 1.0) {
                continue;
            }
            let bb = &o["bbox"];
            let depth = (0..3).map(|k| bb["max"][k].as_f64().unwrap_or(0.0) - bb["min"][k].as_f64().unwrap_or(0.0)).fold(f64::MAX, f64::min);
            if depth > here {
                here = depth;
                what = format!("{oa} / {ob} volume {volume:.1} mm3");
            }
        }
        if here > 0.0 {
            bad += 1;
            println!("t {t:5.2}: overlap {here:.2} mm {what}");
        }
        worst = worst.max(here);
        t += dt;
    }
    println!(
        "A ran {a_min:.0}..{a_max:.0} mm, B {b_min:.0}..{b_max:.0} mm on the rail; closest {closest:.0} mm between their joints; B stopped by A: {b_stopped}"
    );
    println!("scene handover: worst overlap {worst:.2} mm over {bad} steps");
    let check = |name: &str, ok: bool| println!("{} {name}", if ok { "PASS" } else { "FAIL" });
    check("both transporters reached the hand-over stand", a_max >= stand - 1.0 && b_min <= stand + 1.0);
    check("B was stopped by A while A stood at the stand", b_stopped);
    check("no solid inside another (Solidcraft's exact check)", worst == 0.0);
    check("nothing inside anything before the line moves, apart from parts fitted on purpose", faults.is_empty());
    if worst > 0.0 || !b_stopped || !faults.is_empty() {
        return Err("the hand-over scene failed".into());
    }
    println!("PASS: no overlap in the hand-over scene");
    Ok(())
}

/// The transporter a body of a crane belongs to ("Transporter A hook body" gives "Transporter A"), for the crane's own parts only.
fn crane_of(body: &str) -> Option<String> {
    let parts = ["bridge", "trolley", "hook", "swing pin", "jig", "hanger", "winch drum"];
    let w: Vec<&str> = body.split_whitespace().collect();
    let (owner, rest) = if w.first() == Some(&"Transporter") && w.len() > 2 {
        (w[..2].join(" "), w[2..].join(" "))
    } else {
        (w.first()?.to_string(), w[1..].join(" "))
    };
    parts.iter().any(|p| rest.starts_with(p)).then_some(owner)
}

/// Two bodies that are fitted one into the other on purpose, by pair type (the design agent's test uses the same rules): the rule's name.
fn fitted_rule(a: &str, b: &str) -> Option<&'static str> {
    let either = |f: &dyn Fn(&str, &str) -> bool| f(a, b) || f(b, a);
    if either(&|x, y| x.starts_with("Valve V") && (y.starts_with("Header ") || y.starts_with("Branch "))) {
        return Some("inline valves in their pipes");
    }
    if either(&|x, y| x.starts_with("Branch ") && y.starts_with("Header ")) {
        return Some("branches into their headers (tees)");
    }
    let mech = |n: &str| -> Option<String> {
        let parts = ["bridge", "trolley", "hook", "swing pin", "rope", "hoist line", "sag driver", "winch drum", "jig", "hanger"];
        let w: Vec<&str> = n.split_whitespace().collect();
        let (owner, rest) = if w.first() == Some(&"Transporter") && w.len() > 2 {
            (w[..2].join(" "), w[2..].join(" "))
        } else {
            (w.first()?.to_string(), w[1..].join(" "))
        };
        parts.iter().any(|p| rest.starts_with(p)).then_some(owner)
    };
    if mech(a).is_some() && mech(a) == mech(b) {
        return Some("one crane's own hoist mechanism");
    }
    None
}
