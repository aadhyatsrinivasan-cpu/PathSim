(function (root) {
  "use strict";

  const kineticConstants = {
    constant: ["k"], "first-order": ["k"], "mass-action": ["k"],
    "reversible-mass-action": ["kf", "kr"], "michaelis-menten": ["Vmax", "Km"],
    hill: ["Vmax", "K", "n"],
  };
  const mathFunctions = {
    exp: Math.exp, ln: Math.log, log: Math.log, log10: Math.log10,
    sqrt: Math.sqrt, abs: Math.abs, sin: Math.sin, cos: Math.cos, tan: Math.tan,
    min: Math.min, max: Math.max, pow: Math.pow, floor: Math.floor, ceil: Math.ceil,
  };

  function numeric(value, label, positive = false) {
    const result = Number(value);
    if (value === undefined || value === null || String(value).trim() === "" || !Number.isFinite(result) || result < 0 || (positive && result === 0)) {
      throw new Error(`${label} must be a finite ${positive ? "positive" : "nonnegative"} number.`);
    }
    return result;
  }

  // Parse arithmetic directly: model text is never executed as JavaScript.
  function expression(source, known) {
    const tokens = String(source).match(/(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?|[A-Za-z_]\w*|[()+*/^,-]|\S/gi) || [];
    let position = 0;
    const peek = () => tokens[position];
    const take = () => tokens[position++];
    function primary() {
      const token = take();
      if (token === "(") {
        const result = sum();
        if (take() !== ")") throw new Error("Missing closing parenthesis.");
        return result;
      }
      if (/^(?:\d|\.)/.test(token || "") && Number.isFinite(Number(token))) return () => Number(token);
      if (/^[A-Za-z_]\w*$/.test(token || "")) {
        if (peek() === "(") {
          if (!Object.hasOwn(mathFunctions, token)) throw new Error(`Unsupported function: ${token}.`);
          take();
          const args = [];
          if (peek() !== ")") {
            do { args.push(sum()); } while (peek() === "," && take());
          }
          if (take() !== ")") throw new Error(`Missing closing parenthesis for ${token}.`);
          const arity = ["min", "max"].includes(token) ? args.length >= 1 : args.length === (token === "pow" ? 2 : 1);
          if (!arity) throw new Error(`Wrong number of arguments for ${token}.`);
          return (scope) => mathFunctions[token](...args.map((arg) => arg(scope)));
        }
        if (!known.has(token)) throw new Error(`Unknown symbol: ${token}. Supply its parameter or add a species.`);
        return (scope) => scope[token];
      }
      throw new Error(`Unexpected expression token: ${token ?? "end of expression"}.`);
    }
    function power() {
      const left = primary();
      if (peek() === "^") { take(); const right = unary(); return (scope) => left(scope) ** right(scope); }
      return left;
    }
    function unary() {
      if (peek() === "+" || peek() === "-") {
        const sign = take() === "-" ? -1 : 1, value = unary();
        return (scope) => sign * value(scope);
      }
      return power();
    }
    function product() {
      let result = unary();
      while (peek() === "*" || peek() === "/") {
        const operation = take(), left = result, right = unary();
        result = (scope) => operation === "*" ? left(scope) * right(scope) : left(scope) / right(scope);
      }
      return result;
    }
    function sum() {
      let result = product();
      while (peek() === "+" || peek() === "-") {
        const operation = take(), left = result, right = product();
        result = (scope) => operation === "+" ? left(scope) + right(scope) : left(scope) - right(scope);
      }
      return result;
    }
    const evaluate = sum();
    if (position !== tokens.length) throw new Error(`Unexpected expression token: ${peek()}.`);
    return evaluate;
  }

  function compile(graph, boundaries = null) {
    if (!Array.isArray(graph.species) || !Array.isArray(graph.reactions) || !graph.species.length) throw new Error("Add at least one species.");
    if ((graph.assignmentRules || []).length) throw new Error("Assignment rules are not yet supported by the ODE solver. Remove them or express their effect as reaction kinetics.");
    const all = new Map();
    for (const node of graph.species) {
      if (!/^[A-Za-z_]\w*$/.test(node.id || "") || all.has(node.id) || ["time", "pi", "e"].includes(node.id)) throw new Error(`Species IDs must be unique valid non-reserved identifiers: ${node.id}.`);
      all.set(node.id, node);
    }
    const species = graph.species.filter((node) => !node.aliasOf);
    if (!species.length) throw new Error("Add at least one primary species.");
    const indices = new Map(species.map((node, index) => [node.id, index]));
    function indexOf(id) {
      const node = all.get(id);
      const primary = node?.aliasOf || id;
      if (!node || !indices.has(primary)) throw new Error(`Missing primary species or invalid alias: ${id}.`);
      return indices.get(primary);
    }
    graph.species.forEach((node) => indexOf(node.id));
    const initial = species.map((node) => numeric(node.initialValue ?? 0, `Initial concentration of ${node.id}`));
    const boundarySet = boundaries === null ? new Set(species.filter((node) => node.isBoundary).map((node) => node.id)) : new Set(boundaries);
    boundarySet.forEach((id) => { if (!indices.has(id)) throw new Error(`Unknown boundary species: ${id}.`); });
    const fixed = species.map((node) => node.isConstant || boundarySet.has(node.id));
    const parameters = Object.create(null);
    for (const parameter of graph.parameters || []) {
      if (!/^[A-Za-z_]\w*$/.test(parameter.variable || "") || Object.hasOwn(parameters, parameter.variable) || all.has(parameter.variable) || ["time", "pi", "e"].includes(parameter.variable)) {
        throw new Error(`Parameter IDs must be unique and not conflict with species or reserved symbols: ${parameter.variable}.`);
      }
      // Unused imported parameters may be expressions; only referenced values are validated.
      parameters[parameter.variable] = parameter.expression;
    }
    const matrix = species.map(() => Array(graph.reactions.length).fill(0));
    const ids = new Set();
    const warnings = [];
    const reactions = graph.reactions.map((reaction, column) => {
      if (!reaction.id || ids.has(reaction.id)) throw new Error(`Reaction IDs must be unique: ${reaction.id}.`);
      ids.add(reaction.id);
      const roles = ["reactants", "products"].map((role, side) => (reaction[role] || []).map((participant) => {
        const index = indexOf(participant.id);
        const coefficient = numeric(participant.stoichiometry ?? 1, `${reaction.id}: stoichiometry of ${participant.id}`, true);
        matrix[index][column] += (side ? 1 : -1) * coefficient;
        return { index, coefficient, id: species[index].id };
      }));
      if (!roles[0].length && !roles[1].length) throw new Error(`${reaction.id} needs a reactant or product.`);
      const law = reaction.kinetics?.type;
      const bindings = reaction.kinetics?.parameters || {};
      const concentrationProduct = (participants, x) => participants.reduce((value, participant) => value * Math.max(0, x[participant.index]) ** participant.coefficient, 1);
      const productText = (participants) => participants.map((p) => p.coefficient === 1 ? p.id : `${p.id}^${p.coefficient}`).join("*") || "1";
      let evaluate, text;
      if (Object.hasOwn(kineticConstants, law || "")) {
        const values = {};
        kineticConstants[law].forEach((key) => {
          const variable = bindings[key];
          if (!variable || !Object.hasOwn(parameters, variable)) throw new Error(`${reaction.id}: missing constant ${key}.`);
          values[key] = numeric(parameters[variable], `${reaction.id}: ${key} (${variable})`, ["Km", "K", "n"].includes(key));
        });
        let substrate;
        if (["first-order", "michaelis-menten", "hill"].includes(law)) {
          substrate = indexOf(reaction.kinetics.substrate || roles[0][0]?.id);
          if (!roles[0].some((p) => p.index === substrate)) throw new Error(`${reaction.id}: the substrate must be a reactant.`);
        }
        switch (law) {
          case "constant": evaluate = () => values.k; text = bindings.k; break;
          case "first-order": evaluate = (x) => values.k * Math.max(0, x[substrate]); text = `${bindings.k}*${species[substrate].id}`; break;
          case "mass-action": evaluate = (x) => values.k * concentrationProduct(roles[0], x); text = `${bindings.k}*${productText(roles[0])}`; break;
          case "reversible-mass-action":
            evaluate = (x) => values.kf * concentrationProduct(roles[0], x) - values.kr * concentrationProduct(roles[1], x);
            text = `${bindings.kf}*${productText(roles[0])}-${bindings.kr}*${productText(roles[1])}`;
            break;
          case "michaelis-menten":
            evaluate = (x) => values.Vmax * Math.max(0, x[substrate]) / (values.Km + Math.max(0, x[substrate]));
            text = `${bindings.Vmax}*${species[substrate].id}/(${bindings.Km}+${species[substrate].id})`;
            break;
          case "hill":
            evaluate = (x) => {
              const s = Math.max(0, x[substrate]);
              return s === 0 ? 0 : values.Vmax / (1 + (values.K / s) ** values.n);
            };
            text = `${bindings.Vmax}*${species[substrate].id}^${bindings.n}/(${bindings.K}^${bindings.n}+${species[substrate].id}^${bindings.n})`;
            break;
        }
      } else {
        text = reaction.kineticLaw || "";
        const known = new Set([...all.keys(), ...Object.keys(parameters), "time", "pi", "e"]);
        const parse = expression(text, known);
        const used = new Set(text.match(/[A-Za-z_]\w*/g) || []);
        const constants = Object.create(null);
        for (const [key, value] of Object.entries(parameters)) if (used.has(key)) constants[key] = numeric(value, `${reaction.id}: parameter ${key}`);
        evaluate = (x, time) => {
          const scope = Object.assign(Object.create(null), constants, { time, pi: Math.PI, e: Math.E });
          all.forEach((node, id) => { scope[id] = Math.max(0, x[indexOf(id)]); });
          return parse(scope);
        };
      }
      (reaction.modifiers || []).forEach((modifier) => indexOf(modifier.id));
      const regulation = (reaction.modifiers || []).filter((modifier) => ["activation", "inhibition"].includes(modifier.kind)).map((modifier) => ({
        kind: modifier.kind, index: indexOf(modifier.id),
        K: numeric(modifier.K ?? 1, `${reaction.id}: regulatory K`, true),
        n: numeric(modifier.n ?? 1, `${reaction.id}: regulatory n`, true),
        id: species[indexOf(modifier.id)].id,
      }));
      if ((reaction.modifiers || []).some((modifier) => !["activation", "inhibition"].includes(modifier.kind))) {
        warnings.push(`${reaction.id}: untyped modifier links are visual only; choose Activation or Inhibition to give them a kinetic effect.`);
      }
      for (const regulator of regulation) {
        text = `(${text})*${regulator.kind === "activation"
          ? `${regulator.id}^${regulator.n}/(${regulator.K}^${regulator.n}+${regulator.id}^${regulator.n})`
          : `${regulator.K}^${regulator.n}/(${regulator.K}^${regulator.n}+${regulator.id}^${regulator.n})`}`;
      }
      const rate = (x, time) => {
        let value = evaluate(x, time);
        for (const regulator of regulation) {
          const s = Math.max(0, x[regulator.index]);
          const active = s === 0 ? 0 : 1 / (1 + (regulator.K / s) ** regulator.n);
          value *= regulator.kind === "activation" ? active : 1 - active;
        }
        if (!Number.isFinite(value)) throw new Error(`${reaction.id}: non-finite reaction rate at t=${time}. Check constants and denominators.`);
        return value;
      };
      return { id: reaction.id, text, rate };
    });
    const rates = (x, time) => reactions.map((reaction) => reaction.rate(x, time));
    const derivative = (time, x) => {
      const flux = rates(x, time);
      return matrix.map((row, index) => fixed[index] ? 0 : row.reduce((total, coefficient, column) => total + coefficient * flux[column], 0));
    };
    rates(initial, 0);
    const equations = matrix.map((row, index) => {
      const terms = row.flatMap((coefficient, column) => coefficient === 0 ? [] : [`${coefficient < 0 ? "-" : "+"} ${Math.abs(coefficient) === 1 ? "" : `${Math.abs(coefficient)}*`}v_${reactions[column].id}`]);
      return `d${species[index].id}/dt = ${fixed[index] ? "0 (fixed reservoir)" : terms.join(" ").replace(/^\+ /, "") || "0"}`;
    });
    return { species: species.map((node) => ({ id: node.id, name: node.name || node.id })), initial, fixed, matrix, reactions, rates, derivative, equations, warnings };
  }

  let solver;

  async function initializeSolver(bytes) {
    solver = undefined;
    const backend = typeof module !== "undefined" && module.exports ? require("./diffsol.js") : root.PathwayDiffsol;
    solver = await backend.create(bytes);
  }

  function solve(graph, options = {}) {
    return solveSystem(compile(graph, options.boundaries ?? null), options);
  }

  function solveSystem(system, options = {}) {
    const start = Number(options.start ?? 0), end = Number(options.end ?? 100);
    if (!Number.isFinite(start) || !Number.isFinite(end) || end <= start || !Number.isFinite(end - start)) throw new Error("End time must be finite and greater than start time.");
    const rtol = options.rtol ?? 1e-6;
    if (!(rtol > 0) || !Number.isFinite(rtol)) throw new Error("Relative tolerance must be positive.");
    const maxSteps = options.maxSteps ?? 100000;
    if (!Number.isInteger(maxSteps) || maxSteps < 1 || maxSteps > 1000000) throw new Error("The step limit must be an integer between 1 and 1000000.");
    if (!solver) throw new Error("Diffsol WASM is not initialized. Run the simulation worker over HTTP.");
    const trajectory = solver.integrate(system, { start, end, rtol, maxSteps });
    const { times: trajectoryTimes, values: states, steps } = trajectory;
    const values = system.observe ? states.map((row, i) => system.observe(row, trajectoryTimes[i])) : states;
    const fluxes = states.map((row, i) => system.rates(row, trajectoryTimes[i]));
    const ranges = system.species.map((_, index) => {
      let min = Infinity, max = -Infinity;
      values.forEach((row) => { min = Math.min(min, row[index]); max = Math.max(max, row[index]); });
      return { min, max };
    });
    let maxFlux = 0;
    fluxes.forEach((row) => row.forEach((value) => { maxFlux = Math.max(maxFlux, Math.abs(value)); }));
    const distances = [Array(system.reactions.length).fill(0)];
    for (let i = 1; i < trajectoryTimes.length; i++) {
      distances.push(system.reactions.map((_, j) => distances[i - 1][j] + (trajectoryTimes[i] - trajectoryTimes[i - 1])
        * (fluxes[i - 1][j] + fluxes[i][j]) / 2 / (maxFlux || 1) * 140));
    }
    return {
      times: trajectoryTimes, values, fluxes, distances, ranges, maxFlux,
      ...(system.observe ? { states } : {}),
      species: system.species, reactionIds: system.reactions.map((reaction) => reaction.id),
      fixed: system.fixed, boundaries: system.species.filter((_, i) => system.fixed[i]).map((node) => node.id),
      steps, solver: trajectory.solver, warnings: system.warnings,
    };
  }

  function sample(solution, time) {
    const t = Math.max(solution.times[0], Math.min(solution.times.at(-1), time));
    let left = 0, right = solution.times.length - 1;
    while (right - left > 1) { const middle = (left + right) >> 1; if (solution.times[middle] <= t) left = middle; else right = middle; }
    const fraction = solution.times[right] === solution.times[left] ? 1 : (t - solution.times[left]) / (solution.times[right] - solution.times[left]);
    const mix = (rows) => rows[left].map((value, i) => value + (rows[right][i] - value) * fraction);
    return { time: t, values: mix(solution.values), distances: mix(solution.distances), ...(solution.fluxes ? { fluxes: mix(solution.fluxes) } : {}), ...(solution.states ? { states: mix(solution.states) } : {}) };
  }

  const api = { compile, solve, solveSystem, sample, expression, initializeSolver };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.BioSimulation = api;
})(typeof globalThis !== "undefined" ? globalThis : this);
