const PathwayBridge = (() => {
  const events = [];
  let worker, run = 0, currentModel, system, solution, rust;
  let liveBusy = false, pendingDuration = 0;
  const perturbations = new Map();
  const queue = (kind, data) => events.push({ kind, data });
  function execute(action, text) {
    try {
      const result = PathwayEditor.execute(action, JSON.parse(text));
      currentModel = result.model;
      system?.dispose?.();
      try { system = PathwayRustSimulation.createSystem(rust, currentModel); } catch { system = undefined; }
      return JSON.stringify(result);
    } catch (error) { return JSON.stringify({ error: error.message }); }
  }
  function download(blob, name) {
    const url = URL.createObjectURL(blob);
    const link = Object.assign(document.createElement("a"), { href: url, download: name });
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
  function cancel() {
    run++;
    worker?.terminate(); worker = undefined;
    liveBusy = false; pendingDuration = 0; perturbations.clear();
  }
  function advanceLive(duration = 0) {
    pendingDuration = Math.min(2, pendingDuration + duration);
    if (!worker || liveBusy || (!pendingDuration && !perturbations.size)) return;
    liveBusy = true;
    worker.postMessage({ kind: "advance", duration: pendingDuration, changes: [...perturbations.values()] });
    pendingDuration = 0; perturbations.clear();
  }
  function exportCsv() {
    if (!solution) return;
    const rows = [["time", ...solution.species.map(s => `concentration:${s.id}`), ...solution.reactionIds.map(id => `flux:${id}`)],
      ...solution.times.map((t, i) => [t, ...solution.values[i], ...solution.fluxes[i]])];
    download(new Blob([rows.map(row => row.map(v => `"${String(v).replaceAll('"', '""')}"`).join(",")).join("\r\n")], { type: "text/csv" }), "pathway-simulation.csv");
  }
  function canvasExport(data, print = false) {
    const canvas = document.createElement("canvas");
    canvas.width = 1600; canvas.height = 1000;
    const c = canvas.getContext("2d");
    c.fillStyle = "#ffffff"; c.fillRect(0, 0, canvas.width, canvas.height);
    if (data.kind === "plot") {
      if (!solution) throw new Error("Simulate before exporting a graph.");
      const view = data.view, hidden = new Set(data.hidden);
      const x = t => 80 + (t - view[0]) / (view[1] - view[0]) * 1460;
      const y = v => 920 - (v - view[2]) / (view[3] - view[2]) * 850;
      c.strokeStyle = "#64748b"; c.strokeRect(80, 70, 1460, 850);
      c.save(); c.beginPath(); c.rect(80, 70, 1460, 850); c.clip();
      solution.species.forEach((s, j) => {
        if (hidden.has(s.id)) return;
        const node = data.scene.nodes.find(n => n.primaryId === s.id);
        c.strokeStyle = node.color; c.lineWidth = 3; c.beginPath();
        solution.times.forEach((t, i) => { const q = [x(t), y(solution.values[i][j])]; if (i) c.lineTo(...q); else c.moveTo(...q); });
        c.stroke();
      });
      c.restore(); c.font = "18px sans-serif";
      solution.species.filter(s => !hidden.has(s.id)).forEach((s, i) => {
        const node = data.scene.nodes.find(n => n.primaryId === s.id);
        c.fillStyle = node.color; c.fillText(`${node.name} (${s.id})`, 80 + i * 260, 40);
      });
      c.fillStyle = "#334155"; c.fillText("Time", 750, 975); c.fillText("Concentration", 10, 30);
      c.textAlign = "center";
      for (const tick of data.xTicks || []) c.fillText(tick.label, x(tick.time), 945);
      c.textAlign = "left";
      for (let i = 0; i <= 5; i++) {
        c.fillText((view[2] + (view[3] - view[2]) * i / 5).toPrecision(4), 5, 920 - 850 * i / 5);
      }
    } else {
      const { scene, camera, area, time } = data;
      c.scale(1600 / area[0], 1000 / area[1]); c.translate(...camera.slice(0, 2)); c.scale(camera[2], camera[2]);
      const line = (points, color, width = 2) => { c.strokeStyle = color; c.lineWidth = width; c.beginPath(); points.forEach((p, i) => i ? c.lineTo(...p) : c.moveTo(...p)); c.stroke(); };
      const arrow = (tip, from, color, reverse = false) => {
        let dx = tip[0] - from[0], dy = tip[1] - from[1], length = Math.hypot(dx, dy) || 1;
        dx = dx / length * 11; dy = dy / length * 11;
        c.fillStyle = color; c.beginPath(); c.moveTo(...tip); c.lineTo(tip[0] - dx - dy / 2, tip[1] - dy + dx / 2); c.lineTo(tip[0] - dx + dy / 2, tip[1] - dy - dx / 2); c.closePath(); c.fill();
      };
      const sampled = solution ? BioSimulation.sample(solution, time) : undefined;
      for (const shape of data.backgroundShapes || []) {
        c.save(); c.globalAlpha = shape.opacity; c.fillStyle = shape.color; c.beginPath();
        const x = shape.x - shape.w / 2, y = shape.y - shape.h / 2;
        if (shape.shape === "circle" || shape.shape === "ellipse") {
          const rx = shape.shape === "circle" ? Math.min(shape.w, shape.h) / 2 : shape.w / 2;
          const ry = shape.shape === "circle" ? rx : shape.h / 2;
          c.ellipse(shape.x, shape.y, rx, ry, 0, 0, 2 * Math.PI);
        } else if (data.polygons?.[shape.shape]) {
          data.polygons[shape.shape].forEach(([a,b],i) => i ? c.lineTo(x+a*shape.w,y+b*shape.h) : c.moveTo(x+a*shape.w,y+b*shape.h));
        } else {
          c.roundRect(x, y, shape.w, shape.h, shape.shape === "rectangle" ? 0 : shape.shape === "capsule" ? Math.min(shape.w, shape.h) / 2 : Math.min(8, shape.w / 2, shape.h / 2));
        }
        c.closePath(); c.fill(); c.restore();
      }
      scene.legs.forEach(leg => {
        c.setLineDash(leg.style === "dashed" ? [10, 6] : leg.style === "dotted" ? [2, 5] : []);
        if (!sampled) line(leg.points, leg.color, leg.width);
        else {
          const idx = solution.reactionIds.indexOf(leg.id), flux = sampled.fluxes[idx];
          c.save(); c.globalAlpha = .22; c.setLineDash([]); line(leg.points, leg.color, leg.width);
          if (leg.product) arrow(leg.points.at(-1), leg.points.at(-2), leg.color);
          if (leg.reverse) arrow(leg.points[0], leg.points[1], leg.color);
          c.restore();
          const magnitude = Math.min(1, Math.abs(flux) / (solution.maxFlux || 1));
          const segments = leg.points.slice(1).map((p, i) => Math.hypot(p[0] - leg.points[i][0], p[1] - leg.points[i][1]));
          const length = segments.reduce((a, b) => a + b, 0);
          const count = flux === 0 || length <= 0 ? 0 : Math.max(2, Math.min(512, Math.ceil(length / 18)));
          const gap = length / (count || 1), phase = ((sampled.distances[idx] % gap) + gap) % gap;
          c.save(); c.globalAlpha = .3 + .7 * Math.sqrt(magnitude); c.setLineDash([]);
          for (let k = 0; k < count; k++) {
            let d = (phase + k * gap) % length;
            for (let i = 0; i < segments.length; i++) {
              if (d <= segments[i]) { const a = leg.points[i], b = leg.points[i + 1], f = d / (segments[i] || 1); c.fillStyle = leg.color; c.beginPath(); c.arc(a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, 2.6, 0, 2 * Math.PI); c.fill(); break; }
              d -= segments[i];
            }
          }
          c.restore();
        }
        if (!sampled && leg.product) arrow(leg.points.at(-1), leg.points.at(-2), leg.color);
        if (!sampled && leg.reverse) arrow(leg.points[0], leg.points[1], leg.color);
      });
      c.setLineDash([]);
      scene.regulators.forEach(r => {
        const color = r.kind === "inhibition" ? "#b91c1c" : "#15803d";
        line(r.points, color);
        const [a, b] = r.points, d = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
        if (r.kind === "inhibition") line([[b[0] - (b[1] - a[1]) / d * 7, b[1] + (b[0] - a[0]) / d * 7], [b[0] + (b[1] - a[1]) / d * 7, b[1] - (b[0] - a[0]) / d * 7]], color, 3);
        else arrow(b, a, color);
      });
      scene.nodes.forEach(node => {
        c.save(); c.beginPath();
        const x = node.x - node.w / 2, y = node.y - node.h / 2;
        if (["circle", "ellipse"].includes(node.shape)) c.ellipse(node.x, node.y, node.shape === "circle" ? Math.min(node.w, node.h) / 2 : node.w / 2, node.shape === "circle" ? Math.min(node.w, node.h) / 2 : node.h / 2, 0, 0, 2 * Math.PI);
        else if (data.polygons?.[node.shape]) data.polygons[node.shape].forEach(([a,b],i) => i ? c.lineTo(x+a*node.w,y+b*node.h) : c.moveTo(x+a*node.w,y+b*node.h));
        else c.roundRect(x, y, node.w, node.h, node.shape === "rectangle" ? 0 : node.shape === "capsule" ? Math.min(node.w, node.h) / 2 : 8);
        c.closePath(); c.fillStyle = "#f8fafc"; c.fill();
        if (sampled) {
          const f = data.nodeFills?.[node.primaryId] ?? 0;
          const polygon = data.polygons?.[node.shape];
          const height = node.shape === "circle" ? Math.min(node.w, node.h) : node.h;
          const top = polygon ? y + Math.min(...polygon.map(p => p[1])) * node.h : node.y - height / 2;
          const bottom = polygon ? y + Math.max(...polygon.map(p => p[1])) * node.h : node.y + height / 2;
          c.save(); c.clip(); c.globalAlpha = .5; c.fillStyle = node.color; c.fillRect(x, bottom - (bottom - top) * f, node.w, (bottom - top) * f); c.restore();
        }
        const boundary = node.isBoundary || scene.nodes.find(n => n.id === node.primaryId)?.isBoundary;
        c.strokeStyle = node.color; c.lineWidth = node.style?.borderWidth || 1.8;
        if (boundary) {
          c.lineWidth = Math.max(c.lineWidth, 2.5 / camera[2]);
          c.lineCap = "round";
          c.setLineDash([0, c.lineWidth * 2.5]);
        } else {
          c.setLineDash(node.isLocked || node.aliasOf ? [Math.max(5, c.lineWidth * 2), Math.max(3, c.lineWidth * 1.5)] : []);
        }
        c.stroke();
        c.restore();
      });
      scene.junctions.forEach(r => {
        c.fillStyle = r.junctionColor; if (r.visible) { c.beginPath(); c.arc(r.x, r.y, 5, 0, 2 * Math.PI); c.fill(); }
      });
      c.textAlign = "left"; c.textBaseline = "top";
      (data.labels || []).forEach(label => {
        const [left, top, right, bottom] = label.bounds;
        c.fillStyle = "#ffffff"; c.fillRect(left, top, right - left, bottom - top);
        c.fillStyle = label.color; c.font = `${label.size}px sans-serif`;
        label.text.split("\n").forEach((text, i) => c.fillText(text, label.x, label.y + i * label.size * 1.2));
      });
    }
    if (print) {
      const w = window.open("", "_blank");
      if (!w) throw new Error("Allow popups to print the diagram.");
      const image = new Image(); image.src = canvas.toDataURL(); image.style.width = "100%";
      w.document.body.append(image); image.onload = () => w.print();
    } else canvas.toBlob(blob => download(blob, data.kind === "plot" ? "pathway-graph.png" : "pathway-diagram.png"), "image/png");
  }
  function send(kind, text) {
    try {
      const data = JSON.parse(text || "{}");
      if (kind === "persist") { try { localStorage.setItem("pathway-egui-model", JSON.stringify(data)); } catch { queue("error", "Browser storage is unavailable; save JSON to retain your model."); } }
      else if (kind === "open") {
        const input = Object.assign(document.createElement("input"), { type: "file", accept: ".json,application/json" });
        input.onchange = async () => { try { queue("model", JSON.parse(await input.files[0].text())); } catch (e) { queue("error", e.message); } };
        input.click();
      } else if (kind === "open-antimony") {
        const input = Object.assign(document.createElement("input"), { type: "file", accept: ".ant,.txt,text/plain" });
        input.onchange = async () => { try { queue("antimony-file", await input.files[0].text()); } catch (e) { queue("error", e.message); } };
        input.click();
      } else if (kind === "save") download(new Blob([JSON.stringify(data, null, 2)], { type: "application/json" }), "pathway-model.json");
      else if (kind === "simulate") {
        cancel(); const token = run;
        worker = new Worker("simulation-worker.js?v=toolbar-labels-20261210");
        worker.onmessage = ({ data: result }) => {
          if (token !== run) return;
          if (result.kind === "live-started") {
            solution = result.solution;
            queue("live-started", result);
            return;
          }
          if (result.kind === "live") {
            liveBusy = false;
            PathwayLive.appendRows(solution, result.rows);
            solution.steps = result.steps;
            solution.perturbations.push(...result.perturbations);
            queue("live", result);
            advanceLive();
            return;
          }
          worker.terminate(); worker = undefined;
          if (result.error) queue("error", result.error);
          else {
            solution = result.solution;
            queue("simulation", { boundaries: data.options.boundaries, solution });
          }
        };
        worker.onerror = event => { if (token !== run) return; cancel(); queue("error", `Simulation worker failed: ${event.message}`); };
        worker.postMessage({ graph: data.model, options: data.options });
      } else if (kind === "cancel") cancel();
      else if (kind === "clear") { cancel(); solution = undefined; }
      else if (kind === "live-advance") advanceLive(data.duration);
      else if (kind === "live-perturb") {
        perturbations.set(`${data.kind}:${data.id}`, data);
        advanceLive();
      }
      else if (kind === "live-stop") cancel();
      else if (kind === "csv") exportCsv();
      else if (kind === "png" || kind === "print") canvasExport(data, kind === "print");
      else if (kind === "download-antimony") download(new Blob([data], { type: "text/plain" }), "pathway-model.ant");
      else if (kind === "sbml") {
        const xml = s => String(s).replace(/[<>&'"]/g, c => ({ "<":"&lt;",">":"&gt;","&":"&amp;","'":"&apos;",'"':"&quot;" })[c]);
        const primary = id => data.species.find(s=>s.id===id)?.aliasOf || id;
        const refs = ps => ps.map(p=>`<speciesReference species="${xml(primary(p.id))}" stoichiometry="${p.stoichiometry ?? 1}" constant="true"/>`).join("");
        const out = `<?xml version="1.0"?><sbml xmlns="http://www.sbml.org/sbml/level3/version2/core" level="3" version="2"><model id="pathway_model"><listOfCompartments><compartment id="cell" constant="true" size="1"/></listOfCompartments><listOfSpecies>${data.species.filter(s=>!s.aliasOf).map(s=>`<species id="${xml(s.id)}" compartment="cell" initialConcentration="${s.initialValue ?? 0}" boundaryCondition="${!!s.isBoundary}" constant="${!!s.isConstant}" hasOnlySubstanceUnits="false"/>`).join("")}</listOfSpecies><listOfReactions>${data.reactions.map(r=>`<reaction id="${xml(r.id)}" reversible="${!!r.isReversible}"><listOfReactants>${refs(r.reactants)}</listOfReactants><listOfProducts>${refs(r.products)}</listOfProducts><notes><body xmlns="http://www.w3.org/1999/xhtml"><p>Rate: ${xml(r.kineticLaw || "0")}</p></body></notes></reaction>`).join("")}</listOfReactions></model></sbml>`;
        download(new Blob([out], { type: "application/sbml+xml" }), "pathway-model.sbml");
      }
    } catch (error) { queue("error", error.message); }
  }
  return {
    execute, send, poll: () => JSON.stringify(events.splice(0)),
    registerRust: module => { rust = module; },
    rates: (values, time) => {
      try { return JSON.stringify(solution ? BioSimulation.sample(solution, time).fluxes : system.rates(JSON.parse(values), time)); }
      catch (error) { queue("error", error.message); return JSON.stringify(Array(currentModel.reactions.length).fill(0)); }
    },
    enqueue: queue,
    async start() {
      let saved;
      try { saved = JSON.parse(localStorage.getItem("pathway-egui-model")); } catch {}
      if (saved) queue("model", saved);
      else { const response = await fetch("models/model1.json"); if (!response.ok) throw new Error("Cannot load example model."); queue("model", await response.json()); }
    },
  };
})();
globalThis.PathwayBridge = PathwayBridge;
