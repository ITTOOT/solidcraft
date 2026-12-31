//! The digital twin library settings: the ONE model standard every tool reads, and the library sources.
//!
//! The four standards are `basic`, `standard`, `detailed` and `cad-import`. The bridge's Model page sets one; it is written
//! to `<ITTOOT app data>\model-standard.json` (`{"standard": "...", "level": n}`) where the design agent, the SCADA and mimic
//! agents and every MCP read it (`ittoot-twin-core/lib/standard.mjs`). The library sources are written to `twin-library.json`
//! beside it and merged by id over the core repo's `sources.json`. Nothing here calls a model.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelStandard {
    Basic,
    #[default]
    Standard,
    Detailed,
    CadImport,
}

impl ModelStandard {
    pub const ALL: [ModelStandard; 4] = [ModelStandard::Basic, ModelStandard::Standard, ModelStandard::Detailed, ModelStandard::CadImport];

    /// The name every tool uses.
    pub fn name(self) -> &'static str {
        match self {
            ModelStandard::Basic => "basic",
            ModelStandard::Standard => "standard",
            ModelStandard::Detailed => "detailed",
            ModelStandard::CadImport => "cad-import",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ModelStandard::Basic => "Basic",
            ModelStandard::Standard => "Standard",
            ModelStandard::Detailed => "Detailed",
            ModelStandard::CadImport => "Enhanced (mesh)",
        }
    }

    pub fn what(self) -> &'static str {
        match self {
            ModelStandard::Basic => "Honest envelope: the right size and ports, one or two bodies per part. Fastest.",
            ModelStandard::Standard => "Recognisable: the main shapes (motor body, terminal box, shaft, feet; tank rim and legs).",
            ModelStandard::Detailed => "Real-looking: fins, flanges, bolts, louvres, nameplates. Many bodies.",
            ModelStandard::CadImport => {
                "A real mesh like FabKit's: the maker's or an open model where one exists, otherwise our own mesh made from the detailed recipe (smooth, truly rounded, any size). The other three are solid models."
            }
        }
    }

    pub fn level(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(1)
    }

    /// A slider value 0..=3 (anything outside is clamped).
    pub fn from_level(level: usize) -> Self {
        Self::ALL[level.min(3)]
    }

    /// Accepts "cad-import", "CAD import", "cad_import", "cad", "2".
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim().to_lowercase().replace([' ', '_'], "-");
        match t.as_str() {
            "basic" | "0" => Some(ModelStandard::Basic),
            "standard" | "1" => Some(ModelStandard::Standard),
            "detailed" | "2" => Some(ModelStandard::Detailed),
            "cad-import" | "cad" | "import" | "3" => Some(ModelStandard::CadImport),
            _ => None,
        }
    }
}

/// The LOOK of the model: `Production` shows real materials only; `Testing` also colours parts by what they are doing (running, stopped, fault...).
/// Lamps and sound rings that are part of the real equipment work in both. Saved in the same shared file as the standard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelLook {
    #[default]
    Production,
    Testing,
}

impl ModelLook {
    pub fn name(self) -> &'static str {
        match self {
            ModelLook::Production => "production",
            ModelLook::Testing => "testing",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ModelLook::Production => "Production",
            ModelLook::Testing => "Testing",
        }
    }
    pub fn what(self) -> &'static str {
        match self {
            ModelLook::Production => "What it will look like in production: real materials and finishes; only real lamps and sound rings change.",
            ModelLook::Testing => {
                "For testing: parts are also coloured by what they are doing (green running or open, grey stopped or closed, blue ready, orange moving, red only for a fault)."
            }
        }
    }
    pub fn is_testing(self) -> bool {
        self == ModelLook::Testing
    }
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "production" | "prod" => Some(ModelLook::Production),
            "testing" | "test" => Some(ModelLook::Testing),
            _ => None,
        }
    }
}

/// One library source: a folder, a git repository (cloned to a cache by `twinlib sync`) or a mirror of a free-component site.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LibrarySource {
    pub id: String,
    /// `local`, `git` or `site`.
    pub kind: String,
    /// Folder (local), repository address (git) or site address (site).
    #[serde(default)]
    pub path: String,
    /// A site mirror folder, once downloaded.
    #[serde(default)]
    pub mirror: String,
    /// The site's licence, recorded before anything is downloaded.
    #[serde(default)]
    pub licence: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

pub const SOURCE_KINDS: [&str; 3] = ["local", "git", "site"];

impl LibrarySource {
    pub fn new(id: &str, kind: &str, path: &str) -> Self {
        LibrarySource { id: id.into(), kind: kind.into(), path: path.into(), mirror: String::new(), licence: String::new(), enabled: true }
    }

    /// Why this source cannot be used yet, if so.
    pub fn problem(&self) -> Option<String> {
        if self.id.trim().is_empty() {
            return Some("needs an id".into());
        }
        if !SOURCE_KINDS.contains(&self.kind.as_str()) {
            return Some(format!("kind must be one of {}", SOURCE_KINDS.join(", ")));
        }
        if self.path.trim().is_empty() {
            return Some("needs a folder or address".into());
        }
        if self.kind == "site" && self.licence.trim().is_empty() {
            return Some("a site source needs its licence checked and recorded first".into());
        }
        None
    }

    fn json(&self) -> serde_json::Value {
        match self.kind.as_str() {
            "git" => serde_json::json!({"id": self.id, "kind": "git", "url": self.path, "enabled": self.enabled}),
            "site" => {
                serde_json::json!({"id": self.id, "kind": "site", "url": self.path, "licence": self.licence, "mirror": self.mirror, "enabled": self.enabled})
            }
            _ => serde_json::json!({"id": self.id, "kind": "local", "path": self.path, "enabled": self.enabled}),
        }
    }
}

/// The folder every ITTOOT tool shares (`ITTOOT_APPDATA` overrides it, as in the JS library).
pub fn shared_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("ITTOOT_APPDATA") {
        return PathBuf::from(d);
    }
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("ITTOOT")
}

pub fn standard_file(dir: &Path) -> PathBuf {
    dir.join("model-standard.json")
}

pub fn sources_file(dir: &Path) -> PathBuf {
    dir.join("twin-library.json")
}

fn write_atomic(path: &Path, text: &str) -> Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| Error::io(d, e))?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| Error::io(&tmp, e))?;
    std::fs::rename(&tmp, path).map_err(|e| Error::io(path, e))
}

fn read_shared_json(dir: &Path) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read_to_string(standard_file(dir))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn write_shared_json(dir: &Path, m: serde_json::Map<String, serde_json::Value>) -> Result<()> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| Error::Invalid(e.to_string()))?;
    write_atomic(
        &standard_file(dir),
        &format!(
            "{text}
"
        ),
    )
}

/// Save the chosen standard where every tool reads it (the look in the same file is kept).
pub fn write_standard(dir: &Path, s: ModelStandard) -> Result<()> {
    let mut m = read_shared_json(dir);
    m.insert("standard".into(), s.name().into());
    m.insert("level".into(), s.level().into());
    write_shared_json(dir, m)
}

/// The shared standard, or `None` when nothing was saved yet.
pub fn read_standard(dir: &Path) -> Option<ModelStandard> {
    ModelStandard::parse(read_shared_json(dir).get("standard")?.as_str()?)
}

/// Save the chosen look beside the standard.
pub fn write_look(dir: &Path, l: ModelLook) -> Result<()> {
    let mut m = read_shared_json(dir);
    m.insert("appearance".into(), l.name().into());
    write_shared_json(dir, m)
}

/// The shared look, or `None` when nothing was saved yet.
pub fn read_look(dir: &Path) -> Option<ModelLook> {
    ModelLook::parse(read_shared_json(dir).get("appearance")?.as_str()?)
}

/// Save the library sources (only the usable ones) for the JS library to merge over its defaults.
pub fn write_sources(dir: &Path, sources: &[LibrarySource]) -> Result<usize> {
    let ok: Vec<serde_json::Value> = sources.iter().filter(|s| s.problem().is_none()).map(LibrarySource::json).collect();
    let n = ok.len();
    let text = serde_json::to_string_pretty(&serde_json::json!({"sources": ok})).map_err(|e| Error::Invalid(e.to_string()))?;
    write_atomic(&sources_file(dir), &format!("{text}\n"))?;
    Ok(n)
}

/// The library core folder: `ITTOOT_TWIN_CORE`, else `Design\TwinLibrary\ittoot-twin-core` beside the job root's `Projects` folder.
pub fn core_dir(job_root: &Path) -> PathBuf {
    if let Some(d) = std::env::var_os("ITTOOT_TWIN_CORE") {
        return PathBuf::from(d);
    }
    let projects = if job_root.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("Projects")) {
        job_root.to_path_buf()
    } else {
        job_root.parent().map(Path::to_path_buf).unwrap_or_else(|| job_root.to_path_buf())
    };
    projects.join("Design").join("TwinLibrary").join("ittoot-twin-core")
}

/// The library browser's address; `solid_port` pre-fills the Send to Solidcraft box.
pub fn browser_url(port: u16, solid_port: u16) -> String {
    format!("http://127.0.0.1:{port}/?port={solid_port}")
}

pub const BROWSER_PORT: u16 = 8765;

/// Is something already listening there (the browser may be running)?
pub fn port_open(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), std::time::Duration::from_millis(300)).is_ok()
}

/// Start the library browser (node) unless it is already running; returns its address or why it could not start.
pub fn start_browser(core: &Path, solid_port: u16) -> std::result::Result<String, String> {
    let script = core.join("bin").join("twinlib.mjs");
    if !script.exists() {
        return Err(format!("the twin library is not at {}: clone ittoot-twin-core there or set ITTOOT_TWIN_CORE", core.display()));
    }
    if !port_open(BROWSER_PORT) {
        std::process::Command::new("node")
            .arg(&script)
            .arg("browse")
            .arg("--port")
            .arg(BROWSER_PORT.to_string())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start node: {e} (install Node 24)"))?;
        for _ in 0..30 {
            if port_open(BROWSER_PORT) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    if port_open(BROWSER_PORT) { Ok(browser_url(BROWSER_PORT, solid_port)) } else { Err("the library browser did not start".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ittoot-twinlib-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn four_standards_by_name_label_level_and_slider() {
        assert_eq!(ModelStandard::default(), ModelStandard::Standard);
        for (i, s) in ModelStandard::ALL.iter().enumerate() {
            assert_eq!(s.level(), i);
            assert_eq!(ModelStandard::from_level(i), *s);
            assert_eq!(ModelStandard::parse(s.name()), Some(*s));
            assert!(!s.what().is_empty() && !s.label().is_empty());
        }
        assert_eq!(ModelStandard::from_level(99), ModelStandard::CadImport, "a slider past the end is clamped");
        assert_eq!(ModelStandard::parse("CAD import"), Some(ModelStandard::CadImport));
        assert_eq!(ModelStandard::parse("fancy"), None);
    }

    #[test]
    fn the_shared_file_is_what_the_js_library_reads() {
        let d = tmp("std");
        assert_eq!(read_standard(&d), None);
        write_standard(&d, ModelStandard::Detailed).unwrap();
        assert_eq!(read_standard(&d), Some(ModelStandard::Detailed));
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(standard_file(&d)).unwrap()).unwrap();
        assert_eq!((v["standard"].as_str(), v["level"].as_u64()), (Some("detailed"), Some(2)), "same keys standard.mjs reads");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_core_folder_sits_beside_the_job_root_and_the_browser_address_carries_the_solidcraft_port() {
        let c = core_dir(Path::new(r"C:\W\Projects\Jobs"));
        assert!(c.ends_with(Path::new("Design").join("TwinLibrary").join("ittoot-twin-core")) && c.starts_with(r"C:\W\Projects"));
        assert_eq!(browser_url(8765, 38401), "http://127.0.0.1:8765/?port=38401");
        let missing = start_browser(Path::new("Z:/no/such/core"), 1).unwrap_err();
        assert!(missing.contains("not at"));
    }

    #[test]
    fn the_look_is_saved_beside_the_standard_and_neither_loses_the_other() {
        let d = tmp("look");
        assert_eq!(read_look(&d), None);
        write_standard(&d, ModelStandard::Detailed).unwrap();
        write_look(&d, ModelLook::Testing).unwrap();
        write_standard(&d, ModelStandard::Basic).unwrap();
        assert_eq!((read_standard(&d), read_look(&d)), (Some(ModelStandard::Basic), Some(ModelLook::Testing)));
        assert!(ModelLook::Testing.is_testing() && !ModelLook::default().is_testing());
        assert_eq!(ModelLook::parse("Test"), Some(ModelLook::Testing));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn sources_are_checked_before_they_are_written() {
        let d = tmp("src");
        let mut site = LibrarySource::new("free", "site", "https://example.invalid/parts");
        assert!(site.problem().unwrap().contains("licence"), "a site needs its licence recorded first");
        let local = LibrarySource::new("mine", "local", "D:/parts");
        assert_eq!(write_sources(&d, &[local.clone(), site.clone(), LibrarySource::new("", "git", "x")]).unwrap(), 1);
        site.licence = "CC0-1.0".into();
        assert_eq!(write_sources(&d, &[local, site]).unwrap(), 2);
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(sources_file(&d)).unwrap()).unwrap();
        assert_eq!(v["sources"][0]["path"], "D:/parts");
        assert_eq!(v["sources"][1]["url"], "https://example.invalid/parts");
        let _ = std::fs::remove_dir_all(d);
    }
}
