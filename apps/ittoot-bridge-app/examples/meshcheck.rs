//! Checks a design built in the Enhanced (mesh) standard the way the bridge builds and colours it, in a running Solidcraft:
//! the plan from the design (`designmodel::from_design`), the motors and sensors the bridge adds, the bridge's own command
//! script (`ModelPlan::commands`), then the colours it sends: production, the testing look while each axis moves, standing again.
//! Every command must be accepted (a colour naming a body Solidcraft does not have refuses the whole command), and each mesh
//! body of a moving part must take its axis' state colour and get its own look back.
//! usage: meshcheck <design folder> <control port> [shots folder]
use ittoot_bridge::devices::{Kind, MOVING_GREEN, OFF_RED, Shade, add_devices, colour_commands};
use ittoot_bridge::infer::{SensorPoint, StationPoint};
use ittoot_bridge::model::{JointPlan, ModelPlan};
use serde_json::{Value, json};

fn app() -> solidcraft_control::auth::App {
    solidcraft_control::auth::App { name: "Solidcraft", data_dir: || None, env: |_| None, utc: |s| s.to_string(), default_port: 0 }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let dir = args.get(1).ok_or("usage: meshcheck <design folder> <control port> [shots folder]")?;
    let port = args.get(2).ok_or("no control port")?;
    let shots = args.get(3).cloned();
    let design: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/design.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let script: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/model-script.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let token = std::fs::read_to_string(format!("{}/SolidCraft/control/{port}.token", std::env::var("LOCALAPPDATA").unwrap_or_default()))
        .map_err(|e| format!("no token: {e}"))?;
    let mut conn = solidcraft_control::client::Connection::new(app(), &format!("127.0.0.1:{port}"), Some(token.trim()));

    // the PLC side as the bridge infers it: three axes, the stations of the design, the end limits of X
    let j = |name: &str, letter: char, i: i64, hi: f64| JointPlan {
        name: name.into(),
        letter,
        axis_index: i,
        a: String::new(),
        b: String::new(),
        origin: [0.0; 3],
        axis: [0.0; 3],
        limits: (0.0, hi),
        drive_limits: (0.0, hi),
        map: Vec::new(),
    };
    let base =
        ModelPlan { joints: vec![j("Axis X", 'X', 0, 40000.0), j("Axis Y", 'Y', 1, 400.0), j("Axis Z", 'Z', 2, 1220.0)], ..Default::default() };
    let stations: Vec<StationPoint> = design["geometry"]["stationX"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|s| StationPoint {
            name: s["id"].as_str().unwrap_or("").into(),
            x: s["x"].as_f64().unwrap_or(0.0),
            y: Some(0.0),
            z_up: Some(0.0),
            z_down: Some(1220.0),
            width: Some(300.0),
        })
        .collect();
    let mut plan = ittoot_bridge::designmodel::from_design(&base, &design, script, &stations)?;
    let reach = plan.joints.first().map(|j| j.limits.1).unwrap_or(0.0);
    let sensors = [
        SensorPoint { axis: 0, pos: 0.0, name: "X low limit".into(), high_end: false },
        SensorPoint { axis: 0, pos: reach, name: "X high limit".into(), high_end: true },
    ];
    add_devices(&mut plan, &sensors, &stations, &[]);
    println!("plan: {} parts, {} joints, {} devices, {} mesh parts", plan.parts.len(), plan.joints.len(), plan.devices.len(), plan.meshes.len());

    let mut bad = 0;
    let send = |what: &str, cmds: &[Value], conn: &mut solidcraft_control::client::Connection| -> usize {
        let mut failed = 0;
        for (i, c) in cmds.iter().enumerate() {
            if let Err(e) = conn.ask("engine.execute", json!({"command": c["command"], "params": c["params"]})) {
                failed += 1;
                if failed <= 3 {
                    println!("  {what}: command {i} {} refused: {e}", c["command"]);
                }
            }
        }
        println!("{} {what}: {} commands", if failed == 0 { "OK  " } else { "FAIL" }, cmds.len());
        failed
    };
    let _ = conn.ask("engine.execute", json!({"command": "file.new", "params": {}}));
    let t = std::time::Instant::now();
    bad += send("build (the bridge's script: the design's, the devices, the colours)", &plan.commands(), &mut conn);
    println!("     built in {:.1} s", t.elapsed().as_secs_f64());
    let _ = conn.ask("ui.set", json!({"perspective": true}));
    let x0 = plan.joints.first().map(|j| j.origin[0]).unwrap_or(0.0);
    let _ = conn.ask("ui.camera", json!({"target": [x0 + 600.0, 0, 2400], "yaw": -0.9, "pitch": 0.25, "distance": 6500}));

    // the look of a body: its colour as Solidcraft holds it now
    let look = |conn: &mut solidcraft_control::client::Connection, body: &str| -> String {
        conn.ask("engine.execute", json!({"command": "appearance.list", "params": {"body": body}})).map(|v| v.to_string()).unwrap_or_default()
    };
    let shot = |conn: &mut solidcraft_control::client::Connection, name: &str| {
        if let Some(s) = &shots {
            let _ = conn.ask("ui.render", json!({"path": format!("{s}/{name}.png"), "width": 1400, "height": 900, "grid": false, "axes": false}));
        }
    };
    let motor = |name: &str, rgb: [u8; 3]| Shade { name: name.into(), kind: Kind::Motor, rgb, state: String::new(), number: String::new() };
    let mesh_body =
        |part: &str| plan.meshes.iter().find(|m| plan.joints.iter().any(|j| j.b == part) && m.part == part).and_then(|m| m.bodies.first().cloned());
    let bridge = plan.joints.iter().find(|j| j.letter == 'X').map(|j| j.b.clone()).unwrap_or_default();

    bad += send("production look (own looks, no state colours)", &colour_commands(&plan, &[]), &mut conn);
    shot(&mut conn, "meshcheck_production");
    let moving = [motor("Motor X", MOVING_GREEN), motor("Motor Y", MOVING_GREEN), motor("Motor Z", OFF_RED)];
    bad += send("testing look: X and Y moving, Z off", &colour_commands(&plan, &moving), &mut conn);
    if let Some(b) = mesh_body(&bridge) {
        let l = look(&mut conn, &b.name);
        let green = ittoot_bridge::devices::hex(MOVING_GREEN);
        println!("{} the bridge's mesh body {:?} shows the X motor's state colour {green}", if l.contains(&green) { "OK  " } else { "FAIL" }, b.name);
        if !l.contains(&green) {
            bad += 1;
            println!("     appearance: {}", l.chars().take(300).collect::<String>());
        }
    }
    shot(&mut conn, "meshcheck_testing_moving");
    bad += send("testing look: standing again (own looks come back)", &colour_commands(&plan, &[]), &mut conn);
    if let Some(b) = mesh_body(&bridge) {
        let l = look(&mut conn, &b.name);
        let own = ittoot_bridge::devices::hex(b.rgb);
        println!("{} the bridge's mesh body {:?} has its own look {own} back", if l.contains(&own) { "OK  " } else { "FAIL" }, b.name);
        if !l.contains(&own) {
            bad += 1;
        }
    }
    // the moving parts move with their meshes: drive the axes as the bridge does
    let drive: Vec<Value> = plan
        .joints
        .iter()
        .map(|j| json!({"command": "joint.drive", "params": {"joint": j.name, "value": (j.drive_limits.0 + j.drive_limits.1) / 2.0, "quiet": true}}))
        .collect();
    bad += send("joints driven to mid travel", &drive, &mut conn);
    let mid = plan.joints.first().map(|j| (j.drive_limits.0 + j.drive_limits.1) / 2.0).unwrap_or(0.0);
    let _ = conn.ask("ui.camera", json!({"target": [x0 + mid, 0, 2200], "yaw": -0.9, "pitch": 0.25, "distance": 7000}));
    shot(&mut conn, "meshcheck_moved");
    if let Some(m) = plan.meshes.iter().find(|m| m.part == bridge) {
        let occ = format!("{}:1", m.part);
        match conn.ask("engine.execute", json!({"command": "occurrence.properties", "params": {"occurrence": occ}})) {
            Ok(v) => {
                let xs: Vec<f64> = v["result"]["bodies"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .filter(|b| m.bodies.iter().any(|x| b["name"] == x.name.as_str()))
                    .filter_map(|b| Some((b["bbox"]["min"][0].as_f64()? + b["bbox"]["max"][0].as_f64()?) / 2.0))
                    .collect();
                let at = xs.iter().sum::<f64>() / xs.len().max(1) as f64;
                let ok = !xs.is_empty() && (at - (x0 + mid)).abs() < 600.0;
                println!(
                    "{} the bridge's mesh moved with Gantry X: its bodies are centred at x {at:.0} mm, the joint at {:.0} mm",
                    if ok { "OK  " } else { "FAIL" },
                    x0 + mid
                );
                if !ok {
                    bad += 1;
                }
            }
            Err(e) => {
                bad += 1;
                println!("FAIL occurrence.properties {occ}: {e}");
            }
        }
    }
    if bad > 0 { Err(format!("{bad} checks failed")) } else { Ok(()) }
}
