//! ITTOOT Solidcraft connection bridge: settings, connections, dynamic tables, equipment sizes
//! inferred from the code, databases and documents.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod condpage;
mod designpage;
mod designwork;
mod engpage;
mod fieldio;
mod fieldsite;
mod hmipage;
mod iopage;
mod iowork;
mod jobpage;
mod multi;
mod pages;
mod physpage;
mod theme;
mod widgets;
#[cfg(windows)]
mod winocr;
mod work;

use ittoot_bridge::area::AreaRole;
use ittoot_bridge::connection::{Connection, DeviceKind, LinkState, Protocol, Secrets};
use ittoot_bridge::discover::Suggestion as Sugg;
use ittoot_bridge::discover::{Discovery, ScanLimits, Suggestion, auto_config, suggestions};
use ittoot_bridge::driver::Value;
use ittoot_bridge::infer::{Inference, Record, infer, station_points};
use ittoot_bridge::intake::Intake;
use ittoot_bridge::model::{self, ModelBinding, ModelPlan};
use ittoot_bridge::settings::BridgeSettings;
use ittoot_bridge::table::Table;
use std::collections::HashMap;
use std::path::PathBuf;
use work::{Job, Poller};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Settings,
    Connections,
    Tables,
    Equipment,
    Model,
    Databases,
    Documents,
    IoBuilder,
    Design,
    Engineering,
    Hmi,
    Physics,
    Live,
    Conditions,
}

impl Page {
    const ALL: &'static [(Page, &'static str, &'static str)] = &[
        (Page::Settings, "Settings", "settings"),
        (Page::Connections, "Connections", "connections"),
        (Page::Tables, "Tables", "tables"),
        (Page::Equipment, "Equipment", "equipment"),
        (Page::Model, "Model", "model"),
        (Page::Databases, "Databases", "databases"),
        (Page::Documents, "Documents", "documents"),
        (Page::IoBuilder, "IO Builder", "io"),
        (Page::Design, "Design", "design"),
        (Page::Engineering, "Engineering", "engineering"),
        (Page::Hmi, "HMI", "hmi"),
        (Page::Physics, "Physics", "physics"),
        (Page::Live, "Live", "live"),
        (Page::Conditions, "Conditions", "conditions"),
    ];
}

#[derive(Default)]
pub struct DbState {
    pub conn: Option<String>,
    pub tables: Vec<ittoot_db::TableInfo>,
    pub selected: Option<usize>,
    pub grid: ittoot_db::Grid,
    pub message: String,
    pub list_job: Option<Job<Result<Vec<ittoot_db::TableInfo>, String>>>,
    pub page_job: Option<Job<Result<ittoot_db::Grid, String>>>,
}

struct Shot {
    path: PathBuf,
    frames: u32,
    requested: bool,
    result: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>,
}

/// design.json and model-script.json of a design agent project folder.
pub(crate) fn load_design_dir(dir: &std::path::Path) -> Option<(serde_json::Value, Vec<serde_json::Value>)> {
    let design: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("design.json")).ok()?).ok()?;
    let script: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(dir.join("model-script.json")).ok()?).ok()?;
    Some((design, script))
}

pub struct App {
    pub settings: BridgeSettings,
    pub settings_path: Option<PathBuf>,
    pub secrets: Secrets,
    pub secrets_path: Option<PathBuf>,
    pub page: Page,
    pub tab_role: AreaRole,
    pub discovery: Discovery,
    pub auto_job: Option<Job<Discovery>>,
    pub auto_msg: String,
    pub suggestions: Vec<Suggestion>,
    pub tables: Vec<Table>,
    pub records: Vec<Record>,
    pub start_values: HashMap<String, Value>,
    pub build_job: Option<Job<work::Built>>,
    pub built_key: String,
    pub active_table: usize,
    pub filter: String,
    pub live: HashMap<String, Value>,
    /// One poller for each PLC connection in use, the values each last gave, and each one's state.
    pub pollers: HashMap<String, Poller>,
    pub live_by: HashMap<String, HashMap<String, ittoot_bridge::driver::Value>>,
    pub link_states: HashMap<String, LinkState>,
    /// The models of Solidcrafts that show a model project other than the page's.
    pub slots: HashMap<String, multi::Slot>,
    pub link_state: LinkState,
    pub inference: Inference,
    pub intake: Intake,
    pub intake_key: String,
    pub intake_job: Option<Job<Intake>>,
    pub sel_conn: usize,
    pub tests: HashMap<String, Result<String, String>>,
    pub test_jobs: HashMap<String, Job<Result<String, String>>>,
    pub db: DbState,
    pub pki: PathBuf,
    pub plan: Option<ModelPlan>,
    pub roles: Vec<(String, Vec<char>)>,
    pub roles_from: String,
    pub roles_key: String,
    pub all_keys: Vec<String>,
    pub signal_choices: Vec<Sugg>,
    pub auto_bindings: Vec<ModelBinding>,
    pub bindings: Vec<ModelBinding>,
    pub plan_key: String,
    /// Simulated joint values (the sliders on the Model page), by joint name.
    pub pose: HashMap<String, f64>,
    /// One entry per model target, by id: its Solidcraft process, link and status.
    pub runs: HashMap<String, ModelRun>,
    pub io: iopage::IoState,
    pub design: designpage::DesignState,
    /// The model list as last written, to save only when it changes.
    pub models_saved: String,
    /// `--go`: press Start, then Build, then follow the machine, as a person would (0 off, 1 start, 2 build, 3 done).
    pub autorun: u8,
    pub last_push: std::time::Instant,
    /// The simulated machine's demo cycle, when switched on and no PLC is connected.
    pub demo_on: bool,
    pub eng: engpage::EngState,
    pub hmi: hmipage::HmiState,
    pub phys: physpage::PhysState,
    /// `--compact`: the Model page without the job panel (a small live view beside the model).
    pub hide_job: bool,
    /// `--shot-delay S`: wait this long (live links need time) before taking the picture.
    pub shot_delay: f64,
    pub started: std::time::Instant,
    /// The design agent's model the PLC's transport runs on (design.json, model-script.json), and what the plan was built from.
    pub design_model: Option<(serde_json::Value, Vec<serde_json::Value>)>,
    pub design_stamp: u64,
    pub design_job: Option<Job<Result<(serde_json::Value, Vec<serde_json::Value>, String), String>>>,
    pub design_msg: String,
    /// The job's model projects, the one in use, and what is being typed for a new one.
    pub model_projects: Vec<ittoot_bridge::job::ModelProject>,
    pub models_key: String,
    pub active_kind: ittoot_bridge::job::ModelKind,
    pub scratch: Vec<ittoot_bridge::job::FreeBinding>,
    pub scratch_dirty: bool,
    pub new_model_name: String,
    pub job_msg: String,
    pub model_applied: bool,
    /// The name of the design model being made (saved as a model project when the agent has answered).
    pub pending_model: String,
    pub plan_build_key: String,
    /// `--cycle-at S`: run the demo this many seconds ahead before the first frame (for screenshots).
    pub demo_skip: f64,
    pub demo: Option<ittoot_bridge::demo::Demo>,
    pub demo_at: std::time::Instant,
    /// What every device shows now, and the colours last sent to each Solidcraft.
    pub shades: Vec<ittoot_bridge::devices::Shade>,
    pub colour_sent: String,
    /// Each axis' last seen position and when it changed, and when it last moved (for its speed).
    pub track: HashMap<i64, (f64, std::time::Instant)>,
    pub moved_at: HashMap<i64, std::time::Instant>,
    pub speeds: HashMap<i64, f64>,
    pub export_msg: String,
    pub pending_table: Option<String>,
    shot: Option<Shot>,
    /// `--save-deployment`: write the record once the model is ready, then quit (no window needed by hand).
    save_deployment_and_quit: bool,
    /// `--site <twin_site.json>`: the site's field, the twin as the PLANT of every PLC (`--site-write` writes the plant blocks;
    /// `--site-solidcraft <port>` makes the hand valves and the tanker in that Solidcraft and follows clicks on the valves).
    pub field: Option<std::sync::Arc<std::sync::Mutex<fieldsite::FieldView>>>,
}

/// What one model target is doing: the Solidcraft this bridge started, the link to it, a note.
#[derive(Default)]
pub struct ModelRun {
    pub child: Option<std::process::Child>,
    pub wait: Option<Job<bool>>,
    pub link: Option<work::SolidLink>,
    pub status: String,
    pub push_live: bool,
    /// The joints Solidcraft's model has (asked after a build and on connecting); `None` until it has answered.
    pub joints: Option<Vec<String>>,
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("ITTOOT").join("Bridge")
}

impl App {
    fn new(persist: bool) -> App {
        let dir = data_dir();
        let (settings_path, secrets_path) = if persist { (Some(dir.join("settings.json")), Some(dir.join("secrets.json"))) } else { (None, None) };
        let settings = settings_path.as_ref().and_then(|p| BridgeSettings::load(p).ok()).unwrap_or_default();
        let secrets = secrets_path.as_ref().and_then(|p| Secrets::load(p).ok()).unwrap_or_default();
        let mut app = App {
            settings,
            settings_path,
            secrets,
            secrets_path,
            page: Page::Settings,
            tab_role: AreaRole::Controls,
            discovery: Discovery::default(),
            auto_job: None,
            auto_msg: String::new(),
            suggestions: Vec::new(),
            tables: Vec::new(),
            records: Vec::new(),
            start_values: HashMap::new(),
            build_job: None,
            built_key: String::new(),
            active_table: 0,
            filter: String::new(),
            live: HashMap::new(),
            pollers: HashMap::new(),
            live_by: HashMap::new(),
            link_states: HashMap::new(),
            slots: HashMap::new(),
            link_state: LinkState::Disconnected,
            inference: Inference::default(),
            intake: Intake::default(),
            intake_key: String::new(),
            intake_job: None,
            sel_conn: 0,
            tests: HashMap::new(),
            test_jobs: HashMap::new(),
            db: DbState::default(),
            pki: dir.join("pki"),
            plan: None,
            roles: Vec::new(),
            roles_from: String::new(),
            roles_key: String::new(),
            all_keys: Vec::new(),
            signal_choices: Vec::new(),
            auto_bindings: Vec::new(),
            bindings: Vec::new(),
            plan_key: String::new(),
            pose: HashMap::new(),
            runs: HashMap::new(),
            io: iopage::IoState::default(),
            design: designpage::DesignState::default(),
            models_saved: String::new(),
            autorun: 0,
            last_push: std::time::Instant::now(),
            demo_on: false,
            eng: Default::default(),
            hmi: Default::default(),
            phys: Default::default(),
            hide_job: false,
            shot_delay: 0.0,
            started: std::time::Instant::now(),
            design_model: None,
            design_stamp: 0,
            design_job: None,
            design_msg: String::new(),
            model_projects: Vec::new(),
            models_key: String::from("?"),
            active_kind: Default::default(),
            scratch: Vec::new(),
            scratch_dirty: false,
            new_model_name: String::new(),
            job_msg: String::new(),
            model_applied: false,
            pending_model: String::new(),
            plan_build_key: String::new(),
            demo_skip: 0.0,
            demo: None,
            demo_at: std::time::Instant::now(),
            shades: Vec::new(),
            colour_sent: String::new(),
            track: HashMap::new(),
            moved_at: HashMap::new(),
            speeds: HashMap::new(),
            export_msg: String::new(),
            pending_table: None,
            shot: None,
            save_deployment_and_quit: false,
            field: None,
        };
        app.ensure_simulated_link();
        app.ensure_models();
        app
    }

    /// There is always at least one model target; one is active.
    pub fn ensure_models(&mut self) {
        if self.settings.models.is_empty() {
            self.settings.models.push(ittoot_bridge::target::ModelTarget::new("model1", "Model 1", ittoot_bridge::target::DEFAULT_PORT));
        }
        let ok = self.settings.active_model.as_ref().is_some_and(|id| self.settings.models.iter().any(|m| &m.id == id));
        if !ok {
            self.settings.active_model = self.settings.models.first().map(|m| m.id.clone());
        }
    }

    pub fn active_model_index(&self) -> usize {
        self.settings.active_model.as_ref().and_then(|id| self.settings.models.iter().position(|m| &m.id == id)).unwrap_or(0)
    }

    pub fn ensure_simulated_link(&mut self) {
        if !self.settings.connections.iter().any(|c| c.protocol == Protocol::Simulated) {
            let mut c = Connection::new("sim", "Simulated PLC (start values)", DeviceKind::Plc, Protocol::Simulated, "");
            c.notes = "No PLC needed: the tables show the values written in the sources.".into();
            self.settings.connections.insert(0, c);
        }
    }

    /// Load the HoistGantry test project the way a user would: give the project, press Auto-config.
    fn demo(&mut self, project: &str) {
        self.settings.projects = vec![project.to_string()];
        self.settings.document_folders = vec![project.rsplit_once(['\\', '/']).map(|(d, _)| d.to_string()).unwrap_or_default()];
        let d = auto_config(&self.settings.projects, &[], ScanLimits::default());
        self.finish_auto(d);
        if let Some(src) = self.discovery.projects.first().and_then(|p| p.sources.first()) {
            self.settings.document_folders.push(src.clone());
        }
        let mut plc = Connection::new("plc1", "Hoist gantry PLC", DeviceKind::Plc, Protocol::OpcUa, "192.168.0.1");
        plc.notes = "S7-1511-1 PN, OPC UA server enabled".into();
        self.settings.connections.push(plc);
        let mut db = Connection::new("db1", "Plant history", DeviceKind::Database, Protocol::SqlServer, "10.0.0.20");
        db.extra = "PlantHistory".into();
        db.username = "bridge_ro".into();
        self.settings.connections.push(db);
    }

    /// `--project`: use this project from the first start on. Saved work is kept: it only adds the
    /// project when it is not there yet, and finds its data blocks the first time.
    fn use_project(&mut self, project: &str) {
        if !self.settings.projects.iter().any(|p| p == project) {
            self.settings.projects.push(project.to_string());
            if let Some((dir, _)) = project.rsplit_once(['\\', '/'])
                && !self.settings.document_folders.iter().any(|d| d == dir)
            {
                self.settings.document_folders.push(dir.to_string());
            }
        }
        if self.settings.areas.is_empty() {
            let d = work::scan_projects(&self.settings.projects, &[]);
            self.finish_auto(d);
        }
    }

    pub fn start_auto(&mut self) {
        let projects = self.settings.projects.clone();
        self.auto_msg = "Scanning...".into();
        self.auto_job = Some(Job::spawn(move || work::scan_projects(&projects, &[])));
    }

    fn finish_auto(&mut self, d: Discovery) {
        let (added, removed) = self.settings.merge_auto(d.areas());
        self.settings.apply_links();
        let c = d.candidates.iter().filter(|c| c.area.role == AreaRole::Controls).count();
        let m = d.candidates.len() - c;
        self.auto_msg = format!("Found {} data areas ({c} controls, {m} management). {added} added, {removed} no longer found.", d.candidates.len());
        self.suggestions = suggestions(&d);
        self.discovery = d;
    }

    fn areas_key(&self) -> String {
        self.settings
            .areas
            .iter()
            .filter(|a| a.enabled)
            .map(|a| format!("{:?}|{:?}|{}|{:?}", a.role, a.kind, a.source, a.connection))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn save(&mut self) {
        if let Some(p) = &self.settings_path {
            let _ = self.settings.save(p);
        }
        if let Some(p) = &self.secrets_path {
            let _ = self.secrets.save(p);
        }
    }

    fn pump(&mut self, ctx: &egui::Context) {
        if let Some(d) = self.auto_job.as_ref().and_then(Job::poll) {
            self.auto_job = None;
            self.finish_auto(d);
        }
        let key = self.areas_key();
        if self.build_job.is_none() && key != self.built_key {
            self.built_key = key;
            let areas = self.settings.areas.clone();
            self.build_job = Some(Job::spawn(move || work::build(&areas)));
        }
        if let Some(b) = self.build_job.as_ref().and_then(Job::poll) {
            self.build_job = None;
            self.tables = b.tables;
            self.records = b.records;
            self.start_values = b.start_values;
            self.active_table = self.active_table.min(self.tables.len().saturating_sub(1));
            self.all_keys = self.tables.iter().flat_map(|t| t.rows.iter().map(|r| r.key.clone())).collect();
            self.signal_choices = self
                .all_keys
                .iter()
                .filter(|k| {
                    let w = ittoot_bridge::infer::words(k);
                    w.iter().any(|x| x == "actual") && w.iter().any(|x| x == "position")
                })
                .map(|k| Suggestion {
                    value: k.clone(),
                    detail: k.rsplit('.').take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("."),
                })
                .collect();
            self.plan_key.clear(); // bind again against the new signals
        }
        self.inference = infer(&self.records, &self.settings.overrides);
        self.update_model();

        let ikey = self.settings.document_folders.join("\n");
        if self.intake_job.is_none() && ikey != self.intake_key {
            self.intake_key = ikey;
            let folders = self.settings.document_folders.clone();
            self.intake_job = Some(Job::spawn(move || Intake::scan(&folders)));
        }
        if let Some(i) = self.intake_job.as_ref().and_then(Job::poll) {
            self.intake_job = None;
            self.intake = i;
            self.roles_key.clear(); // read the documents again
        }

        let done: Vec<String> = self
            .test_jobs
            .iter()
            .filter_map(|(k, j)| j.poll().map(|r| (k.clone(), r)))
            .map(|(k, r)| {
                self.tests.insert(k.clone(), r);
                k
            })
            .collect();
        for k in done {
            self.test_jobs.remove(&k);
        }
        if let Some(j) = &self.db.list_job
            && let Some(r) = j.poll()
        {
            self.db.list_job = None;
            match r {
                Ok(t) => {
                    self.db.message = format!("{} tables", t.len());
                    self.db.tables = t;
                    self.db.selected = None;
                    self.db.grid = Default::default();
                }
                Err(e) => self.db.message = e,
            }
        }
        if let Some(j) = &self.db.page_job
            && let Some(r) = j.poll()
        {
            self.db.page_job = None;
            match r {
                Ok(g) => {
                    self.db.message = format!("{} rows shown", g.rows.len());
                    self.db.grid = g;
                }
                Err(e) => self.db.message = e,
            }
        }
        if let Some(r) = self.design_job.as_ref().and_then(Job::poll) {
            self.design_job = None;
            match r {
                Ok((d, s, folder)) => {
                    self.design_msg = format!("Model from the design agent loaded ({folder}).");
                    self.design_model = Some((d, s));
                    self.design_stamp += 1;
                    self.settings.design_model_dir = folder.clone();
                    if !self.pending_model.is_empty() {
                        let mp = ittoot_bridge::job::ModelProject {
                            name: std::mem::take(&mut self.pending_model),
                            kind: ittoot_bridge::job::ModelKind::Design,
                            design_dir: folder,
                            plc_project: self.settings.projects.first().cloned().unwrap_or_default(),
                            ..Default::default()
                        };
                        let name = mp.name.clone();
                        match ittoot_bridge::job::save_model(&self.settings.job, &mp) {
                            Ok(_) => {
                                self.refresh_models();
                                self.settings.model_project = Some(name);
                                self.active_kind = ittoot_bridge::job::ModelKind::Design;
                                self.new_model_name.clear();
                            }
                            Err(e) => self.job_msg = e.to_string(),
                        }
                    }
                }
                Err(e) => self.design_msg = e,
            }
        }
        if !self.model_applied && !self.settings.job.number.trim().is_empty() {
            self.model_applied = true;
            self.refresh_models();
            let keep_dir = self.settings.design_model_dir.clone();
            let n = self.settings.model_project.clone();
            self.apply_model_project(n);
            if self.active_kind == ittoot_bridge::job::ModelKind::Template && !keep_dir.is_empty() && self.settings.model_project.is_none() {
                self.settings.design_model_dir = keep_dir;
            }
        }
        self.step_demo();
        self.pump_link();
        self.update_devices();
        self.update_slots();
        self.pump_solid();
        if self.build_job.is_some()
            || self.auto_job.is_some()
            || self.intake_job.is_some()
            || !self.test_jobs.is_empty()
            || self.db.list_job.is_some()
            || self.db.page_job.is_some()
            || !self.pollers.is_empty()
            || !self.runs.is_empty()
            || self.demo_on
            || self.eng.job.is_some()
            || self.design_job.is_some()
            || self.io.job.is_some()
            || matches!(self.page, Page::Design)
            || self.design.chat_job.is_some()
            || self.design.design_job.is_some()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(if self.demo_on { 50 } else { 150 }));
        }
    }

    /// The model plan from the inferred sizes, the stations and the documents; the signal for each joint.
    fn update_model(&mut self) {
        use ittoot_bridge::intake::DocKind;
        if self.roles_key.is_empty() {
            self.roles_key = "read".into();
            self.roles.clear();
            self.roles_from.clear();
            for d in self.intake.docs.iter().filter(|d| matches!(d.kind, DocKind::Booklet | DocKind::Fds | DocKind::Dds | DocKind::Brief)) {
                if let Some(text) = ittoot_bridge::docread::read_text(&d.path) {
                    let r = ittoot_bridge::docread::axis_roles(&text);
                    if !r.is_empty() {
                        self.roles = r;
                        self.roles_from = d.path.display().to_string();
                        break;
                    }
                }
            }
        }
        let stations = station_points(&self.records);
        // the design agent's finished model, when one was chosen and has been read
        if self.design_model.is_none() && !self.settings.design_model_dir.trim().is_empty() && self.design_job.is_none() {
            let dir = PathBuf::from(self.settings.design_model_dir.trim());
            if let Some(m) = load_design_dir(&dir) {
                self.design_model = Some(m);
                self.design_stamp += 1;
            } else {
                self.design_msg = format!("Could not read a design in {}", dir.display());
                self.settings.design_model_dir.clear();
            }
        }
        // a design model chosen on the command line or kept in the settings is a design model whatever kind was last picked
        let kind = if self.design_model.is_some() && self.active_kind == ittoot_bridge::job::ModelKind::Template {
            ittoot_bridge::job::ModelKind::Design
        } else {
            self.active_kind
        };
        let build_key = format!(
            "{:?}|{}|{}|{}|{}|{:?}",
            kind,
            self.records.len(),
            self.all_keys.len(),
            self.design_stamp,
            self.roles.len(),
            self.inference.get("axis0.length").map(|v| v.value)
        );
        if self.plan.is_none() || build_key != self.plan_build_key {
            self.plan_build_key = build_key;
            let _ = &stations;
            match self.plan_for(kind, self.design_model.as_ref()) {
                Ok(p) => {
                    self.plan = Some(p);
                    if self.design_msg.starts_with("the data gives") || self.design_msg.starts_with("The design could not") {
                        self.design_msg.clear();
                    }
                }
                Err(e) => {
                    self.design_msg = e;
                    // a design that cannot be used falls back to the plain model
                    self.plan = self.plan_for(ittoot_bridge::job::ModelKind::Template, None).ok();
                }
            }
        }
        let key = format!("{:?}", self.plan.as_ref().map(|p| &p.joints));
        if key != self.plan_key {
            self.plan_key = key;
            self.auto_bindings = match &self.plan {
                Some(p) => model::auto_bind(p, &self.all_keys.iter().map(String::as_str).collect::<Vec<_>>()),
                None => Vec::new(),
            };
        }
        self.bindings = match &self.plan {
            Some(p) => model::effective(p, &self.auto_bindings, &self.settings.bindings),
            None => Vec::new(),
        };
    }

    /// Ask the design agent for the rail and tanks of this machine: one tank per PLC station.
    pub fn start_design_model(&mut self, model: &str) {
        let stations = station_points(&self.records);
        let Some(out) = self.settings.job.design_dir(model) else {
            self.job_msg = "Give the job a number first: the design is saved in the job's folder.".into();
            return;
        };
        if stations.is_empty() {
            self.design_msg = "No stations in the data to build tanks from.".into();
            return;
        }
        self.pending_model = model.to_string();
        let title = self.settings.job.title();
        let application = self.settings.job.application().to_string();
        let project = ittoot_bridge::job::safe(model);
        let url = if self.settings.design_agent.trim().is_empty() {
            designwork::DEFAULT_URL.to_string()
        } else {
            self.settings.design_agent.trim().to_string()
        };
        let mut sorted = stations.clone();
        sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
        let n = sorted.len();
        let list: Vec<serde_json::Value> = sorted
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let role = if i == 0 {
                    "load"
                } else if i + 1 == n {
                    "unload"
                } else if i % 2 == 1 {
                    "process"
                } else {
                    "rinse"
                };
                let chem = if role == "process" {
                    "acid"
                } else if role == "rinse" {
                    "water"
                } else {
                    "none"
                };
                serde_json::json!({"id": format!("T{}", i + 1), "label": s.name, "role": role, "chemistry": chem})
            })
            .collect();
        let spec = serde_json::json!({"name": title, "application": application, "stations": list, "transporters": [{"id": "A", "serves": "all"}]});
        let output_dir = out.display().to_string();
        let standard = self.settings.model_standard.name();
        self.design_msg = "asking the design agent...".into();
        self.design_job = Some(Job::spawn(move || {
            let r = designwork::post(
                &url,
                "/api/design",
                &serde_json::json!({"project": project, "spec": spec, "output_dir": output_dir, "model_standard": standard}),
                false,
            )?;
            let folder = r["folder"].as_str().ok_or("the agent gave no folder")?.to_string();
            load_design_dir(std::path::Path::new(&folder))
                .map(|(d, s)| (d, s, folder))
                .ok_or_else(|| "the design files could not be read".to_string())
        }));
    }

    /// The demo cycle moves the simulated pose while no PLC is connected.
    fn step_demo(&mut self) {
        let dt = self.demo_at.elapsed().as_secs_f64().min(0.25);
        self.demo_at = std::time::Instant::now();
        // the demo runs with no link, or when the PLC link is not up (so the picture can still be shown)
        let simulated = self.settings.active_link.is_none() || matches!(self.link_state, LinkState::Failed(_));
        if !(self.demo_on && simulated) {
            self.demo = None;
            return;
        }
        if self.demo.is_none() {
            let stations = station_points(&self.records);
            self.demo = self.plan.as_ref().and_then(|p| ittoot_bridge::demo::Demo::new(p, &stations));
        }
        if let (Some(d), Some(p)) = (self.demo.as_mut(), self.plan.as_ref()) {
            while self.demo_skip > 0.0 {
                d.step(0.05);
                self.demo_skip -= 0.05;
            }
            d.step(dt);
            self.pose = d.pose(p);
        }
    }

    /// What each motor, sensor and peripheral shows now, and the colours pushed to Solidcraft when one changes.
    fn update_devices(&mut self) {
        use ittoot_bridge::devices::{Motion, colour_commands, shades};
        let Some(plan) = self.plan.clone() else { return };
        let position = multi::positions(&plan, &self.bindings, &self.live);
        if let (Some(d), true) = (&self.demo, self.demo_on) {
            self.speeds = d.speed.iter().enumerate().map(|(a, s)| (a as i64, *s)).collect();
        } else {
            multi::track_speeds(&mut self.track, &mut self.moved_at, &mut self.speeds, &position);
        }
        self.shades = shades(&plan, &Motion { position: &position, speed: &self.speeds, live: &self.live, keys: &self.all_keys });
        // the production look keeps real materials; the testing look also shows what each part is doing
        let testing = self.settings.model_look.is_testing();
        let key: String = if testing { self.shades.iter().map(|s| format!("{:?}", s.rgb)).collect() } else { "production".to_string() };
        if key != self.colour_sent {
            self.colour_sent = key;
            let cmds = colour_commands(&plan, if testing { &self.shades } else { &[] });
            for (id, r) in &self.runs {
                if self.slots.contains_key(id) {
                    continue;
                }
                if let (Some(link), true) = (&r.link, r.push_live) {
                    link.send(work::PushMsg::Colour(cmds.clone()));
                }
            }
        }
    }

    /// Keep Solidcraft's joints at the machine's positions.
    fn pump_solid(&mut self) {
        // the physics needs the PLC's positions oftener: the swing is smooth at ten pictures a second, not five
        let due = self.last_push.elapsed() >= std::time::Duration::from_millis(if self.physics_active() { 100 } else { 200 });
        let mut cmds = match &self.plan {
            Some(_) if due && self.active_kind == ittoot_bridge::job::ModelKind::Scratch => model::free_drive_commands(&self.scratch, &self.live),
            Some(p) if due => model::drive_commands(p, &self.bindings, &self.live),
            _ => Vec::new(),
        };
        if due && self.active_kind != ittoot_bridge::job::ModelKind::Scratch {
            self.physics_step(&mut cmds);
        }
        let ids: Vec<String> = self.runs.keys().cloned().collect();
        let mut answers: Vec<(String, String, String)> = Vec::new();
        for id in ids {
            let cmds_here = if due { self.drive_for(&id, &cmds) } else { Vec::new() };
            // a Solidcraft this bridge started: once its control port answers, connect to it
            let ready = self.runs.get(&id).and_then(|r| r.wait.as_ref()).and_then(Job::poll);
            if let Some(up) = ready {
                let target = self.settings.models.iter().find(|m| m.id == id).cloned();
                let token = self.secrets.get(&format!("model:{id}")).unwrap_or("").to_string();
                let dir = self.deployment_dir_for(&id);
                if let (Some(r), Some(m)) = (self.runs.get_mut(&id), target) {
                    r.wait = None;
                    if up {
                        let link = work::SolidLink::spawn(m.address(), token, dir);
                        link.send(work::PushMsg::Probe);
                        r.link = Some(link);
                        r.joints = None;
                        r.status = format!("connected to Solidcraft on {}", m.address());
                    } else {
                        r.status = format!("Solidcraft did not open its control port {} within a minute", m.port);
                    }
                }
            }
            let Some(r) = self.runs.get_mut(&id) else { continue };
            // the window was closed by hand
            if let Some(child) = r.child.as_mut()
                && let Ok(Some(code)) = child.try_wait()
            {
                r.child = None;
                r.link = None;
                r.push_live = false;
                r.status = format!("Solidcraft closed ({code})");
            }
            if let Some(s) = &r.link {
                while let Ok(m) = s.rx.try_recv() {
                    if let Some(list) = m.strip_prefix("joints:") {
                        r.joints = Some(list.split('|').filter(|n| !n.is_empty()).map(String::from).collect());
                    } else if let Some(call) = m.strip_prefix("call:") {
                        // answered engine commands (the physics running in Solidcraft): handled below, once this borrow of the runs is over
                        if let Some((tag, body)) = call.split_once(':') {
                            answers.push((id.clone(), tag.to_string(), body.to_string()));
                        }
                    } else {
                        r.status = m;
                    }
                }
                if r.push_live && !cmds_here.is_empty() {
                    s.send(work::PushMsg::Drive(cmds_here));
                }
            }
        }
        for (id, tag, body) in answers {
            self.engine_answer(&id, &tag, &body);
        }
        if due {
            self.last_push = std::time::Instant::now();
        }
    }

    pub fn link_name(&self) -> String {
        match self.settings.active_link.as_ref().and_then(|id| self.settings.connections.iter().find(|c| &c.id == id)) {
            Some(c) => c.name.clone(),
            None => "Start values in the sources".into(),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        self.pump(ctx);
        self.draw(ui);
        let before = self.settings_path.is_some();
        if before && ctx.input(|i| i.pointer.any_released() || i.key_released(egui::Key::Enter)) {
            self.save();
        }
        self.screenshot_step(ctx);
        self.deployment_step(ctx);
    }
}

impl App {
    fn deployment_step(&mut self, ctx: &egui::Context) {
        if !self.save_deployment_and_quit {
            return;
        }
        ctx.request_repaint();
        let busy = self.build_job.is_some() || self.auto_job.is_some() || self.intake_job.is_some();
        if busy || (self.tables.is_empty() && !self.settings.areas.is_empty()) {
            return;
        }
        if let Some(plan) = self.plan.clone() {
            println!("{}", self.save_deployment(&plan));
            println!("folder: {}", self.deployment_dir().display());
        } else {
            println!("no model plan could be made");
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let busy = self.build_job.is_some() || self.auto_job.is_some() || self.intake_job.is_some();
        let waiting = self.tables.is_empty() && !self.settings.areas.is_empty();
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        if busy || waiting {
            return;
        }
        shot.frames += 1;
        if shot.frames >= 8 && !shot.requested && self.started.elapsed().as_secs_f64() >= self.shot_delay {
            shot.requested = true;
            let slot = shot.result.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut g) = slot.lock() {
                    *g = Some(img);
                }
            });
        }
        let image = shot.result.lock().ok().and_then(|g| g.clone());
        if let Some(img) = image {
            let [w, h] = img.size;
            let mut out = image::RgbaImage::new(w as u32, h as u32);
            for (n, px) in img.pixels.iter().enumerate() {
                out.put_pixel((n % w) as u32, (n / w) as u32, image::Rgba([px.r(), px.g(), px.b(), 255]));
            }
            let _ = out.save(&shot.path);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    // the twin as the plant of a PLC through its physical I/O only (rule IO-01, v2.0 projects); `--site` keeps the plant-block route
    if args.iter().any(|a| a == "--twin-io") {
        std::process::exit(fieldio::cli(&args));
    }
    if let Some(f) = arg(&args, "--io-export") {
        iowork::cli_export(&f, &arg(&args, "--out").unwrap_or_else(|| "io_out".into()));
        return Ok(());
    }
    if args.iter().any(|a| a == "--io-build") {
        iowork::cli_build(&args);
        return Ok(());
    }
    if let Some(pdf) = arg(&args, "--io-read") {
        iowork::cli(&pdf, arg(&args, "--pages"));
        return Ok(());
    }
    if let Some(pdf) = arg(&args, "--io-grid") {
        iowork::grid_debug(&pdf, arg(&args, "--page-no").and_then(|p| p.parse().ok()).unwrap_or(1));
        return Ok(());
    }
    let shot_path = arg(&args, "--shot");
    let demo = arg(&args, "--demo");
    let page = arg(&args, "--page");
    let mut app = App::new(
        (shot_path.is_none() && demo.is_none() && !args.iter().any(|a| a == "--save-deployment")) || args.iter().any(|a| a == "--load-settings"),
    );
    if let Some(p) = &demo {
        app.demo(p);
    }
    if let Some(p) = arg(&args, "--project") {
        app.use_project(&p);
    }
    if let Some(name) = page
        && let Some((p, _, _)) = Page::ALL.iter().find(|(_, _, key)| *key == name)
    {
        app.page = *p;
    }
    if let Some(f) = arg(&args, "--io-load") {
        if let Ok(points) = std::fs::read_to_string(&f)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Vec<ittoot_io::IoPoint>>(&t).map_err(|e| e.to_string()))
        {
            app.io.summary = format!("{} channels loaded from {f}", points.len());
            app.io.points = points;
            app.io_rename();
        }
        app.io.table_pdf = arg(&args, "--io-table").unwrap_or_default();
        app.io.drawing_pdf = arg(&args, "--io-drawing").unwrap_or_default();
    }
    if let Some(n) = arg(&args, "--conn").and_then(|n| n.parse::<usize>().ok()) {
        app.sel_conn = n;
    }
    if let Some(j) = arg(&args, "--job") {
        app.settings.job.number = j;
    }
    if let Some(r) = arg(&args, "--job-root") {
        app.settings.job.root = r;
    }
    if let Some(spec) = arg(&args, "--new-model") {
        // kind:name, for tests and scripts (the same as the Model page buttons)
        let (kind, name) = spec.split_once(':').unwrap_or((spec.as_str(), ""));
        app.new_model_name = name.to_string();
        app.refresh_models();
        match kind {
            "template" => app.new_model(ittoot_bridge::job::ModelKind::Template),
            "scratch" => app.new_model(ittoot_bridge::job::ModelKind::Scratch),
            _ => app.new_model(ittoot_bridge::job::ModelKind::Design),
        }
        app.model_applied = true;
    }
    if let Some(d) = arg(&args, "--design-model") {
        app.settings.design_model_dir = d;
    }
    if let Some(t) = arg(&args, "--table") {
        app.pending_table = Some(t);
    }
    app.autorun = u8::from(args.iter().any(|a| a == "--go"));
    if let Some(site) = arg(&args, "--site") {
        let port = arg(&args, "--site-solidcraft").and_then(|p| p.parse::<u16>().ok());
        let opts = fieldsite::FieldOptions {
            write: args.iter().any(|a| a == "--site-write"),
            solidcraft: port,
            build: port.is_some() && !args.iter().any(|a| a == "--site-no-build"),
            scenarios: arg(&args, "--site-scenarios"),
            ..Default::default()
        };
        app.field = Some(fieldsite::spawn(site, opts));
    }
    app.demo_on = args.iter().any(|a| a == "--cycle");
    app.hide_job = args.iter().any(|a| a == "--compact");
    app.shot_delay = arg(&args, "--shot-delay").and_then(|s| s.parse().ok()).unwrap_or(0.0);
    app.demo_skip = arg(&args, "--cycle-at").and_then(|s| s.parse().ok()).unwrap_or(0.0);
    app.save_deployment_and_quit = args.iter().any(|a| a == "--save-deployment");
    if let Some(p) = shot_path {
        app.shot = Some(Shot { path: PathBuf::from(p), frames: 0, requested: false, result: Default::default() });
    }
    let size = arg(&args, "--size")
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])))
        .unwrap_or([1500.0, 920.0]);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size([520.0, 480.0])
            .with_title("ITTOOT Solidcraft - OT Connection Bridge"),
        ..Default::default()
    };
    eframe::run_native(
        "ittoot-bridge",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}
