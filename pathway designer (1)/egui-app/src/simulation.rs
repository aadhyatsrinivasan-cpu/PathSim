//! Compile Rust models for Diffsol. State includes species, parameters and volumes;
//! algebraic assignments are evaluated from the current state, not from source text.
use crate::{
    antimony::effective_law,
    model::{expression::Expr, *},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

struct Scheduled {
    time: f64,
    event: usize,
    captured: Option<Vec<f64>>,
    execute: bool,
}

pub struct CompiledModel {
    model: Model,
    ids: Vec<String>,
    primary: Vec<usize>,
    initial: Vec<f64>,
    fixed: Vec<bool>,
    matrix: Vec<Vec<f64>>,
    laws: Vec<Expr>,
    activities: Vec<f64>,
    event_time_symbols: BTreeSet<String>,
    assignments: BTreeMap<String, Expr>,
    rate_rules: BTreeMap<String, Expr>,
    scheduled: Vec<Scheduled>,
}

impl CompiledModel {
    pub fn new(
        model: &Model,
        start: f64,
        boundaries: Option<&BTreeSet<String>>,
    ) -> Result<Self, String> {
        model.validate()?;
        if !start.is_finite() {
            return Err("Simulation start must be finite.".into());
        }
        let scope = model.initial_scope(start)?;
        let primary: Vec<_> = model
            .species
            .iter()
            .enumerate()
            .filter(|(_, s)| s.alias_of.is_none())
            .map(|(i, _)| i)
            .collect();
        let ids: Vec<_> = primary
            .iter()
            .map(|&i| model.species[i].id.clone())
            .chain(model.parameters.iter().map(|p| p.variable.clone()))
            .chain(model.compartments.iter().map(|c| c.id.clone()))
            .collect();
        if ids.is_empty() {
            return Err("Add a species, parameter or compartment before simulating.".into());
        }
        if let Some(boundaries) = boundaries
            && boundaries
                .iter()
                .any(|id| !primary.iter().any(|&i| &model.species[i].id == id))
        {
            return Err("Unknown boundary species.".into());
        }
        let initial: Vec<_> = ids.iter().map(|id| scope[id]).collect();
        for &i in &primary {
            if scope[&model.species[i].id] < 0.0 {
                return Err("Initial species concentrations must be nonnegative.".into());
            }
        }
        for c in &model.compartments {
            if scope[&c.id] <= 0.0 {
                return Err(format!("{}: compartment volume must be positive.", c.id));
            }
        }
        let fixed: Vec<_> = primary
            .iter()
            .map(|&i| {
                let s = &model.species[i];
                (s.is_constant || boundaries.map_or(s.is_boundary, |b| b.contains(&s.id)))
                    && !model.assignment_rules.iter().any(|r| r.variable == s.id)
            })
            .chain(std::iter::repeat_n(false, ids.len() - primary.len()))
            .collect();
        let mut matrix = vec![vec![0.0; model.reactions.len()]; primary.len()];
        for (j, r) in model.reactions.iter().enumerate() {
            for (sign, participants) in [(-1.0, &r.reactants), (1.0, &r.products)] {
                for p in participants {
                    let s = model.species.iter().find(|s| s.id == p.id).unwrap();
                    let id = s.alias_of.as_ref().unwrap_or(&s.id);
                    let i = ids.iter().position(|v| v == id).unwrap();
                    matrix[i][j] += sign * p.stoichiometry;
                }
            }
        }
        let laws = model
            .reactions
            .iter()
            .map(|r| effective_law(model, r).and_then(|s| Expr::parse(&s)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut assignments = BTreeMap::new();
        let mut rate_rules = BTreeMap::new();
        for r in &model.assignment_rules {
            let map = if r.kind == RuleKind::Assignment {
                &mut assignments
            } else {
                &mut rate_rules
            };
            map.insert(r.variable.clone(), Expr::parse(&r.expression)?);
        }
        for s in &model.species {
            if let Some(id) = &s.alias_of {
                assignments.insert(s.id.clone(), Expr::Symbol(id.clone()));
            }
        }
        let mut compiled = Self {
            model: model.clone(),
            ids,
            primary,
            initial,
            fixed,
            matrix,
            laws,
            activities: vec![1.0; model.reactions.len()],
            event_time_symbols: BTreeSet::new(),
            assignments,
            rate_rules,
            scheduled: vec![],
        };
        for (i, event) in model.events.iter().enumerate() {
            if event
                .assignments
                .iter()
                .any(|a| model.compartments.iter().any(|c| c.id == a.variable))
            {
                return Err("Compartment-volume event assignments are preserved for export but cannot yet be simulated; volume-jump concentration rescaling requires a dedicated adapter.".into());
            }
            let trigger = Expr::parse(&event.trigger)?;
            let threshold = rising_time(&trigger, model, &scope)?;
            let mut symbols = BTreeSet::new();
            trigger.symbols(&mut symbols);
            let mut pending: Vec<_> = symbols.into_iter().collect();
            while let Some(id) = pending.pop() {
                if compiled.event_time_symbols.insert(id.clone())
                    && let Some(parameter) = model.parameters.iter().find(|p| p.variable == id)
                {
                    let mut dependencies = BTreeSet::new();
                    Expr::parse(&parameter.expression)?.symbols(&mut dependencies);
                    pending.extend(dependencies);
                }
            }
            let start_true = trigger.evaluate(&mut |id| {
                scope
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("Unknown symbol {id}."))
            })? != 0.0;
            if start_true && !event.t0 {
                compiled.scheduled.push(Scheduled {
                    time: start,
                    event: i,
                    captured: None,
                    execute: false,
                });
            } else if let Some(time) = threshold
                && (time > start || (time == start && !start_true))
            {
                compiled.scheduled.push(Scheduled {
                    time,
                    event: i,
                    captured: None,
                    execute: false,
                });
            }
        }
        compiled.derivative(start, &compiled.initial)?;
        Ok(compiled)
    }

    fn scope(&self, time: f64, state: &[f64]) -> Result<BTreeMap<String, f64>, String> {
        if state.len() != self.ids.len() || state.iter().any(|v| !v.is_finite()) {
            return Err("Invalid simulation state.".into());
        }
        let mut values: BTreeMap<_, _> = self
            .ids
            .iter()
            .cloned()
            .zip(state.iter().copied())
            .collect();
        values.insert("time".into(), time);
        fn assigned(
            id: &str,
            assignments: &BTreeMap<String, Expr>,
            values: &mut BTreeMap<String, f64>,
            visited: &mut BTreeSet<String>,
            active: &mut BTreeSet<String>,
        ) -> Result<f64, String> {
            if visited.contains(id) || !assignments.contains_key(id) {
                return values
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("Unknown symbol {id}."));
            }
            if active.len() >= 128 {
                return Err("Assignment dependency depth exceeds 128.".into());
            }
            if !active.insert(id.into()) {
                return Err(format!("Cyclic assignment at '{id}'."));
            }
            let value = assignments[id]
                .evaluate(&mut |name| assigned(name, assignments, values, visited, active))?;
            active.remove(id);
            visited.insert(id.into());
            values.insert(id.into(), value);
            Ok(value)
        }
        // Aliases are resolved before and after assignments.
        for s in &self.model.species {
            if let Some(id) = &s.alias_of {
                values.insert(s.id.clone(), values[id]);
            }
        }
        let mut visited = BTreeSet::new();
        for id in self.assignments.keys() {
            assigned(
                id,
                &self.assignments,
                &mut values,
                &mut visited,
                &mut BTreeSet::new(),
            )?;
        }
        for s in &self.model.species {
            if let Some(id) = &s.alias_of {
                values.insert(s.id.clone(), values[id]);
            }
        }
        for c in &self.model.compartments {
            if values[&c.id] <= 0.0 {
                return Err(format!(
                    "{}: compartment volume must remain positive.",
                    c.id
                ));
            }
        }
        Ok(values)
    }
    pub fn rates(&self, time: f64, state: &[f64]) -> Result<Vec<f64>, String> {
        let scope = self.scope(time, state)?;
        self.laws
            .iter()
            .zip(&self.activities)
            .map(|(e, activity)| {
                e.evaluate(&mut |id| {
                    scope
                        .get(id)
                        .copied()
                        .ok_or_else(|| format!("Unknown symbol {id}."))
                })
                .map(|v| v * activity)
            })
            .collect()
    }
    pub fn observe(&self, time: f64, state: &[f64]) -> Result<Vec<f64>, String> {
        let scope = self.scope(time, state)?;
        self.primary
            .iter()
            .map(|&i| {
                let s = &self.model.species[i];
                let value = scope[&s.id];
                if value < -1e-12 {
                    Err(format!("{}: negative assigned concentration.", s.id))
                } else {
                    Ok(value.max(0.0))
                }
            })
            .collect()
    }
    pub fn parameter_values(&self, time: f64, state: &[f64]) -> Result<Vec<f64>, String> {
        let scope = self.scope(time, state)?;
        Ok(self
            .model
            .parameters
            .iter()
            .map(|p| scope[&p.variable])
            .collect())
    }
    pub fn derivative(&self, time: f64, state: &[f64]) -> Result<Vec<f64>, String> {
        let scope = self.scope(time, state)?;
        let resolve = |id: &str| {
            scope
                .get(id)
                .copied()
                .ok_or_else(|| format!("Unknown symbol {id}."))
        };
        let flux = self
            .laws
            .iter()
            .zip(&self.activities)
            .map(|(e, activity)| e.evaluate(&mut |id| resolve(id)).map(|v| v * activity))
            .collect::<Result<Vec<_>, _>>()?;
        let mut result = vec![0.0; state.len()];
        for (i, &index) in self.primary.iter().enumerate() {
            let s = &self.model.species[index];
            if self.fixed[i] || self.assignments.contains_key(&s.id) {
                continue;
            }
            let volume = s.compartment.as_ref().map_or(1.0, |id| scope[id]);
            if volume <= 0.0 {
                return Err("Compartment volume must stay positive.".into());
            }
            result[i] = self.matrix[i]
                .iter()
                .zip(&flux)
                .map(|(n, v)| n * v)
                .sum::<f64>()
                / volume;
            if let Some(c) = &s.compartment {
                if self.assignments.contains_key(c) {
                    return Err("Assignment-defined compartment volumes cannot yet be simulated; use a fixed volume or rate rule.".into());
                }
                if let Some(rule) = self.rate_rules.get(c) {
                    result[i] -= scope[&s.id] / volume * rule.evaluate(&mut |id| resolve(id))?;
                }
            }
        }
        for (i, id) in self.ids.iter().enumerate() {
            if let Some(rule) = self.rate_rules.get(id) {
                if i < self.primary.len() && self.model.species[self.primary[i]].is_constant {
                    return Err(format!("{id}: constant species cannot have a rate rule."));
                }
                result[i] = rule.evaluate(&mut |name| resolve(name))?;
            }
        }
        Ok(result)
    }
    pub fn perturb(
        &mut self,
        time: f64,
        state: &[f64],
        kind: &str,
        id: &str,
        value: f64,
    ) -> Result<Vec<f64>, String> {
        if !value.is_finite() || !time.is_finite() {
            return Err("Live perturbations must have finite values and times.".into());
        }
        self.scope(time, state)?;
        let mut next = state.to_vec();
        let mut activity_change = None;
        match kind {
            "species" | "parameter" => {
                let id = self
                    .model
                    .species
                    .iter()
                    .find(|s| s.id == id)
                    .and_then(|s| s.alias_of.as_deref())
                    .unwrap_or(id);
                let index = self
                    .ids
                    .iter()
                    .position(|v| v == id)
                    .ok_or("Unknown live state variable.")?;
                let species = index < self.primary.len();
                if species != (kind == "species")
                    || (!species && index >= self.primary.len() + self.model.parameters.len())
                {
                    return Err("This live control does not match the state variable.".into());
                }
                if self.assignments.contains_key(id) {
                    return Err(format!(
                        "{id} is defined by an assignment rule and cannot be perturbed independently."
                    ));
                }
                if self.event_time_symbols.contains(id) {
                    return Err(format!(
                        "{id} determines a scheduled event time and is locked during live simulation."
                    ));
                }
                if species && value < 0.0 {
                    return Err("Concentrations must be nonnegative.".into());
                }
                next[index] = value;
            }
            "activity" => {
                if value < 0.0 {
                    return Err("Reaction activity must be nonnegative.".into());
                }
                let index = self
                    .model
                    .reactions
                    .iter()
                    .position(|r| r.id == id)
                    .ok_or("Unknown reaction.")?;
                activity_change = Some((index, self.activities[index]));
                self.activities[index] = value;
            }
            _ => return Err("Unsupported live perturbation control.".into()),
        }
        let validation = self.observe(time, &next).and_then(|_| {
            let derivative = self.derivative(time, &next)?;
            if derivative.iter().any(|v| !v.is_finite())
                || self.rates(time, &next)?.iter().any(|v| !v.is_finite())
            {
                return Err("This perturbation produces non-finite reaction rates.".into());
            }
            Ok(())
        });
        if let Err(error) = validation {
            if let Some((i, previous)) = activity_change {
                self.activities[i] = previous;
            }
            return Err(error);
        }
        Ok(next)
    }
    pub fn next_breakpoint(&self, after: f64, end: f64) -> f64 {
        self.scheduled
            .iter()
            .filter(|s| s.time > after && s.time <= end)
            .map(|s| s.time)
            .fold(end, f64::min)
    }
    /// Apply simultaneous assignments atomically; priority orders distinct events.
    pub fn apply_events(&mut self, time: f64, state: &mut [f64]) -> Result<(), String> {
        let mut due = Vec::new();
        let mut remaining = Vec::new();
        for item in self.scheduled.drain(..) {
            if item.time == time {
                due.push(item);
            } else {
                remaining.push(item);
            }
        }
        self.scheduled = remaining;
        if due.len() > 10000 {
            return Err("Event execution limit exceeded.".into());
        }
        let trigger_scope = self.scope(time, state)?;
        let evaluate = |source: &str, scope: &BTreeMap<String, f64>| {
            Expr::parse(source)?.evaluate(&mut |id| {
                scope
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("Unknown symbol {id}."))
            })
        };
        let mut executions = Vec::new();
        // All trigger-time values are captured before any simultaneous event executes.
        for mut item in due {
            if !item.execute {
                let event = &self.model.events[item.event];
                let delay = event
                    .delay
                    .as_ref()
                    .map(|d| evaluate(d, &trigger_scope))
                    .transpose()?
                    .unwrap_or(0.0);
                if delay < 0.0 || !(time + delay).is_finite() {
                    return Err(format!("{}: invalid event delay.", event.id));
                }
                item.time = time + delay;
                item.captured = if event.from_trigger {
                    Some(
                        event
                            .assignments
                            .iter()
                            .map(|a| evaluate(&a.expression, &trigger_scope))
                            .collect::<Result<Vec<_>, _>>()?,
                    )
                } else {
                    None
                };
                item.execute = true;
            }
            if item.time == time {
                executions.push(item);
            } else {
                self.scheduled.push(item);
            }
        }
        while !executions.is_empty() {
            let scope = self.scope(time, state)?;
            let mut best = 0;
            let mut best_priority = f64::NEG_INFINITY;
            for (i, item) in executions.iter().enumerate() {
                let priority = self.model.events[item.event]
                    .priority
                    .as_ref()
                    .map(|p| evaluate(p, &scope))
                    .transpose()?
                    .unwrap_or(0.0);
                if priority > best_priority
                    || (priority == best_priority && item.event < executions[best].event)
                {
                    best = i;
                    best_priority = priority;
                }
            }
            let item = executions.remove(best);
            let event = &self.model.events[item.event];
            let values = match item.captured {
                Some(values) => values,
                None => event
                    .assignments
                    .iter()
                    .map(|a| evaluate(&a.expression, &scope))
                    .collect::<Result<Vec<_>, _>>()?,
            };
            for (assignment, value) in event.assignments.iter().zip(values) {
                let index = self
                    .ids
                    .iter()
                    .position(|id| id == &assignment.variable)
                    .ok_or("Event assignment to an alias is unsupported.")?;
                if index < self.primary.len() && value < 0.0 {
                    return Err(format!(
                        "{}: event assigns negative concentration.",
                        event.id
                    ));
                }
                state[index] = value;
            }
        }
        Ok(())
    }
    pub fn info(&self) -> Value {
        let species: Vec<_> = self
            .primary
            .iter()
            .map(|&i| {
                let s = &self.model.species[i];
                json!({"id":s.id,"name":if s.name.is_empty(){&s.id}else{&s.name}})
            })
            .collect();
        let equations: Vec<_> = self
            .primary
            .iter()
            .enumerate()
            .map(|(i, &j)| {
                let s = &self.model.species[j];
                if let Some(rule) = self.assignments.get(&s.id) {
                    return format!("{} := {rule}", s.id);
                }
                if let Some(rule) = self.rate_rules.get(&s.id) {
                    return format!("d{}/dt = {rule}", s.id);
                }
                if self.fixed[i] {
                    return format!("d{}/dt = 0 (fixed reservoir)", s.id);
                }
                let terms = self.matrix[i]
                    .iter()
                    .zip(&self.model.reactions)
                    .filter(|(n, _)| **n != 0.0)
                    .map(|(n, r)| format!("{n}*v_{}", r.id))
                    .collect::<Vec<_>>()
                    .join(" + ");
                format!(
                    "d{}/dt = ({}) / {}",
                    s.id,
                    if terms.is_empty() { "0" } else { &terms },
                    s.compartment.as_deref().unwrap_or("1")
                )
            })
            .collect();
        let nonnegative: Vec<_> = (0..self.ids.len())
            .map(|i| {
                i < self.primary.len() || i >= self.primary.len() + self.model.parameters.len()
            })
            .collect();
        let species_controls: Vec<_> = self
            .primary
            .iter()
            .enumerate()
            .map(|(index, &i)| {
                let s = &self.model.species[i];
                json!({"id":s.id,"index":index,"editable":!self.assignments.contains_key(&s.id)})
            })
            .collect();
        let parameters: Vec<_> = self.model.parameters.iter().enumerate().map(|(i, p)| {
            let reason = if self.assignments.contains_key(&p.variable) { "Defined by an assignment rule." }
                else if self.event_time_symbols.contains(&p.variable) { "Determines a scheduled event time; locked during this experiment." }
                else { "" };
            json!({"id":p.variable,"index":self.primary.len()+i,"parameterIndex":i,"editable":reason.is_empty(),"reason":reason})
        }).collect();
        let reactions: Vec<_> = self.model.reactions.iter().enumerate().map(|(i, r)| {
            let mut symbols = BTreeSet::new();
            self.laws[i].symbols(&mut symbols);
            let mut pending: Vec<_> = symbols.iter().cloned().collect();
            while let Some(id) = pending.pop() {
                if let Some(expression) = self.assignments.get(&id) {
                    let mut dependencies = BTreeSet::new();
                    expression.symbols(&mut dependencies);
                    for dependency in dependencies {
                        if symbols.insert(dependency.clone()) { pending.push(dependency); }
                    }
                }
            }
            json!({"id":r.id,"activity":self.activities[i],"parameters":parameters.iter().filter(|p|symbols.contains(p["id"].as_str().unwrap())).map(|p|p["id"].clone()).collect::<Vec<_>>()})
        }).collect();
        json!({"initial":self.initial,"fixed":self.fixed,"nonnegative":nonnegative,"species":species,"matrix":self.matrix,"reactionIds":self.model.reactions.iter().map(|r| &r.id).collect::<Vec<_>>(),"equations":equations,"warnings":[],
            "stateIds":self.ids,"speciesControls":species_controls,"parameters":parameters,"reactionControls":reactions})
    }
}

fn rising_time(
    trigger: &Expr,
    model: &Model,
    scope: &BTreeMap<String, f64>,
) -> Result<Option<f64>, String> {
    if let Expr::Binary(op, a, b) = trigger {
        let threshold = match (&**a, op.as_str(), &**b) {
            (Expr::Symbol(s), ">" | ">=", expr) if s == "time" => Some(expr),
            (expr, "<" | "<=", Expr::Symbol(s)) if s == "time" => Some(expr),
            _ => None,
        };
        if let Some(expr) = threshold {
            let mut symbols = BTreeSet::new();
            expr.symbols(&mut symbols);
            fn constant(
                id: &str,
                model: &Model,
                visiting: &mut BTreeSet<String>,
            ) -> Result<(), String> {
                if ["pi", "e", "exponentiale"].contains(&id) {
                    return Ok(());
                }
                let p = model.parameters.iter().find(|p| p.variable == id).ok_or(
                    "Event time thresholds may use only literal values or constant parameters.",
                )?;
                if !p.constant
                    || model.assignment_rules.iter().any(|r| r.variable == id)
                    || model
                        .events
                        .iter()
                        .any(|e| e.assignments.iter().any(|a| a.variable == id))
                    || !visiting.insert(id.into())
                {
                    return Err(
                        "Event time thresholds must be constant, without mutable dependencies."
                            .into(),
                    );
                }
                let mut dependencies = BTreeSet::new();
                Expr::parse(&p.expression)?.symbols(&mut dependencies);
                for dependency in dependencies {
                    constant(&dependency, model, visiting)?;
                }
                visiting.remove(id);
                Ok(())
            }
            for id in symbols {
                constant(&id, model, &mut BTreeSet::new())?;
            }
            return expr
                .evaluate(&mut |id| {
                    scope
                        .get(id)
                        .copied()
                        .ok_or_else(|| format!("Unknown event-time symbol {id}."))
                })
                .map(Some);
        }
    }
    Err("This Diffsol adapter supports scheduled events of the form 'at time >= constant'. State-dependent/compound event triggers are preserved for export, but require a root-finding event adapter before simulation.".into())
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::*;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub struct SimulationKernel {
        compiled: CompiledModel,
    }
    fn error(e: String) -> JsValue {
        JsValue::from_str(&e)
    }
    #[wasm_bindgen]
    impl SimulationKernel {
        #[wasm_bindgen(constructor)]
        pub fn new(model: &str, start: f64, boundaries: &str) -> Result<Self, JsValue> {
            let model: Model = serde_json::from_str(model).map_err(|e| error(e.to_string()))?;
            let boundaries: Option<BTreeSet<String>> =
                serde_json::from_str(boundaries).map_err(|e| error(e.to_string()))?;
            Ok(Self {
                compiled: CompiledModel::new(&model, start, boundaries.as_ref()).map_err(error)?,
            })
        }
        pub fn info(&self) -> String {
            self.compiled.info().to_string()
        }
        pub fn derivative(&self, time: f64, state: &[f64]) -> Result<Vec<f64>, JsValue> {
            self.compiled.derivative(time, state).map_err(error)
        }
        pub fn rates(&self, time: f64, state: &[f64]) -> Result<Vec<f64>, JsValue> {
            self.compiled.rates(time, state).map_err(error)
        }
        pub fn observe(&self, time: f64, state: &[f64]) -> Result<Vec<f64>, JsValue> {
            self.compiled.observe(time, state).map_err(error)
        }
        pub fn parameter_values(&self, time: f64, state: &[f64]) -> Result<Vec<f64>, JsValue> {
            self.compiled.parameter_values(time, state).map_err(error)
        }
        pub fn next_breakpoint(&self, after: f64, end: f64) -> f64 {
            self.compiled.next_breakpoint(after, end)
        }
        pub fn apply_events(&mut self, time: f64, state: &[f64]) -> Result<Vec<f64>, JsValue> {
            let mut state = state.to_vec();
            self.compiled
                .apply_events(time, &mut state)
                .map_err(error)?;
            Ok(state)
        }
        pub fn perturb(
            &mut self,
            time: f64,
            state: &[f64],
            kind: &str,
            id: &str,
            value: f64,
        ) -> Result<Vec<f64>, JsValue> {
            self.compiled
                .perturb(time, state, kind, id, value)
                .map_err(error)
        }
    }
}
