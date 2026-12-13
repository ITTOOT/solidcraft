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
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../Source/PlatingLine/PlatingLine_v0.0/site/out/twin_site.json");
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
        // the model's settings: every part has a point; the line's tanks are parts of the model too (the line design), and a part the
        // user may operate that the PLC has a fault slot for says what the PLC commands it with
        if !s.data.tags.model.is_empty() {
            for m in &s.data.tags.model {
                assert!(m.at.len() == 3 && m.at.iter().all(|x| x.is_finite()), "{} has no point", m.tag);
            }
            for v in s.data.vessels.iter().filter(|v| v.kind == "line") {
                assert!(s.model_part(&v.tag).is_some(), "line tank {} is not a part of the model", v.tag);
            }
            for f in s.data.faults.iter().filter(|f| s.model_part(&f.slot.tag).is_some_and(|m| m.allow_activation)) {
                assert!(!f.cmd.is_empty(), "{} can be operated but has no PLC command to read", f.slot.tag);
            }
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

// ---------------------------------------------------------------- process values (whole-plant emulation)

fn pkey(plc: &str, tag: &str, path: &str) -> serde_json::Value {
    json!({"plc": plc, "tag": tag, "path": path})
}

/// The test site with process data: a heated tank (T2), a rinse (T3), the effluent tank with pH dosing (TKE1), an RO unit, a DI unit,
/// a filter and a VFD pump, and the PLC rows they feed.
fn process_data() -> SiteData {
    let mut d = data();
    let p = json!({
        "ambientC": 20.0, "boilC": 100.0, "waterKjPerLK": 4.186,
        "sources": {"MAINS": {"tempC": 12.0, "condUs": 450.0, "ph": 7.5}},
        "vesselDefaults": {"tempC": 20.0, "ph": 7.0, "condUs": 400.0, "lossKwPerC": 0.1, "bufferMolPerLPh": 0.002},
        "vessels": [{"match": "^T2$", "condUs": 40000.0, "tempC": 50.0}],
        "extra": [{"tag": "DRY", "heatCapKjPerK": 400.0, "lossKwPerC": 0.6}],
        "heaters": [{"vessel": "T2", "kw": 45.0, "keys": [pkey("PL", "VT2-STEAM", "steam2")]}],
        "dosing": [{"tag": "QC-PH-A", "vessel": "TKE1", "sign": 1.0, "lps": 0.02, "molPerL": 2.5, "keys": [pkey("WF", "DOS1-PA", "dose")]}],
        "leak": {"lpm": 20.0, "detectors": {"TF04": {"plc": "TF", "index": 0, "tag": "LD-TF04"}}},
        "pumps": [{"id": "P-RO1", "tag": "P-RO1", "run": [pkey("WT", "P-RO1", "roFwd")], "speed": pkey("WT", "P-RO1", "roSpeed"),
                   "headBar": 3.0, "flowLpm": 120.0, "rampPctS": 20.0, "staticBar": 0.2}],
        "ro": [{"id": "RO1", "pump": "P-RO1", "valves": [pkey("WT", "VRO1-IN", "roIn")], "feed": "MAINS", "rejectionPct": 98.0, "permeateLpm": 40.0,
                "feedBarClean": 8.0, "barPerFoulingPct": 0.04, "flowLossPerFoulingPct": 0.006, "rejectionLossPerFoulingPct": 0.004, "foulingPct": 5.0}],
        "di": [{"id": "MB1", "valves": [pkey("WT", "VMB1-IN", "mbIn")], "flowLpm": 30.0, "capacityL": 1000.0, "resinPct": 20.0,
                "inletCondUs": 12.0, "outletGoodUs": 0.2, "breakPct": 15.0}],
        "filters": [{"id": "MMF1", "valves": [pkey("WT", "VMMF1-IN", "mmfIn")], "backwash": pkey("WT", "VMMF1-BW", "mmfBw"), "flowLpm": 60.0,
                     "dpCleanBar": 0.15, "dpPerFoulingPct": 0.012, "foulingPctPerM3": 0.5, "backwashPctPerS": 0.5, "foulingPct": 10.0}]
    });
    d.process = match serde_json::from_value(p) {
        Ok(p) => p,
        Err(e) => panic!("process data: {e}"),
    };
    let row = |plc: &str, i: usize, tag: &str, of: &str, q: &str, limits: serde_json::Value, units: &str, scale: f64| -> AnalogData {
        match serde_json::from_value(json!({"slot": {"plc": plc, "index": i, "tag": tag}, "of": of, "quantity": q, "units": units, "eng": [0, 100],
                "limits": limits, "scale": scale, "value": pkey(plc, tag, &format!("{tag}.value"))}))
        {
            Ok(a) => a,
            Err(e) => panic!("analog row: {e}"),
        }
    };
    d.analog = vec![
        row("PL", 0, "TT-T2", "T2", "temp", json!({"H": 80.0, "HH": 88.0}), "degC", 1.0),
        row("PL", 1, "CT-T3", "T3", "cond", json!({"H": 1500.0}), "uS/cm", 1.0),
        row("WF", 0, "TKE1-AT", "TKE1", "ph", json!({"LL": 4.0, "L": 6.0, "H": 9.0, "HH": 11.0}), "pH", 1.0),
        row("WT", 0, "CT-RO1", "RO1", "permeateCond", json!({}), "uS/cm", 1.0),
        row("WT", 1, "PT-RO1", "RO1", "feedPressure", json!({"H": 10.0}), "bar", 1.0),
        row("WT", 2, "CT-MB1", "MB1", "outletCond", json!({"H": 10.0}), "uS/cm", 1.0),
        row("WT", 3, "PDT-MMF1", "MMF1", "dp", json!({"H": 0.8}), "bar", 1.0),
        row("PL", 2, "CT-T2", "T2", "cond", json!({}), "mS/cm", 0.001),
    ];
    d.faults = vec![
        match serde_json::from_value(json!({"slot": {"plc": "WT", "index": 0, "tag": "P-RO1"}, "kind": "revmotor"})) {
            Ok(f) => f,
            Err(e) => panic!("fault row: {e}"),
        },
        match serde_json::from_value(json!({"slot": {"plc": "TF", "index": 3, "tag": "VTF04-OUT"}, "kind": "valve"})) {
            Ok(f) => f,
            Err(e) => panic!("fault row: {e}"),
        },
    ];
    d
}

fn plc_of<'a>(values: &'a [(&'a str, f64)]) -> impl Fn(&PlcKey) -> Option<f64> + 'a {
    move |k: &PlcKey| values.iter().find(|(p, _)| *p == k.path).map(|(_, v)| *v)
}

fn analog_out(out: &SiteOut, plc: &str, i: usize) -> f64 {
    out.analog.iter().find(|(p, x, _)| p == plc && *x == i).map(|(_, _, v)| *v).unwrap_or(f64::NAN)
}

#[test]
fn a_heater_warms_its_tank_against_the_heat_loss_and_a_stuck_heater_heats_whatever_the_plc_asks_up_to_the_boil() {
    let mut s = Site::new(process_data());
    let t0 = s.value("T2", "temp").unwrap_or(s.proc.props["T2"].temp_c);
    // heater off: the tank cools towards the room
    let out = run(&mut s, 600.0, &none, &[]);
    let cooled = analog_out(&out, "PL", 0);
    assert!(cooled < t0 && cooled > 20.0, "{t0} -> {cooled}");
    // heater on (PLC opens the steam valve): it warms
    let steam = [("steam2", 1.0)];
    let out = run(&mut s, 1200.0, &plc_of(&steam), &[]);
    let warmed = analog_out(&out, "PL", 0);
    assert!(warmed > cooled + 2.0, "{cooled} -> {warmed}");
    // heater stuck on with the PLC's valve shut: it still heats, and stops at the boil
    let r = s.apply(&Action { item: "VT2-STEAM".into(), set: "fault".into(), fault: Some(FaultKind::HeaterOn), ..Action::default() });
    assert!(r.is_ok(), "{r:?}");
    let out = run(&mut s, 3600.0 * 4.0, &none, &[]);
    let hot = analog_out(&out, "PL", 0);
    assert!(hot > warmed + 10.0 && hot <= 100.0, "{warmed} -> {hot}");
    // the live tag says alarm (past HH 88): the chip names the fault, the panel has the heater's row and the temperature past HH
    let tag = s.tags().into_iter().find(|t| t.id == "T2").unwrap_or_default();
    assert_eq!(tag.state, TagState::Alarm, "{}", tag.text);
    assert_eq!(tag.text, "T2  heater stuck on");
    assert!(tag.rows.iter().any(|r| r.label == "VT2-STEAM" && r.value == "heater stuck on" && r.state == TagState::Alarm), "{:?}", tag.rows);
    assert!(tag.rows.iter().any(|r| r.label == "TT-T2 temperature" && r.state == TagState::Alarm), "{:?}", tag.rows);
    // cleared: the tank cools again
    assert!(s.apply(&Action { item: "VT2-STEAM".into(), set: "clear".into(), ..Action::default() }).is_ok());
    let out = run(&mut s, 600.0, &none, &[]);
    assert!(analog_out(&out, "PL", 0) < hot);
}

#[test]
fn effluent_ph_drifts_down_and_the_dosing_pump_brings_it_back() {
    let mut s = Site::new(process_data());
    assert!(s.apply(&Action { item: "TKE1".into(), set: "phDrift".into(), value: -0.05, ..Action::default() }).is_ok());
    let out = run(&mut s, 600.0, &none, &[]);
    let drifted = analog_out(&out, "WF", 0);
    assert!((drifted - (7.0 - 0.5)).abs() < 0.05, "{drifted}");
    // the PLC runs its caustic dosing pump: pH rises against the drift
    let dose = [("dose", 1.0)];
    let out = run(&mut s, 300.0, &plc_of(&dose), &[]);
    let dosed = analog_out(&out, "WF", 0);
    assert!(dosed > drifted + 0.2, "{drifted} -> {dosed}");
    // the reagent adds a little liquid
    let tke1 = s.vessel("TKE1").unwrap_or(0);
    assert!(s.litres[tke1] > 15000.0 * 0.4);
}

#[test]
fn a_rinse_gets_saltier_with_drag_in_and_fresher_with_mains_feed() {
    let mut s = Site::new(process_data());
    let t3 = s.vessel("T3").unwrap_or(0);
    let c0 = s.proc.props["T3"].cond_us;
    // a jig from T2 (40 mS/cm) into T3, repeatedly
    for k in 0..40 {
        let a = [JobNow { state: JOB_IN_STATION, station: 1, recipe: 2001 }];
        let b = [JobNow { state: JOB_ON_HOIST, station: 2, recipe: 2001 }];
        let c = [JobNow { state: JOB_IN_STATION, station: 2, recipe: 2001 }];
        let free = [JobNow::default()];
        for jobs in [&a[..], &b[..], &c[..], &free[..]] {
            s.step(0.5, &none, jobs);
        }
        let _ = k;
    }
    let salty = s.proc.props["T3"].cond_us;
    assert!(salty > c0 + 100.0, "{c0} -> {salty}");
    // mains feed through the hand valve: it falls
    s.litres[t3] = 0.5 * 1560.0;
    assert!(s.set_hand("HV-T3-MAINS", true));
    let out = run(&mut s, 600.0, &none, &[]);
    let fresh = analog_out(&out, "PL", 1);
    assert!(fresh < salty, "{salty} -> {fresh}");
    // T2's conductivity reaches its mS/cm row scaled
    assert!((analog_out(&out, "PL", 2) - 40.0).abs() < 1.0, "{}", analog_out(&out, "PL", 2));
}

#[test]
fn ro_permeate_follows_fouling_and_the_pump_speed_follows_the_vfd_reference() {
    let mut s = Site::new(process_data());
    let vals = [("roFwd", 1.0), ("roSpeed", 80.0), ("roIn", 1.0)];
    let out = run(&mut s, 10.0, &plc_of(&vals), &[]);
    assert!((s.value("P-RO1", "speed").unwrap_or(0.0) - 80.0).abs() < 1e-6, "ramped to the reference");
    let clean_cond = analog_out(&out, "WT", 0);
    let clean_bar = analog_out(&out, "WT", 1);
    assert!(clean_cond < 20.0 && clean_bar > 4.0, "{clean_cond} {clean_bar}");
    assert!(s.apply(&Action { item: "RO1".into(), set: "fouling".into(), value: 80.0, ..Action::default() }).is_ok());
    let out = run(&mut s, 1.0, &plc_of(&vals), &[]);
    assert!(analog_out(&out, "WT", 0) > clean_cond * 3.0, "permeate worse");
    assert!(analog_out(&out, "WT", 1) > clean_bar, "feed pressure up");
    // a trip: the pump stops at once and the PLC's fault slot says tripped
    assert!(s.apply(&Action { item: "P-RO1".into(), set: "fault".into(), fault: Some(FaultKind::Trip), ..Action::default() }).is_ok());
    let out = run(&mut s, 1.0, &plc_of(&vals), &[]);
    assert_eq!(s.value("P-RO1", "speed"), Some(0.0));
    assert!(out.faults.contains(&("WT".to_string(), 0, 1)), "{:?}", out.faults);
    // a fault on a tag that is not a motor is refused
    assert!(s.apply(&Action { item: "T3".into(), set: "fault".into(), fault: Some(FaultKind::Trip), ..Action::default() }).is_err());
}

#[test]
fn di_conductivity_breaks_through_as_the_resin_is_used() {
    let mut s = Site::new(process_data());
    let flow = [("mbIn", 1.0)];
    let out = run(&mut s, 1.0, &plc_of(&flow), &[]);
    assert!(analog_out(&out, "WT", 2) < 1.0, "good water while resin is left");
    // 1000 L capacity at 30 L/min from 20 %: 200 L to empty, about 7 minutes
    let out = run(&mut s, 480.0, &plc_of(&flow), &[]);
    let spent = analog_out(&out, "WT", 2);
    assert!(spent > 10.0, "{spent}");
    assert_eq!(s.value("MB1", "resinPct"), Some(0.0));
    let tag = s.tags().into_iter().find(|t| t.id == "MB1").unwrap_or_default();
    assert_eq!(tag.state, TagState::Warning, "past H only: amber, not red ({})", tag.text);
    // the user puts fresh resin in
    assert!(s.apply(&Action { item: "MB1".into(), set: "resin".into(), value: 100.0, ..Action::default() }).is_ok());
    let out = run(&mut s, 1.0, &plc_of(&flow), &[]);
    assert!(analog_out(&out, "WT", 2) < 1.0);
}

#[test]
fn filter_dp_grows_with_fouling_and_flow_and_a_backwash_cleans_it() {
    let mut s = Site::new(process_data());
    let flow = [("mmfIn", 1.0)];
    let out = run(&mut s, 1.0, &plc_of(&flow), &[]);
    let dp = analog_out(&out, "WT", 3);
    assert!((dp - (0.15 + 0.012 * 10.0)).abs() < 0.01, "{dp}");
    assert!(s.apply(&Action { item: "MMF1".into(), set: "fouling".into(), value: 60.0, ..Action::default() }).is_ok());
    let out = run(&mut s, 1.0, &plc_of(&flow), &[]);
    assert!(analog_out(&out, "WT", 3) > 0.8);
    let wash = [("mmfBw", 1.0)];
    let out = run(&mut s, 60.0, &plc_of(&wash), &[]);
    assert_eq!(analog_out(&out, "WT", 3), 0.0, "no flow while washing");
    assert!(s.value("MMF1", "fouling").unwrap_or(100.0) < 60.0 - 25.0);
}

#[test]
fn failed_and_frozen_transmitters_give_what_a_real_one_would_and_a_stuck_valve_stops_a_line() {
    let mut s = Site::new(process_data());
    let steam = [("steam2", 1.0)];
    for (f, check) in [(FaultKind::SensorLow, -SENSOR_FAIL_T), (FaultKind::SensorHigh, SENSOR_FAIL_T)] {
        assert!(s.apply(&Action { item: "TT-T2".into(), set: "fault".into(), fault: Some(f), ..Action::default() }).is_ok());
        let out = run(&mut s, 1.0, &plc_of(&steam), &[]);
        assert_eq!(analog_out(&out, "PL", 0), check);
        let tag = s.tags().into_iter().find(|t| t.id == "T2").unwrap_or_default();
        assert_eq!(tag.state, TagState::Alarm);
        assert!(tag.text.starts_with("T2  sensor fail"), "{}", tag.text);
        assert!(tag.rows.iter().any(|r| r.label == "TT-T2 temperature" && r.number.is_none()), "a failed sensor has no number: {:?}", tag.rows);
    }
    assert!(s.apply(&Action { item: "TT-T2".into(), set: "clear".into(), ..Action::default() }).is_ok());
    let out = run(&mut s, 1.0, &plc_of(&steam), &[]);
    let held = analog_out(&out, "PL", 0);
    assert!(s.apply(&Action { item: "TT-T2".into(), set: "fault".into(), fault: Some(FaultKind::SensorFrozen), ..Action::default() }).is_ok());
    let out = run(&mut s, 600.0, &plc_of(&steam), &[]);
    assert!((analog_out(&out, "PL", 0) - held).abs() < 0.05, "frozen near {held}");
    assert!(s.proc.props["T2"].temp_c > held + 1.0, "the tank itself goes on warming");
    // the top-up line T2 needs VTF04-OUT: stuck closed, nothing flows though the PLC opens it (and the PLC's slot says stuck closed)
    let open = [("VT2-CLN.path", 1.0), ("VTF04-OUT.path", 1.0), ("P-TF04-M.path", 1.0)];
    assert!(s.apply(&Action { item: "VTF04-OUT".into(), set: "fault".into(), fault: Some(FaultKind::StuckClosed), ..Action::default() }).is_ok());
    let out = run(&mut s, 10.0, &plc_of(&open), &[]);
    assert!(out.flows.iter().all(|(id, _)| id != "TU-T2"), "{:?}", out.flows);
    assert!(out.faults.contains(&("TF".to_string(), 3, 3)));
    assert!(s.apply(&Action { item: "VTF04-OUT".into(), set: "clear".into(), ..Action::default() }).is_ok());
    let out = run(&mut s, 10.0, &plc_of(&open), &[]);
    assert!(out.flows.iter().any(|(id, f)| id == "TU-T2" && *f > 0.0));
}

const SENSOR_FAIL_T: f64 = process::SENSOR_FAIL;

#[test]
fn a_leak_empties_the_tank_and_makes_its_leak_detector() {
    let mut s = Site::new(process_data());
    let tf = s.vessel("TF04").unwrap_or(0);
    let l0 = s.litres[tf];
    let out = run(&mut s, 1.0, &none, &[]);
    assert!(out.bits.contains(&("TF".to_string(), 0, false)));
    assert!(s.apply(&Action { item: "TF04".into(), set: "fault".into(), fault: Some(FaultKind::Leak), ..Action::default() }).is_ok());
    let out = run(&mut s, 60.0, &none, &[]);
    assert!(out.bits.contains(&("TF".to_string(), 0, true)));
    assert!((l0 - s.litres[tf] - 20.0).abs() < 1.0, "{} L lost", l0 - s.litres[tf]);
}

#[test]
fn a_scenario_runs_its_steps_at_their_times_and_bad_steps_are_logged_not_fatal() {
    let mut s = Site::new(process_data());
    let sc: Scenarios = match serde_json::from_value(json!({"scenarios": [{"name": "pH drift", "steps": [
        {"atS": 0, "item": "TKE1", "set": "phDrift", "value": -0.1},
        {"atS": 30, "item": "TKE1", "set": "phOffset", "value": -1.0},
        {"atS": 31, "item": "NOPE", "set": "level", "value": 50},
        {"atS": 60, "item": "", "set": "clearAll"}
    ]}]})) {
        Ok(s) => s,
        Err(e) => panic!("scenarios: {e}"),
    };
    s.play(&sc.scenarios[0]);
    let mut events = Vec::new();
    let mut t = 0.0;
    while t < 90.0 {
        events.extend(s.step(0.5, &none, &[]).events);
        t += 0.5;
    }
    assert!(events.iter().any(|e| e.contains("pH drifts")), "{events:?}");
    assert!(events.iter().any(|e| e.contains("pH -1.00")), "{events:?}");
    assert!(events.iter().any(|e| e.contains("NOPE: no such vessel")), "{events:?}");
    assert!(s.proc.drift_ph_per_min.is_empty() && s.proc.pending.is_empty());
    let ph = s.proc.props["TKE1"].ph;
    assert!((ph - (7.0 - 0.1 - 1.0)).abs() < 0.02, "{ph}");
}

#[test]
fn patterns_of_the_data_fit_as_a_regex_would() {
    for (p, t, want) in [
        ("^T\\d+$", "T12", true),
        ("^T\\d+$", "TF01", false),
        ("^TKE\\d+$", "TKE1", true),
        ("^(TF\\d+|CIP)$", "CIP", true),
        ("^(TF\\d+|CIP)$", "TF07", true),
        ("^(TF\\d+|CIP)$", "TKE1", false),
        ("^P-", "P-TF01", true),
        ("^(RO|MB)\\d+$", "MB2", true),
        ("^LD-(.+)$", "LD-TF01", true),
        ("^LD-(.+)$", "LD-", false),
        ("SPRAY", "VT9-SPRAY", true),
    ] {
        assert_eq!(process::pattern_fits(p, t), want, "{p} {t}");
    }
}

#[test]
fn every_item_gets_one_tag_hung_on_its_body_or_its_place_and_red_only_for_an_alarm() {
    let mut s = Site::new(process_data());
    s.data.tags = match serde_json::from_value(json!({"body": ["Tank {tag}"], "offsetMm": [0, 0, 150], "decimals": {"temp": 1},
            "places": [{"match": "^(RO|MB|MMF)\\d+$", "start": [1000, 2000, 300], "step": [500, 0, 0]}], "at": {"TKE1": [9, 8, 7]}}))
    {
        Ok(t) => t,
        Err(e) => panic!("tags: {e}"),
    };
    run(&mut s, 1.0, &none, &[]);
    let tags = s.tags();
    let ids: Vec<&str> = tags.iter().map(|t| t.id.as_str()).collect();
    for want in ["T2", "T3", "TKE1", "P-RO1", "RO1", "MB1", "MMF1"] {
        assert!(ids.contains(&want), "{ids:?}");
    }
    let by = |id: &str| tags.iter().find(|t| t.id == id).cloned().unwrap_or_default();
    assert_eq!(by("T2").body.as_deref(), Some("Tank T2"));
    assert_eq!(by("TKE1").point, [9.0, 8.0, 7.0]);
    assert_eq!(by("RO1").point, [1000.0, 2000.0, 300.0]);
    assert_eq!(by("MB1").point, [1500.0, 2000.0, 300.0]);
    assert!(by("T2").text.contains("°C"), "{}", by("T2").text);
    assert_eq!(by("T3").state, TagState::Ok, "{}", by("T3").text);
}

#[test]
fn a_chip_shows_one_value_and_the_panel_every_value_with_its_range_limits_and_statistics() {
    let mut s = Site::new(process_data());
    s.data.tags = match serde_json::from_value(json!({"decimals": {"temp": 1, "pct": 0}, "roles": {"line": "line tank", "di": "DI column"},
            "titles": {"T3": "T3 rinse"}, "primary": ["temp", "cond", "level"]}))
    {
        Ok(t) => t,
        Err(e) => panic!("tags: {e}"),
    };
    run(&mut s, 1.0, &none, &[]);
    let tags = s.tags();
    let by = |id: &str| tags.iter().find(|t| t.id == id).cloned().unwrap_or_default();
    let t2 = by("T2");
    // nothing wrong: the chip is the item and its first quantity in the data's order (a heated tank: its temperature), nothing more
    let temp = t2.rows.iter().find(|r| r.quantity == "temp").cloned().unwrap_or_default();
    assert_eq!(t2.text, format!("T2  {}", temp.value));
    assert!(!t2.text.contains('%') && !t2.text.contains('\n'), "{}", t2.text);
    // the panel: every value with its range as a percent and its limits; the title from the role word or the item's own title
    assert!(t2.rows.len() >= 2, "{:?}", t2.rows);
    assert!(t2.rows.iter().any(|r| r.quantity == "level" && r.percent.is_some()), "{:?}", t2.rows);
    assert!(temp.percent.is_some_and(|p| (0.0..=100.0).contains(&p)), "{temp:?}");
    assert!(temp.note.contains("HH"), "the limits are in the note: {temp:?}");
    assert_eq!(t2.title, "T2 · line tank");
    assert_eq!(by("T3").title, "T3 rinse");
    assert_eq!(by("MB1").title, "MB1 · DI column");
    let resin = |s: &Site| s.tags().into_iter().find(|t| t.id == "MB1").unwrap_or_default().rows.into_iter().find(|r| r.quantity == "resin");
    assert_eq!(resin(&s).map(|r| r.state), Some(TagState::Ok), "resin above its break-through point is fine");
    // a value past a limit goes on the chip over the data's order
    assert!(s.apply(&Action { item: "MB1".into(), set: "resin".into(), value: 0.0, ..Action::default() }).is_ok());
    run(&mut s, 60.0, &none, &[]);
    let mb1 = s.tags().into_iter().find(|t| t.id == "MB1").unwrap_or_default();
    let warn = mb1.rows.iter().find(|r| r.state == TagState::Warning).cloned().unwrap_or_default();
    assert_eq!(mb1.text, format!("MB1  {}", warn.value), "{:?}", mb1.rows);
    assert!(
        warn.quantity != "resin" && !mb1.text.ends_with('%'),
        "the conductivity it causes comes first (tags.primary), not the spent resin: {}",
        mb1.text
    );
    let spent = resin(&s).unwrap_or_default();
    assert_eq!(spent.state, TagState::Warning, "spent resin (below breakPct) is a warning: {spent:?}");
    assert!(spent.note.starts_with("break-through below 15 %"), "{spent:?}");
    // a pump's fault is its chip
    assert!(s.apply(&Action { item: "P-RO1".into(), set: "fault".into(), fault: Some(FaultKind::Trip), ..Action::default() }).is_ok());
    let p = s.tags().into_iter().find(|t| t.id == "P-RO1").unwrap_or_default();
    assert_eq!(p.text, "P-RO1  pump / motor trip");
    assert_eq!(p.state, TagState::Alarm);
}

#[test]
fn tag_statistics_keep_the_minimum_maximum_and_average_of_each_row() {
    let row = |v: f64| TagRow {
        label: "TT-T1 temperature".into(),
        number: Some(v),
        decimals: 1,
        unit: " °C".into(),
        note: "H 80".into(),
        ..TagRow::default()
    };
    let tag = |v: f64| {
        vec![Tag {
            id: "T1".into(),
            rows: vec![row(v), TagRow { label: "VT1".into(), value: "heater stuck on".into(), ..TagRow::default() }],
            ..Tag::default()
        }]
    };
    let mut stats = TagStats::default();
    for v in [20.0, 30.0] {
        stats.apply(&mut tag(v));
    }
    let mut last = tag(40.0);
    stats.apply(&mut last);
    assert_eq!(last[0].rows[0].note, "H 80  |  min 20.0  max 40.0  avg 30.0 °C");
    assert_eq!(last[0].rows[1].note, "", "a row with no number has no statistics");
    // a broken number is not counted
    let mut odd = tag(f64::NAN);
    stats.apply(&mut odd);
    assert_eq!(odd[0].rows[0].note, "H 80");
}

/// The test site with the model's settings: T2 shows its level only, MB1 shows nothing, the transmitter PDT-MMF1 has a body of its own,
/// the valve VTF04-OUT and the pump P-RO1 may be operated, RO1 may not.
fn modelled() -> Site {
    let mut d = process_data();
    d.faults = match serde_json::from_value(json!([
        {"slot": {"plc": "WT", "index": 0, "tag": "P-RO1"}, "kind": "revmotor", "cmd": [pkey("WT", "P-RO1", "roFwd"), pkey("WT", "P-RO1", "roRev")]},
        {"slot": {"plc": "TF", "index": 3, "tag": "VTF04-OUT"}, "kind": "valve", "cmd": [pkey("TF", "VTF04-OUT", "tf4Open")]},
        {"slot": {"plc": "WT", "index": 4, "tag": "VRO1-IN"}, "kind": "valve", "cmd": [pkey("WT", "VRO1-IN", "roIn")]}
    ])) {
        Ok(f) => f,
        Err(e) => panic!("fault rows: {e}"),
    };
    d.tags = match serde_json::from_value(json!({"body": ["Tank {tag}"], "offsetMm": [0, 0, 150], "model": [
        {"tag": "T2", "name": "Tank T2", "part": "tank.rect_open", "display": ["level"], "allowActivation": false, "at": [100, 200, 1300]},
        {"tag": "MB1", "name": "Mixed bed MB1", "part": "water.ion_exchange", "display": [], "allowActivation": true, "at": [5, 6, 7]},
        {"tag": "PDT-MMF1", "name": "PDT-MMF1", "title": "Pressure transmitter PDT-MMF1", "part": "pressure.transmitter", "display": ["dp"], "allowActivation": false, "at": [40, 50, 60]},
        {"tag": "VTF04-OUT", "name": "VTF04-OUT", "part": "valve.ball_flanged", "display": [], "allowActivation": true, "at": [1, 2, 3]},
        {"tag": "P-RO1", "name": "P-RO1", "part": "pump.end_suction", "display": [], "allowActivation": true, "at": [1, 2, 3]},
        {"tag": "VRO1-IN", "name": "Valve VRO1-IN", "part": "valve.ball_flanged", "display": [], "allowActivation": false, "at": [1, 2, 3]},
        {"tag": "RO1-SKID", "name": "RO1-SKID", "part": "water.ro_skid", "display": [], "allowActivation": true, "at": [1, 2, 3]}
    ], "modelOf": {"RO1": "RO1-SKID"}}))
    {
        Ok(t) => t,
        Err(e) => panic!("tags: {e}"),
    };
    Site::new(d)
}

#[test]
fn the_model_settings_decide_which_items_show_a_tag_and_what_its_chip_shows() {
    let mut s = modelled();
    run(&mut s, 1.0, &none, &[]);
    let tags = s.tags();
    let ids: Vec<&str> = tags.iter().map(|t| t.id.as_str()).collect();
    let by = |id: &str| tags.iter().find(|t| t.id == id).cloned().unwrap_or_default();
    // a part with no display shows no tag; an item the model does not list keeps its tag
    assert!(!ids.contains(&"MB1"), "{ids:?}");
    assert!(ids.contains(&"T3") && ids.contains(&"MMF1"), "{ids:?}");
    // an item the model holds under another tag takes that part's settings (RO1 is the RO1-SKID part: no display, no tag)
    assert!(!ids.contains(&"RO1"), "{ids:?}");
    // T2 shows its level (its display), not its temperature (first of the default order), and hangs on its own body
    let t2 = by("T2");
    assert!(t2.text.ends_with('%'), "{}", t2.text);
    assert_eq!(t2.body.as_deref(), Some("Tank T2"));
    assert_eq!(t2.point, [100.0, 200.0, 1300.0]);
    assert!(t2.rows.iter().any(|r| r.quantity == "temp"), "the panel still has every value");
    // a transmitter with display gets a tag of its own on its own body, with its one value
    let pdt = by("PDT-MMF1");
    assert_eq!(pdt.body.as_deref(), Some("PDT-MMF1"));
    assert_eq!(pdt.title, "Pressure transmitter PDT-MMF1");
    assert_eq!(pdt.rows.len(), 1);
    assert!(pdt.text.starts_with("PDT-MMF1  ") && pdt.text.contains(" bar"), "{}", pdt.text);
    // a fault still comes first on a shown chip
    let _ = s.apply(&Action { item: "VT2-STEAM".into(), set: "fault".into(), fault: Some(FaultKind::HeaterOn), ..Default::default() });
    assert_eq!(s.tags().iter().find(|t| t.id == "T2").map(|t| t.state), Some(TagState::Alarm));
}

#[test]
fn operating_a_part_in_the_model_goes_against_the_plc_and_again_gives_it_back() {
    let mut s = modelled();
    let open = [("tf4Open", 1.0), ("roFwd", 1.0)];
    let plc = plc_of(&open);
    // the PLC has the valve open: the user shuts it; the PLC reads it stuck closed (its limit switches), the panel says shut by hand
    let (what, f) = match s.operate("VTF04-OUT", &plc) {
        Ok(x) => x,
        Err(e) => panic!("{e}"),
    };
    assert_eq!(f, Some(FaultKind::StuckClosed), "{what}");
    assert!(what.contains("shut by hand"), "{what}");
    assert_eq!(s.fault_of("VTF04-OUT"), Some(FaultKind::StuckClosed));
    assert_eq!(s.fault_words("VTF04-OUT", FaultKind::StuckClosed), "shut by hand");
    // the valve shows no value (display []), but while it is held a short amber tag on it says so
    let held = s.tags().into_iter().find(|t| t.id == "VTF04-OUT").unwrap_or_default();
    assert_eq!((held.text.as_str(), held.state), ("VTF04-OUT  shut by hand", TagState::Warning));
    assert_eq!(held.body.as_deref(), Some("VTF04-OUT"));
    let out = run(&mut s, 0.5, &plc, &[]);
    assert_eq!(out.faults.iter().find(|(p, i, _)| p == "TF" && *i == 3).map(|x| x.2), Some(3), "the PLC's fault slot says stuck closed");
    // again: given back to the PLC
    let (what, f) = match s.operate("VTF04-OUT", &plc) {
        Ok(x) => x,
        Err(e) => panic!("{e}"),
    };
    assert_eq!(f, None, "{what}");
    assert_eq!(s.fault_of("VTF04-OUT"), None);
    assert!(!s.tags().iter().any(|t| t.id == "VTF04-OUT"), "given back: its tag goes");
    // a shut valve is held open
    assert_eq!(s.operate("VTF04-OUT", &none).map(|x| x.1), Ok(Some(FaultKind::StuckOpen)));
    // a running pump is stopped (the PLC sees a trip)
    assert_eq!(s.operate("P-RO1", &plc).map(|x| x.1), Ok(Some(FaultKind::Trip)));
    assert_eq!(s.fault_words("P-RO1", FaultKind::Trip), "stopped by hand");
    // the model does not allow it, or the model does not have it: refused, nothing set
    assert!(s.operate("VRO1-IN", &plc).is_err());
    assert!(s.operate("NO-SUCH", &plc).is_err());
    assert_eq!(s.fault_of("VRO1-IN"), None);
    // a fault set as a fault (the Conditions page) is not 'by hand'
    let _ = s.apply(&Action { item: "VTF04-OUT".into(), set: "fault".into(), fault: Some(FaultKind::StuckClosed), ..Default::default() });
    assert_eq!(s.fault_words("VTF04-OUT", FaultKind::StuckClosed), "valve stuck closed");
}

#[test]
fn a_click_on_any_body_of_a_part_finds_that_part_and_no_other() {
    let s = modelled();
    let tag = |b: &str| s.model_part_of_body(b).map(|m| m.tag.clone());
    assert_eq!(tag("VTF04-OUT").as_deref(), Some("VTF04-OUT"));
    assert_eq!(tag("VTF04-OUT (valve_blue)").as_deref(), Some("VTF04-OUT"));
    assert_eq!(tag("VTF04-OUTLET"), None);
    assert_eq!(tag("VTF04-OUT-2"), None);
    assert_eq!(tag("Pipe VTF04-OUT into TF04 1"), None);
    assert_eq!(tag("P-RO1 (motor_blue)").as_deref(), Some("P-RO1"));
    assert_eq!(tag("something else"), None);
}
