importScripts("diffsol.js?v=live-20261118", "simulation-core.js?v=live-20261118", "simulation-rust.js?v=live-20261118", "simulation-live.js?v=live-20261118");
let ready, live;
self.onmessage = async ({ data }) => {
  try {
    ready ??= (async () => {
      const response = await fetch("diffsol.wasm?v=live-20261118");
      if (!response.ok) throw new Error(`Cannot load Diffsol WASM (HTTP ${response.status}).`);
      const bytes = await response.arrayBuffer();
      await BioSimulation.initializeSolver(bytes);
      const solver = await PathwayDiffsol.create(bytes);
      const rust = await import("./egui/pathway_egui.js?v=toolbar-labels-20261210");
      await rust.default({module_or_path: new URL("./egui/pathway_egui_bg.wasm?v=toolbar-labels-20261210", self.location.href)});
      return { rust, solver };
    })();
    const { rust, solver } = await ready;
    if (data.kind === "advance") {
      if (!live) throw new Error("The live simulation is no longer available.");
      self.postMessage({ kind: "live", ...live.update(data.duration, data.changes) });
      return;
    }
    const system = PathwayRustSimulation.createSystem(rust, data.graph, data.options);
    if (data.options.live) {
      try { live = PathwayLive.createSession(solver, system, data.options); }
      catch (error) { system.dispose(); throw error; }
      self.postMessage({ kind: "live-started", solution: live.solution, controls: live.controls, state: live.state, observed: live.solution.values.at(-1), parameterValues: live.solution.parameterValues.at(-1), time: live.time });
      return;
    }
    try { self.postMessage({ solution: BioSimulation.solveSystem(system, data.options) }); }
    finally { system.dispose(); }
  } catch (error) {
    self.postMessage({ error: error.message });
  }
};
