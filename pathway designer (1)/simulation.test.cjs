const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const { compile, solve, sample, expression, initializeSolver } = require("./simulation-core.js");

test.before(async () => initializeSolver(readFileSync(path.join(__dirname, "diffsol.wasm"))));

function graph(type = "first-order", initial = [2, 0]) {
  const constants = { k: 0.3, kf: 0.4, kr: 0.2, Vmax: 2, Km: 0.5, K: 1, n: 2 };
  return {
    species: initial.map((value, i) => ({ id: ["A", "B", "C"][i], initialValue: value })),
    parameters: Object.entries(constants).map(([variable, value]) => ({ variable, expression: String(value) })),
    assignmentRules: [],
    reactions: [{
      id: "R1", reactants: [{ id: "A", stoichiometry: 1 }], products: [{ id: "B", stoichiometry: 1 }],
      kinetics: { type, substrate: "A", parameters: Object.fromEntries(Object.keys(constants).map((key) => [key, key])) },
      kineticLaw: "stale text must not override the graph kinetics", modifiers: [],
    }],
  };
}
function close(actual, expected, tolerance = 1e-7) {
  assert.ok(Math.abs(actual - expected) <= tolerance, `${actual} differs from ${expected}`);
}

test("graph compilation generates stoichiometry and conserves transferred material", () => {
  const model = graph("mass-action", [3, 0, 1]);
  model.reactions[0].reactants = [{ id: "A", stoichiometry: 2 }, { id: "C", stoichiometry: 1 }];
  model.reactions[0].products = [{ id: "B", stoichiometry: 3 }, { id: "C", stoichiometry: 1 }];
  const system = compile(model);
  assert.deepEqual(system.matrix, [[-2], [3], [0]]);
  system.derivative(0, [3, 0, 1]).forEach((value, i) => close(value, [-5.4, 8.1, 0][i]));
  assert.match(system.equations[0], /- 2\*v_R1/);
  assert.match(system.reactions[0].text, /k\*A\^2\*C/);
  const trajectory = solve(model, { start: 0, end: 10 });
  trajectory.values.forEach(([a, b, c]) => { close(3 * a + 2 * b, 9, 1e-8); close(c, 1); });
});

test("Diffsol BDF first-order decay matches the analytic solution and sampled playback is bounded", () => {
  const trajectory = solve(graph(), { start: 5, end: 15, rtol: 1e-10 });
  close(trajectory.values.at(-1)[0], 2 * Math.exp(-3), 1e-8);
  close(trajectory.values.at(-1)[1], 2 * (1 - Math.exp(-3)), 1e-8);
  trajectory.values.forEach(([a, b]) => { assert.ok(a >= 0 && b >= 0); close(a + b, 2, 1e-10); });
  close(sample(trajectory, 10).values[0], 2 * Math.exp(-1.5), 1e-5);
  assert.equal(sample(trajectory, -10).time, 5);
  assert.equal(sample(trajectory, 100).time, 15);
  assert.equal(trajectory.times.at(-1), 15);
  assert.ok(trajectory.times.length > 500);
  assert.equal(trajectory.solver, "Diffsol BDF (Rust/WASM)");
});

test("boundary reservoirs and constant species remain exactly fixed while other species evolve", () => {
  const model = graph();
  model.species.push({ id: "C", initialValue: 7, isConstant: true });
  const system = compile(model, ["A"]);
  assert.deepEqual(system.fixed, [true, false, true]);
  assert.deepEqual(system.matrix, [[-1], [1], [0]]);
  assert.equal(system.derivative(0, [2, 0, 7])[0], 0);
  const trajectory = solve(model, { start: 0, end: 5, boundaries: ["A"] });
  trajectory.values.forEach(([a, b, c]) => { assert.equal(a, 2); assert.equal(c, 7); assert.ok(b >= 0); });
  close(trajectory.values.at(-1)[1], 3);
  assert.deepEqual(trajectory.boundaries, ["A", "C"]);
  assert.throws(() => compile(model, ["missing"]), /Unknown boundary/);
});

test("all six kinetics have correct numerical rates including negative reversible flux", () => {
  const expected = { constant: 0.3, "first-order": 0.6, "mass-action": 0.6, "reversible-mass-action": -1.2, "michaelis-menten": 1.6, hill: 1.6 };
  for (const [type, rate] of Object.entries(expected)) {
    const system = compile(graph(type, [2, 10]));
    close(system.rates([2, 10], 0)[0], rate);
  }
  const model = graph("reversible-mass-action", [0, 2]);
  const trajectory = solve(model, { end: 10 });
  const expectedA = 2 / 3 * (1 - Math.exp(-6));
  close(trajectory.values.at(-1)[0], expectedA, 2e-6);
  assert.ok(trajectory.fluxes[0][0] < 0);
  assert.ok(trajectory.distances[1][0] < 0);
  assert.ok(trajectory.values.every(([a, b]) => a >= 0 && b >= 0));
});

test("activation and inhibition apply explicit Hill factors without changing stoichiometry", () => {
  const model = graph("first-order", [2, 0, 2]);
  model.reactions[0].modifiers = [{ id: "C", kind: "activation", K: 2, n: 2 }];
  close(compile(model).rates([2, 0, 2], 0)[0], 0.3);
  assert.match(compile(model).reactions[0].text, /C\^2\/\(2\^2\+C\^2\)/);
  model.reactions[0].modifiers[0].kind = "inhibition";
  close(compile(model).rates([2, 0, 2], 0)[0], 0.3);
  close(compile(model).rates([2, 0, 0], 0)[0], 0.6);
  model.reactions[0].modifiers.push({ id: "C", kind: "activation", K: 2, n: 2 });
  close(compile(model).rates([2, 0, 2], 0)[0], 0.15);
  assert.deepEqual(compile(model).matrix[2], [0]);
  model.reactions[0].modifiers = [{ id: "C" }];
  assert.match(compile(model).warnings[0], /visual only/);
});

test("sources, sinks, aliases and stoichiometric duplicates map into one primary-species ODE", () => {
  const model = graph("constant");
  model.reactions[0].reactants = [];
  const trajectory = solve(model, { end: 2 });
  close(trajectory.values.at(-1)[1], 0.6);
  assert.deepEqual(compile(model).matrix, [[0], [1]]);
  model.reactions[0].products = [];
  model.reactions[0].reactants = [{ id: "A" }];
  model.reactions[0].kinetics.type = "first-order";
  close(solve(model, { end: 2 }).values.at(-1)[0], 2 * Math.exp(-0.6), 2e-6);
  model.species.push({ id: "A_alias", aliasOf: "A", initialValue: 100 });
  model.reactions[0].reactants = [{ id: "A_alias" }, { id: "A" }];
  model.reactions[0].kinetics.type = "mass-action";
  const system = compile(model);
  assert.equal(system.species.length, 2);
  assert.deepEqual(system.matrix, [[-2], [0]]);
  close(system.rates([2, 0], 0)[0], 1.2);
});

test("custom arithmetic expressions support precedence, parameters and time without executing code", () => {
  const model = graph("custom");
  model.reactions[0].kineticLaw = "k*A + 2e-3*time + exp(-time)*pow(A,2)";
  close(compile(model).rates([2, 0], 0)[0], 4.6);
  close(expression("-2^2 + 2^-2", new Set())({}), -3.75);
  close(expression("max(1, 2, 3) + sqrt(4)", new Set())({}), 5);
  for (const text of ["alert(1)", "globalThis.process", "constructor(1)", "A;throw 1", "unknown*A", "exp(1,2)", ""]) {
    model.reactions[0].kineticLaw = text;
    assert.throws(() => compile(model), /Unsupported|Unexpected|Unknown|Wrong number/);
  }
});

test("validation rejects unresolved constants, invalid graphs, singular rates and negative concentrations", () => {
  for (const [mutate, pattern] of [
    [(m) => { m.parameters.find((p) => p.variable === "k").expression = "oops"; }, /finite/],
    [(m) => { m.species[0].initialValue = -1; }, /nonnegative/],
    [(m) => { m.reactions[0].reactants[0].stoichiometry = 0; }, /positive/],
    [(m) => { m.reactions[0].reactants[0].id = "missing"; }, /Missing primary/],
    [(m) => { m.reactions.push({ ...m.reactions[0] }); }, /Reaction IDs/],
    [(m) => { m.assignmentRules = [{ variable: "x", expression: "2" }]; }, /Assignment rules/],
    [(m) => { m.reactions[0].kinetics.type = "hill"; m.parameters.find((p) => p.variable === "K").expression = "0"; }, /positive/],
    [(m) => { m.reactions[0].kinetics.type = "custom"; m.reactions[0].kineticLaw = "1/(A-A)"; }, /non-finite/],
  ]) {
    const model = graph();
    mutate(model);
    assert.throws(() => compile(model), pattern);
  }
  assert.throws(() => solve(graph(), { start: 5, end: 4 }), /End time/);
  assert.throws(() => solve(graph(), { maxSteps: 1 }), /step limit/);
  const depleted = graph("constant", [0, 0]);
  assert.throws(() => solve(depleted, { end: 1 }), /negative concentration|cannot advance/);
});

test("adaptive integration handles very different concentration scales and never clamps substantial depletion silently", () => {
  const model = graph("first-order", [1e-12, 0]);
  const trajectory = solve(model, { end: 10, rtol: 1e-10 });
  close(trajectory.values.at(-1)[0], 1e-12 * Math.exp(-3), 1e-20);
  assert.ok(trajectory.values.every((row) => row.every((value) => value >= 0)));
  const zero = solve(graph("first-order", [0, 0]), { end: 1 });
  assert.equal(zero.maxFlux, 0);
  assert.deepEqual(zero.ranges, [{ min: 0, max: 0 }, { min: 0, max: 0 }]);
});

test("network changes regenerate matrices and preset equations rather than retaining stale rate text", () => {
  const model = graph("mass-action");
  const first = compile(model);
  model.reactions[0].reactants[0].stoichiometry = 2;
  model.parameters.find((parameter) => parameter.variable === "k").expression = "0.8";
  const second = compile(model);
  assert.deepEqual(first.matrix, [[-1], [1]]);
  assert.deepEqual(second.matrix, [[-2], [1]]);
  assert.equal(second.reactions[0].text, "k*A^2");
  close(second.rates([2, 0], 0)[0], 3.2);
});

test("Diffsol BDF integrates the stiff Robertson reaction network", () => {
  const model = {
    species: [{ id: "A", initialValue: 1 }, { id: "B", initialValue: 0 }, { id: "C", initialValue: 0 }],
    parameters: [], reactions: [
      { id: "slow", reactants: [{ id: "A" }], products: [{ id: "B" }], kineticLaw: "0.04*A" },
      { id: "reverse", reactants: [{ id: "B" }, { id: "C" }], products: [{ id: "A" }, { id: "C" }], kineticLaw: "1e4*B*C" },
      { id: "fast", reactants: [{ id: "B", stoichiometry: 2 }], products: [{ id: "B" }, { id: "C" }], kineticLaw: "3e7*B^2" },
    ],
  };
  const trajectory = solve(model, { end: 10000 });
  const [a, b, c] = trajectory.values.at(-1);
  close(a, 0.107300428, 1e-5);
  close(b, 4.800167e-7, 1e-10);
  close(c, 0.892699092, 1e-5);
  assert.ok(trajectory.steps < 10000);
  trajectory.values.forEach((row) => {
    assert.ok(row.every((value) => value >= 0));
    close(row.reduce((total, value) => total + value, 0), 1, 1e-8);
  });
});

test("Diffsol callbacks preserve time-dependent custom rates and propagate model errors", () => {
  const model = graph("custom");
  model.reactions[0].reactants = [];
  model.reactions[0].kineticLaw = "time";
  close(solve(model, { end: 3 }).values.at(-1)[1], 4.5, 1e-5);
  model.reactions[0].kineticLaw = "1/(1-time)";
  assert.throws(() => solve(model, { end: 2 }), /non-finite|Diffsol|Concentrations/);
  assert.ok(solve(graph(), { end: 1 }).values.at(-1)[0] > 0);
  for (const options of [{ rtol: 0 }, { maxSteps: 0 }, { maxSteps: 1.5 }]) {
    assert.throws(() => solve(graph(), options), /tolerance|step limit/);
  }
});

test("missing or invalid Diffsol WASM fails without falling back to JavaScript integration", async () => {
  await assert.rejects(initializeSolver(new Uint8Array([0, 1, 2, 3])), WebAssembly.CompileError);
  assert.throws(() => solve(graph()), /Diffsol WASM is not initialized/);
  await initializeSolver(readFileSync(path.join(__dirname, "diffsol.wasm")));
  assert.equal(solve(graph(), { end: 1 }).solver, "Diffsol BDF (Rust/WASM)");
});
