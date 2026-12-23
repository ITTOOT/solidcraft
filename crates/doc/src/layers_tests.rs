use serde_json::json;

use super::*;

/// A small site laid out as the model builders lay one out: Building with sub-layers, the floor,
/// people, and equipment and pipework by area and PLC (one pipework layer has no PLC).
fn site() -> Layers {
    serde_json::from_value(json!({
        "version": "1.0", "model": "Test site", "focus": {"keep": ["Floor"], "why": "the floor they stand on"},
        "categories": [
            {"id": "building", "name": "Building", "what": "walls and roof", "byArea": false, "plc": false,
             "subs": ["Walls, columns and doors", "Roof steel", "Roof sheeting"]},
            {"id": "floor", "name": "Floor", "byArea": false, "plc": false},
            {"id": "people", "name": "People", "byArea": false, "plc": false},
            {"id": "equipment", "name": "Equipment", "byArea": true, "plc": true},
            {"id": "pipework", "name": "Pipework and services", "byArea": true, "plc": true}
        ],
        "areas": [{"name": "Site", "plc": "PL"}, {"name": "Tank farm", "plc": "TF"}, {"name": "Water", "plc": null}],
        "plcs": [{"id": "PL", "title": null}, {"id": "TF", "title": "Tank farm"}, {"id": "WF"}, {"id": "WT"}],
        "plcData": {"TF01": "TF"},
        "layers": [
            {"name": "Building - Roof steel", "category": "Building", "sub": "Roof steel", "group": "Test site Building - Roof steel", "kind": "mesh", "count": 74, "items": ["S1", "S2"]},
            {"name": "Building - Roof sheeting", "category": "Building", "sub": "Roof sheeting", "group": "Test site Building - Roof sheeting", "kind": "mesh", "triangles": 33136},
            {"name": "Floor", "category": "Floor", "group": "IT-TO-OT floor logo", "kind": "canvas"},
            {"name": "People", "category": "People", "group": "Test site People", "kind": "mesh"},
            {"name": "Equipment - Tank farm - PLC TF", "category": "Equipment", "area": "Tank farm", "plc": "TF", "group": "Test site Equipment - Tank farm - PLC TF", "kind": "mesh", "items": ["TF01", "TF02", "Walkway"]},
            {"name": "Equipment - Site - PLC PL", "category": "Equipment", "area": "Site", "plc": "PL", "group": "Test site Equipment - Site - PLC PL", "kind": "mesh"},
            {"name": "Pipework and services - Site - PLC TF", "category": "Pipework and services", "area": "Site", "plc": "TF", "group": "Test site Pipework and services - Site - PLC TF", "kind": "mesh"},
            {"name": "Pipework and services - Tank farm - PLC TF", "category": "Pipework and services", "area": "Tank farm", "plc": "TF", "group": "Test site Pipework and services - Tank farm - PLC TF", "kind": "mesh"},
            {"name": "Equipment - Water - PLC WF", "category": "Equipment", "area": "Water", "plc": "WF", "group": "Test site Equipment - Water - PLC WF", "kind": "mesh"},
            {"name": "Equipment - Water - PLC WT", "category": "Equipment", "area": "Water", "plc": "WT", "group": "Tank T2", "kind": "component", "from": "include"},
            {"name": "Pipework and services - Water", "category": "Pipework and services", "area": "Water", "plc": null, "group": "Test site Pipework and services - Water", "kind": "mesh"}
        ]
    }))
    .unwrap()
}

fn shown(l: &Layers, state: &State) -> Vec<String> {
    let mut v: Vec<String> = l.layers.iter().filter(|x| l.visible_in(x, state)).map(|x| x.name.clone()).collect();
    v.sort();
    v
}

/// The model builders' reference cases (their `test/layers.test.mjs`): the same states show the
/// same layers here.
#[test]
fn the_panel_rules_give_the_reference_answers() {
    let mut l = Layers::default();
    l.define(site());
    l.check().unwrap();
    let focus = l.act("only", Some("plc"), Some("TF")).unwrap();
    assert_eq!(
        shown(&l, &focus),
        ["Equipment - Tank farm - PLC TF", "Floor", "Pipework and services - Site - PLC TF", "Pipework and services - Tank farm - PLC TF"],
        "Focus on PLC TF: its layers and the floor"
    );
    assert_eq!(focus.hidden.plc, ["PL", "WF", "WT", NO_PLC]);
    let one_by_one: Vec<bool> = l.layers.iter().map(|x| l.visible_in(x, &focus)).collect();
    assert_eq!(l.shown(&focus), one_by_one, "all layers at once give the same answers");
    assert_eq!(focus.hidden.category, ["Building", "People"], "the categories without PLCs, but the floor");
    let no_people = l.act("hide", Some("category"), Some("People")).unwrap();
    assert!(!shown(&l, &no_people).contains(&"People".to_string()) && shown(&l, &no_people).contains(&"Floor".to_string()));
    let again = Layers { state: no_people, ..l.clone() };
    assert!(shown(&again, &again.act("show", None, Some("People")).unwrap()).contains(&"People".to_string()), "by defaults to category");
    let cut = l.act("hide", Some("layer"), Some("Building - Roof sheeting")).unwrap();
    let cut = shown(&l, &cut);
    assert!(!cut.contains(&"Building - Roof sheeting".to_string()) && cut.contains(&"Building - Roof steel".to_string()), "the cutaway");
    let area = l.act("only", Some("area"), Some("Water")).unwrap();
    assert_eq!(shown(&l, &area), ["Equipment - Water - PLC WF", "Equipment - Water - PLC WT", "Floor", "Pipework and services - Water"]);
    let focused = Layers { state: focus, ..l.clone() };
    assert_eq!(focused.act("all", Some("colour"), None).unwrap(), State::default(), "all shows everything, whatever else it says");
    assert_eq!(shown(&l, &State::default()).len(), l.layers.len());
    let only_category = l.act("only", None, Some("Equipment")).unwrap();
    assert_eq!(only_category.hidden.category, ["Building", "People", "Pipework and services"], "the floor stays");
    let only_layer = l.act("only", Some("layer"), Some("People")).unwrap();
    assert_eq!(shown(&l, &only_layer), ["Floor", "People"]);
    // No PLC hides the pipework no PLC is named for, and only that.
    let no_plc = l.act("hide", Some("plc"), Some(NO_PLC)).unwrap();
    assert_eq!(shown(&l, &no_plc).len(), l.layers.len() - 1);
    assert!(!shown(&l, &no_plc).contains(&"Pipework and services - Water".to_string()));
}

#[test]
fn panel_actions_refuse_what_the_definition_does_not_have() {
    let mut l = Layers::default();
    l.define(site());
    let e = l.act("hide", Some("colour"), Some("x")).unwrap_err();
    assert!(e.contains("by is category, area, plc or layer"), "{e}");
    let e = l.act("toggle", Some("plc"), Some("TF")).unwrap_err();
    assert!(e.contains("action is list, show, hide, only or all"), "{e}");
    let e = l.act("hide", Some("plc"), Some("XX")).unwrap_err();
    assert!(e.contains("no plc named XX") && e.contains("PL, TF, WF, WT, none"), "the error lists the names: {e}");
    assert!(l.act("only", Some("plc"), None).unwrap_err().contains("`name` is required"));
    // Hiding twice keeps one entry; showing what is shown changes nothing.
    let once = l.act("hide", Some("area"), Some("Water")).unwrap();
    let twice = Layers { state: once.clone(), ..l.clone() }.act("hide", Some("area"), Some("Water")).unwrap();
    assert_eq!(once, twice);
    assert_eq!(l.act("show", Some("area"), Some("Water")).unwrap(), State::default());
}

#[test]
fn a_later_definition_replaces_its_groups_and_keeps_the_state() {
    let mut l = Layers::default();
    l.define(site());
    l.state = l.act("hide", Some("category"), Some("People")).unwrap();
    let steel = l.layers.iter().find(|x| x.sub.as_deref() == Some("Roof steel")).unwrap();
    assert_eq!((steel.count, steel.items.len()), (Some(74), 0), "a mesh layer keeps its count, not its items");
    let tf = l.layers.iter().find(|x| x.name == "Equipment - Tank farm - PLC TF").unwrap();
    assert_eq!(tf.count, Some(3), "counted from its items");
    // A line built into the site later: one of its groups was already defined, one is new.
    let line: Layers = serde_json::from_value(json!({
        "areas": [{"name": "Plating line", "plc": "PL"}],
        "layers": [
            {"name": "Equipment - Plating line - PLC PL", "category": "Equipment", "area": "Plating line", "plc": "PL", "group": "Tank T2", "kind": "component"},
            {"name": "Equipment - Plating line - PLC PL", "category": "Equipment", "area": "Plating line", "plc": "PL", "group": "Piping", "kind": "component"},
            {"name": "Loose items", "category": "Equipment", "kind": "items", "items": ["T9", "T10"]}
        ]
    }))
    .unwrap();
    line.check().unwrap();
    let before = l.layers.len();
    l.define(line);
    assert_eq!(l.layers.len(), before + 2, "Tank T2 was replaced, Piping and the items layer added");
    assert_eq!(l.layers.iter().filter(|x| x.group.as_deref() == Some("Tank T2")).count(), 1);
    assert_eq!(l.layers.iter().find(|x| x.group.as_deref() == Some("Tank T2")).unwrap().area.as_deref(), Some("Plating line"));
    assert_eq!(l.layers.iter().find(|x| x.kind == Kind::Items).unwrap().items, ["T9", "T10"]);
    assert_eq!(l.categories.len(), 5, "categories kept");
    assert_eq!(l.focus.keep, ["Floor"]);
    assert_eq!(l.state.hidden.category, ["People"], "the state is kept");
    assert!(l.names(By::Area).contains(&"Plating line".to_string()));
}

#[test]
fn definitions_are_checked_before_they_join_a_design() {
    let bad = |v: serde_json::Value| serde_json::from_value::<Layers>(v).map_err(|e| e.to_string()).and_then(|l| l.check());
    assert!(bad(json!({"layers": [{"name": "", "category": "Floor", "group": "g"}]})).unwrap_err().contains("name must not be empty"));
    assert!(bad(json!({"layers": [{"name": "Floor", "category": "Floor", "kind": "canvas"}]})).unwrap_err().contains("needs its group"));
    assert!(bad(json!({"layers": [{"name": "X", "category": "Floor", "group": "g", "kind": "items"}]})).unwrap_err().contains("no group"));
    assert!(bad(json!({"layers": [{"name": "X", "category": "Floor", "group": "g", "kind": "hologram"}]})).is_err(), "unknown kind");
    assert!(bad(json!({"plcs": [{"id": "none"}]})).unwrap_err().contains("No PLC"));
    assert!(bad(json!({"categories": [{"name": "x".repeat(MAX_TEXT + 1)}]})).unwrap_err().contains("longer than"));
    assert!(bad(json!({"layers": 3})).is_err());
}

/// The definition and the state are saved with the design and read back as they were.
#[test]
fn layers_are_saved_with_the_design() {
    let mut doc = crate::Document::default();
    assert!(serde_json::to_value(&doc).unwrap().get("layers").is_none(), "a design without layers saves nothing for them");
    doc.layers.define(site());
    doc.layers.state = doc.layers.act("only", Some("plc"), Some("TF")).unwrap();
    let text = serde_json::to_string(&doc).unwrap();
    let back: crate::Document = serde_json::from_str(&text).unwrap();
    assert_eq!(back.layers, doc.layers);
    let saved = serde_json::to_value(&doc).unwrap();
    assert_eq!(saved["layers"]["state"]["hidden"]["plc"], json!(["PL", "WF", "WT", "none"]));
    assert_eq!(saved["layers"]["categories"][3]["byArea"], json!(true));
    assert!(saved["layers"].get("plcData").is_none(), "the builder's PLC data stays out of the design");
}

/// Ticking a box changes only the layers (and which canvases are shown): the design needs no
/// evaluation for it.
#[test]
fn a_change_of_layers_alone_needs_no_evaluation() {
    let before = crate::Document::default();
    let mut after = before.clone();
    assert!(!after.differs_only_in_layers(&before), "nothing changed");
    after.layers.define(site());
    after.layers.state = after.layers.act("hide", None, Some("People")).unwrap();
    assert!(after.differs_only_in_layers(&before));
    after.name = "Another design".into();
    assert!(!after.differs_only_in_layers(&before), "a change elsewhere is not a view change");
}
