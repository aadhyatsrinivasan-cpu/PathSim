(function (root) {
  "use strict";

  async function create(bytes) {
    let wasm, active;
    const view = (pointer, length) => new Float64Array(wasm.memory.buffer, pointer, length);
    const { instance } = await WebAssembly.instantiate(bytes, {
      pathway: {
        allow_negative(index) { return active.system.nonnegative?.[index] === false ? 1 : 0; },
        yield_requested() { return performance.now() >= (active.deadline ?? Infinity) ? 1 : 0; },
        derivative(time, input, output, length) {
          if (active.error) { view(output, length).fill(0); return; }
          try {
            const values = active.system.derivative(time, Array.from(view(input, length)));
            if (values.some((value) => !Number.isFinite(value))) throw new Error("Non-finite ODE derivative. Check reaction rates.");
            view(output, length).set(values);
          } catch (error) {
            active.error = error;
            view(output, length).fill(0);
          }
        },
        sample(time, pointer, length) {
          if (active.error) return;
          const values = Array.from(view(pointer, length));
          for (let i = 0; i < length; i++) {
            const initial = active.system.initial[i];
            const tolerance = initial === 0 ? 1e-14 : Math.max(1e-24, Math.abs(initial) * 1e-9);
            const nonnegative = active.system.nonnegative?.[i] !== false;
            if (!Number.isFinite(values[i]) || (nonnegative && values[i] < -tolerance)) {
              active.error = new Error(`Diffsol BDF produced an invalid or negative concentration at t=${time}. Check rates consuming exhausted species.`);
              return;
            }
            values[i] = active.system.fixed[i] ? initial : nonnegative ? Math.max(0, values[i]) : values[i];
          }
          if (active.times.length && time <= active.times.at(-1)) {
            active.error = new Error("Diffsol returned an invalid sample timeline.");
            return;
          }
          active.times.push(time);
          active.values.push(values);
        },
        report_error(pointer, length) {
          active.error ||= new Error(new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, pointer, length)));
        },
      },
    });
    wasm = instance.exports;
    function segment(system, { start, end, rtol, maxSteps }) {
        active = { system, times: [], values: [], error: undefined };
        const pointer = wasm.allocate(system.initial.length);
        try {
          view(pointer, system.initial.length).set(system.initial);
          const steps = wasm.solve(pointer, system.initial.length, start, end, rtol, maxSteps);
          if (active.error) throw active.error;
          if (steps < 0 || active.times.at(-1) !== end) throw new Error("Diffsol did not complete the requested trajectory.");
          return { times: active.times, values: active.values, steps, solver: "Diffsol BDF (Rust/WASM)" };
        } finally {
          wasm.release(pointer, system.initial.length);
          active = undefined;
        }
    }
    return {
      createLive(system, { start = 0, rtol = 1e-6, workMilliseconds = 12 } = {}) {
        let handle, time = start, state = system.initial.slice();
        system = { ...system, initial: state.slice() };
        function call(operation, input) {
          active = { system, times: [], values: [], deadline: performance.now() + workMilliseconds };
          const pointer = input ? wasm.allocate(input.length) : 0;
          try {
            if (input) view(pointer, input.length).set(input);
            const result = operation(pointer);
            if (active.error) throw active.error;
            if (result < 0) throw new Error("Live Diffsol operation failed.");
            return { result, times: active.times, values: active.values };
          } finally {
            if (input) wasm.release(pointer, input.length);
            active = undefined;
          }
        }
        handle = call(p => wasm.live_create(p, state.length, start, rtol), state).result;
        if (!handle) throw new Error("Could not create the live Diffsol session.");
        return {
          get time() { return time; },
          get state() { return state.slice(); },
          advance(end, limit = 32) {
            if (!handle) throw new Error("Live Diffsol session is closed.");
            const part = call(() => wasm.live_advance(handle, end, limit));
            if (part.times.length) {
              time = part.times.at(-1);
              state = part.values.at(-1).slice();
            }
            return { times: part.times, values: part.values, steps: part.result };
          },
          reset(values) {
            if (!handle) throw new Error("Live Diffsol session is closed.");
            call(p => wasm.live_reset(handle, p, values.length), values);
            state = values.slice();
            system.initial = state.slice();
          },
          dispose() { if (handle) wasm.live_free(handle); handle = 0; },
        };
      },
      integrate(system, options) {
        if (!system.applyEvents) return segment(system, options);
        const times = [], values = [];
        let current = options.start, initial = system.applyEvents(current, system.initial), steps = 0, breaks = 0;
        const append = (t, y) => { times.push(t); values.push(y.slice()); };
        while (current < options.end) {
          if (++breaks > 10000) throw new Error("Simulation event breakpoint limit exceeded.");
          const end = system.nextBreakpoint(current, options.end);
          if (!(end > current)) throw new Error("Event schedule did not advance.");
          const part = segment({ ...system, initial }, { ...options, start: current, end, maxSteps: options.maxSteps - steps });
          steps += part.steps;
          part.times.forEach((t, i) => { if (!times.length || t > times.at(-1)) append(t, part.values[i]); });
          current = end;
          const before = part.values.at(-1);
          initial = system.applyEvents(current, before);
          if (initial.some((v, i) => v !== before[i])) append(current, initial);
        }
        return { times, values, steps, solver: "Diffsol BDF (Rust/WASM)" };
      }
    };
  }

  if (typeof module !== "undefined" && module.exports) module.exports = { create };
  else root.PathwayDiffsol = { create };
})(typeof globalThis !== "undefined" ? globalThis : this);
