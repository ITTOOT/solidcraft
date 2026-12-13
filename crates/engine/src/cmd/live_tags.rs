//! Live tags: small floating value tags (a temperature, a level, a pump's speed) that a live program, such as a digital twin
//! following its PLCs, hangs on the model. `live.tag.set` makes or changes tags (anchored to a body or a point), `live.tag.clear`
//! takes them away and `live.tag.list` reads them back. The window draws each as a short dark chip (the most important value) with
//! white text, an edge coloured by its state (green ok, amber warning, red only for an alarm or a fault) and a thin dotted line to what
//! it measures; a click on the chip opens a small panel with the tag's rows (every value, its range, its limits and statistics), so the
//! model stays uncluttered. The tags are NOT part of the document: they are not saved,
//! not undone, and a program sets them again as its values change (only the tags that changed).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Value, json};

use super::CommandSpec;
use crate::params::bad;
use crate::schema::live_tags::{
    LiveTagClearParams, LiveTagCleared, LiveTagItem, LiveTagListParams, LiveTagParam, LiveTagSet, LiveTagSetParams, LiveTagsList,
};
use crate::schema::{TypedContract, output_schema_for};
use crate::{Result, Session};

/// Tags a session may hold.
pub const MAX_TAGS: usize = 4000;
/// The longest text of a tag (characters).
pub const MAX_TEXT: usize = 200;
/// The longest id (characters).
pub const MAX_ID: usize = 120;
/// The most lines of a tag's panel.
pub const MAX_ROWS: usize = 40;

/// The tags of a session, shared by its copies (the window draws them).
pub type SharedTags = Arc<Mutex<BTreeMap<String, LiveTagItem>>>;

pub fn lock(tags: &SharedTags) -> MutexGuard<'_, BTreeMap<String, LiveTagItem>> {
    tags.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

const SET: TypedContract<LiveTagSetParams> = TypedContract::new();
const CLEAR: TypedContract<LiveTagClearParams> = TypedContract::new();
const LIST: TypedContract<LiveTagListParams> = TypedContract::new();

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("live.tag.set", "Set Live Tags", crate::checked!("live.tag.set", set))
        .icon("text")
        .noundo()
        .contract(&SET)
        .output(output_schema_for::<LiveTagSet>)
        .params(
            "tags: [{id; body?: a body name (the tag sits above the middle of its top); point?: [x,y,z] mm (when no body); offset?: [x,y,z] mm; text (the chip: short); \
             state?: info|ok|warning|alarm; title?; rows?: [{label; value; state?; percent?: 0-100; note?}] (the panel a click on the chip opens)}] → set; missing: [ids with no body and no point]; total. Not saved, not undone",
        ),
    CommandSpec::new("live.tag.clear", "Clear Live Tags", crate::checked!("live.tag.clear", clear))
        .icon("delete")
        .noundo()
        .contract(&CLEAR)
        .output(output_schema_for::<LiveTagCleared>)
        .params("ids?: [id] (without it, every tag) → cleared; total"),
    CommandSpec::new("live.tag.list", "List Live Tags", crate::checked!("live.tag.list", list))
        .icon("list")
        .noundo()
        .contract(&LIST)
        .output(output_schema_for::<LiveTagsList>)
        .params("→ tags: [{id, anchor: [x,y,z], body, text, state, title, rows}] by id"),
];

fn finite3(v: [f64; 3]) -> bool {
    v.iter().all(|x| x.is_finite())
}

/// Where a tag hangs: above the middle of its body's top, else its point; then the offset.
fn anchor_of(s: &Session, t: &LiveTagParam) -> Option<[f64; 3]> {
    let from_body = t.body.as_deref().and_then(|name| {
        let st = s.world_state().ok()?;
        let b = st.body(name)?.outline_bounds();
        let c = b.center();
        Some([c.x, c.y, b.max.z])
    });
    let base = from_body.or(t.point.filter(|p| finite3(*p)))?;
    let off = t.offset.filter(|o| finite3(*o)).unwrap_or([0.0; 3]);
    let a = [base[0] + off[0], base[1] + off[1], base[2] + off[2]];
    finite3(a).then_some(a)
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "live.tag.set";
    let params: LiveTagSetParams = serde_json::from_value(p.clone()).map_err(|e| bad(CMD, e.to_string()))?;
    for t in &params.tags {
        if t.id.is_empty() || t.id.chars().count() > MAX_ID {
            return Err(bad(CMD, format!("a tag id must have 1 to {MAX_ID} characters")));
        }
        if t.text.chars().count() > MAX_TEXT || t.title.as_ref().is_some_and(|x| x.chars().count() > MAX_TEXT) {
            return Err(bad(CMD, format!("tag {}: the text and the title must be at most {MAX_TEXT} characters", t.id)));
        }
        let rows = t.rows.as_deref().unwrap_or_default();
        if rows.len() > MAX_ROWS {
            return Err(bad(CMD, format!("tag {}: at most {MAX_ROWS} panel rows", t.id)));
        }
        for r in rows {
            let long = [Some(&r.label), Some(&r.value), r.note.as_ref()].into_iter().flatten().any(|x| x.chars().count() > MAX_TEXT);
            if long {
                return Err(bad(CMD, format!("tag {}: a panel row's label, value and note must be at most {MAX_TEXT} characters", t.id)));
            }
            if r.percent.is_some_and(|p| !p.is_finite()) {
                return Err(bad(CMD, format!("tag {}: a panel row's percent must be a number", t.id)));
            }
        }
    }
    let mut placed = Vec::with_capacity(params.tags.len());
    let mut missing = Vec::new();
    for t in &params.tags {
        match anchor_of(s, t) {
            Some(anchor) => placed.push(LiveTagItem {
                id: t.id.clone(),
                anchor,
                body: t.body.clone(),
                text: t.text.clone(),
                state: t.state.unwrap_or_default(),
                title: t.title.clone(),
                rows: t.rows.clone().unwrap_or_default(),
            }),
            None => missing.push(t.id.clone()),
        }
    }
    let mut tags = lock(&s.live_tags);
    let new = placed.iter().filter(|t| !tags.contains_key(&t.id)).count();
    if tags.len() + new > MAX_TAGS {
        return Err(bad(CMD, format!("too many live tags (at most {MAX_TAGS})")));
    }
    let n = placed.len();
    for t in placed {
        tags.insert(t.id.clone(), t);
    }
    let out = LiveTagSet { set: n, missing, total: tags.len() };
    Ok(json!(out))
}

fn clear(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "live.tag.clear";
    let params: LiveTagClearParams = serde_json::from_value(p.clone()).map_err(|e| bad(CMD, e.to_string()))?;
    let mut tags = lock(&s.live_tags);
    let before = tags.len();
    match params.ids {
        Some(ids) => ids.iter().for_each(|id| {
            tags.remove(id);
        }),
        None => tags.clear(),
    }
    Ok(json!(LiveTagCleared { cleared: before - tags.len(), total: tags.len() }))
}

fn list(s: &mut Session, _p: &Value) -> Result<Value> {
    let tags: Vec<LiveTagItem> = lock(&s.live_tags).values().cloned().collect();
    Ok(json!(LiveTagsList { tags }))
}

#[cfg(test)]
#[path = "live_tags_tests.rs"]
mod tests;
