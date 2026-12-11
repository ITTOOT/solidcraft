//! The site's field on the twin, from the command line: the twin as the PLANT of every PLC in `twin_site.json` (see `src/fieldsite.rs`).
//!
//! usage: platingsite <twin_site.json> [seconds] [--write] [--offline [--call]] [--solidcraft <port> [--no-build] [--build-design <model-script.json>]] [--open HV-..@s ...] [--start TAG=PCT ...]
//! - `--build-design`: first build that design's model in the Solidcraft (an empty one), then the hand valves and the tanker;
//! - `--write`: write the PLCs' plant blocks (`Twin_Plant_01`); without it the PLCs are only read;
//! - `--offline`: no PLC (every valve shut, no jobs); `--call` then calls the tanker, to run the model side alone;
//! - `--open HV-T4-DRAIN@10`: open that hand valve 10 s in (again to close it), as a click in the model would;
//! - `--start TKE1=86`: the plant starts with that vessel at that level (% of its range), instead of the PLC's level: a test fixture, as
//!   if the tank had been filled before the run (the twin is the plant, so this is the field, not a PLC write).
//!
//! Prints the events, each tank that moved, and the tanker's trips.
#[path = "../src/fieldsite.rs"]
mod fieldsite;

use fieldsite::{Field, FieldOptions};
use std::time::{Duration, Instant};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).ok_or("usage: platingsite <twin_site.json> [seconds] [--write] [--offline [--call]] [--solidcraft <port> [--no-build]] [--open HV-..@s]")?;
    let secs: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(120.0);
    let has = |f: &str| args.iter().any(|a| a == f);
    let port = args.iter().position(|a| a == "--solidcraft").and_then(|i| args.get(i + 1)).and_then(|p| p.parse::<u16>().ok());
    let design = args.iter().position(|a| a == "--build-design").and_then(|i| args.get(i + 1)).cloned();
    let build = port.is_some() && !has("--no-build");
    let opts = FieldOptions { write: has("--write"), offline: has("--offline"), force_call: has("--call"), solidcraft: port, build: build && design.is_none() };
    let mut toggles: Vec<(f64, String)> = args
        .windows(2)
        .filter(|w| w[0] == "--open")
        .filter_map(|w| w[1].split_once('@').and_then(|(id, t)| t.parse().ok().map(|t| (t, id.to_string()))))
        .collect();
    toggles.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut f = Field::open(path, opts)?;
    if let Some(script) = design {
        println!("building the design: {} commands", f.build_design(&script)?);
        if build {
            f.build_model();
        }
    }
    for w in args.windows(2).filter(|w| w[0] == "--start") {
        let (tag, pct) = w[1].split_once('=').ok_or(format!("--start {}: give TAG=PCT", w[1]))?;
        let pct: f64 = pct.parse().map_err(|_| format!("--start {}: {pct} is not a number", w[1]))?;
        let i = f.site.data.vessels.iter().position(|v| v.tag == tag).ok_or(format!("--start: no vessel {tag}"))?;
        f.site.set_from_eng(i, pct);
        println!("{tag} starts at {:.1} %", f.site.pct(i));
    }
    let before: Vec<f64> = (0..f.site.data.vessels.len()).map(|i| f.site.pct(i)).collect();
    let start = Instant::now();
    let mut last = start;
    while start.elapsed().as_secs_f64() < secs {
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f64();
        last = now;
        let t = start.elapsed().as_secs_f64();
        while toggles.first().is_some_and(|(at, _)| *at <= t) {
            let (_, id) = toggles.remove(0);
            f.toggle(&id);
        }
        f.tick(dt);
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("tanks that moved (% of capacity):");
    for (i, v) in f.site.data.vessels.iter().enumerate() {
        let now = f.site.pct(i);
        if (now - before[i]).abs() > 0.01 {
            println!("  {} {:.2} -> {:.2}", v.tag, before[i], now);
        }
    }
    let t = &f.site.tanker;
    println!("tanker: {} ({} trips, {:.0} L pumped); write errors {}", t.state.text(), t.trips, t.pumped_l, f.write_errors);
    println!("PLCs: {}", f.connected().iter().map(|(k, up)| format!("{k} {}", if *up { "up" } else { "down" })).collect::<Vec<_>>().join(", "));
    Ok(())
}
