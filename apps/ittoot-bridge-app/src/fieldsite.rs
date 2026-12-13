//! The site's field, live: the twin as the PLANT of every PLC of the site (`twin_site.json`, made by the site generator).
//!
//! Each step it reads what the PLCs command (valves, pumps, the waste tanker call) and where the line's jobs are, moves the liquid
//! (`ittoot_bridge::site`), and gives back what a real plant's transmitters and switches would: it writes ONLY the plant block of each
//! PLC (`Twin_Plant_01`: heartbeat, level[], bits[]), never a command. In a running Solidcraft it makes a body for every hand valve (a
//! click on one opens or closes it; open green, closed grey), drives each tank's liquid and drives the waste tanker along its road.
//! Nothing about the site is written here: every tag, path, amount and colour comes from the data.
//! The bridge app (Live page, `--site`) and the `platingsite` example share this file; each uses part of it.
#![allow(dead_code)]

use ittoot_bridge::driver::{PlcDriver, Value};
use ittoot_bridge::site::{Action, FaultKind, JobNow, PlcKey, Scenarios, Site, SiteOut, TagState, TagStats};
use ittoot_opcua::{OpcUaConfig, OpcUaDriver};
use serde_json::{Value as Json, json};
use solidcraft_control::client::Connection;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};

/// How the field runs.
#[derive(Clone, Debug, Default)]
pub struct FieldOptions {
    /// Write the plant blocks of the PLCs (without it the twin only reads and shows).
    pub write: bool,
    /// No PLC at all: every valve and pump shut, no jobs, the tanker call as `force_call` (a dry run of the model side).
    pub offline: bool,
    pub force_call: bool,
    /// Solidcraft's control port (its token is read from the user's Solidcraft folder).
    pub solidcraft: Option<u16>,
    /// Make the hand-valve bodies and the tanker in Solidcraft.
    pub build: bool,
    /// The saved scenarios (`scenarios.json`); none: the one beside `twin_site.json`, or in the folder above it.
    pub scenarios: Option<String>,
}

pub struct Field {
    pub site: Site,
    opts: FieldOptions,
    plcs: BTreeMap<String, OpcUaDriver>,
    /// The PLC values read each step, per PLC.
    reads: BTreeMap<String, Vec<String>>,
    values: BTreeMap<(String, String), f64>,
    sc: Option<Connection>,
    beat: i64,
    written: BTreeMap<String, f64>,
    driven: BTreeMap<String, f64>,
    shown: BTreeMap<String, bool>,
    selected: BTreeSet<String>,
    /// The tanker's occurrence (as Solidcraft names it: an id or a name).
    tanker_occ: Option<Json>,
    tanker_at: Option<(f64, f64, f64)>,
    pub log: VecDeque<String>,
    pub last: SiteOut,
    pub write_errors: u64,
    /// What each live tag last sent was (its whole JSON): only tags that changed are sent again.
    tags_sent: BTreeMap<String, Json>,
    /// The minimum / maximum / average of every tag row since the twin started (the tag panels show them).
    tag_stats: TagStats,
    /// Solidcraft has no live tags (an older build): not asked again.
    tags_off: bool,
    /// The tags an earlier run left on the model (live tags are not saved, but outlive the run that set them) are cleared once, first.
    tags_cleared: bool,
    /// The item last clicked in the model (a vessel or a unit).
    pub selected_item: Option<String>,
    pub scenarios: Scenarios,
    pub scenarios_path: String,
    /// Conditions and faults applied by hand, with the plant time they were applied (a scenario to save).
    pub history: Vec<Action>,
}

const LOG_LINES: usize = 200;

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Int(i) => Some(*i as f64),
        Value::Real(r) => Some(*r),
        Value::Text(_) => None,
    }
}

fn call(c: &mut Connection, method: &str, params: Json) -> Result<Json, String> {
    let reply = c.ask(method, params).map_err(|e| format!("{method}: {e}"))?;
    solidcraft_control::client::outcome(&reply).map_err(|e| format!("{method}: {e}"))
}

fn exec(c: &mut Connection, command: &str, params: Json) -> Result<Json, String> {
    call(c, "engine.execute", json!({"command": command, "params": params}))
}

/// Every name a selection reply holds (bodies, and the body of a face or edge).
fn names(v: &Json, out: &mut BTreeSet<String>) {
    match v {
        Json::Object(m) => {
            for (k, x) in m {
                match (k.as_str(), x) {
                    ("name" | "body", Json::String(s)) => {
                        out.insert(s.clone());
                    }
                    _ => names(x, out),
                }
            }
        }
        Json::Array(a) => a.iter().for_each(|x| names(x, out)),
        _ => {}
    }
}

impl Field {
    pub fn open(path: &str, opts: FieldOptions) -> Result<Field, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let site = Site::from_json(&text)?;
        let d = &site.data;
        let mut reads: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut add = |k: &PlcKey| {
            let v = reads.entry(k.plc.clone()).or_default();
            if !k.path.is_empty() && !v.contains(&k.path) {
                v.push(k.path.clone());
            }
        };
        d.lines.iter().flat_map(|l| l.valves.iter().chain(l.pumps.iter())).for_each(&mut add);
        d.effluent.iter().filter_map(|e| e.valve.as_ref()).for_each(&mut add);
        if let Some(t) = &d.tanker {
            add(&t.call);
        }
        if let Some(k) = &d.time_scale {
            add(k);
        }
        // the process: what heats, cools, doses and runs, the units' valves
        let p = &d.process;
        p.heaters.iter().chain(p.coolers.iter()).flat_map(|h| h.keys.iter()).for_each(&mut add);
        p.dosing.iter().flat_map(|r| r.keys.iter()).for_each(&mut add);
        p.pumps.iter().flat_map(|x| x.run.iter().chain(x.speed.iter())).for_each(&mut add);
        p.ro.iter().flat_map(|x| x.valves.iter()).for_each(&mut add);
        p.di.iter().flat_map(|x| x.valves.iter()).for_each(&mut add);
        p.filters.iter().flat_map(|x| x.valves.iter().chain(x.backwash.iter())).for_each(&mut add);
        // what the PLC commands each piece of equipment with a field fault slot (operating it in the model goes against it)
        d.faults.iter().flat_map(|f| f.cmd.iter()).for_each(&mut add);
        for j in 0..d.jobs.count {
            for f in ["state", "station", "request.recipeId"] {
                add(&PlcKey { plc: d.jobs.plc.clone(), tag: String::new(), path: format!("{}.rows[{j}].{f}", d.jobs.db) });
            }
        }
        let sc = match opts.solidcraft {
            Some(port) => {
                let token = std::fs::read_to_string(format!("{}/SolidCraft/control/{port}.token", std::env::var("LOCALAPPDATA").unwrap_or_default()))
                    .map_err(|e| format!("no Solidcraft on port {port}: {e}"))?;
                Some(Connection::new(sc_app(), &format!("127.0.0.1:{port}"), Some(token.trim())))
            }
            None => None,
        };
        let scenarios_path = opts.scenarios.clone().unwrap_or_else(|| {
            let here = std::path::Path::new(path).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
            let near = here.join("scenarios.json");
            let above = here.parent().map(|p| p.join("scenarios.json")).unwrap_or_else(|| near.clone());
            if near.exists() || !above.exists() { near } else { above }.to_string_lossy().into_owned()
        });
        let scenarios = match std::fs::read_to_string(&scenarios_path) {
            Ok(t) => serde_json::from_str::<Scenarios>(&t).map_err(|e| format!("{scenarios_path}: {e}"))?,
            Err(_) => Scenarios::default(),
        };
        let mut f = Field {
            tags_sent: BTreeMap::new(),
            tags_cleared: false,
            tag_stats: TagStats::default(),
            tags_off: false,
            selected_item: None,
            scenarios,
            scenarios_path,
            history: Vec::new(),
            site,
            opts,
            plcs: BTreeMap::new(),
            reads,
            values: BTreeMap::new(),
            sc,
            beat: 0,
            written: BTreeMap::new(),
            driven: BTreeMap::new(),
            shown: BTreeMap::new(),
            selected: BTreeSet::new(),
            tanker_occ: None,
            tanker_at: None,
            log: VecDeque::new(),
            last: SiteOut::default(),
            write_errors: 0,
        };
        if !f.opts.offline {
            f.connect();
            f.start_from_plcs();
        }
        if f.opts.build {
            f.build_model();
        } else if let Some(t) = &f.site.data.tanker {
            // the model is there already (made earlier): its tanker is the first occurrence of the tanker's component
            f.tanker_occ = Some(json!(format!("{}:1", t.unit)));
        }
        Ok(f)
    }

    pub fn note(&mut self, s: impl Into<String>) {
        let s = s.into();
        println!("{s}");
        self.log.push_back(s);
        while self.log.len() > LOG_LINES {
            self.log.pop_front();
        }
    }

    pub fn connected(&self) -> Vec<(String, bool)> {
        self.site.data.plcs.keys().map(|k| (k.clone(), self.plcs.contains_key(k))).collect()
    }

    /// Connect every PLC of the site not yet connected (one that does not answer is tried again later).
    pub fn connect(&mut self) {
        let todo: Vec<(String, String)> = self
            .site
            .data
            .plcs
            .iter()
            .filter(|(k, p)| !self.plcs.contains_key(*k) && !p.endpoint.is_empty())
            .map(|(k, p)| (k.clone(), p.endpoint.clone()))
            .collect();
        for (k, url) in todo {
            let pki = std::env::temp_dir().join(format!("ittoot-opcua-field-{k}-pki"));
            match OpcUaDriver::new(OpcUaConfig::new(url.clone(), pki)).and_then(|mut d| d.connect().map(|_| d)) {
                Ok(d) => {
                    self.plcs.insert(k.clone(), d);
                    self.note(format!("{k}: connected to {url}"));
                }
                Err(e) => self.note(format!("{k}: {url} does not answer ({e})")),
            }
        }
    }

    /// Start every tank where its PLC's level says it is, and every process value (temperature, pH, conductivity) where its PLC row says.
    fn start_from_plcs(&mut self) {
        let keys: Vec<(usize, PlcKey)> = self.site.data.vessels.iter().enumerate().map(|(i, v)| (i, v.level.clone())).collect();
        for (i, x) in self.read_each(&keys) {
            self.site.set_from_eng(i, x);
        }
        let keys: Vec<(usize, PlcKey)> = self.site.data.analog.iter().enumerate().map(|(i, a)| (i, a.value.clone())).collect();
        let n = keys.len();
        let got = self.read_each(&keys);
        for (i, x) in &got {
            self.site.set_analog_from_plc(*i, *x);
        }
        if n > 0 {
            self.note(format!("process values: {} of {n} read from the PLCs at the start", got.len()));
        }
    }

    /// Read PLC values (one request per PLC); what was read, by the caller's index.
    fn read_each(&mut self, keys: &[(usize, PlcKey)]) -> Vec<(usize, f64)> {
        let mut by_plc: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
        for (i, k) in keys {
            by_plc.entry(k.plc.clone()).or_default().push((*i, k.path.clone()));
        }
        let mut out = Vec::new();
        for (plc, rows) in by_plc {
            let Some(d) = self.plcs.get_mut(&plc) else { continue };
            let paths: Vec<String> = rows.iter().map(|(_, p)| p.clone()).collect();
            if let Ok(v) = d.read(&paths) {
                for ((i, _), x) in rows.iter().zip(v) {
                    if let Some(x) = x.as_ref().and_then(number) {
                        out.push((*i, x));
                    }
                }
            }
        }
        out
    }

    /// Apply a condition or a fault by hand (the Conditions page); it is kept for a scenario.
    pub fn act(&mut self, a: &Action) {
        match self.site.apply(a) {
            Ok(s) => {
                let mut kept = a.clone();
                kept.at_s = self.site.proc.clock_s;
                self.history.push(kept);
                self.note(s);
            }
            Err(e) => self.note(format!("refused: {e}")),
        }
    }

    /// What the Conditions page shows.
    fn fill_conditions(&self, v: &mut FieldView) {
        if v.items.is_empty() {
            v.items = self.site.items();
        }
        v.item = self.selected_item.clone();
        v.item_values.clear();
        v.equipment.clear();
        v.item_state = None;
        if let Some(item) = &self.selected_item {
            if let Some(t) = self.site.tags().into_iter().find(|t| &t.id == item) {
                v.item_values = t.rows.iter().map(|r| format!("{}  {}", r.label, r.value)).collect();
                v.item_state = Some(t.state);
            }
            v.equipment = self.site.equipment_of(item);
            v.operable = v
                .equipment
                .iter()
                .map(|(t, _)| t.clone())
                .filter(|t| self.site.model_part(t).is_some_and(|m| m.allow_activation) && self.site.data.faults.iter().any(|f| &f.slot.tag == t))
                .collect();
        } else {
            v.operable.clear();
        }
        v.faults = self.site.proc.faults.iter().map(|(k, f)| (k.clone(), self.site.fault_words(k, *f).to_string())).collect();
        v.scenarios = self.scenarios.scenarios.iter().map(|s| (s.name.clone(), s.note.clone(), s.steps.len())).collect();
        v.scenarios_path = self.scenarios_path.clone();
        v.history = self.history.len();
        v.clock_s = self.site.proc.clock_s;
    }

    /// Start a saved scenario by name.
    pub fn play(&mut self, name: &str) {
        match self.scenarios.scenarios.iter().find(|s| s.name == name).cloned() {
            Some(sc) => {
                self.site.play(&sc);
                self.note(format!("scenario {name}: {} steps", sc.steps.len()));
            }
            None => self.note(format!("no scenario {name}")),
        }
    }

    /// Save what was applied by hand since the last save as a scenario (times from the first), and keep the file.
    pub fn save_scenario(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.history.is_empty() {
            self.note("nothing to save: apply conditions first and give the scenario a name");
            return;
        }
        let t0 = self.history.first().map(|a| a.at_s).unwrap_or(0.0);
        let steps: Vec<Action> = self
            .history
            .drain(..)
            .map(|mut a| {
                a.at_s = ((a.at_s - t0) * 10.0).round() / 10.0;
                a
            })
            .collect();
        self.scenarios.scenarios.retain(|s| s.name != name);
        self.scenarios.scenarios.push(ittoot_bridge::site::Scenario { name: name.to_string(), note: String::new(), steps });
        match serde_json::to_string_pretty(&self.scenarios)
            .map_err(|e| e.to_string())
            .and_then(|t| std::fs::write(&self.scenarios_path, t).map_err(|e| e.to_string()))
        {
            Ok(()) => self.note(format!("scenario {name} saved in {}", self.scenarios_path)),
            Err(e) => self.note(format!("scenario {name} not saved: {e}")),
        }
    }

    fn read_plcs(&mut self) {
        let mut lost = Vec::new();
        for (plc, keys) in &self.reads {
            let Some(d) = self.plcs.get_mut(plc) else { continue };
            match d.read(keys) {
                Ok(vals) => {
                    for (k, v) in keys.iter().zip(vals) {
                        match v.as_ref().and_then(number) {
                            Some(x) => self.values.insert((plc.clone(), k.clone()), x),
                            None => self.values.remove(&(plc.clone(), k.clone())),
                        };
                    }
                }
                Err(_) => lost.push(plc.clone()),
            }
        }
        for plc in lost {
            self.plcs.remove(&plc);
            self.values.retain(|(p, _), _| *p != plc);
            self.note(format!("{plc}: lost; trying again"));
        }
    }

    fn jobs(&self) -> Vec<JobNow> {
        let d = &self.site.data.jobs;
        let get = |j: usize, f: &str| self.values.get(&(d.plc.clone(), format!("{}.rows[{j}].{f}", d.db))).copied();
        (0..d.count)
            .map(|j| JobNow {
                state: get(j, "state").unwrap_or(0.0) as i64,
                station: get(j, "station").unwrap_or(-1.0) as i64,
                recipe: get(j, "request.recipeId").unwrap_or(0.0) as i64,
            })
            .collect()
    }

    pub fn toggle(&mut self, id: &str) {
        if let Some(open) = self.site.toggle_hand(id) {
            self.note(format!("{id} {}", if open { "opened" } else { "closed" }));
        }
    }

    /// One step of `dt` seconds of real time.
    pub fn tick(&mut self, dt: f64) {
        if !self.opts.offline {
            self.read_plcs();
        }
        self.poll_clicks();
        let force = self.opts.force_call;
        let call_path = self.site.data.tanker.as_ref().map(|t| t.call.path.clone()).unwrap_or_default();
        let values = &self.values;
        let offline = self.opts.offline;
        let plc = |k: &PlcKey| {
            if offline {
                return (k.path == call_path && force).then_some(1.0);
            }
            values.get(&(k.plc.clone(), k.path.clone())).copied()
        };
        let jobs = if offline { Vec::new() } else { self.jobs() };
        let out = self.site.step(dt, &plc, &jobs);
        for e in &out.events {
            println!("{e}");
        }
        self.log.extend(out.events.iter().cloned());
        while self.log.len() > LOG_LINES {
            self.log.pop_front();
        }
        if self.opts.write && !offline {
            self.write_plcs(&out);
        }
        self.drive_model(&out);
        self.send_tags();
        self.last = out;
    }

    /// Write the plant block of each PLC: levels, bits, analogue values and field faults that changed, then the heartbeat (last, so the
    /// PLC never takes a step's values as live before they are all there). One read and one write per PLC.
    fn write_plcs(&mut self, out: &SiteOut) {
        self.beat = self.beat.wrapping_add(1) % i64::from(i32::MAX);
        let db = self.site.data.plant_db.clone();
        let mut writes: BTreeMap<String, Vec<(String, Value, f64)>> = BTreeMap::new();
        let mut add = |plc: &str, path: String, value: Value, cmp: f64| writes.entry(plc.to_string()).or_default().push((path, value, cmp));
        for (plc, i, v) in &out.levels {
            add(plc, format!("{db}.level[{i}]"), Value::Real(*v), *v);
        }
        for (plc, i, b) in &out.bits {
            add(plc, format!("{db}.bits[{i}]"), Value::Bool(*b), if *b { 1.0 } else { 0.0 });
        }
        for (plc, i, v) in &out.analog {
            add(plc, format!("{db}.analog[{i}]"), Value::Real(*v), *v);
        }
        for (plc, i, c) in &out.faults {
            add(plc, format!("{db}.fault[{i}]"), Value::Int(i64::from(*c)), f64::from(*c));
        }
        let plcs: Vec<String> = self.plcs.keys().cloned().collect();
        for plc in plcs {
            // a value is written when it changes (and the first time); the heartbeat every step, last
            let mut batch: Vec<(String, Value)> = Vec::new();
            let mut cmps: Vec<(String, f64)> = Vec::new();
            for (path, value, cmp) in writes.remove(&plc).unwrap_or_default() {
                let key = format!("{plc}/{path}");
                let tol = (cmp.abs() * 1e-4).max(0.005);
                if self.written.get(&key).is_some_and(|w| (w - cmp).abs() < tol) {
                    continue;
                }
                batch.push((path, value));
                cmps.push((key, cmp));
            }
            batch.push((format!("{db}.heartbeat"), Value::Int(self.beat)));
            let Some(d) = self.plcs.get_mut(&plc) else { continue };
            match d.write_many(&batch) {
                Ok(why) => {
                    let mut errs = Vec::new();
                    for (k, w) in why.into_iter().enumerate() {
                        match (w, cmps.get(k)) {
                            (None, Some((key, cmp))) => {
                                self.written.insert(key.clone(), *cmp);
                            }
                            (Some(e), _) => errs.push(format!("{plc}: write {}: {e}", batch.get(k).map(|b| b.0.as_str()).unwrap_or("?"))),
                            _ => {}
                        }
                    }
                    for e in errs {
                        self.write_errors += 1;
                        if self.write_errors < 10 {
                            self.note(e);
                        }
                    }
                }
                Err(e) => {
                    self.write_errors += 1;
                    if self.write_errors < 10 {
                        self.note(format!("{plc}: write: {e}"));
                    }
                }
            }
        }
    }

    /// Run a design's model script (`model-script.json`: the commands the design agent wrote) in the connected Solidcraft.
    pub fn build_design(&mut self, script: &str) -> Result<usize, String> {
        let Some(c) = self.sc.as_mut() else { return Err("no Solidcraft".into()) };
        let cmds: Vec<Json> =
            serde_json::from_str(&std::fs::read_to_string(script).map_err(|e| format!("{script}: {e}"))?).map_err(|e| format!("{script}: {e}"))?;
        for cmd in &cmds {
            exec(c, cmd["command"].as_str().unwrap_or_default(), cmd["params"].clone())?;
        }
        Ok(cmds.len())
    }

    /// The hand-valve bodies and the tanker, made in Solidcraft.
    pub fn build_model(&mut self) {
        let Some(c) = self.sc.as_mut() else { return };
        let mut notes = Vec::new();
        // made in the design's root (a model script may leave another component active)
        if let Err(e) = exec(c, "component.activate", json!({"component": "root"})) {
            notes.push(format!("root: {e}"));
        }
        let bodies: Vec<Json> = self
            .site
            .data
            .hand_valves
            .iter()
            .map(|h| {
                let b = &h.body;
                let ax = [0, 1, 2].map(|k| b.axis.get(k).copied().unwrap_or(0.0));
                let at = [0, 1, 2].map(|k| b.at.get(k).copied().unwrap_or(0.0));
                let base: Vec<f64> = (0..3).map(|k| at[k] - ax[k] * b.length_mm / 2.0).collect();
                json!({"command": "solid.cylinder", "params": {"diameter": b.dia_mm, "height": b.length_mm, "base": base, "axis": ax, "operation": "new", "body_name": b.name}})
            })
            .collect();
        if !bodies.is_empty()
            && let Err(e) = call(c, "engine.batch", json!({"commands": bodies, "rollback": false}))
        {
            notes.push(format!("hand valves: {e}"));
        }
        self.shown.clear();
        if let Some(tk) = self.site.data.tanker.clone() {
            match &tk.mesh {
                Some(mesh) => match exec(c, "file.insert_mesh", json!({"path": mesh, "name": tk.unit, "origin": true})) {
                    Ok(r) => {
                        let occ = r.get("occurrence").filter(|o| o.is_string() || o.is_number()).cloned();
                        if occ.is_none() {
                            notes.push(format!("{}: the insert named no occurrence: {r}", tk.unit));
                        }
                        self.tanker_occ = occ;
                    }
                    Err(e) => notes.push(format!("{}: {e}", tk.unit)),
                },
                None => notes.push(format!("{}: no mesh in the library", tk.unit)),
            }
        }
        for n in notes {
            self.note(n);
        }
        let n = self.site.data.hand_valves.len();
        self.note(format!("model: {n} hand valves{}", if self.tanker_occ.is_some() { " and the tanker" } else { "" }));
    }

    /// A hand valve clicked in Solidcraft (newly selected) opens or closes; the selection is then let go.
    fn poll_clicks(&mut self) {
        let Some(c) = self.sc.as_mut() else { return };
        let Ok(r) = call(c, "ui.selection", json!({})) else { return };
        let mut now = BTreeSet::new();
        names(r.get("selection").unwrap_or(&Json::Null), &mut now);
        let fresh: Vec<String> = now.difference(&self.selected).cloned().collect();
        let mut hit = Vec::new();
        let mut operated = Vec::new();
        for n in &fresh {
            if let Some(id) = self.site.hand_of_body(n) {
                hit.push(id);
            } else if let Some(m) = self.site.model_part_of_body(n).cloned() {
                // a part of the model: operated if the model allows it and the PLC has a slot for it, else picked for the Conditions page
                if m.allow_activation && self.site.data.faults.iter().any(|f| f.slot.tag == m.tag) {
                    operated.push(m.tag.clone());
                }
                self.selected_item = self.item_of_tag(&m.tag).or_else(|| self.item_of_body(n));
            } else if let Some(item) = self.item_of_body(n) {
                self.selected_item = Some(item);
            }
        }
        if !(hit.is_empty() && operated.is_empty())
            && let Some(c) = self.sc.as_mut()
        {
            let _ = call(c, "ui.key", json!({"key": "Escape"}));
            now.clear();
        }
        self.selected = now;
        for id in hit {
            self.toggle(&id);
        }
        for tag in operated {
            self.operate(&tag);
        }
    }

    /// The item a model part's tag stands for: the item itself, the item a transmitter measures, or the item a piece of equipment is part of.
    fn item_of_tag(&self, tag: &str) -> Option<String> {
        let items = self.site.items();
        if items.iter().any(|i| i == tag) {
            return Some(tag.to_string());
        }
        if let Some(a) = self.site.data.analog.iter().find(|a| a.slot.tag == tag) {
            return Some(a.of.clone());
        }
        items.into_iter().find(|i| self.site.equipment_of(i).iter().any(|(t, _)| t == tag))
    }

    /// Operate a piece of equipment as the user would in the model (`allowActivation`): a valve the PLC has open is held shut, a shut one
    /// held open, a motor stopped; again, it is given back to the PLC. Kept for a scenario like any fault set by hand.
    pub fn operate(&mut self, tag: &str) {
        let values = &self.values;
        let plc = |k: &PlcKey| values.get(&(k.plc.clone(), k.path.clone())).copied();
        match self.site.operate(tag, &plc) {
            Ok((s, fault)) => {
                let set = if fault.is_some() { "fault" } else { "clear" };
                self.history.push(Action { at_s: self.site.proc.clock_s, item: tag.to_string(), set: set.into(), fault, ..Default::default() });
                self.note(s);
            }
            Err(e) => self.note(format!("refused: {e}")),
        }
    }

    /// The item (a vessel or a unit) a model body stands for: a body named by the tags' body templates, or a body whose name starts with
    /// or holds the item's tag as a word (a tank `Tank T12 ...`, a unit `RO1 skid`).
    fn item_of_body(&self, body: &str) -> Option<String> {
        let items = self.site.items();
        let templates = &self.site.data.tags.body;
        if let Some(i) = items.iter().find(|i| templates.iter().any(|t| t.replace("{tag}", i) == body)) {
            return Some(i.clone());
        }
        let words: Vec<&str> = body.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).collect();
        items.into_iter().filter(|i| words.contains(&i.as_str())).max_by_key(String::len)
    }

    /// The live tags that changed since they were last sent (all of them the first time), in one call. A Solidcraft without live tags is
    /// told once and then left alone.
    fn send_tags(&mut self) {
        if self.tags_off || self.sc.is_none() {
            return;
        }
        let mut tags = self.site.tags();
        self.tag_stats.apply(&mut tags);
        let all: Vec<(String, Json)> = tags
            .iter()
            .map(|t| {
                // the chip is short (the item and its most important value); every value is a row of the panel a click opens
                let rows: Vec<Json> = t
                    .rows
                    .iter()
                    .map(|r| {
                        let mut j = json!({"label": r.label, "value": r.value, "state": r.state.word()});
                        if let Some(p) = r.percent.filter(|p| p.is_finite()) {
                            j["percent"] = json!((p * 10.0).round() / 10.0);
                        }
                        if !r.note.is_empty() {
                            j["note"] = json!(r.note);
                        }
                        j
                    })
                    .collect();
                let mut j = json!({"id": t.id, "point": t.point, "offset": t.offset, "text": t.text, "state": t.state.word(), "title": t.title, "rows": rows});
                if let Some(b) = &t.body {
                    j["body"] = json!(b);
                }
                (t.id.clone(), j)
            })
            .collect();
        let changed: Vec<Json> = all.iter().filter(|(id, j)| self.tags_sent.get(id) != Some(j)).map(|(_, j)| j.clone()).collect();
        // a tag the site no longer has (equipment given back to the PLC, a fault cleared) comes off the model
        let gone: Vec<String> = self.tags_sent.keys().filter(|id| !all.iter().any(|(a, _)| a == *id)).cloned().collect();
        if changed.is_empty() && gone.is_empty() {
            return;
        }
        let Some(c) = self.sc.as_mut() else { return };
        if !self.tags_cleared {
            match exec(c, "live.tag.clear", json!({})) {
                Ok(_) => self.tags_cleared = true,
                Err(e) => self.note(format!("live tags: {e}")),
            }
        }
        let Some(c) = self.sc.as_mut() else { return };
        if !gone.is_empty() {
            match exec(c, "live.tag.clear", json!({"ids": gone})) {
                Ok(_) => gone.iter().for_each(|id| {
                    self.tags_sent.remove(id);
                }),
                Err(e) => self.note(format!("live tags: {e}")),
            }
            if changed.is_empty() {
                return;
            }
        }
        let Some(c) = self.sc.as_mut() else { return };
        match exec(c, "live.tag.set", json!({"tags": changed})) {
            Ok(_) => self.tags_sent.extend(all),
            Err(e) => {
                if e.contains("unknown") || e.contains("no command") {
                    self.tags_off = true;
                }
                self.note(format!("live tags: {e}"));
            }
        }
    }

    /// Everything that changed in the model this step, sent as ONE batch (each call costs a model update; a batch costs about one):
    /// the hand valves' colours (one assign per colour), the tanks' liquid joints and the tanker's place.
    fn drive_model(&mut self, out: &SiteOut) {
        if self.sc.is_none() {
            return;
        }
        let (open_c, shut_c) = (self.site.data.colours.open.clone(), self.site.data.colours.closed.clone());
        let mut steps: Vec<Json> = Vec::new();
        let (mut opened, mut shut, mut shown) = (Vec::new(), Vec::new(), Vec::new());
        for h in &self.site.data.hand_valves {
            let open = self.site.hand_open.contains(&h.id);
            if self.shown.get(&h.id) != Some(&open) {
                if open {
                    opened.push(h.body.name.clone())
                } else {
                    shut.push(h.body.name.clone())
                }
                shown.push((h.id.clone(), open));
            }
        }
        for (bodies, colour) in [(opened, open_c), (shut, shut_c)] {
            if !bodies.is_empty() {
                steps.push(json!({"command": "appearance.assign", "params": {"bodies": bodies, "color": colour, "opacity": 1.0}}));
            }
        }
        let mut drives = Vec::new();
        for (joint, v) in &out.joints {
            if self.driven.get(joint).is_none_or(|p| (p - v).abs() > 0.5) {
                steps.push(json!({"command": "joint.drive", "params": {"joint": joint, "value": v, "quiet": true}}));
                drives.push((joint.clone(), *v));
            }
        }
        let mut place = None;
        if let (Some(occ), Some(p)) = (self.tanker_occ.clone(), out.tanker)
            && self.tanker_at.is_none_or(|(x, y, h)| (x - p.x).hypot(y - p.y) > 20.0 || (h - p.heading_deg).abs() > 0.5)
        {
            let to = json!({"position": [p.x, p.y, 0.0], "axis": [0, 0, 1], "angle": format!("{} deg", p.heading_deg)});
            steps.push(json!({"command": "occurrence.move", "params": {"occurrence": occ, "to": to, "space": "world"}}));
            place = Some((p.x, p.y, p.heading_deg));
        }
        if steps.is_empty() {
            return;
        }
        let Some(c) = self.sc.as_mut() else { return };
        match call(c, "engine.batch", json!({"commands": steps, "rollback": false})) {
            Ok(_) => {
                self.shown.extend(shown);
                self.driven.extend(drives);
                if place.is_some() {
                    self.tanker_at = place;
                }
            }
            Err(e) => self.note(format!("model: {e}")),
        }
    }
}

pub fn sc_app() -> solidcraft_control::auth::App {
    solidcraft_control::auth::App { name: "Solidcraft", data_dir: || None, env: |_| None, utc: |s| s.to_string(), default_port: 0 }
}

/// What the window shows of a field running in the background, and what it asks of it.
#[derive(Clone, Debug, Default)]
pub struct FieldView {
    /// (tag, % of capacity)
    pub vessels: Vec<(String, f64)>,
    /// (id, tank, label, open)
    pub hands: Vec<(String, String, String, bool)>,
    pub tanker: String,
    pub plcs: Vec<(String, bool)>,
    pub log: Vec<String>,
    pub error: Option<String>,
    pub write: bool,
    pub write_errors: u64,
    /// Hand valves to open or close (the window's buttons).
    pub toggles: Vec<String>,
    pub stop: bool,
    /// Conditions page: every item, the one picked (here or by a click in the model), its values, equipment and live tag.
    pub items: Vec<String>,
    pub item: Option<String>,
    pub item_values: Vec<String>,
    pub item_state: Option<TagState>,
    pub equipment: Vec<(String, Vec<FaultKind>)>,
    /// The item's equipment the model lets the user operate (`allowActivation`): an `operate` action works it as a click in the model would.
    pub operable: Vec<String>,
    /// Faults now on the plant: (equipment, what).
    pub faults: Vec<(String, String)>,
    pub scenarios: Vec<(String, String, usize)>,
    pub scenarios_path: String,
    /// Applied by hand since the last save.
    pub history: usize,
    pub clock_s: f64,
    /// The window's asks: a condition or fault, a scenario to play, a name to save under, an item picked.
    pub actions: Vec<Action>,
    pub plays: Vec<String>,
    pub save: Option<String>,
    pub pick: Option<String>,
    /// The Conditions page's entries (kept here so the page keeps them between frames).
    pub edit: ConditionEdit,
}

/// What the Conditions page is filling in.
#[derive(Clone, Debug, Default)]
pub struct ConditionEdit {
    pub level: f64,
    pub temp_offset: f64,
    pub ph_offset: f64,
    pub ph_drift: f64,
    pub fouling: f64,
    pub resin: f64,
    pub scenario_name: String,
}

const TICK_MS: u64 = 200;
const RECONNECT_S: f64 = 10.0;
const VIEW_LOG: usize = 12;

/// Run the field in its own thread; the window reads and asks through the returned view.
pub fn spawn(path: String, opts: FieldOptions) -> Arc<Mutex<FieldView>> {
    let view = Arc::new(Mutex::new(FieldView { write: opts.write, ..FieldView::default() }));
    let shared = view.clone();
    std::thread::spawn(move || {
        let mut f = match Field::open(&path, opts.clone()) {
            Ok(f) => f,
            Err(e) => {
                if let Ok(mut v) = shared.lock() {
                    v.error = Some(e);
                }
                return;
            }
        };
        let mut last = std::time::Instant::now();
        let mut since_connect = 0.0;
        loop {
            let toggles = match shared.lock() {
                Ok(v) if v.stop => return,
                Ok(mut v) => std::mem::take(&mut v.toggles),
                Err(_) => return,
            };
            for t in toggles {
                f.toggle(&t);
            }
            let (actions, plays, save, pick) = match shared.lock() {
                Ok(mut v) => (std::mem::take(&mut v.actions), std::mem::take(&mut v.plays), v.save.take(), v.pick.take()),
                Err(_) => return,
            };
            if let Some(p) = pick {
                f.selected_item = Some(p);
            }
            for a in &actions {
                if a.set == "operate" {
                    f.operate(&a.item);
                } else {
                    f.act(a);
                }
            }
            for p in plays {
                f.play(&p);
            }
            if let Some(n) = save {
                f.save_scenario(&n);
            }
            let dt = last.elapsed().as_secs_f64();
            last = std::time::Instant::now();
            since_connect += dt;
            if !opts.offline && since_connect > RECONNECT_S && f.connected().iter().any(|(_, up)| !up) {
                f.connect();
                since_connect = 0.0;
            }
            f.tick(dt);
            if let Ok(mut v) = shared.lock() {
                v.vessels = f.site.data.vessels.iter().enumerate().map(|(i, x)| (x.tag.clone(), f.site.pct(i))).collect();
                v.hands = f
                    .site
                    .data
                    .hand_valves
                    .iter()
                    .map(|h| (h.id.clone(), h.tank.clone(), h.label.clone(), f.site.hand_open.contains(&h.id)))
                    .collect();
                v.tanker = match &f.site.data.tanker {
                    Some(t) => {
                        format!("{}: {} ({} trips, {:.0} L on board)", t.unit, f.site.tanker.state.text(), f.site.tanker.trips, f.site.tanker.litres)
                    }
                    None => String::new(),
                };
                v.plcs = f.connected();
                v.log = f.log.iter().rev().take(VIEW_LOG).cloned().collect();
                v.write_errors = f.write_errors;
                f.fill_conditions(&mut v);
            }
            std::thread::sleep(std::time::Duration::from_millis(TICK_MS));
        }
    });
    view
}
