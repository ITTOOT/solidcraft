//! Contracts and result types for the commands in `cmd/layers.rs`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Keep a model's layers in the design for the Show / hide panel: the `layers.json` a model
/// builder writes beside the script that builds a plant. A group (or, for `items`, a layer name) the design
/// already has a layer for is replaced, so the last definition of a group wins; the panel's state
/// is kept. A group the design does not have yet is kept and listed as missing, so the definition
/// can come before or after the inserts. One undo step.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct LayersDefineParams {
    /// A note for people; not kept.
    #[serde(default, rename = "$comment")]
    pub comment: Option<serde_json::Value>,
    /// The file's version; not kept.
    #[serde(default)]
    pub version: Option<serde_json::Value>,
    /// The table the layers were decided by; not kept.
    #[serde(default)]
    pub table: Option<serde_json::Value>,
    /// The model's name.
    #[serde(default)]
    pub model: Option<String>,
    /// What Focus on PLC X keeps shown: `{keep: [category name]}` (the Floor). Default: the
    /// design's, else nothing.
    #[serde(default)]
    pub focus: Option<LayerFocusParam>,
    /// The categories, in the panel's order.
    #[serde(default)]
    pub categories: Option<Vec<LayerCategoryParam>>,
    /// The areas, in the panel's order.
    #[serde(default)]
    pub areas: Option<Vec<LayerAreaParam>>,
    /// The PLCs, in the panel's order.
    #[serde(default)]
    pub plcs: Option<Vec<LayerPlcParam>>,
    /// The builder's PLC tag data; not kept.
    #[serde(default, rename = "plcData")]
    pub plc_data: Option<serde_json::Value>,
    /// The layers, at most 10000.
    #[serde(default)]
    pub layers: Option<Vec<LayerParam>>,
}

/// What Focus on PLC X keeps.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LayerFocusParam {
    /// Categories always kept shown.
    #[serde(default)]
    pub keep: Vec<String>,
    /// Why, for people; not kept.
    #[serde(default)]
    pub why: Option<serde_json::Value>,
}

/// A category of layers.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LayerCategoryParam {
    #[serde(default)]
    pub id: Option<String>,
    /// Its name, as the layers name it.
    pub name: String,
    /// What it holds (the panel's tooltip).
    #[serde(default)]
    pub what: Option<String>,
    /// Its layers split by area: unticking an area hides them. Default: false.
    #[serde(default, rename = "byArea")]
    pub by_area: bool,
    /// Its layers belong to PLCs: unticking a PLC hides them. Default: false.
    #[serde(default)]
    pub plc: bool,
    /// Its sub-layers, shown under it in the panel.
    #[serde(default)]
    pub subs: Vec<String>,
    /// How many layers it has; not kept (`layers.list` counts them).
    #[serde(default)]
    pub layers: Option<serde_json::Value>,
}

/// An area of the site.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LayerAreaParam {
    pub name: String,
    /// The PLC that runs it.
    #[serde(default)]
    pub plc: Option<String>,
    /// Where the builder found its PLC; not kept.
    #[serde(default, rename = "plcFrom")]
    pub plc_from: Option<serde_json::Value>,
    /// How many layers it has; not kept.
    #[serde(default)]
    pub layers: Option<serde_json::Value>,
}

/// A PLC.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LayerPlcParam {
    /// Its id (`TF`); `none` is No PLC's key and is refused.
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    /// How many layers it has; not kept.
    #[serde(default)]
    pub layers: Option<serde_json::Value>,
}

/// A layer.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LayerParam {
    /// `Category[ - Sub][ - Area][ - PLC x]`. Several layers may share a name.
    pub name: String,
    pub category: String,
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub area: Option<String>,
    /// Its PLC; none for a PLC category's layer no PLC is named for (No PLC).
    #[serde(default)]
    pub plc: Option<String>,
    /// The component (`mesh`, `component`) or canvas (`canvas`) it shows; none for `items`.
    #[serde(default)]
    pub group: Option<String>,
    /// mesh (default) | component | canvas | items.
    #[serde(default)]
    pub kind: Option<String>,
    /// How many items it holds. Default: the length of `items`.
    #[serde(default)]
    pub count: Option<u64>,
    /// The names of its items; for `items`, the placements it shows (kept), otherwise only counted.
    #[serde(default)]
    pub items: Vec<String>,
    /// What the builder made it from; not kept.
    #[serde(default)]
    pub from: Option<serde_json::Value>,
    /// How many triangles its mesh has; not kept.
    #[serde(default)]
    pub triangles: Option<serde_json::Value>,
}

/// What `layers.define` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayersDefined {
    pub ok: bool,
    /// How many layers the design has now.
    pub layers: usize,
    /// How many distinct groups they show.
    pub groups: usize,
    /// The groups the design does not have (yet).
    pub missing: Vec<String>,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}

/// List the design's layers, what each shows and whether it is shown (the Show / hide panel's
/// content). Changes nothing.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct LayersListParams {}

/// Tick or untick a box of the Show / hide panel, focus on one, or show everything. The
/// placements and canvases of the layers it hides or shows are hidden or shown in one step, saved
/// with the design and undone like `browser.visibility`; other placements keep their state.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct LayersVisibilityParams {
    /// show | hide: tick or untick the box; only: that box and the focus categories (the Floor)
    /// (by plc: Focus on PLC `name`; by layer: that layer and the Floor); all: show everything
    /// (clears the panel's state, whatever `by` and `name` say).
    pub action: String,
    /// category (default) | area | plc | layer.
    #[serde(default)]
    pub by: Option<String>,
    /// The box: a category's or area's name, a PLC id or `none` (No PLC), or a layer's name. Not
    /// needed for all. A name the design's layers do not have is refused, with the names it has.
    #[serde(default)]
    pub name: Option<String>,
}

/// What `layers.list` and `layers.visibility` return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayersListed {
    /// The categories, in the panel's order, with their counts.
    pub categories: Vec<LayerCategoryRow>,
    /// The areas, with their counts.
    pub areas: Vec<LayerAreaRow>,
    /// The PLCs, with their counts.
    pub plcs: Vec<LayerPlcRow>,
    /// The layers of PLC categories no PLC is named for (the panel's No PLC, key `none`).
    pub no_plc: LayerCount,
    /// The categories Focus on PLC X keeps shown.
    pub keep: Vec<String>,
    /// Every layer, with whether it is shown and whether its group is missing from the design.
    pub layers: Vec<LayerRow>,
    /// What the panel hides.
    pub state: LayerStateReply,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}

/// How many layers a box covers, how many items they hold and how many of them are missing.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct LayerCount {
    pub layers: usize,
    pub items: u64,
    pub missing: usize,
}

/// A category in `layers.list`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayerCategoryRow {
    pub name: String,
    pub what: Option<String>,
    #[serde(rename = "byArea")]
    pub by_area: bool,
    pub plc: bool,
    pub subs: Vec<String>,
    #[serde(flatten)]
    pub count: LayerCount,
}

/// An area in `layers.list`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayerAreaRow {
    pub name: String,
    pub plc: Option<String>,
    #[serde(flatten)]
    pub count: LayerCount,
}

/// A PLC in `layers.list`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayerPlcRow {
    pub id: String,
    pub title: Option<String>,
    #[serde(flatten)]
    pub count: LayerCount,
}

/// A layer in `layers.list`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayerRow {
    pub name: String,
    pub category: String,
    pub sub: Option<String>,
    pub area: Option<String>,
    pub plc: Option<String>,
    pub group: Option<String>,
    /// mesh | component | canvas | items.
    pub kind: String,
    /// How many items it holds.
    pub count: u64,
    /// Shown in the panel's state.
    pub visible: bool,
    /// Its group (or every one of its items) is not in the design.
    pub missing: bool,
}

/// The panel's state.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayerStateReply {
    pub hidden: LayerHiddenReply,
}

/// The unticked boxes, by list.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayerHiddenReply {
    pub category: Vec<String>,
    pub area: Vec<String>,
    /// PLC ids, and `none` for No PLC.
    pub plc: Vec<String>,
    pub layer: Vec<String>,
}

#[cfg(test)]
#[path = "layers_tests.rs"]
mod tests;
