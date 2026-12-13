//! Conditions: set the plant's conditions and faults while the twin runs (`--site`). Pick an item here or click its body in the model;
//! set its level, a temperature or pH offset, a pH drift, RO fouling or DI resin, or a fault on one of its pieces of equipment. The twin
//! applies them as plant behaviour: the PLCs only ever see field values. What is applied by hand can be saved as a scenario and played
//! again (`scenarios.json`).

use crate::App;
use crate::theme::*;
use crate::widgets::*;
use egui::{RichText, Ui};
use ittoot_bridge::site::{Action, FaultKind, TagState};

fn state_colour(s: Option<TagState>) -> egui::Color32 {
    match s {
        Some(TagState::Alarm) => ERROR,
        Some(TagState::Warning) => WARN,
        Some(TagState::Ok) => OK,
        _ => DIM,
    }
}

fn act(item: &str, set: &str, value: f64, fault: Option<FaultKind>) -> Action {
    Action { at_s: 0.0, item: item.to_string(), set: set.to_string(), value, fault }
}

impl App {
    pub(crate) fn page_conditions(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Conditions").heading());
        let Some(field) = self.field.clone() else {
            ui.label(RichText::new("No site is running: start the bridge with --site <twin_site.json>.").color(DIM));
            return;
        };
        let Ok(snap) = field.lock().map(|v| v.clone()) else { return };
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        ui.label(
            RichText::new("The twin is the plant: what is set here changes the plant, the PLCs see only its field values.").color(DIM).size(12.0),
        );
        ui.add_space(6.0);
        let mut edit = snap.edit.clone();
        let mut actions: Vec<Action> = Vec::new();
        let mut plays: Vec<String> = Vec::new();
        let mut save: Option<String> = None;
        let mut pick: Option<String> = None;
        panel(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Item").strong());
                let shown = snap.item.clone().unwrap_or_else(|| "pick one, or click it in the model".into());
                egui::ComboBox::from_id_salt("cond-item").selected_text(shown).width(220.0).show_ui(ui, |ui| {
                    for i in &snap.items {
                        if ui.selectable_label(snap.item.as_deref() == Some(i.as_str()), i).clicked() {
                            pick = Some(i.clone());
                        }
                    }
                });
                if let Some(item) = &snap.item {
                    chip(ui, item, state_colour(snap.item_state));
                }
                ui.label(RichText::new(format!("plant time {:.0} s", snap.clock_s)).color(DIM).size(12.0));
            });
            for line in &snap.item_values {
                ui.label(RichText::new(line).color(INFO).size(14.0));
            }
        });
        if let Some(item) = snap.item.clone() {
            ui.add_space(6.0);
            heading(ui, "Conditions");
            panel(ui, |ui| {
                egui::Grid::new("cond-values").num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
                    let mut row = |ui: &mut Ui, label: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, set: &str| {
                        ui.label(label);
                        ui.add(egui::DragValue::new(v).range(range).speed(0.1).max_decimals(2));
                        if ui.button("Apply").clicked() {
                            actions.push(act(&item, set, *v, None));
                        }
                        ui.end_row();
                    };
                    row(ui, "Level %", &mut edit.level, 0.0..=100.0, "level");
                    row(ui, "Temperature offset °C", &mut edit.temp_offset, -50.0..=50.0, "tempOffset");
                    row(ui, "pH offset", &mut edit.ph_offset, -7.0..=7.0, "phOffset");
                    row(ui, "pH drift per minute", &mut edit.ph_drift, -2.0..=2.0, "phDrift");
                    row(ui, "RO fouling %", &mut edit.fouling, 0.0..=100.0, "fouling");
                    row(ui, "DI resin left %", &mut edit.resin, 0.0..=100.0, "resin");
                });
            });
            ui.add_space(6.0);
            heading(ui, "Faults");
            panel(ui, |ui| {
                if snap.equipment.is_empty() {
                    ui.label(RichText::new("Nothing on this item takes a fault.").color(DIM));
                }
                egui::Grid::new("cond-faults").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    for (tag, kinds) in &snap.equipment {
                        let on = snap.faults.iter().find(|(t, _)| t == tag);
                        ui.label(RichText::new(tag).strong().color(if on.is_some() { ERROR } else { FG }));
                        ui.horizontal_wrapped(|ui| {
                            for k in kinds {
                                if ui.button(k.text()).clicked() {
                                    actions.push(act(tag, "fault", 0.0, Some(*k)));
                                }
                            }
                            if on.is_some() && ui.button("clear").clicked() {
                                actions.push(act(tag, "clear", 0.0, None));
                            }
                            if snap.operable.contains(tag)
                                && ui.button("operate by hand").on_hover_text("as a click on it in the model: shut it if the PLC has it open, open it if shut, stop a motor; again: give it back to the PLC").clicked()
                            {
                                actions.push(act(tag, "operate", 0.0, None));
                            }
                        });
                        ui.end_row();
                    }
                });
            });
        }
        ui.add_space(6.0);
        heading(ui, "Faults on the plant");
        panel(ui, |ui| {
            if snap.faults.is_empty() {
                ui.label(RichText::new("none").color(DIM));
            }
            ui.horizontal_wrapped(|ui| {
                for (tag, what) in &snap.faults {
                    chip(ui, &format!("{tag}: {what}"), ERROR);
                }
            });
            if !snap.faults.is_empty() && ui.button("Clear every fault and condition").clicked() {
                actions.push(act("", "clearAll", 0.0, None));
            }
        });
        ui.add_space(6.0);
        heading(ui, "Scenarios");
        panel(ui, |ui| {
            ui.label(RichText::new(&snap.scenarios_path).color(DIM).size(11.0));
            egui::Grid::new("cond-scenarios").num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
                for (name, note, steps) in &snap.scenarios {
                    if ui.button("Play").clicked() {
                        plays.push(name.clone());
                    }
                    ui.label(RichText::new(name).strong());
                    ui.label(RichText::new(format!("{steps} steps  {note}")).color(DIM).size(12.0));
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut edit.scenario_name).hint_text("name").desired_width(200.0));
                let b = ui.add_enabled(snap.history > 0, egui::Button::new(format!("Save the {} applied by hand", snap.history)));
                if b.clicked() {
                    save = Some(edit.scenario_name.clone());
                }
            });
        });
        for line in snap.log.iter().take(4) {
            ui.label(RichText::new(line).color(DIM).size(11.0));
        }
        if let Ok(mut v) = field.lock() {
            v.edit = edit;
            v.actions.extend(actions);
            v.plays.extend(plays);
            if save.is_some() {
                v.save = save;
            }
            if pick.is_some() {
                v.pick = pick;
            }
        }
    }
}
