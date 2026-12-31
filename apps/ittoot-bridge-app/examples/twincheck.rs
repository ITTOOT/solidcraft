//! Runs twin library command files (made by `twinlib build --out`) in a running Solidcraft and reports, for each file, whether every command was
//! accepted and what the model then holds (bodies, overall box in mm). Used to check that library parts really build, and that a mirrored GLB imports.
//! usage: twincheck <control port> <token> <commands.json> [more.json ...]   (the token is the one Solidcraft was started with)
use serde_json::{Value, json};

fn app() -> solidcraft_control::auth::App {
    solidcraft_control::auth::App { name: "Solidcraft", data_dir: || None, env: |_| None, utc: |s| s.to_string(), default_port: 0 }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let port = args.get(1).ok_or("usage: twincheck <port> <token> <file.json>...")?;
    let token = args.get(2).ok_or("no token")?;
    let mut conn = solidcraft_control::client::Connection::new(app(), &format!("127.0.0.1:{port}"), Some(token.trim()));
    let mut bad = 0;
    for file in &args[3..] {
        let cmds: Vec<Value> =
            serde_json::from_str(&std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?).map_err(|e| format!("{file}: {e}"))?;
        if std::env::var("TWINCHECK_KEEP").is_err() {
            let _ = conn.ask("engine.execute", json!({"command": "file.new", "params": {}}));
        }
        let mut failed = None;
        for (i, c) in cmds.iter().enumerate() {
            if let Err(e) = conn.ask("engine.execute", json!({"command": c["command"], "params": c["params"]})) {
                failed = Some(format!("command {i} {}: {e}", c["command"]));
                break;
            }
        }
        let m = conn.ask("engine.execute", json!({"command": "inspect.measure", "params": {"summary": true}})).map_err(|e| e.to_string())?;
        let bodies = m["result"]["bodies"].as_array().cloned().unwrap_or_default();
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for b in &bodies {
            for k in 0..3 {
                if let (Some(a), Some(z)) =
                    (b["bbox"]["min"][k].as_f64().or(b["bbox"][0][k].as_f64()), b["bbox"]["max"][k].as_f64().or(b["bbox"][1][k].as_f64()))
                {
                    lo[k] = lo[k].min(a);
                    hi[k] = hi[k].max(z);
                }
            }
        }
        let size = if bodies.is_empty() {
            "empty".to_string()
        } else {
            format!("{:.0} x {:.0} x {:.0} mm from ({:.0},{:.0},{:.0})", hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2], lo[0], lo[1], lo[2])
        };
        // TWINCHECK_PROPS=name:1,other:1 prints each occurrence's physical properties (centre of mass in the world: where it was placed)
        for occ in std::env::var("TWINCHECK_PROPS").unwrap_or_default().split(',').filter(|x| !x.is_empty()) {
            match conn.ask("engine.execute", json!({"command": "occurrence.properties", "params": {"occurrence": occ}})) {
                Ok(o) => println!("PROPS {occ}: {}", o["result"].to_string().chars().take(500).collect::<String>()),
                Err(e) => println!("PROPS {occ}: {e}"),
            }
        }
        // TWINCHECK_SHOT=<folder>: a picture of what each file built, to look at
        if let Ok(dir) = std::env::var("TWINCHECK_SHOT") {
            let _ = conn.ask("engine.execute", json!({"command": "view.fit", "params": {}}));
            let name = std::path::Path::new(file).file_stem().and_then(|x| x.to_str()).unwrap_or("shot");
            std::thread::sleep(std::time::Duration::from_millis(1500));
            match conn.ask("ui.render", json!({"path": format!("{dir}/{name}.png"), "width": 900, "height": 600})) {
                Ok(_) => println!("SHOT {dir}/{name}.png"),
                Err(e) => println!("SHOT failed: {e}"),
            }
        }
        match failed {
            None => println!("OK   {file}: {} commands, {} bodies, {size}", cmds.len(), bodies.len()),
            Some(e) => {
                bad += 1;
                println!("FAIL {file}: {e}");
            }
        }
    }
    if bad > 0 {
        return Err(format!("{bad} file(s) failed"));
    }
    Ok(())
}
