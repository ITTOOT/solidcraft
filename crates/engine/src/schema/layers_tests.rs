use serde_json::json;

use super::{LayersDefineParams, LayersDefined, LayersListParams, LayersListed, LayersVisibilityParams};
use crate::Session;
use crate::schema::tests::{assert_keys, conforms};
use crate::schema::{ParamCheck, input_schema_for, output_schema_for};

#[test]
fn schemas_and_the_key_check_agree() {
    assert_keys(
        input_schema_for::<LayersDefineParams>(),
        &["$comment", "areas", "categories", "focus", "layers", "model", "plcData", "plcs", "table", "version"],
    );
    assert_keys(input_schema_for::<LayersListParams>(), &[]);
    assert_keys(input_schema_for::<LayersVisibilityParams>(), &["action", "by", "name"]);
}

#[test]
fn replies_match_the_output_schema() {
    let defined = output_schema_for::<LayersDefined>();
    let defined = defined.as_value();
    let listed = output_schema_for::<LayersListed>();
    let listed = listed.as_value();
    let mut s = Session { param_check: ParamCheck::Warn, ..Session::default() };
    s.execute("component.create", &json!({"name": "Tank farm mesh", "activate": false})).unwrap_or_else(|e| panic!("{e}"));
    let def = json!({
        "$comment": "made by a test", "version": "1.0", "table": "test", "model": "Test", "focus": {"keep": ["Floor"]},
        "categories": [{"name": "Floor"}, {"name": "Equipment", "byArea": true, "plc": true, "what": "machines"}],
        "areas": [{"name": "Tank farm", "plc": "TF"}], "plcs": [{"id": "TF", "title": "Tank farm"}], "plcData": {"TF01": "TF"},
        "layers": [
            {"name": "Equipment - Tank farm - PLC TF", "category": "Equipment", "area": "Tank farm", "plc": "TF", "group": "Tank farm mesh",
             "kind": "mesh", "items": ["TF01"], "triangles": 12},
            {"name": "Floor", "category": "Floor", "group": "IT-TO-OT floor logo", "kind": "canvas"}
        ]
    });
    let r = s.execute("layers.define", &def).unwrap_or_else(|e| panic!("{e}"));
    assert!(conforms(defined, defined, &r), "{r} doesn't match {defined}");
    assert!(r.get("param_warnings").is_none(), "{r}");
    for (id, p) in [
        ("layers.list", json!({})),
        ("layers.visibility", json!({"action": "only", "by": "plc", "name": "TF"})),
        ("layers.visibility", json!({"action": "hide", "name": "Floor"})),
        ("layers.visibility", json!({"action": "all"})),
    ] {
        let r = s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
        assert!(conforms(listed, listed, &r), "{id}: {r} doesn't match {listed}");
        assert!(r.get("param_warnings").is_none(), "{id} {p}: {r}");
    }
    let r = s.execute("layers.list", &json!({"unknown_extra": 1})).unwrap_or_else(|e| panic!("{e}"));
    assert!(r.get("param_warnings").is_some() && conforms(listed, listed, &r), "{r}");
    s.param_check = ParamCheck::Strict;
    assert!(s.execute("layers.visibility", &json!({"action": "all", "colour": "red"})).is_err());
    assert!(s.execute("layers.define", &json!({"layers": [], "extra": 1})).is_err());
}
