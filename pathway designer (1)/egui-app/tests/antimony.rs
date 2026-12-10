use pathway_egui::{
    antimony,
    model::{Model, RuleKind, expression::Expr},
    simulation::CompiledModel,
};
use serde_json::json;

const FULL: &str = r#"
model metabolism()
  compartment cell = 2, nucleus in cell = 1;
  species A in cell, B in cell, $reservoir in nucleus;
  const formula k = 0.3;
  var formula pulse = 0;
  A = 4;
  B = A/2;
  reservoir = 10;
  J1 in cell: 2 A + $reservoir => B; k*A*cell;
  J2: B -> A; pulse*B - k*A;
  pulse := piecewise(k, time < 5, 2*k);
  E1: at 2 after (time >= 3), fromTrigger=false, persistent=false, t0=false, priority=2: A=reservoir, B=A;
  A is "Substrate \"A\"";
  A identity "https://identifiers.org/chebi/CHEBI:1", "urn:test:A";
  A.sboTerm = 247;
  model notes ```A multiline
note with a semicolon; and Unicode: alpha α```;
end
metabolism is "Metabolism";
"#;

#[test]
fn antimony_model_antimony_round_trip_preserves_scientific_content() {
    let m = antimony::read(FULL).unwrap();
    assert_eq!(m.species.len(), 3);
    assert_eq!(m.compartments[1].compartment.as_deref(), Some("cell"));
    assert!(m.species[2].is_boundary);
    assert_eq!(m.species[1].initial_value, 2.0);
    assert_eq!(m.assignment_rules[0].kind, RuleKind::Assignment);
    assert!(!m.reactions[0].is_reversible);
    assert!(m.reactions[1].is_reversible);
    assert!(!m.events[0].from_trigger);
    let text = antimony::write(&m).unwrap();
    let again = antimony::read(&text).unwrap();
    assert_eq!(again.annotations, m.annotations);
    assert_eq!(again.events, m.events);
    assert_eq!(again.assignment_rules, m.assignment_rules);
    assert_eq!(antimony::write(&again).unwrap(), text);
}

#[test]
fn rust_model_export_import_has_equivalent_rates_initial_values_and_stoichiometry() {
    let m = Model::from_value(json!({
        "species":[{"id":"A","initialValue":4},{"id":"B","initialValue":0},{"id":"Alias","aliasOf":"A","initialValue":4}],
        "reactions":[{"id":"R1","reactants":[{"id":"Alias","stoichiometry":2}],"products":[{"id":"B"}],"kineticLaw":"k*A","modifiers":[{"id":"B","kind":"inhibition","K":2,"n":2}]}],
        "parameters":[{"variable":"k","expression":"0.4"}]
    })).unwrap();
    let imported = antimony::read(&antimony::write(&m).unwrap()).unwrap();
    let a = CompiledModel::new(&m, 0.0, None).unwrap();
    let b = CompiledModel::new(&imported, 0.0, None).unwrap();
    assert_eq!(a.info()["matrix"], b.info()["matrix"]);
    assert_eq!(a.info()["initial"], b.info()["initial"]);
    for (x, y) in a
        .derivative(0.0, &[4.0, 1.0, 0.4])
        .unwrap()
        .iter()
        .zip(b.derivative(0.0, &[4.0, 1.0, 0.4]).unwrap())
    {
        assert!((x - y).abs() < 1e-14);
    }
}

#[test]
fn declarations_forward_references_comments_sources_sinks_and_implicit_species() {
    let m = antimony::read(
        "k=1e-3; const A;\n A=2; /* comment */ J: A => B; k*A;\n => A; 0.5;\n B => ; k*B;\n",
    )
    .unwrap();
    assert!(m.species[0].is_boundary);
    assert_eq!(m.reactions.len(), 3);
    assert_eq!(m.parameters.len(), 1);
    assert_eq!(m.species[0].initial_value, 2.0);
}

#[test]
fn parser_rejects_bad_or_unsupported_input_instead_of_silently_dropping_it() {
    for source in [
        "model x()\nspecies A;\n",
        "species A; species B; A -> B; missing*A;",
        "model a()\nend\nmodel b()\nend",
        "function f(x)\nx*x\nend",
        "import \"elsewhere.ant\";",
        "unit minute=60 seconds;",
        "A => B;",
        "species A; A=1e999;",
        "A= B; B=A;",
        "compartment a in b, b in a;",
        "species A; A nonsense \"x\";",
        "species A; E: at(time>2): A=1,A=2;",
    ] {
        let error = antimony::read(source).expect_err(source);
        assert!(error.line > 0 && error.column > 0);
    }
    let e = antimony::read("species A;\nthis is not antimony;").unwrap_err();
    assert_eq!(e.line, 2);
}

#[test]
fn expressions_preserve_precedence_and_reject_malformed_math() {
    let e = Expr::parse("-2^2 + 3*2^3^2").unwrap();
    assert_eq!(e.evaluate(&mut |_| unreachable!()).unwrap(), 1532.0);
    let lazy = Expr::parse("piecewise(2, 1>0, 1/0)").unwrap();
    assert_eq!(lazy.evaluate(&mut |_| unreachable!()).unwrap(), 2.0);
    assert_eq!(
        Expr::parse("!0*2")
            .unwrap()
            .evaluate(&mut |_| unreachable!())
            .unwrap(),
        2.0
    );
    for e in ["1 2", "sin()", "unknown(1)", "1+", "max()", "(1+2"] {
        assert!(Expr::parse(e).is_err(), "{e}");
    }
}

#[test]
fn reaction_compartments_infer_species_membership_but_do_not_override_explicit_membership() {
    let m = antimony::read("species A in other; A=1;B=0; J in cell:A=>B;0.1*A;cell=2;").unwrap();
    assert_eq!(m.species[0].compartment.as_deref(), Some("other"));
    assert_eq!(m.species[1].compartment.as_deref(), Some("cell"));
    assert_eq!(m.compartments.len(), 2);
}

#[test]
fn metadata_escaping_uses_antimony_not_json_string_rules() {
    let m=antimony::read("model m()\nspecies A;A=1; A is \"Line\\\\slash \\\"quoted\\\"\";model notes ```First\nsecond; α```;\nend\nm is \"Model name\";").unwrap();
    assert_eq!(m.species[0].name, "Line\\slash \"quoted\"");
    assert_eq!(m.annotations[0].values[0], "First\nsecond; α");
    let text = antimony::write(&m).unwrap();
    let again = antimony::read(&text).unwrap();
    assert_eq!(again.model_name, m.model_name);
    assert_eq!(again.species[0].name, m.species[0].name);
    assert_eq!(again.annotations, m.annotations);
}

#[test]
fn species_annotations_persist_as_notes_without_changing_simulation_and_follow_renames() {
    let mut model =
        antimony::read("species A,B;A=2;B=0;k=0.1;J:A=>B;k*A;A identity \"urn:test:A\";").unwrap();
    let key = model.scientific_key();
    let note = "Substrate \"A\"; experimental notes.\nSecond line: <plain text>.";
    model.set_species_annotation("A", note).unwrap();
    assert_eq!(model.scientific_key(), key);
    let saved = Model::from_value(model.to_value()).unwrap();
    assert_eq!(saved.species_annotation("A"), note);
    assert_eq!(
        antimony::read(&antimony::write(&saved).unwrap())
            .unwrap()
            .species_annotation("A"),
        note
    );
    model.rename("A", "Substrate").unwrap();
    assert_eq!(model.species_annotation("Substrate"), note);
    assert!(
        model
            .annotations
            .iter()
            .any(|a| a.target == "Substrate" && a.predicate == "identity")
    );
    let before = model.clone();
    assert!(
        model
            .set_species_annotation("Missing", "Do not add this")
            .is_err()
    );
    assert_eq!(model, before);
}

#[test]
fn aliases_share_species_annotations_and_edits_merge_or_clear_only_matching_notes() {
    let mut model = Model::from_value(json!({
        "species":[{"id":"A"},{"id":"Alias","aliasOf":"A"},{"id":"B"}],"reactions":[],
        "annotations":[{"target":"A","predicate":"notes","values":["First","Second"]},
            {"target":"A","predicate":"notes","values":["Third"]},
            {"target":"A","predicate":"identity","values":["urn:test:A"]},
            {"target":"B","predicate":"notes","values":["Other species"]}]
    }))
    .unwrap();
    assert_eq!(model.species_annotation("Alias"), "First\nSecond\nThird");
    model
        .set_species_annotation("Alias", "Shared annotation")
        .unwrap();
    assert_eq!(model.species_annotation("A"), "Shared annotation");
    assert_eq!(
        model
            .annotations
            .iter()
            .filter(|a| a.target == "A" && a.predicate == "notes")
            .count(),
        1
    );
    assert_eq!(
        antimony::read(&antimony::write(&model).unwrap())
            .unwrap()
            .species_annotation("A"),
        "Shared annotation"
    );
    model.set_species_annotation("A", " \n ").unwrap();
    assert_eq!(model.species_annotation("Alias"), "");
    assert!(
        model
            .annotations
            .iter()
            .any(|a| a.target == "A" && a.predicate == "identity")
    );
    assert_eq!(model.species_annotation("B"), "Other species");
}

#[test]
fn rules_compartments_and_scheduled_events_are_rust_model_operations() {
    let m = antimony::read("compartment cell=2; species A in cell,B in cell; A=4; B=0; k=0.1; q:=2*k; k'=0.01; J: A=>B; q*A*cell; E: at time>=2: A=B,B=A;").unwrap();
    let mut c = CompiledModel::new(&m, 0.0, None).unwrap();
    // species A,B, parameters k,q, compartment cell
    let mut state = vec![4.0, 0.0, 0.1, 0.2, 2.0];
    let dy = c.derivative(0.0, &state).unwrap();
    assert!((dy[0] + 0.8).abs() < 1e-14);
    assert_eq!(dy[2], 0.01);
    assert_eq!(c.next_breakpoint(0.0, 10.0), 2.0);
    c.apply_events(2.0, &mut state).unwrap();
    assert_eq!(&state[..2], &[0.0, 4.0]);
    assert_eq!(c.next_breakpoint(2.0, 10.0), 10.0);
}

#[test]
fn delayed_events_capture_at_trigger_or_execution_and_respect_priority() {
    let m = antimony::read("species A,B; A=2; B=0; k=1; k'=1; E1: at 1 after(time>=2), fromTrigger=true,priority=2: A=k; E2: at 1 after(time>=2),fromTrigger=false,priority=1: B=k;").unwrap();
    let mut c = CompiledModel::new(&m, 0.0, None).unwrap();
    let mut state = vec![2.0, 0.0, 3.0];
    c.apply_events(2.0, &mut state).unwrap();
    assert_eq!(c.next_breakpoint(2.0, 10.0), 3.0);
    state[2] = 4.0;
    c.apply_events(3.0, &mut state).unwrap();
    assert_eq!(&state[..2], &[3.0, 4.0]);
}

#[test]
fn unsupported_event_simulation_is_explicit_but_does_not_prevent_round_trip() {
    let m = antimony::read("species A; A=1; E: at (A>2): A=0;").unwrap();
    assert!(
        CompiledModel::new(&m, 0.0, None)
            .err()
            .unwrap()
            .contains("root-finding")
    );
    assert!(antimony::read(&antimony::write(&m).unwrap()).is_ok());
    let m = antimony::read("var compartment cell=1;species A in cell;A=2;E:at time>=1:cell=2;")
        .unwrap();
    assert!(
        CompiledModel::new(&m, 0.0, None)
            .err()
            .unwrap()
            .contains("volume-jump")
    );
    assert!(antimony::read(&antimony::write(&m).unwrap()).is_ok());
}

#[test]
fn simultaneous_events_capture_before_execution_and_reevaluate_priorities() {
    let m=antimony::read("species A,B;A=0;B=0;p=1;E1:at time>=2,priority=3:p=10;E2:at time>=2,priority=p:A=2;E3:at time>=2,priority=2:A=3;E4:at 1 after(time>=2):B=p;").unwrap();
    let mut c = CompiledModel::new(&m, 0.0, None).unwrap();
    let mut state = vec![0.0, 0.0, 1.0];
    c.apply_events(2.0, &mut state).unwrap();
    assert_eq!(state, vec![3.0, 0.0, 10.0]);
    c.apply_events(3.0, &mut state).unwrap();
    assert_eq!(state[1], 1.0);
}

#[test]
fn import_is_bounded_and_invalid_model_exports_fail() {
    assert!(antimony::read(&" ".repeat(1_048_577)).is_err());
    let mut m = antimony::read("species A; A=1;").unwrap();
    m.species[0].id = "not valid".into();
    assert!(antimony::write(&m).is_err());
}

#[test]
fn rust_edits_and_renames_update_every_domain_reference_without_source_text() {
    let mut m=antimony::read("compartment cell=2; species A in cell,B in cell; A=3;B=A; k=0.1; q:=k*A; J:A=>B;q; E:at time>=2:A=B; A identity \"urn:a\";").unwrap();
    m.rename("A", "Substrate").unwrap();
    m.parameters
        .iter_mut()
        .find(|p| p.variable == "k")
        .unwrap()
        .expression = "0.5".into();
    m.refresh_initial_values().unwrap();
    let imported = antimony::read(&antimony::write(&m).unwrap()).unwrap();
    assert_eq!(imported.species[1].initial_value, 3.0);
    assert!(
        imported.assignment_rules[0]
            .expression
            .contains("Substrate")
    );
    assert_eq!(imported.events[0].assignments[0].variable, "Substrate");
    assert_eq!(imported.annotations[0].target, "Substrate");
    assert!(m.rename("Substrate", "B").is_err());
    let before = m.clone();
    assert!(m.rename("Substrate", "time").is_err());
    assert_eq!(m, before);
}

#[test]
fn simulation_fingerprint_ignores_presentation_but_tracks_rules_events_and_volumes() {
    let mut m =
        antimony::read("compartment cell=2; species A in cell;A=1;E:at time>=2:A=2;").unwrap();
    let key = m.scientific_key();
    m.species[0].name = "New label".into();
    m.species[0].extra.insert("x".into(), 123.into());
    assert_eq!(key, m.scientific_key());
    m.events[0].assignments[0].expression = "3".into();
    assert_ne!(key, m.scientific_key());
    m.events[0].assignments[0].expression = "2".into();
    let key = m.scientific_key();
    m.compartments[0].size = "3".into();
    assert_ne!(key, m.scientific_key());
}

#[test]
fn simulation_rejects_mutable_event_thresholds_and_constant_targets() {
    let m = antimony::read("species A;A=1;t=2;t'=1;E:at time>=t:A=0;").unwrap();
    assert!(CompiledModel::new(&m, 0.0, None).is_err());
    let mut m = antimony::read("species A;A=1;A'=0.1;").unwrap();
    assert_eq!(
        CompiledModel::new(&m, 0.0, None).unwrap().info()["fixed"][0],
        false
    );
    m.species[0].is_constant = true;
    assert!(m.validate().is_err());
}
