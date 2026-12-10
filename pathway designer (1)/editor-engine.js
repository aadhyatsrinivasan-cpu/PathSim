(function (root) {
  "use strict";
  // The graph algorithms remain shared with the tested editor; no DOM is used here.
  const rateLaws = [
  { id: "constant", name: "Constant Rate", color: "#e61b1b", equation: "v = k", constants: ["k"] },
  { id: "first-order", name: "First-Order", color: "#613d30", equation: "v = k [S]", constants: ["k"], substrate: true },
  { id: "mass-action", name: "Mass-Action", color: "#008055", equation: "v = k [A] [B]", constants: ["k"] },
  { id: "reversible-mass-action", name: "Reversible Mass-Action", color: "#00aacc", equation: "v = kf [A] [B] - kr [C]", constants: ["kf", "kr"] },
  { id: "michaelis-menten", name: "Michaelis-Menten", color: "#3d00b8", equation: "v = Vmax [S] / (Km + [S])", constants: ["Vmax", "Km"], substrate: true },
  { id: "hill", name: "Hill Equation", color: "#600080", equation: "v = Vmax [S]^n / (K^n + [S]^n)", constants: ["Vmax", "K", "n"], substrate: true },
];
const rateLawCompatibility = {
  "1-1": ["constant", "first-order", "michaelis-menten", "hill"],
  "1-2": ["constant", "first-order", "michaelis-menten", "hill"],
  "2-1": ["mass-action", "reversible-mass-action"],
  "2-2": ["mass-action", "reversible-mass-action"],
};
const constantDefinitions = {
  k: { value: 0.1 }, kf: { value: 0.1 }, kr: { value: 0.1 },
  Vmax: { value: 1 }, Km: { value: 1, positive: true },
  K: { value: 1, positive: true }, n: { value: 1, positive: true },
};
const speciesShapes = [
  ["rounded", "Rounded rectangle"], ["rectangle", "Rectangle"], ["ellipse", "Ellipse"],
  ["circle", "Circle"], ["capsule", "Capsule"], ["diamond", "Diamond"],
  ["triangle", "Triangle"], ["pentagon", "Pentagon"], ["hexagon", "Hexagon"],
  ["octagon", "Octagon"], ["parallelogram", "Parallelogram"],
];
const shapePolygons = {
  diamond: [[0.5, 0], [1, 0.5], [0.5, 1], [0, 0.5]],
  triangle: [[0.5, 0], [1, 1], [0, 1]],
  pentagon: [[0.5, 0], [1, 0.38], [0.81, 1], [0.19, 1], [0, 0.38]],
  hexagon: [[0.25, 0], [0.75, 0], [1, 0.5], [0.75, 1], [0.25, 1], [0, 0.5]],
  octagon: [[0.25, 0], [0.75, 0], [1, 0.25], [1, 0.75], [0.75, 1], [0.25, 1], [0, 0.75], [0, 0.25]],
  parallelogram: [[0.2, 0], [1, 0], [0.8, 1], [0, 1]],
};

let model, drag, selection;
const wasm = { next_id: value => value + 1 };
const status = { textContent: "" };
const speciesPalette = ["#2563eb", "#dc2626", "#059669", "#9333ea", "#d97706", "#0891b2", "#db2777", "#4f46e5", "#65a30d", "#a16207"];
function commit() {}
function render() {}
function fitView() {}
function setMode() {}
function emptyModel() {
  return {
    version: 3,
    modelName: "Untitled model",
    compartments: [],
    parameters: [],
    assignmentRules: [],
    species: [],
    reactions: [],
  };
}

function applySmoothControls(reaction) {
  makeReactionControls(reaction);
  const { reactantCenter, productCenter, looped } = reactionGeometry(reaction);
  let axisX = productCenter.x - reactantCenter.x;
  let axisY = productCenter.y - reactantCenter.y;
  const axisLength = Math.hypot(axisX, axisY);
  axisX = axisLength > 0.5 ? axisX / axisLength : 1;
  axisY = axisLength > 0.5 ? axisY / axisLength : 0;
  if (looped.length) {
    const node = looped[0];
    const dx = reaction.jx - node.x;
    const dy = reaction.jy - node.y;
    const length = Math.hypot(dx, dy) || 1;
    axisX = dy / length;
    axisY = -dx / length;
  }
  reaction.reactants.forEach((participant) => {
    const node = speciesById(participant.id);
    const distance = looped.length ? 25 : Math.hypot(reaction.jx - node.x, reaction.jy - node.y) * 0.35;
    participant.ctrl2x = reaction.jx - axisX * distance;
    participant.ctrl2y = reaction.jy - axisY * distance;
  });
  reaction.products.forEach((participant) => {
    const node = speciesById(participant.id);
    const distance = looped.length ? 25 : Math.hypot(reaction.jx - node.x, reaction.jy - node.y) * 0.35;
    participant.ctrl1x = reaction.jx + axisX * distance;
    participant.ctrl1y = reaction.jy + axisY * distance;
  });
  fanLoopControls(reaction);
}

function centroid(nodes) {
  if (!nodes.length) return { x: 0, y: 0 };
  return nodes.reduce((point, node) => ({ x: point.x + node.x / nodes.length, y: point.y + node.y / nodes.length }), { x: 0, y: 0 });
}

function reactionGeometry(reaction) {
  const reactants = reaction.reactants.map((item) => speciesById(item.id)).filter(Boolean);
  const products = reaction.products.map((item) => speciesById(item.id)).filter(Boolean);
  const junction = { x: reaction.jx, y: reaction.jy };
  const reactantCenter = reactants.length ? centroid(reactants) : junction;
  const productCenter = products.length ? centroid(products) : junction;
  const unique = [...new Set([...reactants, ...products])];
  return { reactants, products, unique, reactantCenter, productCenter, looped: reactants.filter((node) => products.includes(node)) };
}

function positionJunction(reaction) {
  const { reactantCenter, productCenter, unique, looped } = reactionGeometry(reaction);
  const point = looped.length ? centroid(unique) : centroid([reactantCenter, productCenter]);
  if (unique.length === 1) {
    point.x = unique[0].x + unique[0].w / 2 + 70;
    point.y = unique[0].y;
  }
  reaction.jx = point.x;
  reaction.jy = point.y;
}

function fanLoopControls(reaction) {
  const { looped } = reactionGeometry(reaction);
  for (const [participants, outer] of [[reaction.reactants, "ctrl1"], [reaction.products, "ctrl2"]]) {
    participants.forEach((participant, index) => {
      const node = speciesById(participant.id);
      const dx = reaction.jx - node.x;
      const dy = reaction.jy - node.y;
      const length = Math.hypot(dx, dy) || 1;
      const duplicates = participants.filter((item) => item.id === participant.id);
      const rank = participants.slice(0, index).filter((item) => item.id === participant.id).length;
      const offset = (rank - (duplicates.length - 1) / 2) * 30
        + (looped.includes(node) ? (outer === "ctrl1" ? 30 : -30) : 0);
      participant[`${outer}x`] -= dy / length * offset;
      participant[`${outer}y`] += dx / length * offset;
    });
  }
}

function niceReactionControls(reaction) {
  positionJunction(reaction);
  if (reaction.isJunctionSmooth) {
    applySmoothControls(reaction);
    return;
  }
  makeReactionControls(reaction);
  const { reactants, looped } = reactionGeometry(reaction);
  const junction = { x: reaction.jx, y: reaction.jy };
  const guide = centroid([...reactants, junction]);
  let dx = guide.x - junction.x;
  let dy = guide.y - junction.y;
  let distance = Math.hypot(dx, dy);
  if (looped.length) {
    dx = -(junction.y - looped[0].y);
    dy = junction.x - looped[0].x;
    distance = 25;
  }
  const length = Math.hypot(dx, dy) || 1;
  const handleLength = looped.length ? 25 : Math.max(20, distance - 25);
  dx = (length === 1 && dx === 0 && dy === 0 ? -1 : dx / length) * handleLength;
  dy = dy / length * handleLength;
  reaction.reactants.forEach((participant) => {
    participant.ctrl2x = junction.x + dx;
    participant.ctrl2y = junction.y + dy;
  });
  reaction.products.forEach((participant) => {
    participant.ctrl1x = junction.x - dx;
    participant.ctrl1y = junction.y - dy;
  });
  fanLoopControls(reaction);
}

function deepCopy(value) {
  return JSON.parse(JSON.stringify(value));
}

function speciesById(id) {
  return model.species.find((species) => species.id === id);
}

function reactionById(id) {
  return model.reactions.find((reaction) => reaction.id === id);
}

function primarySpecies(species) {
  return species.aliasOf ? speciesById(species.aliasOf) ?? species : species;
}

function displayName(species) {
  return primarySpecies(species).id;
}

function reactionRateLaw(reaction) {
  return rateLaws.find((law) => law.id === reaction.kinetics?.type);
}

function substrateOptions(reaction) {
  return [...new Set(reaction.reactants.map((participant) => speciesById(participant.id)).filter(Boolean).map((species) => displayName(species)))];
}

function reactionTopology(reaction) {
  const key = `${reaction.reactants.length}-${reaction.products.length}`;
  const labels = { "1-1": "Uni-Uni", "1-2": "Uni-Bi", "2-1": "Bi-Uni", "2-2": "Bi-Bi" };
  return { key, label: labels[key] ?? `${reaction.reactants.length} reactants / ${reaction.products.length} products (unlisted topology)` };
}

function allowedRateLaws(reaction) {
  const allowed = rateLawCompatibility[reactionTopology(reaction).key]
    ?? (reaction.reactants.length === 0 ? ["constant"] : reaction.products.length === 0
      ? ["constant", "first-order", "mass-action", "michaelis-menten", "hill"] : []);
  return rateLaws.filter((law) => allowed.includes(law.id) && (!law.substrate || substrateOptions(reaction).length > 0));
}

function isRateLawAllowed(reaction, type) {
  return type === "custom" || allowedRateLaws(reaction).some((law) => law.id === type);
}

function defaultRateLaw(reaction) {
  if (isRateLawAllowed(reaction, "first-order")) return "first-order";
  if (isRateLawAllowed(reaction, "mass-action")) return "mass-action";
  return "custom";
}

function rateExpression(reaction) {
  const law = reactionRateLaw(reaction);
  const parameters = reaction.kinetics.parameters;
  const substrate = reaction.kinetics.substrate;
  const product = (participants) => participants.map((participant) => {
    const species = speciesById(participant.id);
    const id = species ? displayName(species) : participant.id;
    return participant.stoichiometry && participant.stoichiometry !== 1 ? `${id}^${participant.stoichiometry}` : id;
  }).join("*") || "1";
  switch (law.id) {
    case "constant": return parameters.k;
    case "first-order": return `${parameters.k}*${substrate}`;
    case "mass-action": return `${parameters.k}*${product(reaction.reactants)}`;
    case "reversible-mass-action": return `${parameters.kf}*${product(reaction.reactants)}-${parameters.kr}*${product(reaction.products)}`;
    case "michaelis-menten": return `${parameters.Vmax}*${substrate}/(${parameters.Km}+${substrate})`;
    case "hill": return `${parameters.Vmax}*${substrate}^${parameters.n}/(${parameters.K}^${parameters.n}+${substrate}^${parameters.n})`;
    default: throw new Error(`Unknown rate law: ${reaction.kinetics.type}`);
  }
}

function applyRateLaw(reaction, type) {
  if (type === "custom") {
    if (reaction.kinetics) reaction.kinetics.type = "custom";
    return;
  }
  const law = rateLaws.find((item) => item.id === type);
  if (!law) throw new Error(`Unknown rate law: ${type}`);
  const substrates = substrateOptions(reaction);
  if (law.substrate && !substrates.length) {
    status.textContent = `${law.name} needs a reactant species. Add a reactant first.`;
    return;
  }
  if (!isRateLawAllowed(reaction, type)) {
    status.textContent = `${law.name} is not allowed for ${reactionTopology(reaction).label}. Choose one of the compatible rate laws.`;
    return;
  }
  const parameters = { ...reaction.kinetics?.parameters };
  law.constants.forEach((key) => {
    if (parameters[key] && model.parameters.some((parameter) => parameter.variable === parameters[key])) return;
    const base = `${key}_${reaction.id.replace(/[^\w]/g, "_")}`;
    const used = new Set([...model.parameters.map((parameter) => parameter.variable), ...model.species.map((species) => species.id), ...model.reactions.map((item) => item.id)]);
    let variable = base;
    let suffix = 2;
    while (used.has(variable)) variable = `${base}_${suffix++}`;
    model.parameters.push({ variable, expression: String(constantDefinitions[key].value) });
    parameters[key] = variable;
  });
  reaction.kinetics = {
    type, parameters,
    substrate: substrates.includes(reaction.kinetics?.substrate) ? reaction.kinetics.substrate : substrates[0],
  };
  reaction.kineticLaw = rateExpression(reaction);
  reaction.isReversible = type === "reversible-mass-action";
  reaction.style = { ...reaction.style, lineColor: law.color, junctionColor: law.color };
}

function reactionConstants(reaction) {
  const law = reactionRateLaw(reaction);
  if (law) return law.constants.map((key) => ({
    key, variable: reaction.kinetics.parameters[key],
    parameter: model.parameters.find((parameter) => parameter.variable === reaction.kinetics.parameters[key]),
    positive: constantDefinitions[key].positive,
  }));
  const excluded = new Set([
    ...model.species.map((species) => species.id),
    ...model.compartments.map((compartment) => compartment.id),
    ...model.assignmentRules.map((rule) => rule.variable),
    "time", "pi", "e", "true", "false", "pow", "exp", "ln", "log", "log10",
    "sin", "cos", "tan", "sqrt", "abs", "min", "max", "ceil", "floor", "piecewise",
  ]);
  const tokens = (reaction.kineticLaw ?? "").match(/[A-Za-z_]\w*|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/g) ?? [];
  return [...new Set(tokens.filter((token) => /^[A-Za-z_]/.test(token) && !excluded.has(token)))].map((variable) => ({
    key: variable, variable, parameter: model.parameters.find((parameter) => parameter.variable === variable),
  }));
}

function displayValue(value) {
  const number = Number(value);
  return value !== "" && Number.isFinite(number) ? String(Number(number.toPrecision(6))) : String(value);
}

function speciesColor(species) {
  const primary = primarySpecies(species);
  if (!primary.displayColor) {
    const used = new Set(model.species.filter((node) => !node.aliasOf).map((node) => node.displayColor).filter(Boolean));
    primary.displayColor = speciesPalette.find((value) => !used.has(value))
      ?? hslSpeciesColor(used.size);
  }
  return color(primary.displayColor, "#2563eb").toLowerCase();
}

function hslSpeciesColor(index) {
  const hue = (index * 137.508) % 360, c = 0.65, x = c * (1 - Math.abs((hue / 60) % 2 - 1)), m = 0.15;
  const values = hue < 60 ? [c, x, 0] : hue < 120 ? [x, c, 0] : hue < 180 ? [0, c, x] : hue < 240 ? [0, x, c] : hue < 300 ? [x, 0, c] : [c, 0, x];
  return `#${values.map((value) => Math.round((value + m) * 255).toString(16).padStart(2, "0")).join("")}`;
}

function speciesName(species) {
  const primary = primarySpecies(species);
  return primary.name || primary.id;
}

function reactionAnnotation(reaction) {
  return {
    x: reaction.jx + 14, y: reaction.jy + 18,
    lines: [reaction.id, ...reactionConstants(reaction).map(({ key, parameter }) => `${key} = ${parameter ? displayValue(parameter.expression) : "not set"}`)],
  };
}

function selectedSpecies() {
  return model.species.filter((species) => selection.species.has(species.id));
}

function selectedReactions() {
  return model.reactions.filter((reaction) => selection.reactions.has(reaction.id));
}

function clearSelection() {
  selection = { species: new Set(), reactions: new Set() };
}

function highestId(prefix) {
  const ids = [...model.species, ...model.reactions]
    .map((item) => item.id)
    .filter((id) => id.startsWith(prefix))
    .map((id) => Number(id.slice(prefix.length)))
    .filter(Number.isFinite);
  return ids.length ? Math.max(...ids) : 0;
}

function nextId(prefix) {
  return `${prefix}${wasm.next_id(highestId(prefix))}`;
}

function participantPath(reaction, participant, isProduct) {
  const node = speciesById(participant.id);
  if (!node) return undefined;
  const controls = reaction.isBezier && participant.ctrlSet ? participant : defaultControls(reaction, participant, isProduct);
  let points = [
    isProduct ? { x: reaction.jx, y: reaction.jy } : { x: node.x, y: node.y },
    { x: controls.ctrl1x, y: controls.ctrl1y },
    { x: controls.ctrl2x, y: controls.ctrl2y },
    isProduct ? { x: node.x, y: node.y } : { x: reaction.jx, y: reaction.jy },
  ];
  // Clip the actual cubic, not just its endpoint, so arrowheads meet the node boundary.
  let inside = isProduct ? 1 : 0;
  let outside;
  for (let step = 1; step <= 64; step += 1) {
    const t = isProduct ? 1 - step / 64 : step / 64;
    if (!insideSpecies(bezierPoint(points, t), node)) {
      outside = t;
      break;
    }
    inside = t;
  }
  if (outside === undefined) return undefined;
  for (let step = 0; step < 20; step += 1) {
    const middle = (inside + outside) / 2;
    if (insideSpecies(bezierPoint(points, middle), node)) inside = middle;
    else outside = middle;
  }
  const halves = splitBezier(points, (inside + outside) / 2);
  points = isProduct ? halves[0] : halves[1];
  const [from, first, second, to] = points;
  return reaction.isBezier
    ? `M ${from.x} ${from.y} C ${first.x} ${first.y}, ${second.x} ${second.y}, ${to.x} ${to.y}`
    : `M ${from.x} ${from.y} L ${to.x} ${to.y}`;
}

function splitBezier(points, t) {
  const mix = (a, b) => ({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t });
  const [a, b, c, d] = points;
  const ab = mix(a, b), bc = mix(b, c), cd = mix(c, d);
  const abc = mix(ab, bc), bcd = mix(bc, cd);
  const point = mix(abc, bcd);
  return [[a, ab, abc, point], [point, bcd, cd, d]];
}

function bezierPoint(points, t) {
  return splitBezier(points, t)[0][3];
}

function insideSpecies(point, node) {
  const shape = node.style?.shape ?? "rounded";
  const x = Math.abs(point.x - node.x) / (node.w / 2);
  const y = Math.abs(point.y - node.y) / (node.h / 2);
  if (shape === "ellipse") return x * x + y * y <= 1;
  if (shape === "circle") return Math.hypot(point.x - node.x, point.y - node.y) <= Math.min(node.w, node.h) / 2;
  if (shapePolygons[shape]) {
    const px = (point.x - node.x) / node.w + 0.5;
    const py = (point.y - node.y) / node.h + 0.5;
    const vertices = shapePolygons[shape];
    return vertices.every(([ax, ay], index) => {
      const [bx, by] = vertices[(index + 1) % vertices.length];
      return (bx - ax) * (py - ay) - (by - ay) * (px - ax) >= -1e-9;
    });
  }
  if (shape === "rounded" || shape === "capsule") {
    const radius = Math.min(shape === "capsule" ? Infinity : 8, node.w / 2, node.h / 2);
    const dx = Math.max(0, Math.abs(point.x - node.x) - (node.w / 2 - radius));
    const dy = Math.max(0, Math.abs(point.y - node.y) - (node.h / 2 - radius));
    return dx * dx + dy * dy <= radius * radius;
  }
  return x <= 1 && y <= 1;
}

function defaultControls(reaction, participant, isProduct) {
  const node = speciesById(participant.id);
  const source = isProduct ? { x: reaction.jx, y: reaction.jy } : { x: node.x, y: node.y };
  const target = isProduct ? { x: node.x, y: node.y } : { x: reaction.jx, y: reaction.jy };
  return {
    ctrl1x: source.x + (target.x - source.x) * 0.35,
    ctrl1y: source.y + (target.y - source.y) * 0.35,
    ctrl2x: source.x + (target.x - source.x) * 0.65,
    ctrl2y: source.y + (target.y - source.y) * 0.65,
  };
}

function color(value, fallback) {
  return typeof value === "string" && /^#[\da-f]{6,8}$/i.test(value) ? value.slice(0, 7) : fallback;
}

function reactionColor(reaction) {
  return color(reaction.style?.lineColor, reactionRateLaw(reaction)?.color ?? "#2f3d4f");
}

function moveSelection(point) {
  const dx = point.x - drag.start.x;
  const dy = point.y - drag.start.y;
  drag.positions.forEach((position) => {
    Object.assign(speciesById(position.id), { x: position.x + dx, y: position.y + dy });
  });
  drag.reactions.forEach((before) => {
    const reaction = reactionById(before.id);
    const junctionMoved = before.moveJunction;
    reaction.jx = before.jx + (junctionMoved ? dx : 0);
    reaction.jy = before.jy + (junctionMoved ? dy : 0);
    for (const [role, outer, inner] of [["reactants", "ctrl1", "ctrl2"], ["products", "ctrl2", "ctrl1"]]) {
      reaction[role].forEach((participant, index) => {
        if (!participant.ctrlSet) return;
        const original = before[role][index];
        const nodeMoved = drag.moving.has(participant.id);
        participant[`${outer}x`] = original[`${outer}x`] + (nodeMoved ? dx : 0);
        participant[`${outer}y`] = original[`${outer}y`] + (nodeMoved ? dy : 0);
        participant[`${inner}x`] = original[`${inner}x`] + (junctionMoved ? dx : 0);
        participant[`${inner}y`] = original[`${inner}y`] + (junctionMoved ? dy : 0);
      });
    }
  });
}

function moveControlHandle(point) {
  const reaction = reactionById(drag.reactionId);
  const key = drag.handle === "first" ? "ctrl1" : "ctrl2";
  drag.peers.forEach((peer) => Object.assign(peer.participant, peer.controls, { ctrlSet: true }));
  let dx = drag.x + point.x - drag.start.x - reaction.jx;
  let dy = drag.y + point.y - drag.start.y - reaction.jy;
  const inner = drag.isProduct ? drag.handle === "first" : drag.handle === "second";
  if (reaction.isJunctionSmooth && inner) {
    let length = Math.hypot(dx, dy);
    if (length < 1) {
      dx = drag.x - reaction.jx;
      dy = drag.y - reaction.jy;
      length = Math.hypot(dx, dy);
      dx = length ? dx / length : (drag.isProduct ? 1 : -1);
      dy = length ? dy / length : 0;
      length = 1;
    }
    drag.participant[`${key}x`] = reaction.jx + dx;
    drag.participant[`${key}y`] = reaction.jy + dy;
    drag.peers.forEach((peer) => {
      if (peer.participant === drag.participant) return;
      const peerKey = peer.product ? "ctrl1" : "ctrl2";
      const distance = Math.max(1, Math.hypot(peer.controls[`${peerKey}x`] - reaction.jx, peer.controls[`${peerKey}y`] - reaction.jy));
      const sign = peer.product === drag.isProduct ? 1 : -1;
      peer.participant[`${peerKey}x`] = reaction.jx + dx / length * distance * sign;
      peer.participant[`${peerKey}y`] = reaction.jy + dy / length * distance * sign;
    });
  } else {
    drag.participant[`${key}x`] = drag.x + point.x - drag.start.x;
    drag.participant[`${key}y`] = drag.y + point.y - drag.start.y;
  }
}

function makeReactionControls(reaction) {
  [...reaction.reactants, ...reaction.products].forEach((participant, index) => {
    Object.assign(participant, defaultControls(reaction, participant, index >= reaction.reactants.length), { ctrlSet: true });
  });
}

function renameSpecies(species, nextIdValue) {
  if (nextIdValue === species.id) return;
  if (!/^[A-Za-z_]\w*$/.test(nextIdValue) || speciesById(nextIdValue)
      || model.parameters.some((parameter) => parameter.variable === nextIdValue)) {
    status.textContent = "Choose a unique species ID using letters, digits and underscores, starting with a letter or underscore.";
    return;
  }
  const oldId = species.id;
  species.id = nextIdValue;
  model.species.filter((item) => item.aliasOf === oldId).forEach((item) => { item.aliasOf = nextIdValue; });
  model.reactions.forEach((reaction) => {
    [...reaction.reactants, ...reaction.products, ...(reaction.modifiers ?? [])].forEach((participant) => {
      if (participant.id === oldId) participant.id = nextIdValue;
    });
    if (reaction.kinetics?.substrate === oldId) reaction.kinetics.substrate = nextIdValue;
    reaction.kineticLaw = (reaction.kineticLaw ?? "").replace(/[A-Za-z_]\w*/g, (id) => id === oldId ? nextIdValue : id);
  });
  selection.species.delete(oldId);
  selection.species.add(nextIdValue);
}

function renameReaction(reaction, id) {
  if (id === reaction.id) return;
  if (!/^[A-Za-z_]\w*$/.test(id) || reactionById(id)) {
    status.textContent = "Choose a unique reaction ID using letters, digits and underscores, starting with a letter or underscore.";
    return;
  }
  selection.reactions.delete(reaction.id);
  reaction.id = id;
  selection.reactions.add(id);
}

function deleteSelection() {
  if (!selection.species.size && !selection.reactions.size) return;
  commit();
  const removed = new Set(selection.species);
  const previousReactions = new Set(model.reactions.map(reaction => reaction.id));
  const primaryRemoved = new Set(model.species.filter((species) => removed.has(species.id) && !species.aliasOf).map((species) => species.id));
  model.species.filter((species) => species.aliasOf && primaryRemoved.has(species.aliasOf)).forEach((species) => removed.add(species.id));
  model.species = model.species.filter((species) => !removed.has(species.id));
  model.reactions = model.reactions.filter((reaction) => !selection.reactions.has(reaction.id) && ![...reaction.reactants, ...reaction.products, ...(reaction.modifiers ?? [])].some((participant) => removed.has(participant.id)));
  const retainedReactions = new Set(model.reactions.map(reaction => reaction.id));
  if (model.annotations) model.annotations = model.annotations.filter(annotation => !removed.has(annotation.target)
    && (!previousReactions.has(annotation.target) || retainedReactions.has(annotation.target)));
  clearSelection();
  render();
}

function createAlias() {
  const primary = selectedSpecies().find((species) => !species.aliasOf);
  if (!primary) {
    status.textContent = "Select a primary species to create an alias.";
    return;
  }
  commit();
  const id = `${primary.id}_alias${model.species.filter((species) => species.aliasOf === primary.id).length + 1}`;
  model.species.push({ ...deepCopy(primary), id, x: primary.x + 42, y: primary.y + 42, aliasOf: primary.id, isLocked: false });
  clearSelection();
  selection.species.add(id);
  render();
}

function makeBezier() {
  const reactions = selectedReactions();
  if (!reactions.length) {
    status.textContent = "Select one or more reactions first.";
    return;
  }
  commit();
  reactions.forEach((reaction) => {
    const alreadyBezier = reaction.isBezier;
    reaction.isBezier = true;
    reaction.isLinear = false;
    if (!alreadyBezier) {
      reaction.isJunctionSmooth = true;
      applySmoothControls(reaction);
    } else {
      [...reaction.reactants, ...reaction.products].forEach((participant, index) => {
        if (!participant.ctrlSet) Object.assign(participant, defaultControls(reaction, participant, index >= reaction.reactants.length), { ctrlSet: true });
      });
    }
  });
  render();
  status.textContent = "Drag the straight direction handles to adjust curve direction and tension. Smooth junction keeps their tangents aligned.";
}

function smoothJunction() {
  const reactions = selectedReactions().filter((reaction) => reaction.isBezier);
  if (!reactions.length) {
    status.textContent = "Select a Bezier reaction, or use Set Bezier first.";
    return;
  }
  commit();
  reactions.forEach((reaction) => {
    reaction.isJunctionSmooth = !reaction.isJunctionSmooth;
    if (reaction.isJunctionSmooth) applySmoothControls(reaction);
  });
  render();
}

function makeNice() {
  const reactions = selectedReactions();
  if (!reactions.length) {
    status.textContent = "Select one or more reactions to make nice.";
    return;
  }
  commit();
  reactions.forEach((reaction) => {
    reaction.isBezier = true;
    reaction.isLinear = false;
    niceReactionControls(reaction);
  });
  render();
}

function makeStraight() {
  const reactions = selectedReactions();
  if (!reactions.length) {
    status.textContent = "Select one or more reactions to straighten.";
    return;
  }
  commit();
  reactions.forEach((reaction) => {
    reaction.isBezier = false;
    reaction.isLinear = true;
    reaction.isJunctionSmooth = false;
    positionJunction(reaction);
  });
  render();
}

function generateRandomNetwork(speciesCount, reactionCount) {
  commit();
  model = emptyModel();
  model.modelName = "Random network";
  model.species = Array.from({ length: speciesCount }, (_, index) => ({
    id: `S${index + 1}`, x: 100 + (index % 5) * 160, y: 100 + Math.floor(index / 5) * 140, w: 100, h: 42, initialValue: 1 + Math.random() * 4, isBoundary: false, isConstant: false, isLocked: false,
  }));
  model.parameters = Array.from({ length: reactionCount }, (_, index) => ({ variable: `k${index + 1}`, expression: "0.1" }));
  const pick = (excluded) => {
    const index = Math.floor(Math.random() * (speciesCount - 1));
    return index >= excluded ? index + 1 : index;
  };
  model.reactions = Array.from({ length: reactionCount }, (_, index) => {
    const backbone = index < speciesCount - 1;
    const reactantIndex = backbone ? index : Math.floor(Math.random() * speciesCount);
    const productIndex = backbone ? index + 1 : pick(reactantIndex);
    const reactants = [{ id: model.species[reactantIndex].id, stoichiometry: 1 }];
    const products = [{ id: model.species[productIndex].id, stoichiometry: 1 }];
    const roll = Math.random();
    if (!backbone && roll < 0.2) reactants.push({ id: model.species[pick(reactantIndex)].id, stoichiometry: 1 });
    else if (!backbone && roll < 0.4) products.push({ id: model.species[pick(productIndex)].id, stoichiometry: 1 });
    const participants = [...reactants, ...products].map((item) => speciesById(item.id));
    const junction = centroid(participants);
    const reaction = {
      id: `R${index + 1}`, jx: junction.x, jy: junction.y,
      kineticLaw: `k${index + 1}*${reactants.map((item) => item.id).join("*")}`,
      kinetics: { parameters: { k: `k${index + 1}` } },
      isReversible: false, isLinear: true, isBezier: false, isJunctionSmooth: false, reactants, products, modifiers: [],
    };
    applyRateLaw(reaction, defaultRateLaw(reaction));
    return reaction;
  });
  clearSelection();
  setMode("select");
  forceLayout(800);
  fitView();
  render();
  status.textContent = `Created a connected network with ${speciesCount} species and ${reactionCount} reactions.`;
}

function forceLayout(iterations) {
  const nodes = model.species.filter((item) => !item.aliasOf).map((item) => ({
    item, x: item.x, y: item.y, width: item.w, height: item.h + 28, free: !item.isLocked, mass: 1,
  }));
  const byId = new Map(nodes.map((node) => [node.item.id, node]));
  const springs = [];
  model.reactions.forEach((reaction) => {
    const junction = { item: reaction, x: reaction.jx, y: reaction.jy, width: 14, height: 14, free: true, mass: 1 };
    nodes.push(junction);
    const participants = [...reaction.reactants, ...reaction.products, ...(reaction.modifiers ?? [])];
    const unique = new Set(participants.map((participant) => {
      const species = speciesById(participant.id);
      return species ? byId.get(primarySpecies(species).id) : undefined;
    }).filter(Boolean));
    junction.mass += unique.size;
    unique.forEach((node) => { node.mass += 1; springs.push([node, junction]); });
  });
  if (!nodes.length) return;
  const center = centroid(nodes);
  const original = new Map(model.species.map((species) => [species.id, { x: species.x, y: species.y }]));
  const diagonal = Math.hypot(
    Math.max(...nodes.map((node) => node.x)) - Math.min(...nodes.map((node) => node.x)),
    Math.max(...nodes.map((node) => node.y)) - Math.min(...nodes.map((node) => node.y)),
  );
  let speed = Math.max(12, diagonal * 0.05);
  for (let iteration = 0; iteration < iterations; iteration += 1) {
    nodes.forEach((node) => { node.fx = 0; node.fy = 0; });
    for (let i = 0; i < nodes.length; i += 1) {
      for (let j = i + 1; j < nodes.length; j += 1) {
        const a = nodes[i], b = nodes[j];
        let dx = a.x - b.x, dy = a.y - b.y;
        if (Math.hypot(dx, dy) < 0.01) {
          const angle = (i * 31 + j * 17) * 2.399963;
          dx = Math.cos(angle);
          dy = Math.sin(angle);
        }
        const distance = Math.max(1, Math.hypot(dx, dy));
        const force = 8000 * a.mass * b.mass / (distance * distance);
        let fx = dx / distance * force, fy = dy / distance * force;
        const overlapX = (a.width + b.width) / 2 + 24 - Math.abs(dx);
        const overlapY = (a.height + b.height) / 2 + 24 - Math.abs(dy);
        if (overlapX > 0 && overlapY > 0) {
          if (overlapX < overlapY) fx += Math.sign(dx || 1) * overlapX;
          else fy += Math.sign(dy || 1) * overlapY;
        }
        a.fx += fx; a.fy += fy;
        b.fx -= fx; b.fy -= fy;
      }
    }
    springs.forEach(([node, junction]) => {
      const fx = (junction.x - node.x) * 0.02;
      const fy = (junction.y - node.y) * 0.02;
      node.fx += fx; node.fy += fy;
      junction.fx -= fx; junction.fy -= fy;
    });
    nodes.forEach((node) => {
      if (!node.free) return;
      node.fx += (center.x - node.x) * 0.003 * node.mass;
      node.fy += (center.y - node.y) * 0.003 * node.mass;
      const scale = Math.min(1, speed / (Math.hypot(node.fx, node.fy) || 1));
      node.x += node.fx * scale;
      node.y += node.fy * scale;
    });
    speed = Math.max(0.15, speed * 0.99);
  }
  const hasLocked = nodes.some((node) => !node.free);
  const shift = hasLocked ? { x: 0, y: 0 } : centroid(nodes);
  nodes.forEach((node) => {
    if (!node.free) return;
    const x = node.x + (hasLocked ? 0 : center.x - shift.x);
    const y = node.y + (hasLocked ? 0 : center.y - shift.y);
    if ("jx" in node.item) Object.assign(node.item, { jx: x, jy: y });
    else Object.assign(node.item, { x, y });
  });
  model.species.filter((species) => species.aliasOf && !species.isLocked).forEach((alias) => {
    const primary = primarySpecies(alias);
    const before = original.get(primary.id);
    if (before) {
      alias.x += primary.x - before.x;
      alias.y += primary.y - before.y;
    }
  });
  model.reactions.forEach((reaction) => {
    if (reaction.isBezier) niceReactionControls(reaction);
  });
  if (!hasLocked) {
    const finalCenter = centroid(nodes.map((node) => "jx" in node.item ? { x: node.item.jx, y: node.item.jy } : node.item));
    const dx = center.x - finalCenter.x, dy = center.y - finalCenter.y;
    model.species.forEach((species) => {
      if (!species.isLocked) { species.x += dx; species.y += dy; }
    });
    model.reactions.forEach((reaction) => {
      reaction.jx += dx; reaction.jy += dy;
      [...reaction.reactants, ...reaction.products].filter((participant) => participant.ctrlSet).forEach((participant) => {
        participant.ctrl1x += dx; participant.ctrl1y += dy;
        participant.ctrl2x += dx; participant.ctrl2y += dy;
      });
    });
  }
}

function align(modeName) {
  const items = selectedSpecies();
  if (items.length < 2) return;
  commit();
  if (modeName.includes("horizontal")) {
    items.sort((a, b) => a.x - b.x).forEach((item, index) => { item.x = items[0].x + index * (items.at(-1).x - items[0].x) / (items.length - 1); });
  } else if (modeName.includes("vertical")) {
    items.sort((a, b) => a.y - b.y).forEach((item, index) => { item.y = items[0].y + index * (items.at(-1).y - items[0].y) / (items.length - 1); });
  } else {
    const axis = ["left", "center", "right"].includes(modeName) ? "x" : "y";
    const value = modeName === "left" || modeName === "top"
      ? Math.min(...items.map((item) => item[axis]))
      : modeName === "right" || modeName === "bottom"
        ? Math.max(...items.map((item) => item[axis]))
        : items.reduce((sum, item) => sum + item[axis], 0) / items.length;
    items.forEach((item) => { item[axis] = value; });
  }
  render();
}

function toggleLock() {
  const items = selectedSpecies();
  if (!items.length) return;
  commit();
  const lock = !items.every((item) => item.isLocked);
  items.forEach((item) => { item.isLocked = lock; });
  render();
}

  function normalized(value) {
    if (!Array.isArray(value.species) || !Array.isArray(value.reactions)) throw new Error("Not a PathwayDesigner model.");
    model = { ...emptyModel(), ...deepCopy(value) };
    model.species.forEach((s) => {
      s.w ??= 100; s.h ??= 42; s.x ??= 0; s.y ??= 0; s.initialValue ??= 0; s.style ??= {};
      s.style.shape ??= "rounded"; s.style.labelColor ??= "#172033"; s.style.borderWidth ??= 1.8; s.type ??= "metabolite";
      if (!s.aliasOf) speciesColor(s);
    });
    const colors = new Set();
    model.species.filter(s => !s.aliasOf).forEach(s => {
      if (colors.has(speciesColor(s))) { delete s.displayColor; speciesColor(s); }
      colors.add(speciesColor(s));
    });
    model.reactions.forEach((r) => {
      r.reactants ??= []; r.products ??= []; r.modifiers ??= []; r.style ??= {};
      r.style.lineWidth ??= 2; r.style.lineStyle ??= "solid"; r.style.junctionShape ??= "circle";
      [...r.reactants, ...r.products].forEach(p => { p.stoichiometry ??= 1; });
      r.modifiers.forEach(p => { p.K ??= 1; p.n ??= 1; });
      const law = reactionRateLaw(r);
      if (law && isRateLawAllowed(r, law.id) && law.constants.every(key => typeof r.kinetics.parameters?.[key] === "string")
          && (!law.substrate || typeof r.kinetics.substrate === "string")) r.kineticLaw = rateExpression(r);
    });
    return model;
  }

  function scene() {
    const nodes = model.species.map((s) => ({
      ...s, primaryId: primarySpecies(s).id, name: speciesName(s), color: speciesColor(s),
      initialValue: primarySpecies(s).initialValue ?? 0, shape: s.style?.shape || "rounded",
      isBoundary: !!primarySpecies(s).isBoundary,
      borderDashed: !!(primarySpecies(s).isBoundary || s.isLocked || s.aliasOf),
    }));
    const legs = [], handles = [], junctions = [], regulators = [];
    model.reactions.forEach((r) => {
      for (const [role, product] of [["reactants", false], ["products", true]]) {
        r[role].forEach((p, index) => {
          const path = participantPath(r, p, product);
          if (!path) return;
          const numbers = path.match(/-?\d+(?:\.\d+)?(?:e[+-]?\d+)?/gi).map(Number);
          const points = [];
          if (r.isBezier) {
            const cubic = Array.from({ length: 4 }, (_, i) => ({ x: numbers[i * 2], y: numbers[i * 2 + 1] }));
            for (let i = 0; i <= 64; i++) { const q = bezierPoint(cubic, i / 64); points.push([q.x, q.y]); }
          } else points.push([numbers[0], numbers[1]], [numbers[2], numbers[3]]);
          legs.push({ id: r.id, color: reactionColor(r), width: r.style?.lineWidth || 2, style: r.style?.lineStyle || "solid", product, reverse: r.isReversible && !product, points });
          if (r.isBezier) {
            const controls = p.ctrlSet ? p : defaultControls(r, p, product);
            const node = speciesById(p.id);
            handles.push(
              { id: r.id, role, index, handle: "first", x: controls.ctrl1x, y: controls.ctrl1y, anchor: product ? [r.jx, r.jy] : [node.x, node.y] },
              { id: r.id, role, index, handle: "second", x: controls.ctrl2x, y: controls.ctrl2y, anchor: product ? [node.x, node.y] : [r.jx, r.jy] },
            );
          }
        });
      }
      junctions.push({ id: r.id, x: r.jx, y: r.jy, color: reactionColor(r), junctionColor: color(r.style?.junctionColor, reactionColor(r)), visible: r.style?.junctionVisible !== false, shape: r.style?.junctionShape || "circle", annotation: reactionAnnotation(r).lines, constants: reactionConstants(r), allowed: allowedRateLaws(r), topology: reactionTopology(r).label });
      r.modifiers.forEach((p) => {
        const s = speciesById(p.id);
        if (!s) return;
        const kind = p.kind || "modifier";
        let start = [s.x, s.y], end = [r.jx, r.jy];
        if (kind === "inhibition") {
          const dx = r.jx - s.x, dy = r.jy - s.y, length = Math.hypot(dx, dy);
          const ux = length > 0 ? dx / length : 1, uy = length > 0 ? dy / length : 0;
          const junctionClearance = 18;
          end = [r.jx - ux * junctionClearance, r.jy - uy * junctionClearance];
          if (length <= junctionClearance) start = [end[0] - ux, end[1] - uy];
        }
        regulators.push({ id: r.id, kind, points: [start, end] });
      });
    });
    let generated;
    try {
      const system = root.BioSimulation.compile(model);
      generated = { valid: true, equations: [...system.reactions.map((r) => `v_${r.id} = ${r.text}`), "", ...system.equations].join("\n"), matrix: system.matrix, species: system.species.map((s) => s.id), reactions: system.reactions.map((r) => r.id), warnings: system.warnings };
    } catch (error) { generated = { valid: false, equations: error.message }; }
    return { nodes, legs, handles, junctions, regulators, generated, polygons: shapePolygons };
  }

  function execute(action, data) {
    normalized(data.model);
    selection = { species: new Set(data.species || []), reactions: new Set(data.reactions || []) };
    status.textContent = "";
    switch (action) {
      case "new": model = emptyModel(); clearSelection(); break;
      case "delete": deleteSelection(); break;
      case "alias": createAlias(); break;
      case "lock": toggleLock(); break;
      case "bezier": makeBezier(); break;
      case "smooth": smoothJunction(); break;
      case "nice": makeNice(); break;
      case "straight": makeStraight(); break;
      case "layout": forceLayout(800); break;
      case "random": generateRandomNetwork(data.count, data.reactionCount); break;
      case "align": align(data.alignment); break;
      case "rate": applyRateLaw(reactionById(data.id), data.type); break;
      case "rename-species": renameSpecies(speciesById(data.id), data.value); break;
      case "rename-reaction": renameReaction(reactionById(data.id), data.value); break;
      case "add-species": {
        const id = nextId("S");
        model.species.push({ id, x: data.x, y: data.y, w: 100, h: 42, initialValue: 0, style: {} });
        clearSelection(); selection.species.add(id);
        break;
      }
      case "add-reaction": {
        const [a, b] = data.roles;
        const participants = data.ids.map((id) => primarySpecies(speciesById(id)).id);
        const r = { id: nextId("R"), reactants: participants.slice(0, a).map((id) => ({ id, stoichiometry: 1 })), products: participants.slice(a, a + b).map((id) => ({ id, stoichiometry: 1 })), modifiers: [], isLinear: true };
        const center = centroid(participants.map(speciesById)); r.jx = center.x; r.jy = center.y;
        applyRateLaw(r, defaultRateLaw(r)); model.reactions.push(r);
        clearSelection(); selection.reactions.add(r.id);
        break;
      }
      case "move": {
        const moving = new Set(selectedSpecies().filter((s) => !s.isLocked).map((s) => s.id));
        drag = {
          start: { x: 0, y: 0 }, moving,
          positions: model.species.filter((s) => moving.has(s.id)).map((s) => ({ id: s.id, x: s.x, y: s.y })),
          reactions: model.reactions.map((r) => {
            const ids = [...r.reactants, ...r.products].map((p) => p.id);
            return { ...deepCopy(r), moveJunction: selection.reactions.has(r.id) || (ids.length > 0 && ids.every((id) => moving.has(id))) };
          }),
        };
        let dx = data.dx, dy = data.dy;
        if (Number.isFinite(data.gridSize) && data.gridSize > 0) {
          const junctions = drag.reactions.filter((r) => r.moveJunction)
            .map((r) => ({ id: r.id, x: r.jx, y: r.jy }));
          const anchor = (data.anchor?.kind === "species"
            ? drag.positions.find((p) => p.id === data.anchor.id)
            : data.anchor?.kind === "reaction"
              ? junctions.find((r) => r.id === data.anchor.id)
              : null) ?? drag.positions[0] ?? junctions[0];
          if (anchor) {
            dx = Math.round((anchor.x + dx) / data.gridSize) * data.gridSize - anchor.x;
            dy = Math.round((anchor.y + dy) / data.gridSize) * data.gridSize - anchor.y;
          }
        }
        moveSelection({ x: dx, y: dy });
        break;
      }
      case "control": {
        const r = reactionById(data.id), p = r[data.role][data.index], product = data.role === "products";
        const controls = p.ctrlSet ? p : defaultControls(r, p, product);
        drag = {
          reactionId: r.id, participant: p, isProduct: product, handle: data.handle, start: { x: 0, y: 0 },
          x: controls[data.handle === "first" ? "ctrl1x" : "ctrl2x"], y: controls[data.handle === "first" ? "ctrl1y" : "ctrl2y"],
          peers: [...r.reactants.map((p) => ({ participant: p, product: false })), ...r.products.map((p) => ({ participant: p, product: true }))].map((peer) => ({ ...peer, controls: { ...(peer.participant.ctrlSet ? peer.participant : defaultControls(r, peer.participant, peer.product)) } })),
        };
        moveControlHandle({ x: data.dx, y: data.dy });
        break;
      }
    }
    normalized(model);
    return { model, scene: scene(), species: [...selection.species], reactions: [...selection.reactions], message: status.textContent };
  }

  const api = { execute };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.PathwayEditor = api;
})(typeof globalThis !== "undefined" ? globalThis : this);
