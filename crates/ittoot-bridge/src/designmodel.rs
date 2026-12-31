//! A design agent's model (the rail, the tanks, pipes, trays, panels...) as the machine the PLC drives: the design's
//! parts become the plan's parts, its own build script is sent as it is, and each PLC axis position is mapped onto
//! the design's joint so the transport runs along the rail and stops over the tanks.
//!
//! The map is made from the stations: the PLC's station table gives where the transport goes (X, Y, Z), the design's
//! station list gives where each tank is, so station k of the PLC is tank k of the design and the position between
//! them is interpolated. Height maps the PLC's "up" height to the design's carry height and the deepest dip to the
//! hoist stroke. Nothing here invents a position: with no stations a plain scale is used and the plan says so.

use crate::infer::{CarrierAxes, StationPoint};
use crate::model::{Body, JointPlan, MeshBody, ModelPlan, Part, PartMesh};
use crate::physics::{HookAxes, hook_axes};
use serde_json::Value as Json;

fn f(v: &Json) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn arr3(v: &Json) -> [f64; 3] {
    [f(&v[0]), f(&v[1]), f(&v[2])]
}

/// A body of the design as a box (a cylinder as its bounding box: enough for the picture and the colours).
fn body_of(b: &Json) -> Option<Body> {
    let name = b["name"].as_str()?.to_string();
    if b["kind"] == "cyl" {
        let (base, r, h) = (arr3(&b["base"]), f(&b["radius"]), f(&b["height"]));
        let (corner, size) = match b["axis"].as_str().unwrap_or("Z") {
            "X" => ([base[0], base[1] - r, base[2] - r], [h, 2.0 * r, 2.0 * r]),
            "Y" => ([base[0] - r, base[1], base[2] - r], [2.0 * r, h, 2.0 * r]),
            _ => ([base[0] - r, base[1] - r, base[2]], [2.0 * r, 2.0 * r, h]),
        };
        Some(Body { name, corner, size })
    } else {
        Some(Body { name, corner: arr3(&b["corner"]), size: arr3(&b["size"]) })
    }
}

/// The plan for the PLC's machine on the design's model. `base` is the plan made from the PLC's data (it names the
/// axes and gives their PLC travel); `design` is the agent's design.json; `script` its model-script.json. The PLC's
/// one transporter drives the design's first.
pub fn from_design(base: &ModelPlan, design: &Json, script: Vec<Json>, stations: &[StationPoint]) -> Result<ModelPlan, String> {
    let axis_of = |letter: char| base.joints.iter().find(|j| j.letter == letter).map(|j| j.axis_index);
    let one = CarrierAxes { name: String::new(), axes: [axis_of('X'), axis_of('Y'), axis_of('Z')] };
    from_design_carriers(base, design, script, stations, &[one])
}

/// The design's hook that a PLC transporter drives: the one of the same name ("Transporter B" drives "Transporter B hook"), else
/// the one in the same place in the order.
fn hook_for<'a>(hooks: &'a [HookAxes], carriers: &[CarrierAxes], i: usize) -> Option<&'a HookAxes> {
    let name = carriers.get(i)?.name.trim().to_lowercase();
    let by_name =
        (!name.is_empty()).then(|| hooks.iter().find(|h| h.hook.strip_suffix(" hook").is_some_and(|p| p.trim().to_lowercase() == name))).flatten();
    by_name.or_else(|| hooks.get(i))
}

/// The plan with every transporter of the PLC driving its own transporter of the design: `carriers` are the PLC's transporters
/// with their axis rows (`infer::carriers`). Each PLC axis row becomes the joint of its transporter's hook for its letter.
pub fn from_design_carriers(
    base: &ModelPlan,
    design: &Json,
    script: Vec<Json>,
    stations: &[StationPoint],
    carriers: &[CarrierAxes],
) -> Result<ModelPlan, String> {
    let parts_j = design["geometry"]["parts"].as_array().ok_or("the design has no geometry")?;
    let joints_j = design["geometry"]["joints"].as_array().ok_or("the design has no joints")?;
    let mut parts: Vec<Part> = Vec::new();
    for p in parts_j {
        let bodies: Vec<Body> = p["bodies"].as_array().map(|a| a.iter().filter_map(body_of).collect()).unwrap_or_default();
        if let Some(name) = p["name"].as_str() {
            parts.push(Part { name: name.to_string(), bodies, grounded: p["grounded"].as_bool().unwrap_or(true) });
        }
    }
    let hooks = hook_axes(design);
    let mut notes = vec![format!(
        "Model from the design agent: {} (rail, tanks, pipes, trays, panels). The PLC's axes drive its joints.",
        design["meta"]["name"].as_str().unwrap_or("design")
    )];
    if carriers.len() > 1 || hooks.len() > 1 {
        notes.push(format!("{} transporters in the PLC's data, {} hooks in the design.", carriers.len(), hooks.len()));
    }
    // the PLC's travel of a letter: the base plan's, else what the stations span
    let span = |letter: char, k: usize| -> (f64, f64) {
        if let Some(b) =
            base.joints.iter().find(|j| j.letter == letter && carriers.get(k).is_some_and(|c| c.axes[letter_index(letter)] == Some(j.axis_index)))
        {
            return b.limits;
        }
        let vals: Vec<f64> = match letter {
            'X' => stations.iter().map(|s| s.x).collect(),
            'Y' => stations.iter().filter_map(|s| s.y).collect(),
            _ => stations.iter().flat_map(|s| [s.z_up, s.z_down]).flatten().collect(),
        };
        (vals.iter().copied().fold(f64::MAX, f64::min).min(0.0), vals.iter().copied().fold(0.0, f64::max))
    };
    let mut joints: Vec<JointPlan> = Vec::new();
    for k in 0..carriers.len() {
        let Some(h) = hook_for(&hooks, carriers, k) else {
            notes.push(format!("The PLC's transporter {} has no hook in the design: it is not drawn.", carriers[k].name));
            continue;
        };
        for (li, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            let Some(axis_index) = carriers[k].axes[li] else { continue };
            let name = [&h.x, &h.y, &h.z][li];
            let Some(j) = joints_j.iter().find(|j| j["name"].as_str() == Some(name.as_str())) else { continue };
            joints.push(JointPlan {
                name: name.clone(),
                letter,
                axis_index,
                a: j["a"].as_str().unwrap_or_default().to_string(),
                b: j["b"].as_str().unwrap_or_default().to_string(),
                origin: arr3(&j["origin"]),
                axis: arr3(&j["axis"]),
                limits: span(letter, k),
                drive_limits: (f(&j["limits"][0]), f(&j["limits"][1])),
                map: Vec::new(),
            });
        }
    }
    if !joints.iter().any(|j| j.letter == 'X') {
        return Err("the design has no gantry joints (it needs a transporter with a hook)".into());
    }
    // X: station k of the PLC is tank k of the design, wherever each transporter's joint starts and whichever way it runs
    let dx: Vec<f64> = design["geometry"]["stationX"].as_array().map(|a| a.iter().map(|s| f(&s["x"])).collect()).unwrap_or_default();
    let mut sorted: Vec<&StationPoint> = stations.iter().collect();
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
    for j in &mut joints {
        match j.letter {
            'X' if sorted.len() >= 2 && sorted.len() == dx.len() => {
                // the joint's value for a place on the rail: how far it is from the joint's start along the joint's direction
                let (o, d) = (j.origin[0], if j.axis[0] < 0.0 { -1.0 } else { 1.0 });
                let mut m: Vec<(f64, f64)> = sorted.iter().zip(&dx).map(|(s, x)| (s.x, (x - o) * d)).collect();
                m.sort_by(|a, b| a.0.total_cmp(&b.0));
                j.map = m;
                notes.push(format!(
                    "{}: the {} PLC stations are the design's {} stations, in order; positions between them are interpolated.",
                    j.name,
                    sorted.len(),
                    dx.len()
                ));
            }
            'Y' => {
                // the stations' row is where the jig hangs over the middle of the tank (the joint's start is the tank's centre line);
                // PLC positions beyond the row travel the hook's cross range
                let mid = stations.iter().filter_map(|s| s.y).next().unwrap_or(j.limits.1 / 2.0);
                j.map = vec![(j.limits.0, j.drive_limits.0), (mid, j.drive_limits.0), (j.limits.1, j.drive_limits.1)];
            }
            'Z' => {
                let up = stations.iter().filter_map(|s| s.z_up).fold(f64::NAN, f64::min);
                let down = stations.iter().filter_map(|s| s.z_down).fold(f64::NAN, f64::max);
                if up.is_finite() && down.is_finite() && down > up {
                    j.map = vec![(up, j.drive_limits.0), (down, j.drive_limits.1)];
                    notes.push(format!("{}: the PLC's up height ({up:.0} mm) is the carry height and its deepest dip ({down:.0} mm) seats the jig in the tank (hoist stroke {:.0} mm).", j.name, j.drive_limits.1));
                }
            }
            _ => {}
        }
        if j.map.is_empty() {
            j.map = vec![(j.limits.0, j.drive_limits.0), (j.limits.1, j.drive_limits.1)];
            notes.push(format!("{}: no stations to map from, so the PLC's whole travel is scaled onto the model's.", j.name));
        }
    }
    let env = arr3(&design["geometry"]["envelope"]);
    let mut min = [f64::MAX; 3];
    for p in &parts {
        for b in &p.bodies {
            for (m, c) in min.iter_mut().zip(b.corner) {
                *m = m.min(c);
            }
        }
    }
    let origin = [if min[0] == f64::MAX { 0.0 } else { min[0] }, if min[1] == f64::MAX { 0.0 } else { min[1] }, 0.0];
    let meshes = meshes_of(design);
    if !meshes.is_empty() {
        notes.push(format!(
            "Enhanced (mesh) standard: {} parts are library meshes in Solidcraft; the physics keeps the design's frames and sizes.",
            meshes.len()
        ));
    }
    Ok(ModelPlan { origin, raw: Some(script), parts, joints, notes, envelope: env, devices: Vec::new(), meshes })
}

fn letter_index(letter: char) -> usize {
    match letter {
        'X' => 0,
        'Y' => 1,
        _ => 2,
    }
}

/// `#rrggbb` as RGB.
fn rgb_of(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let c = |i: usize| h.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok());
    Some([c(0)?, c(2)?, c(4)?])
}

/// The parts the design agent built from library meshes (`visual.parts` of design.json, the mesh standard only).
fn meshes_of(design: &Json) -> Vec<PartMesh> {
    let Some(parts) = design["visual"]["parts"].as_object() else { return Vec::new() };
    parts
        .iter()
        .map(|(part, v)| PartMesh {
            part: part.clone(),
            replaced: v["replaced"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            bodies: v["bodies"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|b| {
                            Some(MeshBody {
                                name: b["name"].as_str()?.to_string(),
                                rgb: rgb_of(b["color"].as_str().unwrap_or(""))?,
                                opacity: b["opacity"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0),
                                metallic: b["metallic"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0),
                                roughness: b["roughness"].as_f64().unwrap_or(0.55).clamp(0.045, 1.0),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::map_through;
    use serde_json::json;

    fn stations() -> Vec<StationPoint> {
        [(500.0, 500.0), (2000.0, 2000.0), (3500.0, 2000.0)]
            .iter()
            .enumerate()
            .map(|(i, (x, zd))| StationPoint {
                name: format!("S{i}"),
                x: *x,
                y: Some(3000.0),
                z_up: Some(150.0),
                z_down: Some(*zd),
                width: Some(300.0),
            })
            .collect()
    }

    fn design() -> Json {
        json!({"meta":{"name":"test"},"geometry":{
            "envelope":[5000.0, 2000.0, 3000.0],
            "stationX":[{"id":"T1","x":0.0},{"id":"T2","x":1500.0},{"id":"T3","x":3000.0}],
            "parts":[
              {"name":"Rail","grounded":true,"bodies":[{"kind":"box","name":"Rail south","corner":[-300.0,-900.0,2500.0],"size":[4000.0,250.0,300.0]},{"kind":"box","name":"Rail north","corner":[-300.0,900.0,2500.0],"size":[4000.0,250.0,300.0]}]},
              {"name":"Piping","grounded":true,"bodies":[{"kind":"cyl","name":"Header water","base":[0.0,0.0,2000.0],"radius":50.0,"height":3000.0,"axis":"X"}]},
              {"name":"Gantry bridge","grounded":false,"bodies":[{"kind":"box","name":"Gantry bridge beam","corner":[-150.0,-900.0,2300.0],"size":[300.0,1800.0,200.0]}]},
              {"name":"Gantry trolley","grounded":false,"bodies":[{"kind":"box","name":"Gantry trolley body","corner":[-200.0,-200.0,2100.0],"size":[400.0,400.0,200.0]}]},
              {"name":"Gantry hook","grounded":false,"bodies":[{"kind":"box","name":"Gantry hook body","corner":[-50.0,-50.0,1500.0],"size":[100.0,100.0,300.0]}]}],
            "joints":[
              {"name":"Gantry X","a":"Rail","b":"Gantry bridge","origin":[0.0,0.0,2500.0],"axis":[1.0,0.0,0.0],"limits":[0.0,3000.0]},
              {"name":"Gantry Y","a":"Gantry bridge","b":"Gantry trolley","origin":[0.0,0.0,2300.0],"axis":[0.0,1.0,0.0],"limits":[0.0,400.0]},
              {"name":"Hoist Z","a":"Gantry trolley","b":"Gantry hook","origin":[0.0,0.0,2100.0],"axis":[0.0,0.0,-1.0],"limits":[0.0,800.0]}]}})
    }

    fn base() -> ModelPlan {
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
        ModelPlan { joints: vec![j("Axis X", 'X', 0, 12000.0), j("Axis Y", 'Y', 1, 6000.0), j("Axis Z", 'Z', 2, 3000.0)], ..Default::default() }
    }

    #[test]
    fn stations_of_the_plc_are_tanks_of_the_design() {
        let p = from_design(&base(), &design(), vec![], &stations()).unwrap();
        let x = &p.joints[0];
        assert_eq!(x.name, "Gantry X");
        assert_eq!((x.to_joint(500.0), x.to_joint(2000.0), x.to_joint(3500.0)), (0.0, 1500.0, 3000.0));
        assert_eq!(x.to_joint(1250.0), 750.0, "between two stations it is interpolated");
        assert_eq!(x.to_joint(-5000.0), 0.0, "and never leaves the joint's travel");
        let y = &p.joints[1];
        assert_eq!(y.to_joint(3000.0), 0.0, "the stations' row hangs the jig over the middle of the tank");
        assert_eq!(y.to_joint(0.0), 0.0);
        let z = &p.joints[2];
        assert_eq!((z.to_joint(150.0), z.to_joint(2000.0)), (0.0, 800.0));
        assert_eq!(p.parts.iter().find(|q| q.name == "Piping").unwrap().bodies[0].size, [3000.0, 100.0, 100.0], "a cylinder is its bounding box");
        assert_eq!(p.origin[0], -300.0);
    }

    #[test]
    fn drive_uses_the_map_and_the_designs_script_is_what_is_built() {
        let mut p = from_design(&base(), &design(), vec![json!({"command":"solid.box","params":{}})], &stations()).unwrap();
        let b = vec![crate::model::ModelBinding { joint: "Gantry X".into(), key: "x".into(), scale: 1.0, offset: 0.0, auto: false }];
        let vals: std::collections::HashMap<String, crate::driver::Value> = [("x".to_string(), crate::driver::Value::Real(2000.0))].into();
        let d = crate::model::drive_commands(&p, &b, &vals);
        assert_eq!(d[0]["params"]["value"], 1500.0);
        assert_eq!(p.commands()[0]["command"], "solid.box");
        // the devices a design does not draw are built after its script, each into its component, and coloured
        let mut with = p.clone();
        with.parts[0].bodies.push(Body { name: "Motor X".into(), corner: [0.0; 3], size: [10.0; 3] });
        with.devices.push(crate::devices::Device {
            name: "Motor X".into(),
            kind: crate::devices::Kind::Motor,
            part: with.parts[0].name.clone(),
            body: "Motor X".into(),
            axis: Some(0),
            limit: None,
            trigger: None,
            station: None,
            key: None,
            fault_key: None,
        });
        let cmds = with.commands();
        let n = cmds.len();
        assert!(cmds.iter().any(|c| c["command"] == "solid.box" && c["params"]["body_name"] == "Motor X") && n > 2);
        assert!(cmds.iter().any(|c| c["command"] == "component.move_bodies" && c["params"]["bodies"][0] == "Motor X"));
        p.raw = None;
        assert!(map_through(&[], 7.0) == 7.0);
    }

    #[test]
    fn a_mesh_design_colours_its_mesh_bodies_and_never_names_the_bodies_the_meshes_replaced() {
        use crate::devices::{Device, Kind, MOVING_GREEN, Shade, colour_commands, hex};
        let mut d = design();
        d["visual"] = json!({"standard":"cad-import","parts":{"Gantry bridge":{"mesh":"Gantry bridge mesh","replaced":["Gantry bridge beam"],"bodies":[
            {"name":"Gantry bridge mesh (steel)","color":"#8a9099","opacity":1.0,"metallic":0.6,"roughness":0.4},
            {"name":"Gantry bridge mesh (motor_blue)","color":"#1f5fbf","opacity":1.0,"metallic":0.0,"roughness":0.5}]}}});
        let mut p = from_design(&base(), &d, vec![], &stations()).unwrap();
        assert_eq!(p.meshes.len(), 1);
        assert!(p.replaced("Gantry bridge", "Gantry bridge beam") && !p.replaced("Gantry trolley", "Gantry trolley body"));
        assert_eq!(
            p.parts.iter().find(|q| q.name == "Gantry bridge").unwrap().bodies[0].name,
            "Gantry bridge beam",
            "the plan keeps the design's box for the picture and the physics"
        );
        let named = |cmds: &[serde_json::Value]| {
            cmds.iter()
                .flat_map(|c| c["params"]["bodies"].as_array().cloned().unwrap_or_default())
                .filter_map(|b| b.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        };
        // standing (and in production): the mesh bodies get their own looks back, with their finish
        let standing = colour_commands(&p, &[]);
        assert!(!named(&standing).contains(&"Gantry bridge beam".to_string()), "a replaced body would refuse the whole command");
        let steel = standing.iter().find(|c| c["params"]["bodies"][0] == "Gantry bridge mesh (steel)").unwrap();
        assert_eq!((steel["params"]["color"].as_str(), steel["params"]["pbr"]["metallic"].as_f64()), (Some("#8a9099"), Some(0.6)));
        // moving (testing look): every body of the bridge mesh shows the X motor's state colour
        p.devices.push(Device {
            name: "Motor X".into(),
            kind: Kind::Motor,
            part: "Gantry bridge".into(),
            body: "Motor X".into(),
            axis: Some(0),
            limit: None,
            trigger: None,
            station: None,
            key: None,
            fault_key: None,
        });
        let moving = colour_commands(
            &p,
            &[Shade { name: "Motor X".into(), kind: Kind::Motor, rgb: MOVING_GREEN, state: "moving".into(), number: String::new() }],
        );
        let green = moving.iter().find(|c| c["params"]["color"] == hex(MOVING_GREEN)).unwrap();
        assert!(
            ["Gantry bridge mesh (steel)", "Gantry bridge mesh (motor_blue)"].iter().all(|b| green["params"]["bodies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x == b))
        );
        assert!(!named(&moving).contains(&"Gantry bridge beam".to_string()));
        // the device's marker box: in the mesh standard it is neither built nor named (the meshes draw the real motor)
        p.parts.iter_mut().find(|q| q.name == "Gantry bridge").unwrap().bodies.push(crate::model::Body {
            name: "Motor X".into(),
            corner: [0.0; 3],
            size: [100.0; 3],
        });
        p.raw = Some(vec![]);
        assert!(!named(&colour_commands(&p, &[])).contains(&"Motor X".to_string()));
        assert!(!p.commands().iter().any(|c| c["params"]["body_name"] == "Motor X"), "no plain box among the meshes");
        // a design with no visual block is the solid design as before
        assert!(from_design(&base(), &design(), vec![], &stations()).unwrap().meshes.is_empty());
    }

    /// Two transporters on one rail and a hand-over stand at x 1500: A runs east from x 0, B west from x 3000.
    fn two() -> Json {
        let mut parts = vec![
            json!({"name":"Rail","grounded":true,"bodies":[{"kind":"box","name":"Rail south","corner":[-300.0,-900.0,2500.0],"size":[3600.0,250.0,300.0]}]}),
        ];
        let mut joints = Vec::new();
        for (id, x0, d) in [("A", 0.0, 1.0), ("B", 3000.0, -1.0)] {
            let n = format!("Transporter {id}");
            for (p, z) in [("bridge", 2300.0), ("trolley", 2100.0), ("hook", 1500.0)] {
                parts.push(json!({"name": format!("{n} {p}"), "grounded": false, "bodies": [{"kind":"box","name": format!("{n} {p} body"),"corner":[x0 - 50.0, -50.0, z],"size":[100.0,100.0,200.0]}]}));
            }
            joints.push(json!({"name": format!("{n} X"),"a":"Rail","b": format!("{n} bridge"),"origin":[x0,0.0,2500.0],"axis":[d,0.0,0.0],"limits":[0.0,1500.0]}));
            joints.push(json!({"name": format!("{n} Y"),"a": format!("{n} bridge"),"b": format!("{n} trolley"),"origin":[x0,0.0,2300.0],"axis":[0.0,1.0,0.0],"limits":[0.0,400.0]}));
            joints.push(json!({"name": format!("{n} Z"),"a": format!("{n} trolley"),"b": format!("{n} hook"),"origin":[x0,0.0,2100.0],"axis":[0.0,0.0,-1.0],"limits":[0.0,800.0]}));
        }
        json!({"meta":{"name":"two"},"geometry":{"envelope":[3600.0,2000.0,3000.0],"stationX":[{"id":"T1","x":0.0},{"id":"H1","x":1500.0},{"id":"T2","x":3000.0}],"parts":parts,"joints":joints}})
    }

    #[test]
    fn every_plc_transporter_drives_its_own_transporter_of_the_design() {
        // the PLC's rows: A on axis rows 0 (X) and 1 (hoist), B on 2 and 3, neither with a Y axis; B is listed first to show names win over order
        let c = vec![
            CarrierAxes { name: "Transporter B".into(), axes: [Some(2), None, Some(3)] },
            CarrierAxes { name: "Transporter A".into(), axes: [Some(0), None, Some(1)] },
        ];
        let st: Vec<StationPoint> = [0.0, 1500.0, 3000.0]
            .iter()
            .enumerate()
            .map(|(i, x)| StationPoint { name: format!("S{i}"), x: *x, y: None, z_up: Some(150.0), z_down: Some(950.0), width: None })
            .collect();
        let p = from_design_carriers(&ModelPlan::default(), &two(), vec![], &st, &c).unwrap();
        let j = |n: &str| {
            p.joints
                .iter()
                .find(|j| j.name == n)
                .unwrap_or_else(|| panic!("no joint {n}: {:?}", p.joints.iter().map(|j| &j.name).collect::<Vec<_>>()))
        };
        assert_eq!(p.joints.len(), 4, "X and the hoist of each; no Y axis in the PLC");
        assert_eq!(
            (j("Transporter A X").axis_index, j("Transporter A Z").axis_index, j("Transporter B X").axis_index, j("Transporter B Z").axis_index),
            (0, 1, 2, 3)
        );
        let (ax, bx) = (j("Transporter A X"), j("Transporter B X"));
        assert_eq!((ax.to_joint(0.0), ax.to_joint(1500.0)), (0.0, 1500.0), "A runs east from its start");
        assert_eq!(
            (bx.to_joint(3000.0), bx.to_joint(1500.0), bx.to_joint(2250.0)),
            (0.0, 1500.0, 750.0),
            "B runs west from the far end: both reach the hand-over"
        );
        assert_eq!((j("Transporter B Z").to_joint(150.0), j("Transporter B Z").to_joint(950.0)), (0.0, 800.0));
        // one PLC transporter on a design of two drives the first, as before
        let base = ModelPlan {
            joints: vec![JointPlan {
                name: "Axis X".into(),
                letter: 'X',
                axis_index: 0,
                a: String::new(),
                b: String::new(),
                origin: [0.0; 3],
                axis: [0.0; 3],
                limits: (0.0, 3000.0),
                drive_limits: (0.0, 3000.0),
                map: Vec::new(),
            }],
            ..Default::default()
        };
        let p1 = from_design(&base, &two(), vec![], &st).unwrap();
        assert_eq!(p1.joints.iter().map(|j| j.name.as_str()).collect::<Vec<_>>(), ["Transporter A X"]);
    }

    #[test]
    fn no_stations_scales_the_whole_travel() {
        let p = from_design(&base(), &design(), vec![], &[]).unwrap();
        assert_eq!(p.joints[0].to_joint(6000.0), 1500.0);
        assert!(p.notes.iter().any(|n| n.contains("scaled")));
    }

    #[test]
    fn a_design_without_a_gantry_is_refused() {
        let d = json!({"geometry":{"parts":[],"joints":[],"envelope":[1.0,1.0,1.0]}});
        assert!(from_design(&base(), &d, vec![], &[]).is_err());
    }
}
