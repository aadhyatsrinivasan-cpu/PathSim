const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

function editor() {
  const elements = new Map();
  function element() {
    return {
      listeners: {},
      attributes: {},
      addEventListener(name, callback) { this.listeners[name] = callback; },
      setAttribute(name, value) { this.attributes[name] = value; },
      removeAttribute(name) { delete this.attributes[name]; },
      setPointerCapture() {},
      hasPointerCapture() { return false; },
      getScreenCTM() { return { inverse() { return {}; } }; },
      contains() { return false; },
    };
  }
  const document = {
    ...element(),
    querySelector(selector) {
      if (!elements.has(selector)) elements.set(selector, element());
      return elements.get(selector);
    },
    querySelectorAll() { return []; },
  };
  const context = vm.createContext({
    document,
    DOMPoint: class {
      constructor(x, y) { this.x = x; this.y = y; }
      matrixTransform() { return this; }
    },
  });
  const source = readFileSync(path.join(__dirname, "app.js"), "utf8");
  const bootstrap = source.lastIndexOf("\nstart().catch");
  assert.ok(bootstrap > 0);
  vm.runInContext(source.slice(0, bootstrap), context);
  vm.runInContext(`
    wasm = { clamp: (x, min, max) => Math.min(max, Math.max(min, x)), next_id: (x) => x + 1 };
    render = () => {};
    updateUndoButtons = () => {};
  `, context);
  return {
    run: (code) => vm.runInContext(code, context),
    event: (name, event) => document.querySelector("#canvas").listeners[name](event),
  };
}

const fixture = `
  model = emptyModel();
  model.species = [
    { id: "A", x: 100, y: 120, w: 100, h: 42, isLocked: false },
    { id: "B", x: 600, y: 300, w: 100, h: 42, isLocked: false },
    { id: "C", x: 100, y: 400, w: 100, h: 42, isLocked: false },
  ];
  model.reactions = [{
    id: "R1", jx: 350, jy: 220, isBezier: true, isLinear: false, isJunctionSmooth: false,
    reactants: [{ id: "A" }, { id: "C" }], products: [{ id: "B" }], modifiers: [],
  }];
`;

function pointer(x, y, extra = {}) {
  return { button: 0, pointerId: 1, clientX: x, clientY: y, stopPropagation() {}, ...extra };
}

test("product handles follow desktop JSON order and arrow endpoints are clipped", () => {
  const app = editor();
  app.run(fixture);
  const result = app.run(`(() => {
    const r = model.reactions[0], p = r.products[0];
    Object.assign(p, { ctrl1x: 370, ctrl1y: 110, ctrl2x: 560, ctrl2y: 330, ctrlSet: true });
    const d = participantPath(r, p, true);
    return { d, x: r.jx, y: r.jy };
  })()`);
  const values = result.d.match(/-?\d+(?:\.\d+)?(?:e[+-]?\d+)?/gi).map(Number);
  const [, , firstX, firstY, , , endX, endY] = values;
  assert.ok(Math.abs((firstY - result.y) / (firstX - result.x) - (-110 / 20)) < 1e-8);
  const cornerX = Math.max(0, Math.abs(endX - 600) - 42);
  const cornerY = Math.max(0, Math.abs(endY - 300) - 13);
  assert.ok(Math.abs(Math.hypot(cornerX, cornerY) - 8) < 1e-5);
});

test("smooth junction materializes opposite collinear inner handles in both roles", () => {
  const app = editor();
  app.run(fixture);
  assert.equal(app.run(`(() => {
    const r = model.reactions[0];
    applySmoothControls(r);
    const product = r.products[0];
    const px = product.ctrl1x - r.jx, py = product.ctrl1y - r.jy;
    return r.reactants.every((p) => {
      const rx = p.ctrl2x - r.jx, ry = p.ctrl2y - r.jy;
      return Math.abs(rx * py - ry * px) < 1e-8 && rx * px + ry * py < 0;
    });
  })()`), true);
});

test("make nice recenters looped reactions and separates cross-role arcs", () => {
  const app = editor();
  app.run(fixture);
  for (const smooth of [false, true]) {
    app.run(`model.reactions[0].reactants = [{ id: "A" }]; model.reactions[0].products = [{ id: "A" }, { id: "B" }];`);
    const result = app.run(`(() => {
      const r = model.reactions[0];
      r.isJunctionSmooth = ${smooth};
      r.jx = 0; r.jy = 0;
      niceReactionControls(r);
      return {
        x: r.jx, y: r.jy,
        fan: Math.hypot(r.reactants[0].ctrl1x - r.products[0].ctrl2x, r.reactants[0].ctrl1y - r.products[0].ctrl2y),
        reactant: participantPath(r, r.reactants[0], false),
        product: participantPath(r, r.products[0], true),
      };
    })()`);
    assert.equal(result.x, 350);
    assert.equal(result.y, 210);
    assert.ok(result.fan > 59);
    assert.ok(result.reactant);
    assert.ok(result.product);
  }
  app.run(`model.reactions[0].products = [{ id: "A" }]; niceReactionControls(model.reactions[0]);`);
  assert.ok(app.run(`model.reactions[0].jx > speciesById("A").x + speciesById("A").w / 2`));
});

test("click preserves multi-selection, group drag translates curves, and one undo restores it", () => {
  const app = editor();
  app.run(fixture);
  app.run(`makeReactionControls(model.reactions[0]); handleAction("select-all");`);
  const before = app.run("JSON.stringify(model)");
  app.run(`startSpeciesInteraction(${eventExpression(100, 120)}, speciesById("A"));`);
  assert.equal(app.run("selection.species.size"), 3);
  assert.equal(app.run("history.length"), 0);
  app.event("pointermove", pointer(140, 150));
  assert.equal(app.run("speciesById('A').x"), 140);
  assert.equal(app.run("speciesById('B').x"), 640);
  assert.equal(app.run("model.reactions[0].jx"), 390);
  assert.equal(app.run("model.reactions[0].products[0].ctrl1x"), JSON.parse(before).reactions[0].products[0].ctrl1x + 40);
  app.event("pointermove", pointer(150, 160));
  app.event("pointerup", pointer(150, 160));
  assert.equal(app.run("history.length"), 1);
  app.run("undo()");
  assert.equal(app.run("JSON.stringify(model)"), before);
  app.run(`startSpeciesInteraction(${eventExpression(100, 120)}, speciesById("A"));`);
  app.event("pointerup", pointer(100, 120));
  assert.equal(app.run("history.length"), 0);
});

function eventExpression(x, y, extra = "") {
  return `{ button: 0, pointerId: 1, clientX: ${x}, clientY: ${y}, stopPropagation() {}, ${extra} }`;
}

test("modifier-click toggles items and box selection includes reactions additively", () => {
  const app = editor();
  app.run(fixture);
  app.run(`startItemInteraction(${eventExpression(100, 120)}, "species", "A"); drag = undefined;`);
  app.run(`startItemInteraction(${eventExpression(600, 300, "ctrlKey: true")}, "species", "B");`);
  assert.equal(app.run("selection.species.size"), 2);
  app.run(`startItemInteraction(${eventExpression(100, 120, "metaKey: true")}, "species", "A");`);
  assert.equal(app.run("selection.species.has('A')"), false);
  app.run(`startRubberBand(${eventExpression(300, 180, "shiftKey: true")}); drag.current = { x: 400, y: 260 }; finishRubberBand();`);
  assert.equal(app.run("selection.species.has('B') && selection.reactions.has('R1')"), true);
});

test("dragging only a locked species does not move it or create an undo entry", () => {
  const app = editor();
  app.run(fixture);
  app.run(`speciesById("A").isLocked = true; startSpeciesInteraction(${eventExpression(100, 120)}, speciesById("A"));`);
  app.event("pointermove", pointer(160, 180));
  app.event("pointerup", pointer(160, 180));
  assert.equal(app.run(`speciesById("A").x === 100 && speciesById("A").y === 120`), true);
  assert.equal(app.run("history.length"), 0);
});

test("dragging a smooth inner handle rotates all inner handles without breaking tangency", () => {
  const app = editor();
  app.run(fixture);
  app.run(`
    const r = model.reactions[0];
    r.isJunctionSmooth = true;
    applySmoothControls(r);
    startControlDrag(${eventExpression(400, 220)}, r, r.products[0], true, "first");
  `);
  app.event("pointermove", pointer(430, 270));
  assert.equal(app.run(`(() => {
    const r = model.reactions[0], p = r.products[0];
    return r.reactants.every((a) => Math.abs((a.ctrl2x-r.jx)*(p.ctrl1y-r.jy)-(a.ctrl2y-r.jy)*(p.ctrl1x-r.jx)) < 1e-8);
  })()`), true);
});

test("layout separates coincident species, keeps locks fixed, and tracks alias offsets", () => {
  const app = editor();
  app.run(fixture);
  app.run(`
    model.species.forEach((s) => { s.x = 300; s.y = 250; });
    model.species[0].isLocked = true;
    model.species.push({ ...model.species[1], id: "B_alias1", aliasOf: "B", x: 350, y: 310 });
    model.reactions[0].jx = 300; model.reactions[0].jy = 250;
    model.reactions[0].reactants = [{ id: "A" }, { id: "B" }];
    model.reactions[0].products = [{ id: "A" }, { id: "C" }];
    forceLayout(800);
  `);
  assert.equal(app.run("speciesById('A').x === 300 && speciesById('A').y === 250"), true);
  assert.equal(app.run("Math.round(speciesById('B_alias1').x - speciesById('B').x)"), 50);
  assert.equal(app.run("Math.round(speciesById('B_alias1').y - speciesById('B').y)"), 60);
  assert.equal(app.run(`model.species.filter(s => !s.aliasOf).every((a, i, all) =>
    all.slice(i+1).every(b => Math.abs(a.x-b.x) >= (a.w+b.w)/2 || Math.abs(a.y-b.y) >= (a.h+b.h)/2))`), true);
  assert.equal(app.run(`JSON.stringify(model).includes("null")`), false);
});

test("random generator guarantees connectivity, unique participants and matching kinetics", () => {
  const app = editor();
  for (const [species, reactions] of [[2, 1], [10, 12], [20, 19], [20, 40]]) {
    app.run(`generateRandomNetwork(${species}, ${reactions})`);
    const result = JSON.parse(app.run("JSON.stringify(model)"));
    assert.equal(result.species.length, species);
    assert.equal(result.reactions.length, reactions);
    assert.equal(result.parameters.length, reactions);
    const reached = new Set(["S1"]);
    for (let pass = 0; pass < species; pass += 1) {
      for (const reaction of result.reactions) {
        const ids = [...reaction.reactants, ...reaction.products].map((p) => p.id);
        if (ids.some((id) => reached.has(id))) ids.forEach((id) => reached.add(id));
        assert.equal(new Set(reaction.reactants.map((p) => p.id)).size, reaction.reactants.length);
        assert.equal(new Set(reaction.products.map((p) => p.id)).size, reaction.products.length);
        assert.equal(reaction.kineticLaw, `k${reaction.id.slice(1)}*${reaction.reactants.map((p) => p.id).join("*")}`);
      }
    }
    assert.equal(reached.size, species);
    assert.equal(app.run("model.species.every(s => [s.x, s.y].every(Number.isFinite))"), true);
    assert.equal(app.run("Math.max(...model.species.map(s => (s.x + s.w / 2) * camera.zoom + camera.x)) <= 1000"), true);
    assert.equal(app.run("Math.min(...model.species.map(s => (s.y - s.h / 2) * camera.zoom + camera.y)) >= 0"), true);
  }
});

test("unlocked layout does not drift when repeated and straightening is undoable", () => {
  const app = editor();
  app.run(fixture);
  const before = app.run("centroid([...model.species, ...model.reactions.map(r => ({x:r.jx, y:r.jy}))])");
  app.run("forceLayout(800); forceLayout(800)");
  const after = app.run("centroid([...model.species, ...model.reactions.map(r => ({x:r.jx, y:r.jy}))])");
  assert.ok(Math.abs(before.x - after.x) < 1e-8);
  assert.ok(Math.abs(before.y - after.y) < 1e-8);
  app.run(`selectReaction("R1"); makeStraight();`);
  assert.equal(app.run("model.reactions[0].isBezier"), false);
  app.run("undo()");
  assert.equal(app.run("model.reactions[0].isBezier"), true);
});

test("straight-to-Bezier conversion starts smooth and preserves later handle adjustments", () => {
  const app = editor();
  app.run(fixture);
  app.run(`selectReaction("R1"); makeStraight(); makeBezier();`);
  assert.equal(app.run("model.reactions[0].isJunctionSmooth"), true);
  app.run(`
    const r = model.reactions[0];
    startControlDrag(${eventExpression(400, 220)}, r, r.products[0], true, "first");
  `);
  app.event("pointermove", pointer(455, 315));
  app.event("pointerup", pointer(455, 315));
  const controls = app.run("JSON.stringify(model.reactions[0].products[0])");
  app.run("makeBezier()");
  assert.equal(app.run("JSON.stringify(model.reactions[0].products[0])"), controls);
  app.run(`startJunctionDrag(${eventExpression(350, 220)}, model.reactions[0]);`);
  app.event("pointermove", pointer(390, 240));
  app.event("pointerup", pointer(390, 240));
  const before = JSON.parse(controls);
  assert.ok(Math.abs(app.run("model.reactions[0].products[0].ctrl1x") - before.ctrl1x - 40) < 1e-8);
  assert.ok(Math.abs(app.run("model.reactions[0].products[0].ctrl1y") - before.ctrl1y - 20) < 1e-8);
});

test("a smooth handle cannot collapse to zero tangent at the junction", () => {
  const app = editor();
  app.run(fixture);
  app.run(`
    const r = model.reactions[0];
    r.isJunctionSmooth = true;
    applySmoothControls(r);
    startControlDrag(${eventExpression(400, 220)}, r, r.products[0], true, "first");
  `);
  app.event("pointermove", pointer(400 + app.run("model.reactions[0].jx - drag.x"), 220 + app.run("model.reactions[0].jy - drag.y")));
  assert.ok(app.run(`Math.hypot(model.reactions[0].products[0].ctrl1x-model.reactions[0].jx, model.reactions[0].products[0].ctrl1y-model.reactions[0].jy) >= 0.999`));
});

test("all six supplied rate laws generate scoped equations and the matching constants", () => {
  const expected = {
    constant: ["k_R1", ["k"]],
    "first-order": ["k_R1*A", ["k"]],
    "mass-action": ["k_R1*A^2*C", ["k"]],
    "reversible-mass-action": ["kf_R1*A^2*C-kr_R1*B", ["kf", "kr"]],
    "michaelis-menten": ["Vmax_R1*A/(Km_R1+A)", ["Vmax", "Km"]],
    hill: ["Vmax_R1*A^n_R1/(K_R1^n_R1+A^n_R1)", ["Vmax", "K", "n"]],
  };
  for (const [type, [expression, constants]] of Object.entries(expected)) {
    const app = editor();
    app.run(fixture);
    if (!["mass-action", "reversible-mass-action"].includes(type)) app.run("model.reactions[0].reactants = model.reactions[0].reactants.slice(0, 1)");
    app.run(`model.reactions[0].reactants[0].stoichiometry = 2; applyRateLaw(model.reactions[0], "${type}");`);
    assert.equal(app.run("model.reactions[0].kineticLaw"), expression);
    assert.deepEqual(JSON.parse(app.run("JSON.stringify(reactionConstants(model.reactions[0]).map(entry => entry.key))")), constants);
    assert.equal(app.run("model.reactions[0].isReversible"), type === "reversible-mass-action");
    assert.equal(app.run("reactionConstants(model.reactions[0]).every(entry => entry.parameter && Number.isFinite(Number(entry.parameter.expression)))"), true);
  }
});

test("constants are independent between reactions, reused across law choices, and undoable", () => {
  const app = editor();
  app.run(fixture);
  app.run(`
    model.reactions[0].reactants = [{id: "A"}];
    model.reactions.push({...deepCopy(model.reactions[0]), id: "R2"});
    applyRateLaw(model.reactions[0], "first-order");
    applyRateLaw(model.reactions[1], "first-order");
    model.parameters.find(p => p.variable === "k_R1").expression = "2.5";
    applyRateLaw(model.reactions[0], "constant");
  `);
  assert.equal(app.run("model.parameters.find(p => p.variable === 'k_R1').expression"), "2.5");
  assert.equal(app.run("model.parameters.find(p => p.variable === 'k_R2').expression"), "0.1");
  assert.equal(app.run("model.parameters.filter(p => p.variable.startsWith('k_R1')).length"), 1);
  app.run(`commit(); applyRateLaw(model.reactions[0], "hill"); undo();`);
  assert.equal(app.run("model.reactions[0].kinetics.type"), "constant");
  assert.equal(app.run("reactionAnnotation(model.reactions[0]).lines.includes('k = 2.5')"), true);
});

test("species/reaction renames preserve contextual kinetics and selection", () => {
  const app = editor();
  app.run(fixture);
  app.run(`
    const r = model.reactions[0];
    r.reactants = [{id: "C"}];
    applyRateLaw(r, "michaelis-menten");
    renameSpecies(speciesById("C"), "Substrate");
    selectReaction(r.id);
    renameReaction(r, "Uptake");
  `);
  assert.equal(app.run("model.reactions[0].kineticLaw"), "Vmax_R1*Substrate/(Km_R1+Substrate)");
  assert.equal(app.run("model.reactions[0].kinetics.substrate"), "Substrate");
  assert.equal(app.run("selection.reactions.has('Uptake') && !selection.reactions.has('R1')"), true);
  assert.equal(app.run("reactionConstants(model.reactions[0]).length"), 2);
});

test("custom kinetics find unresolved constants without mistaking functions or scientific notation", () => {
  const app = editor();
  app.run(fixture);
  app.run(`model.reactions[0].kineticLaw = "2e-3*A + kfast*C/(Km+C) + exp(-time)*1e3";`);
  assert.deepEqual(JSON.parse(app.run("JSON.stringify(reactionConstants(model.reactions[0]).map(entry => entry.key))")), ["kfast", "Km"]);
  app.run("model.reactions[0].reactants = []; applyRateLaw(model.reactions[0], 'hill');");
  assert.equal(app.run("model.reactions[0].kinetics"), undefined);
  assert.equal(app.run("model.parameters.length"), 0);
  assert.equal(app.run("status.textContent.includes('needs a reactant')"), true);
  app.run("model.reactions[0].reactants = [{id: 'A'}]; applyRateLaw(model.reactions[0], 'constant')");
  assert.equal(app.run("model.reactions[0].kineticLaw"), "k_R1");
});

test("arrow clipping follows circular and polygon boundaries rather than their bounding rectangles", () => {
  for (const [shape, t] of [["circle", 30 / Math.sqrt(5)], ["triangle", 150 / 17], ["hexagon", 300 / 17]]) {
    const app = editor();
    app.run(fixture);
    const coordinates = app.run(`(() => {
      const r = model.reactions[0], node = speciesById("B");
      node.h = 60; node.style = { shape: "${shape}" };
      r.isBezier = false; r.jx = 400; r.jy = 200;
      return participantPath(r, r.products[0], true).match(/-?\\d+(?:\\.\\d+)?(?:e[+-]?\\d+)?/gi).map(Number);
    })()`);
    assert.ok(Math.abs(coordinates[2] - (600 - 2 * t)) < 1e-5, shape);
    assert.ok(Math.abs(coordinates[3] - (300 - t)) < 1e-5, shape);
  }
});

test("JSON round trip retains kinetics, constants, colors, shapes, concentrations and handle positions", async () => {
  const app = editor();
  app.run(fixture);
  app.run(`
    model.reactions[0].reactants = [{id: "A"}];
    applyRateLaw(model.reactions[0], "hill");
    model.parameters.find(p => p.variable === "n_R1").expression = "2";
    model.species[0].initialValue = 3.25;
    model.species[0].style = {shape: "hexagon"};
    model.reactions[0].isJunctionSmooth = true;
    applySmoothControls(model.reactions[0]);
    const snapshot = JSON.stringify(model);
  `);
  const before = app.run("JSON.stringify(model)");
  await app.run(`loadModel({name: "roundtrip.json", text: async () => snapshot})`);
  assert.equal(app.run("JSON.stringify(model)"), before);
  assert.equal(app.run("concentrationText(model.species[0])"), "[A] = 3.25");
  assert.equal(app.run("reactionAnnotation(model.reactions[0]).lines.includes('n = 2')"), true);
});

test("compatibility follows all four reference rows and treats warning entries as no", () => {
  const expected = {
    "1-1": ["constant", "first-order", "michaelis-menten", "hill"],
    "1-2": ["constant", "first-order", "michaelis-menten", "hill"],
    "2-1": ["mass-action", "reversible-mass-action"],
    "2-2": ["mass-action", "reversible-mass-action"],
  };
  for (const [topology, allowed] of Object.entries(expected)) {
    const app = editor();
    app.run(fixture);
    const [reactants, products] = topology.split("-").map(Number);
    app.run(`
      model.reactions[0].reactants = [{id: "A"}, {id: "C"}].slice(0, ${reactants});
      model.reactions[0].products = [{id: "B"}, {id: "A"}].slice(0, ${products});
    `);
    assert.deepEqual(JSON.parse(app.run("JSON.stringify(allowedRateLaws(model.reactions[0]).map(law => law.id))")), allowed);
    for (const type of ["constant", "first-order", "mass-action", "reversible-mass-action", "michaelis-menten", "hill"]) {
      const before = app.run("JSON.stringify(model)");
      app.run(`applyRateLaw(model.reactions[0], "${type}")`);
      if (allowed.includes(type)) {
        assert.equal(app.run("model.reactions[0].kinetics.type"), type);
      } else {
        assert.equal(app.run("JSON.stringify(model)"), before, `${topology}: ${type} must not change the model`);
        assert.equal(app.run("status.textContent.includes('not allowed')"), true);
      }
    }
  }
});

test("context equation previews include actual substrates, stoichiometry and both Bi-Bi products", () => {
  const app = editor();
  app.run(fixture);
  app.run(`
    const r = model.reactions[0];
    r.products = [{id: "B"}, {id: "A"}];
    r.reactants[0].stoichiometry = 2;
    applyRateLaw(r, "reversible-mass-action");
  `);
  assert.equal(app.run("rateLawEquation(model.reactions[0])"), "v = kf [A]^2 [C] - kr [B] [A]");
  assert.equal(app.run("model.reactions[0].kineticLaw"), "kf_R1*A^2*C-kr_R1*B*A");
  app.run(`model.reactions[0].reactants = [{id: "C"}]; applyRateLaw(model.reactions[0], "hill");`);
  assert.equal(app.run("rateLawEquation(model.reactions[0])"), "v = Vmax [C]^n / (K^n + [C]^n)");
});

test("new templates and random networks always choose compatible default kinetics", () => {
  const app = editor();
  app.run(fixture);
  for (const mode of ["uni-uni", "uni-bi", "bi-uni", "bi-bi"]) {
    app.run(`
      model = emptyModel();
      model.species = ["A","B","C","D"].map((id,i)=>({id,x:100+i*160,y:200,w:100,h:42}));
      setMode("${mode}");
      const needed_${mode.replaceAll("-", "_")} = template[0] + template[1];
      model.species.slice(0, needed_${mode.replaceAll("-", "_")}).forEach(addTemplateParticipant);
    `);
    assert.equal(app.run("isRateLawAllowed(model.reactions[0], model.reactions[0].kinetics.type)"), true, mode);
  }
  app.run("generateRandomNetwork(20, 40)");
  assert.equal(app.run("model.reactions.every(r => isRateLawAllowed(r, r.kinetics.type))"), true);
  assert.equal(app.run("model.parameters.length"), 40);
});

test("unlisted topologies do not acquire an unsupported preset or lose imported kinetics", () => {
  const app = editor();
  app.run(fixture);
  app.run(`
    model.reactions[0].reactants = [{id:"A"},{id:"C"},{id:"B"}];
    model.reactions[0].kinetics = {type:"mass-action",parameters:{k:"oldk"}};
    model.parameters = [{variable:"oldk",expression:"0.25"}];
    model.reactions[0].kineticLaw = "oldk*A*C*B";
    const before = JSON.stringify(model);
    applyRateLaw(model.reactions[0], "mass-action");
  `);
  assert.equal(app.run("allowedRateLaws(model.reactions[0]).length"), 0);
  assert.equal(app.run("JSON.stringify(model) === before"), true);
  app.run(`applyRateLaw(model.reactions[0], "custom")`);
  assert.equal(app.run("model.reactions[0].kineticLaw"), "oldk*A*C*B");
  assert.equal(app.run("model.parameters[0].expression"), "0.25");
});
