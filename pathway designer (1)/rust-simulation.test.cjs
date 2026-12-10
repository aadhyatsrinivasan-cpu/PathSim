const { test, before } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { spawnSync } = require("node:child_process");
const simulation = require("./simulation-core.js");
const { createSystem } = require("./simulation-rust.js");
const { createSession } = require("./simulation-live.js");
let rust, liveSolver;
before(async () => {
  rust = await import(pathToFileURL(path.join(__dirname, "egui", "pathway_egui.js")));
  await rust.default({ module_or_path: fs.readFileSync(path.join(__dirname, "egui", "pathway_egui_bg.wasm")) });
  await simulation.initializeSolver(fs.readFileSync(path.join(__dirname, "diffsol.wasm")));
  liveSolver = await require("./diffsol.js").create(fs.readFileSync(path.join(__dirname, "diffsol.wasm")));
});
function solve(source, end = 5) {
  const model = JSON.parse(rust.import_antimony(source));
  const system = createSystem(rust, model);
  try { return { model, result: simulation.solveSystem(system, { end }) }; }
  finally { system.dispose(); }
}
test("Rust Antimony WASM imports, exports and simulates initial expressions in compartments", () => {
  const { model, result } = solve("compartment cell=2;species A in cell,B in cell;A=4;B=0;k=0.3;J:A=>B;k*A*cell;");
  assert.ok(Math.abs(result.values.at(-1)[0] - 4 * Math.exp(-1.5)) < 2e-5);
  assert.ok(Math.abs(result.values.at(-1).reduce((a,b)=>a+b,0)-4) < 1e-9);
  const text = rust.export_antimony(JSON.stringify(model));
  assert.equal(rust.export_antimony(rust.import_antimony(text)), text);
});
test("Rust assignment and rate rules drive actual Diffsol integration and observed concentrations", () => {
  const { result } = solve("species A,B;A=4;B=0;k=0.1;k'=0.02;q:=2*k;B:=2*A;J:A=>;q*A;", 5);
  assert.ok(Math.abs(result.values.at(-1)[0] - 4 * Math.exp(-1.5)) < 4e-5);
  assert.ok(result.values.every(row=>Math.abs(row[1]-2*row[0])<1e-12));
  const rate = solve("species A;A=1;A'=0.5;", 2).result;
  assert.ok(Math.abs(rate.values.at(-1)[0]-2)<1e-7);
});
test("Scheduled event jumps restart Diffsol and round-trip delayed event semantics", () => {
  const { result } = solve("species A;A=1;J:A=>;k*A;k=0.2;E:at time>=2:A=3;", 4);
  assert.ok(Math.abs(result.values.at(-1)[0]-3*Math.exp(-0.4))<3e-5);
  const i=result.times.findIndex((t,j)=>t===2&&result.times[j+1]===2);
  assert.ok(i>=0);
  assert.equal(result.values[i+1][0],3);
  assert.equal(simulation.sample(result,2).values[0],3);
  assert.ok(simulation.sample(result,2-1e-8).values[0]<1);
  const endJump=solve("species A;A=1;E:at time>=2:A=3;",2).result;
  assert.equal(simulation.sample(endJump,2).values[0],3);
  const delayed=solve("species A,B;A=0;B=0;k=1;k'=1;E1:at 1 after(time>=2):A=k;E2:at 1 after(time>=2),fromTrigger=false:B=k;",4).result;
  assert.ok(Math.abs(delayed.values.at(-1)[0]-3)<1e-8);
  assert.ok(Math.abs(delayed.values.at(-1)[1]-4)<1e-8);
});
test("Signed parameter states are allowed without allowing negative concentrations", () => {
  const { result }=solve("species A;A=2;k=-1;k'=0.2;J:A=>;0.1*A;",2);
  assert.ok(result.states.at(-1)[1]<0);
  assert.ok(Math.abs(result.values.at(-1)[0]-2*Math.exp(-0.2))<1e-5);
  assert.throws(()=>solve("species A;A=0;A'=-1;",1),/negative|invalid/i);
});
test("Dynamic compartment rate rules include concentration dilution",()=>{
  const { result }=solve("var compartment cell=1;cell'=1;species A in cell;A=2;",2);
  assert.ok(Math.abs(result.values.at(-1)[0]-2/3)<1e-5);
});
test("Rust model kinetics retain stiff Robertson behavior through Diffsol",()=>{
  const {result}=solve("species A,B,C;A=1;B=0;C=0;k1=0.04;k2=10000;k3=30000000;J1:A=>B;k1*A;J2:B+C=>A+C;k2*B*C;J3:2 B=>B+C;k3*B^2;",10000);
  assert.ok(Math.abs(result.values.at(-1)[0]-0.1073)<5e-4);
  assert.ok(result.values.every(row=>Math.abs(row.reduce((a,b)=>a+b,0)-1)<1e-8));
});
function live(source, options = {}, edit) {
  const model = JSON.parse(rust.import_antimony(source));
  edit?.(model);
  const system = createSystem(rust, model);
  const calls = [], derivative = system.derivative;
  system.derivative = (time, state) => { calls.push(time); return derivative(time, state); };
  const session = createSession(liveSolver, system, { end: 10, ...options });
  return { model, system, session, calls };
}
function advanceTo(session, time) {
  for (let i = 0; session.time < time; i++) {
    assert.ok(i < 10000, "Live solver stalled.");
    session.update(time - session.time);
  }
}
test("Live concentration and kinetic perturbations continue analytically from the current state, never t=0",()=>{
  const { model, system, session, calls } = live("species A,B;A=4;B=0;k=0.3;J:A=>B;k*A;");
  const original = JSON.stringify(model);
  try {
    advanceTo(session, 1);
    assert.ok(Math.abs(session.state[0]-4*Math.exp(-0.3))<2e-5);
    const past = JSON.stringify(session.solution.values), steps = session.solution.steps;
    let update = session.update(0, [{ kind:"species",id:"A",value:8 }]);
    assert.equal(update.time,1);
    assert.equal(session.state[0],8);
    assert.equal(session.solution.times.at(-2),1);
    assert.equal(session.solution.times.at(-1),1);
    assert.ok(Math.abs(session.solution.fluxes.at(-1)[0]-2.4)<1e-12);
    assert.equal(JSON.stringify(session.solution.values.slice(0,-1)),past);
    assert.equal(session.solution.steps,steps);
    calls.length=0;
    advanceTo(session,2);
    assert.ok(calls.length>0&&calls.every(time=>time>=1),"Diffsol must never reevaluate the trajectory before the perturbation time.");
    assert.ok(Math.abs(session.state[0]-8*Math.exp(-0.3))<4e-5);
    const concentration=session.state[0];
    session.update(0,[{kind:"activity",id:"J",value:0}]);
    assert.equal(session.solution.fluxes.at(-1)[0],0);
    advanceTo(session,3);
    assert.ok(Math.abs(session.state[0]-concentration)<1e-9);
    session.update(0,[{kind:"parameter",id:"k",value:0.8},{kind:"activity",id:"J",value:2}]);
    assert.ok(Math.abs(system.derivative(3,session.state)[0]+1.6*concentration)<1e-9);
    advanceTo(session,4);
    assert.ok(Math.abs(session.state[0]-concentration*Math.exp(-1.6))<5e-5);
    assert.equal(JSON.stringify(model),original,"Live controls must not rewrite initial conditions or kinetics.");
    assert.equal(session.solution.perturbations[0].time,1);
  } finally { session.dispose(); }
});
test("Live boundary setpoints and aliases persist; assignment-defined concentrations cannot be overwritten",()=>{
  const {session}=live("species A,B;A=2;B:=2*A;J:A=>;0.1*A;",{},model=>{
    model.species[0].isBoundary=true;
    model.species.push({...model.species[0],id:"A_alias",aliasOf:"A"});
  });
  try {
    advanceTo(session,1);
    const update=session.update(0,[{kind:"species",id:"A_alias",value:7}]);
    assert.equal(update.errors.length,0);
    advanceTo(session,3);
    assert.equal(session.state[0],7);
    assert.deepEqual(session.solution.values.at(-1),[7,14]);
    assert.deepEqual(session.update().observed,[7,14]);
    const rejected=session.update(0,[{kind:"species",id:"B",value:9},{kind:"species",id:"A",value:-1}]);
    assert.equal(rejected.errors.length,2);
    assert.equal(session.state[0],7);
    assert.equal(session.solution.values.at(-1)[1],14);
  } finally {session.dispose();}
});
test("Live event schedules and delayed captures survive intervening parameter perturbations",()=>{
  const {session}=live("species A,B;A=0;B=0;k=1;k'=1;when=2;E1:at 1 after(time>=when):A=k;E2:at 1 after(time>=when),fromTrigger=false:B=k;");
  try {
    advanceTo(session,2.5);
    const update=session.update(0,[{kind:"parameter",id:"k",value:10},{kind:"parameter",id:"when",value:9}]);
    assert.equal(update.errors.length,1);
    assert.match(update.errors[0],/scheduled event time/);
    advanceTo(session,3.5);
    assert.ok(Math.abs(session.state[0]-3)<1e-8,"Trigger-time value remains captured.");
    assert.ok(Math.abs(session.state[1]-10.5)<1e-7,"Execution-time assignment sees the live parameter.");
    const i=session.solution.times.findIndex((t,i)=>t===3&&session.solution.times[i+1]===3);
    assert.ok(i>=0,"Event jump retains before/after samples.");
  } finally {session.dispose();}
});
test("Live controls coalesce slider values, reject invalid rates atomically and bound display history",()=>{
  const {session,system}=live("species A;A=4;k=1;J:A=>;A/k;",{historyLimit:24});
  try {
    advanceTo(session,1);
    let update=session.update(0,[{kind:"species",id:"A",value:2},{kind:"species",id:"A",value:3},{kind:"species",id:"A",value:5}]);
    assert.equal(update.perturbations.length,1);
    assert.equal(session.state[0],5);
    const before=session.state;
    update=session.update(0,[{kind:"parameter",id:"k",value:0},{kind:"activity",id:"J",value:1e308},{kind:"species",id:"A",value:NaN}]);
    assert.equal(update.errors.length,3);
    assert.deepEqual(session.state,before);
    assert.equal(system.controls().reactionControls[0].activity,1);
    assert.equal(system.rates(session.state,session.time)[0],5);
    advanceTo(session,4);
    assert.ok(Math.abs(session.state[0]-5*Math.exp(-3))<4e-5);
    assert.ok(session.solution.times.length<=24);
    assert.ok(session.solution.times[0]>0);
    assert.equal(session.solution.times.at(-1),4);
    assert.equal(simulation.sample(session.solution,4).fluxes[0],session.solution.fluxes.at(-1)[0]);
    session.dispose();
    assert.throws(()=>session.update(1),/closed/);
  } finally {session.dispose();}
});
test("Live kinetic controls expose upstream parameters and immediately resolve derived assignments",()=>{
  const {session}=live("species A;A=4;k=0.2;q:=2*k;J:A=>;q*A;");
  try {
    advanceTo(session,1);
    const ids=session.controls.reactionControls[0].parameters;
    assert.ok(ids.includes("k")&&ids.includes("q"));
    const q=session.controls.parameters.find(p=>p.id==="q");
    assert.equal(q.editable,false);
    const update=session.update(0,[{kind:"parameter",id:"k",value:0.7}]);
    assert.equal(update.errors.length,0);
    assert.equal(update.parameterValues[q.parameterIndex],1.4);
    assert.equal(session.solution.parameterValues.at(-1)[q.parameterIndex],1.4);
    assert.ok(Math.abs(session.solution.fluxes.at(-1)[0]-1.4*session.state[0])<1e-10);
    assert.equal(session.update(0,[{kind:"parameter",id:"q",value:2}]).errors.length,1);
  } finally {session.dispose();}
});
test("Official libAntimony accepts Rust writer output", { skip: !process.env.ANTIMONY_REFERENCE_PYTHON },()=>{
  const nativeTests=fs.readFileSync(path.join(__dirname,"egui-app","tests","antimony.rs"),"utf8");
  const full=nativeTests.match(/const FULL: &str = r#"([\s\S]*?)"#;/)[1];
  for (const source of [full,"species A,B;A=2;B=0;k=0.1;J:A=>B;k*A;","var compartment cell=1;cell'=1;species A in cell;A=2;"]) {
    const text=rust.export_antimony(rust.import_antimony(source));
    const reference=`
import antimony,sys,json,xml.etree.ElementTree as ET
data=json.load(sys.stdin)
def normalized(source):
    antimony.clearPreviousLoads()
    assert antimony.loadAntimonyString(source)>0, antimony.getLastError()
    tree=ET.fromstring(antimony.getSBMLString(None))
    for element in tree.iter():
        element.attrib.pop('metaid',None)
    return ET.canonicalize(ET.tostring(tree,encoding='unicode'),strip_text=True)
assert normalized(data['original'])==normalized(data['exported']), 'Official SBML semantics differ'
`;
    const original=/^\s*model\s/.test(source)?source:`model pathway()\n${source}\nend\n`;
    const result=spawnSync(process.env.ANTIMONY_REFERENCE_PYTHON,["-X","utf8","-c",reference],{input:JSON.stringify({original,exported:text}),encoding:"utf8"});
    assert.equal(result.status,0,result.stderr+"\n"+text);
  }
});
