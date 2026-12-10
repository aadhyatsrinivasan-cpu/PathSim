(function (root) {
  "use strict";
  function createSystem(module, model, options = {}) {
    const kernel = new module.SimulationKernel(JSON.stringify(model), Number(options.start ?? 0), JSON.stringify(options.boundaries ?? null));
    const info = JSON.parse(kernel.info());
    const state = values => Float64Array.from(values);
    return {
      ...info, kernel,
      reactions: info.reactionIds.map(id => ({ id })),
      derivative: (time, values) => Array.from(kernel.derivative(time, state(values))),
      rates: (values, time) => Array.from(kernel.rates(time, state(values))),
      observe: (values, time) => Array.from(kernel.observe(time, state(values))),
      parameterValues: (values, time) => Array.from(kernel.parameter_values(time, state(values))),
      nextBreakpoint: (time, end) => kernel.next_breakpoint(time, end),
      applyEvents: (time, values) => Array.from(kernel.apply_events(time, state(values))),
      perturb: (time, values, kind, id, value) => Array.from(kernel.perturb(time, state(values), kind, id, value)),
      controls: () => JSON.parse(kernel.info()),
      dispose: () => kernel.free(),
    };
  }
  root.PathwayRustSimulation = { createSystem };
  if (typeof module !== "undefined" && module.exports) module.exports = { createSystem };
})(globalThis);
