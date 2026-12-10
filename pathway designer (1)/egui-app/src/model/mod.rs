pub mod expression;

use expression::Expr;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub type Extras = BTreeMap<String, Value>;
fn one() -> f64 {
    1.0
}
fn yes() -> bool {
    true
}
fn default_version() -> u32 {
    3
}
fn default_size() -> String {
    "1".into()
}
fn zero() -> String {
    "0".into()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub model_name: String,
    #[serde(default = "default_id")]
    pub model_id: String,
    pub species: Vec<Species>,
    pub reactions: Vec<Reaction>,
    #[serde(default)]
    pub compartments: Vec<Compartment>,
    #[serde(default)]
    pub parameters: Vec<Parameter>,
    #[serde(default)]
    pub assignment_rules: Vec<Rule>,
    #[serde(default)]
    pub events: Vec<Event>,
    #[serde(default)]
    pub annotations: Vec<Annotation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub background_shapes: Vec<BackgroundShape>,
    #[serde(default = "yes")]
    pub show_reaction_labels: bool,
    #[serde(default = "yes")]
    pub show_concentration_labels: bool,
    #[serde(flatten)]
    pub extra: Extras,
}
fn default_id() -> String {
    "pathway".into()
}

impl Default for Model {
    fn default() -> Self {
        Self {
            version: 3,
            model_name: String::new(),
            model_id: default_id(),
            species: vec![],
            reactions: vec![],
            compartments: vec![],
            parameters: vec![],
            assignment_rules: vec![],
            events: vec![],
            annotations: vec![],
            background_shapes: vec![],
            show_reaction_labels: true,
            show_concentration_labels: true,
            extra: Extras::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BackgroundShape {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub shape: String,
    pub color: String,
    pub opacity: f64,
}

impl BackgroundShape {
    pub const SHAPES: [&'static str; 11] = [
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
    ];

    fn validate(&self) -> Result<(), String> {
        if !identifier(&self.id)
            || ![self.x, self.y, self.w, self.h, self.opacity]
                .iter()
                .all(|v| v.is_finite())
            || ![self.x, self.y, self.w, self.h]
                .iter()
                .all(|v| (*v as f32).is_finite())
            || self.w < 1.0
            || self.h < 1.0
            || ![
                self.x - self.w / 2.0,
                self.x + self.w / 2.0,
                self.y - self.h / 2.0,
                self.y + self.h / 2.0,
            ]
            .iter()
            .all(|v| v.is_finite() && (*v as f32).is_finite())
            || !(0.0..=1.0).contains(&self.opacity)
            || !Self::SHAPES.contains(&self.shape.as_str())
            || self.color.len() != 7
            || !self.color.starts_with('#')
            || !self.color[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(format!(
                "Invalid background shape '{}': use finite geometry, a supported shape, #RRGGBB color and opacity from 0 to 1.",
                self.id
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Species {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub compartment: Option<String>,
    #[serde(default)]
    pub initial_value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_expression: Option<String>,
    #[serde(default)]
    pub is_boundary: bool,
    #[serde(default)]
    pub is_constant: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_of: Option<String>,
    #[serde(flatten)]
    pub extra: Extras,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Compartment {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub compartment: Option<String>,
    #[serde(default = "default_size")]
    pub size: String,
    #[serde(default = "yes")]
    pub constant: bool,
    #[serde(flatten)]
    pub extra: Extras,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Parameter {
    pub variable: String,
    #[serde(default = "zero")]
    pub expression: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "yes")]
    pub constant: bool,
    #[serde(flatten)]
    pub extra: Extras,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Participant {
    pub id: String,
    #[serde(default = "one")]
    pub stoichiometry: f64,
    #[serde(flatten)]
    pub extra: Extras,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reaction {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub compartment: Option<String>,
    #[serde(default)]
    pub reactants: Vec<Participant>,
    #[serde(default)]
    pub products: Vec<Participant>,
    #[serde(default = "zero")]
    pub kinetic_law: String,
    #[serde(default)]
    pub is_reversible: bool,
    #[serde(flatten)]
    pub extra: Extras,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum RuleKind {
    #[default]
    Assignment,
    Rate,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub variable: String,
    pub expression: String,
    #[serde(default)]
    pub kind: RuleKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub trigger: String,
    #[serde(default)]
    pub delay: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default = "yes")]
    pub from_trigger: bool,
    #[serde(default = "yes")]
    pub persistent: bool,
    #[serde(default = "yes")]
    pub t0: bool,
    pub assignments: Vec<EventAssignment>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventAssignment {
    pub variable: String,
    pub expression: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub target: String,
    pub predicate: String,
    pub values: Vec<String>,
}

pub fn identifier(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Model {
    fn species_annotation_target(&self, id: &str) -> Result<&str, String> {
        let species = self
            .species
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| format!("Unknown species '{id}'."))?;
        Ok(species.alias_of.as_deref().unwrap_or(&species.id))
    }

    pub fn species_annotation(&self, id: &str) -> String {
        let Ok(target) = self.species_annotation_target(id) else {
            return String::new();
        };
        self.annotations
            .iter()
            .filter(|a| a.target == target && a.predicate == "notes")
            .flat_map(|a| a.values.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn set_species_annotation(&mut self, id: &str, text: &str) -> Result<(), String> {
        let target = self.species_annotation_target(id)?.to_owned();
        let mut replacement = (!text.trim().is_empty()).then(|| Annotation {
            target: target.clone(),
            predicate: "notes".into(),
            values: vec![text.to_owned()],
        });
        self.annotations.retain_mut(|annotation| {
            if annotation.target != target || annotation.predicate != "notes" {
                return true;
            }
            if let Some(value) = replacement.take() {
                *annotation = value;
                true
            } else {
                false
            }
        });
        if let Some(annotation) = replacement {
            self.annotations.push(annotation);
        }
        Ok(())
    }

    pub fn scientific_key(&self) -> String {
        serde_json::json!({
            "species":self.species.iter().map(|s| serde_json::json!([s.id,s.alias_of,s.initial_value,s.initial_expression,s.compartment,s.is_boundary,s.is_constant])).collect::<Vec<_>>(),
            "parameters":self.parameters.iter().map(|p| serde_json::json!([p.variable,p.expression,p.constant])).collect::<Vec<_>>(),
            "compartments":self.compartments.iter().map(|c| serde_json::json!([c.id,c.size,c.constant,c.compartment])).collect::<Vec<_>>(),
            "reactions":self.reactions.iter().map(|r| serde_json::json!([r.id,r.kinetic_law,r.compartment,r.reactants.iter().map(|p|(&p.id,p.stoichiometry)).collect::<Vec<_>>(),r.products.iter().map(|p|(&p.id,p.stoichiometry)).collect::<Vec<_>>(),r.extra.get("modifiers")])).collect::<Vec<_>>(),
            "rules":self.assignment_rules,"events":self.events
        }).to_string()
    }

    pub fn refresh_initial_values(&mut self) -> Result<(), String> {
        let scope = self.initial_scope(0.0)?;
        for s in &mut self.species {
            if let Some(value) = scope.get(&s.id) {
                s.initial_value = *value;
            }
        }
        Ok(())
    }

    /// Rename domain references, never format text or UI buffers.
    pub fn rename(&mut self, old: &str, new: &str) -> Result<(), String> {
        let mut draft = self.clone();
        draft.rename_in_place(old, new)?;
        *self = draft;
        Ok(())
    }

    fn rename_in_place(&mut self, old: &str, new: &str) -> Result<(), String> {
        if old == new {
            return Ok(());
        }
        if !identifier(new)
            || self.symbols().contains(new)
            || self.reactions.iter().any(|r| r.id == new)
            || self.events.iter().any(|e| e.id == new)
        {
            return Err("Choose a unique valid model identifier.".into());
        }
        fn expr(source: &mut String, old: &str, new: &str) -> Result<(), String> {
            fn visit(e: &mut Expr, old: &str, new: &str) {
                match e {
                    Expr::Symbol(s) if s == old => *s = new.into(),
                    Expr::Unary(_, a) => visit(a, old, new),
                    Expr::Binary(_, a, b) => {
                        visit(a, old, new);
                        visit(b, old, new);
                    }
                    Expr::Call(_, args) => args.iter_mut().for_each(|a| visit(a, old, new)),
                    _ => {}
                }
            }
            let mut parsed = Expr::parse(source)?;
            visit(&mut parsed, old, new);
            *source = parsed.to_string();
            Ok(())
        }
        fn id(s: &mut String, old: &str, new: &str) {
            if s == old {
                *s = new.into();
            }
        }
        fn optional(s: &mut Option<String>, old: &str, new: &str) {
            if let Some(s) = s {
                id(s, old, new);
            }
        }
        for s in &mut self.species {
            id(&mut s.id, old, new);
            optional(&mut s.alias_of, old, new);
            optional(&mut s.compartment, old, new);
            if let Some(e) = &mut s.initial_expression {
                expr(e, old, new)?;
            }
        }
        for p in &mut self.parameters {
            id(&mut p.variable, old, new);
            expr(&mut p.expression, old, new)?;
        }
        for c in &mut self.compartments {
            id(&mut c.id, old, new);
            optional(&mut c.compartment, old, new);
            expr(&mut c.size, old, new)?;
        }
        for r in &mut self.reactions {
            id(&mut r.id, old, new);
            optional(&mut r.compartment, old, new);
            expr(&mut r.kinetic_law, old, new)?;
            for p in r.reactants.iter_mut().chain(&mut r.products) {
                id(&mut p.id, old, new);
            }
            if let Some(modifiers) = r.extra.get_mut("modifiers").and_then(Value::as_array_mut) {
                for m in modifiers {
                    if m["id"] == old {
                        m["id"] = new.into();
                    }
                }
            }
            if let Some(kinetics) = r.extra.get_mut("kinetics") {
                if kinetics["substrate"] == old {
                    kinetics["substrate"] = new.into();
                }
                if let Some(bindings) = kinetics["parameters"].as_object_mut() {
                    for value in bindings.values_mut() {
                        if value == old {
                            *value = new.into();
                        }
                    }
                }
            }
        }
        for r in &mut self.assignment_rules {
            id(&mut r.variable, old, new);
            expr(&mut r.expression, old, new)?;
        }
        for e in &mut self.events {
            id(&mut e.id, old, new);
            expr(&mut e.trigger, old, new)?;
            if let Some(d) = &mut e.delay {
                expr(d, old, new)?;
            }
            if let Some(p) = &mut e.priority {
                expr(p, old, new)?;
            }
            for a in &mut e.assignments {
                id(&mut a.variable, old, new);
                expr(&mut a.expression, old, new)?;
            }
        }
        for a in &mut self.annotations {
            id(&mut a.target, old, new);
        }
        self.validate()
    }
    fn validate_backgrounds(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for shape in &self.background_shapes {
            shape.validate()?;
            if !ids.insert(&shape.id) {
                return Err(format!(
                    "Duplicate background shape identifier '{}'.",
                    shape.id
                ));
            }
        }
        Ok(())
    }
    pub fn from_value(value: Value) -> Result<Self, String> {
        let model: Self =
            serde_json::from_value(value).map_err(|e| format!("Invalid model structure: {e}"))?;
        model.validate_backgrounds()?;
        Ok(model)
    }
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("Model contains only JSON-compatible data")
    }
    pub fn symbols(&self) -> BTreeSet<String> {
        self.species
            .iter()
            .map(|s| s.id.clone())
            .chain(self.parameters.iter().map(|p| p.variable.clone()))
            .chain(self.compartments.iter().map(|c| c.id.clone()))
            .collect()
    }
    pub fn validate(&self) -> Result<(), String> {
        self.validate_backgrounds()?;
        let mut ids = BTreeSet::new();
        for id in self
            .species
            .iter()
            .map(|s| &s.id)
            .chain(self.parameters.iter().map(|p| &p.variable))
            .chain(self.compartments.iter().map(|c| &c.id))
            .chain(self.reactions.iter().map(|r| &r.id))
            .chain(self.events.iter().map(|e| &e.id))
        {
            if !identifier(id)
                || [
                    "time",
                    "pi",
                    "e",
                    "exponentiale",
                    "true",
                    "false",
                    "model",
                    "end",
                ]
                .contains(&id.as_str())
                || !ids.insert(id)
            {
                return Err(format!("Invalid, reserved or duplicate identifier '{id}'."));
            }
        }
        if !identifier(&self.model_id) {
            return Err("Invalid model identifier.".into());
        }
        if ids.contains(&self.model_id) {
            return Err("The model identifier must not conflict with a model element.".into());
        }
        let known = self.symbols();
        let check_expr = |source: &str| -> Result<(), String> {
            let expr = Expr::parse(source)?;
            let mut used = BTreeSet::new();
            expr.symbols(&mut used);
            for id in used {
                if !known.contains(&id)
                    && ![
                        "time",
                        "pi",
                        "e",
                        "exponentiale",
                        "true",
                        "false",
                        "True",
                        "False",
                    ]
                    .contains(&id.as_str())
                {
                    return Err(format!("Unknown symbol '{id}' in '{source}'."));
                }
            }
            Ok(())
        };
        let check_compartment = |id: &Option<String>| -> Result<(), String> {
            if let Some(id) = id
                && !self.compartments.iter().any(|c| &c.id == id)
            {
                return Err(format!("Unknown compartment '{id}'."));
            }
            Ok(())
        };
        for s in &self.species {
            if !s.initial_value.is_finite() || s.initial_value < 0.0 {
                return Err(format!(
                    "{}: concentration must be finite and nonnegative.",
                    s.id
                ));
            }
            check_compartment(&s.compartment)?;
            if let Some(id) = &s.alias_of
                && !self
                    .species
                    .iter()
                    .any(|p| &p.id == id && p.alias_of.is_none())
            {
                return Err(format!("{}: missing primary species '{id}'.", s.id));
            }
            if let Some(expr) = &s.initial_expression {
                check_expr(expr)?;
            }
        }
        for c in &self.compartments {
            check_compartment(&c.compartment)?;
            check_expr(&c.size)?;
            let mut seen = BTreeSet::new();
            let mut current = Some(c.id.as_str());
            while let Some(id) = current {
                if !seen.insert(id) {
                    return Err(format!("Compartment containment cycle at '{id}'."));
                }
                current = self
                    .compartments
                    .iter()
                    .find(|c| c.id == id)
                    .and_then(|c| c.compartment.as_deref());
            }
        }
        for p in &self.parameters {
            check_expr(&p.expression)?;
        }
        for r in &self.reactions {
            check_compartment(&r.compartment)?;
            if r.reactants.is_empty() && r.products.is_empty() {
                return Err(format!("{}: empty reaction.", r.id));
            }
            for p in r.reactants.iter().chain(&r.products) {
                if !self.species.iter().any(|s| s.id == p.id) {
                    return Err(format!("{}: unknown species '{}'.", r.id, p.id));
                }
                if !p.stoichiometry.is_finite() || p.stoichiometry <= 0.0 {
                    return Err(format!("{}: invalid stoichiometry.", r.id));
                }
            }
            check_expr(&r.kinetic_law)?;
        }
        let mut rules = BTreeSet::new();
        let mutable_target = |id: &str| {
            !self
                .species
                .iter()
                .any(|s| s.id == id && (s.is_constant || s.alias_of.is_some()))
                && !self
                    .parameters
                    .iter()
                    .any(|p| p.variable == id && p.constant)
                && !self.compartments.iter().any(|c| c.id == id && c.constant)
        };
        for rule in &self.assignment_rules {
            if !known.contains(&rule.variable)
                || !rules.insert(&rule.variable)
                || !mutable_target(&rule.variable)
            {
                return Err(format!(
                    "Invalid or duplicate rule target '{}'.",
                    rule.variable
                ));
            }
            check_expr(&rule.expression)?;
        }
        for event in &self.events {
            check_expr(&event.trigger)?;
            if let Some(delay) = &event.delay {
                check_expr(delay)?;
            }
            if let Some(priority) = &event.priority {
                check_expr(priority)?;
            }
            if event.assignments.is_empty() {
                return Err(format!("{}: event has no assignments.", event.id));
            }
            let mut targets = BTreeSet::new();
            for assignment in &event.assignments {
                if !known.contains(&assignment.variable)
                    || !targets.insert(&assignment.variable)
                    || self.assignment_rules.iter().any(|r| {
                        r.variable == assignment.variable && r.kind == RuleKind::Assignment
                    })
                    || !mutable_target(&assignment.variable)
                {
                    return Err(format!(
                        "{}: invalid/conflicting event target '{}'.",
                        event.id, assignment.variable
                    ));
                }
                check_expr(&assignment.expression)?;
            }
        }
        for annotation in &self.annotations {
            if annotation.target != "model" && !ids.contains(&annotation.target) {
                return Err(format!(
                    "Annotation references unknown '{}'.",
                    annotation.target
                ));
            }
        }
        Ok(())
    }

    /// Resolve symbolic initial values without replacing their defining expressions.
    pub fn initial_scope(&self, time: f64) -> Result<BTreeMap<String, f64>, String> {
        let mut definitions: BTreeMap<String, String> = self
            .species
            .iter()
            .filter(|s| s.alias_of.is_none())
            .map(|s| {
                (
                    s.id.clone(),
                    s.initial_expression
                        .clone()
                        .unwrap_or_else(|| s.initial_value.to_string()),
                )
            })
            .chain(
                self.parameters
                    .iter()
                    .map(|p| (p.variable.clone(), p.expression.clone())),
            )
            .chain(
                self.compartments
                    .iter()
                    .map(|c| (c.id.clone(), c.size.clone())),
            )
            .collect();
        for rule in &self.assignment_rules {
            if rule.kind == RuleKind::Assignment {
                definitions.insert(rule.variable.clone(), rule.expression.clone());
            }
        }
        let mut values = BTreeMap::from([("time".into(), time)]);
        for s in &self.species {
            if let Some(primary) = &s.alias_of {
                definitions.insert(s.id.clone(), primary.clone());
            }
        }
        fn resolve(
            id: &str,
            definitions: &BTreeMap<String, String>,
            values: &mut BTreeMap<String, f64>,
            visiting: &mut BTreeSet<String>,
        ) -> Result<f64, String> {
            if let Some(value) = values.get(id) {
                return Ok(*value);
            }
            if visiting.len() >= 128 {
                return Err("Initialization dependency depth exceeds 128.".into());
            }
            if !visiting.insert(id.into()) {
                return Err(format!("Cyclic initialization/assignment at '{id}'."));
            }
            let source = definitions
                .get(id)
                .ok_or_else(|| format!("Unknown initial symbol '{id}'."))?;
            let result = Expr::parse(source)?
                .evaluate(&mut |name| resolve(name, definitions, values, visiting))?;
            visiting.remove(id);
            values.insert(id.into(), result);
            Ok(result)
        }
        for id in definitions.keys() {
            resolve(id, &definitions, &mut values, &mut BTreeSet::new())?;
        }
        Ok(values)
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn label_visibility_is_saved_without_changing_scientific_state() {
        let model =
            Model::from_value(json!({"species":[{"id":"A","initialValue":2}],"reactions":[]}))
                .unwrap();
        assert!(model.show_reaction_labels && model.show_concentration_labels);
        let mut hidden = model.to_value();
        hidden["showReactionLabels"] = json!(false);
        hidden["showConcentrationLabels"] = json!(false);
        let hidden = Model::from_value(hidden).unwrap();
        assert!(!hidden.show_reaction_labels && !hidden.show_concentration_labels);
        assert_eq!(hidden.scientific_key(), model.scientific_key());
        assert_eq!(hidden.initial_scope(0.0), model.initial_scope(0.0));
        assert_eq!(Model::from_value(hidden.to_value()).unwrap(), hidden);
    }
}

#[cfg(test)]
mod background_tests {
    use super::*;
    use serde_json::json;

    fn shape() -> Value {
        json!({"id":"bg1","x":100,"y":50,"w":300,"h":150,"shape":"ellipse","color":"#93c5fd","opacity":0.4})
    }

    #[test]
    fn background_shapes_round_trip_without_changing_scientific_state() {
        let mut model =
            Model::from_value(json!({"species":[{"id":"A","initialValue":2}],"reactions":[]}))
                .unwrap();
        assert!(model.background_shapes.is_empty());
        let scientific = model.scientific_key();
        let values = model.initial_scope(0.0).unwrap();
        model
            .background_shapes
            .push(serde_json::from_value(shape()).unwrap());
        model.validate().unwrap();
        assert_eq!(model.scientific_key(), scientific);
        assert_eq!(model.initial_scope(0.0).unwrap(), values);
        assert_eq!(Model::from_value(model.to_value()).unwrap(), model);
        model.background_shapes[0].opacity = 1.0;
        model.background_shapes[0].shape = "rectangle".into();
        model.background_shapes[0].x += 200.0;
        assert_eq!(model.scientific_key(), scientific);
    }

    #[test]
    fn invalid_or_duplicate_backgrounds_are_rejected_before_rendering() {
        for (key, value) in [
            ("w", json!(0)),
            ("h", json!(-1)),
            ("opacity", json!(1.1)),
            ("opacity", json!(-0.1)),
            ("shape", json!("unsupported")),
            ("color", json!("#xyzxyz")),
            ("x", json!(1e300)),
        ] {
            let mut background = shape();
            background[key] = value;
            assert!(
                Model::from_value(
                    json!({"species":[],"reactions":[],"backgroundShapes":[background]})
                )
                .is_err()
            );
        }
        assert!(
            Model::from_value(
                json!({"species":[],"reactions":[],"backgroundShapes":[shape(),shape()]})
            )
            .is_err()
        );
        let mut background: BackgroundShape = serde_json::from_value(shape()).unwrap();
        background.x = 3e38;
        background.w = 3e38;
        assert!(background.validate().is_err());
        background.x = 100.0;
        background.w = 300.0;
        background.opacity = f64::NAN;
        assert!(background.validate().is_err());
    }
}
