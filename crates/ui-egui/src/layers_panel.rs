//! The Show / hide panel: the design's layers (`layers.define`) as three ticked lists, so an
//! engineer can hide the building, the people, the vehicles or the floor, or whole areas and
//! PLCs, and see only the part of the plant they want to run. Categories show their sub-layers
//! under them (the building's walls, roof steel, roof sheeting and offices), PLCs end with No PLC,
//! and each list has Show all. Focus on PLC X shows only that PLC's layers and the floor they
//! stand on. Each box tells how many items it holds; what a category holds is its tooltip; a box
//! whose groups the design lacks is greyed.
//!
//! The ribbon button (`layers.list`) opens it and it stays open until closed, following the
//! design. A click runs `layers.visibility`: one undo step, saved with the design, and only a
//! view change. `ui.layers {action: list|show|hide|only|all, by?, name?}` does the same over the
//! control channel.

use serde_json::{Value, json};
use solidcraft_ui_text::{format, tr};

use crate::SolveApp;
use crate::ui_kit::{self, BackingTooltipExt as _};

/// At most this many areas show their list unfolded when the panel first opens.
const AREAS_OPEN: usize = 8;

/// The open panel: the last `layers.list` answer and what the last click was refused for.
pub struct LayersPanel {
    /// The session revision the list was read at.
    pub revision: u64,
    pub list: Result<Value, String>,
    pub error: Option<String>,
}

fn read(app: &mut SolveApp) -> Result<Value, String> {
    app.session.execute("layers.list", &json!({})).map_err(|e| e.to_string())
}

/// Open the panel (or keep it open).
pub fn open(app: &mut SolveApp) {
    let list = read(app);
    app.layers_panel = Some(LayersPanel { revision: app.session.revision, list, error: None });
}

fn strings(v: &Value) -> Vec<&str> {
    v.as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default()
}

fn rows<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn number(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap_or(0)
}

/// A box's label: its name and how many items (else layers) it holds.
fn label(name: &str, row: &Value) -> String {
    match (number(row, "items"), number(row, "layers")) {
        (0, 0) => name.to_string(),
        (0, layers) => format!("{name} ({layers})"),
        (items, _) => format!("{name} ({items})"),
    }
}

/// A box's tooltip: what it holds, its counts and what of it the design lacks.
fn tooltip(row: &Value, what: Option<&str>) -> String {
    let (layers, items, missing) = (number(row, "layers").to_string(), number(row, "items").to_string(), number(row, "missing"));
    let mut text = format("layers.counts", &[("layers", layers.as_str()), ("items", items.as_str())]);
    if let Some(what) = what.filter(|w| !w.is_empty()) {
        text = format!("{what}\n{text}");
    }
    if missing > 0 {
        text.push('\n');
        text.push_str(&format("layers.missing", &[("count", missing.to_string().as_str())]));
    }
    text
}

/// A ticked box for `by` + `name`; returns the action its click asks for.
fn tick(ui: &mut egui::Ui, by: &str, name: &str, text: &str, hint: &str, hidden: &[&str], greyed: bool) -> Option<Value> {
    let mut on = !hidden.contains(&name);
    let r = ui.add_enabled_ui(!greyed, |ui| ui_kit::checkbox(ui, text, &mut on)).inner;
    solidcraft_ui_registry::publish_target(&format!("layers:{by}:{name}"), r.rect);
    let r = if greyed { r.backing_on_disabled_hover_text(hint) } else { r.backing_on_hover_text(hint) };
    r.changed().then(|| json!({"action": if on { "show" } else { "hide" }, "by": by, "name": name}))
}

fn show_all(ui: &mut egui::Ui, key: &str, actions: Vec<Value>, out: &mut Vec<Value>) {
    let r = ui_kit::icon_label_button(ui, tr("layers.show_all"), "eye", !actions.is_empty(), false);
    solidcraft_ui_registry::publish_target(&format!("layers:show_all:{key}"), r.rect);
    if r.clicked() {
        out.extend(actions);
    }
}

fn show_each(by: &str, names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| json!({"action": "show", "by": by, "name": n})).collect()
}

/// The panel's lists; the actions its clicks ask for go to `out`.
fn body(ui: &mut egui::Ui, v: &Value, out: &mut Vec<Value>) {
    let hidden = &v["state"]["hidden"];
    let (h_category, h_area, h_plc, h_layer) =
        (strings(&hidden["category"]), strings(&hidden["area"]), strings(&hidden["plc"]), strings(&hidden["layer"]));
    let layers = rows(v, "layers");
    if layers.is_empty() {
        ui_kit::text(ui, tr("layers.none"), ui_kit::Text::Note("layers_none"));
        return;
    }
    let everything = !(h_category.is_empty() && h_area.is_empty() && h_plc.is_empty() && h_layer.is_empty());
    let r = ui_kit::icon_label_button(ui, tr("layers.show_everything"), "eye", everything, false);
    solidcraft_ui_registry::publish_target("layers:all", r.rect);
    if r.clicked() {
        out.push(json!({"action": "all"}));
    }
    let categories = rows(v, "categories");
    ui_kit::section_count(ui, "sc_layers_categories", tr("layers.categories"), true, Some(categories.len()), |ui| {
        let mut again = show_each("category", &h_category);
        again.extend(show_each("layer", &h_layer));
        show_all(ui, "category", again, out);
        for c in categories {
            let name = c["name"].as_str().unwrap_or_default();
            let greyed = number(c, "missing") > 0 && number(c, "missing") == number(c, "layers");
            out.extend(tick(ui, "category", name, &label(name, c), &tooltip(c, c["what"].as_str()), &h_category, greyed));
            let subs = strings(&c["subs"]);
            if subs.is_empty() {
                continue;
            }
            ui.indent(("sc_layers_subs", name), |ui| {
                for sub in subs {
                    let of: Vec<&Value> = layers.iter().filter(|l| l["category"] == name && l["sub"] == sub).collect();
                    let Some(first) = of.first() else { continue };
                    let layer = first["name"].as_str().unwrap_or_default();
                    let items: u64 = of.iter().map(|l| number(l, "count")).sum();
                    let missing = of.iter().all(|l| l["missing"] == true);
                    let row = json!({"layers": of.len(), "items": items, "missing": of.iter().filter(|l| l["missing"] == true).count()});
                    // Several layers of one sub-layer (split by area) tick together.
                    let names: Vec<&str> = of.iter().filter_map(|l| l["name"].as_str()).collect();
                    let all_shown = names.iter().all(|n| !h_layer.contains(n));
                    let unticked = [layer];
                    let hidden_here: &[&str] = if all_shown { &[] } else { &unticked };
                    if let Some(a) = tick(ui, "layer", layer, &label(sub, &row), &tooltip(&row, None), hidden_here, missing) {
                        let action = a["action"].clone();
                        out.extend(names.iter().map(|n| json!({"action": action, "by": "layer", "name": n})));
                    }
                }
            });
        }
    });
    let areas = rows(v, "areas");
    if !areas.is_empty() {
        // A long list of areas starts folded, so the PLCs below it stay in view.
        let open = areas.len() <= AREAS_OPEN;
        ui_kit::section_count(ui, "sc_layers_areas", tr("layers.areas"), open, Some(areas.len()), |ui| {
            show_all(ui, "area", show_each("area", &h_area), out);
            for a in areas {
                let name = a["name"].as_str().unwrap_or_default();
                let run_by = a["plc"].as_str().map(|p| format("layers.run_by", &[("plc", p)]));
                let greyed = number(a, "missing") > 0 && number(a, "missing") == number(a, "layers");
                out.extend(tick(ui, "area", name, &label(name, a), &tooltip(a, run_by.as_deref()), &h_area, greyed));
            }
        });
    }
    let plcs = rows(v, "plcs");
    let no_plc = &v["no_plc"];
    ui_kit::section_count(ui, "sc_layers_plcs", tr("layers.plcs"), true, Some(plcs.len()), |ui| {
        show_all(ui, "plc", show_each("plc", &h_plc), out);
        for p in plcs {
            let id = p["id"].as_str().unwrap_or_default();
            let mut name = format("layers.plc", &[("plc", id)]);
            if let Some(title) = p["title"].as_str().filter(|t| !t.is_empty()) {
                name = format!("{name} - {title}");
            }
            let greyed = number(p, "missing") > 0 && number(p, "missing") == number(p, "layers");
            out.extend(tick(ui, "plc", id, &label(&name, p), &tooltip(p, None), &h_plc, greyed));
        }
        if number(no_plc, "layers") > 0 {
            let greyed = number(no_plc, "missing") == number(no_plc, "layers");
            let name = tr("layers.no_plc");
            out.extend(tick(ui, "plc", "none", &label(name, no_plc), &tooltip(no_plc, None), &h_plc, greyed));
        }
        ui.horizontal_wrapped(|ui| {
            for p in plcs {
                let id = p["id"].as_str().unwrap_or_default();
                let text = format("layers.focus", &[("plc", id)]);
                let r = ui_kit::icon_label_button(ui, &text, "eye", number(p, "layers") > 0, false)
                    .backing_on_hover_text(format("layers.focus_help", &[("plc", id)]));
                solidcraft_ui_registry::publish_target(&format!("layers:focus:{id}"), r.rect);
                if r.clicked() {
                    out.push(json!({"action": "only", "by": "plc", "name": id}));
                }
            }
        });
    });
}

/// Draw the panel when it is open. Called once per frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut panel) = app.layers_panel.take() else { return };
    if panel.revision != app.session.revision {
        panel.revision = app.session.revision;
        panel.list = read(app);
    }
    let mut actions: Vec<Value> = Vec::new();
    let title = tr("layers.title");
    let (pivot, at) = crate::shell::floating_editor_anchor(app, ctx);
    let closed = ui_kit::Window::new(egui::Id::unique("sc_layers_panel"), "eye", title)
        .placed(pivot, at)
        .keep_open_on_escape()
        .page_rows(32.0)
        .show_body(ctx, |ui| {
            if let Some(e) = &panel.error {
                ui_kit::text(ui, e, ui_kit::Text::Error("layers_error"));
            }
            match &panel.list {
                Err(e) => {
                    ui_kit::text(ui, e, ui_kit::Text::Error("layers_list_error"));
                }
                Ok(v) => body(ui, v, &mut actions),
            }
        });
    if !actions.is_empty() {
        panel.error = None;
        for a in actions {
            if let Err(e) = app.run("layers.visibility", a) {
                panel.error = Some(e);
                break;
            }
        }
        ctx.request_repaint();
    }
    if closed {
        return;
    }
    app.layers_panel = Some(panel);
}

/// `ui.layers {action: list|show|hide|only|all, by?, name?}`: what the panel shows, or a click
/// on it (`layers.visibility`). Answers as `layers.list`.
pub(crate) fn control(app: &mut SolveApp, p: &Value) -> Result<Value, String> {
    let action = p.get("action").and_then(Value::as_str).unwrap_or("list");
    if let Some(key) = p.as_object().and_then(|o| o.keys().find(|k| !["action", "by", "name"].contains(&k.as_str()))) {
        return Err(format!("ui.layers takes action, by and name (not {key})"));
    }
    if action == "list" {
        return read(app);
    }
    app.run("layers.visibility", p.clone()).map_err(|e| format!("ui.layers: {e}"))
}

#[cfg(test)]
#[path = "layers_panel_tests.rs"]
mod tests;
