//! The design's layers, for the Show / hide panel: `layers.define` keeps a model builder's
//! definition (which component or canvas each layer of the building, floor, people, vehicles and
//! each area's and PLC's equipment shows), `layers.list` says what each layer shows and whether
//! it is shown, and `layers.visibility` ticks or unticks a box, focuses on one, or shows
//! everything. The rules are `solidcraft_doc::layers`'.
//!
//! A layer's group is hidden as `browser.visibility` hides a placement: every placement of a
//! component of that name (a merged mesh's insert, or a component the builder made) is hidden
//! with what it holds; a canvas of that name is hidden itself; a layer of items hides the
//! placements of those names. Only the layers whose shown state a change turns are touched, in
//! one step, so a placement hidden in the browser stays hidden. Geometry, joints and the physics
//! are untouched: it changes only what is drawn.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde_json::Value;
use solidcraft_doc::Document;
use solidcraft_doc::layers::{By, Kind, Layer, Layers, NO_PLC, State};

use super::CommandSpec;
use crate::params::{bad, str_};
use crate::schema::layers::{
    LayerAreaRow, LayerCategoryRow, LayerCount, LayerHiddenReply, LayerPlcRow, LayerRow, LayerStateReply, LayersDefineParams, LayersDefined,
    LayersListParams, LayersListed, LayersVisibilityParams,
};
use crate::schema::{TypedContract, output_schema_for};
use crate::{Result, Session};

const DEFINE_CONTRACT: TypedContract<LayersDefineParams> = TypedContract::new();
const LIST_CONTRACT: TypedContract<LayersListParams> = TypedContract::new();
const VISIBILITY_CONTRACT: TypedContract<LayersVisibilityParams> = TypedContract::new();

/// Placements looked at, at most, to find the layers' groups.
const MAX_PLACEMENTS: usize = 200_000;
/// Placement nesting followed, at most (an occurrence path's limit).
const MAX_DEPTH: usize = 64;

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("layers.define", "Define Layers", crate::checked!("layers.define", define))
        .icon("eye")
        .doc_only()
        .contract(&DEFINE_CONTRACT)
        .output(output_schema_for::<LayersDefined>)
        .params(
            "a model builder's layers.json: model?, focus?: {keep: [category]}, categories?: [{name, what?, byArea?, plc?, subs?}], \
         areas?: [{name, plc?}], plcs?: [{id, title?}], layers?: [{name, category, sub?, area?, plc?, group (the component or canvas \
         it shows; none for kind items), kind?: mesh|component|canvas|items, count?, items?}] (at most 10000). Kept in the design \
         and saved with it; a group (an items layer: its name) the design already has a layer for is replaced, the panel's state \
         is kept and the layers it hides are hidden. Never fails on a group the design lacks → ok, layers, groups, missing: [group]",
        ),
    CommandSpec::new("layers.list", "Show / Hide", crate::checked!("layers.list", list))
        .at("VIEW", "SHOW / HIDE")
        .icon("eye")
        .noundo()
        .read_only()
        .doc_only()
        .contract(&LIST_CONTRACT)
        .output(output_schema_for::<LayersListed>)
        .params(
            "(none) → categories: [{name, what, byArea, plc, subs, layers, items, missing}], areas, plcs, no_plc (the counts of No \
         PLC), keep (what Focus keeps), layers: [{name, category, sub, area, plc, group, kind, count, visible, missing}], state: \
         {hidden: {category, area, plc, layer}}. Its ribbon button opens the Show / hide panel",
        ),
    CommandSpec::new("layers.visibility", "Show or Hide Layers", crate::checked!("layers.visibility", visibility))
        .icon("eye")
        .doc_only()
        .contract(&VISIBILITY_CONTRACT)
        .output(output_schema_for::<LayersListed>)
        .params(
            "action: show|hide|only|all; by?: category|area|plc|layer (default category); name: a category's or area's name, a PLC \
         id or none (No PLC), or a layer's name (not for all). only by plc is Focus on PLC name: its layers and the focus \
         categories (the Floor); only by category, area or layer: those and the Floor; all shows everything. Saved with the \
         design, one undo step → as layers.list",
        ),
];

/// Where the layers' groups are in the design.
struct Groups {
    /// The placement paths of the components of each name, outermost first.
    components: HashMap<String, Vec<Vec<u64>>>,
    /// The placement paths of the placements of each name.
    placements: HashMap<String, Vec<Vec<u64>>>,
    /// The canvases of each name, by position in the design.
    canvases: HashMap<String, Vec<usize>>,
}

impl Groups {
    fn of(doc: &Document) -> Self {
        let names: HashMap<u64, &str> = doc.components.iter().map(|c| (c.id, c.name.as_str())).collect();
        let mut children: HashMap<u64, Vec<&solidcraft_doc::Occurrence>> = HashMap::new();
        for o in &doc.occurrences {
            children.entry(o.parent).or_default().push(o);
        }
        let mut groups = Groups { components: HashMap::new(), placements: HashMap::new(), canvases: HashMap::new() };
        let mut stack: Vec<(u64, Vec<u64>)> = vec![(0, Vec::new())];
        let mut seen = 0usize;
        'walk: while let Some((component, path)) = stack.pop() {
            for o in children.get(&component).map(Vec::as_slice).unwrap_or_default() {
                seen += 1;
                if seen > MAX_PLACEMENTS {
                    break 'walk;
                }
                let mut at = path.clone();
                at.push(o.id);
                if let Some(name) = names.get(&o.component) {
                    groups.components.entry((*name).to_string()).or_default().push(at.clone());
                }
                groups.placements.entry(o.name.clone()).or_default().push(at.clone());
                if at.len() < MAX_DEPTH {
                    stack.push((o.component, at));
                }
            }
        }
        for (i, c) in doc.canvases.iter().enumerate() {
            groups.canvases.entry(c.name.clone()).or_default().push(i);
        }
        groups
    }

    /// The placements a layer shows (its group's, or its items').
    fn paths<'a>(&'a self, layer: &'a Layer) -> Vec<&'a Vec<u64>> {
        match (layer.kind, &layer.group) {
            (Kind::Mesh | Kind::Component, Some(g)) => self.components.get(g).map(|p| p.iter().collect()).unwrap_or_default(),
            (Kind::Items, _) => layer.items.iter().filter_map(|n| self.placements.get(n)).flatten().collect(),
            _ => Vec::new(),
        }
    }

    fn canvases_of(&self, layer: &Layer) -> &[usize] {
        match (layer.kind, &layer.group) {
            (Kind::Canvas, Some(g)) => self.canvases.get(g).map(Vec::as_slice).unwrap_or_default(),
            _ => &[],
        }
    }

    /// Nothing the layer shows is in the design.
    fn missing(&self, layer: &Layer) -> bool {
        self.paths(layer).is_empty() && self.canvases_of(layer).is_empty()
    }
}

/// Hide or show what the layers whose shown state differs between `before` and `after` show
/// (where a placement is in a layer hidden and one shown, it is hidden). Returns how many layers
/// changed.
fn apply(s: &mut Session, layers: &Layers, groups: &Groups, before: &State, after: &State) -> usize {
    let mut changed = 0;
    let mut hide: Vec<&Vec<u64>> = Vec::new();
    let mut show: HashSet<&Vec<u64>> = HashSet::new();
    let mut canvases: Vec<(usize, bool)> = Vec::new();
    for ((layer, was), now) in layers.layers.iter().zip(layers.shown(before)).zip(layers.shown(after)) {
        if was == now {
            continue;
        }
        changed += 1;
        for path in groups.paths(layer) {
            if now {
                show.insert(path);
            } else {
                hide.push(path);
            }
        }
        canvases.extend(groups.canvases_of(layer).iter().map(|i| (*i, now)));
    }
    if !hide.is_empty() || !show.is_empty() {
        let hiding: HashSet<&Vec<u64>> = hide.iter().copied().collect();
        let hidden = &mut s.visibility.hidden_occurrences;
        hidden.retain(|p| !show.contains(p) && !hiding.contains(p));
        let mut added = HashSet::new();
        hidden.extend(hide.into_iter().filter(|p| added.insert(*p)).cloned());
    }
    canvases.retain(|(i, shown)| s.doc.canvases.get(*i).is_some_and(|c| c.visible != *shown));
    if !canvases.is_empty() {
        let doc = s.doc_mut();
        for (i, shown) in canvases {
            if let Some(c) = doc.canvases.get_mut(i) {
                c.visible = shown;
            }
        }
    }
    changed
}

fn reply(cmd: &str, reply: impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(reply).map_err(|e| bad(cmd, e.to_string()))
}

fn define(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "layers.define";
    let mut given: Layers = serde_json::from_value(p.clone()).map_err(|e| bad(cmd, format!("the layers: {e}")))?;
    // The panel's state is the design's, never a definition's.
    given.state = State::default();
    given.check().map_err(|e| bad(cmd, e))?;
    let mut layers = s.doc.layers.clone();
    layers.define(given);
    layers.check().map_err(|e| bad(cmd, e))?;
    let groups = Groups::of(&s.doc);
    // A group inserted after the panel hid its layer is hidden too.
    apply(s, &layers, &groups, &State::default(), &layers.state);
    let missing: BTreeSet<String> =
        layers.layers.iter().filter(|l| groups.missing(l)).map(|l| l.group.clone().unwrap_or_else(|| l.name.clone())).collect();
    let distinct: BTreeSet<(bool, &str)> = layers.layers.iter().map(|l| l.group.as_deref().map_or((false, l.name.as_str()), |g| (true, g))).collect();
    let defined = LayersDefined {
        ok: true,
        layers: layers.layers.len(),
        groups: distinct.len(),
        missing: missing.into_iter().collect(),
        param_warnings: Vec::new(),
    };
    if s.doc.layers != layers {
        s.doc_mut().layers = layers;
    }
    reply(cmd, defined)
}

/// The Show / hide panel's content.
fn listed(s: &Session) -> LayersListed {
    let layers = &s.doc.layers;
    let groups = Groups::of(&s.doc);
    let missing: Vec<bool> = layers.layers.iter().map(|l| groups.missing(l)).collect();
    let items = |l: &Layer| if l.kind == Kind::Items { l.items.len() as u64 } else { l.count.unwrap_or(0) };
    let plc_category = |l: &Layer| layers.categories.iter().any(|c| c.name == l.category && c.plc);
    let count = |pick: &dyn Fn(&Layer) -> bool| {
        let mut n = LayerCount::default();
        for (l, missing) in layers.layers.iter().zip(&missing) {
            if pick(l) {
                n.layers += 1;
                n.items += items(l);
                n.missing += usize::from(*missing);
            }
        }
        n
    };
    let categories = layers
        .names(By::Category)
        .into_iter()
        .map(|name| {
            let def = layers.categories.iter().find(|c| c.name == name);
            LayerCategoryRow {
                what: def.and_then(|c| c.what.clone()),
                by_area: def.is_some_and(|c| c.by_area),
                plc: def.is_some_and(|c| c.plc),
                subs: def.map(|c| c.subs.clone()).unwrap_or_default(),
                count: count(&|l| l.category == name),
                name,
            }
        })
        .collect();
    let areas = layers
        .names(By::Area)
        .into_iter()
        .map(|name| LayerAreaRow {
            plc: layers.areas.iter().find(|a| a.name == name).and_then(|a| a.plc.clone()),
            count: count(&|l| l.area.as_deref() == Some(name.as_str())),
            name,
        })
        .collect();
    let plcs = layers
        .names(By::Plc)
        .into_iter()
        .filter(|id| id != NO_PLC)
        .map(|id| LayerPlcRow {
            title: layers.plcs.iter().find(|p| p.id == id).and_then(|p| p.title.clone()),
            count: count(&|l| plc_category(l) && l.plc.as_deref() == Some(id.as_str())),
            id,
        })
        .collect();
    let rows = layers
        .layers
        .iter()
        .zip(&missing)
        .zip(layers.shown(&layers.state))
        .map(|((l, missing), visible)| LayerRow {
            name: l.name.clone(),
            category: l.category.clone(),
            sub: l.sub.clone(),
            area: l.area.clone(),
            plc: l.plc.clone(),
            group: l.group.clone(),
            kind: match l.kind {
                Kind::Mesh => "mesh",
                Kind::Component => "component",
                Kind::Canvas => "canvas",
                Kind::Items => "items",
            }
            .to_string(),
            count: items(l),
            visible,
            missing: *missing,
        })
        .collect();
    let h = &layers.state.hidden;
    LayersListed {
        categories,
        areas,
        plcs,
        no_plc: count(&|l| plc_category(l) && l.plc.is_none()),
        keep: layers.focus.keep.clone(),
        layers: rows,
        state: LayerStateReply {
            hidden: LayerHiddenReply { category: h.category.clone(), area: h.area.clone(), plc: h.plc.clone(), layer: h.layer.clone() },
        },
        param_warnings: Vec::new(),
    }
}

fn list(s: &mut Session, _p: &Value) -> Result<Value> {
    reply("layers.list", listed(s))
}

fn visibility(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "layers.visibility";
    let action = str_(p, "action").ok_or_else(|| bad(cmd, "`action` is show, hide, only or all"))?;
    if action == "list" {
        return Err(bad(cmd, "to list the layers, use layers.list"));
    }
    for key in ["by", "name"] {
        if p.get(key).is_some_and(|v| !v.is_null() && !v.is_string()) {
            return Err(bad(cmd, format!("`{key}` must be text")));
        }
    }
    let after = s.doc.layers.act(action, str_(p, "by"), str_(p, "name")).map_err(|e| bad(cmd, e))?;
    if after != s.doc.layers.state {
        let layers = s.doc.layers.clone();
        let groups = Groups::of(&s.doc);
        apply(s, &layers, &groups, &layers.state, &after);
        s.doc_mut().layers.state = after;
    }
    reply(cmd, listed(s))
}

#[cfg(test)]
#[path = "layers_tests.rs"]
mod tests;
