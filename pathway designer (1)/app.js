const svgNs = "http://www.w3.org/2000/svg";
const canvas = document.querySelector("#canvas");
const world = document.querySelector("#world");
const rubberBand = document.querySelector("#rubber-band");
const status = document.querySelector("#status");
const properties = document.querySelector("#properties");
const antimonyPanel = document.querySelector("#antimony-panel");
const antimonyInput = document.querySelector("#antimony");
const contextMenu = document.querySelector("#context-menu");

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

let wasm;
let model = emptyModel();
let mode = "select";
let template;
let pendingParticipants = [];
let selection = { species: new Set(), reactions: new Set() };
let camera = { x: 0, y: 0, zoom: 1 };
let drag;
let history = [];
let future = [];
let contextTarget;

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

function commit() {
  history.push(deepCopy(model));
  if (history.length > 100) history.shift();
  future = [];
  updateUndoButtons();
}

function updateUndoButtons() {
  document.querySelector("#undo").disabled = history.length === 0;
  document.querySelector("#redo").disabled = future.length === 0;
}

function svg(name, attributes = {}) {
  const element = document.createElementNS(svgNs, name);
  Object.entries(attributes).forEach(([key, value]) => element.setAttribute(key, value));
  return element;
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

function rateLawEquation(reaction) {
  const law = reactionRateLaw(reaction);
  if (!law) return "Custom expression; referenced constants are listed below.";
  const substrate = `[${reaction.kinetics.substrate}]`;
  const product = (participants) => participants.map((participant) => {
    const species = speciesById(participant.id);
    const id = species ? displayName(species) : participant.id;
    return `[${id}]${participant.stoichiometry && participant.stoichiometry !== 1 ? `^${participant.stoichiometry}` : ""}`;
  }).join(" ") || "1";
  switch (law.id) {
    case "constant": return "v = k";
    case "first-order": return `v = k ${substrate}`;
    case "mass-action": return `v = k ${product(reaction.reactants)}`;
    case "reversible-mass-action": return `v = kf ${product(reaction.reactants)} - kr ${product(reaction.products)}`;
    case "michaelis-menten": return `v = Vmax ${substrate} / (Km + ${substrate})`;
    case "hill": return `v = Vmax ${substrate}^n / (K^n + ${substrate}^n)`;
    default: throw new Error(`Unknown rate law: ${reaction.kinetics.type}`);
  }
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

const speciesPalette = ["#2563eb", "#dc2626", "#059669", "#9333ea", "#d97706", "#0891b2", "#db2777", "#4f46e5", "#65a30d", "#a16207"];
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

function concentrationText(species) {
  return `[${displayName(species)}] = ${displayValue(primarySpecies(species).initialValue ?? 0)}`;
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

function selectSpecies(id, additive = false) {
  if (!additive) clearSelection();
  if (additive && selection.species.has(id)) selection.species.delete(id);
  else selection.species.add(id);
}

function selectReaction(id, additive = false) {
  if (!additive) clearSelection();
  if (additive && selection.reactions.has(id)) selection.reactions.delete(id);
  else selection.reactions.add(id);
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

function worldPoint(event) {
  const point = new DOMPoint(event.clientX, event.clientY).matrixTransform(canvas.getScreenCTM().inverse());
  const screenX = point.x;
  const screenY = point.y;
  return { x: (screenX - camera.x) / camera.zoom, y: (screenY - camera.y) / camera.zoom, screenX, screenY };
}

function setMode(nextMode) {
  mode = nextMode;
  pendingParticipants = [];
  template = {
    "uni-uni": [1, 1],
    "uni-bi": [1, 2],
    "bi-uni": [2, 1],
    "bi-bi": [2, 2],
  }[mode];
  document.querySelectorAll("[data-mode]").forEach((button) => button.classList.toggle("is-active", button.dataset.mode === mode));
  status.textContent = template
    ? `Select ${template[0]} reactant${template[0] === 1 ? "" : "s"}, then ${template[1]} product${template[1] === 1 ? "" : "s"}.`
    : mode === "species"
      ? "Click the canvas to add a species."
      : "Select, move, pan, or zoom the diagram.";
}

function updateCamera() {
  world.setAttribute("transform", `translate(${camera.x} ${camera.y}) scale(${camera.zoom})`);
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

function reactionMarker(lineColor, reverse = false) {
  const definitions = document.querySelector("#reaction-markers");
  const id = `arrow-${lineColor.slice(1)}${reverse ? "-reverse" : ""}`;
  if (!definitions.querySelector(`#${id}`)) {
    const marker = svg("marker", {
      id, viewBox: "0 0 10 8", markerWidth: 12, markerHeight: 10,
      refX: reverse ? 0 : 10, refY: 4, orient: "auto", markerUnits: "userSpaceOnUse",
    });
    marker.append(svg("path", { d: reverse ? "M 10 0 L 0 4 L 10 8 z" : "M 0 0 L 10 4 L 0 8 z", fill: lineColor }));
    definitions.append(marker);
  }
  return `url(#${id})`;
}

function regulationMarker(kind) {
  const definitions = document.querySelector("#reaction-markers");
  const id = `regulator-${kind}`;
  if (!definitions.querySelector(`#${id}`)) {
    const marker = svg("marker", { id, viewBox: "0 0 12 12", markerWidth: 14, markerHeight: 14, refX: 10, refY: 6, orient: "auto", markerUnits: "userSpaceOnUse" });
    marker.append(svg("path", kind === "inhibition"
      ? { d: "M 10 1 L 10 11", stroke: "#b91c1c", "stroke-width": 2.5 }
      : { d: "M 1 1 L 10 6 L 1 11", stroke: "#15803d", fill: "none", "stroke-width": 2 }));
    definitions.append(marker);
  }
  return `url(#${id})`;
}

function renderReaction(reaction) {
  const isSelected = selection.reactions.has(reaction.id);
  const style = reaction.style ?? {};
  const lineColor = reactionColor(reaction);
  const lineWidth = style.lineWidth || 2;
  const legs = [
    ...reaction.reactants.map((participant) => [participant, false]),
    ...reaction.products.map((participant) => [participant, true]),
  ];
  legs.forEach(([participant, isProduct]) => {
    const pathData = participantPath(reaction, participant, isProduct);
    if (!pathData) return;
    const path = svg("path", {
      d: pathData,
      class: `reaction-leg${isSelected ? " is-selected" : ""}`,
      fill: "none",
      stroke: lineColor,
      "stroke-width": isSelected ? Math.max(3.5, lineWidth + 1.5) : lineWidth,
      "data-reaction": reaction.id,
      "data-product": String(isProduct),
      "data-base-width": isSelected ? Math.max(3.5, lineWidth + 1.5) : lineWidth,
    });
    if (isProduct) path.setAttribute("marker-end", reactionMarker(lineColor));
    if (style.lineStyle === "dashed") path.setAttribute("stroke-dasharray", "10 6");
    if (style.lineStyle === "dotted") path.setAttribute("stroke-dasharray", "2 5");
    if (reaction.isReversible && !isProduct) path.setAttribute("marker-start", reactionMarker(lineColor, true));
    path.append(svg("title"));
    path.firstChild.textContent = `${reaction.id}: ${reaction.kineticLaw || "No rate law"}`;
    path.addEventListener("pointerdown", (event) => {
      startItemInteraction(event, "reactions", reaction.id);
    });
    path.addEventListener("contextmenu", (event) => openContextMenu(event, { type: "reaction", id: reaction.id }));
    world.append(path);
  });
  (reaction.modifiers ?? []).forEach((participant) => {
    const node = speciesById(participant.id);
    if (!node) return;
    const kind = participant.kind || "modifier";
    const path = svg("path", {
      d: `M ${node.x} ${node.y} L ${reaction.jx} ${reaction.jy}`,
      class: `modifier-leg regulation-${kind}`, fill: "none",
      stroke: kind === "inhibition" ? "#b91c1c" : kind === "activation" ? "#15803d" : "#6b4934",
      "stroke-width": 2, "stroke-dasharray": kind === "activation" ? "5 3" : kind === "inhibition" ? "none" : "6 4",
    });
    if (kind !== "modifier") path.setAttribute("marker-end", regulationMarker(kind));
    const title = svg("title");
    title.textContent = `${speciesName(node)}: ${kind}${kind !== "modifier" ? ` (K=${participant.K ?? 1}, n=${participant.n ?? 1})` : " (visual only)"}`;
    path.append(title);
    world.append(path);
  });
  if (style.junctionVisible !== false) {
    const junctionColor = color(style.junctionColor, lineColor);
    const junction = junctionShape(style.junctionShape, reaction.jx, reaction.jy, junctionColor, isSelected);
    junction.addEventListener("pointerdown", (event) => startJunctionDrag(event, reaction));
    junction.addEventListener("contextmenu", (event) => openContextMenu(event, { type: "reaction", id: reaction.id }));
    world.append(junction);
  }
  const annotation = reactionAnnotation(reaction);
  const label = svg("text", {
    x: annotation.x, y: annotation.y, class: "reaction-constants",
    "font-size": 11, fill: lineColor, "data-reaction": reaction.id,
  });
  annotation.lines.forEach((line, index) => {
    const span = svg("tspan", { x: annotation.x, dy: index ? 14 : 0 });
    span.textContent = line;
    label.append(span);
  });
  label.addEventListener("pointerdown", (event) => startItemInteraction(event, "reactions", reaction.id));
  world.append(label);
  const flux = svg("text", { x: reaction.jx + 14, y: annotation.y + annotation.lines.length * 14, class: "reaction-flux", "font-size": 11, fill: lineColor, "data-reaction": reaction.id });
  world.append(flux);
}

function renderReactionControls(reaction) {
  if (!reaction.isBezier) return;
  for (const [participants, isProduct] of [[reaction.reactants, false], [reaction.products, true]]) {
    participants.forEach((participant) => {
      const node = speciesById(participant.id);
      if (!node) return;
      const controls = participant.ctrlSet ? participant : defaultControls(reaction, participant, isProduct);
      const source = isProduct ? { x: reaction.jx, y: reaction.jy } : { x: node.x, y: node.y };
      const target = isProduct ? { x: node.x, y: node.y } : { x: reaction.jx, y: reaction.jy };
      [[controls.ctrl1x, controls.ctrl1y, "first", source], [controls.ctrl2x, controls.ctrl2y, "second", target]].forEach(([x, y, handle, anchor]) => {
        const inner = isProduct ? handle === "first" : handle === "second";
        const smooth = inner && reaction.isJunctionSmooth;
        const guide = svg("line", {
          x1: anchor.x, y1: anchor.y, x2: x, y2: y,
          class: `control-guide${smooth ? " is-smooth" : ""}`,
          "vector-effect": "non-scaling-stroke",
        });
        const control = svg("circle", {
          cx: x, cy: y, r: 6, class: `control-handle${smooth ? " is-smooth" : ""}`,
          "data-reaction": reaction.id, "data-species": participant.id, "data-handle": handle,
        });
        const title = svg("title");
        title.textContent = `${reaction.id}: ${inner ? "junction" : participant.id} direction / tension. Drag to rotate or lengthen.${smooth ? " Junction handles stay aligned." : ""}`;
        control.append(title);
        control.addEventListener("pointerdown", (event) => startControlDrag(event, reaction, participant, isProduct, handle));
        world.append(guide, control);
      });
    });
  }
}

function renderSpecies(species) {
  const isSelected = selection.species.has(species.id);
  const style = species.style ?? {};
  const group = svg("g", {
    class: `species${isSelected ? " is-selected" : ""}${species.aliasOf ? " is-alias" : ""}${species.isLocked ? " is-locked" : ""}`,
    transform: `translate(${species.x - species.w / 2} ${species.y - species.h / 2})`,
    "data-species": species.id,
  });
  const displayColor = speciesColor(species);
  const shape = speciesShape(style.shape, species.w, species.h, "#fff", displayColor, style.borderWidth || 1.8);
  const clipId = `species-fill-${model.species.indexOf(species)}`;
  const clip = svg("clipPath", { id: clipId });
  const clipShape = speciesShape(style.shape, species.w, species.h, "#fff", "none", 0);
  clipShape.removeAttribute("class");
  clip.append(clipShape);
  const fillShape = svg("rect", {
    x: 0, y: 0, width: species.w, height: species.h, fill: displayColor,
    opacity: 0.16, "clip-path": `url(#${clipId})`, class: "concentration-fill", "pointer-events": "none",
  });
  const text = svg("text", { x: species.w / 2, y: species.h / 2, fill: color(style.labelColor, "#172033"), "font-size": style.fontSize || 15 });
  text.textContent = `${species.aliasOf ? "↳ " : ""}${speciesName(species)}`;
  const title = svg("title");
  title.textContent = `${displayName(species)}: ${primarySpecies(species).initialValue ?? 0}${species.isLocked ? " (locked)" : ""}`;
  const concentration = svg("text", {
    x: species.w / 2, y: species.h + 14, class: "species-concentration", "font-size": 11,
    fill: color(style.labelColor, "#40516a"), "text-anchor": "middle",
  });
  concentration.textContent = concentrationText(species);
  group.append(title, clip, shape, fillShape, text, concentration);
  group.addEventListener("pointerdown", (event) => startSpeciesInteraction(event, species));
  group.addEventListener("contextmenu", (event) => openContextMenu(event, { type: "species", id: species.id }));
  world.append(group);
}

function junctionShape(shape, x, y, fill, isSelected) {
  const attributes = { class: `junction${isSelected ? " is-selected" : ""}`, fill };
  if (shape === "square") return svg("rect", { ...attributes, x: x - 6, y: y - 6, width: 12, height: 12, rx: 1 });
  if (shape === "diamond") return svg("polygon", { ...attributes, points: `${x},${y - 8} ${x + 8},${y} ${x},${y + 8} ${x - 8},${y}` });
  return svg("circle", { ...attributes, cx: x, cy: y, r: 6 });
}

function speciesShape(shape, width, height, fill, stroke, strokeWidth) {
  const attributes = { class: "node-shape", fill, stroke, "stroke-width": strokeWidth };
  if (shape === "ellipse") return svg("ellipse", { ...attributes, cx: width / 2, cy: height / 2, rx: width / 2, ry: height / 2 });
  if (shape === "circle") return svg("circle", { ...attributes, cx: width / 2, cy: height / 2, r: Math.min(width, height) / 2 });
  if (shapePolygons[shape]) return svg("polygon", { ...attributes, points: shapePolygons[shape].map(([x, y]) => `${x * width},${y * height}`).join(" ") });
  const radius = shape === "rectangle" ? 0 : shape === "capsule" ? Math.min(width, height) / 2 : 8;
  return svg("rect", { ...attributes, width, height, rx: radius, ry: radius });
}

function render(updateProperties = true) {
  const usedColors = new Set();
  model.species.filter((node) => !node.aliasOf).forEach((node) => {
    let displayColor = speciesColor(node);
    if (usedColors.has(displayColor)) {
      let index = usedColors.size;
      do { node.displayColor = hslSpeciesColor(index++); displayColor = speciesColor(node); } while (usedColors.has(displayColor));
    }
    usedColors.add(displayColor);
  });
  world.replaceChildren();
  document.querySelector("#reaction-markers").replaceChildren();
  updateCamera();
  model.reactions.forEach(renderReaction);
  model.species.forEach(renderSpecies);
  selectedReactions().forEach(renderReactionControls);
  document.querySelector("#species-count").textContent = model.species.length;
  document.querySelector("#reaction-count").textContent = model.reactions.length;
  document.querySelector("#parameter-count").textContent = model.parameters.length;
  if (updateProperties) renderProperties();
  updateUndoButtons();
  const reactions = selectedReactions();
  document.querySelectorAll('[data-action="smooth"]').forEach((button) => {
    button.setAttribute("aria-pressed", String(reactions.length > 0 && reactions.every((reaction) => reaction.isBezier && reaction.isJunctionSmooth)));
  });
  if (typeof SimulationUI !== "undefined") SimulationUI.sync();
}

function startSpeciesInteraction(event, species) {
  if (event.button !== 0) return;
  event.stopPropagation();
  hideContextMenu();
  if (template) {
    addTemplateParticipant(species);
    return;
  }
  startItemInteraction(event, "species", species.id);
}

function isAdditive(event) {
  return event.shiftKey || event.ctrlKey || event.metaKey;
}

function startItemInteraction(event, type, id) {
  if (event.button !== 0 || mode !== "select") return;
  event.stopPropagation();
  hideContextMenu();
  if (isAdditive(event)) {
    if (selection[type].has(id)) selection[type].delete(id);
    else selection[type].add(id);
    render();
    return;
  }
  if (!selection[type].has(id)) {
    clearSelection();
    selection[type].add(id);
  }
  const positions = selectedSpecies().filter((item) => !item.isLocked).map((item) => ({ id: item.id, x: item.x, y: item.y }));
  if (!positions.length && !selection.reactions.size) {
    render();
    return;
  }
  const moving = new Set(positions.map((item) => item.id));
  drag = {
    type: "items",
    start: worldPoint(event),
    positions,
    moving,
    reactions: model.reactions.map((reaction) => {
      const ids = [...reaction.reactants, ...reaction.products].map((item) => item.id);
      return {
        ...deepCopy(reaction),
        moveJunction: selection.reactions.has(reaction.id) || (ids.length > 0 && ids.every((item) => moving.has(item))),
      };
    }),
  };
  canvas.setPointerCapture(event.pointerId);
  render();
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

function addTemplateParticipant(species) {
  if (pendingParticipants.includes(species.id)) return;
  pendingParticipants.push(primarySpecies(species).id);
  const [reactantCount, productCount] = template;
  const needed = reactantCount + productCount;
  if (pendingParticipants.length < needed) {
    status.textContent = `${pendingParticipants.length} of ${needed} participants selected.`;
    selectSpecies(species.id);
    render();
    return;
  }
  commit();
  const reactants = pendingParticipants.slice(0, reactantCount).map((id) => ({ id, stoichiometry: 1 }));
  const products = pendingParticipants.slice(reactantCount).map((id) => ({ id, stoichiometry: 1 }));
  const allNodes = pendingParticipants.map(speciesById);
  const junction = allNodes.reduce((point, node) => ({ x: point.x + node.x / allNodes.length, y: point.y + node.y / allNodes.length }), { x: 0, y: 0 });
  const reaction = {
    id: nextId("R"),
    jx: junction.x,
    jy: junction.y,
    kineticLaw: `k${model.reactions.length + 1}*${reactants.map((participant) => participant.id).join("*")}`,
    isReversible: false,
    isLinear: true,
    isBezier: false,
    isJunctionSmooth: false,
    reactants,
    products,
    modifiers: [],
  };
  applyRateLaw(reaction, defaultRateLaw(reaction));
  model.reactions.push(reaction);
  clearSelection();
  selection.reactions.add(reaction.id);
  pendingParticipants = [];
  status.textContent = `${reaction.id} added.`;
  render();
}

function startJunctionDrag(event, reaction) {
  startItemInteraction(event, "reactions", reaction.id);
}

function startControlDrag(event, reaction, participant, isProduct, handle) {
  if (event.button !== 0 || mode !== "select") return;
  event.stopPropagation();
  const start = worldPoint(event);
  const controls = participant.ctrlSet ? participant : defaultControls(reaction, participant, isProduct);
  drag = {
    type: "control", reactionId: reaction.id, participant, isProduct, handle, start,
    x: controls[handle === "first" ? "ctrl1x" : "ctrl2x"],
    y: controls[handle === "first" ? "ctrl1y" : "ctrl2y"],
    peers: [
      ...reaction.reactants.map((item) => ({ participant: item, product: false })),
      ...reaction.products.map((item) => ({ participant: item, product: true })),
    ].map((peer) => ({ ...peer, controls: { ...(peer.participant.ctrlSet ? peer.participant : defaultControls(reaction, peer.participant, peer.product)) } })),
  };
  canvas.setPointerCapture(event.pointerId);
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

function addSpecies(event) {
  const point = worldPoint(event);
  commit();
  const id = nextId("S");
  model.species.push({ id, x: wasm.clamp(point.x, 55, 945), y: wasm.clamp(point.y, 30, 620), w: 100, h: 42, initialValue: 0, isBoundary: false, isConstant: false, isLocked: false });
  clearSelection();
  selection.species.add(id);
  render();
}

function startRubberBand(event) {
  const point = worldPoint(event);
  if (!isAdditive(event)) clearSelection();
  drag = { type: "rubber", start: point, current: point };
  rubberBand.removeAttribute("hidden");
  canvas.setPointerCapture(event.pointerId);
  updateRubberBand();
}

function updateRubberBand() {
  const { start, current } = drag;
  const x = Math.min(start.x, current.x);
  const y = Math.min(start.y, current.y);
  rubberBand.setAttribute("x", x * camera.zoom + camera.x);
  rubberBand.setAttribute("y", y * camera.zoom + camera.y);
  rubberBand.setAttribute("width", Math.abs(current.x - start.x) * camera.zoom);
  rubberBand.setAttribute("height", Math.abs(current.y - start.y) * camera.zoom);
}

function finishRubberBand() {
  const { start, current } = drag;
  const left = Math.min(start.x, current.x);
  const right = Math.max(start.x, current.x);
  const top = Math.min(start.y, current.y);
  const bottom = Math.max(start.y, current.y);
  model.species.forEach((species) => {
    if (species.x >= left && species.x <= right && species.y >= top && species.y <= bottom) selection.species.add(species.id);
  });
  model.reactions.forEach((reaction) => {
    if (reaction.jx >= left && reaction.jx <= right && reaction.jy >= top && reaction.jy <= bottom) selection.reactions.add(reaction.id);
  });
  rubberBand.setAttribute("hidden", "");
}

function renderProperties() {
  properties.replaceChildren();
  const species = selectedSpecies();
  const reactions = selectedReactions();
  if (species.length + reactions.length !== 1) {
    properties.append(textElement("p", species.length + reactions.length ? `${species.length + reactions.length} items selected.` : "Select a species or reaction to edit its properties."));
    return;
  }
  if (species.length) renderSpeciesProperties(species[0]);
  else renderReactionProperties(reactions[0]);
}

function textElement(name, text) {
  const element = document.createElement(name);
  element.textContent = text;
  return element;
}

function inputField(labelText, value, callback, type = "text") {
  const label = document.createElement("label");
  label.append(labelText);
  const input = document.createElement("input");
  input.type = type;
  if (type === "number") input.step = "any";
  input.value = value;
  input.addEventListener("change", () => {
    commit();
    callback(input.type === "number" ? Number(input.value) : input.value);
    render();
  });
  label.append(input);
  return label;
}

function numberField(labelText, value, callback, { min = 0, max, positive = false } = {}) {
  const label = textElement("label", labelText);
  const input = document.createElement("input");
  Object.assign(input, { type: "number", step: "any", required: true, min, value: value ?? "" });
  if (max !== undefined) input.max = max;
  input.addEventListener("input", () => input.setCustomValidity(""));
  input.addEventListener("change", () => {
    const number = Number(input.value);
    const valid = input.value.trim() !== "" && Number.isFinite(number) && number >= min
      && (max === undefined || number <= max) && (!positive || number > 0);
    if (!valid) {
      const message = `${labelText}: enter a finite number ${positive ? "greater than zero" : `at least ${min}`}${max === undefined ? "" : ` and at most ${max}`}.`;
      input.setCustomValidity(message);
      input.reportValidity();
      status.textContent = message;
      return;
    }
    input.setCustomValidity("");
    commit();
    callback(number);
    render(false);
    status.textContent = `${labelText} updated.`;
  });
  label.append(input);
  return label;
}

function checkField(labelText, value, callback) {
  const label = document.createElement("label");
  label.className = "check-field";
  const input = document.createElement("input");
  input.type = "checkbox";
  input.checked = Boolean(value);
  input.addEventListener("change", () => {
    commit();
    callback(input.checked);
    render();
  });
  label.append(input, labelText);
  return label;
}

function selectField(labelText, value, options, callback) {
  const label = document.createElement("label");
  label.append(labelText);
  const select = document.createElement("select");
  options.forEach(([optionValue, optionLabel]) => {
    const option = document.createElement("option");
    option.value = optionValue;
    option.textContent = optionLabel;
    option.selected = optionValue === value;
    select.append(option);
  });
  select.addEventListener("change", () => {
    commit();
    callback(select.value);
    render();
  });
  label.append(select);
  return label;
}

function renderSpeciesProperties(species) {
  const primary = primarySpecies(species);
  properties.append(
    textElement("p", species.aliasOf ? `Alias of ${species.aliasOf}` : "Species"),
    inputField("ID", species.id, (value) => renameSpecies(species, value.trim())),
    inputField("Display name", primary.name || primary.id, (value) => { primary.name = value.trim() || primary.id; }),
    selectField("Species type", primary.type || "", [["", "Unspecified"], ["metabolite", "Metabolite"], ["protein", "Protein"], ["enzyme", "Enzyme"], ["complex", "Complex"]], (value) => { primary.type = value; }),
    inputField("Species color", speciesColor(primary), (value) => {
      if (model.species.some((node) => !node.aliasOf && node !== primary && speciesColor(node) === value)) {
        status.textContent = "Choose a unique color so species remain distinguishable.";
      } else primary.displayColor = value;
    }, "color"),
    numberField("Initial concentration", primary.initialValue ?? 0, (value) => { primary.initialValue = value; }),
    checkField("Boundary species", species.isBoundary, (value) => { species.isBoundary = value; }),
    checkField("Constant", species.isConstant, (value) => { species.isConstant = value; }),
    checkField("Locked", species.isLocked, (value) => { species.isLocked = value; }),
    styleFields(species, "species"),
  );
  properties.append(deleteButton());
}

function renderReactionProperties(reaction) {
  const reversible = checkField("Reversible", reaction.isReversible, (value) => { reaction.isReversible = value; });
  if (reactionRateLaw(reaction)) {
    reversible.querySelector("input").disabled = true;
    reversible.title = "Reversibility follows the selected rate law. Choose Reversible Mass-Action for forward and reverse kinetics, or Custom to edit this flag independently.";
  }
  properties.append(
    textElement("p", `Reaction ${reaction.id}`),
    inputField("ID", reaction.id, (value) => renameReaction(reaction, value.trim())),
    rateLawFields(reaction),
    participantFields(reaction),
    regulatorFields(reaction),
    reversible,
    selectField("Reaction shape", reaction.isBezier ? "bezier" : "linear", [["linear", "Straight"], ["bezier", "Bézier curve"]], (value) => {
      reaction.isBezier = value === "bezier";
      reaction.isLinear = !reaction.isBezier;
      if (reaction.isBezier) {
        reaction.isJunctionSmooth = true;
        applySmoothControls(reaction);
      } else reaction.isJunctionSmooth = false;
    }),
    checkField("Smooth junction", reaction.isJunctionSmooth, (value) => {
      reaction.isJunctionSmooth = value;
      if (value) {
        reaction.isBezier = true;
        reaction.isLinear = false;
        applySmoothControls(reaction);
      }
    }),
    checkField("Show junction", reaction.style?.junctionVisible !== false, (value) => { reaction.style = { ...(reaction.style ?? {}), junctionVisible: value }; }),
    styleFields(reaction, "reaction"),
  );
  if (reaction.isBezier) {
    const help = textElement("p", "Drag the round ends of the straight handles. Direction sets the tangent; handle length sets tension. Smooth junction keeps incoming and outgoing handles aligned.");
    help.className = "property-help";
    properties.append(help);
  }
  properties.append(deleteButton());
}

function participantFields(reaction) {
  const wrapper = document.createElement("fieldset");
  wrapper.className = "rate-constants";
  wrapper.append(textElement("legend", "Reaction graph / stoichiometry"));
  const choices = model.species.filter((node) => !node.aliasOf).map((node) => [node.id, `${speciesName(node)} (${node.id})`]);
  const changed = () => {
    if (reactionRateLaw(reaction)) {
      if (isRateLawAllowed(reaction, reaction.kinetics.type)) {
        if (!substrateOptions(reaction).includes(reaction.kinetics.substrate)) reaction.kinetics.substrate = substrateOptions(reaction)[0];
        reaction.kineticLaw = rateExpression(reaction);
      } else applyRateLaw(reaction, "custom");
    }
    positionJunction(reaction);
    if (reaction.isBezier) niceReactionControls(reaction);
  };
  for (const role of ["reactants", "products"]) {
    wrapper.append(textElement("h3", role === "reactants" ? "Reactants" : "Products"));
    if (!reaction[role].length) wrapper.append(textElement("small", role === "reactants" ? "Empty source (∅)" : "Empty sink (∅)"));
    reaction[role].forEach((participant, index) => {
      wrapper.append(selectField(`${role === "reactants" ? "Reactant" : "Product"} ${index + 1}`, participant.id, choices, (id) => { participant.id = id; changed(); }));
      wrapper.append(numberField("Stoichiometric coefficient", participant.stoichiometry ?? 1, (value) => { participant.stoichiometry = value; changed(); }, { positive: true }));
      const remove = textElement("button", "Remove participant");
      remove.type = "button";
      remove.addEventListener("click", () => { commit(); reaction[role].splice(index, 1); changed(); render(); });
      wrapper.append(remove);
    });
    const add = textElement("button", `Add ${role === "reactants" ? "reactant" : "product"}`);
    add.type = "button";
    add.disabled = !choices.length;
    add.addEventListener("click", () => { commit(); reaction[role].push({ id: choices[0][0], stoichiometry: 1 }); changed(); render(); });
    wrapper.append(add);
  }
  return wrapper;
}

function regulatorFields(reaction) {
  const wrapper = document.createElement("fieldset");
  wrapper.className = "rate-constants";
  wrapper.append(textElement("legend", "Activation / inhibition"));
  wrapper.append(textElement("small", "Activation multiplies flux by S^n/(K^n+S^n); inhibition by K^n/(K^n+S^n). Untyped imported modifiers are visual only."));
  const choices = model.species.filter((node) => !node.aliasOf).map((node) => [node.id, `${speciesName(node)} (${node.id})`]);
  (reaction.modifiers || []).forEach((modifier, index) => {
    wrapper.append(selectField("Regulator", modifier.id, choices, (id) => { modifier.id = id; }));
    wrapper.append(selectField("Effect", modifier.kind || "modifier", [["modifier", "Visual only"], ["activation", "Activation"], ["inhibition", "Inhibition"]], (value) => { modifier.kind = value; }));
    if (["activation", "inhibition"].includes(modifier.kind)) {
      wrapper.append(numberField("Regulatory K", modifier.K ?? 1, (value) => { modifier.K = value; }, { positive: true }));
      wrapper.append(numberField("Regulatory n", modifier.n ?? 1, (value) => { modifier.n = value; }, { positive: true }));
    }
    const remove = textElement("button", "Remove regulator");
    remove.type = "button";
    remove.addEventListener("click", () => { commit(); reaction.modifiers.splice(index, 1); render(); });
    wrapper.append(remove);
  });
  for (const kind of ["activation", "inhibition"]) {
    const add = textElement("button", `Add ${kind}`);
    add.type = "button";
    add.disabled = !choices.length;
    add.addEventListener("click", () => { commit(); reaction.modifiers ??= []; reaction.modifiers.push({ id: choices[0][0], kind, K: 1, n: 1 }); render(); });
    wrapper.append(add);
  }
  return wrapper;
}

function rateLawFields(reaction) {
  const wrapper = document.createDocumentFragment();
  const law = reactionRateLaw(reaction);
  const topology = reactionTopology(reaction);
  const allowed = allowedRateLaws(reaction);
  const incompatible = Boolean(law && !isRateLawAllowed(reaction, law.id));
  const context = textElement("p", `Reaction type: ${topology.label}. Only compatible presets are listed; warning symbols in the reference count as not allowed.`);
  context.className = "property-help";
  wrapper.append(context);
  const options = [
    ["custom", "Custom / imported expression"], ...allowed.map((item) => [item.id, item.name]),
  ];
  if (incompatible) options.unshift(["", "Choose a compatible rate law"]);
  const choice = selectField("Rate law", incompatible ? "" : law?.id ?? "custom", options,
    (value) => applyRateLaw(reaction, value));
  const select = choice.querySelector("select");
  select.id = "rate-law-type";
  if (incompatible) select.options[0].disabled = true;
  wrapper.append(choice);
  if (incompatible) {
    const warning = textElement("p", `Saved ${law.name} kinetics are not allowed for ${topology.label}. The existing expression and constants have been preserved read-only. Choose a compatible law or Custom to edit them.`);
    warning.className = "property-help";
    warning.setAttribute("role", "alert");
    wrapper.append(warning);
  } else if (!allowed.length) {
    const note = textElement("p", "This topology is not covered by the supplied compatibility chart. Use a custom expression.");
    note.className = "property-help";
    wrapper.append(note);
  }
  const preview = textElement("p", rateLawEquation(reaction));
  preview.className = "rate-law-preview";
  preview.style.borderLeftColor = reactionColor(reaction);
  wrapper.append(preview);
  if (law?.substrate) {
    const field = selectField("Substrate [S]", reaction.kinetics.substrate, substrateOptions(reaction).map((id) => [id, id]), (id) => {
      reaction.kinetics.substrate = id;
      reaction.kineticLaw = rateExpression(reaction);
    });
    field.querySelector("select").id = "rate-law-substrate";
    field.querySelector("select").disabled = incompatible;
    wrapper.append(field);
  }
  const constants = document.createElement("fieldset");
  constants.className = "rate-constants";
  constants.disabled = incompatible;
  constants.append(textElement("legend", "Reaction constants"));
  const entries = reactionConstants(reaction);
  if (!entries.length) constants.append(textElement("p", "No constants in this expression."));
  entries.forEach((entry) => {
    const current = entry.parameter?.expression;
    const numeric = current !== undefined && String(current).trim() !== "" && Number.isFinite(Number(current));
    const field = numberField(entry.key, numeric ? current : "", (value) => {
      const parameter = model.parameters.find((item) => item.variable === entry.variable);
      if (parameter) parameter.expression = String(value);
      else model.parameters.push({ variable: entry.variable, expression: String(value) });
    }, { positive: entry.positive });
    const input = field.querySelector("input");
    input.dataset.constant = entry.key;
    input.name = entry.variable;
    constants.append(field);
    if (current !== undefined && !numeric) {
      const note = textElement("small", `Stored expression: ${current}. Enter a number to replace it.`);
      constants.append(note);
    }
  });
  wrapper.append(constants);
  if (!law) {
    wrapper.append(inputField("Custom rate expression", reaction.kineticLaw ?? "", (value) => { reaction.kineticLaw = value; }));
  } else {
    const expression = textElement("code", reaction.kineticLaw);
    expression.className = "rate-expression";
    wrapper.append(expression);
  }
  return wrapper;
}

function styleFields(item, type) {
  const wrapper = document.createDocumentFragment();
  item.style ??= {};
  if (type === "species") {
    wrapper.append(
      selectField("Node shape", item.style.shape || "rounded", speciesShapes, (value) => {
        item.style.shape = value;
        if (value === "circle") item.w = item.h = Math.max(60, Math.min(item.w, item.h));
      }),
      numberField("Width", item.w, (value) => { item.w = value; }, { min: 24, max: 400 }),
      numberField("Height", item.h, (value) => { item.h = value; }, { min: 24, max: 400 }),
      inputField("Label color", color(item.style.labelColor, "#172033"), (value) => { item.style.labelColor = value; }, "color"),
      inputField("Border width", item.style.borderWidth || 1.8, (value) => { item.style.borderWidth = value; }, "number"),
    );
  } else {
    wrapper.append(
      selectField("Line style", item.style.lineStyle || "solid", [["solid", "Solid"], ["dashed", "Dashed"], ["dotted", "Dotted"]], (value) => { item.style.lineStyle = value; }),
      selectField("Junction shape", item.style.junctionShape || "circle", [["circle", "Circle"], ["square", "Square"], ["diamond", "Diamond"]], (value) => { item.style.junctionShape = value; }),
      inputField("Line color", reactionColor(item), (value) => { item.style.lineColor = value; }, "color"),
      inputField("Junction color", color(item.style.junctionColor, reactionColor(item)), (value) => { item.style.junctionColor = value; }, "color"),
      inputField("Line width", item.style.lineWidth || 2, (value) => { item.style.lineWidth = value; }, "number"),
    );
  }
  return wrapper;
}

function makeReactionControls(reaction) {
  [...reaction.reactants, ...reaction.products].forEach((participant, index) => {
    Object.assign(participant, defaultControls(reaction, participant, index >= reaction.reactants.length), { ctrlSet: true });
  });
}

function deleteButton() {
  const button = document.createElement("button");
  button.className = "property-delete";
  button.type = "button";
  button.textContent = "Delete selection";
  button.addEventListener("click", deleteSelection);
  return button;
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
  const primaryRemoved = new Set(model.species.filter((species) => removed.has(species.id) && !species.aliasOf).map((species) => species.id));
  model.species.filter((species) => species.aliasOf && primaryRemoved.has(species.aliasOf)).forEach((species) => removed.add(species.id));
  model.species = model.species.filter((species) => !removed.has(species.id));
  model.reactions = model.reactions.filter((reaction) => !selection.reactions.has(reaction.id) && ![...reaction.reactants, ...reaction.products, ...(reaction.modifiers ?? [])].some((participant) => removed.has(participant.id)));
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

function autoLayout() {
  if (!model.species.length) {
    status.textContent = "Add or import species before running auto layout.";
    return;
  }
  commit();
  forceLayout(800);
  fitView();
  render();
  status.textContent = "Layout updated. Locked species stay in place; Undo restores the previous layout.";
}

async function randomNetwork() {
  const dialog = document.querySelector("#dialog");
  if (dialog.open) return;
  document.querySelector("#dialog-title").textContent = "Random network";
  document.querySelector("#dialog-message").textContent = "Replace the diagram with a connected network. This can be undone.";
  const fields = document.querySelector("#dialog-fields");
  fields.replaceChildren();
  const addNumber = (labelText, value, min, max) => {
    const label = textElement("label", labelText);
    const input = document.createElement("input");
    Object.assign(input, { type: "number", value, min, max, step: 1, required: true });
    label.append(input);
    fields.append(label);
    return input;
  };
  const speciesInput = addNumber("Species (2-20)", 10, 2, 20);
  const reactionsInput = addNumber("Reactions (at least species minus one, up to 40)", 12, 9, 40);
  speciesInput.addEventListener("input", () => { reactionsInput.min = Math.max(1, Number(speciesInput.value) - 1); });
  dialog.returnValue = "cancel";
  dialog.showModal();
  const result = await new Promise((resolve) => dialog.addEventListener("close", () => resolve(dialog.returnValue), { once: true }));
  if (result !== "default") return;
  const speciesCount = Number(speciesInput.value);
  const reactionCount = Number(reactionsInput.value);
  if (!Number.isInteger(speciesCount) || speciesCount < 2 || speciesCount > 20
      || !Number.isInteger(reactionCount) || reactionCount < speciesCount - 1 || reactionCount > 40) {
    status.textContent = "Use 2-20 species and at least species minus one reactions (maximum 40).";
    return;
  }
  generateRandomNetwork(speciesCount, reactionCount);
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

function fitView() {
  const bounds = model.species.map((species) => {
    const halfWidth = Math.max(species.w / 2, concentrationText(species).length * 3.2);
    return {
      left: species.x - halfWidth, right: species.x + halfWidth,
      top: species.y - species.h / 2, bottom: species.y + species.h / 2 + 24,
    };
  });
  model.reactions.forEach((reaction) => {
    bounds.push({ left: reaction.jx - 10, right: reaction.jx + 10, top: reaction.jy - 10, bottom: reaction.jy + 10 });
    const annotation = reactionAnnotation(reaction);
    bounds.push({
      left: annotation.x, right: annotation.x + Math.max(...annotation.lines.map((line) => line.length)) * 6.4,
      top: annotation.y - 12, bottom: annotation.y + (annotation.lines.length - 1) * 14 + 4,
    });
    [...reaction.reactants, ...reaction.products].filter((participant) => reaction.isBezier && participant.ctrlSet).forEach((participant) => {
      bounds.push({
        left: Math.min(participant.ctrl1x, participant.ctrl2x), right: Math.max(participant.ctrl1x, participant.ctrl2x),
        top: Math.min(participant.ctrl1y, participant.ctrl2y), bottom: Math.max(participant.ctrl1y, participant.ctrl2y),
      });
    });
  });
  if (!bounds.length) {
    camera = { x: 0, y: 0, zoom: 1 };
  } else {
    const left = Math.min(...bounds.map((item) => item.left)), right = Math.max(...bounds.map((item) => item.right));
    const top = Math.min(...bounds.map((item) => item.top)), bottom = Math.max(...bounds.map((item) => item.bottom));
    const zoom = Math.min(2, 900 / Math.max(1, right - left), 550 / Math.max(1, bottom - top));
    camera = { x: 500 - (left + right) / 2 * zoom, y: 325 - (top + bottom) / 2 * zoom, zoom };
  }
  updateCamera();
}

function undo() {
  if (!history.length) return;
  future.push(deepCopy(model));
  model = history.pop();
  clearSelection();
  render();
}

function redo() {
  if (!future.length) return;
  history.push(deepCopy(model));
  model = future.pop();
  clearSelection();
  render();
}

function download(blob, name) {
  const url = URL.createObjectURL(blob);
  const link = Object.assign(document.createElement("a"), { href: url, download: name });
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 0);
}

function saveModel() {
  download(new Blob([JSON.stringify(model, null, 2)], { type: "application/json" }), "pathway-model.json");
}

function escapeXml(value) {
  return String(value).replace(/[<>&'"]/g, (character) => ({ "<": "&lt;", ">": "&gt;", "&": "&amp;", "'": "&apos;", "\"": "&quot;" })[character]);
}

function exportSbml() {
  const species = model.species.filter((item) => !item.aliasOf).map((item) => `<species id="${escapeXml(item.id)}" initialAmount="${item.initialValue ?? 0}" boundaryCondition="${Boolean(item.isBoundary)}" constant="${Boolean(item.isConstant)}"/>`).join("");
  const reactions = model.reactions.map((reaction) => `<reaction id="${escapeXml(reaction.id)}" reversible="${Boolean(reaction.isReversible)}"><listOfReactants>${reaction.reactants.map((item) => `<speciesReference species="${escapeXml(item.id)}" stoichiometry="${item.stoichiometry ?? 1}"/>`).join("")}</listOfReactants><listOfProducts>${reaction.products.map((item) => `<speciesReference species="${escapeXml(item.id)}" stoichiometry="${item.stoichiometry ?? 1}"/>`).join("")}</listOfProducts><kineticLaw formula="${escapeXml(reaction.kineticLaw ?? "")}"/></reaction>`).join("");
  const documentText = `<?xml version="1.0" encoding="UTF-8"?><sbml xmlns="http://www.sbml.org/sbml/level3/version2/core" level="3" version="2"><model id="${escapeXml(model.modelName || "pathway_model")}"><listOfSpecies>${species}</listOfSpecies><listOfReactions>${reactions}</listOfReactions></model></sbml>`;
  download(new Blob([documentText], { type: "application/sbml+xml" }), "pathway-model.sbml");
}

function exportPng() {
  const clone = canvas.cloneNode(true);
  clone.setAttribute("xmlns", svgNs);
  clone.setAttribute("width", "1600");
  clone.setAttribute("height", "1040");
  const image = new Image();
  const url = URL.createObjectURL(new Blob([new XMLSerializer().serializeToString(clone)], { type: "image/svg+xml" }));
  image.onload = () => {
    const output = document.createElement("canvas");
    output.width = 1600;
    output.height = 1040;
    output.getContext("2d").drawImage(image, 0, 0);
    output.toBlob((blob) => download(blob, "pathway-diagram.png"), "image/png");
    URL.revokeObjectURL(url);
  };
  image.src = url;
}

function importAntimony() {
  const lines = antimonyInput.value.split("\n").map((line) => line.trim()).filter((line) => line && !/^model\b|^end$/i.test(line));
  const sourceLines = lines.filter((line) => line.includes("->") && line.includes(";"));
  if (!sourceLines.length) {
    status.textContent = "Add at least one `A -> B; rate` reaction.";
    return;
  }
  commit();
  const names = [...new Set(sourceLines.flatMap((line) => line.split(";")[0].split("->").flatMap((side) => side.split("+").map((name) => name.trim()).filter(Boolean))))];
  model = emptyModel();
  model.modelName = "Antimony import";
  model.species = names.map((id) => ({ id, x: 0, y: 0, w: 100, h: 42, initialValue: 0, isBoundary: false, isConstant: false, isLocked: false }));
  model.species.forEach((species, index) => {
    species.x = 160 + (index % 4) * 210;
    species.y = 170 + Math.floor(index / 4) * 180;
  });
  model.reactions = sourceLines.map((line, index) => {
    const [equation, kineticLaw] = line.split(";").map((value) => value.trim());
    const [left, right] = equation.split("->").map((value) => value.trim());
    const reactants = left.split("+").map((id) => ({ id: id.trim(), stoichiometry: 1 }));
    const products = right.split("+").map((id) => ({ id: id.trim(), stoichiometry: 1 }));
    const all = [...reactants, ...products].map((participant) => speciesById(participant.id));
    return { id: `R${index + 1}`, jx: all.reduce((sum, item) => sum + item.x, 0) / all.length, jy: all.reduce((sum, item) => sum + item.y, 0) / all.length, kineticLaw, isReversible: false, isLinear: true, isBezier: false, isJunctionSmooth: false, reactants, products, modifiers: [] };
  });
  forceLayout(220);
  clearSelection();
  setMode("select");
  fitView();
  render();
}

function exportAntimony() {
  const lines = model.reactions.map((reaction) => `${reaction.reactants.map((item) => item.id).join(" + ")} -> ${reaction.products.map((item) => item.id).join(" + ")}; ${reaction.kineticLaw || "0"}`);
  antimonyInput.value = `model ${model.modelName || "pathway"}\n  ${lines.join("\n  ")}\nend`;
  antimonyPanel.hidden = false;
}

async function loadModel(file) {
  try {
    const parsed = JSON.parse(await file.text());
    if (!Array.isArray(parsed.species) || !Array.isArray(parsed.reactions)) throw new Error("The file does not contain a PathwayDesigner model.");
    commit();
    model = { ...emptyModel(), ...parsed };
    model.species.forEach((species) => { species.w ??= 100; species.h ??= 42; species.isLocked ??= false; });
    model.reactions.forEach((reaction) => { reaction.modifiers ??= []; reaction.reactants ??= []; reaction.products ??= []; });
    clearSelection();
    fitView();
    render();
    status.textContent = `Loaded ${file.name}.`;
  } catch (error) {
    status.textContent = `Could not load model: ${error.message}`;
  }
}

function openContextMenu(event, target) {
  event.preventDefault();
  const type = target.type === "species" ? "species" : "reactions";
  if (!selection[type].has(target.id)) {
    clearSelection();
    selection[type].add(target.id);
  }
  render();
  contextTarget = target;
  contextMenu.querySelectorAll("[data-context]").forEach((button) => {
    const speciesOnly = ["rename", "alias", "primary", "lock"].includes(button.dataset.context);
    button.hidden = target.type === "reaction" ? speciesOnly : button.dataset.context === "nice"
      || (button.dataset.context === "primary" && !speciesById(target.id)?.aliasOf);
  });
  contextMenu.style.left = `${event.clientX}px`;
  contextMenu.style.top = `${event.clientY}px`;
  contextMenu.hidden = false;
}

function hideContextMenu() {
  contextMenu.hidden = true;
  contextTarget = undefined;
}

function handleContext(action) {
  const target = contextTarget;
  hideContextMenu();
  if (!target) return;
  if (target.type === "reaction") {
    const reaction = reactionById(target.id);
    if (!reaction) return;
    if (action === "nice") {
      makeNice();
    } else if (action === "delete") {
      deleteSelection();
    }
    return;
  }
  const species = speciesById(target.id);
  if (!species) return;
  if (action === "rename") {
    const next = window.prompt("Species name", species.id);
    if (next?.trim()) {
      commit();
      renameSpecies(species, next.trim());
      render();
    }
  } else if (action === "alias") createAlias();
  else if (action === "primary" && species.aliasOf) {
    clearSelection();
    selection.species.add(species.aliasOf);
    render();
  }
  else if (action === "lock") toggleLock();
  else if (action === "delete") deleteSelection();
}

function handleAction(action) {
  ({
    new: () => { commit(); model = emptyModel(); clearSelection(); render(); },
    save: saveModel,
    png: exportPng,
    print: () => window.print(),
    sbml: exportSbml,
    undo,
    redo,
    "select-all": () => { selection.species = new Set(model.species.map((species) => species.id)); selection.reactions = new Set(model.reactions.map((reaction) => reaction.id)); render(); },
    delete: deleteSelection,
    lock: toggleLock,
    alias: createAlias,
    bezier: makeBezier,
    straight: makeStraight,
    smooth: smoothJunction,
    nice: makeNice,
    autolayout: autoLayout,
    random: randomNetwork,
    fit: fitView,
    antimony: () => { antimonyPanel.hidden = !antimonyPanel.hidden; },
    simulate: () => { if (typeof SimulationUI !== "undefined") SimulationUI.open(); },
    "antimony-import": importAntimony,
    "antimony-export": exportAntimony,
    about: () => window.alert([
      "PathwayDesigner Web",
      "",
      "Rust/WebAssembly browser port of the MIT-licensed PathwayDesigner 0.38 source.",
      "Original project: Copyright (c) 2026 Herbert M Sauro.",
      "",
      "See Help > Feature list / desktop reference for supported features, port limitations and the full original documentation."
    ].join("\n")),
    features: () => document.querySelector("#features-dialog").showModal(),
    preferences: () => window.alert("Desktop global preferences are not implemented in this port. Per-species and per-reaction styles can be edited in Properties and saved in the model."),
    "align-left": () => align("left"),
    "align-center": () => align("center"),
    "align-right": () => align("right"),
    "align-top": () => align("top"),
    "align-middle": () => align("middle"),
    "align-bottom": () => align("bottom"),
    "distribute-horizontal": () => align("distribute-horizontal"),
    "distribute-vertical": () => align("distribute-vertical"),
  }[action] ?? (() => {}))();
}

canvas.addEventListener("pointerdown", (event) => {
  hideContextMenu();
  if (event.target !== canvas) return;
  if (event.button === 1 || (event.button === 0 && event.altKey)) {
    event.preventDefault();
    const point = worldPoint(event);
    drag = { type: "pan", start: point, cameraX: camera.x, cameraY: camera.y };
    canvas.setPointerCapture(event.pointerId);
  } else if (event.button !== 0) {
    return;
  } else if (mode === "species") {
    addSpecies(event);
  } else if (mode === "select") {
    startRubberBand(event);
    render();
  }
});

canvas.addEventListener("pointermove", (event) => {
  if (!drag) return;
  const point = worldPoint(event);
  if (drag.type === "items" || drag.type === "control") {
    if (!drag.committed) {
      if (Math.hypot(point.screenX - drag.start.screenX, point.screenY - drag.start.screenY) < 3) return;
      commit();
      drag.committed = true;
    }
  }
  if (drag.type === "items") {
    moveSelection(point);
    render();
  } else if (drag.type === "control") {
    moveControlHandle(point);
    render();
  } else if (drag.type === "rubber") {
    drag.current = point;
    updateRubberBand();
  } else {
    camera.x = drag.cameraX + point.screenX - drag.start.screenX;
    camera.y = drag.cameraY + point.screenY - drag.start.screenY;
    updateCamera();
  }
});

function finishDrag(event) {
  if (!drag) return;
  if (drag?.type === "rubber") finishRubberBand();
  rubberBand.setAttribute("hidden", "");
  drag = undefined;
  if (canvas.hasPointerCapture(event.pointerId)) canvas.releasePointerCapture(event.pointerId);
  render();
}
canvas.addEventListener("pointerup", finishDrag);
canvas.addEventListener("pointercancel", finishDrag);

canvas.addEventListener("wheel", (event) => {
  event.preventDefault();
  const point = worldPoint(event);
  const zoom = wasm.clamp(camera.zoom * (event.deltaY < 0 ? 1.1 : 0.9), 0.05, 2.5);
  camera.x = point.screenX - point.x * zoom;
  camera.y = point.screenY - point.y * zoom;
  camera.zoom = zoom;
  updateCamera();
}, { passive: false });

document.addEventListener("keydown", (event) => {
  if (["INPUT", "TEXTAREA", "SELECT"].includes(document.activeElement.tagName)
      || document.activeElement.isContentEditable || document.querySelector("dialog[open]")) return;
  if (event.key === "Escape") {
    pendingParticipants = [];
    clearSelection();
    hideContextMenu();
    setMode("select");
    drag = undefined;
    rubberBand.setAttribute("hidden", "");
    render();
  } else if (event.key === "Delete" || event.key === "Backspace") {
    event.preventDefault();
    deleteSelection();
  } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a") {
    event.preventDefault();
    handleAction("select-all");
  } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "z") {
    event.preventDefault();
    event.shiftKey ? redo() : undo();
  }
});

document.addEventListener("click", (event) => {
  if (!contextMenu.contains(event.target)) hideContextMenu();
  const action = event.target.closest("[data-action]")?.dataset.action;
  if (action) {
    handleAction(action);
    document.querySelectorAll(".menubar details[open]").forEach((menu) => { menu.open = false; });
  }
  const contextAction = event.target.closest("[data-context]")?.dataset.context;
  if (contextAction) handleContext(contextAction);
});
document.querySelectorAll("[data-mode]").forEach((button) => button.addEventListener("click", () => setMode(button.dataset.mode)));
document.querySelector("#load").addEventListener("change", (event) => event.target.files[0] && loadModel(event.target.files[0]));

async function start() {
  const response = await fetch("pathway_core.wasm");
  if (!response.ok) throw new Error(`WebAssembly request failed (${response.status}). Serve this website over HTTP.`);
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer());
  wasm = instance.exports;
  let loadError;
  try {
    const exampleResponse = await fetch("models/model1.json");
    if (!exampleResponse.ok) throw new Error(`Example request failed (${exampleResponse.status})`);
    const example = await exampleResponse.json();
    model = { ...emptyModel(), ...example };
    model.species.forEach((species) => { species.w ??= 100; species.h ??= 42; species.isLocked ??= false; });
    model.reactions.forEach((reaction) => { reaction.modifiers ??= []; });
  } catch (error) {
    loadError = `Could not load the example: ${error.message}. You can still create or open a model.`;
  }
  setMode("select");
  render();
  if (loadError) status.textContent = loadError;
}

start().catch((error) => { status.textContent = `Could not start the editor: ${error.message}`; });
