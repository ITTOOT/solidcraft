//! Live tags: set on a body or a point, changed, cleared, never in the document or the undo history, hostile input refused.

use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn with_box() -> (Session, String) {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 10, "width": 20, "height": 30, "corner": [0, 0, 0]}));
    let name = s.world_state().ok().and_then(|st| st.bodies.first().map(|b| b.name.clone())).unwrap_or_default();
    (s, name)
}

#[test]
fn a_tag_on_a_body_hangs_above_the_middle_of_its_top_and_a_point_tag_where_it_is_put() {
    let (mut s, body) = with_box();
    let r = run(
        &mut s,
        "live.tag.set",
        json!({"tags": [
            {"id": "TT-T8", "body": body, "offset": [0, 0, 5], "text": "TT-T8 62.4 °C", "state": "ok"},
            {"id": "PT-1", "point": [100, 200, 300], "text": "PT-1 2.1 bar"},
            {"id": "LOST", "body": "no such body", "text": "x"}
        ]}),
    );
    assert_eq!(r["set"], json!(2), "{r}");
    assert_eq!(r["missing"], json!(["LOST"]));
    let tags = run(&mut s, "live.tag.list", json!({}))["tags"].clone();
    let tt = tags.as_array().and_then(|a| a.iter().find(|t| t["id"] == "PT-1")).cloned().unwrap_or_default();
    assert_eq!(tt["anchor"], json!([100.0, 200.0, 300.0]));
    assert_eq!(tt["state"], json!("info"));
    let on_body = tags.as_array().and_then(|a| a.iter().find(|t| t["id"] == "TT-T8")).cloned().unwrap_or_default();
    let a: Vec<f64> = on_body["anchor"].as_array().map(|v| v.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    assert_eq!(a.len(), 3);
    assert!((a[0] - 5.0).abs() < 1e-6 && (a[1] - 10.0).abs() < 1e-6 && (a[2] - 35.0).abs() < 1e-6, "{a:?}");
    assert_eq!(on_body["state"], json!("ok"));
    // setting an id again changes it in place
    run(&mut s, "live.tag.set", json!({"tags": [{"id": "PT-1", "point": [0, 0, 0], "text": "PT-1 9.9 bar", "state": "alarm"}]}));
    let tags = run(&mut s, "live.tag.list", json!({}))["tags"].clone();
    assert_eq!(tags.as_array().map(Vec::len), Some(2));
    assert_eq!(tags[0]["text"], "PT-1 9.9 bar");
    assert_eq!(tags[0]["state"], json!("alarm"));
    // clear one, then all
    assert_eq!(run(&mut s, "live.tag.clear", json!({"ids": ["PT-1"]}))["cleared"], json!(1));
    assert_eq!(run(&mut s, "live.tag.clear", json!({}))["cleared"], json!(1));
    assert!(run(&mut s, "live.tag.list", json!({}))["tags"].as_array().is_some_and(Vec::is_empty));
}

#[test]
fn live_tags_change_nothing_in_the_document_and_leave_no_undo_step() {
    let (mut s, body) = with_box();
    let undo = s.undo.len();
    let revision = s.revision;
    run(&mut s, "live.tag.set", json!({"tags": [{"id": "A", "body": body, "text": "a"}]}));
    run(&mut s, "live.tag.clear", json!({}));
    assert_eq!(s.undo.len(), undo);
    assert_eq!(s.revision, revision);
    assert!(s.doc.notes.is_empty());
}

#[test]
fn hostile_live_tag_params_are_refused() {
    let mut s = Session::default();
    let long = "x".repeat(super::MAX_TEXT + 1);
    for p in [
        json!({}),
        json!({"tags": 5}),
        json!({"tags": [{"id": "", "point": [0, 0, 0], "text": "a"}]}),
        json!({"tags": [{"id": "a", "point": [0, 0, 0], "text": long}]}),
        json!({"tags": [{"id": "a", "point": [0, 0, 0], "text": "a", "state": "purple"}]}),
        json!({"tags": [{"id": "a", "point": [0, 0], "text": "a"}]}),
        json!({"tags": [{"id": "a", "point": [0, 0, 0], "text": "a", "title": long}]}),
        json!({"tags": [{"id": "a", "point": [0, 0, 0], "text": "a", "rows": [{"label": "x", "value": long}]}]}),
        json!({"tags": [{"id": "a", "point": [0, 0, 0], "text": "a", "rows": [{"label": "x"}]}]}),
        json!({"tags": [{"id": "a", "point": [0, 0, 0], "text": "a", "rows": [{"label": "x", "value": "1", "colour": "red"}]}]}),
        json!({"tags": [{"id": "a", "point": [0, 0, 0], "text": "a", "rows": vec![json!({"label": "x", "value": "1"}); super::MAX_ROWS + 1]}]}),
        json!({"ids": "all"}),
    ] {
        let cmd = if p.get("ids").is_some() { "live.tag.clear" } else { "live.tag.set" };
        assert!(s.execute(cmd, &p).is_err(), "{cmd} {p}");
    }
}

#[test]
fn a_tag_keeps_a_short_chip_text_and_the_full_rows_of_its_panel() {
    let mut s = Session::default();
    let rows = json!([
        {"label": "TT-T12 temperature", "value": "88.6 °C", "state": "alarm", "percent": 88.6, "note": "H 80  HH 85  |  min 23.3  max 88.6  avg 61.0"},
        {"label": "level", "value": "60 %", "percent": 60.0},
        {"label": "VT12-STEAM", "value": "heater stuck on", "state": "alarm"}
    ]);
    run(
        &mut s,
        "live.tag.set",
        json!({"tags": [{"id": "T12", "point": [0, 0, 0], "text": "T12 88.6 °C", "state": "alarm", "title": "T12 nickel tank", "rows": rows}]}),
    );
    let out = run(&mut s, "live.tag.list", json!({}));
    let t = &out["tags"][0];
    assert_eq!(t["text"], "T12 88.6 °C", "the chip stays short");
    assert_eq!(t["title"], "T12 nickel tank");
    assert_eq!(t["rows"].as_array().map(Vec::len), Some(3));
    assert_eq!(t["rows"][0]["state"], "alarm");
    assert_eq!(t["rows"][0]["percent"], 88.6);
    assert_eq!(t["rows"][1]["state"], serde_json::Value::Null, "a row with no state says nothing");
    // a tag set again without rows has none: the program sends the whole tag
    run(&mut s, "live.tag.set", json!({"tags": [{"id": "T12", "point": [0, 0, 0], "text": "T12 25.0 °C"}]}));
    let out = run(&mut s, "live.tag.list", json!({}));
    assert_eq!(out["tags"][0]["rows"], json!([]));
    assert_eq!(out["tags"][0]["title"], serde_json::Value::Null);
}
