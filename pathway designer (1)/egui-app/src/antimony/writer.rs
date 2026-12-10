use crate::model::{expression::Expr, *};
use std::fmt::Write;

pub fn write(model: &Model) -> Result<String, String> {
    model.validate()?;
    let strings = std::iter::once(model.model_name.as_str())
        .chain(model.species.iter().map(|s| s.name.as_str()))
        .chain(model.parameters.iter().map(|p| p.name.as_str()))
        .chain(model.compartments.iter().map(|c| c.name.as_str()))
        .chain(model.reactions.iter().map(|r| r.name.as_str()))
        .chain(model.events.iter().map(|e| e.name.as_str()))
        .chain(
            model
                .annotations
                .iter()
                .flat_map(|a| a.values.iter().map(String::as_str)),
        );
    if strings
        .into_iter()
        .any(|s| s.chars().any(char::is_control) && s.contains("```"))
    {
        return Err(
            "Cannot encode metadata containing both control characters and triple backticks."
                .into(),
        );
    }
    let mut out = format!("model {}()\n", model.model_id);
    if !model.compartments.is_empty() {
        out.push_str("\n  // Compartments\n");
        for c in &model.compartments {
            writeln!(
                out,
                "  {} compartment {}{} = {};",
                if c.constant { "const" } else { "var" },
                c.id,
                inside(&c.compartment),
                canonical(&c.size)?
            )
            .unwrap();
        }
    }
    out.push_str("\n  // Species (concentrations)\n");
    for s in model.species.iter().filter(|s| s.alias_of.is_none()) {
        writeln!(
            out,
            "  {}species {}{};",
            if s.is_boundary || s.is_constant {
                "const "
            } else {
                "var "
            },
            s.id,
            inside(&s.compartment)
        )
        .unwrap();
    }
    if !model.parameters.is_empty() {
        out.push_str("\n  // Parameters / initial assignments\n");
        for p in &model.parameters {
            writeln!(
                out,
                "  {} formula {} = {};",
                if p.constant { "const" } else { "var" },
                p.variable,
                canonical(&p.expression)?
            )
            .unwrap();
        }
    }
    if !model.reactions.is_empty() {
        out.push_str("\n  // Reactions (rates are amount / time)\n");
        for r in &model.reactions {
            let side = |ps: &[Participant]| {
                ps.iter()
                    .map(|p| {
                        let id = model
                            .species
                            .iter()
                            .find(|s| s.id == p.id)
                            .and_then(|s| s.alias_of.as_ref())
                            .unwrap_or(&p.id);
                        format!(
                            "{}{id}",
                            if p.stoichiometry == 1.0 {
                                String::new()
                            } else {
                                format!("{} ", p.stoichiometry)
                            }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" + ")
            };
            writeln!(
                out,
                "  {}{}: {} {} {}; {};",
                r.id,
                inside(&r.compartment),
                side(&r.reactants),
                if r.is_reversible { "->" } else { "=>" },
                side(&r.products),
                effective_law(model, r)?
            )
            .unwrap();
        }
    }
    out.push_str("\n  // Initial concentrations\n");
    for s in model.species.iter().filter(|s| s.alias_of.is_none()) {
        let expr = s
            .initial_expression
            .clone()
            .unwrap_or_else(|| s.initial_value.to_string());
        writeln!(out, "  {} = {};", s.id, canonical(&expr)?).unwrap();
    }
    if !model.assignment_rules.is_empty() {
        out.push_str("\n  // Continuous assignments / rate rules\n");
        for rule in &model.assignment_rules {
            writeln!(
                out,
                "  {}{} {} {};",
                rule.variable,
                if rule.kind == RuleKind::Rate { "'" } else { "" },
                if rule.kind == RuleKind::Rate {
                    "="
                } else {
                    ":="
                },
                canonical(&rule.expression)?
            )
            .unwrap();
        }
    }
    if !model.events.is_empty() {
        out.push_str("\n  // Events\n");
        for e in &model.events {
            writeln!(
                out,
                "  {}: at {}{}, fromTrigger={}, persistent={}, t0={}{}: {};",
                e.id,
                e.delay
                    .as_ref()
                    .map(|d| canonical(d).map(|d| format!("{d} after ")))
                    .transpose()?
                    .unwrap_or_default(),
                canonical(&e.trigger)?,
                e.from_trigger,
                e.persistent,
                e.t0,
                e.priority
                    .as_ref()
                    .map(|p| canonical(p).map(|p| format!(", priority={p}")))
                    .transpose()?
                    .unwrap_or_default(),
                e.assignments
                    .iter()
                    .map(|a| canonical(&a.expression).map(|v| format!("{} = {v}", a.variable)))
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", ")
            )
            .unwrap();
        }
    }
    let names = model
        .species
        .iter()
        .filter(|s| s.alias_of.is_none())
        .map(|s| (&s.id, &s.name))
        .chain(model.parameters.iter().map(|p| (&p.variable, &p.name)))
        .chain(model.compartments.iter().map(|c| (&c.id, &c.name)))
        .chain(model.reactions.iter().map(|r| (&r.id, &r.name)))
        .chain(model.events.iter().map(|e| (&e.id, &e.name)));
    for (id, name) in names {
        if !name.is_empty() {
            writeln!(out, "  {id} is {};", quote(name)).unwrap();
        }
    }
    for a in &model.annotations {
        if a.predicate == "sboTerm" {
            let value = a.values.first().ok_or("Missing SBO term.")?;
            value.parse::<u32>().map_err(|_| "Invalid SBO term.")?;
            writeln!(out, "  {}.sboTerm = {value};", a.target).unwrap();
        } else {
            if !identifier(&a.predicate) || a.values.is_empty() {
                return Err("Invalid metadata predicate/values.".into());
            }
            writeln!(
                out,
                "  {} {} {};",
                a.target,
                a.predicate,
                a.values
                    .iter()
                    .map(|s| quote(s))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .unwrap();
        }
    }
    out.push_str("end\n");
    if !model.model_name.is_empty() {
        writeln!(out, "{} is {};", model.model_id, quote(&model.model_name)).unwrap();
    }
    // The writer uses the same accepted profile as the reader, and never emits
    // text that this application cannot safely load again.
    super::read(&out).map_err(|e| format!("Cannot export this model: {e}"))?;
    Ok(out)
}

fn quote(s: &str) -> String {
    if s.chars().any(char::is_control) {
        format!("```{s}```")
    } else {
        serde_json::to_string(s).unwrap()
    }
}
fn inside(c: &Option<String>) -> String {
    c.as_ref().map_or(String::new(), |id| format!(" in {id}"))
}
pub(crate) fn canonical(s: &str) -> Result<String, String> {
    Expr::parse(s).map(|e| e.to_string())
}

pub fn effective_law(model: &Model, r: &Reaction) -> Result<String, String> {
    fn aliases(e: &mut Expr, model: &Model) {
        match e {
            Expr::Symbol(id) => {
                if let Some(primary) = model
                    .species
                    .iter()
                    .find(|s| s.id == *id)
                    .and_then(|s| s.alias_of.as_ref())
                {
                    *id = primary.clone();
                }
            }
            Expr::Unary(_, a) => aliases(a, model),
            Expr::Binary(_, a, b) => {
                aliases(a, model);
                aliases(b, model);
            }
            Expr::Call(_, args) => args.iter_mut().for_each(|a| aliases(a, model)),
            _ => {}
        }
    }
    let mut expr = Expr::parse(&r.kinetic_law)?;
    aliases(&mut expr, model);
    let mut law = expr.to_string();
    if let Some(modifiers) = r.extra.get("modifiers").and_then(|v| v.as_array()) {
        for m in modifiers {
            let kind = m["kind"].as_str().unwrap_or("");
            if !["activation", "inhibition"].contains(&kind) {
                continue;
            }
            let id = m["id"]
                .as_str()
                .ok_or("Regulator has no species identifier.")?;
            let id = model
                .species
                .iter()
                .find(|s| s.id == id)
                .ok_or("Unknown regulatory species.")?
                .alias_of
                .as_deref()
                .unwrap_or(id);
            let k = m["K"].as_f64().unwrap_or(1.0);
            let n = m["n"].as_f64().unwrap_or(1.0);
            if !k.is_finite() || k <= 0.0 || !n.is_finite() || n <= 0.0 {
                return Err("Regulatory K and n must be finite and positive.".into());
            }
            law = format!(
                "({law}) * ({}^({n}) / ({k}^({n}) + {id}^({n})))",
                if kind == "activation" {
                    id.to_owned()
                } else {
                    k.to_string()
                }
            );
        }
    }
    canonical(&law)
}
