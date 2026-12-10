const test = require("node:test");
const assert = require("node:assert/strict");
globalThis.BioSimulation = require("./simulation-core.js");
const { execute } = require("./editor-engine.js");
function fixture() {
  return {
    version: 3, modelName: "egui test", compartments: [], assignmentRules: [],
    species: [{ id: "A", x: 100, y: 100, w: 100, h: 50, initialValue: 2 }, { id: "B", x: 600, y: 200, w: 100, h: 50, initialValue: 0 }],
    parameters: [{ variable: "k", expression: "0.3" }],
    reactions: [{ id: "R1", jx: 350, jy: 150, reactants: [{ id: "A", stoichiometry: 1 }], products: [{ id: "B", stoichiometry: 1 }], modifiers: [], kinetics: { type: "first-order", substrate: "A", parameters: { k: "k" } }, kineticLaw: "k*A" }],
  };
}
test("egui scene is DOM-free, clips curves and preserves v3 metadata", () => {
  const model = fixture(); model.customMetadata = { keep: true };
  const result = execute("scene", { model });
  assert.equal(result.scene.nodes.length, 2);
  assert.equal(result.scene.legs.length, 2);
  assert.equal(result.scene.generated.valid, true);
  assert.deepEqual(result.model.customMetadata, { keep: true });
  assert.ok(result.scene.legs[0].points[0][0] > 100);
  assert.ok(result.scene.legs[1].points.at(-1)[0] < 600);
  assert.equal(result.scene.junctions[0].constants[0].variable, "k");
  const saved = execute("scene", { model: JSON.parse(JSON.stringify(result.model)) });
  assert.deepEqual(saved.model, result.model);
});
test("egui drag commands preserve handles, locked nodes and junction tangency", () => {
  const model = execute("bezier", { model: fixture(), reactions: ["R1"] }).model;
  model.species[1].isLocked = true;
  const moved = execute("move", { model, species: ["A", "B"], dx: 20, dy: 10 }).model;
  assert.equal(moved.species[0].x, 120);
  assert.equal(moved.species[1].x, 600);
  assert.equal(moved.reactions[0].jx, 350);
  assert.equal(moved.reactions[0].reactants[0].ctrl1x, model.reactions[0].reactants[0].ctrl1x + 20);
  const result = execute("control", { model, id: "R1", role: "products", index: 0, handle: "first", dx: -40, dy: 80 }).model.reactions[0];
  const a = result.reactants[0], b = result.products[0];
  const x = a.ctrl2x - result.jx, y = a.ctrl2y - result.jy, u = b.ctrl1x - result.jx, v = b.ctrl1y - result.jy;
  assert.ok(Math.abs(x*v-y*u) < 1e-8 && x*u+y*v < 0);
});
test("grid snapping aligns dragged nodes and junctions while retaining locks and attached handles", () => {
  const model = execute("bezier", { model: fixture(), reactions: ["R1"] }).model;
  model.species[1].isLocked = true;
  const options = { model, species: ["A", "B"], dx: 18, dy: -153, anchor: { kind: "species", id: "A" } };
  const free = execute("move", options).model;
  assert.deepEqual([free.species[0].x, free.species[0].y], [118, -53]);
  const snapped = execute("move", { ...options, gridSize: 30 }).model;
  assert.deepEqual([snapped.species[0].x, snapped.species[0].y], [120, -60]);
  assert.deepEqual(snapped.species[1], model.species[1]);
  assert.deepEqual([snapped.reactions[0].jx, snapped.reactions[0].jy], [350, 150]);
  assert.equal(snapped.reactions[0].reactants[0].ctrl1x, model.reactions[0].reactants[0].ctrl1x + 20);
  assert.equal(snapped.reactions[0].reactants[0].ctrl1y, model.reactions[0].reactants[0].ctrl1y - 160);
  const junction = execute("move", { model, reactions: ["R1"], dx: -27, dy: 22,
    gridSize: 30, anchor: { kind: "reaction", id: "R1" } }).model;
  assert.deepEqual([junction.reactions[0].jx, junction.reactions[0].jy], [330, 180]);
  assert.deepEqual(junction.species, model.species);
  assert.equal(junction.reactions[0].reactants[0].ctrl2x, model.reactions[0].reactants[0].ctrl2x - 20);
  assert.equal(junction.reactions[0].products[0].ctrl1y, model.reactions[0].products[0].ctrl1y + 30);
});
test("snapped group drags use the grabbed anchor and preserve relative geometry", () => {
  const model = execute("bezier", { model: fixture(), reactions: ["R1"] }).model;
  for (const [anchor, reactions, dx, dy, expected] of [
    [{ kind: "species", id: "B" }, [], 28, -14, [30, -20]],
    [{ kind: "reaction", id: "R1" }, ["R1"], 16, 17, [10, 30]],
  ]) {
    const moved = execute("move", { model, species: ["A", "B"], reactions, dx, dy, gridSize: 30, anchor }).model;
    for (let i = 0; i < model.species.length; i++) {
      assert.equal(moved.species[i].x - model.species[i].x, expected[0]);
      assert.equal(moved.species[i].y - model.species[i].y, expected[1]);
    }
    assert.equal(moved.reactions[0].jx - model.reactions[0].jx, expected[0]);
    assert.equal(moved.reactions[0].jy - model.reactions[0].jy, expected[1]);
    for (const role of ["reactants", "products"]) for (const key of ["ctrl1", "ctrl2"]) {
      assert.equal(moved.reactions[0][role][0][`${key}x`] - model.reactions[0][role][0][`${key}x`], expected[0]);
      assert.equal(moved.reactions[0][role][0][`${key}y`] - model.reactions[0][role][0][`${key}y`], expected[1]);
    }
  }
  model.species[0].isLocked = true;
  const moved = execute("move", { model, species: ["A", "B"], dx: 18, dy: 17,
    gridSize: 30, anchor: { kind: "species", id: "A" } }).model;
  assert.deepEqual(moved.species[0], model.species[0]);
  assert.deepEqual([moved.species[1].x, moved.species[1].y], [630, 210]);
});
test("egui action routing retains rate compatibility, aliases and renaming", () => {
  const model = fixture();
  const invalid = execute("rate", { model, id: "R1", type: "mass-action" });
  assert.equal(invalid.model.reactions[0].kinetics.type, "first-order");
  assert.match(invalid.message, /not allowed/);
  const hill = execute("rate", { model, id: "R1", type: "hill" }).model;
  assert.equal(hill.reactions[0].style.lineColor, "#600080");
  assert.equal(hill.parameters.filter(p=>p.variable.includes("R1")).length, 3);
  const alias = execute("alias", { model, species: ["A"] }).model;
  const renamed = execute("rename-species", { model: alias, id: "A", value: "Substrate" }).model;
  assert.equal(renamed.species[2].aliasOf, "Substrate");
  assert.equal(renamed.reactions[0].kinetics.substrate, "Substrate");
  assert.match(renamed.reactions[0].kineticLaw, /Substrate/);
  const removed = execute("delete", { model: renamed, species: ["Substrate"] }).model;
  assert.equal(removed.species.length, 1); assert.equal(removed.reactions.length, 0);
});
test("deleting annotated species cleans up removed aliases and reactions without losing surviving notes", () => {
  const model=execute("alias",{model:fixture(),species:["A"]}).model;
  model.annotations=["A",model.species[2].id,"B","R1","k","model"].map(target=>({target,predicate:"notes",values:[`Notes for ${target}`]}));
  const aliasDeleted=execute("delete",{model,species:[model.species[2].id]}).model;
  assert.deepEqual(aliasDeleted.annotations.map(a=>a.target),["A","B","R1","k","model"]);
  const primaryDeleted=execute("delete",{model,species:["A"]}).model;
  assert.deepEqual(primaryDeleted.annotations.map(a=>a.target),["B","k","model"]);
  const reactionDeleted=execute("delete",{model,reactions:["R1"]}).model;
  assert.deepEqual(reactionDeleted.annotations.map(a=>a.target),["A",model.species[2].id,"B","k","model"]);
});
test("egui templates and random networks remain connected and simulation-ready", () => {
  const base = fixture(); base.reactions = [];
  const loop = execute("add-reaction", { model: base, roles: [1,1], ids: ["A","A"] });
  const curved = execute("nice", { model: loop.model, reactions: ["R1"] });
  assert.ok(curved.scene.legs.every(l=>l.points.length===65));
  assert.notDeepEqual(curved.scene.legs[0].points, curved.scene.legs[1].points);
  const network = execute("random", { model: base, count: 10, reactionCount: 12 });
  assert.equal(network.model.species.length, 10); assert.equal(network.model.reactions.length, 12);
  assert.equal(network.scene.generated.valid, true);
  const reached = new Set([network.model.species[0].id]);
  for (let i=0;i<10;i++) for (const r of network.model.reactions) {
    const ids = [...r.reactants, ...r.products].map(p=>p.id);
    if (ids.some(id=>reached.has(id))) ids.forEach(id=>reached.add(id));
  }
  assert.equal(reached.size,10);
});
test("egui scenes retain polygon shapes, fixed boundaries and regulatory markers", () => {
  const model=fixture(); model.species[0].style={shape:"hexagon"}; model.species[0].isBoundary=true;
  model.reactions[0].modifiers=[{id:"A",kind:"inhibition",K:1,n:2}];
  const result=execute("scene",{model});
  assert.equal(result.scene.nodes[0].shape,"hexagon");
  assert.equal(result.scene.polygons.hexagon.length,6);
  assert.equal(result.scene.regulators[0].kind,"inhibition");
  assert.match(result.scene.generated.equations,/fixed reservoir/);
  assert.match(result.scene.generated.equations,/1\^2\/\(1\^2\+A\^2\)/);
});
test("inhibition caps stop before every junction shape without moving other regulatory endpoints", () => {
  for (const shape of ["circle","square","diamond"]) for (const [dx,dy] of [[-100,0],[100,0],[0,-100],[0,100],[-100,-100],[100,100]]) {
    const model=fixture(),reaction=model.reactions[0];
    reaction.style={junctionShape:shape};
    model.species.push({id:"C",x:reaction.jx+dx,y:reaction.jy+dy,w:50,h:30,initialValue:1});
    reaction.modifiers=["inhibition","activation","modifier"].map(kind=>({id:"C",kind,K:1,n:2}));
    const {scene}=execute("scene",{model});
    const inhibition=scene.regulators.find(r=>r.kind==="inhibition"),[start,end]=inhibition.points;
    const distance=Math.hypot(reaction.jx-end[0],reaction.jy-end[1]);
    assert.ok(distance>Math.SQRT2*5+1.5+8,"Cap stroke must leave a gap beyond the largest junction footprint");
    const ux=-dx/Math.hypot(dx,dy),uy=-dy/Math.hypot(dx,dy);
    assert.ok(Math.abs((reaction.jx-end[0])*uy-(reaction.jy-end[1])*ux)<1e-10);
    assert.ok((end[0]-start[0])*ux+(end[1]-start[1])*uy>0);
    assert.deepEqual(start,[reaction.jx+dx,reaction.jy+dy]);
    for (const r of scene.regulators.filter(r=>r.kind!=="inhibition"))assert.deepEqual(r.points[1],[reaction.jx,reaction.jy]);
  }
});
test("short or coincident inhibition sources keep finite, separated caps without reversing the stem", () => {
  for (const distance of [0,1,10,18]) {
    const model=fixture(),r=model.reactions[0];
    model.species.push({id:"C",x:r.jx-distance,y:r.jy,w:50,h:30,initialValue:1});
    r.modifiers=[{id:"C",kind:"inhibition",K:1,n:2}];
    const [start,end]=execute("scene",{model}).scene.regulators[0].points;
    assert.ok([...start,...end].every(Number.isFinite));
    assert.ok(Math.hypot(r.jx-end[0],r.jy-end[1])>15);
    assert.ok(start[0]<end[0]&&end[0]<r.jx);
  }
});
test("boundary borders follow primary species without mutating alias or ordinary species flags", () => {
  const model=fixture();
  model.species.push({id:"Alias",aliasOf:"A",x:300,y:400,w:100,h:50});
  model.species[0].isBoundary=true;
  const boundary=execute("scene",{model});
  assert.equal(boundary.scene.nodes.find(n=>n.id==="A").borderDashed,true);
  assert.equal(boundary.scene.nodes.find(n=>n.id==="B").borderDashed,false);
  assert.equal(boundary.scene.nodes.find(n=>n.id==="Alias").isBoundary,true);
  assert.equal(boundary.scene.nodes.find(n=>n.id==="Alias").borderDashed,true);
  assert.equal(boundary.model.species[2].isBoundary,undefined);
  boundary.model.species[0].isBoundary=false;
  const ordinary=execute("scene",{model:boundary.model});
  assert.equal(ordinary.scene.nodes.find(n=>n.id==="A").borderDashed,false);
  assert.equal(ordinary.scene.nodes.find(n=>n.id==="Alias").isBoundary,false);
  assert.equal(ordinary.scene.nodes.find(n=>n.id==="Alias").borderDashed,true);
  assert.equal(ordinary.model.species[1].isBoundary,undefined);
});
test("egui graph edits regenerate preset expressions without changing custom expressions", () => {
  const model=fixture();
  model.species.push({id:"C",x:250,y:350,w:100,h:50,initialValue:1});
  model.reactions[0].reactants.push({id:"C",stoichiometry:1});
  const first=execute("rate",{model,id:"R1",type:"mass-action"}).model;
  first.reactions[0].reactants[0].stoichiometry=2;
  const second=execute("scene",{model:first});
  assert.match(second.model.reactions[0].kineticLaw,/A\^2\*C/);
  assert.match(second.scene.generated.equations,/- 2\*v_R1/);
  second.model.reactions[0].kinetics.type="custom";
  second.model.reactions[0].kineticLaw="k*A";
  assert.equal(execute("scene",{model:second.model}).model.reactions[0].kineticLaw,"k*A");
});
