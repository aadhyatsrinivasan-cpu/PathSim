use super::{Error, Token, lex};
use crate::model::{expression::Expr, *};
use std::collections::BTreeMap;

pub fn read(source: &str) -> Result<Model, Error> {
    let mut parser = Parser {
        source,
        tokens: lex(source)?,
        pos: 0,
        model: Model::default(),
        qualifiers: BTreeMap::new(),
    };
    let mut wrapped = false;
    let mut ended = false;
    while let Some(statement) = parser.statement()? {
        let first = statement[0].text.as_str();
        if first == "model" && !wrapped && parser.model == Model::default() {
            if statement.len() < 2 || !identifier(&statement[1].text) {
                return Err(parser.error(&statement, "Expected model identifier."));
            }
            let tail: Vec<_> = statement[2..].iter().map(|t| t.text.as_str()).collect();
            if !tail.is_empty() && tail != ["(", ")"] {
                return Err(parser.error(
                    &statement,
                    "Model interfaces/submodels are not supported; import a flattened model.",
                ));
            }
            parser.model.model_id = statement[1].text.clone();
            wrapped = true;
            continue;
        }
        if first == "end" && statement.len() == 1 {
            if !wrapped || ended {
                return Err(parser.error(&statement, "Unexpected 'end'."));
            }
            ended = true;
            continue;
        }
        if ended {
            if statement.len() == 3
                && statement[0].text == parser.model.model_id
                && statement[1].text == "is"
                && statement[2].quoted
            {
                parser.model.model_name = statement[2].text.clone();
                continue;
            }
            return Err(parser.error(&statement, "Only one flat model can be imported."));
        }
        parser.process(&statement)?;
    }
    if wrapped && !ended {
        return Err(Error::at(source, source.len(), "Missing 'end'."));
    }
    let explicit: std::collections::BTreeSet<_> = parser
        .model
        .species
        .iter()
        .filter(|s| s.compartment.is_some())
        .map(|s| s.id.clone())
        .collect();
    for r in &parser.model.reactions {
        if let Some(compartment) = &r.compartment {
            for p in r.reactants.iter().chain(&r.products) {
                if !explicit.contains(&p.id) {
                    parser
                        .model
                        .species
                        .iter_mut()
                        .find(|s| s.id == p.id)
                        .unwrap()
                        .compartment = Some(compartment.clone());
                }
            }
        }
    }
    parser
        .model
        .validate()
        .map_err(|e| Error::at(source, source.len(), e))?;
    let scope = parser
        .model
        .initial_scope(0.0)
        .map_err(|e| Error::at(source, source.len(), e))?;
    for s in &mut parser.model.species {
        if let Some(value) = scope.get(&s.id) {
            s.initial_value = *value;
        }
    }
    parser
        .model
        .validate()
        .map_err(|e| Error::at(source, source.len(), e))?;
    Ok(parser.model)
}

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    model: Model,
    qualifiers: BTreeMap<String, bool>,
}

fn split<'a>(tokens: &'a [Token], delimiter: &str) -> Vec<&'a [Token]> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut depth = 0;
    for (i, t) in tokens.iter().enumerate() {
        if t.quoted {
            continue;
        }
        if t.text == "(" {
            depth += 1;
        }
        if t.text == ")" {
            depth -= 1;
        }
        if depth == 0 && t.text == delimiter {
            result.push(&tokens[start..i]);
            start = i + 1;
        }
    }
    result.push(&tokens[start..]);
    result
}
fn at(tokens: &[Token], index: usize) -> &str {
    tokens.get(index).map_or("", |t| t.text.as_str())
}
fn joined(tokens: &[Token]) -> String {
    tokens
        .iter()
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Parser<'_> {
    fn error(&self, tokens: &[Token], message: impl Into<String>) -> Error {
        Error::at(
            self.source,
            tokens.first().map_or(self.source.len(), |t| t.offset),
            message,
        )
    }
    fn expression(&self, tokens: &[Token]) -> Result<String, Error> {
        if tokens.iter().any(|t| t.quoted) {
            return Err(self.error(
                tokens,
                "Strings are metadata, not mathematical expressions.",
            ));
        }
        Expr::parse(&joined(tokens))
            .map(|e| e.to_string())
            .map_err(|e| self.error(tokens, e))
    }
    fn statement(&mut self) -> Result<Option<Vec<Token>>, Error> {
        while self.pos < self.tokens.len()
            && [";", "\n"].contains(&self.tokens[self.pos].text.as_str())
        {
            self.pos += 1;
        }
        if self.pos >= self.tokens.len() {
            return Ok(None);
        }
        let mut result = Vec::new();
        let mut depth = 0_i32;
        while let Some(t) = self.tokens.get(self.pos) {
            self.pos += 1;
            if !t.quoted {
                if t.text == "(" {
                    depth += 1;
                }
                if t.text == ")" {
                    depth -= 1;
                }
                if !(0..=128).contains(&depth) {
                    return Err(self.error(
                        std::slice::from_ref(t),
                        "Unbalanced/excessively nested parentheses.",
                    ));
                }
                if depth == 0 && [";", "\n"].contains(&t.text.as_str()) {
                    // Permit a metadata value or event assignment to wrap after a comma/colon.
                    if t.text == "\n"
                        && result
                            .last()
                            .is_some_and(|t: &Token| [",", ":"].contains(&t.text.as_str()))
                    {
                        continue;
                    }
                    return Ok(Some(result));
                }
                if t.text == "\n" {
                    continue;
                }
            }
            result.push(t.clone());
        }
        if depth != 0 {
            return Err(self.error(&result, "Unclosed parentheses."));
        }
        Ok(Some(result))
    }
    fn ensure_species(&mut self, id: &str, boundary: bool) -> Result<(), Error> {
        if !identifier(id) {
            return Err(Error::at(
                self.source,
                0,
                format!("Invalid species identifier '{id}'."),
            ));
        }
        if let Some(s) = self.model.species.iter_mut().find(|s| s.id == id) {
            s.is_boundary |= boundary;
            return Ok(());
        }
        if self.model.compartments.iter().any(|c| c.id == id) {
            return Err(Error::at(
                self.source,
                0,
                format!("'{id}' is already a compartment."),
            ));
        }
        let parameter = self
            .model
            .parameters
            .iter()
            .position(|p| p.variable == id)
            .map(|i| self.model.parameters.remove(i));
        let i = self.model.species.len();
        let s = Species {
            id: id.into(),
            name: parameter.as_ref().map_or(String::new(), |p| p.name.clone()),
            compartment: None,
            initial_value: 0.0,
            initial_expression: parameter.map(|p| p.expression),
            is_boundary: boundary || self.qualifiers.get(id) == Some(&true),
            is_constant: false,
            alias_of: None,
            extra: BTreeMap::from([
                ("x".into(), (150.0 + (i % 4) as f64 * 210.0).into()),
                ("y".into(), (150.0 + (i / 4) as f64 * 160.0).into()),
                ("w".into(), 100.into()),
                ("h".into(), 42.into()),
            ]),
        };
        self.model.species.push(s);
        Ok(())
    }
    fn ensure_compartment(&mut self, id: &str) -> Result<(), Error> {
        if !identifier(id) {
            return Err(Error::at(self.source, 0, "Invalid compartment identifier."));
        }
        if self.model.compartments.iter().any(|c| c.id == id) {
            return Ok(());
        }
        if self.model.symbols().contains(id) {
            return Err(Error::at(
                self.source,
                0,
                format!("'{id}' is already declared with another type."),
            ));
        }
        self.model.compartments.push(Compartment {
            id: id.into(),
            name: String::new(),
            compartment: None,
            size: "1".into(),
            constant: true,
            extra: Extras::new(),
        });
        Ok(())
    }
    fn ensure_parameter(&mut self, id: &str) -> Result<(), Error> {
        if !identifier(id) {
            return Err(Error::at(
                self.source,
                0,
                format!("Invalid identifier '{id}'."),
            ));
        }
        if !self.model.symbols().contains(id) {
            self.model.parameters.push(Parameter {
                variable: id.into(),
                expression: "0".into(),
                name: String::new(),
                constant: self.qualifiers.get(id).copied().unwrap_or(true),
                extra: Extras::new(),
            });
        }
        Ok(())
    }
    fn set_initial(&mut self, id: &str, expr: String) -> Result<(), Error> {
        if let Some(s) = self.model.species.iter_mut().find(|s| s.id == id) {
            s.initial_expression = Some(expr);
        } else if let Some(c) = self.model.compartments.iter_mut().find(|c| c.id == id) {
            c.size = expr;
        } else if let Some(r) = self.model.reactions.iter_mut().find(|r| r.id == id) {
            r.kinetic_law = expr;
        } else {
            self.ensure_parameter(id)?;
            self.model
                .parameters
                .iter_mut()
                .find(|p| p.variable == id)
                .unwrap()
                .expression = expr;
        }
        Ok(())
    }
    fn set_variable(&mut self, id: &str) {
        if let Some(p) = self.model.parameters.iter_mut().find(|p| p.variable == id) {
            p.constant = false;
        }
        if let Some(c) = self.model.compartments.iter_mut().find(|c| c.id == id) {
            c.constant = false;
        }
    }
    fn participants(&mut self, tokens: &[Token]) -> Result<Vec<Participant>, Error> {
        if tokens.is_empty() {
            return Ok(vec![]);
        }
        split(tokens, "+")
            .into_iter()
            .map(|part| {
                let mut i = 0;
                let coefficient = at(part, i).parse::<f64>().ok();
                if coefficient.is_some() {
                    i += 1;
                    if at(part, i) == "*" {
                        i += 1;
                    }
                }
                let boundary = at(part, i) == "$";
                if boundary {
                    i += 1;
                }
                let id = at(part, i);
                if i + 1 != part.len() {
                    return Err(self.error(part, "Expected [stoichiometry] [$]species."));
                }
                self.ensure_species(id, boundary)?;
                Ok(Participant {
                    id: id.into(),
                    stoichiometry: coefficient.unwrap_or(1.0),
                    extra: Extras::new(),
                })
            })
            .collect()
    }
    fn process(&mut self, tokens: &[Token]) -> Result<(), Error> {
        if let Some(index) = tokens
            .iter()
            .position(|t| !t.quoted && ["->", "=>", "<->"].contains(&t.text.as_str()))
        {
            let colon = tokens[..index].iter().position(|t| t.text == ":");
            let (id, compartment, start) = if let Some(colon) = colon {
                let compartment = if at(tokens, 1) == "in" && colon == 3 {
                    Some(tokens[2].text.clone())
                } else if colon == 1 {
                    None
                } else {
                    return Err(self.error(tokens, "Invalid reaction identifier/compartment."));
                };
                (tokens[0].text.clone(), compartment, colon + 1)
            } else {
                let mut n = self.model.reactions.len() + 1;
                while self.model.symbols().contains(&format!("J{n}"))
                    || self.model.reactions.iter().any(|r| r.id == format!("J{n}"))
                {
                    n += 1;
                }
                (format!("J{n}"), None, 0)
            };
            if let Some(id) = &compartment {
                self.ensure_compartment(id)?;
            }
            let reactants = self.participants(&tokens[start..index])?;
            let products = self.participants(&tokens[index + 1..])?;
            let law = self
                .statement()?
                .ok_or_else(|| self.error(tokens, "Reaction requires '; rate-law;'."))?;
            let kinetic_law = self.expression(&law)?;
            let n = self.model.reactions.len();
            self.model.reactions.push(Reaction {
                id,
                name: String::new(),
                compartment,
                reactants,
                products,
                kinetic_law,
                is_reversible: tokens[index].text != "=>",
                extra: BTreeMap::from([
                    ("isLinear".into(), true.into()),
                    ("jx".into(), (300.0 + n as f64 * 70.0).into()),
                    ("jy".into(), (200.0 + n as f64 * 90.0).into()),
                ]),
            });
            return Ok(());
        }
        let event_start = if at(tokens, 0) == "at" {
            Some(0)
        } else if at(tokens, 1) == ":" && at(tokens, 2) == "at" {
            Some(2)
        } else {
            None
        };
        if let Some(start) = event_start {
            return self.event(tokens, start);
        }
        let first = at(tokens, 0);
        if ["species", "compartment", "formula", "const", "var"].contains(&first) {
            return self.declaration(tokens);
        }
        if tokens.len() >= 3 && at(tokens, 1) == "is" && tokens[2].quoted {
            if tokens.len() != 3 {
                return Err(self.error(tokens, "Expected one quoted display name."));
            }
            let id = first;
            let name = tokens[2].text.clone();
            if let Some(s) = self.model.species.iter_mut().find(|s| s.id == id) {
                s.name = name;
            } else if let Some(r) = self.model.reactions.iter_mut().find(|r| r.id == id) {
                r.name = name;
            } else if let Some(c) = self.model.compartments.iter_mut().find(|c| c.id == id) {
                c.name = name;
            } else if let Some(e) = self.model.events.iter_mut().find(|e| e.id == id) {
                e.name = name;
            } else {
                self.ensure_parameter(id)?;
                self.model
                    .parameters
                    .iter_mut()
                    .find(|p| p.variable == id)
                    .unwrap()
                    .name = name;
            }
            return Ok(());
        }
        let metadata_keys = [
            "identity",
            "part",
            "hasPart",
            "isPartOf",
            "description",
            "notes",
            "origin",
            "taxon",
            "created",
            "modified",
            "model_entity_is",
            "model_entity_isDescribedBy",
            "biol_is",
            "biol_hasPart",
            "biol_isPartOf",
            "biol_isVersionOf",
            "biol_hasVersion",
            "biol_isHomologTo",
            "biol_isDescribedBy",
            "biol_isEncodedBy",
            "biol_encodes",
            "biol_occursIn",
            "biol_hasProperty",
            "biol_isPropertyOf",
            "biol_hasTaxon",
        ];
        if metadata_keys.contains(&at(tokens, 1)) {
            let mut values = Vec::new();
            for value in split(&tokens[2..], ",") {
                if value.len() != 1 || !value[0].quoted {
                    return Err(self.error(tokens, "Metadata values must be quoted strings."));
                }
                values.push(value[0].text.clone());
            }
            self.model.annotations.push(Annotation {
                target: first.into(),
                predicate: at(tokens, 1).into(),
                values,
            });
            return Ok(());
        }
        if at(tokens, 1) == "."
            && at(tokens, 2) == "sboTerm"
            && at(tokens, 3) == "="
            && tokens.len() == 5
        {
            let value: u32 = tokens[4]
                .text
                .parse()
                .map_err(|_| self.error(tokens, "sboTerm must be a nonnegative integer."))?;
            self.model.annotations.push(Annotation {
                target: first.into(),
                predicate: "sboTerm".into(),
                values: vec![value.to_string()],
            });
            return Ok(());
        }
        let mut i = 1;
        if at(tokens, i) == "in" {
            let compartment = at(tokens, i + 1).to_owned();
            self.ensure_compartment(&compartment)?;
            self.ensure_species(first, false)?;
            self.model
                .species
                .iter_mut()
                .find(|s| s.id == first)
                .unwrap()
                .compartment = Some(compartment);
            i += 2;
        }
        let kind = if at(tokens, i) == "'" {
            i += 1;
            Some(RuleKind::Rate)
        } else if at(tokens, i) == ":=" {
            Some(RuleKind::Assignment)
        } else {
            None
        };
        if ["=", ":="].contains(&at(tokens, i)) {
            let expr = self.expression(&tokens[i + 1..])?;
            if let Some(kind) = kind {
                self.ensure_parameter(first)?;
                self.set_variable(first);
                if let Some(s) = self.model.species.iter_mut().find(|s| s.id == first) {
                    s.is_boundary = true;
                }
                self.model.assignment_rules.retain(|r| r.variable != first);
                self.model.assignment_rules.push(Rule {
                    variable: first.into(),
                    expression: expr,
                    kind,
                });
            } else {
                self.set_initial(first, expr)?;
            }
            return Ok(());
        }
        if i == tokens.len() && i > 1 {
            return Ok(());
        }
        Err(self.error(tokens, format!("Unsupported or invalid Antimony statement '{}'. Only flat models are supported; no statement was discarded.", joined(tokens))))
    }
    fn declaration(&mut self, tokens: &[Token]) -> Result<(), Error> {
        let mut i = 0;
        let qualifier = match at(tokens, i) {
            "const" => {
                i += 1;
                Some(true)
            }
            "var" => {
                i += 1;
                Some(false)
            }
            _ => None,
        };
        let kind = match at(tokens, i) {
            "species" | "compartment" | "formula" => {
                let s = at(tokens, i);
                i += 1;
                s
            }
            _ => "",
        };
        for item in split(&tokens[i..], ",") {
            let boundary = at(item, 0) == "$";
            let index = usize::from(boundary);
            let id = at(item, index);
            if !identifier(id) {
                return Err(self.error(item, "Expected declared identifier."));
            }
            if let Some(q) = qualifier {
                self.qualifiers.insert(id.into(), q);
            }
            if kind == "species" || boundary {
                self.ensure_species(id, boundary || qualifier == Some(true))?;
            } else if kind == "compartment" {
                if !self.model.compartments.iter().any(|c| c.id == id) {
                    if self.model.symbols().contains(id) {
                        return Err(self.error(
                            item,
                            format!("'{id}' is already declared with another type."),
                        ));
                    }
                    self.model.compartments.push(Compartment {
                        id: id.into(),
                        name: String::new(),
                        compartment: None,
                        size: "1".into(),
                        constant: qualifier.unwrap_or(true),
                        extra: Extras::new(),
                    });
                }
            } else {
                self.ensure_parameter(id)?;
            }
            if let Some(q) = qualifier {
                if let Some(s) = self.model.species.iter_mut().find(|s| s.id == id) {
                    s.is_boundary = q || boundary;
                }
                if let Some(p) = self.model.parameters.iter_mut().find(|p| p.variable == id) {
                    p.constant = q;
                }
                if let Some(c) = self.model.compartments.iter_mut().find(|c| c.id == id) {
                    c.constant = q;
                }
            }
            let mut j = index + 1;
            if at(item, j) == "in" {
                let compartment = at(item, j + 1).to_owned();
                if !identifier(&compartment) {
                    return Err(self.error(item, "Expected compartment identifier."));
                }
                self.ensure_compartment(&compartment)?;
                if let Some(s) = self.model.species.iter_mut().find(|s| s.id == id) {
                    s.compartment = Some(compartment.clone());
                } else if let Some(c) = self.model.compartments.iter_mut().find(|c| c.id == id) {
                    c.compartment = Some(compartment);
                } else {
                    return Err(
                        self.error(item, "Only species/compartment containment is supported.")
                    );
                }
                j += 2;
            }
            if at(item, j) == "=" {
                let expr = self.expression(&item[j + 1..])?;
                self.set_initial(id, expr)?;
            } else if j != item.len() {
                return Err(self.error(item, "Unexpected declaration suffix."));
            }
        }
        Ok(())
    }
    fn event(&mut self, tokens: &[Token], start: usize) -> Result<(), Error> {
        let pieces = split(&tokens[start + 1..], ":");
        if pieces.len() != 2 {
            return Err(self.error(
                tokens,
                "Event requires 'at (trigger): target = expression;'.",
            ));
        }
        let clauses = split(pieces[0], ",");
        let trigger_clause = clauses[0];
        let after = trigger_clause.iter().position(|t| t.text == "after");
        let delay = after
            .map(|i| self.expression(&trigger_clause[..i]))
            .transpose()?;
        let trigger = self.expression(if let Some(i) = after {
            &trigger_clause[i + 1..]
        } else {
            trigger_clause
        })?;
        let id = if start == 2 {
            tokens[0].text.clone()
        } else {
            format!("E{}", self.model.events.len() + 1)
        };
        let mut event = Event {
            id,
            name: String::new(),
            trigger,
            delay,
            priority: None,
            from_trigger: true,
            persistent: true,
            t0: true,
            assignments: vec![],
        };
        for option in &clauses[1..] {
            if at(option, 1) != "=" {
                return Err(self.error(option, "Invalid event option."));
            }
            if at(option, 0) == "priority" {
                event.priority = Some(self.expression(&option[2..])?);
                continue;
            }
            if option.len() != 3 || !["true", "false"].contains(&at(option, 2)) {
                return Err(self.error(option, "Event flag must be true or false."));
            }
            let value = at(option, 2) == "true";
            match at(option, 0) {
                "fromTrigger" => event.from_trigger = value,
                "persistent" => event.persistent = value,
                "t0" => event.t0 = value,
                _ => return Err(self.error(option, "Unknown event option.")),
            }
        }
        for assignment in split(pieces[1], ",") {
            if at(assignment, 1) != "=" || !identifier(at(assignment, 0)) {
                return Err(self.error(assignment, "Invalid event assignment."));
            }
            let id = at(assignment, 0);
            self.ensure_parameter(id)?;
            self.set_variable(id);
            event.assignments.push(EventAssignment {
                variable: id.into(),
                expression: self.expression(&assignment[2..])?,
            });
        }
        self.model.events.push(event);
        Ok(())
    }
}
