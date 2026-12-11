use super::*;
use serde_json::json;

fn key(plc: &str, tag: &str) -> serde_json::Value {
    json!({"plc": plc, "tag": tag, "path": format!("{tag}.path")})
}

fn data() -> SiteData {
    let v = json!({
        "heartbeatTimeoutMs": 5000, "plantDb": "Twin_Plant_01",
        "vessels": [
            {"tag": "T2", "kind": "line", "slot": {"plc": "PL", "index": 0}, "eng": [0, 100], "capacityL": 1560.0, "heightMm": 1300,
             "startPct": 84.61538461538461, "overflowPct": 95.0, "overflowTo": "effluent",
             "joint": {"name": "Tank T2 Level", "zeroMm": 1100, "limits": [-1080, 200]}},
            {"tag": "T3", "kind": "line", "slot": {"plc": "PL", "index": 1}, "eng": [0, 100], "capacityL": 1560.0, "heightMm": 1300, "startPct": 50.0},
            {"tag": "TF04", "kind": "tank", "slot": {"plc": "TF", "index": 3}, "eng": [0, 100], "capacityL": 1000.0, "heightMm": 2000, "startPct": 70.0},
            {"tag": "TKE1", "kind": "tank", "slot": {"plc": "WF", "index": 0}, "eng": [0, 100], "capacityL": 15000.0, "heightMm": 3000, "startPct": 40.0},
            {"tag": "TKE2", "kind": "tank", "slot": {"plc": "WF", "index": 1}, "eng": [0, 100], "capacityL": 15000.0, "heightMm": 3000, "startPct": 40.0}
        ],
        "sources": [{"tag": "MAINS", "name": "mains water"}],
        "effluent": [{"vessel": "TKE1", "valve": key("WF", "VWT1-IN")}, {"vessel": "TKE2", "valve": key("WF", "VWT2-IN")}],
        "lines": [
            {"id": "TU-T2", "kind": "supply", "from": "TF04", "to": "T2", "flowLpm": 30,
             "valves": [key("PL", "VT2-CLN"), key("TF", "VTF04-OUT")], "pumps": [key("TF", "P-TF04-M")]},
            {"id": "HV-T2-DRAIN", "kind": "handDrain", "from": "T2", "to": "effluent", "flowLpm": 60, "hand": "HV-T2-DRAIN"},
            {"id": "HV-T3-MAINS", "kind": "handMains", "from": "MAINS", "to": "T3", "flowLpm": 40, "hand": "HV-T3-MAINS"}
        ],
        "handValves": [
            {"id": "HV-T2-DRAIN", "kind": "drain", "tank": "T2", "label": "T2 drain", "body": {"name": "HV-T2-DRAIN hand valve", "at": [0, 0, 0], "diaMm": 90, "lengthMm": 140}},
            {"id": "HV-T3-MAINS", "kind": "mains", "tank": "T3", "label": "T3 mains", "body": {"name": "HV-T3-MAINS hand valve", "at": [0, 0, 0], "diaMm": 90, "lengthMm": 140}}
        ],
        "overflowLpm": 200,
        "stations": [
            {"row": 0, "name": "T1", "tank": null, "dragOutLPerDm2": 0.05},
            {"row": 1, "name": "T2", "tank": "T2", "dragOutLPerDm2": 0.05},
            {"row": 2, "name": "T3", "tank": "T3", "dragOutLPerDm2": 0.05}
        ],
        "jobs": {"db": "Jobs_01_Live", "count": 2},
        "recipes": {"2001": 40.0},
        "tanker": {"callPct": 85.0, "stopPct": 10.0, "hhPct": 95.0, "capacityL": 25000, "pumpLpm": 1500, "hoseS": 60, "speedMmS": 2500,
            "awayS": 900, "route": [[0, 0], [10000, 0], [10000, 5000]], "call": key("WF", "TANKER-CALL"), "tanks": ["TKE1", "TKE2"],
            "bits": {"atBay": {"plc": "WF", "index": 0}, "hoseOn": {"plc": "WF", "index": 1}, "pumping": {"plc": "WF", "index": 2}}}
    });
    match serde_json::from_value::<SiteData>(v) {
        Ok(d) => d,
        Err(e) => panic!("test data: {e}"),
    }
}

fn none(_: &PlcKey) -> Option<f64> {
    None
}

fn run(s: &mut Site, secs: f64, plc: &dyn Fn(&PlcKey) -> Option<f64>, jobs: &[JobNow]) -> SiteOut {
    let mut out = SiteOut::default();
    let mut t = 0.0;
    while t < secs {
        out = s.step(0.5, plc, jobs);
        t += 0.5;
    }
    out
}

fn ix(s: &Site, tag: &str) -> usize {
    match s.vessel(tag) {
        Some(i) => i,
        None => panic!("no vessel {tag}"),
    }
}

#[test]
fn the_generated_file_reads() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../../Source/PlatingLine/PlatingLine_v0.0/site/out/twin_site.json");
    // only on the ITTOOT machine; elsewhere there is nothing to read
    if let Ok(text) = std::fs::read_to_string(&path) {
        let s = match Site::from_json(&text) {
            Ok(s) => s,
            Err(e) => panic!("{e}"),
        };
        assert!(!s.data.vessels.is_empty());
        assert!(s.data.tanker.is_some());
        for l in &s.data.lines {
            assert!(s.vessel(&l.from).is_some() || s.is_source(&l.from), "line {} from {}", l.id, l.from);
            assert!(l.to == EFFLUENT || s.vessel(&l.to).is_some(), "line {} to {}", l.id, l.to);
        }
    }
}

#[test]
fn levels_start_from_the_data_and_the_joint_is_zero_at_the_drawn_depth() {
    let mut s = Site::new(data());
    let out = s.step(0.0, &none, &[]);
    let t2 = out.levels.iter().find(|l| l.0 == "PL" && l.1 == 0).map(|l| l.2).unwrap_or(-1.0);
    assert!((t2 - 84.615).abs() < 0.01, "{t2}");
    let j = out.joints.iter().find(|j| j.0 == "Tank T2 Level").map(|j| j.1).unwrap_or(-999.0);
    assert!(j.abs() < 0.01, "{j}");
}

#[test]
fn a_hand_drain_lowers_the_tank_into_the_first_waste_tank_and_closing_stops_it() {
    let mut s = Site::new(data());
    let (t2, e1, e2) = (ix(&s, "T2"), ix(&s, "TKE1"), ix(&s, "TKE2"));
    let (a, b, c) = (s.litres[t2], s.litres[e1], s.litres[e2]);
    assert_eq!(s.hand_of_body("HV-T2-DRAIN hand valve").as_deref(), Some("HV-T2-DRAIN"));
    assert_eq!(s.toggle_hand("HV-T2-DRAIN"), Some(true));
    run(&mut s, 60.0, &none, &[]);
    assert!((a - s.litres[t2] - 60.0).abs() < 0.01, "{}", s.litres[t2]);
    assert!((s.litres[e1] - b - 60.0).abs() < 0.01);
    assert!((s.litres[e2] - c).abs() < 1e-9);
    assert_eq!(s.toggle_hand("HV-T2-DRAIN"), Some(false));
    let now = s.litres[t2];
    run(&mut s, 30.0, &none, &[]);
    assert!((s.litres[t2] - now).abs() < 1e-9);
    assert_eq!(s.toggle_hand("nothing"), None);
}

#[test]
fn the_effluent_goes_to_the_waste_tank_whose_inlet_the_plc_opened() {
    let mut s = Site::new(data());
    let (e1, e2) = (ix(&s, "TKE1"), ix(&s, "TKE2"));
    let (b, c) = (s.litres[e1], s.litres[e2]);
    s.set_hand("HV-T2-DRAIN", true);
    let plc = |k: &PlcKey| (k.tag == "VWT2-IN").then_some(1.0);
    run(&mut s, 60.0, &plc, &[]);
    assert!((s.litres[e1] - b).abs() < 1e-9);
    assert!((s.litres[e2] - c - 60.0).abs() < 0.01);
}

#[test]
fn mains_fills_without_end_and_stops_when_full() {
    let mut s = Site::new(data());
    let t3 = ix(&s, "T3");
    s.set_hand("HV-T3-MAINS", true);
    run(&mut s, 60.0, &none, &[]);
    assert!((s.litres[t3] - (780.0 + 40.0)).abs() < 0.01, "{}", s.litres[t3]);
    run(&mut s, 3600.0, &none, &[]);
    assert!((s.litres[t3] - 1560.0).abs() < 1e-6);
}

#[test]
fn a_plc_line_runs_only_with_every_valve_open_and_the_pump_running() {
    let mut s = Site::new(data());
    let (t2, tf) = (ix(&s, "T2"), ix(&s, "TF04"));
    s.litres[t2] = 1000.0;
    let (a, b) = (s.litres[t2], s.litres[tf]);
    let some = |k: &PlcKey| (k.tag != "P-TF04-M").then_some(1.0);
    run(&mut s, 60.0, &some, &[]);
    assert!((s.litres[t2] - a).abs() < 1e-9, "pump stopped: no flow");
    let all = |_: &PlcKey| Some(1.0);
    run(&mut s, 60.0, &all, &[]);
    assert!((s.litres[t2] - a - 30.0).abs() < 0.01);
    assert!((b - s.litres[tf] - 30.0).abs() < 0.01);
}

#[test]
fn overflow_spills_to_the_effluent_main() {
    let mut s = Site::new(data());
    let (t2, e1) = (ix(&s, "T2"), ix(&s, "TKE1"));
    s.litres[t2] = 1560.0;
    let b = s.litres[e1];
    run(&mut s, 120.0, &none, &[]);
    assert!((s.litres[t2] - 1560.0 * 0.95).abs() < 0.01, "{}", s.litres[t2]);
    assert!((s.litres[e1] - b - 1560.0 * 0.05).abs() < 0.01);
}

#[test]
fn a_jig_carries_liquid_out_of_one_tank_into_the_next_and_drips_off_in_a_dry_station() {
    let mut s = Site::new(data());
    let (t2, t3) = (ix(&s, "T2"), ix(&s, "T3"));
    let (a, b) = (s.litres[t2], s.litres[t3]);
    let j = |state, station| [JobNow { state, station, recipe: 2001 }];
    s.step(0.1, &none, &j(JOB_IN_STATION, 1));
    s.step(0.1, &none, &j(JOB_ON_HOIST, 1));
    // 40 dm2 x 0.05 L/dm2
    assert!((a - s.litres[t2] - 2.0).abs() < 1e-9);
    s.step(0.1, &none, &j(JOB_ON_HOIST, 2));
    s.step(0.1, &none, &j(JOB_IN_STATION, 2));
    assert!((s.litres[t3] - b - 2.0).abs() < 1e-9);
    // out of T3 (2 L lost to the dry station T1)
    s.step(0.1, &none, &j(JOB_ON_HOIST, 2));
    s.step(0.1, &none, &j(JOB_IN_STATION, 0));
    assert!((s.litres[t3] - b).abs() < 1e-9);
    assert!((s.dragged_out.get("T2").copied().unwrap_or(0.0) - 2.0).abs() < 1e-9);
    // a free job drops what it knew
    s.step(0.1, &none, &j(0, 0));
    // a recipe not listed takes the default jig area
    s.data.default_jig_area_dm2 = 10.0;
    let before = s.litres[t2];
    let k = |state, station| [JobNow { state, station, recipe: 9999 }];
    s.step(0.1, &none, &k(JOB_IN_STATION, 1));
    s.step(0.1, &none, &k(JOB_ON_HOIST, 1));
    assert!((before - s.litres[t2] - 0.5).abs() < 1e-9);
}

#[test]
fn the_tanker_comes_when_called_pumps_to_the_stop_and_leaves() {
    let mut s = Site::new(data());
    let (e1, e2) = (ix(&s, "TKE1"), ix(&s, "TKE2"));
    s.litres[e1] = 13000.0;
    s.litres[e2] = 2000.0;
    let stop = 0.10 * 15000.0;
    // the PLC's call: latched above callPct, held to stopPct (the twin only reads it; here a simple stand-in)
    let call = std::cell::Cell::new(true);
    run(&mut s, 1.0, &none, &[]);
    assert_eq!(s.tanker.state, TankerState::Away, "no call: stays away");
    let mut last = None;
    let mut seen = Vec::new();
    for _ in 0..4000 {
        let c = call.get();
        last = Some(s.step(0.5, &|k: &PlcKey| (k.tag == "TANKER-CALL").then_some(if c { 1.0 } else { 0.0 }), &[]));
        if s.litres.get(e1).copied().unwrap_or(0.0).max(s.litres.get(e2).copied().unwrap_or(0.0)) <= stop {
            call.set(false);
        }
        if seen.last() != Some(&s.tanker.state) {
            seen.push(s.tanker.state);
        }
        if s.tanker.trips == 1 {
            break;
        }
    }
    use TankerState::*;
    assert_eq!(seen, vec![DrivingIn, Connecting, Pumping, Disconnecting, DrivingOut, Away]);
    assert!(s.litres[e1] <= stop + 30.0 && s.litres[e2] <= stop + 30.0, "{} {}", s.litres[e1], s.litres[e2]);
    assert!(s.tanker.pumped_l > 11000.0);
    // gone: the bay bits are off, back at the road's start
    let out = last.unwrap_or_default();
    assert!(out.bits.iter().all(|b| !b.2));
    let p = out.tanker.unwrap_or_default();
    assert!(p.x.abs() < 1.0 && p.y.abs() < 1.0);
    // and it stays away for awayS even if called again
    let again = |_: &PlcKey| Some(1.0);
    run(&mut s, 10.0, &again, &[]);
    assert_eq!(s.tanker.state, Away);
}

#[test]
fn the_tanker_stops_when_full_and_bits_follow_its_state() {
    let mut d = data();
    if let Some(t) = d.tanker.as_mut() {
        t.capacity_l = 3000.0;
    }
    let mut s = Site::new(d);
    let (e1, e2) = (ix(&s, "TKE1"), ix(&s, "TKE2"));
    s.litres[e1] = 13000.0;
    s.litres[e2] = 13000.0;
    let on = |_: &PlcKey| Some(1.0);
    let mut pumping_seen = false;
    for _ in 0..2000 {
        let out = s.step(0.5, &on, &[]);
        let bit = |i: usize| out.bits.iter().any(|b| b.1 == i && b.2);
        if s.tanker.state == TankerState::Pumping {
            pumping_seen = true;
            assert!(bit(0) && bit(1) && bit(2));
        }
        if s.tanker.state == TankerState::DrivingIn {
            assert!(!bit(0));
        }
        if s.tanker.state == TankerState::DrivingOut {
            break;
        }
    }
    assert!(pumping_seen);
    assert!((s.tanker.litres - 3000.0).abs() < 1e-6);
    assert!((26000.0 - s.litres[e1] - s.litres[e2] - 3000.0).abs() < 1e-6);
}

#[test]
fn the_tanker_pose_follows_the_road() {
    let mut s = Site::new(data());
    let Some(tk) = s.data.tanker.clone() else { panic!("tanker") };
    s.tanker.state = TankerState::DrivingIn;
    s.tanker.along_mm = 5000.0;
    let p = s.tanker_pose(&tk);
    assert!((p.x - 5000.0).abs() < 1e-9 && p.y.abs() < 1e-9 && p.heading_deg.abs() < 1e-9);
    s.tanker.along_mm = 12000.0;
    let p = s.tanker_pose(&tk);
    assert!((p.x - 10000.0).abs() < 1e-9 && (p.y - 2000.0).abs() < 1e-9 && (p.heading_deg - 90.0).abs() < 1e-9);
    s.tanker.state = TankerState::DrivingOut;
    let p = s.tanker_pose(&tk);
    assert!((p.heading_deg - 270.0).abs() < 1e-9);
    s.tanker.along_mm = 1e9;
    let p = s.tanker_pose(&tk);
    assert!((p.x - 10000.0).abs() < 1e-9 && (p.y - 5000.0).abs() < 1e-9);
}

#[test]
fn hostile_data_never_panics() {
    let mut s = Site::new(SiteData { jobs: JobsData { count: 0, ..JobsData::default() }, ..SiteData::default() });
    let jobs = [JobNow { state: 2, station: 99, recipe: -1 }, JobNow { state: 3, station: -5, recipe: 0 }];
    s.step(f64::NAN, &|_| Some(f64::NAN), &jobs);
    s.step(1e12, &|_| Some(1.0), &jobs);
    s.set_from_eng(99, 50.0);
    assert!(Site::from_json("{not json").is_err());
    let mut d = data();
    d.vessels[0].capacity_l = 0.0;
    d.vessels[0].eng = vec![];
    if let Some(t) = d.tanker.as_mut() {
        t.route = vec![vec![], vec![1.0]];
    }
    let mut s = Site::new(d);
    s.step(1.0, &|_| Some(1.0), &jobs);
}

#[test]
fn the_plant_runs_at_the_plcs_time_scale_and_a_bad_scale_is_real_time() {
    let mut d = data();
    d.time_scale = Some(PlcKey { plc: "PL".into(), tag: String::new(), path: "Api_01.settings.simTimeScale".into() });
    for (scale, litres) in [(Some(10.0), 600.0), (None, 60.0), (Some(f64::NAN), 60.0), (Some(-3.0), 60.0), (Some(MAX_TIME_SCALE * 2.0), 60.0)] {
        let mut s = Site::new(d.clone());
        let t2 = ix(&s, "T2");
        let a = s.litres[t2];
        s.toggle_hand("HV-T2-DRAIN");
        let plc = move |k: &PlcKey| if k.path == "Api_01.settings.simTimeScale" { scale } else { None };
        run(&mut s, 30.0, &plc, &[]);
        assert!((a - s.litres[t2] - litres / 2.0).abs() < 0.01, "scale {scale:?}: {} L out", a - s.litres[t2]);
    }
}
