use std::sync::Arc;

use serde_json::{Value, json};
use solidcraft_doc::canvas::base64_encode;

use crate::Session;

fn png(w: u32, h: u32) -> String {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    b.extend(w.to_be_bytes());
    b.extend(h.to_be_bytes());
    b.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    base64_encode(&b)
}

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A small site: the floor logo, people, a tank farm's equipment and pipework, and the water
/// area's equipment with a pump placed inside it. Its water pipework is not built yet.
fn site() -> Session {
    let mut s = Session::default();
    for name in ["People", "Tank farm equipment", "Tank farm pipework", "Water equipment"] {
        run(&mut s, "component.create", json!({"name": name, "parent": "root", "activate": false}));
    }
    run(&mut s, "component.create", json!({"name": "Pump P1", "parent": "Water equipment", "activate": false}));
    run(&mut s, "canvas.insert", json!({"data": png(40, 20), "plane": "XY", "name": "Floor logo", "width": 20}));
    s
}

/// The name of the placement of the component `name`.
fn placement(s: &Session, name: &str) -> String {
    let id = s.doc.components.iter().find(|c| c.name == name).map(|c| c.id).unwrap();
    s.doc.occurrences.iter().find(|o| o.component == id).map(|o| o.name.clone()).unwrap()
}

/// The placement path of the component `name`.
fn path(s: &Session, name: &str) -> Vec<u64> {
    let component = |name: &str| s.doc.components.iter().find(|c| c.name == name).map(|c| c.id).unwrap();
    let mut out = Vec::new();
    let mut id = component(name);
    while let Some(o) = s.doc.occurrences.iter().find(|o| o.component == id) {
        out.insert(0, o.id);
        if o.parent == 0 {
            break;
        }
        id = o.parent;
    }
    out
}

fn definition(s: &Session) -> Value {
    json!({
        "$comment": "a test site", "version": "1.0", "model": "Test site", "focus": {"keep": ["Floor"], "why": "what they stand on"},
        "categories": [
            {"id": "floor", "name": "Floor", "byArea": false, "plc": false, "layers": 1},
            {"name": "People"},
            {"name": "Equipment", "byArea": true, "plc": true, "what": "tanks, pumps and machines"},
            {"name": "Pipework and services", "byArea": true, "plc": true}
        ],
        "areas": [{"name": "Tank farm", "plc": "TF", "plcFrom": "tags"}, {"name": "Water", "plc": "WT"}],
        "plcs": [{"id": "TF", "title": "Tank farm", "layers": 2}, {"id": "WT", "title": null}],
        "plcData": {"TF01": "TF"},
        "layers": [
            {"name": "Floor", "category": "Floor", "group": "Floor logo", "kind": "canvas"},
            {"name": "People", "category": "People", "group": "People", "kind": "mesh", "count": 12, "triangles": 900, "from": "scene"},
            {"name": "Equipment - Tank farm - PLC TF", "category": "Equipment", "area": "Tank farm", "plc": "TF", "group": "Tank farm equipment", "kind": "mesh", "items": ["TF01", "TF02"]},
            {"name": "Pipework and services - Tank farm - PLC TF", "category": "Pipework and services", "area": "Tank farm", "plc": "TF", "group": "Tank farm pipework", "kind": "component"},
            {"name": "Equipment - Water - PLC WT", "category": "Equipment", "area": "Water", "plc": "WT", "group": "Water equipment", "kind": "component"},
            {"name": "Pipework and services - Water", "category": "Pipework and services", "area": "Water", "plc": null, "group": "Water pipework", "kind": "mesh"},
            {"name": "Pumps - Water", "category": "Equipment", "area": "Water", "plc": "WT", "kind": "items", "items": [placement(s, "Pump P1")]}
        ]
    })
}

fn shown(r: &Value) -> Vec<String> {
    let mut v: Vec<String> =
        r["layers"].as_array().unwrap().iter().filter(|l| l["visible"] == true).map(|l| l["name"].as_str().unwrap().to_string()).collect();
    v.sort();
    v
}

#[test]
fn a_definition_joins_the_design_and_lists_what_it_lacks() {
    let mut s = site();
    let def = definition(&s);
    let r = run(&mut s, "layers.define", def.clone());
    assert_eq!(r, json!({"ok": true, "layers": 7, "groups": 7, "missing": ["Water pipework"]}));
    let list = run(&mut s, "layers.list", json!({}));
    assert_eq!(shown(&list).len(), 7, "everything is shown at first");
    let missing: Vec<&str> =
        list["layers"].as_array().unwrap().iter().filter(|l| l["missing"] == true).map(|l| l["name"].as_str().unwrap()).collect();
    assert_eq!(missing, ["Pipework and services - Water"]);
    assert_eq!(list["no_plc"], json!({"layers": 1, "items": 0, "missing": 1}), "the water pipework has no PLC");
    let equipment = list["categories"].as_array().unwrap().iter().find(|c| c["name"] == "Equipment").unwrap();
    assert_eq!(
        (equipment["layers"].as_u64(), equipment["items"].as_u64(), equipment["what"].as_str()),
        (Some(3), Some(3), Some("tanks, pumps and machines"))
    );
    let tf = list["plcs"].as_array().unwrap().iter().find(|p| p["id"] == "TF").unwrap();
    assert_eq!((tf["title"].as_str(), tf["layers"].as_u64()), (Some("Tank farm"), Some(2)));
    assert_eq!(list["keep"], json!(["Floor"]));
    assert_eq!(s.doc.layers.layers[2].items, Vec::<String>::new(), "a mesh layer keeps its count, not its item names");
    // The definition is one undo step, and defining it again changes nothing.
    let doc = s.doc.clone();
    run(&mut s, "layers.define", def);
    assert!(Arc::ptr_eq(&doc, &s.doc));
    run(&mut s, "edit.undo", json!({}));
    assert!(s.doc.layers.is_empty());
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(s.doc.layers.layers.len(), 7);
}

#[test]
fn focus_on_a_plc_hides_the_rest_and_show_all_brings_it_back() {
    let mut s = site();
    let def = definition(&s);
    run(&mut s, "layers.define", def);
    let r = run(&mut s, "layers.visibility", json!({"action": "only", "by": "plc", "name": "TF"}));
    assert_eq!(shown(&r), ["Equipment - Tank farm - PLC TF", "Floor", "Pipework and services - Tank farm - PLC TF"]);
    assert_eq!(r["state"]["hidden"], json!({"category": ["People"], "area": [], "plc": ["WT", "none"], "layer": []}));
    let hidden = &s.visibility.hidden_occurrences;
    for name in ["People", "Water equipment", "Pump P1"] {
        assert!(hidden.contains(&path(&s, name)), "{name} is hidden: {hidden:?}");
    }
    for name in ["Tank farm equipment", "Tank farm pipework"] {
        assert!(!hidden.contains(&path(&s, name)), "{name} stays shown");
    }
    assert!(s.doc.canvases[0].visible, "the floor stays");
    // Hiding the floor hides its canvas: a view change, with nothing to evaluate.
    let before = s.doc.clone();
    run(&mut s, "layers.visibility", json!({"action": "hide", "by": "category", "name": "Floor"}));
    assert!(!s.doc.canvases[0].visible);
    assert!(s.doc.differs_only_in_layers(&before));
    // A placement hidden in the browser keeps its own state.
    let pipework = path(&s, "Tank farm pipework");
    run(&mut s, "browser.visibility", json!({"visible": false, "paths": [pipework]}));
    let r = run(&mut s, "layers.visibility", json!({"action": "all"}));
    assert_eq!(shown(&r).len(), 7);
    assert_eq!(s.visibility.hidden_occurrences, [path(&s, "Tank farm pipework")], "only the browser's own hide is left");
    assert!(s.doc.canvases[0].visible);
    assert!(s.doc.layers.state.is_empty());
    // Undo brings back the focus and the hidden floor.
    run(&mut s, "edit.undo", json!({}));
    assert!(!s.doc.canvases[0].visible && s.doc.layers.state.hidden.plc == ["WT", "none"]);
    assert!(s.visibility.hidden_occurrences.contains(&path(&s, "People")));
    // Only an area: that area's layers and the floor.
    run(&mut s, "layers.visibility", json!({"action": "all"}));
    let r = run(&mut s, "layers.visibility", json!({"action": "only", "by": "area", "name": "Water"}));
    assert_eq!(shown(&r), ["Equipment - Water - PLC WT", "Floor", "Pipework and services - Water", "Pumps - Water"]);
    // By layer: the roof-sheeting kind of cutaway, one layer off.
    run(&mut s, "layers.visibility", json!({"action": "all"}));
    let r = run(&mut s, "layers.visibility", json!({"action": "hide", "by": "layer", "name": "Pumps - Water"}));
    assert_eq!(shown(&r).len(), 6);
    assert!(
        s.visibility.hidden_occurrences.contains(&path(&s, "Pump P1")) && !s.visibility.hidden_occurrences.contains(&path(&s, "Water equipment"))
    );
}

#[test]
fn a_group_built_after_its_layer_was_hidden_is_hidden_when_defined() {
    let mut s = site();
    let def = definition(&s);
    run(&mut s, "layers.define", def);
    run(&mut s, "layers.visibility", json!({"action": "hide", "name": "Pipework and services"}));
    run(&mut s, "component.create", json!({"name": "Water pipework", "parent": "root", "activate": false}));
    let r = run(
        &mut s,
        "layers.define",
        json!({"layers": [{"name": "Pipework and services - Water", "category": "Pipework and services", "area": "Water", "group": "Water pipework", "kind": "mesh"}]}),
    );
    assert_eq!(r["missing"], json!([]));
    assert_eq!(r["layers"], 7, "the group's layer was replaced");
    assert!(s.visibility.hidden_occurrences.contains(&path(&s, "Water pipework")));
}

#[test]
fn the_panel_state_is_saved_with_the_design() {
    let mut s = site();
    let def = definition(&s);
    run(&mut s, "layers.define", def);
    run(&mut s, "layers.visibility", json!({"action": "only", "by": "plc", "name": "TF"}));
    run(&mut s, "layers.visibility", json!({"action": "hide", "by": "layer", "name": "Floor"}));
    let dir = std::env::temp_dir().join(format!("solidcraft-layers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("site.sc");
    run(&mut s, "file.save", json!({"path": file.to_str().unwrap()}));
    let mut reopened = Session::default();
    run(&mut reopened, "doc.open", json!({"path": file.to_str().unwrap()}));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(reopened.doc.layers, s.doc.layers);
    assert_eq!(reopened.visibility.hidden_occurrences, s.visibility.hidden_occurrences);
    assert!(!reopened.doc.canvases[0].visible);
    let list = run(&mut reopened, "layers.list", json!({}));
    assert_eq!(shown(&list), ["Equipment - Tank farm - PLC TF", "Pipework and services - Tank farm - PLC TF"]);
    assert_eq!(list["state"]["hidden"]["layer"], json!(["Floor"]));
    run(&mut reopened, "layers.visibility", json!({"action": "all"}));
    assert!(reopened.visibility.hidden_occurrences.is_empty() && reopened.doc.canvases[0].visible);
}

#[test]
fn refused_calls_change_nothing() {
    let mut s = site();
    let def = definition(&s);
    run(&mut s, "layers.define", def);
    let doc = s.doc.clone();
    let undo = s.undo.len();
    for (p, why) in [
        (json!({"action": "toggle", "name": "People"}), "action is list, show, hide, only or all"),
        (json!({"action": "list"}), "use layers.list"),
        (json!({"action": "hide", "by": "colour", "name": "red"}), "by is category, area, plc or layer"),
        (json!({"action": "only", "by": "plc", "name": "XX"}), "the design's are TF, WT, none"),
        (json!({"action": "hide", "by": "area", "name": "Moon"}), "Tank farm, Water"),
        (json!({"action": "hide"}), "`name` is required"),
        (json!({"action": "hide", "name": 3}), "must be text"),
        (json!({}), "`action`"),
    ] {
        let e = s.execute("layers.visibility", &p).unwrap_err().to_string();
        assert!(e.contains(why), "{p}: {e}");
    }
    for (p, why) in [
        (json!({"layers": [{"name": "X", "category": "Floor", "kind": "hologram", "group": "g"}]}), "the layers"),
        (json!({"layers": [{"name": "X", "category": "Floor", "kind": "canvas"}]}), "needs its group"),
        (json!({"plcs": [{"id": "none"}]}), "No PLC"),
        (json!({"layers": "all"}), "the layers"),
    ] {
        let e = s.execute("layers.define", &p).unwrap_err().to_string();
        assert!(e.contains(why), "{p}: {e}");
    }
    assert!(Arc::ptr_eq(&doc, &s.doc));
    assert_eq!(s.undo.len(), undo);
    assert!(s.visibility.hidden_occurrences.is_empty());
}
