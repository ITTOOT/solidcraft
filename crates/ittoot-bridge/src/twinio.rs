//! The twin as the PLANT of a PLC through its PHYSICAL I/O only (rule IO-01).
//!
//! A project built the v2.0 way gives the twin one contract, `twin_io.json` (made by the PLC generator): per PLC every I/O point with its
//! address, type and scaling, and per modelled input a field row (the PlantModel kinds: follow an output, heat, fill ...) on ADDRESSES.
//! The twin reads the PLC's OUTPUTS (%Q) and writes its INPUTS (%I) by address, exactly as the wiring of the real plant would; it never
//! writes a data block, so the PLC (in PRODUCTION) cannot tell the twin from the real plant.
//!
//! The I/O itself goes through an [`IoPort`]: on the PC that is `SimIo.exe <instance> serve` (the PLCSIM Advanced runtime API, one command
//! a line). A twin's own physics replaces a field row by holding its input ([`IoField::hold`]); every other row keeps the contract's
//! behaviour. The older route (a twin writing a plant block over OPC UA) stays for older projects and is not here.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// A JSON `null` reads as the type's default (the generator writes `null` for a point with no member, a row with no second output ...).
fn nullable<'de, D: serde::Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// The whole contract: one entry per PLC (`PL`, `TF` ...).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Contract {
    pub version: String,
    pub rule: String,
    pub plcs: BTreeMap<String, PlcIo>,
}

/// One PLC's physical I/O and the field rows that answer its outputs.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlcIo {
    #[serde(deserialize_with = "nullable")]
    pub plc_name: String,
    #[serde(deserialize_with = "nullable")]
    pub title: String,
    #[serde(deserialize_with = "nullable")]
    pub in_bytes: u32,
    #[serde(deserialize_with = "nullable")]
    pub out_bytes: u32,
    pub points: Vec<Point>,
    pub field: Vec<FieldRow>,
    /// What the field rows do not model yet (said once at the start).
    #[serde(deserialize_with = "nullable")]
    pub not_covered: Vec<String>,
}

/// One physical point: `DI`/`DO` bits, `AI`/`AO` scaled words, `WI`/`WO` raw words, `RI`/`RO` reals (S7 byte order: big-endian).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Point {
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(rename = "type")]
    #[serde(deserialize_with = "nullable")]
    pub kind: String,
    #[serde(deserialize_with = "nullable")]
    pub dir: String,
    #[serde(deserialize_with = "nullable")]
    pub address: String,
    #[serde(deserialize_with = "nullable")]
    pub byte: u32,
    #[serde(deserialize_with = "nullable")]
    pub bit: u8,
    #[serde(deserialize_with = "nullable")]
    pub eng: Vec<f64>,
    #[serde(deserialize_with = "nullable")]
    pub raw: Vec<f64>,
    #[serde(deserialize_with = "nullable")]
    pub member: String,
    #[serde(deserialize_with = "nullable")]
    pub comment: String,
}

/// How a modelled input behaves (the PlantModel kinds), on addresses.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FieldRow {
    #[serde(deserialize_with = "nullable")]
    pub input: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub kind: i32,
    pub out: Option<String>,
    pub out2: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub invert: bool,
    #[serde(deserialize_with = "nullable")]
    pub delay_ms: f64,
    #[serde(deserialize_with = "nullable")]
    pub value: f64,
    #[serde(deserialize_with = "nullable")]
    pub gain: f64,
    #[serde(deserialize_with = "nullable")]
    pub limit_low: f64,
    #[serde(deserialize_with = "nullable")]
    pub limit_high: f64,
    #[serde(deserialize_with = "nullable")]
    pub raw_low: f64,
    #[serde(deserialize_with = "nullable")]
    pub raw_high: f64,
}

/// The PlantModel kinds (the same numbers as `blocks/PlantModel.scl` and `twin/field_bridge.mjs`).
pub mod kind {
    pub const CONST: i32 = 1;
    pub const FOLLOW: i32 = 2;
    pub const FOLLOW_2: i32 = 3;
    pub const ANALOG_FOLLOW: i32 = 4;
    pub const HEAT: i32 = 5;
    pub const LEVEL: i32 = 6;
    pub const ANALOG_CONST: i32 = 7;
    pub const FOLLOW_ANY: i32 = 8;
    pub const FOLLOW_LATCH: i32 = 9;
}

impl Contract {
    pub fn from_json(text: &str) -> Result<Contract, String> {
        serde_json::from_str(text).map_err(|e| format!("twin_io.json: {e}"))
    }

    pub fn read(path: &Path) -> Result<Contract, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Contract::from_json(&text)
    }
}

/// An output as read from the image: on/off, and its value (engineering units for `AO`, raw for `WO`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutValue {
    pub bit: bool,
    pub val: f64,
}

fn scale(from: &[f64], to: &[f64], x: f64) -> f64 {
    match (from, to) {
        ([f0, f1], [t0, t1]) if (f1 - f0).abs() > f64::EPSILON => t0 + (x - f0) * (t1 - t0) / (f1 - f0),
        (_, [t0, _]) => *t0,
        _ => x,
    }
}

fn bytes<const N: usize>(img: &[u8], at: u32) -> Option<[u8; N]> {
    let at = usize::try_from(at).ok()?;
    img.get(at..at.checked_add(N)?)?.try_into().ok()
}

/// A point's value in an output image (`None`: the point is outside the image).
pub fn out_value(p: &Point, img: &[u8]) -> Option<OutValue> {
    match p.kind.as_str() {
        "DO" | "DI" => {
            let b = *img.get(usize::try_from(p.byte).ok()?)?;
            let on = (b >> (p.bit & 7)) & 1 == 1;
            Some(OutValue { bit: on, val: if on { 1.0 } else { 0.0 } })
        }
        "AO" | "AI" | "WO" | "WI" => {
            let raw = f64::from(i16::from_be_bytes(bytes::<2>(img, p.byte)?));
            let val = if p.kind.starts_with('A') { scale(&p.raw, &p.eng, raw) } else { raw };
            Some(OutValue { bit: val > 0.0, val })
        }
        "RO" | "RI" => {
            let val = f64::from(f32::from_be_bytes(bytes::<4>(img, p.byte)?));
            Some(OutValue { bit: val > 0.0, val })
        }
        _ => {
            let val = f64::from(u32::from_be_bytes(bytes::<4>(img, p.byte)?));
            Some(OutValue { bit: val > 0.0, val })
        }
    }
}

/// One input to write: the port command, and the value it puts on the wire (to know whether it changed).
#[derive(Clone, Debug, PartialEq)]
pub struct InputWrite {
    pub address: String,
    pub name: String,
    pub command: String,
    pub wire: f64,
}

#[derive(Clone, Debug, Default)]
struct RowState {
    acc_ms: f64,
    state: f64,
    last_out: bool,
    written: Option<f64>,
    /// Held by the twin's own physics (or by hand): this value is written, the row's kind is not run.
    held: Option<f64>,
}

/// One PLC's field: the contract's points and rows, and the state of every row.
pub struct IoField {
    pub plc: String,
    pub io: PlcIo,
    by_address: BTreeMap<String, usize>,
    rows: Vec<RowState>,
    /// Inputs set once by hand that no field row owns (written when they change).
    extra: BTreeMap<String, (f64, Option<f64>)>,
    /// The output image of the last step (to report outputs that changed).
    last_out: Vec<u8>,
}

impl IoField {
    pub fn new(contract: &Contract, plc: &str) -> Result<IoField, String> {
        let io = contract
            .plcs
            .get(plc)
            .cloned()
            .ok_or_else(|| format!("no PLC {plc} in twin_io.json (it has: {})", contract.plcs.keys().cloned().collect::<Vec<_>>().join(", ")))?;
        let by_address = io.points.iter().enumerate().map(|(i, p)| (p.address.clone(), i)).collect();
        let rows = io.field.iter().map(|f| RowState { state: f.value, ..RowState::default() }).collect();
        Ok(IoField { plc: plc.to_string(), io, by_address, rows, extra: BTreeMap::new(), last_out: Vec::new() })
    }

    pub fn point(&self, address: &str) -> Option<&Point> {
        self.by_address.get(address).and_then(|i| self.io.points.get(*i))
    }

    /// A point by address, name or member (`"Valves_01".rows[0].hw.qOpen`).
    pub fn find(&self, key: &str) -> Option<&Point> {
        self.point(key).or_else(|| self.io.points.iter().find(|p| p.name == key || p.member == key))
    }

    fn out_of(&self, address: Option<&String>, img: &[u8]) -> Option<OutValue> {
        address.and_then(|a| self.point(a)).and_then(|p| out_value(p, img))
    }

    /// An output's value now (by address, name or member), from the last image read.
    pub fn output(&self, key: &str) -> Option<OutValue> {
        self.find(key).filter(|p| p.dir == "out").and_then(|p| out_value(p, &self.last_out))
    }

    /// Hold an input at a value (the twin's physics or a hand setting) or give it back to its field row (`None`). Key: address, name
    /// or member. An input with no field row is written as set.
    pub fn hold(&mut self, key: &str, value: Option<f64>) -> Result<(), String> {
        let address = self.find(key).filter(|p| p.dir == "in").map(|p| p.address.clone()).ok_or_else(|| format!("no input {key}"))?;
        match self.io.field.iter().position(|f| f.input == address) {
            Some(i) => {
                if let Some(r) = self.rows.get_mut(i) {
                    r.held = value;
                }
            }
            None => match value {
                Some(v) => {
                    let e = self.extra.entry(address).or_insert((v, None));
                    e.0 = v;
                }
                None => {
                    self.extra.remove(&address);
                }
            },
        }
        Ok(())
    }

    /// One field row's input value after `ms` of plant time (`None`: its output is not in the image).
    fn step_row(row: &FieldRow, st: &mut RowState, o1: Option<OutValue>, o2: Option<OutValue>, ms: f64) -> Option<f64> {
        if let Some(h) = st.held {
            return Some(h);
        }
        let s = ms / 1000.0;
        let b2 = o2.is_some_and(|o| o.bit);
        let digital = match row.kind {
            kind::CONST => {
                st.last_out = row.value != 0.0;
                true
            }
            kind::FOLLOW | kind::FOLLOW_2 | kind::FOLLOW_ANY | kind::FOLLOW_LATCH => {
                let b1 = o1?.bit;
                let wanted = match row.kind {
                    kind::FOLLOW => b1,
                    kind::FOLLOW_2 => b1 && !b2,
                    kind::FOLLOW_ANY => b1 || b2,
                    _ => {
                        if b1 && !b2 {
                            st.state = 1.0;
                        } else if b2 && !b1 {
                            st.state = 0.0;
                        }
                        st.state != 0.0
                    }
                };
                if wanted != st.last_out {
                    st.acc_ms += ms;
                    if st.acc_ms >= row.delay_ms {
                        st.last_out = wanted;
                        st.acc_ms = 0.0;
                    }
                } else {
                    st.acc_ms = 0.0;
                }
                true
            }
            kind::ANALOG_FOLLOW => {
                let o1 = o1?;
                let goal = if row.out2.is_none() || b2 { o1.val * row.gain } else { row.value };
                st.state = if row.delay_ms > 0.0 { st.state + (goal - st.state) * (ms / row.delay_ms).min(1.0) } else { goal };
                false
            }
            kind::HEAT => {
                if o1?.bit {
                    st.state += row.gain * s;
                } else if row.delay_ms > 0.0 {
                    st.state += (row.value - st.state) * (ms / row.delay_ms).min(1.0);
                }
                false
            }
            kind::LEVEL => {
                if o1?.bit {
                    st.state += row.gain * s;
                }
                if b2 {
                    st.state -= row.gain * s;
                }
                false
            }
            kind::ANALOG_CONST => {
                st.state = row.value;
                false
            }
            _ => return None,
        };
        if digital {
            return Some(if st.last_out != row.invert { 1.0 } else { 0.0 });
        }
        if row.limit_high > row.limit_low {
            st.state = st.state.clamp(row.limit_low, row.limit_high);
        }
        st.state.is_finite().then_some(st.state)
    }

    /// The port command that puts value `v` on input `p` as the field device would (`None`: not an input type).
    pub fn input_command(p: &Point, row: Option<&FieldRow>, v: f64) -> Option<(String, f64)> {
        if !v.is_finite() {
            return None;
        }
        match p.kind.as_str() {
            "DI" => {
                let b = u8::from(v != 0.0);
                Some((format!("ib {} {} {b}", p.byte, p.bit), f64::from(b)))
            }
            "RI" => Some((format!("id {} {v}", p.byte), v)),
            "AI" | "WI" => {
                let raw = match (p.kind.as_str(), row) {
                    ("AI", _) => scale(&p.eng, &p.raw, v),
                    (_, Some(r)) if r.limit_high > r.limit_low => scale(&[r.limit_low, r.limit_high], &[r.raw_low, r.raw_high], v),
                    _ => v,
                };
                let raw = raw.round().clamp(-32768.0, 32767.0);
                Some((format!("iw {} {raw}", p.byte), raw))
            }
            _ => None,
        }
    }

    /// One step: from the output image `img` and `ms` of plant time, the inputs to write (those that changed, and every one the first
    /// time). Call [`IoField::written`] for each the port took.
    pub fn step(&mut self, img: &[u8], ms: f64) -> Vec<InputWrite> {
        let mut out = Vec::new();
        for i in 0..self.io.field.len() {
            let Some(row) = self.io.field.get(i) else { continue };
            let o1 = self.out_of(row.out.as_ref(), img);
            let o2 = self.out_of(row.out2.as_ref(), img);
            let Some(st) = self.rows.get_mut(i) else { continue };
            let Some(v) = Self::step_row(row, st, o1, o2, ms) else { continue };
            let written = st.written;
            let Some(p) = self.point(&row.input) else { continue };
            let Some((command, wire)) = Self::input_command(p, Some(row), v) else { continue };
            let tol = if p.kind == "RI" { (wire.abs() * 1e-4).max(1e-3) } else { 0.5 };
            if written.is_some_and(|w| (w - wire).abs() < tol) {
                continue;
            }
            out.push(InputWrite { address: row.input.clone(), name: row.name.clone(), command, wire });
        }
        for (address, (v, written)) in &self.extra {
            let Some(p) = self.point(address) else { continue };
            let Some((command, wire)) = Self::input_command(p, None, *v) else { continue };
            if written.is_some_and(|w| (w - wire).abs() < 1e-6) {
                continue;
            }
            out.push(InputWrite { address: address.clone(), name: p.name.clone(), command, wire });
        }
        self.last_out = img.to_vec();
        out
    }

    /// The port took this write: the input is now `wire` on the wire.
    pub fn written(&mut self, w: &InputWrite) {
        if let Some(i) = self.io.field.iter().position(|f| f.input == w.address) {
            if let Some(r) = self.rows.get_mut(i) {
                r.written = Some(w.wire);
            }
        } else if let Some(e) = self.extra.get_mut(&w.address) {
            e.1 = Some(w.wire);
        }
    }

    /// The outputs whose value differs between two images: (address, name, before, now).
    pub fn changed_outputs(&self, before: &[u8], now: &[u8]) -> Vec<(String, String, f64, f64)> {
        self.io
            .points
            .iter()
            .filter(|p| p.dir == "out")
            .filter_map(|p| {
                let a = out_value(p, before).map(|o| o.val);
                let b = out_value(p, now)?.val;
                (a != Some(b)).then(|| (p.address.clone(), p.name.clone(), a.unwrap_or(f64::NAN), b))
            })
            .collect()
    }

    /// The outputs that are on (or non-zero) in an image.
    pub fn outputs_on(&self, img: &[u8]) -> Vec<(String, String, f64)> {
        self.io
            .points
            .iter()
            .filter(|p| p.dir == "out")
            .filter_map(|p| out_value(p, img).filter(|o| o.val != 0.0).map(|o| (p.address.clone(), p.name.clone(), o.val)))
            .collect()
    }
}

/// The PLC's physical I/O, one command a line (the `SimIo.exe serve` protocol).
pub trait IoPort {
    fn ask(&mut self, command: &str) -> Result<String, String>;

    /// The output image (bytes 0..n).
    fn outputs(&mut self, n: u32) -> Result<Vec<u8>, String> {
        let hex = self.ask(&format!("qr 0 {n}"))?;
        unhex(&hex).ok_or_else(|| format!("outputs: {hex}"))
    }
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) || s.starts_with("ERR") {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok())).collect()
}

/// `SimIo.exe <instance> serve`: the PLCSIM Advanced runtime API in its own process (no TIA Openness, no data block).
pub struct SimIoPort {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    pub instance: String,
    pub timeout: Duration,
}

impl SimIoPort {
    /// Start SimIo on a PLCSIM Advanced instance; it answers `ready <instance>` first (that line answers no command).
    pub fn start(exe: &Path, instance: &str) -> Result<SimIoPort, String> {
        let mut child = Command::new(exe)
            .args([instance, "serve"])
            .current_dir(exe.parent().unwrap_or(Path::new(".")))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("{}: {e}", exe.display()))?;
        let stdin = child.stdin.take().ok_or("SimIo: no stdin")?;
        let stdout = child.stdout.take().ok_or("SimIo: no stdout")?;
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for l in BufReader::new(stdout).lines() {
                let Ok(l) = l else { break };
                if tx.send(l.trim().to_string()).is_err() {
                    break;
                }
            }
        });
        let mut port = SimIoPort { child, stdin, lines, instance: instance.to_string(), timeout: Duration::from_secs(10) };
        match port.lines.recv_timeout(Duration::from_secs(60)) {
            Ok(l) if l.starts_with("ready ") => Ok(port),
            Ok(l) => {
                port.stop();
                Err(format!("SimIo {instance}: {l}"))
            }
            Err(e) => {
                port.stop();
                Err(format!("SimIo {instance}: no answer ({e})"))
            }
        }
    }

    pub fn stop(&mut self) {
        let _ = writeln!(self.stdin, "quit");
        let _ = self.stdin.flush();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(3) {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for SimIoPort {
    fn drop(&mut self) {
        self.stop();
    }
}

impl IoPort for SimIoPort {
    fn ask(&mut self, command: &str) -> Result<String, String> {
        writeln!(self.stdin, "{command}").map_err(|e| format!("SimIo: {e}"))?;
        self.stdin.flush().map_err(|e| format!("SimIo: {e}"))?;
        match self.lines.recv_timeout(self.timeout) {
            Ok(l) if l.starts_with("ERR") => Err(l),
            Ok(l) => Ok(l),
            Err(RecvTimeoutError::Timeout) => Err(format!("SimIo: no answer to '{command}' in {:?}", self.timeout)),
            Err(RecvTimeoutError::Disconnected) => Err("SimIo: ended".into()),
        }
    }
}

/// Where `SimIo.exe` is: `Tools/bin_lib/SimIo.exe` in a folder above the contract (the ITTOOT repo), else beside the running program.
pub fn find_simio(contract: &Path) -> Option<PathBuf> {
    let up = contract.ancestors().map(|d| d.join("Tools").join("bin_lib").join("SimIo.exe")).find(|p| p.exists());
    up.or_else(|| std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("SimIo.exe"))).filter(|p| p.exists()))
}

/// How a field run goes.
#[derive(Clone, Debug)]
pub struct RunOptions {
    pub cycle_ms: u64,
    /// 0: until `stop` says so.
    pub seconds: f64,
    /// Field rows (names) whose every write is reported (the others: changes after the first write).
    pub watch: Vec<String>,
    /// Report every output that changes (and the outputs on at the start).
    pub show_outputs: bool,
}

impl Default for RunOptions {
    fn default() -> Self {
        RunOptions { cycle_ms: 100, seconds: 0.0, watch: Vec::new(), show_outputs: true }
    }
}

/// What a run did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunReport {
    pub cycles: u64,
    pub writes: u64,
    pub write_errors: u64,
    pub output_changes: u64,
    pub seconds: f64,
}

/// Run the field against a port, one cycle after the other: read the outputs, step the rows, write the inputs that changed. Every line
/// goes to `say`; `stop` ends it early.
pub fn run(port: &mut dyn IoPort, field: &mut IoField, opts: &RunOptions, say: &mut dyn FnMut(String), stop: &dyn Fn() -> bool) -> RunReport {
    let io = &field.io;
    say(format!(
        "IO-01 field {} ({}) : {} I/O points, {} field rows, outputs 0..{}, every {} ms; the PLC must be in PRODUCTION",
        field.plc,
        io.title,
        io.points.len(),
        io.field.len(),
        io.out_bytes,
        opts.cycle_ms
    ));
    if !io.not_covered.is_empty() {
        say(format!("not covered by the field rows: {}", io.not_covered.join("; ")));
    }
    match port.ask("state") {
        Ok(s) => say(format!("PLC state {s}")),
        Err(e) => say(format!("PLC state: {e}")),
    }
    let mut rep = RunReport::default();
    let t0 = Instant::now();
    let mut last = t0;
    let mut prev: Option<Vec<u8>> = None;
    while (opts.seconds <= 0.0 || t0.elapsed().as_secs_f64() < opts.seconds) && !stop() {
        let start = Instant::now();
        let ms = last.elapsed().as_secs_f64() * 1000.0;
        last = start;
        rep.cycles += 1;
        let at = t0.elapsed().as_secs_f64();
        let img = match port.outputs(field.io.out_bytes) {
            Ok(i) if i.len() >= usize::try_from(field.io.out_bytes).unwrap_or(usize::MAX) => i,
            Ok(i) => {
                say(format!("{at:.1} s  outputs: {} bytes read, {} wanted", i.len(), field.io.out_bytes));
                std::thread::sleep(Duration::from_millis(opts.cycle_ms.max(500)));
                continue;
            }
            Err(e) => {
                say(format!("{at:.1} s  outputs: {e}"));
                std::thread::sleep(Duration::from_millis(opts.cycle_ms.max(500)));
                continue;
            }
        };
        if opts.show_outputs {
            match &prev {
                None => {
                    let on = field.outputs_on(&img);
                    say(format!("{at:.1} s  outputs on at the start: {}", on.len()));
                    for (a, n, v) in on {
                        say(format!("          {a} {n} = {v}"));
                    }
                }
                Some(p) => {
                    for (a, n, was, now) in field.changed_outputs(p, &img) {
                        rep.output_changes += 1;
                        say(format!("{at:.1} s  OUT {a} {n}: {was} -> {now}"));
                    }
                }
            }
        }
        for w in field.step(&img, ms) {
            let first = field.rows_written_before(&w.address);
            match port.ask(&w.command) {
                Ok(r) => {
                    rep.writes += 1;
                    if first || opts.watch.contains(&w.name) {
                        say(format!(
                            "{at:.1} s  IN  {} {} := {}{}",
                            w.address,
                            w.name,
                            w.wire,
                            if r == "ok" { String::new() } else { format!("  {r}") }
                        ));
                    }
                    field.written(&w);
                }
                Err(e) => {
                    rep.write_errors += 1;
                    if rep.write_errors <= 10 {
                        say(format!("{at:.1} s  IN  {} {}: {e}", w.address, w.name));
                    }
                }
            }
        }
        prev = Some(img);
        let spent = start.elapsed();
        if let Some(rest) = Duration::from_millis(opts.cycle_ms).checked_sub(spent) {
            std::thread::sleep(rest);
        }
    }
    rep.seconds = t0.elapsed().as_secs_f64();
    say(format!(
        "done: {} cycles in {:.1} s, {} inputs written ({} refused), {} output changes",
        rep.cycles, rep.seconds, rep.writes, rep.write_errors, rep.output_changes
    ));
    rep
}

impl IoField {
    /// Whether this input was written before (its later writes are changes worth reporting).
    fn rows_written_before(&self, address: &str) -> bool {
        match self.io.field.iter().position(|f| f.input == address) {
            Some(i) => self.rows.get(i).is_some_and(|r| r.written.is_some()),
            None => self.extra.get(address).is_some_and(|e| e.1.is_some()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"version":"2.0","rule":"IO-01","plcs":{"PL":{"plcName":"PLC_1","title":"Plating line","inBytes":8,"outBytes":4,
      "points":[
        {"name":"V1_open","type":"DO","dir":"out","address":"%Q0.0","byte":0,"bit":0,"eng":[0,100],"raw":[0,27648],"member":"\"Valves_01\".rows[0].hw.qOpen"},
        {"name":"P1_fwd","type":"DO","dir":"out","address":"%Q0.1","byte":0,"bit":1,"member":null,"eng":null},
        {"name":"H1","type":"DO","dir":"out","address":"%Q0.2","byte":0,"bit":2},
        {"name":"SP1","type":"AO","dir":"out","address":"%QW2","byte":2,"bit":0,"eng":[0,100],"raw":[0,27648]},
        {"name":"V1_isOpen","type":"DI","dir":"in","address":"%I0.0","byte":0,"bit":0},
        {"name":"V1_isClosed","type":"DI","dir":"in","address":"%I0.1","byte":0,"bit":1},
        {"name":"estop","type":"DI","dir":"in","address":"%I0.2","byte":0,"bit":2},
        {"name":"spare","type":"DI","dir":"in","address":"%I0.3","byte":0,"bit":3},
        {"name":"TT1","type":"WI","dir":"in","address":"%IW2","byte":2,"bit":0},
        {"name":"FT1","type":"AI","dir":"in","address":"%IW4","byte":4,"bit":0,"eng":[0,100],"raw":[0,27648]}
      ],
      "field":[
        {"input":"%I0.0","name":"V1_isOpen","kind":2,"out":"%Q0.0","delayMs":200,"value":0,"gain":1},
        {"input":"%I0.1","name":"V1_isClosed","kind":2,"out":"%Q0.0","invert":true,"delayMs":200},
        {"input":"%I0.2","name":"estop","kind":1,"value":1},
        {"input":"%IW2","name":"TT1","kind":5,"out":"%Q0.2","value":20,"gain":2,"delayMs":1000,"limitLow":0,"limitHigh":100,"rawLow":0,"rawHigh":1000},
        {"input":"%IW4","name":"FT1","kind":4,"out":"%QW2","out2":"%Q0.1","value":0,"gain":1}
      ],"notCovered":["drives"]}}}"#;

    fn field() -> IoField {
        let c = Contract::from_json(DOC).unwrap();
        IoField::new(&c, "PL").unwrap()
    }

    fn cmds(w: &[InputWrite]) -> Vec<String> {
        w.iter().map(|x| x.command.clone()).collect()
    }

    #[test]
    fn contract_parses() {
        let c = Contract::from_json(DOC).unwrap_or_default();
        let pl = c.plcs.get("PL").cloned().unwrap_or_default();
        assert_eq!(pl.points.len(), 10);
        assert_eq!(pl.field.len(), 5);
        assert_eq!(pl.out_bytes, 4);
        assert!(IoField::new(&c, "XX").is_err());
    }

    #[test]
    fn decode_outputs_big_endian() {
        let f = field();
        let img = [0b0000_0101u8, 0, 0x6C, 0x00]; // QW2 = 27648 = 100 %
        let p = f.find("SP1").cloned().unwrap_or_default();
        assert_eq!(out_value(&p, &img), Some(OutValue { bit: true, val: 100.0 }));
        assert!(f.find("\"Valves_01\".rows[0].hw.qOpen").is_some());
        let on: Vec<String> = f.outputs_on(&img).into_iter().map(|x| x.0).collect();
        assert_eq!(on, vec!["%Q0.0", "%Q0.2", "%QW2"]);
        assert_eq!(out_value(&p, &img[..3]), None);
    }

    #[test]
    fn first_step_writes_every_input_then_only_changes() {
        let mut f = field();
        let img = [0u8; 4];
        let w = f.step(&img, 100.0);
        assert_eq!(cmds(&w), vec!["ib 0 0 0", "ib 0 1 1", "ib 0 2 1", "iw 2 200", "iw 4 0"]);
        w.iter().for_each(|x| f.written(x));
        assert!(f.step(&img, 100.0).is_empty());
    }

    #[test]
    fn valve_limit_follows_its_coil_after_the_delay() {
        let mut f = field();
        let mut img = [0u8; 4];
        let w = f.step(&img, 100.0);
        w.iter().for_each(|x| f.written(x));
        img[0] = 1; // open coil
        assert!(f.step(&img, 100.0).is_empty());
        let w = f.step(&img, 100.0);
        assert_eq!(cmds(&w), vec!["ib 0 0 1", "ib 0 1 0"]);
    }

    #[test]
    fn heater_warms_and_analogue_follows_when_running() {
        let mut f = field();
        let mut img = [0u8; 4];
        let w = f.step(&img, 100.0);
        w.iter().for_each(|x| f.written(x));
        img[0] = 0b110; // heater on, pump forward
        img[2] = 0x36; // QW2 = 0x3600 = 13824 = 50 %
        let w = f.step(&img, 1000.0);
        assert_eq!(cmds(&w), vec!["iw 2 220", "iw 4 13824"]); // 20 + 2 deg/s * 1 s, scaled 0..100 -> 0..1000
    }

    #[test]
    fn a_held_input_wins_and_is_given_back() {
        let mut f = field();
        let img = [0u8; 4];
        let w = f.step(&img, 100.0);
        w.iter().for_each(|x| f.written(x));
        assert!(f.hold("estop", Some(0.0)).is_ok());
        assert!(f.hold("spare", Some(1.0)).is_ok());
        assert!(f.hold("SP1", Some(1.0)).is_err()); // an output is never written
        let w = f.step(&img, 100.0);
        assert_eq!(cmds(&w), vec!["ib 0 2 0", "ib 0 3 1"]);
        w.iter().for_each(|x| f.written(x));
        assert!(f.hold("%I0.2", None).is_ok());
        assert_eq!(cmds(&f.step(&img, 100.0)), vec!["ib 0 2 1"]);
    }

    struct Fake {
        img: Vec<u8>,
        sent: Vec<String>,
    }

    impl IoPort for Fake {
        fn ask(&mut self, c: &str) -> Result<String, String> {
            self.sent.push(c.to_string());
            Ok(match c {
                "state" => "Run".into(),
                _ if c.starts_with("qr ") => self.img.iter().map(|b| format!("{b:02X}")).collect(),
                _ => "ok".into(),
            })
        }
    }

    #[test]
    fn run_reads_outputs_and_writes_inputs_through_the_port_only() {
        let mut f = field();
        let mut port = Fake { img: vec![1, 0, 0, 0], sent: Vec::new() };
        let mut lines = Vec::new();
        let opts = RunOptions { cycle_ms: 1, seconds: 0.05, ..RunOptions::default() };
        let rep = run(&mut port, &mut f, &opts, &mut |s| lines.push(s), &|| false);
        assert!(rep.cycles >= 2);
        assert_eq!(rep.write_errors, 0);
        assert!(port.sent.iter().all(|c| ["state", "qr ", "ib ", "iw ", "id "].iter().any(|k| c.starts_with(k))));
        assert!(lines.iter().any(|l| l.contains("%Q0.0 V1_open = 1")));
        assert_eq!(unhex("0A1b"), Some(vec![10, 27]));
        assert_eq!(unhex("ERR x"), None);
    }
}
