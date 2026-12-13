//! The process values of the site twin: what the plant's transmitters read besides the levels. Temperature (heaters against heat loss,
//! coolers), pH (dosing against drift and what flows in), conductivity (rinses rise with what is dragged in and fall with fresh feed), an RO
//! unit's permeate (membrane fouling), a mixed-bed DI unit's break-through (resin left), filter differential pressure (fouling, backwash),
//! and the flow, pressure and speed of pumps (VFD reference, ramped). Field faults the user sets (a motor tripped, a valve stuck, a heater
//! stuck on, a failed sensor, a leak) and conditions (a level, an offset, a drift, fouling, resin) act as PLANT behaviour: the PLCs get field
//! values only, never a command.
//!
//! Every number is data (`twin_site.json` `process`, `analog`, `faults`, `tags`, made by the site generator). Nothing here names a plant.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::{EFFLUENT, PlcKey, Site, SiteOut, Slot};

/// What a failed-low or failed-high transmitter gives (beyond any range: the PLC clamps it to its raw limits and sees the wire fault).
pub const SENSOR_FAIL: f64 = 1.0e9;
/// The smallest share of a vessel's capacity counted as its liquid for heat and pH (an almost empty tank does not swing without bound).
pub const MIN_LIQUID_SHARE: f64 = 0.02;
/// A pump counts as turning above this speed (%).
pub const TURNING_PCT: f64 = 1.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Props {
    pub temp_c: f64,
    pub ph: f64,
    pub cond_us: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SourceProps {
    pub temp_c: Option<f64>,
    pub cond_us: Option<f64>,
    pub ph: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct VesselRule {
    /// A regex-free pattern: `^T\d+$` style rows are matched with [`pattern_fits`] (anchors, `\d+`, literal text, `|` alternatives).
    #[serde(rename = "match")]
    pub matches: String,
    pub temp_c: Option<f64>,
    pub ph: Option<f64>,
    pub cond_us: Option<f64>,
    pub loss_kw_per_c: Option<f64>,
    pub buffer_mol_per_l_ph: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExtraVessel {
    pub tag: String,
    pub name: String,
    /// Liquid volume (L) of a process-only vessel (no level row).
    pub volume_l: Option<f64>,
    /// Or its heat capacity straight away (kJ/K), e.g. a dryer's air and steel.
    pub heat_cap_kj_per_k: Option<f64>,
    pub loss_kw_per_c: Option<f64>,
    pub temp_c: Option<f64>,
    pub ph: Option<f64>,
    pub cond_us: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HeatRow {
    pub vessel: String,
    pub kw: f64,
    /// PLC outputs; any of them on = on.
    pub keys: Vec<PlcKey>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DoseRow {
    pub tag: String,
    pub vessel: String,
    /// +1 a base (raises pH), -1 an acid.
    pub sign: f64,
    pub lps: f64,
    pub mol_per_l: f64,
    pub keys: Vec<PlcKey>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LeakData {
    pub lpm: f64,
    /// vessel -> the leak detector input slot (Twin_Plant_01 bits).
    pub detectors: BTreeMap<String, Slot>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PumpData {
    pub id: String,
    /// The PLC motor row's tag (faults are set on it).
    pub tag: String,
    pub run: Vec<PlcKey>,
    /// The VFD speed reference (%); none = full speed when running.
    pub speed: Option<PlcKey>,
    pub head_bar: f64,
    pub flow_lpm: f64,
    pub ramp_pct_s: f64,
    pub static_bar: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RoData {
    pub id: String,
    /// The pump unit's id.
    pub pump: String,
    pub valves: Vec<PlcKey>,
    /// A source or a vessel.
    pub feed: String,
    pub rejection_pct: f64,
    pub permeate_lpm: f64,
    pub feed_bar_clean: f64,
    pub bar_per_fouling_pct: f64,
    pub flow_loss_per_fouling_pct: f64,
    pub rejection_loss_per_fouling_pct: f64,
    pub fouling_pct: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DiData {
    pub id: String,
    pub valves: Vec<PlcKey>,
    pub flow_lpm: f64,
    /// Litres it treats from full resin to none.
    pub capacity_l: f64,
    pub resin_pct: f64,
    pub inlet_cond_us: f64,
    pub outlet_good_us: f64,
    /// Below this resin % the outlet conductivity starts to rise.
    pub break_pct: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilterData {
    pub id: String,
    pub valves: Vec<PlcKey>,
    pub backwash: Option<PlcKey>,
    pub flow_lpm: f64,
    pub dp_clean_bar: f64,
    pub dp_per_fouling_pct: f64,
    pub fouling_pct_per_m3: f64,
    pub backwash_pct_per_s: f64,
    pub fouling_pct: f64,
}

/// `twin_site.json` `process`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProcessData {
    pub ambient_c: f64,
    pub boil_c: f64,
    pub water_kj_per_lk: f64,
    pub sources: BTreeMap<String, SourceProps>,
    pub vessel_defaults: VesselRule,
    pub vessels: Vec<VesselRule>,
    pub extra: Vec<ExtraVessel>,
    pub heaters: Vec<HeatRow>,
    pub coolers: Vec<HeatRow>,
    pub dosing: Vec<DoseRow>,
    pub leak: LeakData,
    pub pumps: Vec<PumpData>,
    pub ro: Vec<RoData>,
    pub di: Vec<DiData>,
    pub filters: Vec<FilterData>,
}

/// A PLC analogue row the twin feeds (`twin_site.json` `analog`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AnalogData {
    pub slot: Slot,
    /// The vessel or unit it reads.
    pub of: String,
    pub quantity: String,
    pub units: String,
    pub eng: Vec<f64>,
    /// LL / L / H / HH (engineering units).
    pub limits: BTreeMap<String, f64>,
    /// Model value x scale = the row's engineering value.
    pub scale: f64,
    /// The row's value in the PLC (read at the start).
    pub value: PlcKey,
}

/// A motor or valve that can have a field fault (`twin_site.json` `faults`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FaultData {
    pub slot: Slot,
    pub kind: String,
    /// What the PLC commands it (a valve's open coil, a motor's run, a reversible motor's forward and reverse): the twin reads it, so
    /// equipment operated in the model goes against what the PLC wants.
    pub cmd: Vec<PlcKey>,
}

/// A part of the model (a scene item with a tag, `twin_site.json` `tags.model`): what it shows and whether the user may operate it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelPart {
    pub tag: String,
    /// Its name in the model: its component, and the start of each of its bodies' names (`VMB2-IN`, `VMB2-IN (valve_blue)`).
    pub name: String,
    /// What it is called (the scene's name: `Valve VMB2-IN`), a panel's title.
    pub title: String,
    pub part: String,
    /// The signals it shows as a live tag (the main one first); empty: no tag.
    pub display: Vec<String>,
    /// The user may operate it in the model (a valve shut or opened, a motor stopped), so the PLC program can be seen to resolve it or alarm.
    pub allow_activation: bool,
    /// Where its tag hangs (mm): the top middle of its bounds.
    pub at: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TagPlace {
    #[serde(rename = "match")]
    pub matches: String,
    pub start: Vec<f64>,
    pub step: Vec<f64>,
}

/// `twin_site.json` `tags`: how the live tags hang on the model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TagsData {
    /// Body name templates (`{tag}` = the item); the first is the one asked for.
    pub body: Vec<String>,
    pub offset_mm: Vec<f64>,
    pub decimals: BTreeMap<String, usize>,
    /// Where items with no place of their own hang (by pattern: start, then a step for each next item).
    pub places: Vec<TagPlace>,
    /// Places by item (mm), over everything else.
    pub at: BTreeMap<String, Vec<f64>>,
    /// The order in which a quantity is the one on the chip when nothing is wrong (temp, ph, cond, pressure, flow, level, speed, resin,
    /// fouling); a fault or a value past a limit always comes first. Empty: that order.
    pub primary: Vec<String>,
    /// The word for what an item is, by its role (`line`, `tank`, `process`, `pump`, `ro`, `di`, `filter`): the panel's title.
    pub roles: BTreeMap<String, String>,
    /// A panel title by item, over the role word.
    pub titles: BTreeMap<String, String>,
    /// The model's parts with their settings. When there are any, an item that is one of them shows a tag only if it has `display`, its chip
    /// shows that signal, and a transmitter with `display` gets a tag of its own; an item the model does not list keeps its tag.
    pub model: Vec<ModelPart>,
    /// Items the model holds under another tag (the twin's `CIP` tank is the model's `CIP-1` skid, the pump `P-RO1` is part of `RO1`).
    pub model_of: BTreeMap<String, String>,
}

/// The quantities in the order they go on a chip when the data gives none.
pub const PRIMARY_DEFAULT: [&str; 9] = ["temp", "ph", "cond", "pressure", "flow", "level", "speed", "resin", "fouling"];

/// A field fault the user gives the plant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FaultKind {
    /// A motor's overload / drive trips: it stops, the PLC sees the overload and no run feedback.
    Trip,
    StuckOpen,
    StuckClosed,
    /// A heater (its steam valve or contactor) heats whatever the PLC asks.
    HeaterOn,
    SensorLow,
    SensorHigh,
    /// The transmitter holds its last value.
    SensorFrozen,
    /// The vessel leaks (litres lost, its leak detector made).
    Leak,
}

impl FaultKind {
    pub const ALL: [FaultKind; 8] = [
        FaultKind::Trip,
        FaultKind::StuckOpen,
        FaultKind::StuckClosed,
        FaultKind::HeaterOn,
        FaultKind::SensorLow,
        FaultKind::SensorHigh,
        FaultKind::SensorFrozen,
        FaultKind::Leak,
    ];

    pub fn text(self) -> &'static str {
        match self {
            FaultKind::Trip => "pump / motor trip",
            FaultKind::StuckOpen => "valve stuck open",
            FaultKind::StuckClosed => "valve stuck closed",
            FaultKind::HeaterOn => "heater stuck on",
            FaultKind::SensorLow => "sensor fail low",
            FaultKind::SensorHigh => "sensor fail high",
            FaultKind::SensorFrozen => "sensor frozen",
            FaultKind::Leak => "leak",
        }
    }

    /// The code the PLC's fault slot gets (motors and valves only; 0 = none).
    pub fn slot_code(self) -> i32 {
        match self {
            FaultKind::Trip => 1,
            FaultKind::StuckOpen | FaultKind::HeaterOn => 2,
            FaultKind::StuckClosed => 3,
            _ => 0,
        }
    }
}

/// One change to the plant: a condition or a fault, now or `at_s` seconds after a scenario starts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Action {
    pub at_s: f64,
    /// A vessel, a unit, a motor, a valve or a transmitter tag.
    pub item: String,
    /// level (%), tempOffset (C), phOffset, phDrift (pH per minute), fouling (%), resin (%), fault, clear (its fault), clearAll.
    pub set: String,
    pub value: f64,
    pub fault: Option<FaultKind>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Scenario {
    pub name: String,
    pub note: String,
    pub steps: Vec<Action>,
}

/// `scenarios.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scenarios {
    pub scenarios: Vec<Scenario>,
}

/// What a live tag says about its item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagState {
    Info,
    #[default]
    Ok,
    Warning,
    Alarm,
}

impl TagState {
    pub fn word(self) -> &'static str {
        match self {
            TagState::Info => "info",
            TagState::Ok => "ok",
            TagState::Warning => "warning",
            TagState::Alarm => "alarm",
        }
    }
}

/// A live tag of an item, as the model should show it now: a short chip (`text`: the item and its most important value) and the rows of
/// the panel a click on the chip opens (every value, its range, its limits; the statistics are added by [`TagStats`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tag {
    pub id: String,
    pub body: Option<String>,
    pub point: [f64; 3],
    pub offset: [f64; 3],
    pub text: String,
    pub state: TagState,
    pub title: String,
    pub rows: Vec<TagRow>,
}

/// One line of a live tag's panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TagRow {
    /// What it is (`TT-T12 temperature`, or the equipment tag of a fault).
    pub label: String,
    /// The value with its unit, or the fault's words.
    pub value: String,
    /// The number behind the value (none for a fault or a failed sensor).
    pub number: Option<f64>,
    /// How the number is shown (decimals, unit) in the statistics.
    pub decimals: usize,
    pub unit: String,
    pub state: TagState,
    /// Where the value sits in its range, 0 to 100.
    pub percent: Option<f64>,
    /// The limits (`L 20  H 80  HH 85`); [`TagStats`] adds the minimum, maximum and average.
    pub note: String,
    /// The quantity (`temp`, `ph`, `cond`, ... `level`; `fault` for a fault): picks the chip's value.
    pub quantity: String,
}

/// The minimum, maximum and average of every panel row's number since the twin started.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TagStats {
    seen: BTreeMap<String, (f64, f64, f64, u64)>,
}

impl TagStats {
    /// Take this step's numbers in and write each row's statistics into its note.
    pub fn apply(&mut self, tags: &mut [Tag]) {
        for tag in tags.iter_mut() {
            for r in tag.rows.iter_mut() {
                let Some(v) = r.number.filter(|v| v.is_finite()) else { continue };
                let e = self.seen.entry(format!("{}/{}", tag.id, r.label)).or_insert((v, v, 0.0, 0));
                e.0 = e.0.min(v);
                e.1 = e.1.max(v);
                e.2 += v;
                e.3 += 1;
                let avg = e.2 / e.3 as f64;
                let d = r.decimals;
                let stats = format!("min {}  max {}  avg {}{}", fmt(e.0, d), fmt(e.1, d), fmt(avg, d), r.unit);
                r.note = if r.note.is_empty() { stats } else { format!("{}  |  {stats}", r.note) };
            }
        }
    }
}

/// The state of the process (besides litres).
#[derive(Clone, Debug, Default)]
pub struct ProcessState {
    /// Vessel (liquid or process-only) -> its liquid's properties.
    pub props: BTreeMap<String, Props>,
    pub drift_ph_per_min: BTreeMap<String, f64>,
    /// Equipment or transmitter tag -> its fault.
    pub faults: BTreeMap<String, FaultKind>,
    /// The faults that are equipment operated by hand in the model (shut, opened or stopped against the PLC), not broken.
    pub by_hand: std::collections::BTreeSet<String>,
    pub speed_pct: BTreeMap<String, f64>,
    pub ro_fouling: BTreeMap<String, f64>,
    pub di_resin: BTreeMap<String, f64>,
    pub filter_fouling: BTreeMap<String, f64>,
    /// Model values of every item and quantity this step (item, quantity) -> value.
    pub values: BTreeMap<(String, String), f64>,
    /// What each analogue slot was given last (a frozen transmitter keeps it).
    pub last_analog: Vec<Option<f64>>,
    /// Actions waiting for their time (seconds of plant time).
    pub pending: Vec<(f64, Action)>,
    pub clock_s: f64,
}

/// Does `text` fit `pattern`, the small regex set the data uses: `^` / `$` anchors, alternatives with `|` (at the top or in brackets, not
/// nested), `\\d+` / `\\d` for digits, `.*` / `.+` for anything, the rest literal. (A full regex engine is not needed here: the generator
/// resolves the PLC's own patterns.)
pub fn pattern_fits(pattern: &str, text: &str) -> bool {
    let p = pattern.replace("?:", "");
    split_top(&p).into_iter().flat_map(|alt| expand(&alt)).any(|alt| {
        let (start, a) = match alt.strip_prefix('^') {
            Some(r) => (true, r.to_string()),
            None => (false, alt.clone()),
        };
        let (end, a) = match a.strip_suffix('$') {
            Some(r) => (true, r.to_string()),
            None => (false, a),
        };
        let toks = tokens(&a);
        if start { fits_at(&toks, text, end) } else { bounds(text).into_iter().any(|i| fits_at(&toks, &text[i..], end)) }
    })
}

/// The alternatives of a pattern at bracket depth 0.
fn split_top(p: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut depth = 0i32;
    for c in p.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c == '|' && depth == 0 {
            out.push(String::new());
        } else if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out
}

/// Every pattern a bracketed group's alternatives make (groups taken out, left to right).
fn expand(p: &str) -> Vec<String> {
    let Some(open) = p.find('(') else { return vec![p.to_string()] };
    let Some(len) = p[open..].find(')') else { return vec![p.replace('(', "")] };
    let close = open + len;
    let (head, inner, tail) = (&p[..open], &p[open + 1..close], &p[close + 1..]);
    inner.split('|').flat_map(|o| expand(&format!("{head}{o}{tail}"))).collect()
}

/// Every char boundary of `text`, its end included.
fn bounds(text: &str) -> Vec<usize> {
    text.char_indices().map(|(i, _)| i).chain(std::iter::once(text.len())).collect()
}

#[derive(Debug)]
enum Tok {
    Lit(char),
    /// `\d+` (more) or `\d`.
    Digit {
        more: bool,
    },
    /// `.*` (may be empty) or `.+`.
    Any {
        empty: bool,
    },
}

fn tokens(p: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut it = p.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('d') => {
                    let more = it.peek() == Some(&'+');
                    if more {
                        it.next();
                    }
                    out.push(Tok::Digit { more });
                }
                Some(x) => out.push(Tok::Lit(x)),
                None => {}
            },
            '.' if matches!(it.peek(), Some('*') | Some('+')) => {
                let empty = it.next() == Some('*');
                out.push(Tok::Any { empty });
            }
            _ => out.push(Tok::Lit(c)),
        }
    }
    out
}

fn fits_at(toks: &[Tok], text: &str, end: bool) -> bool {
    let Some((first, rest)) = toks.split_first() else { return !end || text.is_empty() };
    match first {
        Tok::Lit(c) => text.strip_prefix(*c).is_some_and(|t| fits_at(rest, t, end)),
        Tok::Digit { more } => {
            let n = text.chars().take_while(char::is_ascii_digit).count();
            let max = if *more { n } else { n.min(1) };
            (1..=max).rev().any(|k| fits_at(rest, &text[k..], end))
        }
        Tok::Any { empty } => bounds(text).into_iter().filter(|i| *empty || *i > 0).rev().any(|i| fits_at(rest, &text[i..], end)),
    }
}

impl Site {
    /// The process rule of a vessel: its defaults, then every rule whose pattern fits, in order.
    fn vessel_rule(&self, tag: &str) -> VesselRule {
        let p = &self.data.process;
        let mut r = p.vessel_defaults.clone();
        for v in p.vessels.iter().filter(|v| pattern_fits(&v.matches, tag)) {
            r.temp_c = v.temp_c.or(r.temp_c);
            r.ph = v.ph.or(r.ph);
            r.cond_us = v.cond_us.or(r.cond_us);
            r.loss_kw_per_c = v.loss_kw_per_c.or(r.loss_kw_per_c);
            r.buffer_mol_per_l_ph = v.buffer_mol_per_l_ph.or(r.buffer_mol_per_l_ph);
        }
        r
    }

    /// Start every vessel's properties and every unit from the data.
    pub(super) fn start_process(&mut self) {
        let tags: Vec<String> = self.data.vessels.iter().map(|v| v.tag.clone()).collect();
        for t in tags {
            let r = self.vessel_rule(&t);
            self.proc.props.insert(t, Props { temp_c: r.temp_c.unwrap_or(20.0), ph: r.ph.unwrap_or(7.0), cond_us: r.cond_us.unwrap_or(0.0) });
        }
        for x in self.data.process.extra.clone() {
            let r = self.vessel_rule(&x.tag);
            let p = Props {
                temp_c: x.temp_c.or(r.temp_c).unwrap_or(20.0),
                ph: x.ph.or(r.ph).unwrap_or(7.0),
                cond_us: x.cond_us.or(r.cond_us).unwrap_or(0.0),
            };
            self.proc.props.insert(x.tag, p);
        }
        for r in &self.data.process.ro {
            self.proc.ro_fouling.insert(r.id.clone(), r.fouling_pct.clamp(0.0, 100.0));
        }
        for d in &self.data.process.di {
            self.proc.di_resin.insert(d.id.clone(), d.resin_pct.clamp(0.0, 100.0));
        }
        for f in &self.data.process.filters {
            self.proc.filter_fouling.insert(f.id.clone(), f.fouling_pct.clamp(0.0, 100.0));
        }
        self.proc.last_analog = vec![None; self.data.analog.len()];
    }

    /// The properties of what a line delivers: a vessel's own liquid, or what a source brings.
    pub(super) fn props_of(&self, from: &str) -> Props {
        if let Some(p) = self.proc.props.get(from) {
            return *p;
        }
        let d = &self.data.process;
        let s = d.sources.get(from).cloned().unwrap_or_default();
        let def = &d.vessel_defaults;
        Props {
            temp_c: s.temp_c.or(def.temp_c).unwrap_or(d.ambient_c),
            ph: s.ph.or(def.ph).unwrap_or(7.0),
            cond_us: s.cond_us.or(def.cond_us).unwrap_or(0.0),
        }
    }

    /// `got` litres with properties `p` arrived in vessel `dst`, which held `before` litres: the liquid mixes.
    pub(super) fn mix_in(&mut self, dst: usize, before: f64, got: f64, p: Props) {
        if got <= 0.0 {
            return;
        }
        let Some(tag) = self.data.vessels.get(dst).map(|v| v.tag.clone()) else { return };
        let total = before.max(0.0) + got;
        let e = self.proc.props.entry(tag).or_default();
        let w = got / total;
        e.temp_c += (p.temp_c - e.temp_c) * w;
        e.ph += (p.ph - e.ph) * w;
        e.cond_us += (p.cond_us - e.cond_us) * w;
    }

    /// Take a PLC row's value at the start (a vessel's temperature, pH or conductivity: the plant is where the PLC says it is).
    pub fn set_analog_from_plc(&mut self, i: usize, eng: f64) {
        let Some(a) = self.data.analog.get(i).cloned() else { return };
        if !eng.is_finite() {
            return;
        }
        let scale = if a.scale.is_finite() && a.scale != 0.0 { a.scale } else { 1.0 };
        let v = eng / scale;
        if let Some(p) = self.proc.props.get_mut(&a.of) {
            match a.quantity.as_str() {
                "temp" => p.temp_c = v,
                "ph" => p.ph = v.clamp(0.0, 14.0),
                "cond" => p.cond_us = v.max(0.0),
                _ => {}
            }
        }
    }

    pub fn fault_of(&self, tag: &str) -> Option<FaultKind> {
        self.proc.faults.get(tag).copied()
    }

    /// A PLC valve as the plant has it: what the PLC reads, unless the valve is stuck.
    pub(super) fn valve_open(&self, k: &PlcKey, plc: &dyn Fn(&PlcKey) -> Option<f64>) -> bool {
        match self.fault_of(&k.tag) {
            Some(FaultKind::StuckOpen) | Some(FaultKind::HeaterOn) => true,
            Some(FaultKind::StuckClosed) => false,
            _ => plc(k).unwrap_or(0.0) >= 0.5,
        }
    }

    /// A PLC pump as the plant has it: what the PLC reads, unless it is tripped.
    pub(super) fn pump_running(&self, k: &PlcKey, plc: &dyn Fn(&PlcKey) -> Option<f64>) -> bool {
        self.fault_of(&k.tag) != Some(FaultKind::Trip) && plc(k).unwrap_or(0.0) >= 0.5
    }

    /// Apply a condition or a fault now. Returns what was done (for the log), or why not.
    pub fn apply(&mut self, a: &Action) -> Result<String, String> {
        let item = a.item.as_str();
        let v = a.value;
        if !v.is_finite() {
            return Err(format!("{item}: the value is not a number"));
        }
        match a.set.as_str() {
            "level" => {
                let i = self.vessel(item).ok_or_else(|| format!("{item}: no such vessel"))?;
                let cap = self.data.vessels[i].capacity_l;
                self.litres[i] = cap * v.clamp(0.0, 100.0) / 100.0;
                Ok(format!("{item}: level set to {:.1} %", v.clamp(0.0, 100.0)))
            }
            "tempOffset" | "phOffset" => {
                let p = self.proc.props.get_mut(item).ok_or_else(|| format!("{item}: no such vessel"))?;
                if a.set == "tempOffset" {
                    p.temp_c += v;
                    Ok(format!("{item}: temperature {v:+.1} C (now {:.1} C)", p.temp_c))
                } else {
                    p.ph = (p.ph + v).clamp(0.0, 14.0);
                    Ok(format!("{item}: pH {v:+.2} (now {:.2})", p.ph))
                }
            }
            "phDrift" => {
                if !self.proc.props.contains_key(item) {
                    return Err(format!("{item}: no such vessel"));
                }
                if v == 0.0 {
                    self.proc.drift_ph_per_min.remove(item);
                } else {
                    self.proc.drift_ph_per_min.insert(item.to_string(), v);
                }
                Ok(format!("{item}: pH drifts {v:+.3} per minute"))
            }
            "fouling" => {
                let v = v.clamp(0.0, 100.0);
                if let Some(f) = self.proc.ro_fouling.get_mut(item) {
                    *f = v;
                } else if let Some(f) = self.proc.filter_fouling.get_mut(item) {
                    *f = v;
                } else {
                    return Err(format!("{item}: no RO unit or filter"));
                }
                Ok(format!("{item}: fouling {v:.0} %"))
            }
            "resin" => {
                let r = self.proc.di_resin.get_mut(item).ok_or_else(|| format!("{item}: no DI unit"))?;
                *r = v.clamp(0.0, 100.0);
                Ok(format!("{item}: resin left {:.0} %", *r))
            }
            "fault" => {
                let f = a.fault.ok_or_else(|| format!("{item}: which fault?"))?;
                if !self.fault_target_known(item, f) {
                    return Err(format!("{item}: {} does not fit it", f.text()));
                }
                self.proc.faults.insert(item.to_string(), f);
                self.proc.by_hand.remove(item);
                Ok(format!("{item}: {}", f.text()))
            }
            "clear" => {
                let had = self.proc.faults.remove(item);
                self.proc.by_hand.remove(item);
                Ok(match had {
                    Some(f) => format!("{item}: {} cleared", f.text()),
                    None => format!("{item}: no fault"),
                })
            }
            "clearAll" => {
                let n = self.proc.faults.len();
                self.proc.faults.clear();
                self.proc.by_hand.clear();
                self.proc.drift_ph_per_min.clear();
                Ok(format!("{n} faults and every drift cleared"))
            }
            other => Err(format!("{item}: unknown condition {other}")),
        }
    }

    /// The model part with this tag (the model's settings), if the data lists it.
    pub fn model_part(&self, tag: &str) -> Option<&ModelPart> {
        let tag = self.data.tags.model_of.get(tag).map_or(tag, String::as_str);
        self.data.tags.model.iter().find(|m| m.tag == tag)
    }

    /// The model part a body of the model is (its name, or a body of it: the name and then a non-letter), if the data lists one.
    pub fn model_part_of_body(&self, body: &str) -> Option<&ModelPart> {
        let of = |m: &&ModelPart| {
            body == m.name
                || body.strip_prefix(m.name.as_str()).is_some_and(|rest| rest.starts_with(|c: char| !c.is_ascii_alphanumeric() && c != '-'))
        };
        self.data.tags.model.iter().filter(of).max_by_key(|m| m.name.len())
    }

    /// The user operates a piece of equipment in the model (its part allows activation): a valve the PLC has open is held shut, one it has
    /// shut is held open, a motor is stopped (no run feedback, overload made: the PLC sees a trip). Operated again, it is given back to the
    /// PLC. Returns what was done (for the log) and the fault it set (None: given back), or why not.
    pub fn operate(&mut self, tag: &str, plc: &dyn Fn(&PlcKey) -> Option<f64>) -> Result<(String, Option<FaultKind>), String> {
        if !self.model_part(tag).is_some_and(|m| m.allow_activation) {
            return Err(format!("{tag}: the model does not allow operating it"));
        }
        let slot =
            self.data.faults.iter().find(|f| f.slot.tag == tag).ok_or_else(|| format!("{tag}: no field fault slot in the PLC to operate it by"))?;
        let valve = slot.kind == "valve";
        let on = slot.cmd.iter().any(|k| plc(k).is_some_and(|v| v >= 0.5));
        if self.proc.by_hand.remove(tag) {
            self.proc.faults.remove(tag);
            return Ok((format!("{tag}: given back to the PLC"), None));
        }
        let (kind, what) = match (valve, on) {
            (true, true) => (FaultKind::StuckClosed, "shut by hand while the PLC has it open"),
            (true, false) => (FaultKind::StuckOpen, "opened by hand while the PLC has it shut"),
            (false, true) => (FaultKind::Trip, "stopped by hand while the PLC runs it"),
            (false, false) => (FaultKind::Trip, "locked off by hand (the PLC has it stopped)"),
        };
        self.proc.faults.insert(tag.to_string(), kind);
        self.proc.by_hand.insert(tag.to_string());
        Ok((format!("{tag}: {what}"), Some(kind)))
    }

    /// How a fault reads on a panel: equipment operated by hand says so, else the fault's own words.
    pub fn fault_words(&self, tag: &str, f: FaultKind) -> &'static str {
        if !self.proc.by_hand.contains(tag) {
            return f.text();
        }
        match f {
            FaultKind::StuckClosed => "shut by hand",
            FaultKind::StuckOpen => "opened by hand",
            FaultKind::Trip => "stopped by hand",
            _ => f.text(),
        }
    }

    /// The tags a fault of this kind may be set on.
    fn fault_target_known(&self, item: &str, f: FaultKind) -> bool {
        let d = &self.data;
        let is_motor =
            d.faults.iter().any(|x| x.slot.tag == item && x.kind != "valve") || d.process.pumps.iter().any(|p| p.tag == item || p.id == item);
        let is_valve = d.faults.iter().any(|x| x.slot.tag == item && x.kind == "valve")
            || d.lines.iter().flat_map(|l| l.valves.iter()).any(|k| k.tag == item)
            || d.process.ro.iter().flat_map(|r| r.valves.iter()).any(|k| k.tag == item)
            || d.process.di.iter().flat_map(|r| r.valves.iter()).any(|k| k.tag == item)
            || d.process.filters.iter().flat_map(|r| r.valves.iter()).any(|k| k.tag == item);
        let is_heater = d.process.heaters.iter().flat_map(|h| h.keys.iter()).any(|k| k.tag == item);
        let is_sensor = d.analog.iter().any(|a| a.slot.tag == item);
        let is_vessel = self.proc.props.contains_key(item) && self.vessel(item).is_some();
        match f {
            FaultKind::Trip => is_motor,
            FaultKind::StuckOpen | FaultKind::StuckClosed => is_valve || is_heater,
            FaultKind::HeaterOn => is_heater,
            FaultKind::SensorLow | FaultKind::SensorHigh | FaultKind::SensorFrozen => is_sensor,
            FaultKind::Leak => is_vessel,
        }
    }

    /// Start a scenario: its steps run at their times from now (plant time).
    pub fn play(&mut self, sc: &Scenario) {
        let now = self.proc.clock_s;
        for s in &sc.steps {
            self.proc.pending.push((now + s.at_s.max(0.0), s.clone()));
        }
        self.proc.pending.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    /// The process this step (after the liquid moved): due actions, heat, dosing, drift, leaks, pumps and units, then what the PLCs and
    /// the tags get.
    pub(super) fn step_process(&mut self, dt: f64, plc: &dyn Fn(&PlcKey) -> Option<f64>, out: &mut SiteOut) {
        self.proc.clock_s += dt;
        let now = self.proc.clock_s;
        let due: Vec<Action> = self.proc.pending.iter().filter(|(t, _)| *t <= now).map(|(_, a)| a.clone()).collect();
        self.proc.pending.retain(|(t, _)| *t > now);
        for a in due {
            let note = match self.apply(&a) {
                Ok(s) => s,
                Err(e) => format!("scenario: {e}"),
            };
            out.events.push(note);
        }
        let d = self.data.process.clone();
        let water = if d.water_kj_per_lk > 0.0 { d.water_kj_per_lk } else { 4.186 };
        let boil = if d.boil_c > 0.0 { d.boil_c } else { 100.0 };
        // ---- heat: heaters and coolers against the loss to the room
        let mut kw: BTreeMap<String, f64> = BTreeMap::new();
        for (rows, sign) in [(&d.heaters, 1.0), (&d.coolers, -1.0)] {
            for h in rows {
                let lit = h.keys.iter().any(|k| match self.fault_of(&k.tag) {
                    Some(FaultKind::HeaterOn) | Some(FaultKind::StuckOpen) => true,
                    Some(FaultKind::StuckClosed) | Some(FaultKind::Trip) => false,
                    _ => plc(k).unwrap_or(0.0) >= 0.5,
                });
                if lit {
                    *kw.entry(h.vessel.clone()).or_default() += sign * h.kw;
                }
            }
        }
        let extra: BTreeMap<String, ExtraVessel> = d.extra.iter().map(|x| (x.tag.clone(), x.clone())).collect();
        let tags: Vec<String> = self.proc.props.keys().cloned().collect();
        for tag in tags {
            let rule = self.vessel_rule(&tag);
            let (cap_kj, litres) = match (self.vessel(&tag), extra.get(&tag)) {
                (Some(i), _) => {
                    let cap = self.data.vessels[i].capacity_l;
                    let l = self.litres[i].max(cap * MIN_LIQUID_SHARE).max(1.0);
                    (l * water, l)
                }
                (None, Some(x)) => match (x.heat_cap_kj_per_k, x.volume_l) {
                    (Some(c), _) if c > 0.0 => (c, x.volume_l.unwrap_or(0.0).max(1.0)),
                    (_, Some(v)) if v > 0.0 => (v * water, v),
                    _ => (water * 100.0, 100.0),
                },
                _ => (water * 100.0, 100.0),
            };
            let loss = extra.get(&tag).and_then(|x| x.loss_kw_per_c).or(rule.loss_kw_per_c).unwrap_or(0.0).max(0.0);
            let buffer = rule.buffer_mol_per_l_ph.unwrap_or(0.002).max(1e-6);
            let drift = self.proc.drift_ph_per_min.get(&tag).copied().unwrap_or(0.0);
            let q = kw.get(&tag).copied().unwrap_or(0.0);
            let mut dose_mol = 0.0;
            let mut dose_l = 0.0;
            for r in d.dosing.iter().filter(|r| r.vessel == tag) {
                if r.keys.iter().any(|k| self.pump_running(k, plc)) {
                    dose_mol += r.sign * r.lps * r.mol_per_l * dt;
                    dose_l += r.lps * dt;
                }
            }
            let ambient = d.ambient_c;
            if let Some(p) = self.proc.props.get_mut(&tag) {
                let net = q - loss * (p.temp_c - ambient);
                p.temp_c = (p.temp_c + net * dt / cap_kj.max(1.0)).clamp(ambient.min(0.0), boil);
                p.ph = (p.ph + dose_mol / (buffer * litres) + drift * dt / 60.0).clamp(0.0, 14.0);
            }
            if dose_l > 0.0
                && let Some(i) = self.vessel(&tag)
            {
                let room = (self.data.vessels[i].capacity_l - self.litres[i]).max(0.0);
                self.litres[i] += dose_l.min(room);
            }
        }
        // ---- leaks: the liquid is lost to the bund, the leak detector is made
        let leak_lpm = d.leak.lpm.max(0.0);
        for (i, v) in self.data.vessels.clone().iter().enumerate() {
            let leaking = self.fault_of(&v.tag) == Some(FaultKind::Leak);
            if leaking {
                self.litres[i] = (self.litres[i] - leak_lpm * dt / 60.0).max(0.0);
            }
            if let Some(s) = d.leak.detectors.get(&v.tag) {
                out.bits.push((s.plc.clone(), s.index, leaking));
            }
        }
        // ---- pumps: speed follows the VFD reference (ramped), stops on a trip
        let mut vals: BTreeMap<(String, String), f64> = BTreeMap::new();
        for p in &d.pumps {
            let running = !p.run.is_empty() && p.run.iter().any(|k| self.pump_running(k, plc)) && self.fault_of(&p.tag) != Some(FaultKind::Trip);
            let want = if running {
                match &p.speed {
                    Some(k) => plc(k).filter(|v| v.is_finite() && *v > 0.0).map(|v| v.clamp(0.0, 100.0)).unwrap_or(100.0),
                    None => 100.0,
                }
            } else {
                0.0
            };
            let now = self.proc.speed_pct.get(&p.id).copied().unwrap_or(0.0);
            let ramp = if p.ramp_pct_s > 0.0 { p.ramp_pct_s * dt } else { 100.0 };
            let tripped = self.fault_of(&p.tag) == Some(FaultKind::Trip);
            let next = if tripped {
                0.0
            } else if want > now {
                (now + ramp).min(want)
            } else {
                (now - ramp).max(want)
            };
            self.proc.speed_pct.insert(p.id.clone(), next);
            let f = next / 100.0;
            vals.insert((p.id.clone(), "speed".into()), next);
            vals.insert((p.id.clone(), "flow".into()), p.flow_lpm * f);
            vals.insert((p.id.clone(), "pressure".into()), if next > TURNING_PCT { p.static_bar + p.head_bar * f * f } else { p.static_bar });
        }
        let all_open = |s: &Site, keys: &[PlcKey]| !keys.is_empty() && keys.iter().all(|k| s.valve_open(k, plc));
        // ---- RO: permeate quality and flow follow fouling; the feed pressure rises with it
        for r in &d.ro {
            let speed = self.proc.speed_pct.get(&r.pump).copied().unwrap_or(0.0);
            let running = speed > TURNING_PCT && (r.valves.is_empty() || all_open(self, &r.valves));
            let fouling = self.proc.ro_fouling.get(&r.id).copied().unwrap_or(0.0);
            let f = speed / 100.0;
            let feed = self.props_of(&r.feed).cond_us;
            let rej = (r.rejection_pct / 100.0 * (1.0 - r.rejection_loss_per_fouling_pct * fouling)).clamp(0.0, 1.0);
            vals.insert((r.id.clone(), "permeateCond".into()), feed * (1.0 - rej));
            vals.insert(
                (r.id.clone(), "permeateFlow".into()),
                if running { (r.permeate_lpm * f * (1.0 - r.flow_loss_per_fouling_pct * fouling)).max(0.0) } else { 0.0 },
            );
            let stat = vals.get(&(r.pump.clone(), "pressure".into())).copied().unwrap_or(0.0);
            vals.insert(
                (r.id.clone(), "feedPressure".into()),
                if running { (r.feed_bar_clean + r.bar_per_fouling_pct * fouling) * f * f } else { stat.min(r.feed_bar_clean) },
            );
            vals.insert((r.id.clone(), "fouling".into()), fouling);
        }
        // ---- DI: the resin is used by what flows; past its break point the outlet conductivity rises towards the inlet's
        for x in &d.di {
            let flowing = all_open(self, &x.valves);
            let treated = if flowing { x.flow_lpm * dt / 60.0 } else { 0.0 };
            let resin = self.proc.di_resin.entry(x.id.clone()).or_insert(x.resin_pct);
            if x.capacity_l > 0.0 {
                *resin = (*resin - treated / x.capacity_l * 100.0).max(0.0);
            }
            let r = *resin;
            let k = if x.break_pct > 0.0 && r < x.break_pct { ((x.break_pct - r) / x.break_pct).powi(2) } else { 0.0 };
            vals.insert((x.id.clone(), "outletCond".into()), x.outlet_good_us + (x.inlet_cond_us - x.outlet_good_us).max(0.0) * k);
            vals.insert((x.id.clone(), "resinPct".into()), r);
            vals.insert((x.id.clone(), "flow".into()), if flowing { x.flow_lpm } else { 0.0 });
        }
        // ---- filters: fouling grows with what passes, a backwash cleans; dP grows with fouling and the square of the flow
        for x in &d.filters {
            let washing = x.backwash.as_ref().is_some_and(|k| self.valve_open(k, plc));
            let flowing = !washing && all_open(self, &x.valves);
            let flow = if flowing { x.flow_lpm } else { 0.0 };
            let fo = self.proc.filter_fouling.entry(x.id.clone()).or_insert(x.fouling_pct);
            if washing {
                *fo = (*fo - x.backwash_pct_per_s * dt).max(0.0);
            } else {
                *fo = (*fo + x.fouling_pct_per_m3 * flow * dt / 60.0 / 1000.0).min(100.0);
            }
            let rel = if x.flow_lpm > 0.0 { flow / x.flow_lpm } else { 0.0 };
            vals.insert((x.id.clone(), "dp".into()), (x.dp_clean_bar + x.dp_per_fouling_pct * *fo) * rel * rel);
            vals.insert((x.id.clone(), "flow".into()), flow);
            vals.insert((x.id.clone(), "fouling".into()), *fo);
        }
        // ---- vessels: their properties, level, and what leaves them
        for (tag, p) in &self.proc.props {
            vals.insert((tag.clone(), "temp".into()), p.temp_c);
            vals.insert((tag.clone(), "ph".into()), p.ph);
            vals.insert((tag.clone(), "cond".into()), p.cond_us);
        }
        for (i, v) in self.data.vessels.iter().enumerate() {
            vals.insert((v.tag.clone(), "level".into()), super::pct_of(self.litres[i], v.capacity_l));
        }
        for l in &self.data.lines {
            let f = out.flows.iter().find(|(id, _)| *id == l.id).map(|(_, f)| *f).unwrap_or(0.0);
            if l.from != EFFLUENT {
                *vals.entry((l.from.clone(), "outflow".into())).or_default() += f;
            }
        }
        // ---- what the PLCs get: the analogue rows the twin feeds (a failed or frozen transmitter as the field gives it), the fault slots
        let analog = self.data.analog.clone();
        if self.proc.last_analog.len() != analog.len() {
            self.proc.last_analog = vec![None; analog.len()];
        }
        for (i, a) in analog.iter().enumerate() {
            let Some(model) = vals.get(&(a.of.clone(), a.quantity.clone())).copied() else { continue };
            let scale = if a.scale.is_finite() && a.scale != 0.0 { a.scale } else { 1.0 };
            let eng = match self.fault_of(&a.slot.tag) {
                Some(FaultKind::SensorLow) => -SENSOR_FAIL,
                Some(FaultKind::SensorHigh) => SENSOR_FAIL,
                Some(FaultKind::SensorFrozen) => match self.proc.last_analog[i] {
                    Some(v) => v,
                    None => model * scale,
                },
                _ => model * scale,
            };
            self.proc.last_analog[i] = Some(eng);
            out.analog.push((a.slot.plc.clone(), a.slot.index, eng));
        }
        for f in &self.data.faults {
            let code = self.fault_of(&f.slot.tag).map(FaultKind::slot_code).unwrap_or(0);
            out.faults.push((f.slot.plc.clone(), f.slot.index, code));
        }
        self.proc.values = vals;
    }

    /// The value of an item's quantity this step (`level`, `temp`, `ph`, `cond`, `speed`, `flow`, `pressure`, `dp`, `fouling`, `resinPct` ...).
    pub fn value(&self, item: &str, quantity: &str) -> Option<f64> {
        self.proc.values.get(&(item.to_string(), quantity.to_string())).copied()
    }

    /// Every item that has something to show (vessels, process-only vessels and units), in a fixed order.
    pub fn items(&self) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        let mut push = |s: &str| {
            if !s.is_empty() && !seen.iter().any(|x| x == s) {
                seen.push(s.to_string());
            }
        };
        self.data.vessels.iter().for_each(|v| push(&v.tag));
        self.data.process.extra.iter().for_each(|x| push(&x.tag));
        self.data.process.pumps.iter().for_each(|p| push(&p.id));
        self.data.process.ro.iter().for_each(|x| push(&x.id));
        self.data.process.di.iter().for_each(|x| push(&x.id));
        self.data.process.filters.iter().for_each(|x| push(&x.id));
        seen
    }

    /// The equipment tags of an item that faults are set on: its own tag, its heaters, its pump's motor row, its valves, its transmitters.
    pub fn equipment_of(&self, item: &str) -> Vec<(String, Vec<FaultKind>)> {
        let d = &self.data;
        let mut out: Vec<(String, Vec<FaultKind>)> = Vec::new();
        let mut add = |t: &str, k: Vec<FaultKind>| {
            if !out.iter().any(|(x, _)| x == t) {
                out.push((t.to_string(), k));
            }
        };
        if self.vessel(item).is_some() {
            add(item, vec![FaultKind::Leak]);
        }
        for h in d.process.heaters.iter().filter(|h| h.vessel == item) {
            h.keys.iter().for_each(|k| add(&k.tag, vec![FaultKind::HeaterOn, FaultKind::StuckClosed]));
        }
        for p in d.process.pumps.iter().filter(|p| p.id == item) {
            add(&p.tag, vec![FaultKind::Trip]);
        }
        let valves: Vec<&PlcKey> = d
            .process
            .ro
            .iter()
            .filter(|x| x.id == item)
            .flat_map(|x| x.valves.iter())
            .chain(d.process.di.iter().filter(|x| x.id == item).flat_map(|x| x.valves.iter()))
            .chain(d.process.filters.iter().filter(|x| x.id == item).flat_map(|x| x.valves.iter()))
            .chain(d.lines.iter().filter(|l| l.to == item || l.from == item).flat_map(|l| l.valves.iter()))
            .collect();
        for k in valves {
            add(&k.tag, vec![FaultKind::StuckOpen, FaultKind::StuckClosed]);
        }
        for l in d.lines.iter().filter(|l| l.from == item) {
            l.pumps.iter().for_each(|k| add(&k.tag, vec![FaultKind::Trip]));
        }
        for a in d.analog.iter().filter(|a| a.of == item) {
            add(&a.slot.tag, vec![FaultKind::SensorLow, FaultKind::SensorHigh, FaultKind::SensorFrozen]);
        }
        out
    }

    /// The live tag of every item that has a value to show. Each value is a panel row with its unit, its place in its range and its
    /// limits, and a state from the PLC rows' limits and faults (alarm: past LL/HH, a failed sensor or a fault; warning: past L/H; else
    /// ok). The chip shows the item and its most important row: a fault, else the worst value past a limit, else the first quantity of
    /// `tags.primary`.
    pub fn tags(&self) -> Vec<Tag> {
        let t = &self.data.tags;
        let dec = |q: &str| t.decimals.get(q).copied().unwrap_or(1).min(4);
        let off = [0, 1, 2].map(|k| t.offset_mm.get(k).copied().unwrap_or(0.0));
        let primary: Vec<String> = if t.primary.is_empty() { PRIMARY_DEFAULT.iter().map(|q| q.to_string()).collect() } else { t.primary.clone() };
        let rank = |q: &str| primary.iter().position(|p| p == q).unwrap_or(primary.len());
        let mut placed: BTreeMap<usize, usize> = BTreeMap::new();
        let mut out = Vec::new();
        // a PLC analogue row the twin feeds, as a panel row: its value, unit, limits and how far through its range it is
        let analog_row = |a: &AnalogData| -> Option<TagRow> {
            let m = self.value(&a.of, &a.quantity)?;
            let scale = if a.scale.is_finite() && a.scale != 0.0 { a.scale } else { 1.0 };
            let v = m * scale;
            let f = self.fault_of(&a.slot.tag);
            let unit = unit_of(&a.quantity, &a.units);
            let q = quantity_group(&a.quantity);
            let label = format!("{} {}", a.slot.tag, quantity_word(&a.quantity));
            let lim = |k: &str| a.limits.get(k).copied().filter(|x| x.is_finite());
            let note = ["LL", "L", "H", "HH"].iter().filter_map(|k| lim(k).map(|x| format!("{k} {}", fmt(x, dec(q))))).collect::<Vec<_>>().join("  ");
            let percent = match a.eng.as_slice() {
                [lo, hi, ..] if lo.is_finite() && hi.is_finite() && hi != lo => Some(((v - lo) / (hi - lo) * 100.0).clamp(0.0, 100.0)),
                _ => None,
            };
            let mut row =
                TagRow { label, number: Some(v), decimals: dec(q), unit: unit.into(), percent, note, quantity: q.into(), ..Default::default() };
            match f {
                Some(FaultKind::SensorLow) | Some(FaultKind::SensorHigh) => {
                    row.value = f.map(FaultKind::text).unwrap_or_default().to_string();
                    row.number = None;
                    row.percent = None;
                    row.state = TagState::Alarm;
                    row.quantity = "fault".into();
                }
                _ => {
                    let frozen = if f == Some(FaultKind::SensorFrozen) { " (frozen)" } else { "" };
                    row.value = format!("{}{}{}", fmt(v, dec(q)), unit, frozen);
                    row.state = if f.is_some() || lim("HH").is_some_and(|x| v >= x) || lim("LL").is_some_and(|x| v <= x) {
                        TagState::Alarm
                    } else if lim("H").is_some_and(|x| v >= x) || lim("L").is_some_and(|x| v <= x) {
                        TagState::Warning
                    } else {
                        TagState::Ok
                    };
                }
            }
            Some(row)
        };
        // the model's settings (when the data has them): an item the model lists shows a tag only with `display`, and that signal on its chip
        let modelled = !t.model.is_empty();
        let shown = |q: &str, part: Option<&ModelPart>| part.is_some_and(|p| p.display.iter().any(|d| display_quantity(d) == q));
        for item in self.items() {
            let part = if modelled { self.model_part(&item) } else { None };
            if part.is_some_and(|p| p.display.is_empty()) {
                continue;
            }
            let mut rows: Vec<TagRow> = Vec::new();
            let pct_row = |label: &str, q: &str, v: f64| TagRow {
                label: label.to_string(),
                value: format!("{} %", fmt(v, dec("pct"))),
                number: Some(v),
                decimals: dec("pct"),
                unit: " %".into(),
                state: TagState::Ok,
                percent: Some(v.clamp(0.0, 100.0)),
                note: String::new(),
                quantity: q.into(),
            };
            if let Some(l) = self.value(&item, "level") {
                rows.push(pct_row("level", "level", l));
            }
            let analog: Vec<&AnalogData> = self.data.analog.iter().filter(|a| a.of == item).collect();
            rows.extend(analog.iter().filter_map(|a| analog_row(a)));
            if let Some(s) = self.value(&item, "speed")
                && analog.iter().all(|a| a.quantity != "speed")
            {
                rows.push(pct_row("speed", "speed", s));
            }
            if let Some(r) = self.value(&item, "resinPct")
                && analog.iter().all(|a| a.quantity != "resinPct")
            {
                let mut row = pct_row("resin left", "resin", r);
                // past its break-through point (data: `breakPct`) the resin is spent and the outlet conductivity climbs
                if let Some(x) = self.data.process.di.iter().find(|x| x.id == item)
                    && x.break_pct > 0.0
                    && r < x.break_pct
                {
                    row.state = TagState::Warning;
                    row.note = format!("break-through below {} %", fmt(x.break_pct, dec("pct")));
                }
                rows.push(row);
            }
            if let Some(r) = self.value(&item, "fouling") {
                rows.push(pct_row("fouled", "fouling", r));
            }
            for (tag, _) in self.equipment_of(&item) {
                if let Some(f) = self.fault_of(&tag)
                    && !rows.iter().any(|r| r.label.starts_with(&tag) && r.quantity == "fault")
                {
                    rows.push(TagRow {
                        value: self.fault_words(&tag, f).into(),
                        label: tag,
                        state: TagState::Alarm,
                        quantity: "fault".into(),
                        ..Default::default()
                    });
                }
            }
            if rows.is_empty() {
                continue;
            }
            let state = rows.iter().map(|r| r.state).max().unwrap_or_default();
            // the chip's row: the worst state first, a fault before a value, then the data's order of quantities
            let chip = rows
                .iter()
                .min_by_key(|r| (std::cmp::Reverse(r.state), r.quantity != "fault", !shown(&r.quantity, part), rank(&r.quantity)))
                .map(|r| r.value.clone())
                .unwrap_or_default();
            let text = format!("{item}  {chip}");
            let title = t
                .titles
                .get(&item)
                .cloned()
                .or_else(|| self.role_of(&item).and_then(|r| t.roles.get(r)).map(|w| format!("{item} · {w}")))
                .unwrap_or_else(|| item.clone());
            let (body, point) = match part {
                Some(p) if p.at.len() >= 3 => (Some(p.name.clone()), [p.at[0], p.at[1], p.at[2]]),
                _ => (t.body.first().map(|b| b.replace("{tag}", &item)), self.place_of(&item, &mut placed)),
            };
            out.push(Tag { id: item.clone(), body, point, offset: off, text, state, title, rows });
        }
        // a transmitter the model shows (its own body, with `display`): a tag of its own with its one value
        // equipment operated by hand in the model: a short amber tag on it while it is held, whatever its display (the click shows where it took)
        let held: Vec<(&ModelPart, FaultKind)> = self
            .proc
            .by_hand
            .iter()
            .filter_map(|tag| Some((self.model_part(tag)?, self.fault_of(tag)?)))
            .filter(|(p, _)| p.at.len() >= 3 && !out.iter().any(|x| x.id == p.tag))
            .collect();
        for (p, f) in held {
            let what = self.fault_words(&p.tag, f);
            let row = TagRow {
                label: p.tag.clone(),
                value: what.into(),
                state: TagState::Warning,
                quantity: "fault".into(),
                note: "operated in the model, against the PLC: click it again to give it back".into(),
                ..Default::default()
            };
            out.push(Tag {
                id: p.tag.clone(),
                body: Some(p.name.clone()),
                point: [p.at[0], p.at[1], p.at[2]],
                offset: off,
                text: format!("{}  {what}", p.tag),
                state: TagState::Warning,
                title: if p.title.is_empty() { p.name.clone() } else { p.title.clone() },
                rows: vec![row],
            });
        }
        let own: Vec<&ModelPart> =
            t.model.iter().filter(|p| !p.display.is_empty() && !out.iter().any(|x| x.id == p.tag) && p.at.len() >= 3).collect();
        for p in own {
            let Some(row) = self.data.analog.iter().find(|a| a.slot.tag == p.tag).and_then(|a| analog_row(a)) else { continue };
            let text = format!("{}  {}", p.tag, row.value);
            out.push(Tag {
                id: p.tag.clone(),
                body: Some(p.name.clone()),
                point: [p.at[0], p.at[1], p.at[2]],
                offset: off,
                text,
                state: row.state,
                title: if p.title.is_empty() { p.name.clone() } else { p.title.clone() },
                rows: vec![row],
            });
        }
        out
    }

    /// What an item is, as a key of `tags.roles`: a vessel's kind, or the process section it is in.
    fn role_of(&self, item: &str) -> Option<&str> {
        let d = &self.data;
        if let Some(v) = d.vessels.iter().find(|v| v.tag == item) {
            return Some(v.kind.as_str());
        }
        let p = &d.process;
        [
            ("process", p.extra.iter().any(|x| x.tag == item)),
            ("pump", p.pumps.iter().any(|x| x.id == item)),
            ("ro", p.ro.iter().any(|x| x.id == item)),
            ("di", p.di.iter().any(|x| x.id == item)),
            ("filter", p.filters.iter().any(|x| x.id == item)),
        ]
        .into_iter()
        .find(|(_, is)| *is)
        .map(|(r, _)| r)
    }

    /// Where an item's tag hangs when the model has no body for it: its own place in the data, a line tank's place, else the next place
    /// of the first `places` row whose pattern fits it.
    fn place_of(&self, item: &str, placed: &mut BTreeMap<usize, usize>) -> [f64; 3] {
        let t = &self.data.tags;
        let p3 = |v: &[f64]| [0, 1, 2].map(|k| v.get(k).copied().unwrap_or(0.0));
        if let Some(a) = t.at.get(item) {
            return p3(a);
        }
        if let Some(v) = self.data.vessels.iter().find(|v| v.tag == item)
            && v.at.len() >= 2
        {
            let mut p = p3(&v.at);
            p[2] += v.height_mm;
            return p;
        }
        for (r, row) in t.places.iter().enumerate() {
            if pattern_fits(&row.matches, item) {
                let n = placed.entry(r).or_default();
                let s = p3(&row.start);
                let st = p3(&row.step);
                let k = *n as f64;
                *n += 1;
                return [s[0] + st[0] * k, s[1] + st[1] * k, s[2] + st[2] * k];
            }
        }
        [0.0; 3]
    }
}

/// The quantity a model part's display signal is (the library's signal names: temperature, conductivity, dp ...).
fn display_quantity(signal: &str) -> &'static str {
    match signal {
        "temperature" => "temp",
        "conductivity" => "cond",
        "dp" => "pressure",
        "level" => "level",
        "resin" => "resin",
        "fouling" => "fouling",
        other => quantity_group(other),
    }
}

/// The words for a measured quantity on a panel row.
fn quantity_word(q: &str) -> &str {
    match q {
        "temp" => "temperature",
        "ph" => "pH",
        "cond" => "conductivity",
        "permeateCond" => "permeate conductivity",
        "outletCond" => "outlet conductivity",
        "flow" => "flow",
        "outflow" => "outflow",
        "permeateFlow" => "permeate flow",
        "pressure" => "pressure",
        "feedPressure" => "feed pressure",
        "dp" => "differential pressure",
        "speed" => "speed",
        other => other,
    }
}

fn quantity_group(q: &str) -> &'static str {
    match q {
        "temp" => "temp",
        "ph" => "ph",
        "cond" | "permeateCond" | "outletCond" => "cond",
        "flow" | "outflow" | "permeateFlow" => "flow",
        "pressure" | "feedPressure" | "dp" => "pressure",
        "speed" => "speed",
        _ => "pct",
    }
}

/// The unit a value is shown in (the model's own; a row in mS/cm shows mS/cm).
fn unit_of(q: &str, units: &str) -> &'static str {
    match q {
        "temp" => " °C",
        "ph" => " pH",
        "cond" | "permeateCond" | "outletCond" if units.trim() == "mS/cm" => " mS/cm",
        "cond" | "permeateCond" | "outletCond" => " µS/cm",
        "flow" | "outflow" | "permeateFlow" => " L/min",
        "pressure" | "feedPressure" => " bar",
        "dp" => " bar dP",
        "speed" => " %",
        _ => "",
    }
}

fn fmt(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return "--".into();
    }
    format!("{v:.decimals$}")
}
