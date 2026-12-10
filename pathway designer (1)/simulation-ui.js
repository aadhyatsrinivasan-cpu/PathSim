const SimulationUI = (() => {
  const $ = (selector) => document.querySelector(selector);
  const plot = $("#concentration-plot");
  const dialog = $("#simulation-dialog");
  let system, solution, worker, fingerprint = "", playing = false, frameId, previousFrame;
  let currentTime = 0, currentSample, currentRates = [], pathCache = [];
  let graphView, plotDrag, hiddenTraces = new Set(), plotFingerprint = "";
  const graphBox = { left: 78, right: 976, top: 20, bottom: 302 };

  function scientificFingerprint() {
    return JSON.stringify({
      species: model.species.map((node) => ({ id: node.id, aliasOf: node.aliasOf, initialValue: node.initialValue ?? 0, isBoundary: node.isBoundary, isConstant: node.isConstant })),
      reactions: model.reactions.map((reaction) => ({
        id: reaction.id, reactants: reaction.reactants.map((p) => ({ id: p.id, stoichiometry: p.stoichiometry ?? 1 })),
        products: reaction.products.map((p) => ({ id: p.id, stoichiometry: p.stoichiometry ?? 1 })),
        kinetics: reaction.kinetics, kineticLaw: reaction.kineticLaw,
        modifiers: (reaction.modifiers || []).map((modifier) => ({ id: modifier.id, kind: modifier.kind, K: modifier.K, n: modifier.n })),
      })),
      parameters: model.parameters, assignmentRules: model.assignmentRules,
    });
  }

  function stop() {
    playing = false;
    cancelAnimationFrame(frameId);
    previousFrame = undefined;
    $("#play-pause").textContent = "Play";
  }

  function clear(message = "") {
    stop();
    if (worker) { worker.terminate(); worker = undefined; }
    solution = undefined; currentSample = undefined; currentRates = []; graphView = undefined; hiddenTraces.clear();
    world.classList.remove("simulation-active");
    $("#simulation-panel").hidden = true;
    $("#simulate").disabled = false;
    $("#simulation-run").disabled = false;
    $("#simulation-cancel").textContent = "Cancel";
    if (message) status.textContent = message;
  }

  function generated() {
    const equations = $("#generated-equations"), matrix = $("#generated-matrix");
    matrix.replaceChildren();
    if (!system) return;
    equations.textContent = [
      ...system.reactions.map((reaction) => `v_${reaction.id} = ${reaction.text}`),
      "", ...system.equations,
      "", ...system.warnings.map((warning) => `Note: ${warning}`),
    ].join("\n");
    const table = document.createElement("table");
    const caption = textElement("caption", "Stoichiometric matrix N (fixed species' physical stoichiometry is retained; their derivatives are overridden to zero)");
    table.append(caption);
    const header = document.createElement("tr");
    header.append(textElement("th", "Species / reaction"), ...system.reactions.map((reaction) => textElement("th", reaction.id)));
    table.append(header);
    system.species.forEach((node, index) => {
      const row = document.createElement("tr");
      row.append(textElement("th", node.id), ...system.matrix[index].map((value) => textElement("td", String(value))));
      table.append(row);
    });
    matrix.append(table);
  }

  function sync() {
    const next = scientificFingerprint();
    const changed = next !== fingerprint;
    if (changed) {
      fingerprint = next;
      if (solution || worker) clear("Network changed. Run Simulate again to regenerate the trajectory.");
    }
    try {
      system = BioSimulation.compile(model, solution?.boundaries ?? null);
      $("#model-validity").textContent = "Ready";
      $("#model-validity").className = "model-ready";
      generated();
    } catch (error) {
      system = undefined;
      $("#model-validity").textContent = "Needs attention";
      $("#model-validity").className = "model-error";
      $("#generated-equations").textContent = error.message;
      $("#generated-matrix").replaceChildren();
    }
    if (solution && system) {
      cachePaths();
      updateNetwork();
      const names = JSON.stringify(solution.species.map((node) => {
        const species = speciesById(node.id);
        return [speciesName(species), speciesColor(species)];
      }));
      if (names !== plotFingerprint) { plotFingerprint = names; legend(); drawPlot(); }
    }
  }

  function open() {
    stop();
    try {
      system = BioSimulation.compile(model);
      if (!system.reactions.length) throw new Error("Add at least one reaction before simulating.");
    } catch (error) {
      status.textContent = `Cannot simulate: ${error.message}`;
      $("#generated-model").open = true;
      sync();
      return;
    }
    const list = $("#boundary-species");
    list.replaceChildren();
    system.species.forEach((node, index) => {
      const species = speciesById(node.id);
      const label = document.createElement("label");
      label.className = "check-field";
      const input = document.createElement("input");
      input.type = "checkbox"; input.value = node.id;
      input.checked = Boolean(species.isBoundary || species.isConstant);
      input.disabled = Boolean(species.isConstant);
      const dot = document.createElement("span");
      dot.className = "species-swatch"; dot.style.backgroundColor = speciesColor(species);
      label.append(input, dot, `${speciesName(species)} (${node.id}) · initial ${displayValue(system.initial[index])}${species.isConstant ? " · Constant" : ""}`);
      list.append(label);
    });
    $("#simulation-error").textContent = "";
    if (!dialog.open) dialog.showModal();
  }

  $("#simulation-form").addEventListener("submit", (event) => {
    event.preventDefault();
    if (worker) return;
    const start = Number($("#simulation-start").value), end = Number($("#simulation-end").value);
    const boundaries = [...document.querySelectorAll("#boundary-species input:checked")].map((input) => input.value);
    try {
      if (!Number.isFinite(start) || !Number.isFinite(end) || end <= start) throw new Error("End time must be greater than start time.");
      BioSimulation.compile(model, boundaries);
      worker = new Worker("simulation-worker.js");
    } catch (error) { $("#simulation-error").textContent = error.message; return; }
    stop();
    $("#simulation-run").disabled = true; $("#simulate").disabled = true;
    $("#simulation-cancel").textContent = "Cancel solve";
    $("#simulation-error").textContent = "Solving the complete trajectory with Rust Diffsol BDF (WebAssembly). Playback begins only after the solver finishes.";
    const runFingerprint = scientificFingerprint();
    const runWorker = worker;
    worker.onmessage = ({ data }) => {
      if (worker !== runWorker) return;
      worker.terminate(); worker = undefined;
      $("#simulation-run").disabled = false; $("#simulate").disabled = false; $("#simulation-cancel").textContent = "Cancel";
      if (runFingerprint !== scientificFingerprint()) {
        $("#simulation-error").textContent = "The network changed while solving. Start a new simulation.";
        return;
      }
      if (data.error) { $("#simulation-error").textContent = data.error; return; }
      commit();
      model.species.filter((node) => !node.aliasOf).forEach((node) => { node.isBoundary = boundaries.includes(node.id); });
      fingerprint = scientificFingerprint();
      solution = data.solution;
      system = BioSimulation.compile(model, boundaries);
      currentTime = solution.times[0]; hiddenTraces.clear();
      $("#playback-speed").value = $("#simulation-speed").value;
      $("#playback-time").min = start; $("#playback-time").max = end;
      $("#simulation-panel").hidden = false;
      $("#simulation-info").textContent = `${solution.times.length} stored samples · ${solution.solver} · ${boundaries.length} reservoirs · ${solution.steps} accepted steps`;
      $("#simulation-error").textContent = "";
      dialog.close();
      resetGraph();
      legend();
      render();
      seek(start);
      play();
      status.textContent = `Simulation ready. ${solution.warnings.join(" ") || "Scrub the timeline to inspect concentrations and fluxes."}`;
    };
    worker.onerror = (event) => {
      event.preventDefault();
      if (worker !== runWorker) return;
      worker.terminate(); worker = undefined;
      $("#simulation-run").disabled = false; $("#simulate").disabled = false; $("#simulation-cancel").textContent = "Cancel";
      $("#simulation-error").textContent = `Solver worker failed: ${event.message}. Serve this website over HTTP.`;
    };
    worker.postMessage({ graph: deepCopy(model), options: { start, end, boundaries } });
  });

  function cancelSolve() {
    if (worker) { worker.terminate(); worker = undefined; }
    $("#simulation-run").disabled = false; $("#simulate").disabled = false; $("#simulation-cancel").textContent = "Cancel";
    dialog.close();
  }
  $("#simulation-cancel").addEventListener("click", cancelSolve);
  dialog.addEventListener("cancel", (event) => { event.preventDefault(); cancelSolve(); });
  $("#simulation-clear").addEventListener("click", () => { clear("Simulation results cleared."); render(); });

  function cachePaths() {
    world.classList.add("simulation-active");
    pathCache = [...world.querySelectorAll(".reaction-leg")].map((path) => ({
      path, length: path.getTotalLength(), reaction: solution.reactionIds.indexOf(path.dataset.reaction),
      particles: [],
    }));
    world.querySelectorAll(".flux-particle").forEach((particle) => particle.remove());
    pathCache.forEach((entry) => {
      for (let index = 0; index < 12; index++) {
        const particle = svg("circle", { r: 2.6, fill: entry.path.getAttribute("stroke"), class: "flux-particle", "pointer-events": "none", hidden: "" });
        entry.particles.push(particle); world.append(particle);
      }
    });
  }

  function updateNetwork() {
    if (!currentSample || !solution || !system) return;
    world.querySelectorAll(".species").forEach((group) => {
      const species = speciesById(group.dataset.species);
      const index = solution.species.findIndex((node) => node.id === primarySpecies(species).id);
      if (index < 0) return;
      const value = currentSample.values[index], range = solution.ranges[index];
      const fraction = range.max > range.min ? Math.max(0, Math.min(1, (value - range.min) / (range.max - range.min))) : value > 0 ? 1 : 0;
      const fill = group.querySelector(".concentration-fill");
      fill.setAttribute("y", species.h * (1 - fraction));
      fill.setAttribute("height", species.h * fraction);
      fill.setAttribute("opacity", "0.65");
      group.querySelector(".species-concentration").textContent = `[${primarySpecies(species).id}] = ${displayValue(value)}${solution.fixed[index] ? " (fixed)" : ""}`;
      group.querySelector("title").textContent = `${speciesName(species)}: ${displayValue(value)} at t=${displayValue(currentTime)}`;
    });
    pathCache.forEach((entry) => {
      const rate = currentRates[entry.reaction] ?? 0;
      const magnitude = Math.min(1, Math.abs(rate) / (solution.maxFlux || 1));
      const count = rate === 0 || entry.length < 1 ? 0 : Math.max(1, Math.ceil(12 * Math.sqrt(magnitude)));
      const distance = currentSample.distances[entry.reaction] || 0;
      entry.particles.forEach((particle, index) => {
        if (index >= count) { particle.setAttribute("hidden", ""); return; }
        particle.removeAttribute("hidden");
        const progress = ((distance / entry.length + index / count) % 1 + 1) % 1;
        const point = entry.path.getPointAtLength(progress * entry.length);
        particle.setAttribute("cx", point.x); particle.setAttribute("cy", point.y);
        particle.setAttribute("opacity", 0.3 + 0.7 * Math.sqrt(magnitude));
      });
    });
    world.querySelectorAll(".reaction-flux").forEach((label) => {
      const index = solution.reactionIds.indexOf(label.dataset.reaction);
      label.textContent = `v = ${displayValue(currentRates[index] ?? 0)}`;
    });
  }

  function seek(time) {
    if (!solution || !system || !Number.isFinite(time)) return;
    currentSample = BioSimulation.sample(solution, time);
    currentTime = currentSample.time;
    // Evaluate flux at the sampled state; no ODE steps occur in this path.
    currentRates = system.rates(currentSample.values, currentTime);
    $("#timeline").value = (currentTime - solution.times[0]) / (solution.times.at(-1) - solution.times[0]) * 1000;
    $("#playback-time").value = Number(currentTime.toPrecision(8));
    $("#timeline-label").textContent = `${displayValue(currentTime)} / ${displayValue(solution.times.at(-1))}`;
    updateNetwork();
    const cursor = plot.querySelector("#plot-cursor");
    if (cursor && graphView) {
      const x = plotX(currentTime);
      cursor.setAttribute("x1", x); cursor.setAttribute("x2", x);
      cursor.setAttribute("visibility", x < graphBox.left || x > graphBox.right ? "hidden" : "visible");
    }
  }

  function play() {
    if (!solution || playing) return;
    if (currentTime >= solution.times.at(-1)) seek(solution.times[0]);
    playing = true; previousFrame = undefined;
    $("#play-pause").textContent = "Pause";
    const tick = (timestamp) => {
      if (!playing || !solution) return;
      if (previousFrame !== undefined) {
        const elapsed = Math.min(0.1, (timestamp - previousFrame) / 1000);
        const speed = Number($("#playback-speed").value);
        seek(currentTime + elapsed * speed * (solution.times.at(-1) - solution.times[0]) / 20);
      }
      previousFrame = timestamp;
      if (currentTime >= solution.times.at(-1)) stop();
      else frameId = requestAnimationFrame(tick);
    };
    frameId = requestAnimationFrame(tick);
  }
  $("#play-pause").addEventListener("click", () => playing ? stop() : play());
  $("#rewind").addEventListener("click", () => { stop(); if (solution) seek(solution.times[0]); });
  $("#timeline").addEventListener("input", () => {
    stop();
    if (solution) seek(solution.times[0] + Number($("#timeline").value) / 1000 * (solution.times.at(-1) - solution.times[0]));
  });
  $("#playback-time").addEventListener("change", () => { stop(); seek(Number($("#playback-time").value)); });

  function resetGraph() {
    if (!solution) return;
    let max = 0;
    solution.ranges.forEach((range) => { max = Math.max(max, range.max); });
    graphView = { xmin: solution.times[0], xmax: solution.times.at(-1), ymin: 0, ymax: max ? max * 1.08 : 1 };
    drawPlot();
  }
  const plotX = (x) => graphBox.left + (x - graphView.xmin) / (graphView.xmax - graphView.xmin) * (graphBox.right - graphBox.left);
  const plotY = (y) => graphBox.bottom - (y - graphView.ymin) / (graphView.ymax - graphView.ymin) * (graphBox.bottom - graphBox.top);
  function graphPoint(event) {
    const point = new DOMPoint(event.clientX, event.clientY).matrixTransform(plot.getScreenCTM().inverse());
    return {
      x: point.x, y: point.y,
      time: graphView.xmin + (point.x - graphBox.left) / (graphBox.right - graphBox.left) * (graphView.xmax - graphView.xmin),
      concentration: graphView.ymin + (graphBox.bottom - point.y) / (graphBox.bottom - graphBox.top) * (graphView.ymax - graphView.ymin),
    };
  }
  function legend() {
    $("#plot-legend").replaceChildren();
    solution.species.forEach((node, index) => {
      const species = speciesById(node.id);
      const button = textElement("button", `${speciesName(species)}${solution.fixed[index] ? " (fixed)" : ""}`);
      button.type = "button";
      button.style.borderLeft = `8px solid ${speciesColor(species)}`;
      button.setAttribute("aria-pressed", String(!hiddenTraces.has(node.id)));
      button.addEventListener("click", () => {
        hiddenTraces.has(node.id) ? hiddenTraces.delete(node.id) : hiddenTraces.add(node.id);
        legend(); drawPlot();
      });
      $("#plot-legend").append(button);
    });
  }

  function drawPlot() {
    plot.replaceChildren();
    if (!solution || !graphView) return;
    plot.append(svg("rect", { width: 1000, height: 360, fill: "#fff" }));
    const defs = svg("defs"), clip = svg("clipPath", { id: "plot-area" });
    clip.append(svg("rect", { x: graphBox.left, y: graphBox.top, width: graphBox.right - graphBox.left, height: graphBox.bottom - graphBox.top }));
    defs.append(clip); plot.append(defs);
    for (let index = 0; index <= 5; index++) {
      const x = graphBox.left + index / 5 * (graphBox.right - graphBox.left);
      const y = graphBox.bottom - index / 5 * (graphBox.bottom - graphBox.top);
      plot.append(svg("line", { x1: x, x2: x, y1: graphBox.top, y2: graphBox.bottom, stroke: "#dce4ee" }));
      plot.append(svg("line", { x1: graphBox.left, x2: graphBox.right, y1: y, y2: y, stroke: "#dce4ee" }));
      const time = svg("text", { x, y: 323, "text-anchor": "middle", "font-size": 12, fill: "#40516a" });
      time.textContent = displayValue(graphView.xmin + index / 5 * (graphView.xmax - graphView.xmin));
      const concentration = svg("text", { x: graphBox.left - 8, y: y + 4, "text-anchor": "end", "font-size": 12, fill: "#40516a" });
      concentration.textContent = displayValue(graphView.ymin + index / 5 * (graphView.ymax - graphView.ymin));
      plot.append(time, concentration);
    }
    const traces = svg("g", { "clip-path": "url(#plot-area)" });
    solution.species.forEach((node, column) => {
      if (hiddenTraces.has(node.id)) return;
      // Retain all computed samples; view changes never alter the trajectory.
      const points = solution.times.map((t, index) => `${plotX(t)},${plotY(solution.values[index][column])}`).join(" ");
      traces.append(svg("polyline", { points, fill: "none", stroke: speciesColor(speciesById(node.id)), "stroke-width": 2, "data-trace": node.id }));
    });
    traces.append(svg("line", { id: "plot-cursor", x1: plotX(currentTime), x2: plotX(currentTime), y1: graphBox.top, y2: graphBox.bottom, stroke: "#172033", "stroke-width": 1.5, "stroke-dasharray": "5 3" }));
    plot.append(traces);
    const timeLabel = svg("text", { x: 520, y: 350, "text-anchor": "middle", "font-size": 13 });
    timeLabel.textContent = "Time";
    const concentrationLabel = svg("text", { x: 15, y: 160, transform: "rotate(-90 15 160)", "text-anchor": "middle", "font-size": 13 });
    concentrationLabel.textContent = "Concentration";
    plot.append(timeLabel, concentrationLabel);
  }

  plot.addEventListener("pointerdown", (event) => {
    if (!solution || event.button !== 0) return;
    const point = graphPoint(event);
    plotDrag = { x: point.x, y: point.y, view: { ...graphView } };
    plot.setPointerCapture(event.pointerId);
  });
  plot.addEventListener("pointermove", (event) => {
    if (!solution) return;
    const point = graphPoint(event);
    if (plotDrag) {
      const dx = (point.x - plotDrag.x) / (graphBox.right - graphBox.left) * (plotDrag.view.xmax - plotDrag.view.xmin);
      const dy = (point.y - plotDrag.y) / (graphBox.bottom - graphBox.top) * (plotDrag.view.ymax - plotDrag.view.ymin);
      graphView = { xmin: plotDrag.view.xmin - dx, xmax: plotDrag.view.xmax - dx, ymin: plotDrag.view.ymin + dy, ymax: plotDrag.view.ymax + dy };
      drawPlot(); return;
    }
    if (point.x < graphBox.left || point.x > graphBox.right || point.y < graphBox.top || point.y > graphBox.bottom) { $("#plot-tooltip").hidden = true; return; }
    const sample = BioSimulation.sample(solution, point.time);
    let nearest = -1, distance = Infinity;
    solution.species.forEach((node, index) => {
      if (hiddenTraces.has(node.id)) return;
      const diff = Math.abs(plotY(sample.values[index]) - point.y);
      if (diff < distance) { distance = diff; nearest = index; }
    });
    if (nearest < 0) return;
    const species = speciesById(solution.species[nearest].id);
    const tooltip = $("#plot-tooltip");
    tooltip.hidden = false;
    tooltip.textContent = `${speciesName(species)} · t=${displayValue(sample.time)} · concentration=${displayValue(sample.values[nearest])}`;
    tooltip.style.left = `${Math.max(0, Math.min(event.offsetX + 10, plot.clientWidth - 260))}px`;
    tooltip.style.top = "10px";
  });
  const endPan = () => { plotDrag = undefined; };
  plot.addEventListener("pointerup", endPan); plot.addEventListener("pointercancel", endPan);
  plot.addEventListener("pointerleave", () => { $("#plot-tooltip").hidden = true; });
  plot.addEventListener("wheel", (event) => {
    if (!solution) return;
    event.preventDefault();
    const point = graphPoint(event), factor = event.deltaY < 0 ? 0.8 : 1.25;
    const span = (graphView.xmax - graphView.xmin) * factor;
    if (span < (solution.times.at(-1) - solution.times[0]) * 1e-6 || span > (solution.times.at(-1) - solution.times[0]) * 100) return;
    const yspan = (graphView.ymax - graphView.ymin) * factor;
    if (!Number.isFinite(yspan) || yspan <= 0) return;
    graphView = {
      xmin: point.time + (graphView.xmin - point.time) * factor,
      xmax: point.time + (graphView.xmax - point.time) * factor,
      ymin: point.concentration + (graphView.ymin - point.concentration) * factor,
      ymax: point.concentration + (graphView.ymax - point.concentration) * factor,
    };
    drawPlot();
  }, { passive: false });
  plot.addEventListener("dblclick", (event) => { if (solution) { stop(); seek(graphPoint(event).time); } });
  $("#plot-reset").addEventListener("click", resetGraph);
  const csvCell = (value) => `"${String(value).replace(/"/g, '""')}"`;
  $("#plot-csv").addEventListener("click", () => {
    if (!solution) return;
    const header = ["time", ...solution.species.map((node) => `concentration:${node.id}`), ...solution.reactionIds.map((id) => `flux:${id}`)];
    const rows = [header.map(csvCell).join(","), ...solution.times.map((t, index) => [t, ...solution.values[index], ...solution.fluxes[index]].join(","))];
    download(new Blob([rows.join("\r\n")], { type: "text/csv;charset=utf-8" }), "pathway-simulation.csv");
  });
  $("#plot-png").addEventListener("click", () => {
    if (!solution) return;
    const clone = plot.cloneNode(true);
    clone.setAttribute("xmlns", svgNs); clone.setAttribute("width", "1600"); clone.setAttribute("height", "650");
    clone.setAttribute("viewBox", "0 0 1000 406");
    const labels = svg("text", { x: 78, y: 378, "font-size": 12 });
    solution.species.filter((node) => !hiddenTraces.has(node.id)).forEach((node, index) => {
      const span = svg("tspan", { x: 78 + index % 5 * 180, y: 378 + Math.floor(index / 5) * 18, fill: speciesColor(speciesById(node.id)) });
      span.textContent = speciesName(speciesById(node.id)); labels.append(span);
    });
    const height = 380 + Math.ceil(solution.species.length / 5) * 18;
    clone.setAttribute("viewBox", `0 0 1000 ${height}`);
    clone.setAttribute("height", String(height * 1.6)); clone.append(labels);
    const url = URL.createObjectURL(new Blob([new XMLSerializer().serializeToString(clone)], { type: "image/svg+xml" }));
    const image = new Image();
    image.onload = () => {
      const output = document.createElement("canvas");
      output.width = 1600; output.height = Math.ceil(height * 1.6);
      const ctx = output.getContext("2d");
      ctx.fillStyle = "#fff"; ctx.fillRect(0, 0, output.width, output.height);
      ctx.drawImage(image, 0, 0, output.width, output.height);
      output.toBlob((blob) => { if (blob) download(blob, "pathway-concentrations.png"); }, "image/png");
      URL.revokeObjectURL(url);
    };
    image.onerror = () => { URL.revokeObjectURL(url); status.textContent = "Could not export the concentration graph."; };
    image.src = url;
  });

  sync();
  return { sync, open, seek, pause: stop, clear, get solution() { return solution; }, get currentTime() { return currentTime; }, get playing() { return playing; } };
})();
