//! The 3D model follows the PLC's REAL I/O (rule IO-01).
//!
//! The twin ([`crate::twinio`]) is the plant of a PLC through its physical I/O: its drives answer the PLC's drive telegrams (%Q) and
//! move. This module turns what the twin has now into what the model shows: every transporter joint at its drive's position, every
//! modelled part "running" while its PLC output is on, the moving parts of a transporter "running" while that axis moves.
//!
//! Nothing about a line is written here. The data is:
//! - the twin's contract (`twin_io.json`: the hooks and their drives, the outputs by name);
//! - the design (`design.json`: `geometry.joints` with origin, axis and limits; `visual.parts` with the bodies and looks of each part);
//! - the model map (`model_map_<PLC>.json`: which output shows on which part, the running colour, the moving parts of a hook).
//!
//! Joints: a hook's joints are `<hook name> X` and `<hook name> Z`. X: the drive's position is world mm along the rail, so the joint
//! value is `(pos - origin) / axis` along the joint's own axis. Z: the hoist counts down from its top (the drive's `limitMin`), and so
//! does a hoist joint. Both are kept inside the joint's limits.

use crate::twinio::IoField;
use serde::Deserialize;
use serde_json::{Value as Json, json};

/// The model map file (`model_map_<PLC>.json`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ModelMap {
    pub plc: String,
    /// The colour of a running part (`#rrggbb`).
    pub running: String,
    /// Per axis letter (`X`, `Z`): the parts of a hook that show "running" while that axis moves (`{hook}` = the hook's name).
    pub moving: std::collections::BTreeMap<String, Vec<String>>,
    pub parts: Vec<PartRow>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct PartRow {
    pub part: String,
    /// The PLC output (name, address or member) that runs it.
    pub output: String,
}

/// One body's own look (from `design.json` `visual.parts[..].bodies`).
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub body: String,
    pub color: String,
    pub opacity: f64,
    pub metallic: f64,
    pub roughness: f64,
}

/// A model joint that follows a twin drive: `value = scale * pos + offset`, kept inside `lo..hi`.
#[derive(Clone, Debug, PartialEq)]
pub struct JointLink {
    pub joint: String,
    pub drive_row: i64,
    pub scale: f64,
    pub offset: f64,
    pub lo: f64,
    pub hi: f64,
}

impl JointLink {
    pub fn value(&self, pos: f64) -> f64 {
        let v = self.scale * pos + self.offset;
        if self.hi > self.lo { v.clamp(self.lo, self.hi) } else { v }
    }
}

/// A part that shows a state: running while its output is on (or while its drive moves).
#[derive(Clone, Debug, PartialEq)]
pub struct PartLink {
    pub name: String,
    /// The output that runs it (parts of the map), or the drive whose motion shows on it (moving parts of a hook).
    pub output: Option<String>,
    pub drive_row: Option<i64>,
    pub looks: Vec<Look>,
}

/// Everything the model follows, worked out once at the start.
#[derive(Clone, Debug, Default)]
pub struct ModelPlan {
    pub running: String,
    pub joints: Vec<JointLink>,
    pub parts: Vec<PartLink>,
}

/// What the model should show now (same index as the plan's joints and parts).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelState {
    pub joints: Vec<f64>,
    pub running: Vec<bool>,
}

fn num(v: &Json) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn looks_of(design: &Json, part: &str) -> Vec<Look> {
    design["visual"]["parts"][part]["bodies"]
        .as_array()
        .map(|bs| {
            bs.iter()
                .filter_map(|b| {
                    Some(Look {
                        body: b["name"].as_str()?.to_string(),
                        color: b["color"].as_str().unwrap_or("#808080").to_string(),
                        opacity: b["opacity"].as_f64().unwrap_or(1.0),
                        metallic: b["metallic"].as_f64().unwrap_or(0.0),
                        roughness: b["roughness"].as_f64().unwrap_or(0.55),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

impl ModelPlan {
    /// The plan from the design and the map, for the field's hooks and outputs. The notes say what was linked and what was not found.
    pub fn new(design: &Json, map: &ModelMap, field: &IoField) -> (ModelPlan, Vec<String>) {
        let mut notes = Vec::new();
        let mut plan = ModelPlan { running: if map.running.is_empty() { "#2e9e4f".into() } else { map.running.clone() }, ..ModelPlan::default() };
        let joints = design["geometry"]["joints"].as_array().cloned().unwrap_or_default();
        for h in &field.io.hooks {
            for (letter, row) in [("X", h.x_drive), ("Z", h.z_drive)] {
                let name = format!("{} {letter}", h.name);
                let Some(d) = field.io.drives.iter().find(|d| d.row == row) else {
                    notes.push(format!("{name}: no drive row {row} in the contract"));
                    continue;
                };
                let Some(j) = joints.iter().find(|j| j["name"].as_str() == Some(name.as_str())) else {
                    notes.push(format!("{name}: no such joint in the design (drive {} not shown)", d.name));
                    continue;
                };
                let (lo, hi) = (num(&j["limits"][0]), num(&j["limits"][1]));
                let (scale, offset) = if letter == "X" {
                    // the joint's own axis along the rail (x, or y for a rail that runs along y)
                    let (o, a) = if num(&j["axis"][0]).abs() >= num(&j["axis"][1]).abs() {
                        (num(&j["origin"][0]), num(&j["axis"][0]))
                    } else {
                        (num(&j["origin"][1]), num(&j["axis"][1]))
                    };
                    if a.abs() < 1e-9 {
                        notes.push(format!("{name}: the joint has no axis along the rail"));
                        continue;
                    }
                    (1.0 / a, -o / a)
                } else {
                    (1.0, -d.limit_min)
                };
                notes.push(format!("{name} follows drive {} (value = {scale} x pos + {offset}, {lo}..{hi})", d.name));
                plan.joints.push(JointLink { joint: name, drive_row: row, scale, offset, lo, hi });
                for part in map.moving.get(letter).into_iter().flatten() {
                    let part = part.replace("{hook}", &h.name);
                    let looks = looks_of(design, &part);
                    if looks.is_empty() {
                        notes.push(format!("{part}: no bodies in the design"));
                        continue;
                    }
                    plan.parts.push(PartLink { name: part, output: None, drive_row: Some(row), looks });
                }
            }
        }
        for p in &map.parts {
            let looks = looks_of(design, &p.part);
            if looks.is_empty() {
                notes.push(format!("{}: no bodies in the design", p.part));
                continue;
            }
            if field.find(&p.output).is_none_or(|o| o.dir != "out") {
                notes.push(format!("{}: no output {} in the contract", p.part, p.output));
                continue;
            }
            notes.push(format!("{} shows output {}", p.part, p.output));
            plan.parts.push(PartLink { name: p.part.clone(), output: Some(p.output.clone()), drive_row: None, looks });
        }
        (plan, notes)
    }

    /// What the model should show for the field as it is now.
    pub fn state(&self, field: &IoField) -> ModelState {
        let pos = |row: i64| field.drive_pos(row);
        let moving = |row: i64| field.drives_now().any(|(d, s)| d.row == row && (s.moving || s.homing || s.vel.abs() > 1.0));
        ModelState {
            joints: self.joints.iter().map(|j| pos(j.drive_row).map_or(f64::NAN, |p| j.value(p))).collect(),
            running: self
                .parts
                .iter()
                .map(|p| match (&p.output, p.drive_row) {
                    (Some(o), _) => field.output(o).is_some_and(|v| v.bit),
                    (None, Some(r)) => moving(r),
                    _ => false,
                })
                .collect(),
        }
    }

    /// The Solidcraft commands that take the model from `was` (None: nothing shown yet) to `now`; joints that moved less than `min_mm`
    /// are not sent again. One `appearance.assign` per look.
    pub fn commands(&self, was: Option<&ModelState>, now: &ModelState, min_mm: f64) -> Vec<Json> {
        let mut out = Vec::new();
        for (k, j) in self.joints.iter().enumerate() {
            let Some(v) = now.joints.get(k).copied().filter(|v| v.is_finite()) else { continue };
            let old = was.and_then(|w| w.joints.get(k).copied()).filter(|v| v.is_finite());
            if old.is_some_and(|o| (o - v).abs() < min_mm) {
                continue;
            }
            out.push(json!({"command": "joint.drive", "params": {"joint": j.joint, "value": v, "quiet": true}}));
        }
        let mut on = Vec::new();
        let mut rest: Vec<(&Look, Vec<String>)> = Vec::new();
        for (k, p) in self.parts.iter().enumerate() {
            let r = now.running.get(k).copied().unwrap_or(false);
            if was.and_then(|w| w.running.get(k).copied()) == Some(r) {
                continue;
            }
            for l in &p.looks {
                if r {
                    on.push(l.body.clone());
                } else {
                    match rest
                        .iter_mut()
                        .find(|(x, _)| x.color == l.color && x.metallic == l.metallic && x.roughness == l.roughness && x.opacity == l.opacity)
                    {
                        Some((_, b)) => b.push(l.body.clone()),
                        None => rest.push((l, vec![l.body.clone()])),
                    }
                }
            }
        }
        if !on.is_empty() {
            out.push(json!({"command": "appearance.assign", "params": {"bodies": on, "color": self.running, "opacity": 1.0}}));
        }
        for (l, bodies) in rest {
            out.push(json!({"command": "appearance.assign", "params": {"bodies": bodies, "color": l.color, "opacity": l.opacity,
                "pbr": {"metallic": l.metallic, "roughness": l.roughness, "dielectric_ior": 1.5}}}));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::twinio::Contract;

    const IO: &str = r#"{"plcs":{"PL":{"outBytes":2,"points":[
        {"name":"BLW_run","type":"DO","dir":"out","address":"%Q0.0","byte":0,"bit":0},
        {"name":"AX_qEnable","type":"DO","dir":"out","address":"%Q0.1","byte":0,"bit":1},
        {"name":"AX_iActualPos","type":"RI","dir":"in","address":"%ID2","byte":2},
        {"name":"BX_iActualPos","type":"RI","dir":"in","address":"%ID6","byte":6}],"field":[],
      "drives":[{"row":0,"name":"AX","startPos":10500,"limitMin":-400,"limitMax":21400,"qEnable":"%Q0.1","iActualPos":"%ID2"},
                {"row":1,"name":"AZ","startPos":0,"limitMin":0,"limitMax":1400},
                {"row":2,"name":"BX","startPos":30000,"limitMin":20600,"limitMax":40900,"iActualPos":"%ID6"},
                {"row":3,"name":"BZ","startPos":1400,"limitMin":0,"limitMax":1400}],
      "hooks":[{"name":"Transporter A","xDrive":0,"zDrive":1},{"name":"Transporter B","xDrive":2,"zDrive":3}]}}}"#;

    const DESIGN: &str = r##"{"geometry":{"joints":[
        {"name":"Transporter A X","origin":[0,0,3620],"axis":[1,0,0],"limits":[0,21000]},
        {"name":"Transporter A Z","origin":[0,0,3220],"axis":[0,0,-1],"limits":[0,1220]},
        {"name":"Transporter B X","origin":[40500,0,3620],"axis":[-1,0,0],"limits":[0,19500]}]},
      "visual":{"parts":{
        "Agitation blower":{"bodies":[{"name":"blower (paint)","color":"#3b4045","metallic":0,"roughness":0.4},{"name":"blower (black)","color":"#212121"}]},
        "Transporter A bridge":{"bodies":[{"name":"A bridge","color":"#c8a000"}]}}}}"##;

    const MAP: &str = r##"{"plc":"PL","running":"#2e9e4f","moving":{"X":["{hook} bridge"]},
      "parts":[{"part":"Agitation blower","output":"BLW_run"},{"part":"No such part","output":"BLW_run"},{"part":"Agitation blower","output":"NOPE"}]}"##;

    fn plan() -> (ModelPlan, Vec<String>, IoField) {
        let c = Contract::from_json(IO).unwrap();
        let f = IoField::new(&c, "PL").unwrap();
        let design: Json = serde_json::from_str(DESIGN).unwrap();
        let map: ModelMap = serde_json::from_str(MAP).unwrap();
        let (p, notes) = ModelPlan::new(&design, &map, &f);
        (p, notes, f)
    }

    #[test]
    fn joints_come_from_the_design_and_parts_from_the_map() {
        let (p, notes, _) = plan();
        let names: Vec<&str> = p.joints.iter().map(|j| j.joint.as_str()).collect();
        assert_eq!(names, ["Transporter A X", "Transporter A Z", "Transporter B X"]);
        assert!(notes.iter().any(|n| n.contains("Transporter B Z: no such joint")));
        assert!(notes.iter().any(|n| n.contains("No such part: no bodies")));
        assert!(notes.iter().any(|n| n.contains("no output NOPE")));
        assert!(notes.iter().any(|n| n.contains("Transporter B bridge: no bodies")));
        assert_eq!(p.parts.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Transporter A bridge", "Agitation blower"]);
    }

    #[test]
    fn joint_values_from_the_drive_positions() {
        let (p, _, f) = plan();
        let s = p.state(&f);
        // A X at 10500 along +x from 0; A Z at its top; B X at 30000 runs -x from 40500: 10500 along its axis
        assert_eq!(s.joints, vec![10500.0, 0.0, 10500.0]);
        assert_eq!(p.joints[0].value(-400.0), 0.0); // kept inside the joint's limits
        assert_eq!(p.joints[1].value(1400.0), 1220.0);
    }

    #[test]
    fn a_running_output_turns_its_part_green_and_back_to_its_looks() {
        let (p, _, mut f) = plan();
        let first = p.state(&f);
        let cmds = p.commands(None, &first, 0.5);
        assert_eq!(cmds.iter().filter(|c| c["command"] == "joint.drive").count(), 3);
        // nothing changed: nothing sent
        assert!(p.commands(Some(&first), &first, 0.5).is_empty());
        let _ = f.step(&[0b1, 0], 100.0); // the blower's output on
        let now = p.state(&f);
        assert_eq!(now.running, vec![false, true]);
        let cmds = p.commands(Some(&first), &now, 0.5);
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0]["params"]["color"], "#2e9e4f");
        assert_eq!(cmds[0]["params"]["bodies"], json!(["blower (paint)", "blower (black)"]));
        let back = p.commands(Some(&now), &first, 0.5);
        assert_eq!(back.len(), 2); // one per look
        assert_eq!(back[0]["params"]["color"], "#3b4045");
    }
}
