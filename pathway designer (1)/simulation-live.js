(function (root) {
  "use strict";
  const historyKeys = ["times", "values", "states", "fluxes", "distances", "parameterValues"];
  function appendRows(solution, rows) {
    for (const row of rows) {
      for (const key of historyKeys) solution[key].push(row[key]);
      row.values.forEach((v, i) => {
        solution.ranges[i].min = Math.min(solution.ranges[i].min, v);
        solution.ranges[i].max = Math.max(solution.ranges[i].max, v);
      });
      for (const flux of row.fluxes) solution.maxFlux = Math.max(solution.maxFlux, Math.abs(flux));
    }
    const excess = solution.times.length - solution.historyLimit;
    if (excess > 0) for (const key of historyKeys) solution[key].splice(0, excess);
  }
  function createSession(solver, system, options = {}) {
    const start = Number(options.start ?? 0), end = Number(options.end ?? 100), rtol = options.rtol ?? 1e-6;
    const maxSteps = options.maxSteps ?? 1000000, historyLimit = options.historyLimit ?? 5000;
    if (!Number.isFinite(start) || !Number.isFinite(end) || end <= start || !Number.isFinite(end - start)) throw new Error("Invalid live simulation interval.");
    if (!Number.isFinite(rtol) || rtol <= 0 || !Number.isInteger(maxSteps) || maxSteps < 1 ||
        !Number.isInteger(historyLimit) || historyLimit < 2) throw new Error("Invalid live simulation settings.");
    const initial = system.applyEvents(start, system.initial);
    const integrator = solver.createLive({ ...system, initial }, { start, rtol, workMilliseconds: options.workMilliseconds ?? 12 });
    const solution = {
      live: true, historyLimit, times: [], values: [], states: [], fluxes: [], distances: [], parameterValues: [],
      species: system.species, reactionIds: system.reactionIds,
      ranges: system.species.map(() => ({ min: Infinity, max: -Infinity })), maxFlux: 0,
      fixed: system.fixed, boundaries: system.species.filter((_, i) => system.fixed[i]).map(s => s.id),
      steps: 0, solver: "Diffsol BDF live (Rust/WASM)", warnings: system.warnings, perturbations: [],
    };
    let rows = [], controls = system.controls(), closed = false, previous;
    function append(time, state) {
      const values = system.observe(state, time), fluxes = system.rates(state, time);
      const scale = Math.max(solution.maxFlux, ...fluxes.map(Math.abs), 1e-30);
      const distances = fluxes.map((flux, i) => previous
        ? previous.distances[i] + (time - previous.times) * (previous.fluxes[i] + flux) / 2 / scale * 140 : 0);
      const row = { times: time, values, states: state.slice(), fluxes, distances, parameterValues: system.parameterValues(state, time) };
      appendRows(solution, [row]);
      rows.push(row);
      previous = row;
    }
    append(start, initial);
    return {
      solution,
      get time() { return integrator.time; },
      get state() { return integrator.state; },
      get controls() { return controls; },
      update(duration = 0, changes = []) {
        if (closed) throw new Error("Live session is closed.");
        if (!Number.isFinite(duration) || duration < 0 || duration > 100) throw new Error("Invalid live advance duration.");
        rows = [];
        const errors = [], perturbations = [];
        // A slider drag can enqueue many values before the worker gets CPU time.
        const latest = new Map(changes.map(change => [`${change.kind}:${change.id}`, change]));
        for (const change of latest.values()) {
          try {
            const state = system.perturb(integrator.time, integrator.state, change.kind, change.id, change.value);
            integrator.reset(state);
            controls = system.controls();
            append(integrator.time, state);
            const record = { time: integrator.time, ...change };
            perturbations.push(record);
            solution.perturbations.push(record);
          } catch (error) { errors.push(error.message || String(error)); }
        }
        const target = Math.min(end, integrator.time + duration);
        let budget = 32;
        const deadline = performance.now() + 16;
        while (integrator.time < target && budget > 0) {
          if (solution.steps >= maxSteps) throw new Error("Live Diffsol step limit reached. Clear results to start a new experiment.");
          const stop = system.nextBreakpoint(integrator.time, target);
          if (!(stop > integrator.time)) throw new Error("Live event schedule did not advance.");
          const part = integrator.advance(stop, Math.min(budget, maxSteps - solution.steps));
          solution.steps += part.steps;
          budget -= part.steps;
          part.times.forEach((time, i) => append(time, part.values[i]));
          if (integrator.time === stop) {
            const before = integrator.state, after = system.applyEvents(stop, before);
            if (after.some((v, i) => v !== before[i])) {
              integrator.reset(after);
              append(stop, after);
            }
          }
          if (integrator.time < stop || performance.now() >= deadline) break;
        }
        return { rows, steps: solution.steps, controls: perturbations.length ? controls : undefined,
          state: integrator.state, observed: previous.values, parameterValues: previous.parameterValues, time: integrator.time, done: integrator.time >= end, perturbations, errors };
      },
      dispose() {
        if (closed) return;
        closed = true;
        integrator.dispose();
        system.dispose();
      },
    };
  }
  const api = { createSession, appendRows };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.PathwayLive = api;
})(globalThis);
