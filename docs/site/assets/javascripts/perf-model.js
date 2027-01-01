// The Performance model page (#perf-model). It draws docs/site/assets/performance-model.json, which
// docs/scripts/performance_model.py makes on every build (schema perf-model-readout/v1). One
// contract is shown at a time, so that streaming, fresh and command figures never share a chart.
(() => {
  "use strict";
  const version = document.currentScript?.src
    ? new URL(document.currentScript.src).searchParams.get("v") : null;
  const NS = "http://www.w3.org/2000/svg";
  const CLASS = {
    frozen_prediction: ["Forecast", "is-key"],
    retrospective_replay: ["Retrospective", ""],
    calibration_fit: ["Fitted", ""],
    none: ["Planned", ""],
  };
  const STATUS = {
    current: ["Current", "is-good"],
    provisional: ["Provisional", "is-warn"],
    invalidated: ["Invalidated", "is-bad"],
    stale: ["Stale", "is-bad"],
    unknown: ["Unknown", "is-bad"],
  };
  const COUNTERS = {
    Ir: "Instructions", Dr: "Data reads", Dw: "Data writes",
    DLmr: "Last-level read misses", DLmw: "Last-level write misses", Bcm: "Branches mispredicted",
    mmap_anon_calls: "Memory mappings made", mmap_anon_mb: "Memory mapped, MB",
    mremap_calls: "Mappings resized", munmap_calls: "Mappings released", thread_clones: "Threads started",
  };
  // [key, label, unit, values by build or one ratio, format]
  const HARDWARE = [
    ["cpus", "CPUs busy", "CPUs", (v) => v.toFixed(1)],
    ["gbps", "Speed", "GB/s", (v) => v.toFixed(2)],
    ["rss_mib", "Peak memory", "MiB", (v) => v.toFixed(0)],
    ["minflt", "Page faults", "thousands", (v) => (v / 1000).toFixed(1)],
  ];

  // [label, the account's stages in it]. Colours follow this order, whatever is shown
  const STAGES = [
    ["Finding block starts", ["search"]],
    ["Huffman decoding, pass 1", ["huffman", "tables"]],
    ["Decoding in one pass", ["one_pass"]],
    ["Replaying matches", ["replay"]],
    ["Checksum", ["checksum"]],
    ["Buffers and writing", ["placement", "write"]],
    ["Start, end and hand-over", ["startup", "teardown", "handover"]],
  ];
  const MODELS = [["stages", "Stage model"], ["rate", "One rate per byte"], ["fixed+rate", "A fixed cost and a rate"]];

  let data, root;
  const state = { contract: "fresh", view: "gbps", work: "wd_like_64m", threads: 10, hw: "cpus", corpus: "wd-256", counter: "multi_chunk_16m", status: "all", stageFile: "wd-256" };

  const h = (tag, attrs = {}, ...kids) => {
    const svg = ["svg", "g", "line", "path", "circle", "rect", "text"].includes(tag);
    const e = svg ? document.createElementNS(NS, tag) : document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) {
      if (v === null || v === undefined || v === false) continue;
      if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
      else e.setAttribute(k, v === true ? "" : v);
    }
    e.append(...kids.flat(9).filter((c) => c !== null && c !== undefined && c !== false));
    return e;
  };
  const name = (w) => data.extensions.workload_labels[w] || w;
  const label = (c) => data.extensions.contracts[c].label;
  const pill = ([text, cls]) => h("span", { class: `pm-pill ${cls}` }, text);
  const signed = (v, d = 1) => {
    const text = Math.abs(v).toFixed(d);
    return +text ? `${v > 0 ? "+" : "−"}${text}` : text;
  };
  const link = (path, text) => h("a", { href: `${data.project.repo}/blob/master/${path}` }, text);
  const mean = (xs) => xs.reduce((a, b) => a + b, 0) / xs.length;
  const count = (v) => (Math.abs(v) >= 1e6 ? `${(v / 1e6).toFixed(Math.abs(v) >= 1e8 ? 0 : 1)}M`
    : Math.abs(v) >= 1e4 ? `${(v / 1e3).toFixed(0)}k` : `${+v.toFixed(1)}`);

  // ------------------------------------------------------------------ parts

  const choice = (key, text, options) => {
    const pick = (v) => {
      state[key] = v;
      render();
      root.querySelector(`[data-choice="${key}"] [aria-checked="true"]`)?.focus({ preventScroll: true });
    };
    return h("div", { class: "pm-seg", role: "radiogroup", "aria-label": text, "data-choice": key },
      options.map(([v, t], i) => h("button", {
        type: "button", role: "radio", "aria-checked": String(state[key] === v), tabindex: state[key] === v ? 0 : -1,
        onclick: () => pick(v),
        onkeydown: (ev) => {
          const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[ev.key];
          if (!step) return;
          ev.preventDefault();
          pick(options[(i + step + options.length) % options.length][0]);
        },
      }, t)));
  };
  const picker = (key, text, options) => h("select", {
    "aria-label": text,
    "data-pick": key,
    onchange: (ev) => {
      state[key] = ev.target.value;
      render();
      root.querySelector(`[data-pick="${key}"]`)?.focus({ preventScroll: true });
    },
  }, options.map(([v, t]) => h("option", { value: v, selected: state[key] === v }, t)));
  const legend = (items) => h("div", { class: "pm-legend" }, items.map(([text, colour, kind = ""]) =>
    h("span", {}, h("i", { class: `pm-key ${kind}`, style: kind ? `border-color:${colour}` : `background:${colour}` }), text)));
  const rows = (head, body, stack = false) => h("table", { class: `pm-rows${stack ? " is-stack" : ""}` },
    h("thead", {}, h("tr", {}, head.map((t) => h("th", { class: t.startsWith("#") ? "is-num" : null, scope: "col" }, t.replace("#", ""))))),
    h("tbody", {}, body.map((r) => h("tr", {}, r.map((c, i) => h(i ? "td" : "th", {
      class: head[i].startsWith("#") ? "is-num" : null, scope: i ? null : "row", "data-label": i ? head[i].replace("#", "") : null,
    }, c))))));

  const tipFor = (panel) => {
    const tip = h("div", { class: "pm-tip", hidden: true, role: "status" });
    panel.append(tip);
    return {
      show(mark, title, lines) {
        tip.replaceChildren(h("b", {}, title), ...lines.map((t) => h("div", {}, t)));
        tip.hidden = false;
        const p = panel.getBoundingClientRect(), m = mark.getBoundingClientRect();
        const x = m.left + m.width / 2 - p.left, room = p.width - tip.offsetWidth - 4;
        tip.style.left = `${Math.max(4, Math.min(room, x + 14 > room ? x - tip.offsetWidth - 14 : x + 14))}px`;
        tip.style.top = `${Math.max(4, m.top - p.top + Math.min(m.height / 3, 60))}px`;
      },
      hide() { tip.hidden = true; },
    };
  };
  const hover = (mark, tip, title, lines) => {
    for (const ev of ["pointerenter", "focus", "click"]) mark.addEventListener(ev, () => tip.show(mark, title, lines));
    for (const ev of ["pointerleave", "blur"]) mark.addEventListener(ev, () => tip.hide());
  };
  const scale = (max) => {
    const step = [1, 2, 2.5, 5, 10].map((m) => m * 10 ** Math.floor(Math.log10(max / 4))).find((s) => max / s <= 5);
    return Array.from({ length: Math.ceil(max / step - 1e-9) + 1 }, (_, i) => +(i * step).toFixed(6));
  };

  // Lines by thread count. series: {text, colour, dash, points: [{t, v, ci}]}
  const lines = (panel, series, unit, fmt, extra = () => []) => {
    const tip = tipFor(panel), W = Math.max(280, panel.clientWidth - 30), H = W < 480 ? 230 : 290;
    const ts = [...new Set(series.flatMap((s) => s.points.map((p) => p.t)))].sort((a, b) => a - b);
    const top = scale(Math.max(...series.flatMap((s) => s.points.map((p) => p.ci?.[1] ?? p.v))) * 1.02);
    const L = 44, R = 14, T = 28, B = 40, end = top[top.length - 1];
    const x = (t) => L + ((t - ts[0]) / (ts[ts.length - 1] - ts[0])) * (W - L - R);
    const y = (v) => H - B - (v / end) * (H - T - B);
    const svg = h("svg", { viewBox: `0 0 ${W} ${H}`, role: "group", "aria-label": `${series.map((s) => s.text).join(" and ")}, ${unit}, by threads` });
    for (const v of top) svg.append(h("line", { class: v ? "pm-grid" : "pm-axis", x1: L, x2: W - R, y1: y(v), y2: y(v) }),
      h("text", { x: L - 8, y: y(v) + 4, "text-anchor": "end" }, String(v)));
    svg.append(h("text", { x: 0, y: 14 }, unit), h("text", { x: (L + W - R) / 2, y: H - 4, "text-anchor": "middle" }, "Threads"));
    let last = -99;
    for (const t of ts) if (x(t) - last > 18) { svg.append(h("text", { x: x(t), y: H - B + 17, "text-anchor": "middle" }, String(t))); last = x(t); }
    for (const s of series) {
      svg.append(h("path", { class: `pm-line${s.dash ? " pm-dash" : ""}`, stroke: s.colour, d: s.points.map((p, i) => `${i ? "L" : "M"}${x(p.t)},${y(p.v)}`).join("") }));
      for (const p of s.points) {
        if (p.ci) svg.append(h("line", { stroke: s.colour, "stroke-width": 2, x1: x(p.t), x2: x(p.t), y1: y(p.ci[0]), y2: y(p.ci[1]) }));
        svg.append(h("circle", { class: s.dash ? "pm-hollow" : "pm-dot", cx: x(p.t), cy: y(p.v), r: 4.5, [s.dash ? "stroke" : "fill"]: s.colour }));
      }
    }
    ts.forEach((t, i) => {
      const a = i ? (x(ts[i - 1]) + x(t)) / 2 : L - 6, b = i < ts.length - 1 ? (x(t) + x(ts[i + 1])) / 2 : W - R + 6;
      const at = series.map((s) => [s, s.points.find((p) => p.t === t)]).filter(([, p]) => p);
      const text = at.map(([s, p]) => `${s.text}: ${fmt(p.v)}${p.ci ? ` [${fmt(p.ci[0])}, ${fmt(p.ci[1])}]` : ""}`);
      const title = `${t} thread${t === 1 ? "" : "s"}`, more = [...text, ...extra(t)];
      const cross = h("line", { class: "pm-cross", x1: x(t), x2: x(t), y1: T, y2: H - B, visibility: "hidden" });
      const hit = h("rect", { class: "pm-hit", x: a, y: T, width: b - a, height: H - T - B, tabindex: 0, role: "img", "aria-label": `${title}. ${more.join(". ")}` });
      hover(hit, tip, title, more);
      for (const ev of ["pointerenter", "focus"]) hit.addEventListener(ev, () => cross.setAttribute("visibility", "visible"));
      for (const ev of ["pointerleave", "blur"]) hit.addEventListener(ev, () => cross.setAttribute("visibility", "hidden"));
      svg.append(cross, hit);
    });
    panel.append(svg);
  };

  // ------------------------------------------------------------------ sections

  const section = (title, lead) => {
    const s = h("section", {}, h("h2", { id: title.toLowerCase().replace(/[^a-z0-9]+/g, "-") }, title), lead && h("p", { class: "pm-lead" }, lead));
    root.append(s);
    return s;
  };
  const panel = (parent, ...kids) => { const p = h("div", { class: "pm-panel" }, kids); parent.append(p); return p; };
  const tiles = (parent, items) => parent.append(h("div", { class: "pm-tiles" }, items.map(([v, t]) => h("div", { class: "pm-tile" }, h("b", {}, v), h("span", {}, t)))));

  const headline = () => {
    const curves = data.machine_observations.release_curves, newest = Object.keys(curves).pop(), c = state.contract;
    const measured = curves[newest].tracks[c].map((p) => ({ t: p.threads, v: p.gbps[0], ci: p.gbps.slice(1) }));
    const study = data.evaluations.find((e) => e.contract === c && e.machine.startsWith("i9") && e.unit === "GB/s" && e.validation_class === "frozen_prediction");
    const gb = (v) => v.toFixed(2);
    if (!study) {
      const ratios = data.evaluations.some((e) => e.contract === c && e.machine.startsWith("i9") && e.validation_class === "frozen_prediction");
      const s = section("Forecast and i9 result", `${ratios ? "Nobody forecast this whole curve before it was measured. The forecasts for single changes to this contract are in the next section." : "Nobody forecast this contract on the i9 before measuring it, so there is no forecast to check."} This is what ${newest} measured.`);
      const p = panel(s);
      lines(p, [{ text: `${newest}, measured`, colour: "var(--pm-c1)", points: measured }], "GB/s", gb);
      p.append(h("p", { class: "pm-note" }, `${name("wd-256")}. Whiskers are 95% intervals. `, h("a", { href: curves[newest].bundle }, "Receipt")));
      return;
    }
    const cores = 10, near = study.cells.filter((k) => k.threads <= cores), far = study.cells.filter((k) => k.threads > cores);
    const off = (ks) => mean(ks.map((k) => Math.abs(k.error_pct)));
    const pair = data.evaluations.find((e) => e.contract === c && e.machine.startsWith("i9") && e.unit === "time ratio");
    const worst = far.reduce((a, b) => (Math.abs(a.error_pct) > Math.abs(b.error_pct) ? a : b));
    const s = section("Forecast and i9 result",
      `${study.finding} On ${worst.threads} threads ${study.release} reached ${gb(worst.measured)} GB/s, not ${gb(worst.predicted)}.`);
    tiles(s, [
      [`${off(near).toFixed(1)}%`, `mean error, 1 to ${cores} threads`],
      [`${off(far).toFixed(0)}%`, `mean error, ${far[0].threads} to ${far[far.length - 1].threads} threads`],
      [`${pair.summary.direction_right} of ${pair.summary.direction_decided}`, "thread counts where faster or slower than 0.1.2 was forecast rightly"],
    ]);
    const p = panel(s, h("div", { class: "pm-controls" }, choice("view", "Scale", [["gbps", "Speed"], ["ratio", "Time against 0.1.2"]])));
    const shown = state.view === "ratio" ? pair : study, fmt = state.view === "ratio" ? (v) => v.toFixed(3) : gb;
    lines(p, [
      { text: "Forecast", colour: "var(--pm-c4)", dash: true, points: shown.cells.map((k) => ({ t: k.threads, v: k.predicted })) },
      { text: "Measured", colour: "var(--pm-c1)", points: shown.cells.map((k) => ({ t: k.threads, v: k.measured, ci: k.ci95 })) },
    ], shown.unit === "GB/s" ? "GB/s" : "Time ratio, lower is faster", fmt, (t) => {
      const k = shown.cells.find((q) => q.threads === t);
      return [`Forecast error: ${signed(k.error_pct)}%`];
    });
    p.append(legend([["Forecast", "var(--pm-c4)", "is-dash"], ["Measured", "var(--pm-c1)", "is-line"]]),
      h("p", { class: "pm-note" }, `${name("wd-256")}. Whiskers are 95% intervals, most too small to see. Forecast committed ${shown.frozen.slice(0, 10)} at ${shown.frozen.slice(11, 16)} UTC, measured ${shown.measured.slice(0, 10)} at ${shown.measured.slice(11, 16)} UTC. `,
        link(shown.source, "Forecast"), ", ", h("a", { href: shown.receipt }, "receipt"), "."),
      state.view === "ratio" ? h("p", { class: "pm-note" }, `The paired run's own verdict was ${data.extensions.fresh_forecast_run.verdict}. That was about whether to adopt the change. `, h("a", { href: data.extensions.fresh_forecast_run.result }, "Why it shipped"), ".") : "");
  };

  const errorText = (e) => {
    const m = e.summary;
    if (!m.n_measured) return "nothing measured yet";
    if (m.exact !== undefined) return `${m.exact} of ${m.n_measured} exact`;
    if (e.unit === "ms") return `${m.mae.toFixed(0)} ms mean error`;
    return `${m.median_ape_pct.toFixed(1)}% median error`;
  };
  const strip = (p, tip, study) => {
    const W = Math.max(260, p.clientWidth - 30), H = 46, lim = 50, pad = 14;
    const x = (v) => pad + ((Math.max(-lim, Math.min(lim, v)) + lim) / (2 * lim)) * (W - 2 * pad);
    const svg = h("svg", { viewBox: `0 0 ${W} ${H}`, role: "group", "aria-label": `Forecast error of each result: ${study.title}` });
    for (const v of [-50, -25, 0, 25, 50]) svg.append(h("line", { class: v ? "pm-grid" : "pm-axis", x1: x(v), x2: x(v), y1: 4, y2: 28 }),
      h("text", { x: x(v), y: 43, "text-anchor": v === -50 ? "start" : v === 50 ? "end" : "middle" }, `${signed(v, 0)}%`));
    const colour = study.validation_class === "frozen_prediction" ? "var(--pm-c4)" : "var(--pm-old)";
    for (const k of study.cells) {
      const out = Math.abs(k.error_pct) > lim, cx = x(k.error_pct), way = Math.sign(k.error_pct);
      const mark = out
        ? h("path", { d: `M${cx - 5 * way},10L${cx + 6 * way},16L${cx - 5 * way},22Z`, fill: colour, "fill-opacity": .75, tabindex: 0, role: "img" })
        : h("circle", { cx, cy: 16, r: 5, fill: colour, "fill-opacity": .55, tabindex: 0, role: "img" });
      const title = `${name(k.workload)}, ${k.threads} thread${k.threads === 1 ? "" : "s"}`;
      const said = [`Forecast ${k.predicted.toFixed(3)}, measured ${k.measured.toFixed(3)}`, `Error ${signed(k.error_pct)}%`];
      if (k.split === "train") said.push("One of the files that fitted the prices");
      mark.setAttribute("aria-label", `${title}. ${said.join(". ")}`);
      hover(mark, tip, title, said);
      svg.append(mark);
    }
    p.append(svg);
  };
  const accuracy = () => {
    const all = [...data.evaluations, ...data.extensions.planned_studies].filter((e) => e.contract === state.contract);
    const s = section("How accurate the forecasts were", all.some((e) => e.unit.includes("ratio") || e.unit === "GB/s")
      ? "Each dot is one file at one thread count. A dot right of 0 means that the forecast was too high."
      : "Each row is one file, on one thread.");
    const p = panel(s);
    all.forEach((e) => {
      const box = h("div", { class: "pm-study" });
      p.append(box);
      box.append(h("div", { class: "pm-study-head" }, h("b", {}, e.title), pill(CLASS[e.validation_class]), h("span", { class: "pm-right" }, errorText(e))));
      if (e.unit === "ms") {
        box.append(rows(["File", "#Forecast ms", "#Measured ms"], e.cells.map((k) => [name(k.workload), signed(k.predicted, 0), signed(k.measured, 0)])));
      } else if (e.unit !== "calls" && e.summary.n_measured) strip(box, tipFor(p), e);
      const m = e.summary, facts = [];
      if (m.heldout_median_ape_pct !== undefined) facts.push(`${m.heldout_median_ape_pct.toFixed(1)}% median on the ${m.n_heldout} results whose files didn't fit the prices.`);
      const dirLabel = e.unit.includes("RSS") ? "lower or higher RSS" : "faster or slower";
      if (m.direction_decided) facts.push(`Right about ${dirLabel} in ${m.direction_right} of the ${m.direction_decided} results that were clearly one or the other.`);
      if (m.inside_ci95 !== undefined && e.validation_class === "frozen_prediction") facts.push(`${m.inside_ci95} of ${m.n_measured} forecasts fell inside the measurement's own 95% interval.`);
      box.append(h("p", { class: "pm-note" }, [e.note, ...facts].join(" "), e.source ? [" ", link(e.source, "Source"), "."] : ""));
    });
  };

  const stages = () => {
    const d = data.extensions.stages, c = state.contract, pct = (v, n = 0) => `${(100 * v).toFixed(n)}%`;
    const files = [...new Set(d.cells.map((k) => k.file))];
    const own = d.cells.filter((k) => k.contract === c && k.file === state.stageFile);
    // (what the page calls one pass is Huffman decoding, tables and matches together)
    const split = (k) => STAGES.map(([, ids], i) => ids.reduce((a, id) => a + (id === "tables" && k.workers === 1 ? 0 : k.wall[id] || 0), 0)
      + (i === 2 && k.workers === 1 ? k.wall.tables || 0 : 0));
    // (the last three stages have no saving: what they are priced for is clocked in other bars)
    const saved = (k) => STAGES.map(([, ids], n) => n < 4 ? ids.reduce((a, id) => a + (k.halved[id] || 0), 0) : 0);
    const s = section("Where the time goes", `Each bar is the whole wait for ${d.crate}, from start to finish. When several threads work at once, that moment is shared among them, so the parts add up to the clock and nothing is counted twice.`);
    const p = panel(s, h("div", { class: "pm-controls" }, picker("stageFile", "File", files.map((n) => [n, name(n)])), h("span", { class: "pm-note" }, d.machine)));
    const tip = tipFor(p), W = Math.max(280, p.clientWidth - 30), L = 76, R = 58, row = 38, H = 26 + own.length * row + 22, x = (v) => L + v * (W - L - R);
    const svg = h("svg", { viewBox: `0 0 ${W} ${H}`, role: "group", "aria-label": `Share of wall time by stage, ${name(state.stageFile)}` });
    for (const v of [0, .25, .5, .75, 1]) svg.append(h("line", { class: "pm-grid", x1: x(v), x2: x(v), y1: 18, y2: H - 20 }), h("text", { x: x(v), y: H - 4, "text-anchor": "middle" }, pct(v)));
    svg.append(h("text", { x: W, y: 12, "text-anchor": "end" }, "Time"));
    own.forEach((k, i) => {
      const y = 24 + i * row, worth = saved(k);
      let at = 0;
      svg.append(h("text", { class: "pm-strong", x: 0, y: y + 17 }, `${k.workers} worker${k.workers === 1 ? "" : "s"}`));
      const draw = (v, title, fill, said) => {
        if (v * (W - L - R) >= 1) {
          const r = h("rect", { x: x(at) + .75, y, width: Math.max(1, x(at + v) - x(at) - 1.5), height: 25, rx: 2, ...fill, tabindex: 0, role: "img", "aria-label": `${k.workers} workers, ${title}: ${said.join(". ")}` });
          hover(r, tip, title, said);
          svg.append(r);
        }
        at += v;
      };
      split(k).forEach((v, n) => draw(v, STAGES[n][0], { fill: `var(--pm-c${n + 1})` }, [`${pct(v, 1)} of the wait, ${(v * k.wall_ns / 1e6).toFixed(1)} ms`,
        ...(worth[n] >= .0005 ? [`Twice as fast, it would save ${pct(worth[n], 1)} of the wait (model)`] : [])]));
      draw(k.idle, "No thread at work", { class: "pm-idle" }, [`${pct(k.idle, 1)} of the wait`]);
      svg.append(h("text", { class: "pm-strong", x: W, y: y + 17, "text-anchor": "end" }, `${(k.wall_ns / 1e6).toFixed(0)} ms`));
    });
    p.append(svg, legend([...STAGES.map(([t], n) => [t, `var(--pm-c${n + 1})`]).filter((_, n) => own.some((k) => split(k)[n] >= .002)), ["No thread at work", "var(--pm-old)"]]));
    const longest = (k) => Object.entries(k.waits_ns).filter(([, v]) => v > 0).sort((a, b) => b[1] - a[1])[0];
    p.append(rows(["Workers", "#Threads at work, average", "#Of all its threads", "Threads that waited mostly needed"], own.map((k) => {
      const w = longest(k), idle = k.threads * k.wall_ns * (1 - k.occupancy);
      return [String(k.workers), (k.occupancy * k.threads).toFixed(1), pct(k.occupancy), w && idle ? `${w[0]} (${pct(w[1] / Object.values(k.waits_ns).reduce((a, b) => a + b, 0))} of waiting)` : "nothing"];
    })));
    const cost = Object.entries(d.tracing_cost).filter(([q, v]) => q.split("/")[0] === { streaming: "stream" }[c] || q.split("/")[0] === c).filter(([, v]) => Math.abs(v) > .03);
    p.append(h("p", { class: "pm-note" }, `Measured with a traced copy of the published crate. ${c === "fresh" ? "" : `${c === "cli" ? "The command" : "Streaming"} has one more thread than workers: the calling thread, which writes. `}The i9 has 10 cores, and each runs two threads. `,
      cost.length ? `Tracing slowed ${cost.map(([q, v]) => `${q.split("/")[1]} worker${q.split("/")[1] === "1" ? "" : "s"} by ${pct(v, 1)}`).join(" and ")}, over the 3% limit set in advance, so read those bars with care. ` : "", link(d.source, "Source"), "."));

    const g = panel(s, h("b", {}, "What a faster stage would save"));
    g.append(rows(["Workers", "#Block starts", "#Pass 1", "#One pass", "#Replay"], own.map((k) => [String(k.workers), ...saved(k).slice(0, 4).map((v) => v >= .0005 ? pct(v) : "–")])),
      h("p", { class: "pm-note" }, `How much less you would wait for ${name(state.stageFile)} if that stage took half as long, by the model's schedule. It can be less than half the stage's share of the wait, when other threads still have work to finish, or more, when they are waiting for that stage. One pass and replay include their checksum, and one pass its tables and writing. Replay leaves out the first use of new memory, which faster code wouldn't change. `,
        h("b", {}, `Trust the last row least. `), `The schedule was tested on the i9 by adding work to one stage of a library call. It was ${d.added_work.error.toFixed(0)}% off at the median, inside the 20% limit set in advance, but that is ${Object.entries(d.added_work.by_workers).map(([w, v]) => `${v.toFixed(0)}% on ${w} workers`).join(", ")}. ${c === "cli" ? "The command itself wasn't tested. " : ""}`, link(d.added_work.source, "Test"), "."));

    const hw = d.counters, mine = hw.cells.filter((k) => k.file === state.stageFile && k.contract === c);
    const why = panel(s, h("b", {}, "What holds each stage up"));
    if (mine.length) {
      const part = { direct: "One pass", pass1: "Pass 1", replay: "Replay" };
      why.append(rows(["Stage and workers", "#Instructions a cycle", "#Useful slots", "#Wrong guesses", "#Nothing running", "#Waiting for memory"],
        ["direct", "pass1", "replay"].flatMap((q) => mine.filter((k) => k.stage === q).sort((a, b) => a.workers - b.workers).map((k) =>
          [`${part[q]}, ${k.workers} worker${k.workers === 1 ? "" : "s"}`, k.instructions.toFixed(2), pct(k.used), pct(k.wrong_guesses), pct(k.stopped), pct(k.past_l2)])), true),
        h("p", { class: "pm-note" }, "Read from the i9's own counters, inside each stage, so a waiting thread counts nothing. A core can start 4 operations a cycle, its slots. A thread has all of them while it is alone on its core, and half while the core's other thread is at work. Useful slots, of those it had, did work that counted. Wrong guesses are slots lost when the processor guessed a branch wrongly. Nothing running is the share of cycles when the thread had nothing under way, and waiting for memory is the part of that with a load outside the core's own caches. The columns overlap, so they don't add up. ", link(hw.source, "Source"), "."));
    } else why.append(h("p", { class: "pm-note" }, `Counted for ${[...new Set(hw.cells.map((k) => k.file))].map(name).join(", ")}, in fresh output and streaming.`));
    if (hw.sharing[{ streaming: "stream" }[c] || c]) {
      const v = Object.values(hw.sharing[{ streaming: "stream" }[c] || c].speed);
      why.append(h("p", { class: "pm-note" }, `Ten workers sharing 5 cores ran at ${pct(Math.min(...v))} to ${pct(Math.max(...v))} of the speed of ten with a core each, over ${v.length} files.`));
    }

    const o = d.overlaps[state.stageFile], ns = (v) => v.toFixed(2);
    const q = panel(s, h("b", {}, "Costs that overlap"));
    q.append(rows(["Taken out of pass 1", "#ns saved per byte"], [
      ["Recent history", ns(o.pass1 - o.without_ring)], ["Writing tokens", ns(o.pass1 - o.without_tokens)],
      ["Both at once", ns(o.pass1 - o.huffman_alone)], ["Everything, to compare", ns(o.pass1)],
    ]), h("p", { class: "pm-note" }, `One thread, one chunk at a time, ${name(state.stageFile)}. If the two savings don't add up to the third, the processor was doing some of both at the same time. One pass takes ${ns(o.one_pass)} ns per byte. Pass 1 and replay together take ${ns(o.pass1 + o.replay)}.`));

    const m = d.score.models, f = (v) => `${v.toFixed(1)}%`, won = d.score.verdict.files_won.length;
    const z = panel(s, h("b", {}, "Does counting stages forecast better than counting bytes?"));
    z.append(rows(["Median error, all contracts", ...MODELS.map(([, t]) => `#${t}`)], [
      ...Object.keys(m.stages.by_workers).map((t) => [`${t} worker${t === "1" ? "" : "s"}`, ...MODELS.map(([id]) => f(m[id].by_workers[t].median_ape))]),
      ["All 120 results", ...MODELS.map(([id]) => h("b", {}, f(m[id].all.median_ape)))],
      ["Mean, all 120", ...MODELS.map(([id]) => f(m[id].all.mean_ape))],
      ["Too high (+) or too low (−) on average", ...MODELS.map(([id]) => `${signed(m[id].all.bias)}%`)],
      ["Results inside the 90% range", ...MODELS.map(([id]) => pct(m[id].all.held))],
      ["Right about which file is faster per byte", ...MODELS.map(([id]) => { const w = m[id].direction.files; return w.no_call === w.decided ? "no call" : `${w.right}/${w.decided}`; })],
      ["Right about whether more workers help", ...MODELS.map(([id]) => { const w = m[id].direction.workers; return `${w.right}/${w.decided}`; })],
    ]), h("p", { class: "pm-note" }, `All three were fitted on the same 10 files, on the i9, before it timed these 8. They were new to the i9, but the VM had timed them before. The rule set in advance asked the stage model to have the lower median, and the lower mean error on 7 of the 8 files. It won ${won}, so `, h("b", {}, d.score.verdict.better ? "it passed" : "it didn't pass"), ". On the VM it won 7 for 0.1.6 and passed, but only 6 for 0.1.5 and 4 for 0.1.8, so it didn't pass on those. ", link(d.score.source, "Score"), "."));
    z.append(h("details", { class: "pm-set" }, h("summary", {}, h("b", {}, "By file"), h("small", {}, " mean error")), rows(["File", ...MODELS.map(([, t]) => `#${t}`)],
      Object.keys(m.stages.by_file).map((n) => [name(n), ...MODELS.map(([id]) => f(m[id].by_file[n].mean_ape))]))));
  };

  const work = () => {
    const rc = data.resource_counts, c = state.contract;
    const names = [...new Set(rc.workloads.map((w) => w.workload))];
    const w = rc.workloads.find((k) => k.workload === state.work && k.threads === +state.threads);
    const bars = c === "fresh" ? [["0.1.2", w.variants["fresh-0.1.2"]], ["0.1.3", w.variants["fresh-0.1.3"]]] : [["0.1.3", w.variants[c]]];
    const s = section("Where the work goes", c === "fresh"
      ? "Bytes read and written in memory for each byte of output. 0.1.3 removed the copy into the returned vector and the buffers behind it. Decoding itself didn't change."
      : c === "streaming" ? "Bytes read and written in memory for each byte of output. Streaming has no returned vector, so it pays for decoding and little else."
        : "Bytes read and written in memory for each byte of output. The command streams, and reads the file once more to load it.");
    const p = panel(s, h("div", { class: "pm-controls" }, picker("work", "File", names.map((n) => [n, name(n)])), choice("threads", "Threads", [[2, "2 threads"], [4, "4"], [10, "10"]])));
    const tip = tipFor(p), W = Math.max(280, p.clientWidth - 30), L = 50, row = 44, H = 32 + bars.length * row + 22;
    const per = (v) => v / w.decoded_bytes, total = (b) => Object.values(b).reduce((x, y) => x + y, 0);
    const top = scale(Math.max(...bars.map(([, b]) => per(total(b))))), end = top[top.length - 1], x = (v) => L + (v / end) * (W - L - 40);
    const svg = h("svg", { viewBox: `0 0 ${W} ${H}`, role: "group", "aria-label": "Bytes moved for each byte of output, by kind of work" });
    for (const v of top) svg.append(h("line", { class: "pm-grid", x1: x(v), x2: x(v), y1: 26, y2: H - 20 }), h("text", { x: x(v), y: H - 4, "text-anchor": "middle" }, String(v)));
    bars.forEach(([text, b], i) => {
      let at = 0;
      const y = 32 + i * row;
      svg.append(h("text", { class: "pm-strong", x: 0, y: y + 19 }, text));
      rc.parts.forEach((part, k) => {
        const v = per(b[part.id]);
        if (v < 0.001) return;
        const r = h("rect", { x: x(at) + 1, y, width: Math.max(1, x(at + v) - x(at) - 2), height: 28, rx: 2, fill: `var(--pm-c${k + 1})`, tabindex: 0, role: "img", "aria-label": `${text}, ${part.label}: ${v.toFixed(2)} bytes per byte` });
        hover(r, tip, part.label, [`${v.toFixed(2)} bytes for each byte of output`, `${((100 * v) / per(total(b))).toFixed(0)}% of ${text}'s total`]);
        svg.append(r);
        at += v;
      });
      svg.append(h("text", { class: "pm-strong", x: x(at) + 6, y: y + 19 }, at.toFixed(1)));
    });
    const f = x(per(w.floor_bytes));
    svg.append(h("line", { class: "pm-floor", x1: f, x2: f, y1: 20, y2: H - 20 }), h("text", { x: f, y: 14, "text-anchor": "middle" }, `least possible ${per(w.floor_bytes).toFixed(1)}`));
    p.append(svg, legend(rc.parts.map((part, k) => [part.label, `var(--pm-c${k + 1})`]).filter((_, k) => bars.some(([, b]) => per(b[rc.parts[k].id]) >= 0.001))),
      h("p", { class: "pm-note" }, "Counted by the model, not measured. ", link(rc.source, "Counts"), c === "fresh" ? "." : ". The model counted 0.1.2's many-thread route, which 0.1.3 still uses for this contract."));

    if (c === "fresh") {
      const [a, b] = [w.schedule["0.1.2"], w.schedule["0.1.3"]], pct = (v) => `${(100 * v).toFixed(0)}%`, mb = (v) => `${(v / 1e6).toFixed(0)} MB`;
      const q = panel(s, h("b", {}, `The schedule on ${w.threads} threads`));
      q.append(rows(["", "#0.1.2", "#0.1.3"], [
        ["Work done at once, in threads", a.parallelism.toFixed(1), b.parallelism.toFixed(1)],
        ["Decoding threads busy", pct(a.workers_busy), pct(b.workers_busy)],
        ["Writing thread busy", pct(a.writer_busy), b.writer_busy ? pct(b.writer_busy) : "none"],
        ["Most memory in use", mb(a.peak_live_bytes), mb(b.peak_live_bytes)],
        ["Pages first touched", count(a.faults_4k), count(b.faults_4k)],
      ]), h("p", { class: "pm-note" }, "From the model's scheduler. In 0.1.2 one thread wrote all the output, so on many threads the others waited for it."));
    }
  };

  const hardware = () => {
    const paired = data.machine_observations.paired, c = state.contract;
    const cells = paired.contracts[c].filter((k) => k.corpus === state.corpus);
    const recorded = HARDWARE.filter((m) => cells.every((q) => q[m[0]].every((v) => v !== null)));
    const [key, title, unit, fmt] = recorded.find((m) => m[0] === state.hw) || recorded[0];
    const k = key === "minflt" ? 1000 : 1, f = (v) => fmt(v * k);
    const s = section("What the i9 recorded", paired.finding[c]);
    const p = panel(s, h("div", { class: "pm-controls" }, choice("hw", "Measurement", recorded.map((m) => [m[0], m[1]])), choice("corpus", "File", [["wd-256", "Wikidata"], ["silesia", "Silesia"]])));
    lines(p, [paired.baseline, paired.candidate].map((v, i) => ({
      text: v, colour: i ? "var(--pm-c1)" : "var(--pm-old)", dash: !i, points: cells.map((q) => ({ t: q.threads, v: q[key][i] / k })),
    })), title === "Speed" ? "GB/s" : unit === "CPUs" ? "CPUs busy" : unit === "MiB" ? "Peak memory, MiB" : "Page faults, thousands", f);
    p.append(legend([[paired.baseline, "var(--pm-old)", "is-dash"], [paired.candidate, "var(--pm-c1)", "is-line"]]),
      h("p", { class: "pm-note" }, `Both versions in the same run, alternating. ${key === "cpus" ? "CPUs busy is processor time over wall time. " : ""}`, h("a", { href: paired.bundle }, "Receipt"), "."));
    const packs = [["Simulated by Cachegrind", data.extensions.cachegrind_counters], ["System calls, from strace", data.extensions.system_calls]];
    for (const [text, d] of packs) {
      const own = d.cells.filter((z) => z.contract === c);
      if (!own.length) continue;
      const files = [...new Set(own.map((z) => z.workload))];
      const file = files.includes(state.counter) ? state.counter : files[0];
      const q = panel(s, h("div", { class: "pm-controls" }, h("b", {}, text), files.length > 1 ? picker("counter", "File", files.map((o) => [o, name(o)])) : h("span", { class: "pm-note" }, name(file))));
      for (const z of own.filter((k) => k.workload === file)) {
        q.append(rows([`${z.threads} thread${z.threads === 1 ? "" : "s"}`, `#${d.baseline}`, `#${d.candidate}'s design`, "#Change"],
          Object.entries(z.counters).filter(([n, v]) => COUNTERS[n] && (v[0] || v[1])).map(([n, [a, b]]) =>
            [COUNTERS[n], count(a), count(b), a ? `${signed(100 * (b / a - 1), 0)}%` : "new"])));
      }
      q.append(h("p", { class: "pm-note" }, `Counted on the VM, from the research build that became ${d.candidate}. Later versions haven't been counted this way. The speed of the machine doesn't affect them. `, link(d.sources[1], "Source"), "."));
    }
  };

  const witnesses = () => {
    if (state.contract === "cli") return;
    const own = data.extensions.storage_witnesses.filter((w) => state.contract === "fresh" === w.name.includes("carve"));
    const s = section("What must not be overwritten", "Moving less memory is only safe if no byte is overwritten while something still needs it. The model replays each risky case and records which byte ends up where. CI runs them all again.");
    panel(s).append(rows(["Case", "Result"], own.map((w) => [[h("span", { class: "pm-plain" }, w.claim), h("small", {}, h("code", {}, w.name))], pill(w.passed ? ["Holds", "is-good"] : ["Fails", "is-bad"])]), true));
  };

  const value = (p) => {
    if (typeof p.value === "object") {
      const ks = Object.keys(p.value);
      return `${p.value[ks[0]]} to ${Math.max(...Object.values(p.value))} ${p.unit}`;
    }
    const v = Math.abs(p.value) >= 1000 ? p.value.toLocaleString("en", { maximumFractionDigits: 0 }) : +p.value.toPrecision(3);
    return `${v}${p.half_width ? ` ± ${+p.half_width.toPrecision(1)}` : ""} ${p.unit}`;
  };
  const prices = () => {
    const all = data.provenance.price_entries.filter((p) => p.contracts.includes(state.contract));
    const tally = (k) => all.filter((p) => p.effective_status === k).length;
    const s = section("What each price rests on", `${tally("current")} of the ${all.length} prices for this contract still hold for ${data.provenance.target_version}. The others need care: they were assumed, or the code they priced has changed.`);
    const seen = Object.keys(STATUS).filter(tally);
    if (state.status !== "all" && !seen.includes(state.status)) state.status = "all";
    const p = panel(s, h("div", { class: "pm-controls" }, choice("status", "Status", [["all", `All ${all.length}`], ...seen.map((k) => [k, `${STATUS[k][0]} ${tally(k)}`])])));
    for (const set of data.extensions.price_sets) {
      const own = all.filter((q) => q.set === set.id && (state.status === "all" || q.effective_status === state.status));
      if (!own.length) continue;
      p.append(h("details", { class: "pm-set", open: state.status !== "all" || set.machine.startsWith("i9") },
        h("summary", {}, h("b", {}, set.title), ` (${own.length}) `, h("small", {}, `${set.machine}, ${name(set.corpus)}`)), rows(["Price", "Value", "Basis", "Status"], own.map((q) => {
        const why = q.effective_status === "invalidated" ? [`Changed since ${q.measured_on}: `, q.changed.map((f) => f.replace("src/", "")).join(", "), ". "] : [];
        const again = [q.revalidated_by ? `Checked again: ${q.revalidated_by}. ` : "", q.replaced_by ? `Priced again in the newer set, by finer work: see “${q.replaced_by_label}”. ` : ""].join("");
        return [
          [q.label, h("small", {}, why, again, q.note || "")],
          value(q),
          [`${q.kind[0].toUpperCase()}${q.kind.slice(1)} on ${q.measured_on}`, h("small", {}, link(q.source, "Source"), " at ", h("a", { href: `${data.project.repo}/commit/${q.measured_at}` }, q.measured_at.slice(0, 7)))],
          pill(STATUS[q.effective_status]),
        ];
      }), true)));
    }
    const f = data.extensions.release_followup;
    p.append(h("p", { class: "pm-note" }, f.status === "done"
      ? `Follow-up for ${f.release}: done. ${f.recorded.summary}`
      : `Follow-up for ${f.release}: due. Until it is done, the i9 prices are ${f.measured_release}'s.`));
  };

  const gaps = () => {
    const own = data.provenance.missing_coverage.filter((m) => [state.contract, "all"].includes(m.contract));
    const s = section("What hasn't been measured", "Nothing here has been estimated to fill the gap.");
    panel(s).append(rows(["Missing", "Why"], own.map((m) => [m.missing_item, [m.reason, " ", link(m.source, "Source"), "."]]), true));
  };

  // ------------------------------------------------------------------ the page

  function render() {
    const at = window.scrollY, keep = root.offsetHeight;
    root.style.minHeight = `${keep}px`; // (so that a redraw doesn't move the page)
    root.replaceChildren(h("div", { class: "pm-bar" },
      choice("contract", "Contract", [["fresh", "Fresh output"], ["streaming", "Streaming"], ["cli", "Command"]]),
      h("p", {}, data.extensions.contracts[state.contract].boundary)));
    for (const draw of [headline, accuracy, stages, work, hardware, witnesses, prices, gaps]) draw();
    root.style.minHeight = "";
    root.dataset.ready = state.contract;
    if (Math.abs(window.scrollY - at) > 1) window.scrollTo({ top: at, behavior: "instant" });
  }

  let width = 0, timer;
  window.addEventListener("resize", () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (root?.isConnected && data && root.clientWidth !== width) { width = root.clientWidth; render(); }
    }, 150);
  });

  function init() {
    const found = document.getElementById("perf-model");
    if (!found || found.dataset.ready) return;
    root = found;
    fetch(root.dataset.src + (version ? `?v=${version}` : ""))
      .then((r) => { if (!r.ok) throw new Error(r.status); return r.json(); })
      .then((d) => {
        if (d.schema !== "perf-model-readout/v1") throw new Error(`unknown format ${d.schema}`);
        data = d;
        width = root.clientWidth;
        render();
      })
      .catch((e) => { found.dataset.error = e.message; found.textContent = `The performance model could not be loaded (${e.message}). Its tables are below.`; });
  }
  if (window.document$ && typeof window.document$.subscribe === "function") window.document$.subscribe(init);
  else if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
})();
