use crate::{
    antimony,
    model::{
        Annotation, BackgroundShape, Compartment, Event, EventAssignment, Model, Parameter, Rule,
        RuleKind,
    },
    simulation,
    ui_layout::{
        ConcentrationRange, FillHistory, LabelPlacer, VisualizationMode, advance_presentation,
        follow_time, outline_dots, particle_offsets,
    },
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

const GRID_SPACING: f32 = 30.0;
const BODY_SIZE: f32 = 14.0;
const HEADING_SIZE: f32 = 18.0;

#[wasm_bindgen(js_namespace = PathwayBridge)]
extern "C" {
    fn execute(action: &str, data: &str) -> String;
}
#[wasm_bindgen(js_namespace = PathwayBridge)]
extern "C" {
    fn send(kind: &str, data: &str);
}
#[wasm_bindgen(js_namespace = PathwayBridge)]
extern "C" {
    fn poll() -> String;
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn num(v: &Value, key: &str) -> f32 {
    v[key].as_f64().unwrap_or(0.0) as f32
}
fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
fn point(v: &Value) -> Pos2 {
    pos2(
        v[0].as_f64().unwrap_or(0.0) as f32,
        v[1].as_f64().unwrap_or(0.0) as f32,
    )
}
fn color(v: &str) -> Color32 {
    let n = u32::from_str_radix(v.trim_start_matches('#'), 16).unwrap_or(0x2563eb);
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
fn format_number(x: f64) -> String {
    if x != 0.0 && (x.abs() < 0.001 || x.abs() >= 100000.0) {
        format!("{x:.3e}")
    } else {
        format!("{x:.4}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}
fn dropdown(ui: &mut egui::Ui, label: &str, open: bool, body: impl FnOnce(&mut egui::Ui)) -> bool {
    let control = ui.make_persistent_id(("dropdown-control", label));
    if let Some(id) = ui.ctx().data(|data| data.get_temp::<egui::Id>(control)) {
        let mut state =
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
        state.set_open(open);
        state.store(ui.ctx());
    }
    let response = egui::CollapsingHeader::new(egui::RichText::new(label).heading())
        .id_salt(label)
        .default_open(open)
        .show(ui, body);
    let id = response.header_response.id;
    ui.ctx().data_mut(|data| data.insert_temp(control, id));
    record_field(ui, label, &response.header_response);
    egui::collapsing_header::CollapsingState::load(ui.ctx(), id)
        .is_some_and(|state| state.is_open())
}
fn fresh_id(model: &Model, prefix: &str) -> String {
    let mut i = 1;
    loop {
        let id = format!("{prefix}{i}");
        if !model.symbols().contains(&id)
            && !model.reactions.iter().any(|r| r.id == id)
            && !model.events.iter().any(|e| e.id == id)
        {
            return id;
        }
        i += 1;
    }
}
fn record_field(ui: &egui::Ui, label: &str, response: &egui::Response) {
    ui.ctx().data_mut(|data| {
        data.get_temp_mut_or_default::<BTreeMap<String, [f32; 4]>>(egui::Id::unique(
            "property-fields",
        ))
        .insert(
            format!("Field {label}"),
            [
                response.rect.min.x,
                response.rect.min.y,
                response.rect.max.x,
                response.rect.max.y,
            ],
        );
    });
}
fn string_field(ui: &mut egui::Ui, label: &str, v: &mut Value, key: &str) -> bool {
    let mut value = v[key].as_str().map(str::to_owned).unwrap_or_else(|| {
        if v[key].is_null() {
            String::new()
        } else {
            v[key].to_string()
        }
    });
    ui.label(label);
    let response = ui.text_edit_singleline(&mut value);
    record_field(ui, label, &response);
    if response.changed() {
        v[key] = json!(value);
    }
    response.changed()
}
fn model_text(ui: &mut egui::Ui, label: &str, value: &mut String) -> bool {
    ui.label(label);
    let response = ui.text_edit_singleline(value);
    record_field(ui, label, &response);
    response.changed()
}
fn number_field(ui: &mut egui::Ui, label: &str, v: &mut Value, key: &str, minimum: f64) -> bool {
    let mut value = v[key]
        .as_f64()
        .unwrap_or(if minimum > 0.0 { minimum } else { 0.0 });
    let response = ui
        .horizontal(|ui| {
            ui.label(label);
            ui.add(
                egui::DragValue::new(&mut value)
                    .range(minimum..=1e15)
                    .speed(0.05),
            )
        })
        .inner;
    record_field(ui, label, &response);
    if response.changed() {
        v[key] = json!(value);
    }
    response.changed()
}
fn check_field(ui: &mut egui::Ui, label: &str, v: &mut Value, key: &str) -> bool {
    let mut value = v[key].as_bool().unwrap_or(false);
    let response = ui.checkbox(&mut value, label);
    record_field(ui, label, &response);
    let changed = response.changed();
    if changed {
        v[key] = json!(value);
    }
    changed
}
fn combo(ui: &mut egui::Ui, label: &str, v: &mut Value, key: &str, choices: &[&str]) -> bool {
    if choices.is_empty() {
        ui.label(format!("{label}: no species available"));
        return false;
    }
    let old = text(v, key).to_owned();
    let mut value = if old.is_empty() {
        choices[0].to_owned()
    } else {
        old.clone()
    };
    let previous = value.clone();
    let response = egui::ComboBox::from_label(label)
        .selected_text(&value)
        .show_ui(ui, |ui| {
            for choice in choices {
                let response = ui.selectable_value(&mut value, (*choice).to_owned(), *choice);
                record_field(ui, &format!("Choice {label}: {choice}"), &response);
            }
        });
    record_field(ui, label, &response.response);
    if value != previous {
        v[key] = json!(value);
        return true;
    }
    false
}
fn color_field(ui: &mut egui::Ui, label: &str, v: &mut Value, key: &str) -> bool {
    let c = color(text(v, key));
    let mut rgb = [c.r(), c.g(), c.b()];
    let response = ui
        .horizontal(|ui| {
            ui.label(label);
            ui.color_edit_button_srgb(&mut rgb)
        })
        .inner;
    record_field(ui, label, &response);
    if response.changed() {
        v[key] = json!(format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]));
    }
    response.changed()
}

struct Drag {
    kind: String,
    start: Pos2,
    camera: Vec2,
    model: Value,
    handle: Value,
    committed: bool,
}

struct Editor {
    context: egui::Context,
    model: Model,
    // Read-only, derived JSON projection for the existing geometry service/widgets.
    model_view: Value,
    scene: Value,
    key: String,
    species: BTreeSet<String>,
    reactions: BTreeSet<String>,
    background_selected: Option<String>,
    history: Vec<Value>,
    future: Vec<Value>,
    mode: String,
    pending: Vec<String>,
    camera: Vec2,
    zoom: f32,
    fit: bool,
    drag: Option<Drag>,
    status: String,
    solution: Option<Rc<Value>>,
    live_active: bool,
    live_pending: bool,
    live_head: bool,
    live_controls: Value,
    live_slider_max: BTreeMap<String, f64>,
    last_live_send: f64,
    presentation_delay: f64,
    live_done: bool,
    perturbation_open: bool,
    perturbation_target: Option<(String, String)>,
    perturbation_expand: bool,
    perturbation_minimized: bool,
    perturbation_rect: Rect,
    values: Vec<f64>,
    distances: Vec<f64>,
    fluxes: Vec<f64>,
    parameter_values: Vec<f64>,
    time: f64,
    speed: f64,
    playing: bool,
    solving: bool,
    last_frame: f64,
    plot_view: [f64; 4],
    follow_plot: bool,
    tools_expanded: bool,
    grid_visible: bool,
    snap_to_grid: bool,
    properties_open: bool,
    model_data_open: bool,
    selection_open: bool,
    simulation_open: bool,
    recording_open: bool,
    property_target: Option<(String, String)>,
    focus_properties: bool,
    hidden: BTreeSet<String>,
    show_model: bool,
    show_random: bool,
    show_antimony: bool,
    show_help: bool,
    show_preferences: bool,
    sim_start: f64,
    sim_end: f64,
    sim_start_draft: String,
    sim_end_draft: String,
    sim_steps_draft: String,
    display_step: f64,
    visualization_mode: VisualizationMode,
    hill_n: f64,
    hill_k: f64,
    fill_max: f64,
    fill_max_manual: bool,
    initial_concentrations: Vec<f64>,
    fill_history: FillHistory,
    fill_ranges: Vec<ConcentrationRange>,
    node_fills: Vec<f64>,
    setup_confirmed: bool,
    x_ticks: Vec<f64>,
    widget_enabled: BTreeMap<String, bool>,
    random_count: usize,
    random_reactions: usize,
    antimony: String,
    antimony_error: Option<String>,
    id_target: String,
    id_draft: String,
    widgets: BTreeMap<String, [f32; 4]>,
    canvas_rect: Rect,
    plot_rect: Rect,
    side_rect: Rect,
    property_rect: Rect,
    labels: Vec<Value>,
    label_lines: Vec<[f32; 5]>,
    icons: BTreeMap<String, egui::TextureHandle>,
}

impl Editor {
    fn new(ctx: &egui::Context) -> Self {
        ctx.all_styles_mut(|style| {
            for (text_style, font) in &mut style.text_styles {
                font.size = if *text_style == egui::TextStyle::Heading {
                    HEADING_SIZE
                } else {
                    BODY_SIZE
                };
            }
            style.animation_time = 0.0;
        });
        let mut icons = BTreeMap::new();
        let assets: [(&str, &[u8]); 6] = [
            (
                "Straight",
                include_bytes!("..\\..\\icons\\MakeUniUniStraight.png"),
            ),
            (
                "Bezier",
                include_bytes!("..\\..\\icons\\ChangeTobezier.png"),
            ),
            (
                "Smooth junction",
                include_bytes!("..\\..\\icons\\MakeSmoothBezier.png"),
            ),
            (
                "Make nice",
                include_bytes!("..\\..\\icons\\MakeNiceBezier.png"),
            ),
            (
                "Auto layout",
                include_bytes!("..\\..\\icons\\AutoLayout.png"),
            ),
            (
                "Random network",
                include_bytes!("..\\..\\icons\\RandomNetwork.png"),
            ),
        ];
        for (name, bytes) in assets {
            if let Ok(image) = image::load_from_memory(bytes) {
                let rgba = image.to_rgba8();
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                );
                icons.insert(
                    name.into(),
                    ctx.load_texture(name, image, egui::TextureOptions::LINEAR),
                );
            }
        }
        Self {
            context: ctx.clone(),
            model: Model::default(),
            model_view: Model::default().to_value(),
            scene: json!({}),
            key: String::new(),
            species: BTreeSet::new(),
            reactions: BTreeSet::new(),
            background_selected: None,
            history: Vec::new(),
            future: Vec::new(),
            mode: "Select".into(),
            pending: Vec::new(),
            camera: Vec2::ZERO,
            zoom: 1.0,
            fit: true,
            drag: None,
            status: "Loading model...".into(),
            solution: None,
            live_active: false,
            live_pending: false,
            live_head: true,
            live_controls: json!({}),
            live_slider_max: BTreeMap::new(),
            last_live_send: 0.0,
            presentation_delay: 0.0,
            live_done: false,
            perturbation_open: false,
            perturbation_target: None,
            perturbation_expand: false,
            perturbation_minimized: false,
            perturbation_rect: Rect::NOTHING,
            values: Vec::new(),
            distances: Vec::new(),
            fluxes: Vec::new(),
            parameter_values: Vec::new(),
            time: 0.0,
            speed: 1.0,
            playing: false,
            solving: false,
            last_frame: 0.0,
            plot_view: [0.0, 1.0, 0.0, 1.0],
            follow_plot: true,
            tools_expanded: true,
            grid_visible: true,
            snap_to_grid: false,
            properties_open: true,
            model_data_open: false,
            selection_open: false,
            simulation_open: false,
            recording_open: false,
            property_target: None,
            focus_properties: false,
            hidden: BTreeSet::new(),
            show_model: false,
            show_random: false,
            show_antimony: false,
            show_help: false,
            show_preferences: false,
            sim_start: 0.0,
            sim_end: 50.0,
            sim_start_draft: String::new(),
            sim_end_draft: String::new(),
            sim_steps_draft: String::new(),
            display_step: 1.0,
            visualization_mode: VisualizationMode::default(),
            hill_n: 2.0,
            hill_k: 1.0,
            fill_max: 1.0,
            fill_max_manual: false,
            initial_concentrations: Vec::new(),
            fill_history: FillHistory::default(),
            fill_ranges: Vec::new(),
            node_fills: Vec::new(),
            setup_confirmed: false,
            x_ticks: Vec::new(),
            widget_enabled: BTreeMap::new(),
            random_count: 10,
            random_reactions: 12,
            antimony: String::new(),
            antimony_error: None,
            id_target: String::new(),
            id_draft: String::new(),
            widgets: BTreeMap::new(),
            canvas_rect: Rect::NOTHING,
            plot_rect: Rect::NOTHING,
            side_rect: Rect::NOTHING,
            property_rect: Rect::NOTHING,
            labels: Vec::new(),
            label_lines: Vec::new(),
            icons,
        }
    }
    fn record(&mut self, model: Value) {
        self.history.push(model);
        if self.history.len() > 100 {
            self.history.remove(0);
        }
        self.future.clear();
    }
    fn nudge_selection(&mut self, ctx: &egui::Context) {
        if self.drag.is_some()
            || (self.species.is_empty()
                && self.reactions.is_empty()
                && self.background_selected.is_none())
        {
            return;
        }
        let step = if self.snap_to_grid { GRID_SPACING } else { 1.0 };
        let delta = ctx.input_mut(|input| {
            let mut delta = Vec2::ZERO;
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                if modifiers.ctrl || modifiers.command || modifiers.alt {
                    return true;
                }
                let direction = match key {
                    egui::Key::ArrowLeft => vec2(-1.0, 0.0),
                    egui::Key::ArrowRight => vec2(1.0, 0.0),
                    egui::Key::ArrowUp => vec2(0.0, -1.0),
                    egui::Key::ArrowDown => vec2(0.0, 1.0),
                    _ => return true,
                };
                delta += direction * step * if modifiers.shift { 10.0 } else { 1.0 };
                false
            });
            delta
        });
        if delta != Vec2::ZERO {
            if let Some(id) = self.background_selected.clone() {
                let mut model = self.model.clone();
                if let Some(shape) = model.background_shapes.iter_mut().find(|s| s.id == id) {
                    shape.x += delta.x as f64;
                    shape.y += delta.y as f64;
                    self.apply("scene", json!({"model":model}), true);
                }
            } else {
                self.apply("move", json!({"dx":delta.x,"dy":delta.y}), true);
            }
        }
    }
    fn apply(&mut self, action: &str, extra: Value, commit: bool) -> bool {
        let mut data =
            json!({"model":self.model,"species":self.species,"reactions":self.reactions});
        if let Some(extra) = extra.as_object() {
            for (key, value) in extra {
                data[key] = value.clone();
            }
        }
        let action = if ["rename-species", "rename-reaction"].contains(&action) {
            let mut renamed = self.model.clone();
            let old = text(&data, "id").to_owned();
            let new = text(&data, "value").to_owned();
            if let Err(error) = renamed.rename(&old, &new) {
                self.status = error;
                return false;
            }
            data["model"] = renamed.to_value();
            let selection = if action == "rename-species" {
                "species"
            } else {
                "reactions"
            };
            data[selection] = json!([new]);
            "scene"
        } else {
            action
        };
        let mut model = match Model::from_value(data["model"].clone()) {
            Ok(model) => model,
            Err(error) => {
                self.status = error;
                return false;
            }
        };
        if model.refresh_initial_values().is_ok() {
            data["model"] = model.to_value();
        }
        let mut result: Value = serde_json::from_str(&execute(action, &data.to_string()))
            .unwrap_or(json!({"error":"Invalid editor response."}));
        if let Some(error) = result["error"].as_str() {
            self.status = error.into();
            return false;
        }
        let next_model = match Model::from_value(result["model"].clone()) {
            Ok(model) => model,
            Err(error) => {
                self.status = error;
                return false;
            }
        };
        match simulation::CompiledModel::new(&next_model, 0.0, None) {
            Ok(compiled) => {
                let info = compiled.info();
                result["scene"]["generated"] = json!({"valid":true,"equations":info["equations"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"),"matrix":info["matrix"],"warnings":info["warnings"],"species":info["species"].as_array().unwrap().iter().map(|s|&s["id"]).collect::<Vec<_>>(),"reactions":info["reactionIds"]});
            }
            Err(error) => {
                result["scene"]["generated"] =
                    json!({"valid":false,"equations":error,"matrix":[],"warnings":[]});
            }
        }
        if commit && next_model != self.model {
            self.record(self.model.to_value());
        }
        let next_key = next_model.scientific_key();
        if next_key != self.key && (!self.key.is_empty()) {
            self.clear_solution();
            self.status = "Network changed. Simulate again to regenerate the trajectory.".into();
        }
        self.model = next_model;
        if self
            .background_selected
            .as_ref()
            .is_some_and(|id| !self.model.background_shapes.iter().any(|s| &s.id == id))
        {
            self.background_selected = None;
        }
        self.model_view = self.model.to_value();
        self.scene = result["scene"].clone();
        self.labels.clear();
        self.key = next_key;
        self.species = array(&result["species"])
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        self.reactions = array(&result["reactions"])
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        if !text(&result, "message").is_empty() {
            self.status = text(&result, "message").into();
        }
        send("persist", &self.model_view.to_string());
        true
    }
    fn clear_solution(&mut self) {
        self.simulation_open = false;
        self.recording_open = false;
        self.properties_open = true;
        self.solution = None;
        self.playing = false;
        self.solving = false;
        self.live_active = false;
        self.live_pending = false;
        self.live_head = true;
        self.live_done = false;
        self.presentation_delay = 0.0;
        self.live_controls = json!({});
        self.live_slider_max.clear();
        self.perturbation_open = false;
        self.perturbation_target = None;
        self.perturbation_expand = false;
        self.perturbation_minimized = false;
        self.perturbation_rect = Rect::NOTHING;
        self.values.clear();
        self.distances.clear();
        self.fluxes.clear();
        self.parameter_values.clear();
        self.initial_concentrations.clear();
        self.fill_history.clear();
        self.fill_ranges.clear();
        self.node_fills.clear();
        send("clear", "{}");
    }
    fn stop_run(&mut self) {
        if self.live_active || self.solving {
            send("live-stop", "{}");
        }
        self.live_active = false;
        self.live_pending = false;
        self.solving = false;
        self.playing = false;
        if let Some(time) = self
            .solution
            .as_ref()
            .and_then(|s| array(&s["times"]).last())
            .and_then(Value::as_f64)
        {
            self.seek(time);
        }
        self.perturbation_open = false;
        self.status = "Simulation stopped; recorded results remain available.".into();
    }
    fn finish_simulation(&mut self) {
        self.clear_solution();
        self.simulation_open = false;
        self.recording_open = false;
        self.properties_open = false;
        self.selection_open = !self.species.is_empty()
            || !self.reactions.is_empty()
            || self.background_selected.is_some();
        self.model_data_open = !self.selection_open;
        self.focus_properties = true;
        self.time = self.sim_start;
        self.mode = "Select".into();
        self.pending.clear();
        self.status = "Simulation mode exited; results cleared.".into();
    }
    fn focus_selection(&mut self) {
        let target = self
            .species
            .iter()
            .next()
            .map(|id| ("species".into(), id.clone()))
            .or_else(|| {
                self.reactions
                    .iter()
                    .next()
                    .map(|id| ("reaction".into(), id.clone()))
            })
            .or_else(|| {
                self.background_selected
                    .as_ref()
                    .map(|id| ("background".into(), id.clone()))
            });
        if target != self.property_target {
            self.property_target = target;
            if !self.simulation_open {
                self.open_selection_properties();
            }
        }
    }
    fn open_selection_properties(&mut self) {
        if self.recording_open {
            self.playing = false;
        }
        self.properties_open = true;
        self.recording_open = false;
        self.selection_open = !self.species.is_empty()
            || !self.reactions.is_empty()
            || self.background_selected.is_some();
        self.model_data_open = !self.selection_open;
        self.focus_properties = true;
    }
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        self.property_rect = Rect::NOTHING;
        let properties_were_open = self.properties_open;
        let properties = dropdown(ui, "Properties", properties_were_open, |ui| {
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt("properties")
                .max_height((ui.available_height() - 90.0).max(100.0))
                .auto_shrink([false, true]);
            if self.focus_properties {
                scroll = scroll.vertical_scroll_offset(0.0);
                self.focus_properties = false;
            }
            let properties = scroll.show(ui, |ui| {
                self.model_properties(ui);
                if !self.species.is_empty()
                    || !self.reactions.is_empty()
                    || self.background_selected.is_some()
                {
                    let label = if self.background_selected.is_some() {
                        "Background settings"
                    } else if self.species.is_empty() {
                        "Reaction settings"
                    } else {
                        "Species settings"
                    };
                    self.selection_open = dropdown(ui, label, self.selection_open, |ui| {
                        if self.background_selected.is_some() {
                            self.background_inspector(ui);
                        } else {
                            self.inspector(ui);
                        }
                    });
                }
            });
            self.property_rect = properties.inner_rect;
        });
        if properties != properties_were_open {
            if properties && self.simulation_open {
                self.finish_simulation();
            }
            self.properties_open = properties;
            if properties {
                self.recording_open = false;
                self.playing = false;
            }
        }
        let simulation_was_open = self.simulation_open;
        let simulation = dropdown(ui, "Simulation", simulation_was_open, |ui| {
            if !simulation_was_open {
                self.open_simulation_setup();
            }
            self.simulation_panel(ui);
        });
        if simulation != simulation_was_open && !simulation {
            self.finish_simulation();
        }
        if !self.simulation_open && self.solution.is_some() {
            let recording_was_open = self.recording_open;
            let recording = dropdown(ui, "Recorded results", recording_was_open, |ui| {
                self.playback(ui)
            });
            if recording != recording_was_open {
                self.recording_open = recording;
                if recording {
                    self.properties_open = false;
                } else {
                    self.playing = false;
                }
            }
        }
    }
    fn button(&mut self, ui: &mut egui::Ui, label: &str) -> bool {
        let response = ui.button(label);
        self.widget_enabled.insert(label.into(), response.enabled());
        self.widgets.insert(
            label.into(),
            [
                response.rect.min.x,
                response.rect.min.y,
                response.rect.max.x,
                response.rect.max.y,
            ],
        );
        response.clicked()
    }
    fn icon_button(&mut self, ui: &mut egui::Ui, label: &str) -> bool {
        let icon = self.icons.get(label).map(egui::TextureHandle::id);
        let button = if let Some(id) = icon {
            egui::Button::image(egui::Image::new((id, vec2(20.0, 20.0))))
        } else {
            egui::Button::new("")
        };
        let response = ui.add(button.min_size(vec2(30.0, 28.0)));
        if label == "Alias" {
            let center = response.rect.center();
            for offset in [vec2(-3.0, -3.0), vec2(3.0, 3.0)] {
                let bounds = Rect::from_center_size(center + offset, vec2(13.0, 12.0));
                ui.painter()
                    .rect_filled(bounds, 2.0, ui.visuals().window_fill());
                ui.painter().rect_stroke(
                    bounds,
                    2.0,
                    Stroke::new(1.5, ui.visuals().text_color()),
                    egui::StrokeKind::Inside,
                );
            }
        }
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        self.widgets.insert(
            label.into(),
            [
                response.rect.min.x,
                response.rect.min.y,
                response.rect.max.x,
                response.rect.max.y,
            ],
        );
        response.on_hover_text(label).clicked()
    }
    fn to_screen(&self, rect: Rect, p: Pos2) -> Pos2 {
        rect.min + self.camera + p.to_vec2() * self.zoom
    }
    fn to_world(&self, rect: Rect, p: Pos2) -> Pos2 {
        ((p - rect.min - self.camera) / self.zoom).to_pos2()
    }
    fn fit_canvas(&mut self, rect: Rect) {
        let mut bounds = Rect::NOTHING;
        for node in array(&self.scene["nodes"]) {
            bounds = bounds.union(Rect::from_center_size(
                pos2(num(node, "x"), num(node, "y")),
                vec2(num(node, "w"), num(node, "h") + 35.0),
            ));
        }
        for shape in &self.model.background_shapes {
            bounds = bounds.union(Rect::from_center_size(
                pos2(shape.x as f32, shape.y as f32),
                vec2(shape.w as f32, shape.h as f32),
            ));
        }
        for leg in array(&self.scene["legs"]) {
            for p in array(&leg["points"]) {
                bounds.extend_with(point(p));
            }
        }
        for junction in array(&self.scene["junctions"]) {
            bounds.extend_with(pos2(num(junction, "x"), num(junction, "y")));
        }
        for handle in array(&self.scene["handles"]) {
            if self.mode == "Select" && self.reactions.contains(text(handle, "id")) {
                bounds.extend_with(pos2(num(handle, "x"), num(handle, "y")));
            }
        }
        for label in &self.labels {
            let b = &label["bounds"];
            bounds = bounds.union(Rect::from_min_max(
                pos2(b[0].as_f64().unwrap() as f32, b[1].as_f64().unwrap() as f32),
                pos2(b[2].as_f64().unwrap() as f32, b[3].as_f64().unwrap() as f32),
            ));
        }
        if !bounds.is_finite() {
            return;
        }
        self.zoom = ((rect.width() - 80.0) / bounds.width().max(100.0))
            .min((rect.height() - 80.0) / bounds.height().max(100.0))
            .clamp(f32::MIN_POSITIVE, 3.0);
        self.camera = rect.size() / 2.0 - bounds.center().to_vec2() * self.zoom;
    }
    fn seek(&mut self, time: f64) {
        let Some(solution) = &self.solution else {
            return;
        };
        let times = array(&solution["times"]);
        if times.is_empty() {
            return;
        }
        self.time = time.clamp(
            times[0].as_f64().unwrap(),
            times.last().unwrap().as_f64().unwrap(),
        );
        let mut lo = 0;
        let mut hi = times.len() - 1;
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if times[mid].as_f64().unwrap() <= self.time {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let a = times[lo].as_f64().unwrap();
        let b = times[hi].as_f64().unwrap();
        let f = if b == a {
            1.0
        } else {
            (self.time - a) / (b - a)
        };
        let mix = |key: &str| {
            array(&solution[key][lo])
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let start = v.as_f64().unwrap();
                    let end = solution[key][hi][i].as_f64().unwrap();
                    // Preserve exact samples across large concentration jumps.
                    if f == 0.0 {
                        start
                    } else if f == 1.0 {
                        end
                    } else {
                        start + (end - start) * f
                    }
                })
                .collect::<Vec<_>>()
        };
        self.values = mix("values");
        self.distances = mix("distances");
        self.fluxes = mix("fluxes");
        self.parameter_values = if solution["parameterValues"].is_array() {
            mix("parameterValues")
        } else {
            Vec::new()
        };
        if self.follow_plot {
            follow_time(
                &mut self.plot_view,
                self.time,
                [
                    times[0].as_f64().unwrap(),
                    if self.live_active {
                        self.sim_end
                    } else {
                        times.last().unwrap().as_f64().unwrap()
                    },
                ],
            );
        }
        self.refresh_node_fills();
    }
    fn reset_plot(&mut self) {
        let Some(solution) = &self.solution else {
            return;
        };
        let maximum = array(&solution["ranges"])
            .iter()
            .map(|r| r["max"].as_f64().unwrap_or(0.0))
            .fold(0.0_f64, f64::max);
        self.plot_view = [
            solution["times"][0].as_f64().unwrap(),
            array(&solution["times"]).last().unwrap().as_f64().unwrap(),
            0.0,
            (maximum * 1.08).max(1e-12),
        ];
    }
    fn process_events(&mut self) {
        let events: Value = serde_json::from_str(&poll()).unwrap_or(json!([]));
        for event in array(&events) {
            match text(event, "kind") {
                "model" => {
                    if !event["data"]["species"].is_array()
                        || !event["data"]["reactions"].is_array()
                    {
                        self.status = "The file does not contain a PathwayDesigner model.".into();
                        continue;
                    }
                    let loaded = self.apply(
                        "scene",
                        json!({"model":event["data"],"species":[],"reactions":[]}),
                        true,
                    );
                    self.fit = true;
                    self.mode = "Select".into();
                    self.pending.clear();
                    if loaded {
                        self.background_selected = None;
                        self.status = "Model loaded.".into();
                    }
                }
                "simulation" => {
                    self.initialize_visualization(&event["data"]["solution"]);
                    self.solution = Some(Rc::new(event["data"]["solution"].clone()));
                    self.hidden.clear();
                    self.solving = false;
                    self.reset_plot();
                    self.follow_plot = true;
                    self.plot_view[1] =
                        self.plot_view[0] + (self.plot_view[1] - self.plot_view[0]) * 0.2;
                    self.seek(self.sim_start);
                    self.playing = true;
                    self.status =
                        "Diffsol BDF trajectory ready; playback samples stored results.".into();
                }
                "live-started" => {
                    self.initialize_visualization(&event["data"]["solution"]);
                    self.solution = Some(Rc::new(event["data"]["solution"].clone()));
                    self.live_controls = event["data"]["controls"].clone();
                    self.live_controls["state"] = event["data"]["state"].clone();
                    self.live_controls["observed"] = event["data"]["observed"].clone();
                    self.live_controls["parameterValues"] =
                        event["data"]["parameterValues"].clone();
                    self.live_active = true;
                    self.live_pending = false;
                    self.live_head = true;
                    self.live_done = false;
                    self.presentation_delay = 0.1;
                    self.solving = false;
                    self.hidden.clear();
                    self.reset_plot();
                    self.plot_view[1] = self.sim_start + (self.sim_end - self.sim_start) * 0.2;
                    self.follow_plot = true;
                    self.seek(self.sim_start);
                    self.playing = true;
                    self.last_live_send = self.last_frame;
                    self.status = "Live Diffsol session running. Select a species or reaction to perturb it at the current time.".into();
                }
                "live" => {
                    if !self.live_active {
                        continue;
                    }
                    self.live_pending = false;
                    let data = &event["data"];
                    let history_limit = self
                        .solution
                        .as_ref()
                        .and_then(|s| s["historyLimit"].as_u64())
                        .unwrap_or(5000) as usize;
                    for row in array(&data["rows"]) {
                        self.observe_fill_range(
                            row["times"].as_f64().unwrap(),
                            &row["values"],
                            history_limit,
                        );
                    }
                    if data["controls"].is_object() {
                        self.live_controls = data["controls"].clone();
                    }
                    self.live_controls["state"] = data["state"].clone();
                    self.live_controls["observed"] = data["observed"].clone();
                    self.live_controls["parameterValues"] = data["parameterValues"].clone();
                    if let Some(solution) = &mut self.solution {
                        let solution = Rc::make_mut(solution);
                        for row in array(&data["rows"]) {
                            for key in [
                                "times",
                                "values",
                                "states",
                                "fluxes",
                                "distances",
                                "parameterValues",
                            ] {
                                solution[key].as_array_mut().unwrap().push(row[key].clone());
                            }
                            for (i, v) in array(&row["values"]).iter().enumerate() {
                                let value = v.as_f64().unwrap();
                                let range = &mut solution["ranges"][i];
                                range["min"] = json!(range["min"].as_f64().unwrap().min(value));
                                range["max"] = json!(range["max"].as_f64().unwrap().max(value));
                            }
                            let maximum = array(&row["fluxes"])
                                .iter()
                                .map(|v| v.as_f64().unwrap().abs())
                                .fold(0.0_f64, f64::max);
                            solution["maxFlux"] =
                                json!(solution["maxFlux"].as_f64().unwrap_or(0.0).max(maximum));
                        }
                        let limit = solution["historyLimit"].as_u64().unwrap_or(5000) as usize;
                        let excess = array(&solution["times"]).len().saturating_sub(limit);
                        if excess > 0 {
                            for key in [
                                "times",
                                "values",
                                "states",
                                "fluxes",
                                "distances",
                                "parameterValues",
                            ] {
                                solution[key].as_array_mut().unwrap().drain(..excess);
                            }
                        }
                        solution["steps"] = data["steps"].clone();
                        solution["perturbations"]
                            .as_array_mut()
                            .unwrap()
                            .extend(array(&data["perturbations"]).iter().cloned());
                    }
                    self.live_done = data["done"] == true;
                    if self.live_head
                        && (!self.playing || !array(&data["perturbations"]).is_empty())
                    {
                        self.seek(data["time"].as_f64().unwrap_or(self.time));
                        self.presentation_delay = 0.1;
                    }
                    if self.follow_plot
                        && let Some(solution) = &self.solution
                    {
                        let maximum = array(&solution["ranges"])
                            .iter()
                            .map(|r| r["max"].as_f64().unwrap_or(0.0))
                            .fold(0.0_f64, f64::max);
                        self.plot_view[3] = self.plot_view[3].max((maximum * 1.08).max(1e-12));
                    }
                    if let Some(error) = array(&data["errors"]).last() {
                        self.status = format!(
                            "Perturbation rejected: {}",
                            error.as_str().unwrap_or("Invalid value.")
                        );
                    } else if let Some(change) = array(&data["perturbations"]).last() {
                        self.status = format!(
                            "Applied {} {} = {} at t={}; integration continues from this state.",
                            text(change, "kind"),
                            text(change, "id"),
                            change["value"],
                            change["time"]
                        );
                    } else if data["done"] == true {
                        self.status = "Live session reached its end time. You can still perturb the final state, inspect history or finish the recording.".into();
                    }
                }
                "error" => {
                    self.solving = false;
                    self.playing = false;
                    self.live_active = false;
                    self.live_pending = false;
                    self.status = event["data"].as_str().unwrap_or("Unknown error.").into();
                }
                "antimony-file" => {
                    self.antimony = event["data"].as_str().unwrap_or("").into();
                    self.antimony_error = None;
                    self.show_antimony = true;
                }
                _ => {}
            }
        }
    }
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let file_response = ui.menu_button("File", |ui| {
                if self.button(ui, "New") {
                    self.apply("new", json!({}), true);
                    self.fit = true;
                    ui.close();
                }
                if self.button(ui, "Open JSON") {
                    send("open", "{}");
                    ui.close();
                }
                if self.button(ui, "Open Antimony") {
                    send("open-antimony", "{}");
                    ui.close();
                }
                if self.button(ui, "Save JSON") {
                    send("save", &self.model_view.to_string());
                    ui.close();
                }
                if self.button(ui, "Export diagram PNG") {
                    self.export(false, false);
                    ui.close();
                }
                if self.button(ui, "Print / PDF") {
                    self.export(false, true);
                    ui.close();
                }
                if self.button(ui, "Export SBML") {
                    send("sbml", &self.model_view.to_string());
                    ui.close();
                }
            });
            record_field(ui, "File", &file_response.response);
            let edit_response = ui.menu_button("Edit", |ui| {
                if self.button(ui, "Undo") {
                    self.undo(false);
                    ui.close();
                }
                if self.button(ui, "Redo") {
                    self.undo(true);
                    ui.close();
                }
                if self.button(ui, "Select all") {
                    self.select_all();
                    ui.close();
                }
                if self.button(ui, "Delete") {
                    self.delete_selection();
                    ui.close();
                }
                if self.button(ui, "Lock / unlock") {
                    self.apply("lock", json!({}), true);
                    ui.close();
                }
                if self.button(ui, "Create alias") {
                    self.apply("alias", json!({}), true);
                    ui.close();
                }
            });
            record_field(ui, "Edit", &edit_response.response);
            let align_response = ui.menu_button("Align", |ui| {
                for mode in [
                    "left",
                    "center",
                    "right",
                    "top",
                    "middle",
                    "bottom",
                    "distribute-horizontal",
                    "distribute-vertical",
                ] {
                    if self.button(ui, mode) {
                        self.apply("align", json!({"alignment":mode}), true);
                        ui.close();
                    }
                }
            });
            record_field(ui, "Align", &align_response.response);
            if self.button(ui, "Help") {
                self.show_help = !self.show_help;
            }
            if self.button(ui, "Preferences") {
                self.show_preferences = !self.show_preferences;
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (label, action) in [
                ("Alias", "alias"),
                ("Straight", "straight"),
                ("Bezier", "bezier"),
                ("Smooth junction", "smooth"),
                ("Make nice", "nice"),
                ("Auto layout", "layout"),
            ] {
                if self.icon_button(ui, label) {
                    self.apply(action, json!({}), true);
                    if action == "layout" {
                        self.fit = true;
                    }
                }
            }
            if self.icon_button(ui, "Random network") {
                self.show_random = true;
            }
            if self.button(ui, "Fit view") {
                self.fit = true;
            }
            let response = ui.checkbox(&mut self.grid_visible, "Grid");
            record_field(ui, "Grid", &response);
            let response = ui.checkbox(&mut self.snap_to_grid, "Snap to grid")
                .on_hover_text("Snap dragged species and reaction junctions to the model grid. Group spacing is preserved, even when the grid is hidden.");
            record_field(ui, "Snap to grid", &response);
            ui.separator();
            ui.label("Model labels:");
            let mut reaction_labels = self.model.show_reaction_labels;
            let response = ui.checkbox(&mut reaction_labels, "Reaction labels")
                .on_hover_text("Show or hide reaction information on the model: reaction IDs, kinetic parameters, activity and flux. Does not change simulation.");
            record_field(ui, "Reaction labels", &response);
            let mut changed = response.changed();
            let mut concentration_labels = self.model.show_concentration_labels;
            let response = ui.checkbox(&mut concentration_labels, "Concentration labels")
                .on_hover_text("Show or hide node concentration labels on the model. Node names, raw concentration tooltips and simulation values are unchanged.");
            record_field(ui, "Concentration labels", &response);
            changed |= response.changed();
            if changed {
                let mut model = self.model.clone();
                model.show_reaction_labels = reaction_labels;
                model.show_concentration_labels = concentration_labels;
                self.apply("scene", json!({"model":model}), true);
            }
            if self.button(ui, "Generated Model") {
                self.show_model = !self.show_model;
            }
            if self.button(ui, "Antimony") {
                self.show_antimony = true;
                self.export_antimony();
            }
        });
        ui.small("Ctrl/Shift-click: multi-select | Drag empty space: box select | Alt/middle-drag: pan | Wheel: zoom | Drag straight Bezier handles: direction/tension");
    }
    fn tools(&mut self, ui: &mut egui::Ui) {
        let response = ui
            .button(if self.tools_expanded {
                "<< Tools"
            } else {
                ">>"
            })
            .on_hover_text(if self.tools_expanded {
                "Collapse tools"
            } else {
                "Expand tools"
            });
        record_field(ui, "Toggle tools", &response);
        if response.clicked() {
            self.tools_expanded = !self.tools_expanded;
        }
        if self.tools_expanded {
            ui.separator();
            for mode in [
                "Select",
                "Species",
                "Uni-Uni",
                "Bi-Uni",
                "Bi-Bi",
                "Uni-Bi",
                "Background",
            ] {
                let response = ui.selectable_label(self.mode == mode, mode);
                self.widgets.insert(
                    mode.into(),
                    [
                        response.rect.min.x,
                        response.rect.min.y,
                        response.rect.max.x,
                        response.rect.max.y,
                    ],
                );
                if response.clicked() {
                    self.mode = mode.into();
                    self.pending.clear();
                }
            }
        }
    }
    fn simulation_settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!self.live_active && !self.solving, |ui| {
                ui.label("Start");
                let response = ui.add(egui::TextEdit::singleline(&mut self.sim_start_draft).desired_width(65.0).hint_text("e.g. 0"));
                record_field(ui, "Simulation start", &response);
                ui.label("End");
                let response = ui.add(egui::TextEdit::singleline(&mut self.sim_end_draft).desired_width(65.0).hint_text("e.g. 50"));
                record_field(ui, "Simulation end", &response);
            });
            ui.label("Steps");
            let response = ui.add(egui::TextEdit::singleline(&mut self.sim_steps_draft).desired_width(65.0).hint_text("e.g. 1"))
                .on_hover_text("Display increment only: time readout and graph X labels. Does not change integration or sampling. Crowded labels are thinned to multiples of Steps.");
            record_field(ui, "Simulation steps", &response);
        });
    }
    fn pending_setup(&self) -> Result<[f64; 3], String> {
        super::ui_layout::simulation_setup(
            &self.sim_start_draft,
            &self.sim_end_draft,
            &self.sim_steps_draft,
        )
    }
    fn open_simulation_setup(&mut self) {
        self.playing = false;
        self.simulation_open = true;
        self.properties_open = false;
        self.model_data_open = false;
        self.selection_open = false;
        self.recording_open = false;
        self.setup_confirmed = false;
        self.sim_start_draft = "0".into();
        self.sim_end_draft = "50".into();
        self.sim_steps_draft = "1".into();
        if !self.fill_max_manual {
            self.fill_max = self
                .model
                .species
                .iter()
                .filter(|s| s.alias_of.is_none())
                .map(|s| s.initial_value)
                .fold(0.0_f64, f64::max);
            if self.fill_max <= 0.0 {
                self.fill_max = 1.0;
            }
        }
        self.speed = 1.0;
        self.status = "Review Start, End, and Steps, then press Start.".into();
    }
    fn reset_simulation(&mut self) {
        if let Ok([start, end, steps]) = self.pending_setup() {
            self.sim_start = start;
            self.sim_end = end;
            self.display_step = steps;
        }
        self.clear_solution();
        self.simulation_open = true;
        self.properties_open = false;
        self.setup_confirmed = true;
        self.time = self.sim_start;
        self.plot_view = [self.sim_start, self.sim_end, 0.0, 1.0];
        self.follow_plot = true;
        self.hidden.clear();
        self.status = "Reset to Start. Press Start to run again.".into();
    }
    fn simulation_panel(&mut self, ui: &mut egui::Ui) {
        self.simulation_settings(ui);
        let setup = self.pending_setup();
        if let Ok([_, _, steps]) = setup {
            self.display_step = steps;
        } else if let Err(ref error) = setup {
            ui.small(error);
        }
        ui.add_enabled_ui(setup.is_ok() || self.setup_confirmed, |ui| {
            self.visualization_settings(ui);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled_ui(
                        setup.is_ok() && !self.solving && (!self.live_active || self.live_done),
                        |ui| self.button(ui, "Start"),
                    )
                    .inner
                {
                    self.start_simulation();
                }
                if ui
                    .add_enabled_ui(self.live_active && !self.live_done, |ui| {
                        self.button(ui, if self.playing { "Pause" } else { "Resume" })
                    })
                    .inner
                {
                    if !self.playing {
                        self.live_head = true;
                        if let Some(end) = self
                            .solution
                            .as_ref()
                            .and_then(|s| array(&s["times"]).last())
                            .and_then(Value::as_f64)
                        {
                            self.seek(end);
                        }
                        self.last_live_send = self.last_frame;
                        self.presentation_delay = 0.1;
                    }
                    self.playing = !self.playing;
                }
                if ui
                    .add_enabled_ui(self.live_active || self.solving, |ui| {
                        self.button(ui, "Stop")
                    })
                    .inner
                {
                    self.stop_run();
                }
                if self.button(ui, "Reset") {
                    self.reset_simulation();
                }
                let (time, start) = if self.setup_confirmed {
                    (self.time, self.sim_start)
                } else {
                    let start = setup.as_ref().map_or(0.0, |v| v[0]);
                    (start, start)
                };
                let time = super::ui_layout::displayed_time(time, start, self.display_step);
                ui.label(format!(
                    "Time: {}",
                    super::ui_layout::time_label(time, start, self.display_step)
                ));
            });
            ui.horizontal(|ui| {
                ui.label("Speed");
                ui.spacing_mut().slider_width = (ui.available_width()-65.0).max(80.0);
                let response = ui.add(egui::Slider::new(&mut self.speed,0.1..=10.0).logarithmic(true).show_value(false))
                    .on_hover_text("Simulation time per real-time second. Changes pacing without restarting the solver or changing kinetics.");
                record_field(ui,"Simulation speed",&response);
                ui.label(format!("{:.2}x",self.speed));
            });
            if self.setup_confirmed && self.solution.is_some() {
                self.plot(ui);
            } else {
                let view = if self.setup_confirmed {
                    self.plot_view
                } else {
                    setup.map_or([0.0, 1.0, 0.0, 1.0], |[start, end, _]| {
                        [start, end, 0.0, 1.0]
                    })
                };
                let (outer, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), ui.available_height().max(120.0)),
                    Sense::hover(),
                );
                let rect =
                    Rect::from_min_max(outer.min + vec2(65.0, 10.0), outer.max - vec2(20.0, 30.0));
                self.plot_rect = rect;
                self.paint_plot_axes(ui, outer, rect, view, view[0]);
            }
        });
    }
    fn visualization_settings(&mut self, ui: &mut egui::Ui) {
        ui.label("Visualization Mode");
        let response = egui::ComboBox::from_id_salt("visualization-mode")
            .selected_text(self.visualization_mode.label())
            .width(ui.available_width().min(300.0))
            .show_ui(ui, |ui| {
                for mode in VisualizationMode::ALL {
                    let response =
                        ui.selectable_value(&mut self.visualization_mode, mode, mode.label());
                    record_field(ui, mode.label(), &response);
                    response.on_hover_text(mode.description());
                }
            })
            .response;
        record_field(ui, "Visualization Mode", &response);
        response.on_hover_text(self.visualization_mode.description());
        if self.visualization_mode == VisualizationMode::Fixed {
            ui.horizontal_wrapped(|ui| {
                ui.label("Full-scale concentration");
                let speed = (self.fill_max*0.01).max(f64::MIN_POSITIVE);
                let response = ui.add(egui::DragValue::new(&mut self.fill_max).range(f64::MIN_POSITIVE..=f64::MAX)
                    .speed(speed).custom_formatter(|value,_|format_number(value)));
                if response.changed() { self.fill_max_manual = true; }
                record_field(ui,"Full-scale concentration",&response);
                response.on_hover_text("Shared concentration corresponding to 100% fill. Fixed during the run unless you edit it. Larger values saturate visually; raw concentrations are never capped.");
            });
        }
        if self.visualization_mode == VisualizationMode::Hill {
            ui.horizontal_wrapped(|ui| {
                ui.label("Hill coefficient (n)");
                let response = ui.add(egui::DragValue::new(&mut self.hill_n).range(0.01..=100.0).speed(0.05));
                record_field(ui, "Hill coefficient", &response);
                ui.label("Half-saturation (K)");
                let speed = (self.hill_k * 0.01).max(f64::MIN_POSITIVE);
                let response = ui.add(egui::DragValue::new(&mut self.hill_k).range(f64::MIN_POSITIVE..=f64::MAX)
                    .speed(speed).custom_formatter(|value, _| format_number(value)));
                record_field(ui, "Half-saturation", &response);
                response.on_hover_text("Positive concentration in the model's concentration units; gives 50% fill. Applies to every species for visualization only.");
            });
        }
        if matches!(
            self.visualization_mode,
            VisualizationMode::Relative | VisualizationMode::FoldChange
        ) && self.initial_concentrations.iter().any(|&v| v <= 0.0)
        {
            ui.small("Nonpositive starting concentrations: baseline-relative fill is undefined and shown empty; hover for raw values.");
        }
        self.refresh_node_fills();
    }
    fn species_fill(&self, index: usize) -> f64 {
        self.node_fills.get(index).copied().unwrap_or(0.0)
    }
    fn initialize_visualization(&mut self, solution: &Value) {
        self.initial_concentrations = array(&solution["values"][0])
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        if !self.fill_max_manual {
            self.fill_max = self
                .initial_concentrations
                .iter()
                .copied()
                .fold(0.0_f64, f64::max);
            if self.fill_max <= 0.0 {
                self.fill_max = 1.0;
            }
        }
        self.fill_history.clear();
        let limit = solution["historyLimit"].as_u64().unwrap_or(5000) as usize;
        for (time, values) in array(&solution["times"])
            .iter()
            .zip(array(&solution["values"]))
        {
            self.observe_fill_range(time.as_f64().unwrap(), values, limit);
        }
    }
    fn observe_fill_range(&mut self, time: f64, values: &Value, limit: usize) {
        let values = array(values)
            .iter()
            .map(|value| value.as_f64().unwrap())
            .collect::<Vec<_>>();
        self.fill_history.push(time, &values, limit);
    }
    fn refresh_node_fills(&mut self) {
        let Some(solution) = &self.solution else {
            self.node_fills.clear();
            return;
        };
        // Keep the normalization envelope on the same presentation clock as the concentrations.
        self.fill_ranges = self.fill_history.at(if self.live_active && self.live_head {
            self.time
        } else {
            f64::INFINITY
        });
        self.node_fills = self
            .values
            .iter()
            .enumerate()
            .map(|(index, &value)| {
                let observed = &solution["ranges"][index];
                let range = self
                    .fill_ranges
                    .get(index)
                    .copied()
                    .unwrap_or(ConcentrationRange {
                        min: observed["min"].as_f64().unwrap_or(0.0),
                        max: observed["max"].as_f64().unwrap_or(0.0),
                        positive_min: f64::INFINITY,
                    });
                self.visualization_mode.fill(
                    value,
                    range,
                    self.initial_concentrations
                        .get(index)
                        .copied()
                        .unwrap_or(0.0),
                    self.hill_n,
                    self.hill_k,
                    self.fill_max,
                )
            })
            .collect();
    }
    fn start_simulation(&mut self) {
        let [start, end, steps] = match self.pending_setup() {
            Ok(setup) => setup,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        self.sim_start = start;
        self.sim_end = end;
        self.display_step = steps;
        if let Err(error) = simulation::CompiledModel::new(&self.model, self.sim_start, None) {
            self.status = error;
            return;
        }
        let boundaries: Vec<_> = self
            .model
            .species
            .iter()
            .filter(|s| s.alias_of.is_none() && (s.is_boundary || s.is_constant))
            .map(|s| s.id.clone())
            .collect();
        self.clear_solution();
        self.setup_confirmed = true;
        self.simulation_open = true;
        self.properties_open = false;
        self.recording_open = false;
        self.solving = true;
        self.mode = "Select".into();
        self.pending.clear();
        self.status = "Starting Rust Diffsol BDF simulation...".into();
        send(
            "simulate",
            &json!({"model":self.model,"options":{
                "start":self.sim_start,"end":self.sim_end,"boundaries":boundaries,"live":true
            }})
            .to_string(),
        );
    }
    fn undo(&mut self, redo: bool) {
        let next = if redo {
            self.future.pop()
        } else {
            self.history.pop()
        };
        if let Some(next) = next {
            if redo {
                self.history.push(self.model.to_value());
            } else {
                self.future.push(self.model.to_value());
            }
            self.apply(
                "scene",
                json!({"model":next,"species":[],"reactions":[]}),
                false,
            );
        }
    }
    fn select_all(&mut self) {
        self.background_selected = None;
        self.species = array(&self.model_view["species"])
            .iter()
            .map(|s| text(s, "id").into())
            .collect();
        self.reactions = array(&self.model_view["reactions"])
            .iter()
            .map(|s| text(s, "id").into())
            .collect();
    }
    fn delete_selection(&mut self) {
        if let Some(id) = self.background_selected.clone() {
            let mut model = self.model.clone();
            model.background_shapes.retain(|shape| shape.id != id);
            self.apply("scene", json!({"model":model}), true);
        } else {
            self.apply("delete", json!({}), true);
        }
    }
    fn add_background(&mut self, bounds: Rect) {
        let mut model = self.model.clone();
        let id = (1..)
            .map(|i| format!("bg{i}"))
            .find(|id| !model.background_shapes.iter().any(|s| &s.id == id))
            .unwrap();
        model.background_shapes.push(BackgroundShape {
            id: id.clone(),
            x: bounds.center().x as f64,
            y: bounds.center().y as f64,
            w: bounds.width().max(10.0) as f64,
            h: bounds.height().max(10.0) as f64,
            shape: "rounded".into(),
            color: "#93c5fd".into(),
            opacity: 0.3,
        });
        self.species.clear();
        self.reactions.clear();
        self.background_selected = None;
        if self.apply("scene", json!({"model":model}), true) {
            self.background_selected = Some(id);
            self.mode = "Select".into();
            if !self.simulation_open {
                self.open_selection_properties();
            }
            self.status = "Background added. Drag to move; drag a corner to resize. Reactions always stay above it.".into();
        }
    }
    fn background_inspector(&mut self, ui: &mut egui::Ui) {
        let Some(index) = self
            .model
            .background_shapes
            .iter()
            .position(|s| Some(&s.id) == self.background_selected.as_ref())
        else {
            return;
        };
        let mut value = serde_json::to_value(&self.model.background_shapes[index]).unwrap();
        ui.label("Presentation only. Always behind reactions and species.");
        let mut changed = combo(
            ui,
            "Background shape",
            &mut value,
            "shape",
            &BackgroundShape::SHAPES,
        );
        changed |= color_field(ui, "Background color", &mut value, "color");
        let mut opacity = value["opacity"].as_f64().unwrap();
        let response = ui
            .horizontal(|ui| {
                ui.label("Opacity");
                let response = ui.add(egui::Slider::new(&mut opacity, 0.0..=1.0).show_value(false));
                ui.label(format!("{:.0}%", opacity * 100.0));
                response
            })
            .inner;
        record_field(ui, "Background opacity", &response);
        if response.changed() {
            value["opacity"] = json!(opacity);
            changed = true;
        }
        changed |= number_field(ui, "Background X", &mut value, "x", -1e15);
        changed |= number_field(ui, "Background Y", &mut value, "y", -1e15);
        changed |= number_field(ui, "Background width", &mut value, "w", 1.0);
        changed |= number_field(ui, "Background height", &mut value, "h", 1.0);
        if changed {
            let mut model = self.model.to_value();
            model["backgroundShapes"][index] = value;
            self.apply("scene", json!({"model":model}), true);
        }
        if self.button(ui, "Delete background") {
            self.delete_selection();
        }
    }
    fn export(&self, plot: bool, print: bool) {
        send(if print{"print"}else{"png"},&json!({
            "kind":if plot{"plot"}else{"network"},"scene":self.scene,
            "polygons":self.scene["polygons"],"view":self.plot_view,"hidden":self.hidden,
            "camera":[self.camera.x,self.camera.y,self.zoom],"area":[self.canvas_rect.width(),self.canvas_rect.height()],"time":self.time,
            "labels":self.labels,"backgroundShapes":self.model.background_shapes,
            "nodeFills":self.solution.as_ref().map(|s|array(&s["species"]).iter().enumerate()
                .map(|(i,s)|(text(s,"id").to_owned(),self.species_fill(i))).collect::<BTreeMap<_,_>>()),
            "xTicks":super::ui_layout::time_ticks([self.plot_view[0],self.plot_view[1]], self.sim_start,self.display_step,12)
                .into_iter().map(|time|json!({"time":time,"label":super::ui_layout::time_label(time,self.sim_start,self.display_step)})).collect::<Vec<_>>()
        }).to_string());
    }
    fn inspector(&mut self, ui: &mut egui::Ui) {
        let selected_species = self.species.iter().next().cloned();
        let selected_reaction = self.reactions.iter().next().cloned();
        ui.label(format!(
            "{} species / {} reactions selected",
            self.species.len(),
            self.reactions.len()
        ));
        let mut updated = self.model.to_value();
        let mut changed = false;
        let mut command = None;
        if let Some(id) = selected_species {
            let i = array(&self.model_view["species"])
                .iter()
                .position(|s| text(s, "id") == id)
                .unwrap();
            let mut s = self.model_view["species"][i].clone();
            if self.id_target != id {
                self.id_target = id.clone();
                self.id_draft = id.clone();
            }
            ui.label("Species ID");
            let r = ui.text_edit_singleline(&mut self.id_draft);
            if r.lost_focus() && self.id_draft != id {
                command = Some(("rename-species", json!({"id":id,"value":self.id_draft})));
            }
            if !text(&s, "aliasOf").is_empty() {
                ui.label(format!("Alias of {}", text(&s, "aliasOf")));
                if let Some(primary) = array(&self.model_view["species"])
                    .iter()
                    .position(|node| text(node, "id") == text(&s, "aliasOf"))
                {
                    changed |= check_field(
                        ui,
                        "Boundary species",
                        &mut updated["species"][primary],
                        "isBoundary",
                    );
                    ui.small("Boundary status is shared with the primary species.");
                }
                if self.button(ui, "Go to primary") {
                    self.species = BTreeSet::from([text(&s, "aliasOf").into()]);
                }
            } else {
                changed |= string_field(ui, "Display name", &mut s, "name");
                changed |= combo(
                    ui,
                    "Species type",
                    &mut s,
                    "type",
                    &["metabolite", "protein", "enzyme", "complex"],
                );
                if number_field(ui, "Initial concentration", &mut s, "initialValue", 0.0) {
                    s.as_object_mut().unwrap().remove("initialExpression");
                    changed = true;
                }
                changed |= check_field(ui, "Boundary species", &mut s, "isBoundary");
                changed |= check_field(ui, "Constant", &mut s, "isConstant");
                let mut compartment = text(&s, "compartment").to_owned();
                if model_text(ui, "Compartment (blank = default)", &mut compartment) {
                    s["compartment"] = if compartment.trim().is_empty() {
                        Value::Null
                    } else {
                        json!(compartment)
                    };
                    changed = true;
                }
                let mut initial = text(&s, "initialExpression").to_owned();
                if model_text(ui, "Initial expression (optional)", &mut initial) {
                    if initial.trim().is_empty() {
                        s.as_object_mut().unwrap().remove("initialExpression");
                    } else {
                        s["initialExpression"] = json!(initial);
                    }
                    changed = true;
                }
                changed |= color_field(ui, "Species color", &mut s, "displayColor");
            }
            ui.separator();
            ui.heading("Annotation");
            let mut annotation = self.model.species_annotation(&id);
            let response = ui.add(
                egui::TextEdit::multiline(&mut annotation)
                    .id_salt(("species-annotation", &id))
                    .desired_rows(3)
                    .desired_width(ui.available_width())
                    .hint_text("Notes shown when hovering over this species"),
            );
            record_field(ui, "Species annotation", &response);
            if response.changed() {
                let mut draft = self.model.clone();
                match draft.set_species_annotation(&id, &annotation) {
                    Ok(()) => {
                        updated["annotations"] = json!(draft.annotations);
                        changed = true;
                    }
                    Err(error) => self.status = error,
                }
            }
            if !text(&s, "aliasOf").is_empty() {
                ui.small("Annotation is shared with the primary species.");
            }
            ui.separator();
            changed |= check_field(ui, "Locked", &mut s, "isLocked");
            changed |= number_field(ui, "Width", &mut s, "w", 10.0);
            changed |= number_field(ui, "Height", &mut s, "h", 10.0);
            let shape_changed = combo(
                ui,
                "Shape",
                &mut s["style"],
                "shape",
                &[
                    "rounded",
                    "rectangle",
                    "ellipse",
                    "circle",
                    "capsule",
                    "diamond",
                    "triangle",
                    "pentagon",
                    "hexagon",
                    "octagon",
                    "parallelogram",
                ],
            );
            changed |= shape_changed;
            if shape_changed && text(&s["style"], "shape") == "circle" {
                let size = num(&s, "w").min(num(&s, "h")).max(60.0);
                s["w"] = json!(size);
                s["h"] = json!(size);
            }
            changed |= color_field(ui, "Label color", &mut s["style"], "labelColor");
            changed |= number_field(ui, "Border width", &mut s["style"], "borderWidth", 0.5);
            updated["species"][i] = s;
        } else if let Some(id) = selected_reaction {
            let i = array(&self.model_view["reactions"])
                .iter()
                .position(|r| text(r, "id") == id)
                .unwrap();
            let mut reaction = self.model_view["reactions"][i].clone();
            let info = array(&self.scene["junctions"])
                .iter()
                .find(|r| text(r, "id") == id)
                .cloned()
                .unwrap_or(json!({}));
            if self.id_target != id {
                self.id_target = id.clone();
                self.id_draft = id.clone();
            }
            ui.label("Reaction ID");
            let response = ui.text_edit_singleline(&mut self.id_draft);
            if response.lost_focus() && self.id_draft != id {
                command = Some(("rename-reaction", json!({"id":id,"value":self.id_draft})));
            }
            ui.label(format!("Reaction type: {}", text(&info, "topology")));
            let old = text(&reaction["kinetics"], "type");
            let mut law = if old.is_empty() {
                "custom".to_owned()
            } else {
                old.to_owned()
            };
            let rate_response = egui::ComboBox::from_label("Rate law")
                .selected_text(&law)
                .show_ui(ui, |ui| {
                    let response = ui.selectable_value(&mut law, "custom".into(), "Custom");
                    record_field(ui, "Choice Rate law: custom", &response);
                    for preset in array(&info["allowed"]) {
                        let response = ui.selectable_value(
                            &mut law,
                            text(preset, "id").into(),
                            text(preset, "name"),
                        );
                        record_field(
                            ui,
                            &format!("Choice Rate law: {}", text(preset, "id")),
                            &response,
                        );
                    }
                });
            record_field(ui, "Rate law", &rate_response.response);
            if law != old && !(old.is_empty() && law == "custom") {
                command = Some(("rate", json!({"id":id,"type":law})));
            }
            if law != "custom" && !array(&info["allowed"]).iter().any(|p| text(p, "id") == law) {
                ui.colored_label(
                    Color32::YELLOW,
                    "Imported preset is incompatible; change it to a supported law or Custom.",
                );
            }
            if ["first-order", "michaelis-menten", "hill"].contains(&law.as_str()) {
                let names = array(&reaction["reactants"])
                    .iter()
                    .map(|p| text(p, "id").to_owned())
                    .collect::<Vec<_>>();
                let choices = names.iter().map(String::as_str).collect::<Vec<_>>();
                if !choices.is_empty() {
                    changed |= combo(
                        ui,
                        "Substrate",
                        &mut reaction["kinetics"],
                        "substrate",
                        &choices,
                    );
                }
            }
            ui.label("Rate expression");
            let mut expression = text(&reaction, "kineticLaw").to_owned();
            let response = ui.add(egui::TextEdit::multiline(&mut expression).desired_rows(2));
            if response.changed() {
                reaction["kineticLaw"] = json!(expression);
                reaction["kinetics"]["type"] = json!("custom");
                changed = true;
            }
            ui.label("Reaction constants");
            for constant in array(&info["constants"]) {
                let variable = text(constant, "variable");
                ui.push_id(variable, |ui| {
                    if let Some(p) = array(&updated["parameters"])
                        .iter()
                        .position(|p| text(p, "variable") == variable)
                    {
                        changed |= string_field(
                            ui,
                            &format!("{} ({variable})", text(constant, "key")),
                            &mut updated["parameters"][p],
                            "expression",
                        );
                    } else {
                        ui.colored_label(Color32::YELLOW, format!("Missing constant {variable}"));
                        if self.button(ui, &format!("Supply {variable}")) {
                            updated["parameters"]
                                .as_array_mut()
                                .unwrap()
                                .push(json!({"variable":variable,"expression":"0.1"}));
                            changed = true;
                        }
                    }
                });
            }
            let mut reversible = reaction["isReversible"].as_bool().unwrap_or(false);
            if ui
                .add_enabled(
                    law == "custom",
                    egui::Checkbox::new(&mut reversible, "Reversible (preset-controlled)"),
                )
                .changed()
            {
                reaction["isReversible"] = json!(reversible);
                changed = true;
            }
            changed |= color_field(ui, "Reaction color", &mut reaction["style"], "lineColor");
            if reaction["style"]["junctionColor"].is_null() {
                reaction["style"]["junctionColor"] = json!(text(&info, "junctionColor"));
            }
            changed |= color_field(
                ui,
                "Junction color",
                &mut reaction["style"],
                "junctionColor",
            );
            changed |= number_field(ui, "Line width", &mut reaction["style"], "lineWidth", 0.5);
            changed |= combo(
                ui,
                "Line style",
                &mut reaction["style"],
                "lineStyle",
                &["solid", "dashed", "dotted"],
            );
            let mut visible = reaction["style"]["junctionVisible"]
                .as_bool()
                .unwrap_or(true);
            if ui.checkbox(&mut visible, "Show junction").changed() {
                reaction["style"]["junctionVisible"] = json!(visible);
                changed = true;
            }
            changed |= combo(
                ui,
                "Junction shape",
                &mut reaction["style"],
                "junctionShape",
                &["circle", "square", "diamond"],
            );
            ui.separator();
            ui.label("Reaction graph / stoichiometry");
            let names = array(&self.model_view["species"])
                .iter()
                .map(|s| text(s, "id").to_owned())
                .collect::<Vec<_>>();
            let species_choices = names.iter().map(String::as_str).collect::<Vec<_>>();
            for role in ["reactants", "products"] {
                ui.push_id(role, |ui| {
                    ui.label(role);
                    let mut remove = None;
                    for j in 0..array(&reaction[role]).len() {
                        ui.push_id(j, |ui| {
                            changed |= combo(
                                ui,
                                "Species",
                                &mut reaction[role][j],
                                "id",
                                &species_choices,
                            );
                            changed |= number_field(
                                ui,
                                "Stoichiometric coefficient",
                                &mut reaction[role][j],
                                "stoichiometry",
                                0.000001,
                            );
                            if self.button(ui, "Remove participant") {
                                remove = Some(j);
                            }
                        });
                    }
                    if let Some(j) = remove {
                        reaction[role].as_array_mut().unwrap().remove(j);
                        changed = true;
                    }
                    if !species_choices.is_empty() && self.button(ui, &format!("Add {role}")) {
                        reaction[role]
                            .as_array_mut()
                            .unwrap()
                            .push(json!({"id":species_choices[0],"stoichiometry":1}));
                        changed = true;
                    }
                });
            }
            ui.separator();
            ui.label("Activation / inhibition");
            let mut remove = None;
            for j in 0..array(&reaction["modifiers"]).len() {
                ui.push_id(("modifier", j), |ui| {
                    changed |= combo(
                        ui,
                        "Regulator",
                        &mut reaction["modifiers"][j],
                        "id",
                        &species_choices,
                    );
                    changed |= combo(
                        ui,
                        "Effect",
                        &mut reaction["modifiers"][j],
                        "kind",
                        &["activation", "inhibition", "modifier"],
                    );
                    changed |= number_field(ui, "K", &mut reaction["modifiers"][j], "K", 0.000001);
                    changed |= number_field(ui, "n", &mut reaction["modifiers"][j], "n", 0.000001);
                    if self.button(ui, "Remove regulator") {
                        remove = Some(j);
                    }
                });
            }
            if let Some(j) = remove {
                reaction["modifiers"].as_array_mut().unwrap().remove(j);
                changed = true;
            }
            for kind in ["activation", "inhibition"] {
                if !species_choices.is_empty() && self.button(ui, &format!("Add {kind}")) {
                    reaction["modifiers"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"id":species_choices[0],"kind":kind,"K":1,"n":1}));
                    changed = true;
                }
            }
            updated["reactions"][i] = reaction;
        } else {
            ui.label("Select a species or reaction to edit its properties.");
        }
        if changed {
            self.apply("scene", json!({"model":updated}), true);
        }
        if let Some((action, data)) = command {
            self.apply(action, data, true);
        }
        if self.button(ui, "Delete selection") {
            self.delete_selection();
        }
        ui.separator();
        ui.label(format!(
            "{} species | {} reactions | {} parameters",
            array(&self.model_view["species"]).len(),
            array(&self.model_view["reactions"]).len(),
            array(&self.model_view["parameters"]).len()
        ));
    }
    fn model_properties(&mut self, ui: &mut egui::Ui) {
        let mut model = self.model.clone();
        let mut changed = false;
        self.model_data_open = dropdown(ui, "Model data", self.model_data_open, |ui| {
            changed |= model_text(ui, "Model identifier", &mut model.model_id);
            changed |= model_text(ui, "Model display name", &mut model.model_name);
            ui.label("Parameters");
            let mut remove = None;
            for (i, p) in model.parameters.iter_mut().enumerate() {
                ui.push_id(("parameter-data", i), |ui| {
                    ui.label(&p.variable);
                    changed |=
                        model_text(ui, &format!("Parameter {}", p.variable), &mut p.expression);
                    changed |= ui.checkbox(&mut p.constant, "Constant parameter").changed();
                    if ui.small_button("Remove parameter").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                model.parameters.remove(i);
                changed = true;
            }
            if ui.button("Add parameter").clicked() {
                let id = fresh_id(&model, "p");
                model.parameters.push(Parameter {
                    variable: id,
                    expression: "1".into(),
                    name: String::new(),
                    constant: true,
                    extra: Default::default(),
                });
                changed = true;
            }
            ui.label("Compartments");
            let mut remove = None;
            for (i, c) in model.compartments.iter_mut().enumerate() {
                ui.push_id(("compartment-data", i), |ui| {
                    ui.label(&c.id);
                    changed |= model_text(ui, &format!("Volume {}", c.id), &mut c.size);
                    changed |= ui.checkbox(&mut c.constant, "Constant volume").changed();
                    if ui.small_button("Remove compartment").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                model.compartments.remove(i);
                changed = true;
            }
            if ui.button("Add compartment").clicked() {
                let id = fresh_id(&model, "cell");
                model.compartments.push(Compartment {
                    id,
                    name: String::new(),
                    size: "1".into(),
                    compartment: None,
                    constant: true,
                    extra: Default::default(),
                });
                changed = true;
            }
            ui.label("Assignment / rate rules");
            let mut remove = None;
            for (i, r) in model.assignment_rules.iter_mut().enumerate() {
                ui.push_id(("rule-data", i), |ui| {
                    changed |= model_text(ui, &format!("Rule {i} target"), &mut r.variable);
                    changed |= model_text(ui, &format!("Rule {i} expression"), &mut r.expression);
                    let mut rate = r.kind == RuleKind::Rate;
                    if ui
                        .checkbox(&mut rate, "Rate rule (otherwise assignment)")
                        .changed()
                    {
                        r.kind = if rate {
                            RuleKind::Rate
                        } else {
                            RuleKind::Assignment
                        };
                        changed = true;
                    }
                    if ui.small_button("Remove rule").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                model.assignment_rules.remove(i);
                changed = true;
            }
            if ui.button("Add rule").clicked() {
                let id = fresh_id(&model, "q");
                model.parameters.push(Parameter {
                    variable: id.clone(),
                    expression: "0".into(),
                    name: String::new(),
                    constant: false,
                    extra: Default::default(),
                });
                model.assignment_rules.push(Rule {
                    variable: id,
                    expression: "0".into(),
                    kind: RuleKind::Assignment,
                });
                changed = true;
            }
            ui.label("Events");
            let mut remove = None;
            for (i, event) in model.events.iter_mut().enumerate() {
                ui.push_id(("event-data", i), |ui| {
                    ui.label(&event.id);
                    changed |= model_text(
                        ui,
                        &format!("Event {} trigger", event.id),
                        &mut event.trigger,
                    );
                    for (label, field) in [
                        ("Delay", &mut event.delay),
                        ("Priority", &mut event.priority),
                    ] {
                        let mut text = field.clone().unwrap_or_default();
                        if model_text(ui, label, &mut text) {
                            *field = if text.trim().is_empty() {
                                None
                            } else {
                                Some(text)
                            };
                            changed = true;
                        }
                    }
                    changed |= ui
                        .checkbox(&mut event.from_trigger, "Use trigger-time values")
                        .changed();
                    changed |= ui.checkbox(&mut event.persistent, "Persistent").changed();
                    changed |= ui
                        .checkbox(&mut event.t0, "Trigger initially true (t0)")
                        .changed();
                    let mut remove_assignment = None;
                    for (j, a) in event.assignments.iter_mut().enumerate() {
                        ui.push_id(j, |ui| {
                            changed |= model_text(ui, "Event target", &mut a.variable);
                            changed |= model_text(ui, "Event value", &mut a.expression);
                            if ui.small_button("Remove event assignment").clicked() {
                                remove_assignment = Some(j);
                            }
                        });
                    }
                    if let Some(j) = remove_assignment {
                        event.assignments.remove(j);
                        changed = true;
                    }
                    if ui.small_button("Add event assignment").clicked() {
                        event.assignments.push(EventAssignment {
                            variable: String::new(),
                            expression: "0".into(),
                        });
                        changed = true;
                    }
                    if ui.small_button("Remove event").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                model.events.remove(i);
                changed = true;
            }
            if ui.button("Add event").clicked() {
                let id = fresh_id(&model, "E");
                let target = model
                    .species
                    .first()
                    .map(|s| s.id.clone())
                    .or_else(|| model.parameters.first().map(|p| p.variable.clone()))
                    .unwrap_or_default();
                model.events.push(Event {
                    id,
                    name: String::new(),
                    trigger: "time >= 10".into(),
                    delay: None,
                    priority: None,
                    from_trigger: true,
                    persistent: true,
                    t0: true,
                    assignments: vec![EventAssignment {
                        variable: target,
                        expression: "0".into(),
                    }],
                });
                changed = true;
            }
            ui.label("Annotations");
            let mut remove = None;
            for (i, a) in model.annotations.iter_mut().enumerate() {
                ui.push_id(("annotation", i), |ui| {
                    changed |= model_text(ui, "Annotation target", &mut a.target);
                    changed |= model_text(ui, "Annotation predicate", &mut a.predicate);
                    for (j, value) in a.values.iter_mut().enumerate() {
                        ui.push_id(j, |ui| {
                            changed |= model_text(ui, "Annotation value", value);
                        });
                    }
                    if ui.small_button("Add annotation value").clicked() {
                        a.values.push(String::new());
                        changed = true;
                    }
                    if ui.small_button("Remove annotation").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                model.annotations.remove(i);
                changed = true;
            }
            if ui.button("Add annotation").clicked() {
                model.annotations.push(Annotation {
                    target: "model".into(),
                    predicate: "notes".into(),
                    values: vec![String::new()],
                });
                changed = true;
            }
        });
        if changed {
            self.apply("scene", json!({"model":model}), true);
        }
        if self.model_data_open && self.button(ui, "Validate model") {
            self.status = match self.model.validate().and_then(|_| {
                simulation::CompiledModel::new(&self.model, self.sim_start, None).map(|_| ())
            }) {
                Ok(()) => "Model is valid and ready for Diffsol simulation.".into(),
                Err(e) => e,
            };
        }
    }
    fn node_polygon(&self, node: &Value) -> Vec<Pos2> {
        let center = pos2(num(node, "x"), num(node, "y"));
        let w = num(node, "w");
        let h = num(node, "h");
        let shape = text(node, "shape");
        if let Some(poly) = self.scene["polygons"][shape].as_array() {
            return poly
                .iter()
                .map(|p| {
                    center
                        + vec2(
                            (p[0].as_f64().unwrap() as f32 - 0.5) * w,
                            (p[1].as_f64().unwrap() as f32 - 0.5) * h,
                        )
                })
                .collect();
        }
        if shape == "ellipse" || shape == "circle" {
            let (rx, ry) = if shape == "circle" {
                (w.min(h) / 2.0, w.min(h) / 2.0)
            } else {
                (w / 2.0, h / 2.0)
            };
            return (0..48)
                .map(|i| {
                    let t = i as f32 / 48.0 * std::f32::consts::TAU;
                    center + vec2(t.cos() * rx, t.sin() * ry)
                })
                .collect();
        }
        let radius = if shape == "rectangle" {
            0.0
        } else if shape == "capsule" {
            w.min(h) / 2.0
        } else {
            8.0_f32.min(w / 2.0).min(h / 2.0)
        };
        let mut out = Vec::new();
        for (x, y, start) in [
            (w / 2.0 - radius, h / 2.0 - radius, 0.0),
            (-w / 2.0 + radius, h / 2.0 - radius, 90.0),
            (-w / 2.0 + radius, -h / 2.0 + radius, 180.0),
            (w / 2.0 - radius, -h / 2.0 + radius, 270.0),
        ] {
            for i in 0..=8 {
                let t = (start + i as f32 * 90.0 / 8.0).to_radians();
                out.push(center + vec2(x + radius * t.cos(), y + radius * t.sin()));
            }
        }
        out
    }
    fn hit(&self, p: Pos2) -> Option<(String, String)> {
        for node in array(&self.scene["nodes"]).iter().rev() {
            if polygon_contains(&self.node_polygon(node), p) {
                return Some(("species".into(), text(node, "id").into()));
            }
        }
        for r in array(&self.scene["junctions"]) {
            if p.distance(pos2(num(r, "x"), num(r, "y"))) < 12.0 / self.zoom {
                return Some(("reaction".into(), text(r, "id").into()));
            }
        }
        for leg in array(&self.scene["legs"]) {
            for pair in array(&leg["points"]).windows(2) {
                let a = point(&pair[0]);
                let b = point(&pair[1]);
                let d = b - a;
                let t = ((p - a).dot(d) / d.length_sq().max(1e-8)).clamp(0.0, 1.0);
                if p.distance(a + d * t) < 7.0 / self.zoom {
                    return Some(("reaction".into(), text(leg, "id").into()));
                }
            }
        }
        None
    }
    fn background_target(&self, p: Pos2) -> Option<(String, Option<Pos2>)> {
        if let Some(shape) = self
            .model
            .background_shapes
            .iter()
            .find(|s| Some(&s.id) == self.background_selected.as_ref())
        {
            let rect = Rect::from_center_size(
                pos2(shape.x as f32, shape.y as f32),
                vec2(shape.w as f32, shape.h as f32),
            );
            let corners = [
                rect.left_top(),
                rect.right_top(),
                rect.right_bottom(),
                rect.left_bottom(),
            ];
            for (i, corner) in corners.iter().enumerate() {
                if p.distance(*corner) * self.zoom < 9.0 {
                    return Some((shape.id.clone(), Some(corners[(i + 2) % 4])));
                }
            }
        }
        self.model
            .background_shapes
            .iter()
            .rev()
            .find(|s| polygon_contains(&self.node_polygon(&serde_json::to_value(s).unwrap()), p))
            .map(|s| (s.id.clone(), None))
    }
    fn canvas(&mut self, ui: &mut egui::Ui, size: Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let resized = self.canvas_rect.is_finite()
            && (self.canvas_rect.size() - rect.size()).abs().max_elem() > 0.5;
        self.canvas_rect = rect;
        let fitting = self.fit || resized;
        if fitting {
            self.fit_canvas(rect);
            self.fit = false;
        }
        let ctx = ui.ctx().clone();
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        let additive = ctx.input(|i| i.modifiers.shift || i.modifiers.ctrl || i.modifiers.command);
        let pan =
            ctx.input(|i| i.modifiers.alt || i.pointer.button_down(egui::PointerButton::Middle));
        if let Some(p) = pointer {
            let world = self.to_world(rect, p);
            if response.hovered() {
                let wheel = ctx.input(|i| i.smooth_scroll_delta.y);
                if wheel != 0.0 {
                    let zoom = (self.zoom * (wheel * 0.002).exp()).clamp(0.1, 6.0);
                    self.camera = (p - rect.min) - world.to_vec2() * zoom;
                    self.zoom = zoom;
                }
                if pan && ctx.input(|i| i.pointer.any_pressed()) {
                    self.drag = Some(Drag {
                        kind: "pan".into(),
                        start: p,
                        camera: self.camera,
                        model: self.model.to_value(),
                        handle: Value::Null,
                        committed: false,
                    });
                } else if self.mode == "Background" && ctx.input(|i| i.pointer.primary_pressed()) {
                    self.drag = Some(Drag {
                        kind: "background-create".into(),
                        start: world,
                        camera: self.camera,
                        model: self.model.to_value(),
                        handle: Value::Null,
                        committed: false,
                    });
                } else if self.mode == "Select" && ctx.input(|i| i.pointer.primary_pressed()) {
                    let handle = array(&self.scene["handles"])
                        .iter()
                        .find(|h| {
                            self.reactions.contains(text(h, "id"))
                                && p.distance(self.to_screen(rect, pos2(num(h, "x"), num(h, "y"))))
                                    < 9.0
                        })
                        .cloned();
                    if let Some(handle) = handle {
                        self.drag = Some(Drag {
                            kind: "control".into(),
                            start: world,
                            camera: self.camera,
                            model: self.model.to_value(),
                            handle,
                            committed: false,
                        });
                    } else if let Some((kind, id)) = self.hit(world) {
                        self.background_selected = None;
                        let selected = if kind == "species" {
                            self.species.contains(&id)
                        } else {
                            self.reactions.contains(&id)
                        };
                        if !additive && !selected {
                            self.species.clear();
                            self.reactions.clear();
                        }
                        let set = if kind == "species" {
                            &mut self.species
                        } else {
                            &mut self.reactions
                        };
                        if additive && selected {
                            set.remove(&id);
                        } else {
                            set.insert(id.clone());
                            if self.live_active {
                                self.open_perturbation(&kind, &id);
                            } else if !self.simulation_open {
                                self.open_selection_properties();
                            }
                        }
                        self.drag = Some(Drag {
                            kind: "move".into(),
                            start: world,
                            camera: self.camera,
                            model: self.model.to_value(),
                            handle: json!({"kind":kind,"id":id}),
                            committed: false,
                        });
                    } else if let Some((id, anchor)) = self.background_target(world) {
                        self.species.clear();
                        self.reactions.clear();
                        self.background_selected = Some(id.clone());
                        if !self.simulation_open {
                            self.open_selection_properties();
                        }
                        self.drag = Some(Drag {
                            kind: if anchor.is_some() {
                                "background-resize"
                            } else {
                                "background-move"
                            }
                            .into(),
                            start: world,
                            camera: self.camera,
                            model: self.model.to_value(),
                            handle: json!({"id":id,"anchor":anchor.map(|p|json!([p.x,p.y]))}),
                            committed: false,
                        });
                    } else {
                        if !additive {
                            self.species.clear();
                            self.reactions.clear();
                            self.background_selected = None;
                        }
                        self.drag = Some(Drag {
                            kind: "box".into(),
                            start: world,
                            camera: self.camera,
                            model: self.model.to_value(),
                            handle: Value::Null,
                            committed: false,
                        });
                    }
                }
            }
            if let Some(mut drag) = self.drag.take() {
                if ctx.input(|i| i.pointer.any_down()) {
                    if drag.kind == "pan" {
                        self.camera = drag.camera + (p - drag.start);
                    } else if drag.kind == "background-move" || drag.kind == "background-resize" {
                        let delta = world - drag.start;
                        if delta.length() * self.zoom > 2.0 {
                            if !drag.committed {
                                self.record(drag.model.clone());
                                drag.committed = true;
                            }
                            let mut model = Model::from_value(drag.model.clone()).unwrap();
                            if let Some(shape) = model
                                .background_shapes
                                .iter_mut()
                                .find(|s| s.id == text(&drag.handle, "id"))
                            {
                                if drag.kind == "background-move" {
                                    shape.x += delta.x as f64;
                                    shape.y += delta.y as f64;
                                    if self.snap_to_grid {
                                        shape.x = (shape.x / GRID_SPACING as f64).round()
                                            * GRID_SPACING as f64;
                                        shape.y = (shape.y / GRID_SPACING as f64).round()
                                            * GRID_SPACING as f64;
                                    }
                                } else {
                                    let mut corner = world;
                                    if self.snap_to_grid {
                                        corner.x = (corner.x / GRID_SPACING).round() * GRID_SPACING;
                                        corner.y = (corner.y / GRID_SPACING).round() * GRID_SPACING;
                                    }
                                    let bounds =
                                        Rect::from_two_pos(point(&drag.handle["anchor"]), corner);
                                    shape.x = bounds.center().x as f64;
                                    shape.y = bounds.center().y as f64;
                                    shape.w = bounds.width().max(1.0) as f64;
                                    shape.h = bounds.height().max(1.0) as f64;
                                }
                                self.apply("scene", json!({"model":model}), false);
                            }
                        }
                    } else if drag.kind == "move" || drag.kind == "control" {
                        let delta = world - drag.start;
                        if delta.length() * self.zoom > 2.0 {
                            if !drag.committed {
                                self.record(drag.model.clone());
                                drag.committed = true;
                            }
                            let mut data = json!({"model":drag.model,"dx":delta.x,"dy":delta.y});
                            if drag.kind == "control" {
                                for key in ["id", "role", "index", "handle"] {
                                    data[key] = drag.handle[key].clone();
                                }
                            } else if self.snap_to_grid {
                                data["gridSize"] = json!(GRID_SPACING);
                                data["anchor"] = drag.handle.clone();
                            }
                            self.apply(
                                if drag.kind == "control" {
                                    "control"
                                } else {
                                    "move"
                                },
                                data,
                                false,
                            );
                        }
                    }
                    self.drag = Some(drag);
                } else if drag.kind == "background-create" {
                    let bounds = if drag.start.distance(world) * self.zoom < 4.0 {
                        Rect::from_center_size(world, vec2(240.0, 140.0))
                    } else {
                        Rect::from_two_pos(drag.start, world)
                    };
                    self.add_background(bounds);
                } else if drag.kind == "box" {
                    let bounds = Rect::from_two_pos(drag.start, world);
                    for n in array(&self.scene["nodes"]) {
                        if bounds.contains(pos2(num(n, "x"), num(n, "y"))) {
                            self.species.insert(text(n, "id").into());
                        }
                    }
                    for r in array(&self.scene["junctions"]) {
                        if bounds.contains(pos2(num(r, "x"), num(r, "y"))) {
                            self.reactions.insert(text(r, "id").into());
                        }
                    }
                }
            }
            if response.clicked() && self.mode != "Select" && !pan {
                if self.mode == "Species" {
                    self.apply("add-species", json!({"x":world.x,"y":world.y}), true);
                } else if let Some((kind, id)) = self.hit(world)
                    && kind == "species"
                {
                    let roles = match self.mode.as_str() {
                        "Uni-Uni" => [1, 1],
                        "Uni-Bi" => [1, 2],
                        "Bi-Uni" => [2, 1],
                        _ => [2, 2],
                    };
                    let start = if self.pending.len() < roles[0] {
                        0
                    } else {
                        roles[0]
                    };
                    if !self.pending[start..].contains(&id) {
                        self.pending.push(id);
                    }
                    self.status = format!(
                        "{} of {} participants selected.",
                        self.pending.len(),
                        roles[0] + roles[1]
                    );
                    if self.pending.len() == roles[0] + roles[1] {
                        self.apply(
                            "add-reaction",
                            json!({"roles":roles,"ids":self.pending}),
                            true,
                        );
                        self.pending.clear();
                        self.mode = "Select".into();
                    }
                }
            }
            if response.secondary_clicked()
                && let Some((kind, id)) = self.hit(world)
            {
                self.species.clear();
                self.reactions.clear();
                if kind == "species" {
                    self.species.insert(id.clone());
                } else {
                    self.reactions.insert(id.clone());
                }
                if self.live_active {
                    self.open_perturbation(&kind, &id);
                } else if !self.simulation_open {
                    self.open_selection_properties();
                }
            }
        }
        if response.hovered()
            && !ctx.input(|i| i.pointer.any_down())
            && let Some(p) = response.hover_pos()
            && let Some((kind, id)) = self.hit(self.to_world(rect, p))
            && kind == "species"
        {
            let annotation = self.model.species_annotation(&id);
            if !annotation.trim().is_empty() || self.solution.is_some() {
                let species = self.model.species.iter().find(|s| s.id == id).unwrap();
                let name = if species.name.is_empty() {
                    &species.id
                } else {
                    &species.name
                };
                response.clone().on_hover_ui_at_pointer(|ui| {
                    ui.set_max_width(320.0);
                    ui.strong(name);
                    if let Some(solution) = &self.solution {
                        let primary = species.alias_of.as_deref().unwrap_or(&species.id);
                        if let Some(index) = array(&solution["species"])
                            .iter()
                            .position(|s| text(s, "id") == primary)
                        {
                            let label = ui.label(format!(
                                "Raw concentration: {}",
                                format_number(self.values[index])
                            ));
                            record_field(ui, "Raw concentration tooltip", &label);
                            ui.label(format!(
                                "Fill: {:.1}% ({})",
                                self.species_fill(index) * 100.0,
                                self.visualization_mode.label()
                            ));
                        }
                    }
                    let label = ui.label(annotation);
                    record_field(ui, "Species annotation tooltip", &label);
                });
            }
        }
        response.context_menu(|ui| {
            for (label, action) in [
                ("Create alias", "alias"),
                ("Lock / unlock", "lock"),
                ("Make nice", "nice"),
                ("Delete", "delete"),
            ] {
                if self.button(ui, label) {
                    if action == "delete" {
                        self.delete_selection();
                    } else {
                        self.apply(action, json!({}), true);
                    }
                    ui.close();
                }
            }
        });
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::from_rgb(248, 250, 252));
        if self.grid_visible {
            let mut spacing = GRID_SPACING * self.zoom;
            if spacing < 2.0 {
                // Omit subpixel grid lines when fitting very large coordinate ranges.
                spacing *= (2.0 / spacing).log2().ceil().exp2();
            }
            let mut x = self.camera.x.rem_euclid(spacing);
            while x <= size.x {
                painter.line_segment(
                    [rect.min + vec2(x, 0.0), rect.min + vec2(x, size.y)],
                    Stroke::new(0.5, Color32::from_gray(227)),
                );
                x += spacing;
            }
            let mut y = self.camera.y.rem_euclid(spacing);
            while y <= size.y {
                painter.line_segment(
                    [rect.min + vec2(0.0, y), rect.min + vec2(size.x, y)],
                    Stroke::new(0.5, Color32::from_gray(227)),
                );
                y += spacing;
            }
        }
        for shape in &self.model.background_shapes {
            let mut points = self
                .node_polygon(&serde_json::to_value(shape).unwrap())
                .into_iter()
                .map(|p| self.to_screen(rect, p))
                .collect::<Vec<_>>();
            points.dedup();
            let c = color(&shape.color);
            painter.add(egui::Shape::convex_polygon(
                points,
                Color32::from_rgba_unmultiplied(
                    c.r(),
                    c.g(),
                    c.b(),
                    (shape.opacity * 255.0).round() as u8,
                ),
                Stroke::NONE,
            ));
            if self.background_selected.as_ref() == Some(&shape.id) {
                let bounds = Rect::from_center_size(
                    self.to_screen(rect, pos2(shape.x as f32, shape.y as f32)),
                    vec2(shape.w as f32, shape.h as f32) * self.zoom,
                );
                let corners = [
                    bounds.left_top(),
                    bounds.right_top(),
                    bounds.right_bottom(),
                    bounds.left_bottom(),
                ];
                let mut outline = corners.to_vec();
                outline.push(corners[0]);
                draw_pattern(
                    &painter,
                    &outline,
                    Stroke::new(1.0, Color32::from_rgb(37, 99, 235)),
                    5.0,
                    4.0,
                );
                for (i, p) in corners.iter().enumerate() {
                    let handle = Rect::from_center_size(*p, vec2(8.0, 8.0));
                    painter.rect_filled(handle, 1.0, Color32::from_rgb(37, 99, 235));
                    self.widgets.insert(
                        format!("Background corner {i}"),
                        [handle.min.x, handle.min.y, handle.max.x, handle.max.y],
                    );
                }
            }
        }
        if let Some(drag) = &self.drag
            && drag.kind == "background-create"
            && let Some(p) = pointer
        {
            let bounds = Rect::from_two_pos(self.to_screen(rect, drag.start), p);
            painter.rect_filled(
                bounds,
                6.0,
                Color32::from_rgba_unmultiplied(147, 197, 253, 80),
            );
        }
        let mut label_layout = LabelPlacer::default();
        let mut labels = Vec::new();
        for leg in array(&self.scene["legs"]) {
            let points = array(&leg["points"])
                .iter()
                .map(|p| self.to_screen(rect, point(p)))
                .collect::<Vec<_>>();
            let c = color(text(leg, "color"));
            let width = num(leg, "width") * self.zoom;
            for segment in array(&leg["points"]).windows(2) {
                let a = point(&segment[0]);
                let b = point(&segment[1]);
                label_layout
                    .lines
                    .push([a.x, a.y, b.x, b.y, num(leg, "width") / 2.0 + 3.0]);
            }
            if points.len() > 1 {
                for (tip, from, active) in [
                    (
                        *points.last().unwrap(),
                        points[points.len() - 2],
                        leg["product"].as_bool().unwrap_or(false),
                    ),
                    (
                        points[0],
                        points[1],
                        leg["reverse"].as_bool().unwrap_or(false),
                    ),
                ] {
                    if active {
                        let d = (tip - from).normalized() * 11.0 * self.zoom;
                        let side = vec2(-d.y, d.x) * 0.45;
                        for end in [tip - d + side, tip - d - side] {
                            let a = self.to_world(rect, tip);
                            let b = self.to_world(rect, end);
                            label_layout.lines.push([a.x, a.y, b.x, b.y, 3.0]);
                        }
                    }
                }
            }
            if self.solution.is_none() {
                if text(leg, "style") == "solid" {
                    painter.add(egui::Shape::line(
                        points.clone(),
                        Stroke::new(
                            if self.reactions.contains(text(leg, "id")) {
                                width + 1.5
                            } else {
                                width
                            },
                            c,
                        ),
                    ));
                } else {
                    draw_pattern(
                        &painter,
                        &points,
                        Stroke::new(width, c),
                        if text(leg, "style") == "dotted" {
                            2.0
                        } else {
                            10.0
                        } * self.zoom,
                        6.0 * self.zoom,
                    );
                }
            }
            if let Some(solution) = &self.solution {
                let index = array(&solution["reactionIds"])
                    .iter()
                    .position(|r| r.as_str() == Some(text(leg, "id")))
                    .unwrap_or(0);
                let faint = c.gamma_multiply(0.22);
                painter.add(egui::Shape::line(
                    points.clone(),
                    Stroke::new(width.max(0.7), faint),
                ));
                if points.len() > 1 {
                    if leg["product"].as_bool().unwrap_or(false) {
                        draw_arrow(
                            &painter,
                            *points.last().unwrap(),
                            points[points.len() - 2],
                            faint,
                            self.zoom,
                        );
                    }
                    if leg["reverse"].as_bool().unwrap_or(false) {
                        draw_arrow(&painter, points[0], points[1], faint, self.zoom);
                    }
                }
                let flux = *self.fluxes.get(index).unwrap_or(&0.0);
                let magnitude =
                    (flux.abs() / solution["maxFlux"].as_f64().unwrap_or(1.0).max(1e-30)).min(1.0);
                let lengths = points
                    .windows(2)
                    .map(|p| p[0].distance(p[1]))
                    .collect::<Vec<_>>();
                let length = lengths.iter().sum::<f32>();
                let distance = *self.distances.get(index).unwrap_or(&0.0) as f32;
                for offset in if flux == 0.0 {
                    Vec::new()
                } else {
                    particle_offsets(length / self.zoom, distance)
                } {
                    let mut offset = offset * self.zoom;
                    for (j, segment) in lengths.iter().enumerate() {
                        if offset <= *segment {
                            painter.circle_filled(
                                points[j]
                                    + (points[j + 1] - points[j]) * (offset / segment.max(1e-6)),
                                2.6 * self.zoom,
                                c.gamma_multiply(0.3 + 0.7 * magnitude.sqrt() as f32),
                            );
                            break;
                        }
                        offset -= segment;
                    }
                }
            }
            if self.solution.is_none() && points.len() > 1 {
                if leg["product"].as_bool().unwrap_or(false) {
                    draw_arrow(
                        &painter,
                        *points.last().unwrap(),
                        points[points.len() - 2],
                        c,
                        self.zoom,
                    );
                }
                if leg["reverse"].as_bool().unwrap_or(false) {
                    draw_arrow(&painter, points[0], points[1], c, self.zoom);
                }
            }
        }
        for regulator in array(&self.scene["regulators"]) {
            let start = point(&regulator["points"][0]);
            let end = point(&regulator["points"][1]);
            label_layout
                .lines
                .push([start.x, start.y, end.x, end.y, 4.0]);
            let d = (end - start).normalized();
            let side = vec2(-d.y, d.x);
            let (a, b) = if text(regulator, "kind") == "inhibition" {
                (end - side * 7.0, end + side * 7.0)
            } else {
                (end - d * 11.0 - side * 5.0, end - d * 11.0 + side * 5.0)
            };
            label_layout.lines.push([a.x, a.y, b.x, b.y, 4.0]);
            if text(regulator, "kind") == "activation" {
                for wing in [a, b] {
                    label_layout.lines.push([end.x, end.y, wing.x, wing.y, 4.0]);
                }
            }
            let a = self.to_screen(rect, point(&regulator["points"][0]));
            let b = self.to_screen(rect, point(&regulator["points"][1]));
            let inhibition = text(regulator, "kind") == "inhibition";
            let c = if inhibition {
                Color32::from_rgb(185, 28, 28)
            } else {
                Color32::from_rgb(21, 128, 61)
            };
            if text(regulator, "kind") == "activation" || text(regulator, "kind") == "modifier" {
                draw_pattern(
                    &painter,
                    &[a, b],
                    Stroke::new(2.0 * self.zoom, c),
                    5.0 * self.zoom,
                    3.0 * self.zoom,
                );
            } else {
                painter.line_segment([a, b], Stroke::new(2.0 * self.zoom, c));
            }
            if inhibition {
                let d = (b - a).normalized();
                let cross = vec2(-d.y, d.x) * 7.0 * self.zoom;
                painter.line_segment([b - cross, b + cross], Stroke::new(3.0 * self.zoom, c));
            } else if text(regulator, "kind") == "activation" {
                draw_arrow(&painter, b, a, c, self.zoom);
            }
        }
        for node in array(&self.scene["nodes"]) {
            let polygon = self.node_polygon(node);
            let owner = label_layout.objects.len();
            label_layout.objects.push([
                num(node, "x") - num(node, "w") / 2.0 - 3.0,
                num(node, "y") - num(node, "h") / 2.0 - 3.0,
                num(node, "x") + num(node, "w") / 2.0 + 3.0,
                num(node, "y") + num(node, "h") / 2.0 + 3.0,
            ]);
            for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
                label_layout.lines.push([
                    a.x,
                    a.y,
                    b.x,
                    b.y,
                    num(&node["style"], "borderWidth").max(0.5) / 2.0 + 2.0,
                ]);
            }
            let points = polygon
                .iter()
                .map(|p| self.to_screen(rect, *p))
                .collect::<Vec<_>>();
            let c = color(text(node, "color"));
            let selected = self.species.contains(text(node, "id"));
            painter.add(egui::Shape::convex_polygon(
                points.clone(),
                Color32::WHITE,
                Stroke::NONE,
            ));
            let mut concentration = node["initialValue"].as_f64().unwrap_or(0.0);
            if let Some(solution) = &self.solution
                && let Some(index) = array(&solution["species"])
                    .iter()
                    .position(|s| text(s, "id") == text(node, "primaryId"))
            {
                concentration = self.values[index];
                let fraction = self.species_fill(index);
                let bounds = Rect::from_points(&points);
                let cutoff = bounds.max.y - bounds.height() * fraction as f32;
                let mut clipped = Vec::new();
                for i in 0..points.len() {
                    let a = points[i];
                    let b = points[(i + 1) % points.len()];
                    if a.y >= cutoff {
                        clipped.push(a);
                    }
                    if (a.y >= cutoff) != (b.y >= cutoff) {
                        clipped.push(a + (b - a) * ((cutoff - a.y) / (b.y - a.y)));
                    }
                }
                if clipped.len() > 2 {
                    painter.add(egui::Shape::convex_polygon(
                        clipped,
                        c.gamma_multiply(0.5),
                        Stroke::NONE,
                    ));
                }
            }
            let mut outline = points.clone();
            outline.push(points[0]);
            let width = num(&node["style"], "borderWidth").max(0.5);
            let stroke = Stroke::new(
                if selected {
                    (width + 1.5).max(3.5)
                } else {
                    width
                } * self.zoom,
                c,
            );
            let boundary = self
                .model
                .species
                .iter()
                .any(|s| s.id == text(node, "primaryId") && s.is_boundary);
            if boundary {
                let outline: Vec<_> = outline.iter().map(|p| [p.x, p.y]).collect();
                let (radius, dots) = outline_dots(&outline, stroke.width);
                for [x, y] in dots {
                    painter.circle_filled(pos2(x, y), radius, c);
                }
            } else if node["isLocked"].as_bool().unwrap_or(false)
                || !text(node, "aliasOf").is_empty()
            {
                draw_pattern(
                    &painter,
                    &outline,
                    stroke,
                    (5.0 * self.zoom).max(stroke.width * 2.0),
                    (3.0 * self.zoom).max(stroke.width * 1.5),
                );
            } else {
                painter.add(egui::Shape::line(outline, stroke));
            }
            labels.push((
                pos2(num(node, "x"), num(node, "y")),
                text(node, "name").to_owned(),
                13.0,
                color(text(&node["style"], "labelColor")),
                Some(owner),
            ));
            if self.model.show_concentration_labels {
                labels.push((
                    pos2(num(node, "x"), num(node, "y") + num(node, "h") / 2.0 + 15.0),
                    format!(
                        "[{}] = {}{}",
                        text(node, "primaryId"),
                        format_number(concentration),
                        if node["isLocked"].as_bool().unwrap_or(false) {
                            " [locked]"
                        } else if !text(node, "aliasOf").is_empty() {
                            " [alias]"
                        } else {
                            ""
                        }
                    ),
                    10.5,
                    Color32::from_rgb(55, 65, 81),
                    None,
                ));
            }
        }
        for r in array(&self.scene["junctions"]) {
            let p = self.to_screen(rect, pos2(num(r, "x"), num(r, "y")));
            let c = color(text(r, "color"));
            let junction_color = color(text(r, "junctionColor"));
            label_layout.objects.push([
                num(r, "x") - 9.0,
                num(r, "y") - 9.0,
                num(r, "x") + 9.0,
                num(r, "y") + 9.0,
            ]);
            if r["visible"].as_bool().unwrap_or(true) {
                if text(r, "shape") == "square" {
                    painter.rect_filled(
                        Rect::from_center_size(p, vec2(10.0, 10.0) * self.zoom),
                        0.0,
                        junction_color,
                    );
                } else if text(r, "shape") == "diamond" {
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            p + vec2(0.0, -6.0) * self.zoom,
                            p + vec2(6.0, 0.0) * self.zoom,
                            p + vec2(0.0, 6.0) * self.zoom,
                            p + vec2(-6.0, 0.0) * self.zoom,
                        ],
                        junction_color,
                        Stroke::NONE,
                    ));
                } else {
                    painter.circle_filled(
                        p,
                        if self.reactions.contains(text(r, "id")) {
                            6.5
                        } else {
                            5.0
                        } * self.zoom,
                        junction_color,
                    );
                }
            }
            if !self.model.show_reaction_labels {
                continue;
            }
            let mut annotation_lines = array(&r["annotation"])
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect::<Vec<_>>();
            for (i, constant) in array(&r["constants"]).iter().enumerate() {
                if let Some(index) = self
                    .model
                    .parameters
                    .iter()
                    .position(|p| p.variable == text(constant, "variable"))
                    && let Some(value) = self.parameter_values.get(index)
                    && let Some(line) = annotation_lines.get_mut(i + 1)
                {
                    *line = format!("{} = {}", text(constant, "key"), format_number(*value));
                }
            }
            let mut annotation = annotation_lines.join("\n");
            if self.live_active
                && self.live_head
                && let Some(control) = array(&self.live_controls["reactionControls"])
                    .iter()
                    .find(|c| text(c, "id") == text(r, "id"))
            {
                annotation.push_str(&format!("\nactivity = {}", control["activity"]));
            }
            if let Some(solution) = &self.solution
                && let Some(i) = array(&solution["reactionIds"])
                    .iter()
                    .position(|id| id.as_str() == Some(text(r, "id")))
            {
                annotation.push_str(&format!("\nv = {}", format_number(self.fluxes[i])));
            }
            labels.push((
                pos2(num(r, "x") + 40.0, num(r, "y") + 25.0),
                annotation,
                10.5,
                c,
                None,
            ));
        }
        if self.mode == "Select" {
            for h in array(&self.scene["handles"]) {
                if self.reactions.contains(text(h, "id")) {
                    let p = self.to_screen(rect, pos2(num(h, "x"), num(h, "y")));
                    let anchor = self.to_screen(rect, point(&h["anchor"]));
                    let a = point(&h["anchor"]);
                    label_layout
                        .lines
                        .push([a.x, a.y, num(h, "x"), num(h, "y"), 3.0 / self.zoom]);
                    label_layout.objects.push([
                        num(h, "x") - 7.0 / self.zoom,
                        num(h, "y") - 7.0 / self.zoom,
                        num(h, "x") + 7.0 / self.zoom,
                        num(h, "y") + 7.0 / self.zoom,
                    ]);
                    painter.line_segment(
                        [anchor, p],
                        Stroke::new(1.2, Color32::from_rgb(59, 130, 246)),
                    );
                    painter.circle_filled(p, 5.0, Color32::WHITE);
                    painter.circle_stroke(
                        p,
                        5.0,
                        Stroke::new(1.5, Color32::from_rgb(59, 130, 246)),
                    );
                }
            }
        }
        self.labels.clear();
        labels.sort_by_key(|label| label.4.is_none());
        for (preferred, text, font_size, c, owner) in labels {
            if text.is_empty() {
                continue;
            }
            let galley = painter.layout_no_wrap(
                text.clone(),
                FontId::proportional(font_size * self.zoom),
                c,
            );
            let padding = 2.0 / self.zoom;
            let mut size = galley.size() / self.zoom + Vec2::splat(padding * 2.0);
            if self.solution.is_some() && owner.is_none() {
                let sizing_text = text
                    .lines()
                    .map(|line| {
                        if let Some((prefix, suffix)) = line.split_once(" = ") {
                            let tag = if suffix.ends_with(" [locked]") {
                                " [locked]"
                            } else if suffix.ends_with(" [alias]") {
                                " [alias]"
                            } else {
                                ""
                            };
                            format!("{prefix} = -88888.8888e-888{tag}")
                        } else {
                            line.to_owned()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let reserved = painter
                    .layout_no_wrap(sizing_text, FontId::proportional(font_size * self.zoom), c)
                    .size()
                    / self.zoom;
                size = size.max(reserved + Vec2::splat(padding * 2.0));
            }
            let bounds = label_layout.place([preferred.x, preferred.y], [size.x, size.y], owner);
            let origin = pos2(bounds[0] + padding, bounds[1] + padding);
            let background = Rect::from_min_max(
                self.to_screen(rect, pos2(bounds[0], bounds[1])),
                self.to_screen(rect, pos2(bounds[2], bounds[3])),
            );
            painter.rect_filled(background, 2.0, Color32::WHITE);
            painter.galley(self.to_screen(rect, origin), galley, c);
            self.labels.push(json!({
                "text":text,"x":origin.x,"y":origin.y,"size":font_size,
                "color":format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()),
                "bounds":bounds
            }));
        }
        self.label_lines = label_layout.lines;
        if fitting {
            self.fit_canvas(rect);
        }
        if let (Some(drag), Some(p)) = (&self.drag, pointer)
            && drag.kind == "box"
        {
            let bounds = Rect::from_two_pos(self.to_screen(rect, drag.start), p);
            painter.rect_filled(
                bounds,
                0.0,
                Color32::from_rgba_unmultiplied(37, 99, 235, 25),
            );
            painter.rect_stroke(
                bounds,
                0.0,
                Stroke::new(1.0, Color32::BLUE),
                egui::StrokeKind::Inside,
            );
        }
    }
    fn live_slider(&mut self, ui: &mut egui::Ui, kind: &str, id: &str, value: f64, editable: bool) {
        let label = format!("Live {kind} {id}");
        let key = format!("{kind}:{id}");
        let default_maximum = if kind == "activity" {
            value.abs().max(1.0) * 5.0
        } else if value == 0.0 {
            1.0
        } else {
            value.abs() * 5.0
        };
        let maximum = self.live_slider_max.entry(key).or_insert(default_maximum);
        *maximum = maximum.max(value.abs());
        let drag_speed = (*maximum * 0.01).max(f64::MIN_POSITIVE);
        let number_size = vec2(112.0, ui.spacing().interact_size.y);
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{kind}: {id}"));
            ui.label("slider max");
            let response = ui.add(
                egui::DragValue::new(maximum)
                    .range(f64::MIN_POSITIVE..=1e15)
                    .speed(drag_speed)
                    .min_size(number_size)
                    .clip_text(true)
                    .custom_formatter(|value, _| format_number(value)),
            );
            record_field(ui, &format!("{label} maximum"), &response);
        });
        let mut current = value;
        let minimum = if kind == "parameter" { -*maximum } else { 0.0 };
        let changed = ui
            .add_enabled_ui(editable && self.live_head, |ui| {
                ui.horizontal(|ui| {
                    let gap = ui.spacing().item_spacing.x;
                    ui.spacing_mut().slider_width =
                        (ui.available_width() - number_size.x - gap).max(0.0);
                    // Reserve the readout's width rather than growing the rail around its text.
                    let slider = ui.add(
                        egui::Slider::new(&mut current, minimum..=*maximum)
                            .show_value(false)
                            .clamping(egui::SliderClamping::Edits),
                    );
                    record_field(ui, &label, &slider);
                    let value = ui.add_sized(
                        number_size,
                        egui::DragValue::new(&mut current)
                            .range(minimum..=*maximum)
                            .clamp_existing_to_range(false)
                            .speed(drag_speed)
                            .min_size(number_size)
                            .clip_text(true)
                            .custom_formatter(|value, _| format_number(value)),
                    );
                    record_field(ui, &format!("{label} value"), &value);
                    slider.changed() || value.changed()
                })
                .inner
            })
            .inner;
        if changed {
            send(
                "live-perturb",
                &json!({"kind":kind,"id":id,"value":current}).to_string(),
            );
        }
    }
    fn live_inspector(&mut self, ui: &mut egui::Ui) {
        ui.small("Temporary experiment: initial model and saved kinetics are unchanged.");
        if !self.live_head {
            ui.colored_label(
                Color32::DARK_RED,
                "Inspecting history. Sliders act only at the live head.",
            );
            if self.button(ui, "Return to live") {
                self.live_head = true;
                let time = self
                    .solution
                    .as_ref()
                    .and_then(|s| array(&s["times"]).last())
                    .and_then(Value::as_f64)
                    .unwrap_or(self.time);
                self.seek(time);
            }
        }
        let controls = self.live_controls.clone();
        let selected_species = self
            .perturbation_target
            .as_ref()
            .filter(|(kind, _)| kind == "species")
            .map(|(_, id)| id.clone());
        let selected_reaction = self
            .perturbation_target
            .as_ref()
            .filter(|(kind, _)| kind == "reaction")
            .map(|(_, id)| id.clone());
        egui::ScrollArea::vertical().id_salt("live-controls").auto_shrink([false,true]).max_height(240.0).show(ui, |ui| {
            if let Some(id) = selected_species {
                let primary = self.model.species.iter().find(|s| s.id == id).and_then(|s|s.alias_of.as_ref()).unwrap_or(&id).clone();
                if let Some(control) = array(&controls["speciesControls"]).iter().find(|s|text(s,"id")==primary) {
                    let index = control["index"].as_u64().unwrap() as usize;
                    let value = controls["observed"][index].as_f64().unwrap_or(0.0);
                    let editable = control["editable"] == true;
                    self.live_slider(ui, "species", &primary, value, editable);
                    if !editable { ui.small("Concentration is defined by an assignment rule; perturb an upstream species or parameter."); }
                    if controls["fixed"][index] == true {
                        ui.small("Boundary reservoir: the new concentration remains fixed.");
                    }
                }
            } else if let Some(id) = selected_reaction {
                if let Some(reaction) = array(&controls["reactionControls"]).iter().find(|r|text(r,"id")==id) {
                    self.live_slider(ui, "activity", &id, reaction["activity"].as_f64().unwrap_or(1.0), true);
                    ui.small("Activity multiplies this reaction's complete rate law (0 = off).");
                    for parameter in array(&reaction["parameters"]) {
                        if let Some(control) = array(&controls["parameters"]).iter().find(|p|p["id"]==*parameter) {
                            let index = control["parameterIndex"].as_u64().unwrap() as usize;
                            let value = controls["parameterValues"][index].as_f64().unwrap_or(0.0);
                            self.live_slider(ui, "parameter", text(control,"id"), value, control["editable"]==true);
                            if control["editable"] != true { ui.small(text(control,"reason")); }
                        }
                    }
                    ui.small("Shared parameters affect every reaction that uses them. Rate-rule parameters continue evolving after a perturbation.");
                }
            } else {
                ui.small("Click a species to change its current concentration, or a reaction to change activity and kinetic parameters.");
            }
        });
    }
    fn open_perturbation(&mut self, kind: &str, id: &str) {
        self.perturbation_target = Some((kind.into(), id.into()));
        self.perturbation_open = true;
        self.perturbation_expand = true;
    }
    fn perturbation_window(&mut self, ctx: &egui::Context) {
        self.perturbation_rect = Rect::NOTHING;
        if !self.live_active {
            self.perturbation_open = false;
            self.perturbation_target = None;
            self.perturbation_minimized = false;
            return;
        }
        let selected = self.perturbation_target.as_ref().is_some_and(|(kind, id)| {
            if kind == "species" {
                self.species.contains(id)
            } else {
                self.reactions.contains(id)
            }
        });
        if !selected {
            if let Some(id) = self.species.iter().next().cloned() {
                self.open_perturbation("species", &id);
            } else if let Some(id) = self.reactions.iter().next().cloned() {
                self.open_perturbation("reaction", &id);
            } else {
                self.perturbation_open = false;
                self.perturbation_target = None;
            }
        }
        if !self.perturbation_open {
            return;
        }
        let window_id = egui::Id::unique("simulation-sliders");
        let collapse_id = window_id.with("collapsing");
        if self.perturbation_expand {
            let mut collapse = egui::collapsing_header::CollapsingState::load_with_default_open(
                ctx,
                collapse_id,
                true,
            );
            collapse.set_open(true);
            collapse.store(ctx);
            self.perturbation_expand = false;
        }
        let (kind, id) = self.perturbation_target.clone().unwrap();
        let mut open = true;
        let window = egui::Window::new(format!("Simulation sliders: {kind} {id}"))
            .id(window_id)
            .open(&mut open)
            .default_pos(pos2(
                (self.canvas_rect.max.x - 370.0).max(self.canvas_rect.min.x + 12.0),
                self.canvas_rect.min.y + 12.0,
            ))
            .default_size(vec2(340.0, 220.0))
            .resizable(true)
            .collapsible(true)
            .fade_out(false)
            .frame(egui::Frame::window(&ctx.global_style()).corner_radius(0))
            .show(ctx, |ui| {
                self.live_inspector(ui);
            });
        if let Some(window) = window {
            self.perturbation_rect = window.response.rect;
        }
        let collapse = egui::collapsing_header::CollapsingState::load_with_default_open(
            ctx,
            collapse_id,
            true,
        );
        self.perturbation_minimized = !collapse.is_open();
        self.perturbation_open = open;
    }
    fn playback(&mut self, ui: &mut egui::Ui) {
        let Some(solution) = self.solution.clone() else {
            ui.separator();
            ui.heading("Concentration dynamics");
            ui.small("Open Simulation to view concentration dynamics.");
            return;
        };
        let start = solution["times"][0].as_f64().unwrap();
        let end = array(&solution["times"]).last().unwrap().as_f64().unwrap();
        self.visualization_settings(ui);
        ui.separator();
        ui.heading("Concentration dynamics");
        ui.horizontal_wrapped(|ui| {
            ui.small(format!(
                "{} | {} accepted steps | {} stored samples",
                text(&solution, "solver"),
                solution["steps"],
                array(&solution["times"]).len()
            ));
            if self.button(ui, "Clear results") {
                self.clear_solution();
            }
        });
        if self.solution.is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if self.button(ui, "Rewind") {
                self.playing = false;
                self.live_head = false;
                self.seek(start);
            }
            if self.button(
                ui,
                if self.playing {
                    "Pause"
                } else if self.live_active {
                    "Resume"
                } else {
                    "Play"
                },
            ) {
                if self.live_active {
                    self.live_head = true;
                    self.seek(end);
                    self.last_live_send = self.last_frame;
                    self.presentation_delay = 0.1;
                } else if self.time >= end {
                    self.seek(start);
                }
                self.playing = !self.playing;
            }
            let mut t = self.time;
            ui.label("Time");
            let response = ui.add(
                egui::DragValue::new(&mut t)
                    .range(start..=end)
                    .speed((end - start) / 1000.0),
            );
            if response.changed() {
                if self.live_active {
                    self.playing = false;
                    self.live_head = false;
                }
                self.seek(t);
            }
            ui.label("Speed");
            let response = ui.add(
                egui::DragValue::new(&mut self.speed)
                    .range(0.1..=20.0)
                    .speed(0.25),
            );
            record_field(ui, "Simulation speed", &response);
        });
        let mut t = self.time;
        ui.spacing_mut().slider_width = (ui.available_width() - 12.0).max(100.0);
        let response = ui.add(egui::Slider::new(&mut t, start..=end).show_value(false));
        self.widgets.insert(
            "Timeline".into(),
            [
                response.rect.min.x,
                response.rect.min.y,
                response.rect.max.x,
                response.rect.max.y,
            ],
        );
        if response.changed() {
            if self.live_active {
                self.playing = false;
                self.live_head = false;
            }
            self.seek(t);
        }
        if self.live_active {
            ui.horizontal_wrapped(|ui| {
                ui.small("Rolling graph/CSV history: last 5,000 samples.");
                if self.button(ui, "Finish simulation") {
                    self.stop_run();
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            let response = ui.checkbox(&mut self.follow_plot, "Follow time");
            record_field(ui, "Follow time", &response);
            if response.changed() && self.follow_plot {
                if self.plot_view[1] - self.plot_view[0] >= end - start {
                    self.plot_view[1] = self.plot_view[0] + (end - start) * 0.2;
                }
                self.seek(self.time);
            }
            if self.button(ui, "Reset graph") {
                self.follow_plot = false;
                self.reset_plot();
            }
            if self.button(ui, "Graph PNG") {
                self.export(true, false);
            }
            if self.button(ui, "CSV") {
                send("csv", "{}");
            }
        });
        self.plot(ui);
    }
    fn plot(&mut self, ui: &mut egui::Ui) {
        let Some(solution) = self.solution.clone() else {
            return;
        };
        let start = solution["times"][0].as_f64().unwrap();
        let end = array(&solution["times"]).last().unwrap().as_f64().unwrap();
        egui::ScrollArea::vertical()
            .id_salt("plot-legend")
            .max_height(66.0)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for species in array(&solution["species"]) {
                        let id = text(species, "id");
                        let node = array(&self.scene["nodes"])
                            .iter()
                            .find(|n| text(n, "primaryId") == id);
                        let label = egui::RichText::new(format!(
                            "{} ({id})",
                            node.map(|n| text(n, "name")).unwrap_or(id)
                        ))
                        .color(
                            node.map(|n| color(text(n, "color")))
                                .unwrap_or(Color32::BLUE),
                        );
                        let r = ui.selectable_label(!self.hidden.contains(id), label);
                        self.widgets.insert(
                            format!("Legend {id}"),
                            [r.rect.min.x, r.rect.min.y, r.rect.max.x, r.rect.max.y],
                        );
                        if r.clicked() && !self.hidden.remove(id) {
                            self.hidden.insert(id.into());
                        }
                    }
                });
            });
        let (outer, response) = ui.allocate_exact_size(
            vec2(ui.available_width(), ui.available_height().max(120.0)),
            Sense::click_and_drag(),
        );
        response.context_menu(|ui| {
            if ui.checkbox(&mut self.follow_plot, "Follow time").changed() && self.follow_plot {
                self.seek(self.time);
            }
            if self.button(ui, "Reset graph") {
                self.follow_plot = false;
                self.reset_plot();
                ui.close();
            }
            if self.button(ui, "Graph PNG") {
                self.export(true, false);
                ui.close();
            }
            if self.button(ui, "CSV") {
                send("csv", "{}");
                ui.close();
            }
        });
        let rect = Rect::from_min_max(outer.min + vec2(65.0, 10.0), outer.max - vec2(20.0, 30.0));
        self.plot_rect = rect;
        if response.hovered()
            && let Some(p) = response.hover_pos()
        {
            let dx = self.plot_view[1] - self.plot_view[0];
            let dy = self.plot_view[3] - self.plot_view[2];
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0.0 {
                self.follow_plot = false;
                let factor = (-wheel as f64 * 0.002).exp();
                let fx = ((p.x - rect.min.x) / rect.width()) as f64;
                let fy = ((rect.max.y - p.y) / rect.height()) as f64;
                self.plot_view = [
                    self.plot_view[0] + dx * fx * (1.0 - factor),
                    self.plot_view[1] - dx * (1.0 - fx) * (1.0 - factor),
                    self.plot_view[2] + dy * fy * (1.0 - factor),
                    self.plot_view[3] - dy * (1.0 - fy) * (1.0 - factor),
                ];
            }
            if response.dragged() {
                self.follow_plot = false;
                let delta = ui.input(|i| i.pointer.delta());
                let x = delta.x as f64 / rect.width() as f64 * dx;
                let y = delta.y as f64 / rect.height() as f64 * dy;
                self.plot_view[0] -= x;
                self.plot_view[1] -= x;
                self.plot_view[2] += y;
                self.plot_view[3] += y;
            }
            if response.double_clicked() {
                let time = self.plot_view[0] + (p.x - rect.min.x) as f64 / rect.width() as f64 * dx;
                if self.live_active {
                    self.playing = false;
                    self.live_head = false;
                }
                self.seek(time);
            }
            let t = (self.plot_view[0] + (p.x - rect.min.x) as f64 / rect.width() as f64 * dx)
                .clamp(start, end);
            let i = array(&solution["times"])
                .partition_point(|v| v.as_f64().unwrap() < t)
                .min(array(&solution["times"]).len() - 1);
            let tooltip = format!(
                "t = {}\n{}",
                format_number(t),
                array(&solution["species"])
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| !self.hidden.contains(text(s, "id")))
                    .map(|(j, s)| format!(
                        "{} = {}",
                        text(s, "id"),
                        format_number(solution["values"][i][j].as_f64().unwrap())
                    ))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            response.clone().on_hover_text(tooltip);
        }
        self.paint_plot_axes(ui, outer, rect, self.plot_view, self.sim_start);
        let x = |t: f64| {
            rect.min.x
                + ((t - self.plot_view[0]) / (self.plot_view[1] - self.plot_view[0])) as f32
                    * rect.width()
        };
        let y = |v: f64| {
            rect.max.y
                - ((v - self.plot_view[2]) / (self.plot_view[3] - self.plot_view[2])) as f32
                    * rect.height()
        };
        let painter = ui.painter_at(outer);
        let trace_painter = painter.with_clip_rect(rect);
        let times = array(&solution["times"]);
        let first = times
            .partition_point(|t| t.as_f64().unwrap() < self.plot_view[0])
            .saturating_sub(1);
        let last = (times.partition_point(|t| t.as_f64().unwrap() <= self.plot_view[1]) + 1)
            .min(times.len());
        let stride = ((last - first) / rect.width().max(1.0) as usize).max(1);
        for (j, species) in array(&solution["species"]).iter().enumerate() {
            if self.hidden.contains(text(species, "id")) {
                continue;
            }
            let c = array(&self.scene["nodes"])
                .iter()
                .find(|n| text(n, "primaryId") == text(species, "id"))
                .map(|n| color(text(n, "color")))
                .unwrap_or(Color32::BLUE);
            let points = array(&solution["times"])
                .iter()
                .enumerate()
                .take(last)
                .skip(first)
                .filter(|(i, t)| {
                    (i - first) % stride == 0
                        || i + 1 == last
                        || (*i > 0 && times[i - 1] == **t)
                        || (*i + 1 < times.len() && times[i + 1] == **t)
                })
                .map(|(i, t)| {
                    pos2(
                        x(t.as_f64().unwrap()),
                        y(solution["values"][i][j].as_f64().unwrap()),
                    )
                })
                .collect::<Vec<_>>();
            trace_painter.add(egui::Shape::line(points, Stroke::new(2.0, c)));
        }
        trace_painter.line_segment(
            [
                pos2(x(self.time), rect.min.y),
                pos2(x(self.time), rect.max.y),
            ],
            Stroke::new(1.0, Color32::DARK_GRAY),
        );
    }
    fn paint_plot_axes(
        &mut self,
        ui: &egui::Ui,
        outer: Rect,
        rect: Rect,
        view: [f64; 4],
        start: f64,
    ) {
        let mut painter = ui.painter_at(outer);
        if !ui.is_enabled() {
            painter.set_opacity(0.35);
        }
        painter.rect_filled(outer, 0.0, Color32::from_rgb(250, 252, 255));
        self.x_ticks = super::ui_layout::time_ticks(
            [view[0], view[1]],
            start,
            self.display_step,
            (rect.width() / 90.0).floor().max(1.0) as usize,
        );
        for &time in &self.x_ticks {
            let px = rect.min.x + ((time - view[0]) / (view[1] - view[0])) as f32 * rect.width();
            painter.line_segment(
                [pos2(px, rect.min.y), pos2(px, rect.max.y)],
                Stroke::new(0.5, Color32::from_gray(210)),
            );
            painter.text(
                pos2(px, rect.max.y + 5.0),
                Align2::CENTER_TOP,
                super::ui_layout::time_label(time, start, self.display_step),
                FontId::proportional(BODY_SIZE),
                Color32::DARK_GRAY,
            );
        }
        for i in 0..=5 {
            let fraction = i as f32 / 5.0;
            let py = rect.max.y - fraction * rect.height();
            painter.line_segment(
                [pos2(rect.min.x, py), pos2(rect.max.x, py)],
                Stroke::new(0.5, Color32::from_gray(210)),
            );
            painter.text(
                pos2(rect.min.x - 5.0, py),
                Align2::RIGHT_CENTER,
                format_number(view[2] + fraction as f64 * (view[3] - view[2])),
                FontId::proportional(BODY_SIZE),
                Color32::DARK_GRAY,
            );
        }
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.show_model {
            let mut open = true;
            egui::Window::new("Generated Model")
                .open(&mut open)
                .default_pos(pos2(140.0, 90.0))
                .default_width(640.0)
                .vscroll(true)
                .show(ctx, |ui| {
                    ui.label("dX/dt = N * v; boundary and constant species have zero derivatives.");
                    ui.colored_label(
                        if self.scene["generated"]["valid"].as_bool().unwrap_or(false) {
                            Color32::GREEN
                        } else {
                            Color32::YELLOW
                        },
                        if self.scene["generated"]["valid"].as_bool().unwrap_or(false) {
                            "Ready"
                        } else {
                            "Needs attention"
                        },
                    );
                    ui.monospace(text(&self.scene["generated"], "equations"));
                    egui::Grid::new("stoichiometry")
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label("Species / reaction");
                            for r in array(&self.scene["generated"]["reactions"]) {
                                ui.label(r.as_str().unwrap());
                            }
                            ui.end_row();
                            for (i, s) in array(&self.scene["generated"]["species"])
                                .iter()
                                .enumerate()
                            {
                                ui.label(s.as_str().unwrap());
                                for coefficient in array(&self.scene["generated"]["matrix"][i]) {
                                    ui.label(coefficient.to_string());
                                }
                                ui.end_row();
                            }
                        });
                    for warning in array(&self.scene["generated"]["warnings"]) {
                        ui.label(warning.as_str().unwrap_or(""));
                    }
                });
            self.show_model = open;
        }
        if self.show_random {
            let mut open = true;
            egui::Window::new("Random network").open(&mut open).default_pos(pos2(140.0,90.0)).show(ctx,|ui|{
                ui.label("Replace with a connected network (Undo restores the previous model).");
                ui.add(egui::Slider::new(&mut self.random_count,2..=20).text("Species"));
                self.random_reactions=self.random_reactions.max(self.random_count-1);
                ui.add(egui::Slider::new(&mut self.random_reactions,self.random_count-1..=40).text("Reactions"));
                if self.button(ui,"Generate"){self.apply("random",json!({"count":self.random_count,"reactionCount":self.random_reactions}),true);self.fit=true;self.show_random=false;}
            });
            if !open {
                self.show_random = false;
            }
        }
        if self.show_antimony {
            let mut open = true;
            let mut close = false;
            egui::Window::new("Antimony")
                .open(&mut open)
                .default_pos(pos2(140.0, 90.0))
                .default_width(600.0)
                .show(ctx, |ui| {
                    if let Some(error) = &self.antimony_error {
                        ui.colored_label(Color32::from_rgb(185, 28, 28), error);
                    }
                    let response = ui.add(
                        egui::TextEdit::multiline(&mut self.antimony)
                            .desired_width(580.0)
                            .desired_rows(12)
                            .code_editor(),
                    );
                    if response.changed() {
                        self.antimony_error = None;
                    }
                    record_field(ui,"Antimony source",&response);
                    ui.small("Import/export buffer only. Editing this text does not change the model until Import succeeds.");
                    if self.button(ui, "Import") {
                        match antimony::read(&self.antimony) {
                            Ok(model) => {
                                if self.apply("scene", json!({"model":model,"species":[],"reactions":[]}), true) {
                                    self.fit = true;
                                    self.antimony_error = None;
                                    self.status = "Antimony imported into the Rust model. Edit model properties to change it.".into();
                                }
                            }
                            Err(error) => {
                                let message = format!("Unsupported or invalid Antimony format.\n{error}\nThe current model has not been changed.");
                                self.status = message.clone();
                                self.antimony_error = Some(message);
                            }
                        }
                    }
                    if self.button(ui, "Export source") {
                        self.export_antimony();
                    }
                    if self.button(ui, "Download Antimony") {
                        match antimony::write(&self.model) {
                            Ok(source) => send("download-antimony", &json!(source).to_string()),
                            Err(error) => self.status = error,
                        }
                    }
                    if self.button(ui,"Close Antimony") {close=true;}
                    ui.label(&self.status);
                });
            self.show_antimony = open && !close;
        }
        if self.show_preferences {
            let mut open = true;
            egui::Window::new("Preferences").open(&mut open).show(ctx,|ui|{
                if self.button(ui,"Light theme"){ctx.set_theme(egui::Theme::Light);}
                if self.button(ui,"Dark theme"){ctx.set_theme(egui::Theme::Dark);}
                ui.label("Zoom the workspace with the mouse wheel; Fit view restores diagram framing.");
            });
            self.show_preferences = open;
        }
        if self.show_help {
            let mut open = true;
            egui::Window::new("Features / documentation").open(&mut open).default_width(650.0).vscroll(true).show(ctx,|ui|{
                ui.label("The interface is drawn entirely by Rust egui. The typed Rust model owns scientific state and compiles kinetics and rules; graph geometry remains in a DOM-free JavaScript service. Diffsol BDF (Rust/WASM) integrates incrementally in a worker.");
                ui.label("Create four reaction templates, multi-select and drag groups, box-select, align/distribute, aliases, locks, smooth Bezier handles, Make nice, force layout and connected random networks. Eleven species shapes, graph participants/stoichiometry, six context-compatible rate laws, scoped constants and activation/inhibition controls are retained.");
                ui.label("Background tool: click to place or drag to draw a background. Select an uncovered area to move it; drag its corner handles to resize. Background settings changes its shape, color, opacity, position and size. Backgrounds are saved in JSON/autosave and always stay below reactions and species, including in PNG/print. Delete, undo/redo, grid snapping and arrow nudging are supported. They do not affect simulation.");
                ui.label("The top toolbar's Model labels checkboxes independently show or hide Reaction labels and Concentration labels on the model itself. Node names, raw concentration tooltips, simulation values and graph labels are unchanged. Visibility is saved with the model and used in PNG/print exports.");
                ui.label("Arrow keys nudge selected species and reaction junctions by 1 model unit, or 30 units when Snap to grid is enabled. Hold Shift for 10 times the distance, or hold an arrow key to repeat. Groups retain their spacing and locked species stay fixed. Nudging is disabled while editing a field.");
                ui.label("Simulation includes fixed reservoirs, generated equations/matrix, concentration fills, uniformly spaced moving flux dots over faint reaction arrows, trace visibility, graph pan/zoom/hover and PNG/CSV exports. Fixed Concentration Scale is the default fill mode: adjust Full-scale concentration to choose 100% fill without changing raw values. The observed-range normalization modes remain available.");
                ui.label("Simulation opens with Start 0, End 50, and Steps 1; press Start to begin. Steps affects only displayed time increments and graph X labels, never integration or sampling. Speed changes simulation pacing without restarting. Pause/Resume holds/continues the current experiment; Stop retains the tab and results; Reset clears the graph and returns to entered Start without running. Right-click the graph for following, view reset, PNG, and CSV. Closing Simulation exits mode, closes sliders, and clears results; export first if you need to keep them. Properties contains Model data and selection settings. During simulation, select a species or reaction for a movable slider window. Its arrow minimizes it and X closes it. Sliders change current concentrations or kinetics without restarting time or changing saved initial conditions. Animation interpolates accepted solver samples at display-frame cadence without extrapolating. Graph/CSV history retains the latest 5,000 samples while the tab remains open.");
                ui.label("The typed Rust model owns scientific state. Rust Antimony import/export supports one flat model, species, compartments, parameters, initial expressions, assignment/rate rules, events and annotations. Modules, functions and units are rejected, not discarded. Simulation supports assignment/rate rules and scheduled time-threshold events; state-dependent event triggers are retained for export but cannot yet be simulated. SBML export remains structural with kinetics in notes. Very large networks can be slow with the dense finite-difference Jacobian.");
                for (label,path) in [("Original full feature list","docs/PathwayDesigner-0.38-README.md"),("Original MIT license / Herbert M Sauro","docs/LICENSE.txt"),("Rate-law chart","docs/Rate-Laws.png"),("Reaction-type compatibility","docs/context-rate-laws.png"),("egui dependency licenses","egui-licenses.txt"),("Diffsol dependency licenses","diffsol-licenses.txt")]{ui.hyperlink_to(label,path);}
            });
            self.show_help = open;
        }
    }
    fn export_antimony(&mut self) {
        match antimony::write(&self.model) {
            Ok(source) => {
                self.antimony = source;
                self.antimony_error = None;
            }
            Err(error) => self.status = error,
        }
    }
    fn snapshot(&self) -> String {
        let visualization = json!({"mode":self.visualization_mode.label(),"description":self.visualization_mode.description(),
            "hillN":self.hill_n,"hillK":self.hill_k,"fullScale":self.fill_max,"speed":self.speed,"initial":self.initial_concentrations,
            "ranges":self.fill_ranges.iter().map(|r|json!({"min":r.min,"max":r.max,"positiveMin":r.positive_min})).collect::<Vec<_>>(),
            "fills":self.solution.as_ref().map(|s|array(&s["species"]).iter().enumerate().map(|(i,_)|self.species_fill(i)).collect::<Vec<_>>())});
        let mut snapshot = json!({"framework":"egui","icons":self.icons.len(),"model":self.model,"scene":self.scene,"species":self.species,"reactions":self.reactions,
            "widgets":self.widgets,"widgetEnabled":self.widget_enabled,
            "simulationSetup":{"start":self.sim_start_draft,"end":self.sim_end_draft,"steps":self.sim_steps_draft,
                "ready":self.pending_setup().is_ok(),"confirmed":self.setup_confirmed,"displayStep":self.display_step,
                "displayedTime":super::ui_layout::displayed_time(self.time,self.sim_start,self.display_step),"xTicks":self.x_ticks},
            "canvas":[self.canvas_rect.min.x,self.canvas_rect.min.y,self.canvas_rect.max.x,self.canvas_rect.max.y],
            "plot":[self.plot_rect.min.x,self.plot_rect.min.y,self.plot_rect.max.x,self.plot_rect.max.y],
            "sidebar":[self.side_rect.min.x,self.side_rect.min.y,self.side_rect.max.x,self.side_rect.max.y],
            "propertiesViewport":if self.property_rect.is_finite(){json!([self.property_rect.min.x,self.property_rect.min.y,self.property_rect.max.x,self.property_rect.max.y])}else{Value::Null},
            "labels":self.labels,"labelLines":self.label_lines,"toolsExpanded":self.tools_expanded,
            "gridVisible":self.grid_visible,"snapToGrid":self.snap_to_grid,"gridSpacing":GRID_SPACING,
            "sections":{"properties":self.properties_open,"modelData":self.model_data_open,
                "selection":self.selection_open,"simulation":self.simulation_open,"recording":self.recording_open},
            "typography":{"heading":HEADING_SIZE,"body":BODY_SIZE,
                "styles":self.typography()},
            "headTime":self.solution.as_ref().and_then(|s|array(&s["times"]).last()).and_then(Value::as_f64),
            "lastFrame":self.last_frame,"distances":self.distances,
            "followPlot":self.follow_plot,"antimonyError":self.antimony_error,
            "camera":[self.camera.x,self.camera.y,self.zoom],"status":self.status,"time":self.time,"playing":self.playing,
            "liveActive":self.live_active,"liveHead":self.live_head,"liveControls":self.live_controls,
            "perturbationWindow":{"open":self.perturbation_open,"minimized":self.perturbation_minimized,"target":self.perturbation_target,
                "rect":if self.perturbation_rect.is_finite(){json!([self.perturbation_rect.min.x,self.perturbation_rect.min.y,self.perturbation_rect.max.x,self.perturbation_rect.max.y])}else{Value::Null}},
            "solving":self.solving,"solution":self.solution.as_deref(),"values":self.values,"fluxes":self.fluxes,"hidden":self.hidden,"plotView":self.plot_view,"antimonyBuffer":self.antimony});
        snapshot["visualization"] = visualization;
        snapshot["backgroundSelected"] = json!(self.background_selected);
        snapshot.to_string()
    }
    fn typography(&self) -> BTreeMap<String, f32> {
        self.context
            .global_style()
            .text_styles
            .iter()
            .map(|(style, font)| (style.to_string(), font.size))
            .collect()
    }
}
fn draw_arrow(painter: &egui::Painter, tip: Pos2, from: Pos2, c: Color32, zoom: f32) {
    let d = (tip - from).normalized() * 11.0 * zoom;
    let side = vec2(-d.y, d.x) * 0.45;
    painter.add(egui::Shape::convex_polygon(
        vec![tip, tip - d + side, tip - d - side],
        c,
        Stroke::NONE,
    ));
}
fn draw_pattern(painter: &egui::Painter, points: &[Pos2], stroke: Stroke, on: f32, off: f32) {
    let period = on + off;
    let mut distance = 0.0;
    for pair in points.windows(2) {
        let length = pair[0].distance(pair[1]);
        let mut offset = 0.0;
        while offset < length {
            let phase = (distance + offset) % period;
            let draw = phase < on;
            let remaining = if draw { on - phase } else { period - phase };
            let end = (offset + remaining.max(0.001)).min(length);
            if draw && length > 0.0 {
                painter.line_segment(
                    [
                        pair[0] + (pair[1] - pair[0]) * (offset / length),
                        pair[0] + (pair[1] - pair[0]) * (end / length),
                    ],
                    stroke,
                );
            }
            offset = end;
        }
        distance += length;
    }
}
fn polygon_contains(points: &[Pos2], p: Pos2) -> bool {
    points.len() > 2
        && (0..points.len()).all(|i| {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) >= -0.001
        })
}
impl eframe::App for Editor {
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.window_fill().to_normalized_gamma_f32()
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.process_events();
        self.widgets.clear();
        self.widget_enabled.clear();
        let ctx = ui.ctx().clone();
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique("property-fields"),
                BTreeMap::<String, [f32; 4]>::new(),
            )
        });
        let now = ctx.input(|i| i.time);
        if self.playing && self.live_active {
            if self.live_head
                && let Some(head) = self
                    .solution
                    .as_ref()
                    .and_then(|s| array(&s["times"]).last())
                    .and_then(Value::as_f64)
            {
                let time = advance_presentation(
                    self.time,
                    head,
                    now - self.last_frame,
                    self.speed,
                    &mut self.presentation_delay,
                );
                self.seek(time);
                if self.live_done && self.time >= head {
                    self.playing = false;
                }
            }
            if self.playing
                && !self.live_done
                && !self.live_pending
                && now - self.last_live_send >= 0.05
            {
                let duration = (now - self.last_live_send).clamp(0.0, 0.1) * self.speed;
                self.live_pending = true;
                self.last_live_send = now;
                send("live-advance", &json!({"duration":duration}).to_string());
            }
        } else if self.playing {
            let end = self
                .solution
                .as_ref()
                .and_then(|s| array(&s["times"]).last())
                .and_then(Value::as_f64)
                .unwrap_or(self.time);
            self.seek((self.time + (now - self.last_frame).clamp(0.0, 0.1) * self.speed).min(end));
            if self.time >= end {
                self.playing = false;
            }
        }
        self.last_frame = now;
        self.focus_selection();
        if !ctx.egui_wants_keyboard_input() {
            self.nudge_selection(&ctx);
            if ctx
                .input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
            {
                self.delete_selection();
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
                self.undo(ctx.input(|i| i.modifiers.shift));
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::A)) {
                self.select_all();
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.pending.clear();
                self.mode = "Select".into();
            }
        }
        egui::Panel::top("editor-toolbar").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("editor-status").show(ui, |ui| {
            ui.small(&self.status);
        });
        egui::Panel::left("creation-tools")
            .exact_size(if self.tools_expanded { 112.0 } else { 36.0 })
            .resizable(false)
            .show(ui, |ui| self.tools(ui));
        let max_side = (ui.available_width() - 200.0).max(320.0);
        let side = egui::Panel::right("properties-and-graph")
            .default_size(410.0)
            .size_range(320.0..=max_side)
            .resizable(true)
            .show(ui, |ui| self.sidebar(ui));
        self.side_rect = side.response.rect;
        self.widgets.insert(
            "Resize sidebar".into(),
            [
                self.side_rect.min.x - 3.0,
                self.side_rect.min.y,
                self.side_rect.min.x + 3.0,
                self.side_rect.max.y,
            ],
        );
        if !self.simulation_open && !self.recording_open {
            self.plot_rect = Rect::NOTHING;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            self.canvas(ui, ui.available_size());
        });
        self.perturbation_window(&ctx);
        self.dialogs(&ctx);
        if let Some(fields) = ctx.data(|data| {
            data.get_temp::<BTreeMap<String, [f32; 4]>>(egui::Id::unique("property-fields"))
        }) {
            self.widgets.extend(fields);
        }
        if self.playing || self.solving {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

#[wasm_bindgen]
pub struct WebHandle {
    runner: eframe::WebRunner,
}
#[wasm_bindgen]
impl WebHandle {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            runner: eframe::WebRunner::new(),
        }
    }
    pub async fn start(&self, canvas: web_sys::HtmlCanvasElement) -> Result<(), JsValue> {
        self.runner
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|cc| {
                    cc.egui_ctx.set_theme(egui::Theme::Light);
                    Ok(Box::new(Editor::new(&cc.egui_ctx)))
                }),
            )
            .await
    }
    pub fn snapshot(&self) -> String {
        self.runner
            .app_mut::<Editor>()
            .map(|app| app.snapshot())
            .unwrap_or_else(|| "{}".into())
    }
    pub fn destroy(&self) {
        self.runner.destroy();
    }
    pub fn has_panicked(&self) -> bool {
        self.runner.has_panicked()
    }
    pub fn panic_message(&self) -> Option<String> {
        self.runner.panic_summary().map(|summary| summary.message())
    }
}
impl Default for WebHandle {
    fn default() -> Self {
        Self::new()
    }
}
