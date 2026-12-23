//! A design's layers for the Show / hide panel: which components and canvases make up the
//! building, the floor, the people, the vehicles and each area's and PLC's equipment, so an
//! engineer can show only the part of a plant they want to see, such as what one PLC runs.
//!
//! A model builder gives the definition with `layers.define` (its `layers.json`): the
//! categories (Building with its sub-layers, Floor, Structure, People, Vehicles, Equipment, ...),
//! the areas, the PLCs, and the layers, each naming the component or canvas (`group`) it shows.
//! The panel's state says what is hidden, by category, area, PLC (`none` for No PLC) and layer.
//! Both are saved with the design. Hiding only changes what is drawn: geometry, joints and the
//! physics are untouched.
//!
//! [`Layers::visible`] and [`Layers::act`] are the panel's rules. They give the same answers as
//! the rules the model builders' own tools use (`layerVisible` and `layerAction`), so a builder,
//! the panel and the tests agree on what a state shows.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use serde::{Deserialize, Serialize};

/// At most this many layers in a design.
pub const MAX_LAYERS: usize = 10_000;
/// At most this many categories, areas or PLCs in a design.
pub const MAX_NAMES: usize = 1_000;
/// At most this many item names in one layer.
pub const MAX_ITEMS: usize = 100_000;
/// At most this many characters in a name.
pub const MAX_TEXT: usize = 512;
/// The PLC key of the layers of a PLC category that no PLC is named for (the panel's No PLC).
pub const NO_PLC: &str = "none";

/// A design's layers: the definition and the panel's state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layers {
    /// The model the definition came from (its builder's name for it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// What Focus on PLC X (and `only`) keeps shown.
    #[serde(skip_serializing_if = "Focus::is_empty")]
    pub focus: Focus,
    /// The categories, in the panel's order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<Category>,
    /// The areas, in the panel's order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<Area>,
    /// The PLCs, in the panel's order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub plcs: Vec<Plc>,
    /// The layers. Several may share a name: that layer is all of their groups.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// What the panel hides.
    #[serde(skip_serializing_if = "State::is_empty")]
    pub state: State,
}

/// What Focus on PLC X keeps shown besides the PLC's layers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Focus {
    /// Categories always kept (the Floor the equipment stands on).
    pub keep: Vec<String>,
}

impl Focus {
    pub fn is_empty(&self) -> bool {
        self.keep.is_empty()
    }
}

/// A category of layers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Category {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    /// What it holds, for the panel's tooltip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    /// Its layers split by area, so unticking an area hides them.
    #[serde(rename = "byArea")]
    pub by_area: bool,
    /// Its layers belong to PLCs, so unticking a PLC hides them.
    pub plc: bool,
    /// Its sub-layers (Building: walls, roof steel, roof sheeting, offices).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subs: Vec<String>,
}

/// An area of the site.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Area {
    pub name: String,
    /// The PLC that runs it, when one does.
    pub plc: Option<String>,
}

/// A PLC.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plc {
    pub id: String,
    pub title: Option<String>,
}

/// What a layer shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A merged mesh: the component its insert made.
    #[default]
    Mesh,
    /// A component of the design.
    Component,
    /// A canvas (the floor logo).
    Canvas,
    /// The placements named in `items` (a model built without merged meshes).
    Items,
}

/// A layer: one group of the design under a category, an area and a PLC.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    /// `Category[ - Sub][ - Area][ - PLC x]`.
    pub name: String,
    pub category: String,
    pub sub: Option<String>,
    pub area: Option<String>,
    pub plc: Option<String>,
    /// The component or canvas it shows (none for `items`).
    pub group: Option<String>,
    pub kind: Kind,
    /// How many items it holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    /// The placements it shows, for `items` (other kinds keep only their count).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
}

impl Layer {
    /// The key a later definition replaces it by: its group, or its name for `items`.
    fn key(&self) -> (bool, &str) {
        match &self.group {
            Some(g) => (true, g),
            None => (false, &self.name),
        }
    }
}

/// The panel's state: what is hidden.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub hidden: Hidden,
}

impl State {
    pub fn is_empty(&self) -> bool {
        self.hidden.category.is_empty() && self.hidden.area.is_empty() && self.hidden.plc.is_empty() && self.hidden.layer.is_empty()
    }
}

/// The unticked boxes, by list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hidden {
    pub category: Vec<String>,
    pub area: Vec<String>,
    /// PLC ids, and [`NO_PLC`] for No PLC.
    pub plc: Vec<String>,
    pub layer: Vec<String>,
}

/// The list a panel box belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Category,
    Area,
    Plc,
    Layer,
}

impl By {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "category" => Some(Self::Category),
            "area" => Some(Self::Area),
            "plc" => Some(Self::Plc),
            "layer" => Some(Self::Layer),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Category => "category",
            Self::Area => "area",
            Self::Plc => "plc",
            Self::Layer => "layer",
        }
    }
}

impl Hidden {
    fn list_mut(&mut self, by: By) -> &mut Vec<String> {
        match by {
            By::Category => &mut self.category,
            By::Area => &mut self.area,
            By::Plc => &mut self.plc,
            By::Layer => &mut self.layer,
        }
    }
}

fn push_new(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|x| x == name) {
        list.push(name.to_string());
    }
}

/// The names, each once, in the order they first come.
fn distinct<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    names.filter(|n| seen.insert(*n)).map(str::to_string).collect()
}

/// Replace the entries of `old` that `new` has (by `key`) in place and add the rest at the end;
/// of several entries of `new` with one key, the last wins.
fn merge_by<T, K: Eq + Hash>(old: &mut Vec<T>, new: Vec<T>, key: impl Fn(&T) -> K) {
    let mut at: HashMap<K, usize> = old.iter().enumerate().map(|(i, o)| (key(o), i)).collect();
    for n in new {
        let k = key(&n);
        match at.get(&k).and_then(|i| old.get_mut(*i)) {
            Some(slot) => *slot = n,
            None => {
                at.insert(k, old.len());
                old.push(n);
            }
        }
    }
}

fn check_text(what: &str, s: &str) -> Result<(), String> {
    if s.is_empty() {
        return Err(format!("{what} must not be empty"));
    }
    if s.chars().count() > MAX_TEXT {
        return Err(format!("{what} is longer than {MAX_TEXT} characters"));
    }
    Ok(())
}

/// A state's unticked boxes as sets, to test many layers against.
struct Hiding<'a> {
    category: HashSet<&'a str>,
    area: HashSet<&'a str>,
    plc: HashSet<&'a str>,
    layer: HashSet<&'a str>,
    /// The categories split by area, and those with PLCs.
    by_area: HashSet<&'a str>,
    with_plc: HashSet<&'a str>,
}

impl<'a> Hiding<'a> {
    fn new(layers: &'a Layers, state: &'a State) -> Self {
        let set = |list: &'a [String]| list.iter().map(String::as_str).collect::<HashSet<_>>();
        let h = &state.hidden;
        Hiding {
            category: set(h.category.as_slice()),
            area: set(h.area.as_slice()),
            plc: set(h.plc.as_slice()),
            layer: set(h.layer.as_slice()),
            by_area: layers.categories.iter().filter(|c| c.by_area).map(|c| c.name.as_str()).collect(),
            with_plc: layers.categories.iter().filter(|c| c.plc).map(|c| c.name.as_str()).collect(),
        }
    }

    fn shows(&self, layer: &Layer) -> bool {
        let category = layer.category.as_str();
        !(self.category.contains(category)
            || self.layer.contains(layer.name.as_str())
            || (self.by_area.contains(category) && layer.area.as_deref().is_some_and(|a| self.area.contains(a)))
            || (self.with_plc.contains(category) && self.plc.contains(layer.plc.as_deref().unwrap_or(NO_PLC))))
    }
}

impl Layers {
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty() && self.categories.is_empty() && self.areas.is_empty() && self.plcs.is_empty() && self.state.is_empty()
    }

    /// Check a definition from outside before it joins the design: sizes and names.
    pub fn check(&self) -> Result<(), String> {
        if self.layers.len() > MAX_LAYERS {
            return Err(format!("at most {MAX_LAYERS} layers"));
        }
        for (what, n) in [("categories", self.categories.len()), ("areas", self.areas.len()), ("plcs", self.plcs.len())] {
            if n > MAX_NAMES {
                return Err(format!("at most {MAX_NAMES} {what}"));
            }
        }
        for c in &self.categories {
            check_text("a category's name", &c.name)?;
            if c.subs.len() > MAX_NAMES {
                return Err(format!("{}: at most {MAX_NAMES} sub-layers", c.name));
            }
        }
        for a in &self.areas {
            check_text("an area's name", &a.name)?;
        }
        for p in &self.plcs {
            check_text("a PLC's id", &p.id)?;
            if p.id == NO_PLC {
                return Err(format!("`{NO_PLC}` is the key of No PLC, not a PLC's id"));
            }
        }
        for l in &self.layers {
            check_text("a layer's name", &l.name)?;
            check_text(&format!("{}: its category", l.name), &l.category)?;
            match (&l.group, l.kind) {
                (Some(g), Kind::Mesh | Kind::Component | Kind::Canvas) => check_text(&format!("{}: its group", l.name), g)?,
                (None, Kind::Items) => {}
                (Some(_), Kind::Items) => return Err(format!("{}: a layer of items has no group", l.name)),
                (None, _) => return Err(format!("{}: a mesh, component or canvas layer needs its group", l.name)),
            }
            if l.items.len() > MAX_ITEMS {
                return Err(format!("{}: at most {MAX_ITEMS} items", l.name));
            }
        }
        Ok(())
    }

    /// Take in another definition: a group (or, for `items`, a layer name) it has replaces this
    /// design's, so the last definition of a group wins; the state is kept. Layers other than
    /// `items` keep only their count of items.
    pub fn define(&mut self, new: Layers) {
        if new.model.is_some() {
            self.model = new.model;
        }
        if !new.focus.is_empty() {
            self.focus = new.focus;
        }
        merge_by(&mut self.categories, new.categories, |c| c.name.clone());
        merge_by(&mut self.areas, new.areas, |a| a.name.clone());
        merge_by(&mut self.plcs, new.plcs, |p| p.id.clone());
        let layers = new
            .layers
            .into_iter()
            .map(|mut l| {
                if l.kind != Kind::Items {
                    l.count = l.count.or(Some(l.items.len() as u64));
                    l.items = Vec::new();
                }
                l
            })
            .collect();
        merge_by(&mut self.layers, layers, |l| {
            let (grouped, key) = l.key();
            (grouped, key.to_string())
        });
    }

    /// Whether `layer` is shown in the design's state.
    pub fn visible(&self, layer: &Layer) -> bool {
        self.visible_in(layer, &self.state)
    }

    /// Whether `layer` is shown in `state`: none of its category, its layer name, its area (when
    /// its category splits by area) or its PLC (when its category has PLCs; No PLC for none) is
    /// unticked.
    pub fn visible_in(&self, layer: &Layer, state: &State) -> bool {
        Hiding::new(self, state).shows(layer)
    }

    /// Whether each layer is shown in `state`, in the layers' order.
    pub fn shown(&self, state: &State) -> Vec<bool> {
        let hiding = Hiding::new(self, state);
        self.layers.iter().map(|l| hiding.shows(l)).collect()
    }

    /// The names a box of `by` can have: the definition's categories, areas and PLCs (and No PLC),
    /// with those only its layers name, or the layers' names.
    pub fn names(&self, by: By) -> Vec<String> {
        match by {
            By::Category => distinct(self.categories.iter().map(|c| c.name.as_str()).chain(self.layers.iter().map(|l| l.category.as_str()))),
            By::Area => distinct(self.areas.iter().map(|a| a.name.as_str()).chain(self.layers.iter().filter_map(|l| l.area.as_deref()))),
            By::Plc => distinct(
                self.plcs.iter().map(|p| p.id.as_str()).chain(self.layers.iter().filter_map(|l| l.plc.as_deref())).chain([NO_PLC]),
            ),
            By::Layer => distinct(self.layers.iter().map(|l| l.name.as_str())),
        }
    }

    /// The state after a panel action: `show` or `hide` ticks or unticks the box `by` + `name`
    /// (`by` defaults to category), `only` keeps that box and the focus categories (by PLC:
    /// Focus on PLC `name`), `all` shows everything. An unknown action, list or name is refused.
    pub fn act(&self, action: &str, by: Option<&str>, name: Option<&str>) -> Result<State, String> {
        if action == "all" {
            return Ok(State::default());
        }
        let by_text = by.unwrap_or("category");
        let by = By::parse(by_text).ok_or_else(|| format!("by is category, area, plc or layer (not {by_text})"))?;
        if !matches!(action, "show" | "hide" | "only") {
            return Err(format!("action is list, show, hide, only or all (not {action})"));
        }
        let name = name.ok_or_else(|| format!("`name` is required to {action} a box"))?;
        let names = self.names(by);
        if !names.iter().any(|n| n == name) {
            const SHOWN: usize = 60;
            let more = names.len().saturating_sub(SHOWN);
            let mut list = names.into_iter().take(SHOWN).collect::<Vec<_>>().join(", ");
            if more > 0 {
                list.push_str(&format!(" and {more} more"));
            }
            return Err(format!("no {} named {name}: the design's are {list}", by.name()));
        }
        let mut state = self.state.clone();
        match action {
            "hide" => push_new(state.hidden.list_mut(by), name),
            "show" => state.hidden.list_mut(by).retain(|x| x != name),
            _ => state = self.only(by, name),
        }
        Ok(state)
    }

    /// Only the box `by` + `name`, and the focus categories.
    fn only(&self, by: By, name: &str) -> State {
        let keep: HashSet<&str> = self.focus.keep.iter().map(String::as_str).collect();
        let mut h = Hidden::default();
        let names = |pick: &dyn Fn(&Category) -> bool| -> Vec<String> {
            self.categories.iter().filter(|c| pick(c) && !keep.contains(c.name.as_str())).map(|c| c.name.clone()).collect()
        };
        match by {
            By::Category => h.category = names(&|c| c.name != name),
            By::Layer => {
                // A name's category is its first layer's.
                let mut category: HashMap<&str, &str> = HashMap::new();
                for l in &self.layers {
                    category.entry(l.name.as_str()).or_insert(l.category.as_str());
                }
                h.layer = distinct(
                    self.layers
                        .iter()
                        .map(|l| l.name.as_str())
                        .filter(|n| *n != name && !category.get(n).is_some_and(|c| keep.contains(c))),
                );
            }
            By::Area => {
                h.area = self.areas.iter().map(|a| a.name.clone()).filter(|a| a != name).collect();
                h.category = names(&|c| !c.by_area);
            }
            By::Plc => {
                h.plc = self.plcs.iter().map(|p| p.id.clone()).chain([NO_PLC.to_string()]).filter(|p| p != name).collect();
                h.category = names(&|c| !c.plc);
            }
        }
        State { hidden: h }
    }
}

impl crate::Document {
    /// Only the layers or which canvases are shown changed (the Show / hide panel): nothing to
    /// evaluate. The same whole-Document proof as [`crate::Document::differs_only_in_render`].
    pub fn differs_only_in_layers(&self, previous: &crate::Document) -> bool {
        let same_canvases = self.canvases.len() == previous.canvases.len()
            && self.canvases.iter().zip(&previous.canvases).all(|(a, b)| a.id == b.id && a.visible == b.visible);
        if self.layers == previous.layers && same_canvases {
            return false;
        }
        if self.canvases.len() != previous.canvases.len() {
            return false;
        }
        let mut normalized = previous.clone();
        normalized.layers.clone_from(&self.layers);
        for (n, c) in normalized.canvases.iter_mut().zip(&self.canvases) {
            n.visible = c.visible;
        }
        *self == normalized
    }
}

#[cfg(test)]
#[path = "layers_tests.rs"]
mod tests;
