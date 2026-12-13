//! Contracts and result types for the `live.tag.*` commands in `cmd/live_tags.rs`: small floating value tags a live program (a digital twin,
//! a monitor) hangs on the model. They are not part of the document.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a tag says about its value: drawn as the colour of the tag's edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LiveTagState {
    /// A value with nothing to say about it (neutral edge).
    #[default]
    Info,
    /// Healthy (green edge).
    Ok,
    /// Needs a look (amber edge).
    Warning,
    /// An alarm or a fault (red edge): only for that.
    Alarm,
}

/// One line of a live tag's panel (the window shows it when the tag is clicked): a value with its label, and what it says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct LiveTagRow {
    /// What the value is (`TT-T12 temperature`).
    pub label: String,
    /// The value with its unit (`88.6 °C`).
    pub value: String,
    /// What the value says (default info).
    #[serde(default)]
    pub state: Option<LiveTagState>,
    /// Where the value sits in its range, 0 to 100 (drawn as a thin bar).
    #[serde(default)]
    pub percent: Option<f64>,
    /// A short line under it (limits, minimum / maximum / average).
    #[serde(default)]
    pub note: Option<String>,
}

/// One tag to set (made or changed).
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct LiveTagParam {
    /// The tag's id, chosen by the caller (a PLC tag such as `TT-T8`); setting an id again changes that tag.
    pub id: String,
    /// The body it hangs on: the tag sits above the middle of the body's top (moved by `offset`).
    #[serde(default)]
    pub body: Option<String>,
    /// The point it hangs on (mm, model space), when it names no body (or the body is not there).
    #[serde(default)]
    pub point: Option<[f64; 3]>,
    /// Added to the anchor (mm).
    #[serde(default)]
    pub offset: Option<[f64; 3]>,
    /// The text on the chip: short, the most important value (`T12 88.6 °C`).
    pub text: String,
    /// What the value says (default info).
    #[serde(default)]
    pub state: Option<LiveTagState>,
    /// The panel's title (default the id).
    #[serde(default)]
    pub title: Option<String>,
    /// The panel's lines: every value of the item, shown when the chip is clicked.
    #[serde(default)]
    pub rows: Option<Vec<LiveTagRow>>,
}

/// Set (make or change) live tags.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct LiveTagSetParams {
    /// The tags to set; tags not named are left as they are.
    pub tags: Vec<LiveTagParam>,
}

/// Take live tags away.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct LiveTagClearParams {
    /// The ids to take away; without it, every tag.
    #[serde(default)]
    pub ids: Option<Vec<String>>,
}

/// Read the live tags back.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct LiveTagListParams {}

/// What `live.tag.set` did.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LiveTagSet {
    /// How many tags were set.
    pub set: usize,
    /// Ids whose body is not in the model and that gave no point: not set.
    pub missing: Vec<String>,
    /// How many tags there are now.
    pub total: usize,
}

/// What `live.tag.clear` did.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LiveTagCleared {
    pub cleared: usize,
    pub total: usize,
}

/// A live tag as it is now.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct LiveTagItem {
    pub id: String,
    /// Where it hangs (mm, model space).
    pub anchor: [f64; 3],
    pub body: Option<String>,
    pub text: String,
    pub state: LiveTagState,
    pub title: Option<String>,
    pub rows: Vec<LiveTagRow>,
}

/// Every live tag.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LiveTagsList {
    pub tags: Vec<LiveTagItem>,
}
