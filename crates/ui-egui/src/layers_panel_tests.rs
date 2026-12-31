use serde_json::{Value, json};

use crate::scenario::Harness;

/// A small site with its layers: people, a tank farm's equipment run by PLC TF and the water
/// area's equipment run by PLC WT, and water pipework no PLC runs (not built yet).
fn site() -> Harness {
    let mut h = Harness::new();
    h.app.home.open = false;
    for name in ["People", "Tank farm equipment", "Water equipment"] {
        h.app.run("component.create", json!({"name": name, "parent": "root", "activate": false})).unwrap();
    }
    h.app
        .run(
            "layers.define",
            json!({
                "focus": {"keep": ["Floor"]},
                "categories": [
                    {"name": "People", "what": "operators and visitors"},
                    {"name": "Equipment", "byArea": true, "plc": true},
                    {"name": "Pipework and services", "byArea": true, "plc": true}
                ],
                "areas": [{"name": "Tank farm", "plc": "TF"}, {"name": "Water", "plc": "WT"}],
                "plcs": [{"id": "TF", "title": "Tank farm"}, {"id": "WT"}],
                "layers": [
                    {"name": "People", "category": "People", "group": "People", "count": 12},
                    {"name": "Equipment - Tank farm - PLC TF", "category": "Equipment", "area": "Tank farm", "plc": "TF", "group": "Tank farm equipment", "kind": "component"},
                    {"name": "Equipment - Water - PLC WT", "category": "Equipment", "area": "Water", "plc": "WT", "group": "Water equipment", "kind": "component"},
                    {"name": "Pipework and services - Water", "category": "Pipework and services", "area": "Water", "group": "Water pipework"}
                ]
            }),
        )
        .unwrap();
    h
}

fn click(h: &mut Harness, handle: &str) {
    let at = solidcraft_ui_registry::handle_at(handle).unwrap_or_else(|| panic!("{handle} is not drawn"));
    h.step(&json!({"click": [at.x, at.y]})).unwrap();
    h.frames(2);
}

fn hidden(h: &Harness, by: &str) -> Vec<String> {
    let s = &h.app.session.doc.layers.state.hidden;
    match by {
        "category" => s.category.clone(),
        "area" => s.area.clone(),
        "plc" => s.plc.clone(),
        _ => s.layer.clone(),
    }
}

#[test]
fn the_ribbon_button_opens_a_panel_that_focuses_on_a_plc_and_shows_all_again() {
    let mut h = site();
    h.step(&json!({"start": "layers.list"})).unwrap();
    h.frames(2);
    assert!(h.app.layers_panel.is_some(), "the button opens the panel");
    for handle in ["layers:category:People", "layers:area:Water", "layers:plc:TF", "layers:plc:none", "layers:focus:TF", "layers:all"] {
        assert!(solidcraft_ui_registry::handle_at(handle).is_some(), "{handle} is drawn");
    }
    click(&mut h, "layers:focus:TF");
    assert_eq!(hidden(&h, "plc"), ["WT", "none"]);
    assert_eq!(hidden(&h, "category"), ["People"]);
    // The boxes follow: unticking a ticked area hides it, ticking People shows them again.
    click(&mut h, "layers:area:Water");
    assert_eq!(hidden(&h, "area"), ["Water"]);
    click(&mut h, "layers:category:People");
    assert!(hidden(&h, "category").is_empty());
    click(&mut h, "layers:all");
    assert!(h.app.session.doc.layers.state.is_empty());
    assert!(h.app.session.visibility.hidden_occurrences.is_empty());
    assert!(h.app.layers_panel.is_some(), "the panel stays open");
    // Each click was one undo step.
    h.app.run("edit.undo", json!({})).unwrap();
    assert_eq!(hidden(&h, "area"), ["Water"]);
}

#[test]
fn ui_layers_lists_and_changes_what_is_shown() {
    let mut h = site();
    let r = h.call("ui.layers", json!({"action": "list"}));
    assert_eq!(r["ok"], true, "{r}");
    let layers = r["result"]["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 4);
    let missing: Vec<&Value> = layers.iter().filter(|l| l["missing"] == true).collect();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0]["group"], "Water pipework");
    let r = h.call("ui.layers", json!({"action": "only", "by": "plc", "name": "TF"}));
    assert_eq!(r["ok"], true, "{r}");
    let shown: Vec<&str> =
        r["result"]["layers"].as_array().unwrap().iter().filter(|l| l["visible"] == true).filter_map(|l| l["name"].as_str()).collect();
    assert_eq!(shown, ["Equipment - Tank farm - PLC TF"]);
    let r = h.call("ui.layers", json!({"action": "hide", "by": "plc", "name": "XX"}));
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("TF, WT, none"), "the error lists the PLCs: {r}");
    let r = h.call("ui.layers", json!({"action": "all", "colour": "red"}));
    assert!(r["error"].as_str().unwrap().contains("not colour"), "{r}");
    assert_eq!(h.call("ui.layers", json!({"action": "all"}))["result"]["state"]["hidden"]["plc"], json!([]));
    // A list is the default, and the panel shows the same answer.
    assert_eq!(h.call("ui.layers", json!({}))["result"]["layers"].as_array().map(Vec::len), Some(4));
}

#[test]
fn a_design_without_layers_says_so() {
    let mut h = Harness::new();
    h.app.home.open = false;
    h.step(&json!({"start": "layers.list"})).unwrap();
    h.frames(2);
    let panel = h.app.layers_panel.as_ref().expect("the panel opens");
    assert_eq!(panel.list.as_ref().ok().and_then(|v| v["layers"].as_array().map(Vec::len)), Some(0));
    assert!(solidcraft_ui_registry::handle_at("layers:all").is_none(), "nothing to tick");
}
