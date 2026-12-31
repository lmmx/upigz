// Interactive benchmark charts for upigz:
//   - Benchmarks and History (#release-scaling): latest or all published versions.
//   - Experiments (#bench-history -> #bench-hero): every verified i9 result together (the
//     default), one i9 experiment, and CI's chained paired changes and absolute records.
//   - Alternatives (#alternatives-hero): latest master CI snapshot vs other decoders.
//   - Prototype races (#research-hero): archived research-host races from assets/data/results.json.
//
// History components from lmmx/mibz2@10320074 docs/site/assets/javascripts/bench.js.
// In the research journal, overview() adapts mibz2’s All releases view, with
// decoders in place of versions. physical() plots the arms within one pairing.
(() => {
  "use strict";
  const SVG = "http://www.w3.org/2000/svg";
  const STORE_KEY = "upigz-bench";
  const CMP_METRICS = [
    ["wall", "Wall time", "wall_ratio"],
    ["cpu", "CPU time", "cpu_ratio"],
    ["rss", "Peak RSS", "rss_ratio"],
  ];
  const CMP_COLORS = {
    rapidgzip: "var(--bh-s2)",
    igzip: "var(--bh-s3)",
    libdeflate: "var(--bh-s4)",
    pigz: "var(--bh-s5)",
    gzip: "var(--bh-s7)",
  };
  const DEFAULT_STATE = {
    physical: null,
    cmpMetric: "wall",
    cmpThreads: "1",
    resStudy: "parallel",
    resRace: "safe",
    resMetric: "ratio",
    resSingleRun: "now",
    resBuild: "both",
  };

  const comparisonState = { ...DEFAULT_STATE };
  try {
    const raw = JSON.parse(localStorage.getItem(STORE_KEY) || "{}");
    if (raw && typeof raw === "object") {
      for (const key of Object.keys(DEFAULT_STATE)) comparisonState[key] = raw[key] ?? DEFAULT_STATE[key];
    }
  } catch (e) { /* no storage */ }

  const saveState = () => {
    try { localStorage.setItem(STORE_KEY, JSON.stringify(comparisonState)); } catch (e) { /* no storage */ }
  };

  // DOM and SVG helpers
  const el = (tag, attrs = {}, parent = null, ns = null) => {
    const e = ns ? document.createElementNS(ns, tag) : document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) {
      if (v === null || v === undefined) continue;
      if (k === "text") e.textContent = v;
      else e.setAttribute(k, v);
    }
    if (parent) parent.appendChild(e);
    return e;
  };
  const svg = (tag, attrs, parent) => el(tag, attrs, parent, SVG);
  const ticks = (lo, hi, n = 4) => {
    if (!Number.isFinite(lo) || !Number.isFinite(hi)) return [0, 1];
    if (hi <= lo) {
      const pad = Math.abs(lo) * 0.1 || 1;
      lo -= pad;
      hi += pad;
    }
    const step0 = (hi - lo) / n;
    const mag = 10 ** Math.floor(Math.log10(step0));
    const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= step0) || mag;
    const out = [];
    for (let v = Math.floor(lo / step) * step; v <= hi + step * 1e-9; v += step) out.push(+v.toFixed(10));
    return out;
  };
  const coverTicks = (ts, lo, hi) => {
    const st = ts.length > 1 ? ts[1] - ts[0] : 1;
    while (ts[ts.length - 1] < hi) ts.push(+(ts[ts.length - 1] + st).toFixed(10));
    while (ts[0] > lo) ts.unshift(+(ts[0] - st).toFixed(10));
    return ts;
  };
  // Text measurement helper so SVG labels never clip outside [0, W] x [0, H]
  const createMeasurer = (s) => {
    const probe = svg("text", { class: "bh-tick", x: 0, y: -60 }, s);
    return {
      width(text, cls = "bh-tick") {
        probe.setAttribute("class", cls);
        probe.textContent = text;
        return probe.getComputedTextLength();
      },
      done() { probe.remove(); },
    };
  };

  // WAI-ARIA roving-tabindex radiogroup (single option becomes a pill inside submenu)
  const makeRadiogroup = (parent, label, options, value, onSelect, { bare = false, prefix = null } = {}) => {
    if (!options.length) return null;
    const container = bare ? parent : el("div", { class: "bh-control" }, parent);
    if (!bare) el("span", { class: "bh-control-label", text: label }, container);
    if (!bare && options.length === 1) {
      el("span", { class: "bh-single-pill", text: options[0][1] }, container);
      return container;
    }
    const g = el("div", { class: "bh-seg", role: "radiogroup", "aria-label": label }, container);
    const pfx = prefix || label.toLowerCase().replace(/[^a-z0-9]+/g, "-");
    options.forEach(([v, text], i) => {
      const checked = String(v) === String(value);
      const id = `${pfx}-${i}`;
      const b = el("button", {
        type: "button",
        role: "radio",
        "aria-checked": String(checked),
        tabindex: checked ? "0" : "-1",
        text,
        "data-hero-id": id,
      }, g);
      b.addEventListener("click", () => onSelect(v, id));
      b.addEventListener("keydown", (ev) => {
        const n = options.length;
        const next = {
          ArrowLeft: (i + n - 1) % n,
          ArrowUp: (i + n - 1) % n,
          ArrowRight: (i + 1) % n,
          ArrowDown: (i + 1) % n,
          Home: 0,
          End: n - 1,
        }[ev.key];
        if (next === undefined) return;
        ev.preventDefault();
        onSelect(options[next][0], `${pfx}-${next}`);
      });
    });
    return container;
  };

  const clampTip = (tip, svgEl, bodyEl, W, px, py) => {
    const r = svgEl.getBoundingClientRect();
    const hb = bodyEl.getBoundingClientRect();
    if (!r.width || !hb.width) return;
    const scale = r.width / W;
    const ax = r.left - hb.left + px * scale;
    const ay = r.top - hb.top + py * scale;
    const tw = tip.offsetWidth || 200;
    const th = tip.offsetHeight || 60;
    const left = Math.max(4, Math.min(hb.width - tw - 4, ax + 12 + tw <= hb.width - 4 ? ax + 12 : ax - 12 - tw));
    const above = ay - th - 10;
    const top = above >= 4 ? above : Math.max(4, ay + 14);
    tip.style.left = `${left}px`;
    tip.style.top = `${top}px`;
  };

  const assetVersion = document.currentScript?.src
    ? new URL(document.currentScript.src).searchParams.get("v") : null;
  const METRICS = [
    ["mb_s", "Throughput", "MB/s of output", (v) => v.toFixed(v < 100 ? 1 : 0)],
    ["cpu_s", "CPU time", "s, user + sys", (v) => v.toFixed(3)],
    ["wall_s", "Wall time", "s", (v) => v.toFixed(3)],
    ["rss_mb", "Peak RSS", "MB", (v) => v.toFixed(1)],
  ];
  const SLOTS = 4; // categorical slots (bench.css: --bh-s1..s4), then muted
  const physicalDefaults = {
    run: null, track: "stream", corpus: "wd-256", pairing: null, arm: "all", threadsShown: "all",
  };
  const state = {
    metric: "mb_s", threads: "all", cpu: null,
    tCorpus: "wikidata", tThreads: "4", tFig: "wall", tView: "all", tScale: "rel",
    oRun: "all", oTiming: "stream", oStop: "", oCorpus: "wd-256", oPages: "reused", oThreads: 10, oPins: new Set(),
    ...physicalDefaults,
  };

  // runner's classes take the first slots; past the slots, muted
  let colourOf = new Map();
  const slot = (cls) => {
    const k = colourOf.has(cls) ? colourOf.get(cls) : cls;
    return k < SLOTS ? `var(--bh-s${k + 1})` : "var(--bh-old)";
  };

  // OKLab and OKLCH for the releases' ramp: hex in, hex out, mixing as CSS color-mix(in
  // oklch) does (the shorter way round the hue), out-of-gamut channels clipped as Chromium
  // renders them
  const Ok = (() => {
    const lin = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
    const gam = (c) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055);
    const lab = (hex) => {
      const [r, g, b] = [1, 3, 5].map((k) => lin(parseInt(hex.trim().slice(k, k + 2), 16) / 255));
      const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
      const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
      const q = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
      return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * q, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * q, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * q];
    };
    const lch = (hex) => { const [L, a, b] = lab(hex); return [L, Math.hypot(a, b), ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360]; };
    const hex = ([L, C, h]) => {
      const a = C * Math.cos((h * Math.PI) / 180), b = C * Math.sin((h * Math.PI) / 180);
      const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3, m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3, q = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
      const rgb = [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * q, -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * q, -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * q];
      return "#" + rgb.map((c) => Math.round(255 * gam(Math.min(1, Math.max(0, c)))).toString(16).padStart(2, "0")).join("");
    };
    const mix = (p, q, t) => {
      let dh = q[2] - p[2];
      if (dh > 180) dh -= 360;
      if (dh < -180) dh += 360;
      return [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, (p[2] + dh * t + 360) % 360];
    };
    const dE = (p, q) => { const a = lab(p), b = lab(q); return Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]); };
    // the ramp through the stops, walked by distance: at(t) is the colour a fraction t of the
    // way along it by OKLab arc length, so equal steps in t are equal perceived steps
    const ramp = (stops) => {
      const S = stops.map(lch), N = 400, pts = [], cum = [0];
      for (let k = 0; k <= N; k++) {
        const u = (k * (S.length - 1)) / N, a = Math.min(S.length - 2, Math.floor(u));
        pts.push(hex(mix(S[a], S[a + 1], u - a)));
        if (k) cum.push(cum[k - 1] + dE(pts[k - 1], pts[k]));
      }
      return (t) => {
        const g = Math.max(0, Math.min(1, t)) * cum[N];
        let k = 1;
        while (k < N && cum[k] < g) k++;
        const f = (g - cum[k - 1]) / (cum[k] - cum[k - 1] || 1);
        return hex(mix(lch(pts[k - 1]), lch(pts[k]), f));
      };
    };
    return { lch, hex, ramp };
  })();

  function chart(data, series, metric, root) {
    const [key, , unit, fmt] = metric;
    const fig = el("figure", { class: "bh-chart" }, root);
    el("figcaption", { text: `${series.corpus} · ${series.threads} thread${series.threads === 1 ? "" : "s"}` }, fig);
    const pts = series.lines.flatMap((l) => l.points.filter((p) => p[key]).map((p) => ({ ...p, cls: l.class })));
    if (!pts.length) { el("p", { text: "No points." }, fig); return; }
    const W = 640, H = 222, L = 56, R = 14, T = 24, B = 34;
    const cs = [...new Set(pts.map((p) => p.c))].sort((a, b) => a - b);
    const xi = new Map(cs.map((c, i) => [c, i]));
    const x = (c) => L + (cs.length === 1 ? (W - L - R) / 2 : (xi.get(c) * (W - L - R)) / (cs.length - 1));
    const lo = Math.min(...pts.map((p) => p[key][0] - p[key][1]));
    const hi = Math.max(...pts.map((p) => p[key][0] + p[key][1]));
    const ty = coverTicks(ticks(Math.max(0, lo - (hi - lo) * 0.1), hi + (hi - lo) * 0.1), lo, hi);
    const y0 = ty[0], y1 = ty[ty.length - 1];
    const y = (v) => T + (H - T - B) * (1 - (v - y0) / (y1 - y0 || 1));
    const s = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": `${fig.firstChild.textContent}: ${metric[1]} (${unit}) by commit` }, fig);
    for (const v of ty) {
      svg("line", { x1: L, x2: W - R, y1: y(v), y2: y(v), class: "bh-grid" }, s);
      svg("text", { x: L - 6, y: y(v) + 4, class: "bh-tick", "text-anchor": "end" }, s).textContent = fmt(v);
    }
    svg("text", { x: 4, y: 11, class: "bh-unit" }, s).textContent = unit;
    const every = Math.max(1, Math.ceil(cs.length / 8));
    cs.forEach((c, i) => {
      if (i % every && i !== cs.length - 1) return;
      const anchor = cs.length > 1 && i === 0 ? "start" : cs.length > 1 && i === cs.length - 1 ? "end" : "middle";
      svg("text", { x: x(c), y: H - B + 16, class: "bh-tick", "text-anchor": anchor }, s).textContent = data.commits[c].sha.slice(0, 7);
    });
    for (const line of series.lines) {
      const lp = line.points.filter((p) => p[key]);
      // joined only between neighbouring commits: a commit of another class (or one with no
      // point) between two of this line's breaks it, so no segment spans commits it didn't
      // measure
      const runs = [];
      for (const p of lp) {
        const last = runs[runs.length - 1];
        if (last && xi.get(p.c) === xi.get(last[last.length - 1].c) + 1) last.push(p);
        else runs.push([p]);
      }
      for (const run of runs.filter((r) => r.length > 1)) {
        svg("polyline", {
          points: run.map((p) => `${x(p.c)},${y(p[key][0])}`).join(" "),
          class: "bh-line", stroke: slot(line.class),
        }, s);
      }
      for (const p of lp) {
        const cm = data.commits[p.c];
        const a = svg("a", { href: `${data.repo}/commit/${cm.sha}`, target: "_top" }, s);
        const [m, h] = p[key];
        if (h > 0) svg("line", { x1: x(p.c), x2: x(p.c), y1: y(m - h), y2: y(m + h), class: "bh-whisker", stroke: slot(line.class) }, a);
        svg("circle", { cx: x(p.c), cy: y(m), r: 4.5, class: "bh-dot", fill: slot(line.class) }, a);
        svg("circle", { cx: x(p.c), cy: y(m), r: 12, class: "bh-hit" }, a);
        svg("title", {}, a).textContent =
          `${cm.sha.slice(0, 7)} ${cm.subject}\n${cm.date.slice(0, 10)} · ${data.classes[line.class]}\n` +
          (line.content ? `corpus ${series.corpus} sha256 ${line.content}\n` : "") +
          `${metric[1]}: ${fmt(m)} ± ${fmt(h)} ${unit} (95% interval, ${p.n} rounds)` + (p.same_bytes ? "" : "\nSAME BYTES: NO");
      }
    }
  }

  // The trajectory (#bench-hero, first on the page): each merged pull request's own paired
  // benchmark (its head against its base, on one runner, in shuffled order: bench/links.py)
  // chained into one cumulative change, from the first link whose arms ran in balanced order
  // (bench/links.py). A link that left the decoder alone (the harness, docs or CI) is an A/A
  // pair: drawn, adding nothing. A decoder change with no link (a gap) starts a new segment,
  // never bridged. Below, each link's own change and its 95% interval. The figures are
  // ratios, so links measured on different runners chain only on the assumption that a
  // relative change holds across runners: the page says so.
  const TRAJ = [
    // [link figure, label, sign: +1 when a lower ratio is better and shown as an increase]
    ["wall", "Throughput", -1],
    ["cpu", "CPU time", 1],
    ["rss", "Peak RSS", 1],
  ];
  // Absolute (the Scale chips): each figure in its own units, CI's chain carried from master's
  // records (bench-history.json's series, ciAnchor). [the records' field, the units in a
  // readout, on a narrow axis and on the axis, the figure's level as a phrase, its format and
  // its intervals' half-widths', and which way is better (in either view)]
  const ABS = {
    wall: { key: "mb_s", unit: "MB/s", short: "MB/s", axis: "MB/s of output", what: "MB/s", fmt: (v) => fmtMB(v), fmtH: (v) => fmtMB(v), better: "Up is faster." },
    cpu: { key: "cpu_s", unit: "CPU seconds", short: "CPU s", axis: "CPU seconds", what: "CPU seconds", fmt: (v) => v.toPrecision(3), fmtH: (v) => String(+v.toPrecision(2)), better: "Down is less CPU time." },
    rss: { key: "rss_mb", unit: "MB", short: "MB", axis: "MB of peak RSS", what: "peak RSS", fmt: (v) => v.toFixed(1), fmtH: (v) => String(+v.toPrecision(2)), better: "Down is less memory." },
  };
  // an axis's tick labels: as many decimals as its step needs, so no two ticks read alike
  const fmtStep = (t) => {
    const st = t.length > 1 ? Math.abs(t[1] - t[0]) : 1;
    let d = 0;
    while (d < 6 && Math.abs(st * 10 ** d - Math.round(st * 10 ** d)) > 1e-6) d++;
    return (v) => v.toFixed(d);
  };
  const pct = (L, sign) => 100 * (Math.exp(sign * L) - 1);
  const fmtPct = (v) => {
    const a = Math.abs(v).toFixed(Math.abs(v) < 10 ? 1 : 0);
    return `${+a === 0 ? "" : v >= 0 ? "+" : "−"}${a}%`; // no sign on a change that rounds to zero
  };
  function trajectory(data, root) {
    const host = el("div", { id: "bench-hero" }, root);
    const box = el("section", { class: "bh-hero" }, host);
    const ch = data.chain || {};
    const start = ch.start;
    const head = el("div", { class: "bh-hero-head" }, box);
    const topRow = el("div", { class: "bh-hero-top" }, head);
    const titleText = state.tView === "ci"
      ? "Merge by merge, chained"
      : state.tView === "all" ? "Every i9-10900K result" : "One i9-10900K experiment";
    el("h2", { class: "bh-hero-title", id: "trajectory", text: titleText }, topRow);

    const change = (set, value, id) => {
      set(value);
      renderHistory(root, data);
      root.querySelector(`[data-hero-id="${id}"]`)?.focus({ preventScroll: true });
    };
    const makeSeg = (parent, label, options, value, set, { bare = false, heroPrefix = null } = {}) => {
      const container = bare ? parent : el("div", { class: "bh-control" }, parent);
      if (!bare) el("span", { class: "bh-control-label", text: label }, container);
      const g = el("div", { class: "bh-seg", role: "radiogroup", "aria-label": label }, container);
      const prefix = heroPrefix || label;
      options.forEach(([v, t], i) => {
        const id = `${prefix}-${i}`;
        const b = el("button", {
          type: "button", role: "radio", "aria-checked": String(v === value),
          tabindex: v === value ? 0 : -1, text: t, "data-hero-id": id,
        }, g);
        b.addEventListener("click", () => change(set, v, id));
        b.addEventListener("keydown", (event) => {
          const n = options.length;
          const next = {
            ArrowLeft: (i + n - 1) % n, ArrowUp: (i + n - 1) % n,
            ArrowRight: (i + 1) % n, ArrowDown: (i + 1) % n, Home: 0, End: n - 1,
          }[event.key];
          if (next === undefined) return;
          event.preventDefault();
          change(set, options[next][0], `${prefix}-${next}`);
        });
      });
      return container;
    };

    const topViews = [["all", "All results"], ["physical", "One experiment"], ["ci", "CI, merge by merge"]];
    makeSeg(topRow, "View", topViews, state.tView, (v) => (state.tView = v), { bare: true });

    const submenu = el("div", { class: "bh-submenu" }, head);
    const seg = (label, options, value, set, parent = submenu, opts = {}) => makeSeg(parent, label, options, value, set, opts);
    const pick = (runs, version, key, all, disambiguate, parent = submenu, opts = {}) => {
      releasePicker(parent, runs, version, key, all, disambiguate, change, opts);
    };

    if (state.tView === "all") {
      overview(data.i9_qualification, box, seg, change, (id) => {
        Object.assign(state, physicalDefaults, { run: id, latest: data.i9_qualification.latest });
        change((v) => (state.tView = v), "physical", "View-1");
        root.scrollIntoView({ block: "start" });
      });
      return;
    }
    if (state.tView === "physical") {
      physical(data.i9_qualification, box, seg, pick);
      return;
    }

    if (start === null || start === undefined || !data.links || !data.links.length) {
      el("p", { class: "bh-hero-note", text: "No merged pull request's benchmark is linked yet (bench/links.py)." }, box);
      return;
    }
    const keys = Object.keys(ch.series);
    const corpora = [...new Set(keys.map((k) => k.split("|")[0]))].sort((a, b) => (a !== "wikidata") - (b !== "wikidata") || a.localeCompare(b));
    if (!corpora.includes(state.tCorpus)) state.tCorpus = corpora.includes("wikidata") ? "wikidata" : corpora[0];
    if (!TRAJ.some((f) => f[0] === state.tFig)) state.tFig = "wall";
    const ciThreads = [...new Set(keys.filter((k) => k.startsWith(`${state.tCorpus}|`)).map((k) => k.split("|")[1]))];
    const threads = ciThreads.sort((a, b) => a - b);
    const opts = threads.map((t) => [t, `${t} thread${t === "1" ? "" : "s"}`]);
    if (!opts.some((o) => o[0] === state.tThreads)) state.tThreads = threads.includes("4") ? "4" : threads[threads.length - 1];
    seg("Corpus", corpora.map((c) => [c, c]), state.tCorpus, (v) => (state.tCorpus = v));
    seg("Threads", opts, state.tThreads, (v) => (state.tThreads = v));
    seg("Figure", TRAJ.map((f) => [f[0], f[1]]), state.tFig, (v) => (state.tFig = v));
    // Relative (the default: change since the start) or absolute (the figure in its own units:
    // MB/s, CPU seconds or MB of peak RSS), for every figure
    seg("Scale", [["rel", "Relative"], ["abs", "Absolute"]], state.tScale, (v) => (state.tScale = v));
    const abs = state.tScale === "abs";
    const fig = TRAJ.find((f) => f[0] === state.tFig);
    const sign = fig[2];
    const ax = ABS[fig[0]];
    const T = state.tThreads;
    const tWord = `${T} thread${T === "1" ? "" : "s"}`;
    const key = `${state.tCorpus}|${T}`;
    const chain = ch.series[key][fig[0]];
    const own = (data.changes[key] || {})[fig[0]] || [];
    const idx = [];
    for (let i = start; i < data.links.length; i++) idx.push(i);
    // Absolute: CI's chain in the figure's units, on one runner model's scale through one master
    // record (ciAnchor), drawn only over the anchor's segment: a gap leaves the rest unanchored
    const anc = abs ? ciAnchor(data, state.tCorpus, T, chain, ax.key) : null;
    const pts = idx.filter((i) => chain[i] && (!abs || (anc && chain[i][2] === chain[anc.i][2])));
    const unanchored = anc ? new Set(idx.filter((i) => chain[i] && chain[i][2] !== chain[anc.i][2]).map((i) => chain[i][2])).size : 0;
    const lead = el("p", { class: "bh-hero-focus" }, box);
    const body = el("div", { class: "bh-hero-chart" }, box);
    const key2 = el("p", { class: "bh-hero-commit bh-traj-key" }, box);
    const readout = el("p", { class: "bh-hero-commit", "aria-live": "polite" }, box);
    if (!pts.length) { el("p", { text: abs ? `No master record at a chained merge anchors this chain in ${ax.unit}.` : "No link measured this figure." }, body); return; }
    const tag = (l) => (l.pr ? `#${l.pr}` : l.sha.slice(0, 7));
    const decoderLinks = pts.filter((i) => data.links[i].decoder);
    const last = pts.length ? pts[pts.length - 1] : null;
    // the top panel's figures: the change since the start (relative), or the figure in its own
    // units (absolute); its axis's labels, once its ticks are known
    const fmtV = abs ? ax.fmt : fmtPct;
    let fmtTop = fmtPct;
    // the chain at merge i, and its 95% interval [lo, hi]. Absolute: the anchor's record carried
    // by the chain's ratios; the interval is the links' between merge i and the anchor (the
    // chain's variances differenced, as they add in quadrature) with the record's own, so it
    // narrows to the record's at the anchor
    const cv = (i) => (abs ? anc.v * Math.exp(sign * (chain[i][0] - chain[anc.i][0])) : pct(chain[i][0], sign));
    const cb = (i) => {
      if (abs) {
        const w = Math.sqrt(Math.abs(chain[i][1] ** 2 - chain[anc.i][1] ** 2) + anc.r ** 2), m = cv(i);
        return [m * Math.exp(-w), m * Math.exp(w)];
      }
      const a = pct(chain[i][0] - chain[i][1], sign), b = pct(chain[i][0] + chain[i][1], sign);
      return [Math.min(a, b), Math.max(a, b)];
    };
    const ancName = anc ? `${anc.sha}${anc.pr ? ` (#${anc.pr})` : ""}` : "";
    if (pts.length) {
      const [L, S, sg] = chain[last];
      const segStart = pts.find((i) => chain[i][2] === sg);
      const cpus = [...new Set(decoderLinks.map((i) => data.links[i].cpu))];
      if (abs) {
        const [lo, hi] = cb(last);
        const strong = el("strong", { text: `${fig[1]}, ${state.tCorpus} at ${tWord}: ${fmtV(cv(last))} ${ax.unit} on the ${anc.cpu}'s scale` }, lead);
        strong.title = `the chain in ${ax.unit}, through one master record on one runner model`;
        lead.append(` (95%: ${fmtV(lo)} to ${fmtV(hi)}) at ${tag(data.links[last])}. Anchored at ${ancName}, master's newest record on the ${anc.cpu} (${fmtV(anc.v)} ± ${ax.fmtH(anc.h)} ${ax.unit}, ${anc.n} rounds), the runner model with the most records of ${state.tCorpus} at ${tWord} (${anc.count} of ${anc.total}). The chain's ratios, measured on ${cpus.join(", ")}, carry it to every other merge from ${tag(data.links[segStart])}'s base on: an ${anc.cpu}'s ${ax.what}, not any one run's. ${ax.better}`);
        if (unanchored) lead.append(` ${unanchored} earlier segment${unanchored === 1 ? "" : "s"}, before a gap, ${unanchored === 1 ? "has" : "have"} no anchor and ${unanchored === 1 ? "is" : "are"} not drawn.`);
      } else {
        const lv = pct(L, sign), lo = pct(L - S, sign), hi = pct(L + S, sign);
        const strong = el("strong", { text: `${fig[1]}, ${state.tCorpus} at ${tWord}: ${fmtPct(lv)}` }, lead);
        strong.title = "chained change since the segment's start";
        lead.append(` (95%: ${fmtPct(Math.min(lo, hi))} to ${fmtPct(Math.max(lo, hi))}) from ${tag(data.links[segStart])}'s base to ${tag(data.links[last])}, over ${decoderLinks.filter((i) => chain[i][2] === sg).length} decoder merges, each measured on its own runner (${cpus.join(", ")}). ${ax.better}`);
      }
    }

    const W = Math.max(300, Math.round(body.clientWidth) || 700);
    const narrow = W < 560;
    const H1 = narrow ? 230 : 280, H2 = narrow ? 130 : 150, gapY = 38;
    const H = H1 + gapY + H2;
    const label = fig[1] + " of " + state.tCorpus + " at " + tWord + ", chained and per merge";
    const s = svg("svg", { viewBox: `0 0 ${W} ${H}`, width: W, height: H, role: "img", "aria-label": label }, body);
    const band = pts.flatMap(cb);
    let t1;
    if (abs) {
      t1 = coverTicks(ticks(Math.min(...band), Math.max(...band), narrow ? 4 : 5), Math.min(...band), Math.max(...band));
      // (throughput's axis as it was; CPU seconds and MB to their step, which can be fine)
      fmtTop = fig[0] === "wall" ? fmtMB : fmtStep(t1);
    } else {
      t1 = coverTicks(ticks(Math.min(0, ...band), Math.max(0, ...band), narrow ? 4 : 5), Math.min(0, ...band), Math.max(0, ...band));
    }
    const ownV = idx.filter((i) => own[i]).map((i) => [pct(own[i][0] - own[i][1], sign), pct(own[i][0] + own[i][1], sign)]).flat();
    const t2 = ticks(Math.min(0, ...ownV), Math.max(0, ...ownV), 3);
    coverTicks(t2, Math.min(0, ...ownV), Math.max(0, ...ownV));
    const meas = svg("text", { class: "bh-tick", x: 0, y: -50 }, s);
    const textW = (t) => { meas.textContent = t; return meas.getComputedTextLength(); };
    const tw = Math.max(24, ...t1.map((v) => textW(fmtTop(v))), ...t2.map((v) => textW(fmtPct(v))));
    meas.remove();
    const M = { l: Math.ceil(tw) + 12, r: 12, t: 14 + (abs ? 16 : 0), b: 26 };
    const inner = W - M.l - M.r;
    const xs = new Map(idx.map((i, k) => [i, M.l + (idx.length === 1 ? inner / 2 : 8 + (k * (inner - 16)) / (idx.length - 1))]));
    const y1 = (v) => M.t + (H1 - M.t - 8) * (1 - (v - t1[0]) / (t1[t1.length - 1] - t1[0] || 1));
    const top2 = H1 + gapY;
    const y2 = (v) => top2 + (H2 - M.b) * (1 - (v - t2[0]) / (t2[t2.length - 1] - t2[0] || 1));
    for (const v of t1) {
      svg("line", { x1: M.l, x2: W - M.r, y1: y1(v), y2: y1(v), class: v === 0 && !abs ? "bh-zero" : "bh-grid" }, s);
      svg("text", { x: M.l - 6, y: y1(v) + 4, class: "bh-tick", "text-anchor": "end" }, s).textContent = fmtTop(v);
    }
    for (const v of t2) {
      svg("line", { x1: M.l, x2: W - M.r, y1: y2(v), y2: y2(v), class: v === 0 ? "bh-zero" : "bh-grid" }, s);
      svg("text", { x: M.l - 6, y: y2(v) + 4, class: "bh-tick", "text-anchor": "end" }, s).textContent = fmtPct(v);
    }
    if (abs) {
      svg("text", { x: M.l, y: 12, class: "bh-unit" }, s).textContent = (narrow ? `${ax.short}, ${anc.cpu}'s scale, at ${anc.sha}` : `${ax.axis}, on the ${anc.cpu}'s scale, anchored at ${ancName}`);
    }
    svg("text", { x: M.l, y: top2 - 14, class: "bh-unit" }, s).textContent = (narrow ? "each merge's own change (95%)" : "each merge's own change, with its 95% interval (hollow: the decoder unchanged, an A/A pair)");
    // segments of the chain: a band and a line each, never bridged across a gap
    const segs = [];
    for (const i of pts) {
      const g = chain[i][2];
      if (!segs.length || segs[segs.length - 1].g !== g) segs.push({ g, pts: [] });
      segs[segs.length - 1].pts.push(i);
    }
    const gapLabels = [];
    for (const sgm of segs) {
      const p = sgm.pts;
      const upper = p.map((i) => `${xs.get(i)},${y1(cb(i)[1])}`);
      const lower = p.map((i) => `${xs.get(i)},${y1(cb(i)[0])}`).reverse();
      svg("polygon", { points: [...upper, ...lower].join(" "), class: "bh-band" }, s);
      svg("polyline", { points: p.map((i) => `${xs.get(i)},${y1(cv(i))}`).join(" "), class: "bh-chain" }, s);
      if (sgm !== segs[0]) {
        const xg = xs.get(p[0]) - 6;
        svg("line", { x1: xg, x2: xg, y1: M.t, y2: H - M.b, class: "bh-gap" }, s);
        // the label on the side of the line with room for it, so it never leaves the plot
        const right = xg > M.l + inner / 2;
        const gt = svg("text", { x: right ? xg - 3 : xg + 3, y: M.t + 10, class: "bh-tick", "text-anchor": right ? "end" : "start" }, s);
        gt.textContent = narrow ? "gap" : "gap: a decoder change with no link";
        // (a label that would run into an earlier one's says only "gap", or nothing)
        const span = (e) => { const b = e.getBBox(); return [b.x, b.x + b.width]; };
        const hits = (e) => gapLabels.some((q) => { const [a, b] = span(e), [c, d] = span(q); return a < d + 4 && c < b + 4; });
        if (hits(gt)) gt.textContent = "gap";
        if (hits(gt)) gt.remove();
        else gapLabels.push(gt);
        svg("title", {}, gt).textContent = "a decoder change with no link: the chain starts again here";
      }
    }
    // absolute: the anchor, ringed
    if (anc && pts.length) {
      const ring = svg("circle", { cx: xs.get(anc.i), cy: y1(cv(anc.i)), r: 7, class: "bh-anchor" }, s);
      svg("title", {}, ring).textContent = `the anchor: ${ancName}, master's record on the ${anc.cpu}, ${fmtV(anc.v)} ± ${ax.fmtH(anc.h)} ${ax.unit}`;
    }
    // x labels: as many as fit with a gap between them, the last always shown
    const minGap = narrow ? 40 : 46;
    const drawn = [];
    idx.forEach((i, k) => {
      const xx = xs.get(i);
      const last = k === idx.length - 1;
      if (!last && drawn.length && xx - drawn[drawn.length - 1].x < minGap) return;
      if (last) while (drawn.length && xx - drawn[drawn.length - 1].x < minGap) drawn.pop().el.remove();
      const anchor = idx.length > 1 && k === 0 ? "start" : last && idx.length > 1 ? "end" : "middle";
      const t = svg("text", { x: xx, y: H - 8, class: "bh-tick", "text-anchor": anchor }, s);
      t.textContent = tag(data.links[i]);
      drawn.push({ x: xx, el: t });
    });
    const on = new Set(pts);
    const show = (i) => {
      const l = data.links[i];
      readout.textContent = "";
      el("strong", { text: `${tag(l)} ` }, readout);
      readout.append(`${l.subject.replace(/\s*\(#\d+\)\s*$/, "")} · ${l.date.slice(0, 10)} · ${l.cpu}, bench ${l.bench}`);
      const o = own[i];
      if (o) {
        const a = pct(o[0] - o[1], sign), b = pct(o[0] + o[1], sign);
        readout.append(` · own change ${fmtPct(pct(o[0], sign))} (95%: ${fmtPct(Math.min(a, b))} to ${fmtPct(Math.max(a, b))}, ${o[2]} rounds)`);
      } else readout.append(" · not measured");
      if (!l.decoder) readout.append(" · the decoder unchanged: an A/A pair, adding nothing");
      if (abs && on.has(i)) {
        const [lo, hi] = cb(i);
        readout.append(` · chained ${fmtV(cv(i))} ${ax.unit} on the ${anc.cpu}'s scale (95%: ${fmtV(lo)} to ${fmtV(hi)})`);
        if (i === anc.i) readout.append(` · the anchor: master's record here on the ${anc.cpu}, ${anc.n} rounds`);
      } else if (!abs && chain[i]) readout.append(` · chained ${fmtPct(pct(chain[i][0], sign))}`);
      if (l.base_ok === false || l.head_ok === false) readout.append(" · its run's base or head differs from the merge's parent or the merge on the benchmarked paths");
      readout.append(" · ");
      el("a", { href: l.run, text: "run" }, readout);
      readout.append(" · ");
      el("a", { href: `${data.repo}/pull/${l.pr}`, text: "pull request" }, readout);
    };
    if (pts.length) {
      for (const i of idx) {
        const l = data.links[i];
        const g = svg("g", { tabindex: 0, class: "bh-pt", role: "button", "aria-label": abs && on.has(i) ? `${tag(l)}: ${fmtV(cv(i))} ${ax.unit} on the ${anc.cpu}'s scale` : `${tag(l)}` }, s);
        if (on.has(i)) svg("circle", { cx: xs.get(i), cy: y1(cv(i)), r: l.decoder ? 3.5 : 2.5, class: l.decoder ? "bh-dot-chain" : "bh-dot-aa" }, g);
        const o = own[i];
        if (o) {
          const a = pct(o[0] - o[1], sign), b = pct(o[0] + o[1], sign);
          const excl = Math.min(a, b) > 0 || Math.max(a, b) < 0;
          svg("line", { x1: xs.get(i), x2: xs.get(i), y1: y2(Math.min(a, b)), y2: y2(Math.max(a, b)), class: "bh-whisker", stroke: "var(--bh-ink-2)" }, g);
          svg("circle", { cx: xs.get(i), cy: y2(pct(o[0], sign)), r: 3.5, class: l.decoder ? (excl ? "bh-dot-own bh-dot-excl" : "bh-dot-own") : "bh-dot-aa" }, g);
        }
        svg("rect", { x: xs.get(i) - Math.max(4, inner / idx.length / 2), y: M.t, width: Math.max(8, inner / idx.length), height: H - M.t - M.b, class: "bh-hit" }, g);
        svg("title", {}, g).textContent = `${tag(l)} ${l.subject}`;
        for (const ev of ["pointerenter", "focus", "click"]) g.addEventListener(ev, () => show(i));
      }
      show(last);
    }
    if (pts.length) {
      const k1 = el("span", { class: "bh-ws-key" }, key2);
      el("span", { class: "bh-swatch is-line", style: "border-color:var(--bh-s1)" }, k1);
      k1.append(abs
        ? ` CI runners, merge by merge (measured, chained; ${ax.unit} on the ${anc.cpu}'s scale, anchored at ${anc.sha}; 95% band)  `
        : ` CI runners, merge by merge (measured, chained, 95% band)  `);
    }
    const note = abs
        ? `Top: the chain in ${ax.unit}, on one runner model's scale. CI's merges ran on several runner CPUs and the chain multiplies paired ratios, so it has no absolute scale of its own: it borrows the ${anc.cpu}'s, through master's newest record on that runner at a chained merge (${ancName}, ringed). Each merge's figure is that record carried by the chain's ratios; the band is the links' 95% interval between the merge and the anchor with the record's own, so it is narrowest at the anchor. This assumes each relative change holds across runners. Bottom: each merge's own change, its head against its base on one runner, in percent in either view. Point at, tap or Tab to a merge for its figures. What the chain assumes is under the chart.`
        : `Top: the change chained since the start, with its 95% band. Below: each merge's own change, its head against its base on one runner. Point at, tap or Tab to a merge for its figures. What the chain assumes is under the chart.`;
    el("p", { class: "bh-hero-note", text: note }, box);
  }

  // MB/s on an axis or in a readout
  const fmtMB = (v) => v.toFixed(Math.abs(v) < 100 ? 1 : 0);

  // CI's chain in a figure's own units (field: mb_s, cpu_s or rss_mb, each a [mean, half-width]
  // in master's records). Its merges ran on several runner CPUs and the chain multiplies paired
  // ratios (head over base, of wall, CPU and peak RSS alike: bench/links.py), so it has no
  // absolute scale of its own: it borrows one runner model's. That is the model with the most
  // master records of the corpus at T threads (bench-history.json's series; ties to the newest
  // record), through its newest record at a merge on the chain. The chain's ratios carry that
  // record to every other merge of its segment. Null when no record of any model sits at a chained merge.
  function ciAnchor(data, corpus, T, chain, field = "mb_s") {
    const sr = (data.series || []).find((q) => q.corpus === corpus && String(q.threads) === T);
    if (!sr) return null;
    const link = new Map(data.links.map((l, i) => [l.sha, i]));
    const cpuOf = (c) => ((data.classes_meta || [])[c] || {}).cpu || data.classes[c];
    const recs = sr.lines.flatMap((l) => l.points.filter((p) => p[field]).map((p) => ({ p, cpu: cpuOf(l.class), i: link.get(data.commits[p.c].sha) })));
    const count = new Map(), newest = new Map();
    for (const r of recs) {
      count.set(r.cpu, (count.get(r.cpu) || 0) + 1);
      newest.set(r.cpu, Math.max(newest.has(r.cpu) ? newest.get(r.cpu) : -1, r.p.c));
    }
    const cpus = [...count.keys()].sort((a, b) => count.get(b) - count.get(a) || newest.get(b) - newest.get(a));
    for (const cpu of cpus) {
      const at = recs.filter((r) => r.cpu === cpu && r.i !== undefined && chain[r.i]).sort((a, b) => b.p.c - a.p.c)[0];
      if (!at) continue;
      const [v, h] = at.p[field], cm = data.commits[at.p.c];
      return { cpu, i: at.i, v, h, r: Math.log1p(h / v), n: at.p.n, sha: cm.sha.slice(0, 7), pr: cm.pr, count: count.get(cpu), total: recs.length };
    }
    return null;
  }

  function table(data, metric, root, shown = () => true) {
    const [key, label, unit, fmt] = metric;
    const d = el("details", { class: "bh-table" }, root);
    el("summary", { text: `Every point as a table (${label}, ${unit})` }, d);
    const t = el("table", {}, el("div", { class: "bh-scroll" }, d));
    const hr = el("tr", {}, el("thead", {}, t));
    for (const h of ["corpus", "threads", "commit", "date", "class", `${label} (${unit})`, "± 95%", "rounds"]) el("th", { text: h }, hr);
    const tb = el("tbody", {}, t);
    for (const s of data.series) {
      if (state.threads !== "all" && String(s.threads) !== state.threads) continue;
      for (const l of s.lines) for (const p of l.points) {
        if (!p[key] || !shown(l.class)) continue;
        const cm = data.commits[p.c];
        const tr = el("tr", {}, tb);
        el("td", { text: s.corpus }, tr);
        el("td", { text: s.threads }, tr);
        const a = el("a", { href: `${data.repo}/commit/${cm.sha}`, text: cm.sha.slice(0, 7) }, el("td", {}, tr));
        a.title = cm.subject;
        el("td", { text: cm.date.slice(0, 10) }, tr);
        el("td", { text: data.classes[l.class] }, tr);
        el("td", { text: fmt(p[key][0]) }, tr);
        el("td", { text: fmt(p[key][1]) }, tr);
        el("td", { text: p.n }, tr);
      }
    }
  }

  // Every link as a table: each merged pull request's own paired change, before the chain's
  // start too (bench 1-2: the head ran first in every round, so not chained)
  function links(data, root) {
    if (!data.links || !data.links.length) return;
    const d = el("details", { class: "bh-table" }, root);
    el("summary", { text: `Every merge's own benchmark (${data.links.length} linked pull requests)` }, d);
    const key = `${state.tCorpus}|${state.tThreads}`;
    const fig = TRAJ.find((f) => f[0] === state.tFig) || TRAJ[0];
    const own = (data.changes[key] || {})[fig[0]] || [];
    const chain = ((data.chain.series || {})[key] || {})[fig[0]] || [];
    const t = el("table", {}, el("div", { class: "bh-scroll" }, d));
    const hr = el("tr", {}, el("thead", {}, t));
    for (const h of ["merge", "pull request", "runner", "bench", "decoder", `${fig[1]}, ${key.replace("|", " at ")} threads (95%)`, "chained"]) el("th", { text: h }, hr);
    const tb = el("tbody", {}, t);
    data.links.forEach((l, i) => {
      const tr = el("tr", {}, tb);
      el("a", { href: `${data.repo}/commit/${l.sha}`, text: l.sha.slice(0, 7) }, el("td", {}, tr)).title = l.subject;
      el("a", { href: `${data.repo}/pull/${l.pr}`, text: `#${l.pr}` }, el("td", {}, tr));
      el("td", { text: l.cpu }, tr);
      el("td", { text: `${l.bench}${l.balanced ? "" : " (head first)"}` }, tr);
      el("td", { text: l.decoder ? "changed" : "unchanged (A/A)" }, tr);
      const o = own[i];
      const a = o && pct(o[0] - o[1], fig[2]), b = o && pct(o[0] + o[1], fig[2]);
      el("td", { text: o ? `${fmtPct(pct(o[0], fig[2]))} (${fmtPct(Math.min(a, b))}, ${fmtPct(Math.max(a, b))})` : "–" }, tr);
      el("td", { text: chain[i] ? fmtPct(pct(chain[i][0], fig[2])) : "–" }, tr);
    });
    if (data.gaps && data.gaps.length) {
      el("p", { text: `Decoder changes with no link (the chain breaks at each): ${data.gaps.map((g) => (g.pr ? `#${g.pr}` : g.sha.slice(0, 7))).join(", ")}.` }, d);
    }
  }

  const RECENT = 5; // the newest releases drawn at full strength; the older ones muted
  function releasePicker(parent, runs, version, key, all, disambiguate = (r) => r.date, change, opts = {}) {
    if (!runs.length) return;
    if (!all && runs.length === 1) {
      if (!opts.preserveState) state[key] = runs[0].id;
      const control = el("div", { class: "bh-control bh-control-release" }, parent);
      el("span", { class: "bh-control-label", text: opts.label || "Release" }, control);
      const single = opts.singleLabel || `${version(runs[0])} · ${disambiguate(runs[0])} (only record)`;
      el("span", { class: "bh-single-pill", text: single }, control);
      return;
    }
    if (all) {
      if (state[key] !== "all" && !runs.some((r) => r.id === state[key])) state[key] = "all";
    } else if (!runs.some((r) => r.id === state[key])) {
      state[key] = runs[0].id;
    }
    const control = el("div", { class: "bh-control bh-control-release" }, parent);
    el("span", { class: "bh-control-label", text: opts.label || "Release" }, control);
    const group = el("div", { class: "bh-seg bh-release-picker", role: "group", "aria-label": "Run" }, control);
    const set = (v) => { state[key] = v; };
    const button = (v, text, id, name) => {
      const b = el("button", {
        type: "button", "aria-pressed": String(v === state[key]),
        "aria-label": name || text, "data-hero-id": id, text,
      }, group);
      b.addEventListener("click", () => change(set, v, id));
    };
    if (all) button("all", "All releases", "release-all", "All releases");
    const counts = new Map();
    runs.forEach((r) => counts.set(version(r), (counts.get(version(r)) || 0) + 1));
    const names = runs.map((r) => (counts.get(version(r)) > 1 || opts.alwaysDisambiguate)
      ? `${version(r)} · ${disambiguate(r)}` : version(r));
    const label = (i) => (names.indexOf(names[i]) === names.lastIndexOf(names[i])
      ? names[i] : `${names[i]} · run ${i - names.indexOf(names[i]) + 1}`);
    const latest = runs[0];
    button(latest.id, version(latest), "release-latest", `Latest run ${label(0)}`);
    if (runs.length < 2) return;
    const select = el("select", { "aria-label": "Other runs", "data-hero-id": "release-other" }, group);
    el("option", { value: "", text: "More runs", disabled: "" }, select);
    runs.slice(1).forEach((r, i) => el("option", { value: r.id, text: label(i + 1) }, select));
    select.value = runs.slice(1).some((r) => r.id === state[key]) ? state[key] : "";
    select.addEventListener("change", () => change(set, select.value, "release-other"));
  }

  // Shared All-releases overlay chart: OKLab release colour ramp, newest release highlighted,
  // dynamic SVG margins (no clipped text on desktop or phone), missing cells break segments,
  // hover/tap/focus detail + pinned focus with explicit Reset focus button.
  function releaseOverlayChart(box, {
    releases, threads, point, unit, shortUnit = null, abs = true, zoom = false,
    discrete = false, xLabel = null, guideThread = null, baseline = null,
    legendExtras = [], ariaLabel = null, top = 0, colours = null, seriesName = "arm",
  }) {
    const body = el("div", { class: "bh-hero-chart bh-whole-output-chart" }, box);
    const legendBar = el("div", { class: "bh-legend-bar" }, box);
    const legend = el("div", { class: "bh-hero-commit bh-scaling-legend" }, legendBar);
    const resetBtn = el("button", {
      type: "button", class: "bh-reset-focus", "data-hero-id": "reset-focus",
      text: "Reset focus", hidden: "",
    }, legendBar);
    const readout = el("p", {
      class: "bh-hero-commit bh-scaling-readout", "aria-live": "polite",
      text: `Tap or focus a point for its figures. Select a ${seriesName} in the legend to keep it highlighted.`,
    }, box);

    const series = releases.map((release) => threads.map((t) => point(release, t)));
    const allPts = series.flat().filter(Boolean);
    const values = allPts.flatMap((p) => p.y);
    if (!values.length) {
      readout.textContent = "No comparable measurements for this selection.";
      resetBtn.remove();
      return;
    }
    if (baseline) values.push(baseline.y);

    const W = Math.max(260, Math.round(body.clientWidth) || 700);
    const narrow = W < 560;
    const veryNarrow = W < 430;
    const H = narrow ? 268 : 320;
    const rawMin = Math.min(...values), rawMax = Math.max(...values);
    const lo = zoom ? rawMin * 0.96 : (abs ? 0 : Math.min(0, rawMin));
    const hi = abs ? Math.max(rawMax, top, lo + 1) : Math.max(0, rawMax);
    const yt = ticks(lo, hi, narrow ? 4 : 5);
    const step = yt.length > 1 ? yt[1] - yt[0] : 1;
    while (yt.at(-1) < hi) yt.push(+(yt.at(-1) + step).toFixed(10));
    if (zoom) {
      while (yt[0] > rawMin && yt[0] - step >= 0) yt.unshift(+(yt[0] - step).toFixed(10));
    } else if (!abs) {
      while (yt[0] > rawMin) yt.unshift(+(yt[0] - step).toFixed(10));
    }

    const s = svg("svg", {
      viewBox: `0 0 ${W} ${H}`, width: W, height: H, role: "group",
      "aria-label": ariaLabel || `${unit} by requested thread count, series by arm`,
    }, body);

    // Measure text widths before fixing margins so labels never overflow the SVG viewBox.
    const meas = svg("text", { class: "bh-tick", x: 0, y: -50 }, s);
    const textW = (t, cls = "bh-tick") => {
      meas.setAttribute("class", cls);
      meas.textContent = t;
      return meas.getComputedTextLength();
    };
    const fmtY = abs ? ((v) => v.toLocaleString()) : fmtPct;
    const maxTickW = Math.max(26, ...yt.map((v) => textW(fmtY(v))));
    const n = releases.length;
    const recent = Math.min(RECENT, n), old = n - recent;
    const recentWithEnd = releases.map((r, i) => {
      if (i < old) return null;
      let last = null;
      series[i].forEach((p, j) => { if (p) last = { r, i, j, t: threads[j], p }; });
      return last;
    }).filter(Boolean);
    const showEndAll = !veryNarrow && recentWithEnd.length > 0;
    const visibleEnds = showEndAll
      ? recentWithEnd
      : recentWithEnd.filter((e) => e.i === n - 1);
    const maxEndW = visibleEnds.length ? Math.max(...visibleEnds.map((e) => textW(e.r))) : 0;
    const M = {
      l: Math.ceil(maxTickW) + 12,
      r: visibleEnds.length ? Math.ceil(maxEndW) + 20 : 16,
      t: 24,
      b: 38,
    };
    if (W - M.l - M.r < 120 && visibleEnds.length > 1) {
      // Fall back to newest-only end label on tight phone widths so the plot stays readable.
      const onlyNewest = recentWithEnd.filter((e) => e.i === n - 1);
      visibleEnds.length = 0;
      visibleEnds.push(...onlyNewest);
      M.r = onlyNewest.length ? Math.ceil(textW(onlyNewest[0].r)) + 18 : 14;
    }

    const right = W - M.r, bottom = H - M.b, plotW = right - M.l;
    const y = (v) => M.t + (bottom - M.t) * (1 - (v - yt[0]) / (yt.at(-1) - yt[0] || 1));
    const xMap = new Map();
    if (discrete && threads.length === 2) {
      xMap.set(threads[0], M.l + plotW * 0.22);
      xMap.set(threads[1], M.l + plotW * 0.78);
    } else if (discrete) {
      const pad = Math.min(18, plotW * 0.08);
      threads.forEach((t, j) => {
        xMap.set(t, threads.length === 1 ? M.l + plotW / 2 : M.l + pad + (j * (plotW - 2 * pad)) / (threads.length - 1));
      });
    } else {
      const pad = Math.min(10, plotW * 0.03);
      const first = threads[0], span = threads.at(-1) - first;
      threads.forEach((t) => {
        xMap.set(t, M.l + pad + (plotW - 2 * pad) * (span ? (t - first) / span : 0.5));
      });
    }
    const x = (t) => xMap.get(t);

    // Y gridlines and ticks
    for (const v of yt) {
      svg("line", {
        x1: M.l, x2: right, y1: y(v), y2: y(v),
        class: v === 0 && !abs ? "bh-zero" : "bh-grid",
      }, s);
      svg("text", { x: M.l - 6, y: y(v) + 4, class: "bh-tick", "text-anchor": "end" }, s).textContent = fmtY(v);
    }

    // Unit label clamped inside [4, W - 4]
    const uText = narrow && shortUnit ? shortUnit : unit;
    const uWidth = textW(uText, "bh-unit");
    const uX = M.l + uWidth <= W - 4 ? M.l : Math.max(4, W - uWidth - 4);
    svg("text", { x: uX, y: 13, class: "bh-unit" }, s).textContent = uText;

    // Optional guide lines for discrete 2-point view or selected matrix thread
    if (discrete && threads.length === 2) {
      for (const t of threads) {
        svg("line", { x1: x(t), x2: x(t), y1: M.t, y2: bottom, class: "bh-grid bh-guide" }, s);
      }
    } else if (guideThread !== null && xMap.has(guideThread)) {
      svg("line", { x1: x(guideThread), x2: x(guideThread), y1: M.t, y2: bottom, class: "bh-grid bh-guide" }, s);
    }

    // X ticks (prevent overlaps on narrow phones while keeping first and last visible)
    const placedX = [];
    const minTickGap = 24;
    threads.forEach((t, j) => {
      const tx = x(t);
      const isFirst = j === 0, isLast = j === threads.length - 1;
      const lbl = discrete && threads.length === 2 ? `${t}T` : String(t);
      const tw = textW(lbl);
      const anchor = (isFirst && tx - tw / 2 < 2) ? "start" : (isLast && tx + tw / 2 > W - 2) ? "end" : "middle";
      const leftEdge = anchor === "start" ? tx : anchor === "end" ? tx - tw : tx - tw / 2;
      const rightEdge = leftEdge + tw;
      if (!isFirst && !isLast && placedX.some(([a, b]) => leftEdge < b + 6 && rightEdge > a - 6)) return;
      if (isLast && placedX.length && leftEdge < placedX.at(-1)[1] + 6 && !isFirst) {
        // Keep last tick; pop colliding non-first previous tick.
        if (placedX.length > 1) {
          placedX.pop();
          s.querySelectorAll("text[data-thread]").forEach((elPrev, idx, arr) => {
            if (idx === arr.length - 1) elPrev.remove();
          });
        }
      }
      if (!isFirst && !isLast && placedX.length && tx - (placedX.at(-1)[0] + placedX.at(-1)[1]) / 2 < minTickGap) return;
      svg("text", { x: tx, y: bottom + 15, class: "bh-tick", "data-thread": t, "text-anchor": anchor }, s).textContent = lbl;
      placedX.push([leftEdge, rightEdge]);
    });

    const xCaption = xLabel || (discrete && threads.length === 2
      ? `Measured requested threads (${threads.join("T, ")}T only)`
      : "Requested threads");
    const capW = textW(xCaption);
    const capCenter = M.l + plotW / 2;
    const capX = Math.max(4 + capW / 2, Math.min(W - 4 - capW / 2, capCenter));
    svg("text", { x: capX, y: H - 5, class: "bh-tick", "text-anchor": "middle" }, s).textContent = xCaption;

    // One measured figure for another decoder, held across the thread axis. Its label sits
    // under the line at the right, clear of curves that have risen past it.
    if (baseline) {
      const g = svg("g", {
        class: "rs-baseline", role: "img", "data-value": baseline.y.toFixed(3), "aria-label": baseline.text,
      }, s);
      svg("title", {}, g).textContent = baseline.text;
      svg("line", { x1: M.l, x2: right, y1: y(baseline.y), y2: y(baseline.y) }, g);
      svg("text", { x: right - 2, y: y(baseline.y) + 15, class: "bh-tick", "text-anchor": "end" }, g).textContent = baseline.label;
    }

    // Release colour ramp (OKLab arc length, matching light/dark scheme stops)
    const cs = getComputedStyle(box), cv = (k) => cs.getPropertyValue(k).trim();
    const full = Ok.ramp([0, 1, 2, 3, 4].map((k) => cv(`--bh-rel-${k}`)));
    const muteL = [+cv("--bh-rel-mute-l0"), +cv("--bh-rel-mute-l1")], muteC = +cv("--bh-rel-mute-c");
    const strong = colours || releases.map((_, i) => (n < 2 ? full(1) : full(i / (n - 1))));
    const base = colours || releases.map((_, i) => {
      if (i >= old) return recent < 2 ? full(1) : full((i - old) / (recent - 1));
      const f = old < 2 ? 1 : i / (old - 1);
      return Ok.hex([muteL[0] + (muteL[1] - muteL[0]) * f, muteC, Ok.lch(strong[i])[2]]);
    });
    const hue = (i) => `--rc:${base[i]};--rf:${i >= old ? base[i] : strong[i]}`;

    const tip = el("div", { class: "bh-tip", hidden: "", "aria-hidden": "true" }, body);
    const hideTip = () => { tip.hidden = true; };
    body.addEventListener("pointerleave", (event) => { if (event.pointerType !== "touch") hideTip(); });

    const groups = [], buttons = [];
    let pinned = null, hover = null;
    const raise = svg("g", { class: "bh-raise is-on", "aria-hidden": "true" }, s);
    let raised = null;

    const applyHighlight = () => {
      const active = pinned !== null ? pinned : hover;
      groups.forEach((g, i) => {
        g.classList.toggle("is-on", i === active);
        g.classList.toggle("is-dim", active !== null && i !== active);
        buttons[i].classList.toggle("is-focus", i === active);
        buttons[i].setAttribute("aria-pressed", String(i === pinned));
      });
      // Paint only the visible geometry on top. SVG <use> can lose scoped styles
      // inside its shadow tree and paint the transparent hit circles solid black.
      if (active !== raised) {
        raised = active;
        raise.replaceChildren();
        if (active !== null) {
          raise.setAttribute("style", hue(active));
          for (const shape of groups[active].querySelectorAll(".bh-line, .bh-whisker, .bh-dot")) {
            raise.appendChild(shape.cloneNode(false));
          }
        }
      }
      resetBtn.hidden = pinned === null;
    };
    const clearFocus = () => {
      pinned = null;
      hover = null;
      hideTip();
      applyHighlight();
    };
    resetBtn.addEventListener("click", clearFocus);
    s.addEventListener("click", (event) => {
      if (!event.target.closest(".bh-scaling-point, .bh-line-hit, .bh-end")) {
        hideTip();
        if (pinned !== null) clearFocus();
      }
    });

    const showTip = (name, text, px, py, colorHex) => {
      readout.textContent = `${name}. ${text}`;
      tip.textContent = "";
      el("div", { class: "bh-tip-title", text: name }, tip);
      const row = el("div", { class: "bh-tip-row is-on" }, tip);
      if (colorHex) el("span", { class: "bh-swatch", style: `background:${colorHex}` }, row);
      el("span", { text }, row);
      tip.hidden = false;
      const bw = body.clientWidth || W;
      const scale = bw / W;
      const left = Math.max(4, Math.min(px * scale - 24, bw - tip.offsetWidth - 4));
      const above = py * scale - tip.offsetHeight - 12;
      tip.style.left = `${left}px`;
      tip.style.top = `${above < 4 ? py * scale + 12 : above}px`;
    };

    releases.forEach((release, i) => {
      const isNewest = i === n - 1;
      const isMuted = i < old;
      const group = svg("g", {
        class: `bh-rel bh-dp-series${isNewest ? " is-newest" : ""}${isMuted ? " is-muted" : " is-recent"}`,
        "data-arm": release, style: hue(i),
      }, s);
      groups.push(group);
      const colorHex = i >= old ? base[i] : strong[i];

      // Break polyline segments at missing cells — never bridge gaps.
      let line = [];
      const flushLine = () => {
        if (line.length > 1) {
          const ptsAttr = line.join(" ");
          svg("polyline", { points: ptsAttr, class: "bh-line", fill: "none" }, group);
          const lh = svg("polyline", { points: ptsAttr, class: "bh-line-hit", fill: "none" }, group);
          lh.addEventListener("pointerenter", () => { hover = i; applyHighlight(); });
          lh.addEventListener("pointerleave", (ev) => {
            if (ev.pointerType !== "touch") { if (hover === i) hover = null; applyHighlight(); hideTip(); }
          });
          lh.addEventListener("click", (ev) => {
            ev.stopPropagation();
            pinned = pinned === i ? null : i;
            hover = pinned === null ? null : i;
            applyHighlight();
          });
        }
        line = [];
      };
      series[i].forEach((p, j) => {
        if (p) line.push(`${x(threads[j])},${y(p.y[0])}`);
        else flushLine();
      });
      flushLine();

      series[i].forEach((p, j) => {
        if (!p) return;
        const t = threads[j], px = x(t), py = y(p.y[0]);
        if (p.y[1] < p.y[2]) {
          svg("line", { x1: px, x2: px, y1: y(p.y[1]), y2: y(p.y[2]), class: "bh-whisker" }, group);
        }
        const name = release === "W5 1T" ? `W5 1T · vs ${t}T candidate` : `${release} · ${t} requested thread${t === 1 ? "" : "s"}`;
        const mark = svg("g", {
          class: "bh-scaling-point bh-pt", tabindex: 0, role: "button",
          "data-arm": release, "data-thread": t, "data-value": p.y[0].toFixed(3),
          "aria-label": `${name}. ${p.text}`,
        }, group);
        svg("circle", { cx: px, cy: py, r: 10, class: "bh-hit" }, mark);
        svg("circle", { cx: px, cy: py, r: isNewest ? 4.5 : 3.25, class: "bh-dot", "pointer-events": "none" }, mark);
        svg("title", {}, mark).textContent = `${name}. ${p.text}`;
        const onShow = () => { hover = i; applyHighlight(); showTip(name, p.text, px, py, colorHex); };
        mark.addEventListener("pointerenter", onShow);
        mark.addEventListener("focus", onShow);
        mark.addEventListener("pointerleave", (ev) => {
          if (ev.pointerType !== "touch") { if (hover === i) hover = null; applyHighlight(); hideTip(); }
        });
        mark.addEventListener("blur", () => { if (hover === i) hover = null; applyHighlight(); hideTip(); });
        mark.addEventListener("click", (ev) => {
          ev.stopPropagation();
          pinned = pinned === i ? null : i;
          hover = pinned === null ? null : i;
          applyHighlight();
          showTip(name, p.text, px, py, colorHex);
        });
        mark.addEventListener("keydown", (ev) => {
          if (ev.key === "Escape") clearFocus();
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            pinned = pinned === i ? null : i;
            hover = pinned === null ? null : i;
            applyHighlight();
            showTip(name, p.text, px, py, colorHex);
          }
        });
      });
    });

    // Keep the highlight above the curves without moving any focused element.
    s.appendChild(raise);

    // Direct right-hand labels for recent releases (nudged & clamped inside [M.t+8, bottom-2])
    const ends = visibleEnds.map((e) => ({
      ...e, x0: x(e.t), y0: y(e.p.y[0]), y: y(e.p.y[0]),
    })).sort((a, b) => a.y0 - b.y0);
    const gap = 16;
    for (let q = 1; q < ends.length; q++) ends[q].y = Math.max(ends[q].y, ends[q - 1].y + gap);
    const maxY = bottom - 2, minY = M.t + 8;
    const over = ends.length ? ends.at(-1).y - maxY : 0;
    if (over > 0) for (const e of ends) e.y -= over;
    for (let q = ends.length - 2; q >= 0; q--) ends[q].y = Math.min(ends[q].y, ends[q + 1].y - gap);
    if (ends.length && ends[0].y < minY) {
      const shift = minY - ends[0].y;
      for (const e of ends) e.y = Math.min(maxY, e.y + shift);
    }
    for (const e of ends) {
      const lg = svg("g", { class: "bh-end", style: hue(e.i) }, groups[e.i]);
      svg("line", { x1: e.x0 + 4, x2: e.x0 + 11, y1: e.y0, y2: e.y, class: "bh-leader" }, lg);
      svg("text", {
        x: e.x0 + 14, y: e.y + 4,
        class: `bh-tick bh-end-label${e.i === n - 1 ? " is-newest" : ""}`,
      }, lg).textContent = e.r;
      lg.addEventListener("pointerenter", () => { hover = e.i; applyHighlight(); });
      lg.addEventListener("pointerleave", () => { if (hover === e.i) hover = null; applyHighlight(); });
      lg.addEventListener("click", (ev) => {
        ev.stopPropagation();
        pinned = pinned === e.i ? null : e.i;
        hover = pinned === null ? null : e.i;
        applyHighlight();
      });
    }

    // Legend buttons (recent inline, earlier releases in disclosure)
    const archive = old ? el("details", { class: "bh-series-archive" }, box) : null;
    if (archive) el("summary", { text: `Earlier releases (${old})` }, archive);
    const olderKeys = archive ? el("div", { class: "bh-hero-commit" }, archive) : null;
    releases.forEach((release, i) => {
      const b = el("button", {
        type: "button",
        class: `bh-ws-key bh-ws-item${i === n - 1 ? " is-newest" : ""}${i < old ? " is-muted" : ""}`,
        "aria-pressed": "false", "data-key": release, style: hue(i),
      }, i < old ? olderKeys : legend);
      el("span", { class: "bh-swatch" }, b);
      el("span", { text: release }, b);
      buttons.push(b);
      b.addEventListener("click", () => {
        pinned = pinned === i ? null : i;
        hover = pinned === null ? null : i;
        applyHighlight();
      });
      for (const ev of ["pointerenter", "focus"]) {
        b.addEventListener(ev, () => { hover = i; applyHighlight(); });
      }
      for (const ev of ["pointerleave", "blur"]) {
        b.addEventListener(ev, () => { if (hover === i) hover = null; applyHighlight(); });
      }
    });
    for (const extra of legendExtras) {
      const span = el("span", { class: "bh-ws-key" }, legend);
      if (extra.swatchClass) el("span", { class: `bh-swatch ${extra.swatchClass}`, style: extra.swatchStyle || null }, span);
      span.append(` ${extra.label}`);
    }
    meas.remove();
    applyHighlight();
  }

  // Every verified i9 result on one pair of axes (docs/scripts/bench_history.py i9_overview).
  // Series share a chart only if their timing boundary, output pages and corpus are equal.
  // One line is one trial of one run: repeats lie over each other, and are never averaged.
  const DECODER_ORDER = ["M0 master", "M0", "M1", "M3a", "W5 one-thread", "W5", "W6", "Repaired M3a"];
  const DECODER_COLOURS = {
    "M0 master": "var(--bh-old)", M0: "var(--bh-s5)", M1: "var(--bh-s7)", M3a: "var(--bh-s1)",
    "W5 one-thread": "var(--bh-s4)", W5: "var(--bh-s4)", W6: "var(--bh-s3)", "Repaired M3a": "var(--bh-s2)",
  };
  const RUN_TITLES = { 34: "#34 Repaired M3a", 33: "#33 W6", 30: "#30 M3a", 24: "#24 Overnight" };
  const runTitle = (r) => RUN_TITLES[r.pr] || r.id;
  const CORPORA = {
    "wd-256": "Wikidata 256 MiB", "wd-64": "Wikidata 64 MiB", "heldout-docs": "heldout-docs 34 MB",
    binary: "binary 17 MB", source: "source 1.4 MB", "binary-32": "binary-32 34 MB",
    "source-32": "source-32 36 MB", "inter-96": "inter-96 101 MB", "mixed-6": "mixed-6 6 MB",
  };
  const chunkText = (kib) => (kib === 1024 ? "1 MiB" : kib + " KiB");

  function ledger(iq, box) {
    const all = [...iq.attempts, ...iq.pending].reverse();
    const valid = all.filter((a) => a.outcome.startsWith("VALID")).length;
    const log = el("details", { class: "bh-table bh-ledger" }, box);
    el("summary", {
      text: `Attempt ledger: ${all.length} attempts, ${valid} valid, ${all.length - valid} with no result`,
    }, log);
    for (const a of all) {
      const p = el("p", { class: "bh-hero-commit" }, log);
      const pr = a.pr ? "#" + a.pr + " · " : "";
      el("strong", { text: pr + a.outcome + " · " }, p);
      el("a", { href: a.bundle_url || a.url, text: a.id }, p);
      p.append(" · " + a.reason + " ");
      if (a.journal_url) el("a", { href: a.journal_url, text: "Result" }, p);
      if (a.sha256) el("code", { text: " SHA-256 " + a.sha256 }, p);
    }
  }

  // The top of a corpus's GB/s axis: the same for every timing, experiment and view.
  const corpusTop = (iq, corpus) => Math.max(...iq.overview.series
    .filter((s) => s.corpus === corpus).flatMap((s) => s.points.map((p) => p.gbps)));

  const DECISIONS = {
    "chunk10 stream": "256 KiB chunks at 10 threads", "chunk20 stream": "at 20 threads",
    "guard stream": "streaming guard", "guard oneshot": "fresh-output guard",
    "stream api": "streaming", "stream stream": "streaming", "single stream": "against one thread", "stored oneshot": "stored blocks",
  };
  const plain = (v) => (/^[A-Z]+_[A-Z_]+$/.test(v) ? v.toLowerCase().replaceAll("_", " ") : v);

  function overview(iq, box, seg, change, openRun) {
    const o = iq.overview;
    if (!o || !o.series.length) {
      el("p", { text: "No verified physical receipt available." }, box);
      ledger(iq, box);
      return;
    }
    const runs = iq.runs; // oldest first
    const choose = (label, key, options) => {
      if (!options.some(([v]) => v === state[key])) state[key] = options[0][0];
      seg(label, options, state[key], (v) => (state[key] = v));
      return state[key];
    };
    // The two Wikidata files as buttons, as every other corpus has fewer results; the rest in a list.
    const pickCorpus = (names, value) => {
      const near = names.filter((c) => c.startsWith("wd-")), far = names.filter((c) => !near.includes(c));
      const control = el("div", { class: "bh-control bh-control-release" }, box.querySelector(".bh-submenu"));
      el("span", { class: "bh-control-label", text: "Corpus" }, control);
      const group = el("div", { class: "bh-seg bh-release-picker", role: "group", "aria-label": "Corpus" }, control);
      const set = (v) => { state.oCorpus = v; };
      for (const c of near) {
        el("button", { type: "button", "aria-pressed": String(c === value), "data-hero-id": "corpus-" + c, text: CORPORA[c] }, group)
          .addEventListener("click", () => change(set, c, "corpus-" + c));
      }
      const select = el("select", { "aria-label": "Other corpora", "data-hero-id": "corpus-other" }, group);
      el("option", { value: "", text: "Other corpora", disabled: "" }, select);
      for (const c of far) el("option", { value: c, text: CORPORA[c] }, select);
      select.value = far.includes(value) ? value : "";
      select.addEventListener("change", () => change(set, select.value, "corpus-other"));
    };
    const experiment = choose("Experiment", "oRun", [["all", "All"], ...[...runs].reverse().map((r) => [r.id, runTitle(r)])]);
    const process = choose("Timing", "oTiming", [
      ["stream", "Streaming"], ["new", "First decode"], ["warm", "Repeat decode"],
    ]);
    const stop = process === "stream" ? "" : choose("Clock stops", "oStop", [["", "On return"], ["_drop", "After release"]]);
    const timing = process + stop;
    let pool = o.series.filter((s) => s.timing === timing);
    const names = Object.keys(CORPORA).filter((c) => pool.some((s) => s.corpus === c));
    if (!names.includes(state.oCorpus)) state.oCorpus = names[0];
    const corpus = state.oCorpus;
    pickCorpus(names, corpus);
    pool = pool.filter((s) => s.corpus === corpus);
    const kinds = [["calloc_4k", "4 KiB"], ["madv_hugepage", "Huge"]].filter(([v]) => pool.some((s) => s.pages === v));
    const pages = !kinds.length ? "reused" : kinds.length === 1 ? kinds[0][0] : choose("Output pages", "oPages", kinds);
    const T = state.oThreads;

    // A configuration is a decoder and its chunk size: one colour, one dash, one legend entry.
    const configs = new Map();
    for (const s of pool.filter((s) => s.pages === pages)) {
      const key = s.decoder + " · " + chunkText(s.chunk_kib);
      if (!configs.has(key)) configs.set(key, { key, decoder: s.decoder, kib: s.chunk_kib, series: [] });
      configs.get(key).series.push(s);
    }
    const list = [...configs.values()].sort((a, b) =>
      DECODER_ORDER.indexOf(b.decoder) - DECODER_ORDER.indexOf(a.decoder) || a.kib - b.kib);
    const largest = Math.max(...list.map((c) => c.kib));
    const inRun = (s) => experiment === "all" || s.run === experiment;
    const at = (c, t) => c.series.filter(inRun).flatMap((s) => s.points
      .filter((p) => p.threads === t).map((p) => ({ ...p, s })));
    const gb = (v) => v.toFixed(2);
    const span = (ps) => {
      const v = ps.map((p) => p.gbps), a = gb(Math.min(...v)), b = gb(Math.max(...v));
      return a === b ? a : a + "–" + b;
    };
    const refs = (ps) => [...new Set(ps.map((p) => "#" + p.s.pr))].join(", ");

    const lead = el("p", { class: "bh-hero-focus" }, box);
    let repeat = "";
    const here = list.map((c) => ({ c, ps: at(c, T) })).filter((e) => e.ps.length);
    const tWord = T + (T === 1 ? " thread" : " threads");
    if (here.length) {
      const best = here.reduce((a, b) => (Math.max(...b.ps.map((p) => p.gbps)) > Math.max(...a.ps.map((p) => p.gbps)) ? b : a));
      const first = here.at(-1);
      el("strong", { text: `${CORPORA[corpus]} at ${tWord}: up to ${gb(Math.max(...best.ps.map((p) => p.gbps)))} GB/s` }, lead);
      lead.append(`, ${best.c.key} chunks (${refs(best.ps)}).`);
      if (first !== best) lead.append(` The earliest decoder here, ${first.c.decoder}, reached ${span(first.ps)} (${refs(first.ps)}).`);
      if (best.c.decoder === "M3a") {
        const fixed = here.filter((e) => e.c.decoder === "Repaired M3a")
          .sort((a, b) => Math.max(...b.ps.map((p) => p.gbps)) - Math.max(...a.ps.map((p) => p.gbps)))[0];
        lead.append(` M3a accepts some invalid codes${fixed ? `; Repaired M3a reached ${gb(Math.max(...fixed.ps.map((p) => p.gbps)))} (${refs(fixed.ps)})` : ""}.`);
      }
      const rep = here.filter((e) => new Set(e.ps.map((p) => p.s.run)).size > 1)
        .sort((a, b) => new Set(b.ps.map((p) => p.s.run)).size - new Set(a.ps.map((p) => p.s.run)).size)[0];
      if (rep) repeat = ` ${rep.c.key} was timed in ${new Set(rep.ps.map((p) => p.s.run)).size} experiments and gave ${span(rep.ps)} GB/s at ${tWord}, so treat gaps that small between experiments as noise.`;
    } else {
      lead.append(`${experiment === "all" ? "No experiment" : runTitle(runs.find((r) => r.id === experiment))} measured ${CORPORA[corpus]} this way at ${tWord}.`);
    }

    const wrap = el("div", { class: "bh-ov" }, box);
    const legendBar = el("div", { class: "bh-legend-bar" }, wrap);
    const legend = el("div", { class: "bh-scaling-legend", role: "group", "aria-label": "Pin decoders" }, legendBar);
    const reset = el("button", { type: "button", class: "bh-reset-focus", text: "Clear pins", hidden: "" }, legendBar);
    const readout = el("p", { class: "bh-hero-commit bh-scaling-readout", "aria-live": "polite" }, box);
    const idle = "Select decoders to pin and compare them. Point at, tap or Tab to a mark for its figures.";
    readout.textContent = idle;

    const pins = state.oPins;
    const marks = []; // [element, config key], in both panels and the legend
    let hover = []; // the decoders under the pointer or focus
    const paint = () => {
      const live = [...pins].filter((k) => configs.has(k));
      for (const [node, key] of marks) {
        const on = live.includes(key) || hover.includes(key);
        node.classList.toggle("is-on", on);
        node.classList.toggle("is-dim", !on && (live.length > 0 || hover.length > 0));
        if (node.tagName === "BUTTON") node.setAttribute("aria-pressed", String(live.includes(key)));
      }
      reset.hidden = !live.length;
    };
    const toggle = (...keys) => {
      const off = keys.every((k) => pins.has(k));
      for (const k of keys) { if (off) pins.delete(k); else pins.add(k); }
      paint();
    };
    reset.addEventListener("click", () => { pins.clear(); hover = []; paint(); legend.querySelector("button")?.focus(); });

    // A verdict is its whole decision's, not this one mark's.
    const verdictText = (p) => (p.decision ? (DECISIONS[p.decision] ? DECISIONS[p.decision] + " " : "") + "decision: " : "") + plain(p.verdict);
    const describe = (c, t) => at(c, t).map((p) => {
      let text = `#${p.s.pr}: ${gb(p.gbps)} GB/s, ${p.mean_ms.toFixed(1)} ms mean of ${p.n}`;
      if (p.ratio) text += `. ${p.ratio[0].toFixed(3)}× the time of ${p.s.against.replace(" (control)", "")} in the same trial`;
      if (p.verdict) text += ` (${verdictText(p)})`;
      if (p.variable) text += ". Variable";
      if (p.clock_dip) text += ". Clock dip";
      return text;
    });

    const yt = coverTicks(ticks(0, corpusTop(iq, corpus), 5), 0, corpusTop(iq, corpus));
    const panel = (title, cls) => {
      const p = el("div", { class: "bh-ov-panel " + cls }, wrap);
      const top = el("div", { class: "bh-ov-head" }, p);
      el("h3", { class: "bh-ov-title", text: title }, top);
      if (cls === "is-runs") {
        seg("Threads", o.threads.map((t) => [t, String(t)]), T, (v) => (state.oThreads = v), top);
      }
      return el("div", { class: "bh-hero-chart" }, p);
    };
    const bodies = [
      panel("By thread count", "is-threads"),
      panel(`By experiment, at ${tWord}`, "is-runs"),
    ];

    const show = (f, pts) => {
      hover = pts.map((p) => p.c.key);
      paint();
      for (const p of f.points) p.n.classList.toggle("is-near", pts.includes(p));
      const [{ t, x, y }] = pts, threads = `${t} thread${t === 1 ? "" : "s"}`;
      f.tip.textContent = "";
      if (pts.length === 1) {
        el("div", { class: "bh-tip-title", text: `${pts[0].c.key} chunks, ${threads}` }, f.tip);
        for (const p of at(pts[0].c, t)) {
          el("div", { class: "bh-tip-row", text: `#${p.s.pr}: ${gb(p.gbps)} GB/s${p.verdict ? " · " + verdictText(p) : ""}` }, f.tip);
        }
      } else {
        el("div", { class: "bh-tip-title", text: `${pts.length} decoders meet here, ${threads}` }, f.tip);
        for (const { c } of pts) {
          const ps = at(c, t);
          el("div", { class: "bh-tip-row", text: `${c.key}: ${span(ps)} GB/s (${refs(ps)})` }, f.tip);
        }
      }
      f.tip.hidden = false;
      clampTip(f.tip, f.s, f.body, f.W, x, y);
      readout.textContent = pts.map(({ c }) => `${c.key} chunks, ${threads}. ${describe(c, t).join(". ")}`).join(". ");
    };
    const hide = (f) => {
      hover = [];
      f.tip.hidden = true;
      for (const p of f.points) p.n.classList.remove("is-near");
      paint();
    };
    // Marks lie closer together than a pointer's reach, so the chart picks the nearest one itself:
    // a pinned decoder's first, then any. Marks too close to tell apart are named together.
    const REACH = 16, TOUCHING = 3;
    const nearest = (f, e) => {
      const box = f.s.getBoundingClientRect(), k = f.W / box.width;
      const px = (e.clientX - box.left) * k, py = (e.clientY - box.top) * k;
      const pick = (pool) => {
        const near = pool.map((p) => [Math.hypot(p.x - px, p.y - py), p])
          .filter(([d]) => d <= REACH).sort((a, b) => a[0] - b[0]).map(([, p]) => p);
        const seen = new Set();
        return near.filter((p) => Math.hypot(p.x - near[0].x, p.y - near[0].y) <= TOUCHING
          && !seen.has(p.c.key) && seen.add(p.c.key));
      };
      const pinned = pick(f.points.filter((p) => pins.has(p.c.key)));
      return pinned.length ? pinned : pick(f.points);
    };
    const aim = (f) => {
      f.s.addEventListener("pointermove", (e) => {
        if (e.pointerType === "touch") return;
        const pts = nearest(f, e);
        f.s.style.cursor = pts.length ? "pointer" : "";
        if (pts.length) show(f, pts);
        else if (hover.length) hide(f);
      });
      f.s.addEventListener("pointerleave", (e) => { if (e.pointerType !== "touch") hide(f); });
      f.s.addEventListener("click", (e) => {
        const pts = nearest(f, e);
        if (!pts.length) return;
        pts[0].n.focus({ preventScroll: true }); // so Escape and leaving the mark work as by keyboard
        toggle(...pts.map((p) => p.c.key));
        show(f, pts);
      });
    };

    const frame = (body, label, ends) => {
      const W = Math.max(260, Math.round(body.clientWidth) || 600), H = 340;
      const s = svg("svg", { viewBox: `0 0 ${W} ${H}`, width: W, height: H, role: "group", "aria-label": label }, body);
      const m = createMeasurer(s);
      const M = { l: Math.ceil(Math.max(...yt.map((v) => m.width(String(v))))) + 14, t: 22, b: 44, r: 12 };
      if (ends) M.r = Math.ceil(Math.max(...list.map((c) => m.width(c.key)))) + 26;
      m.done();
      const y = (v) => M.t + (H - M.t - M.b) * (1 - v / yt.at(-1));
      for (const v of yt) {
        svg("line", { x1: M.l, x2: W - M.r, y1: y(v), y2: y(v), class: "bh-grid" }, s);
        svg("text", { x: M.l - 6, y: y(v) + 4, class: "bh-tick", "text-anchor": "end" }, s).textContent = v;
      }
      svg("text", { x: M.l, y: 12, class: "bh-unit" }, s).textContent = "GB/s decoded, up is faster";
      const tip = el("div", { class: "bh-tip", hidden: "", "aria-hidden": "true" }, body);
      const f = { W, H, s, M, y, tip, body, points: [] };
      aim(f);
      return f;
    };
    const mark = (f, g, c, t, x, v, faded, focusable) => {
      const n = svg("g", {
        class: "bh-ov-point bh-pt", "data-config": c.key, "data-threads": t, "data-value": v.toFixed(3),
        ...(faded ? { "aria-hidden": "true" } : { role: "button", tabindex: focusable ? 0 : -1, "aria-label": `${c.key}, ${t} threads. ${describe(c, t).join(". ")}` }),
      }, g);
      if (!faded) svg("circle", { cx: x, cy: f.y(v), r: 11, class: "bh-hit" }, n);
      svg("circle", { cx: x, cy: f.y(v), r: 4, class: "bh-dot" }, n);
      if (faded) return;
      const pt = { c, t, x, y: f.y(v), n };
      f.points.push(pt);
      n.addEventListener("focus", () => show(f, [pt]));
      n.addEventListener("blur", () => hide(f));
      n.addEventListener("keydown", (e) => {
        if (e.key === "Escape") { pins.clear(); hide(f); }
        if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggle(c.key); show(f, [pt]); }
      });
    };

    // By thread count: a line for each trial, over the same four thread counts always
    {
      const wide = bodies[0].clientWidth >= 520;
      const f = frame(bodies[0], `GB/s by thread count on ${CORPORA[corpus]}, every decoder`, wide);
      const x = (t) => f.M.l + 10 + (f.W - f.M.l - f.M.r - 20) * (t - o.threads[0]) / (o.threads.at(-1) - o.threads[0]);
      svg("line", { x1: x(T), x2: x(T), y1: f.M.t, y2: f.H - f.M.b, class: "bh-grid bh-guide" }, f.s);
      for (const t of o.threads) svg("text", { x: x(t), y: f.H - 27, class: "bh-tick", "text-anchor": "middle" }, f.s).textContent = t;
      svg("text", { x: (f.M.l + f.W - f.M.r) / 2, y: f.H - 8, class: "bh-tick", "text-anchor": "middle" }, f.s).textContent = "Threads";
      const ends = [];
      // drawn oldest first, so the newest lie on top
      for (const c of [...list].reverse()) {
        const g = svg("g", { class: "bh-ov-series", style: `--rc:${DECODER_COLOURS[c.decoder] || "var(--bh-old)"}`, "data-config": c.key }, f.s);
        marks.push([g, c.key]);
        for (const s of c.series) {
          const own = svg("g", { class: inRun(s) ? "" : "is-ghost", "data-run": s.pr }, g);
          if (s.points.length > 1) {
            svg("polyline", {
              points: s.points.map((p) => `${x(p.threads)},${f.y(p.gbps)}`).join(" "),
              class: "bh-line", fill: "none", "stroke-dasharray": c.kib < largest ? "6 4" : null,
            }, own);
          }
          for (const p of s.points) mark(f, own, c, p.threads, x(p.threads), p.gbps, !inRun(s), s === c.series.filter(inRun).filter((q) => q.points.some((r) => r.threads === p.threads)).at(-1));
        }
        const last = c.series.filter(inRun).at(-1)?.points.at(-1);
        if (wide && last && last.threads === o.threads.at(-1)) ends.push({ c, g, y0: f.y(last.gbps), y: f.y(last.gbps) });
      }
      ends.sort((a, b) => a.y0 - b.y0);
      ends.forEach((e, i) => { if (i) e.y = Math.max(e.y, ends[i - 1].y + 13); });
      for (let i = ends.length - 1, floor = f.H - f.M.b; i >= 0; i--) { ends[i].y = Math.min(ends[i].y, floor); floor = ends[i].y - 13; }
      for (const e of ends) {
        const x0 = x(o.threads.at(-1));
        svg("line", { x1: x0 + 6, x2: x0 + 15, y1: e.y0, y2: e.y, class: "bh-leader" }, e.g);
        svg("text", { x: x0 + 18, y: e.y + 4, class: "bh-tick" }, e.g).textContent = e.c.key;
      }
    }

    // By experiment: a column for each run, oldest first. Marks are not joined across runs.
    {
      const f = frame(bodies[1], `GB/s in each experiment at ${tWord} on ${CORPORA[corpus]}`, false);
      const w = (f.W - f.M.l - f.M.r) / runs.length;
      runs.forEach((r, k) => {
        const x0 = f.M.l + k * w;
        if (k) svg("line", { x1: x0, x2: x0, y1: f.M.t, y2: f.H - f.M.b, class: "bh-grid" }, f.s);
        svg("text", { x: x0 + w / 2, y: f.H - 27, class: "bh-tick", "text-anchor": "middle" }, f.s).textContent = "#" + r.pr;
        const [, mm, dd] = r.date.split("-");
        svg("text", { x: x0 + w / 2, y: f.H - 11, class: "bh-tick", "text-anchor": "middle" }, f.s).textContent = `${+dd} ${["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][mm - 1]}`;
        const inside = [...list].reverse().filter((c) => c.series.some((s) => s.run === r.id && s.points.some((p) => p.threads === T)));
        if (!inside.length) svg("text", { x: x0 + w / 2, y: f.H - f.M.b - 8, class: "bh-tick", "text-anchor": "middle" }, f.s).textContent = "none";
        inside.forEach((c, i) => {
          const x = x0 + (w * (i + 1)) / (inside.length + 1);
          const g = svg("g", { class: "bh-ov-series", style: `--rc:${DECODER_COLOURS[c.decoder] || "var(--bh-old)"}`, "data-config": c.key }, f.s);
          marks.push([g, c.key]);
          for (const s of c.series.filter((s) => s.run === r.id)) {
            const own = svg("g", { class: (inRun(s) ? "" : "is-ghost") + (c.kib < largest ? " is-hollow" : ""), "data-run": r.pr }, g);
            for (const p of s.points.filter((p) => p.threads === T)) mark(f, own, c, T, x, p.gbps, !inRun(s), false);
          }
        });
      });
    }

    for (const c of list) {
      const b = el("button", { type: "button", class: "bh-ov-key", "aria-pressed": "false", "data-config": c.key, style: `--rc:${DECODER_COLOURS[c.decoder] || "var(--bh-old)"}` }, legend);
      const k = svg("svg", { width: 26, height: 10, viewBox: "0 0 26 10", "aria-hidden": "true", class: c.kib < largest ? "is-hollow" : "" }, b);
      svg("line", { x1: 0, x2: 26, y1: 5, y2: 5, class: "bh-line", "stroke-dasharray": c.kib < largest ? "6 4" : null }, k);
      svg("circle", { cx: 13, cy: 5, r: 4, class: "bh-dot" }, k);
      el("span", { text: c.key }, b);
      if (!c.series.some(inRun)) b.disabled = true;
      marks.push([b, c.key]);
      b.addEventListener("click", () => toggle(c.key));
      b.addEventListener("pointerenter", (e) => { if (e.pointerType !== "touch") { hover = [c.key]; paint(); } });
      b.addEventListener("pointerleave", () => { hover = []; paint(); });
    }
    paint();

    const note = {
      stream: "Streaming times the call with scratch reused after warm-up. Every experiment timed streaming that way, so they share this chart. #24 ran every decoder in one process, the others a new process for each sample.",
      new: "The first decode in a new process, into fresh output. #24 kept one process running, so it is under Repeat decode and not drawn here.",
      warm: "Fresh output in a process that has already decoded, measured only by #24. First decodes are slower, so they have a chart of their own.",
    }[process];
    el("p", { class: "bh-hero-note", text: note + repeat + " Each line is one trial. The names give the chunk size, and dashes or hollow marks a smaller chunk. The GB/s scale stays the same for a corpus whatever you select." }, box);

    const table = el("details", { class: "bh-table" }, box);
    const rows = list.flatMap((c) => c.series.filter(inRun).map((s) => [c, s]));
    el("summary", { text: `Every result in this chart (${rows.length} trials)` }, table);
    const t = el("table", {}, el("div", { class: "bh-scroll" }, table));
    const row = (cells, tag) => { const tr = el("tr", {}, t); cells.forEach((text) => el(tag, { text }, tr)); };
    row(["Decoder", "Chunk", "Run", ...o.threads.map((n) => n + "T GB/s"), "Compared with", "Verdict"], "th");
    for (const [c, s] of rows) {
      const verdicts = [...new Set(s.points.filter((p) => p.verdict).map((p) => (p.decision ? (DECISIONS[p.decision] || p.decision) + " " : "") + plain(p.verdict)))];
      row([c.decoder, chunkText(c.kib), "#" + s.pr, ...o.threads.map((n) => {
        const p = s.points.find((p) => p.threads === n);
        return p ? gb(p.gbps) + (p.variable ? " (variable)" : "") : "—";
      }), s.against?.replace(" (control)", "") || "control", verdicts.join(", ") || "—"], "td");
    }

    el("h3", { class: "bh-ov-title", text: "The experiments" }, box);
    const cards = el("div", { class: "bh-ov-runs" }, box);
    for (const r of [...runs].reverse()) {
      const card = el("div", { class: "bh-ov-run" }, cards);
      el("strong", { text: runTitle(r) }, card);
      const d = r.decisions;
      const what = el("span", {}, card), verdicts = d ? Object.values(d) : [];
      if (!d) what.append("Streaming and fresh output both PASS");
      else if (new Set(verdicts).size === 1) what.append(`All ${verdicts.length} decisions ${verdicts[0]}`);
      else Object.entries(d).forEach(([k, v], i) => {
        what.append((i ? " · " : "") + (DECISIONS[k] || k) + " ");
        el(v === "PASS" ? "span" : "strong", { text: v }, what);
      });
      const b = el("button", { type: "button", class: "bh-reset-focus", text: "Compare its arms", "aria-label": "Compare the arms of " + runTitle(r) }, card);
      b.addEventListener("click", () => openRun(r.id));
      el("a", { href: r.journal_url, text: "Result" }, card);
    }
    ledger(iq, box);
  }

  function physical(iq, box, seg, pick) {
    const runs = iq.runs.filter((r) => r.valid === true && r.host_class === "physical_i9"
      && r.kind === "qualification" && r.bundle_sha256 && r.tracks?.length).reverse();
    // Restore only physical selectors, and only until the next verified receipt.
    if (state.latest !== iq.latest) {
      const saved = comparisonState.physical;
      Object.assign(state, physicalDefaults, { run: iq.latest, latest: iq.latest });
      if (saved?.latest === iq.latest && runs.some((r) => r.id === saved.run)) {
        for (const key of Object.keys(physicalDefaults)) state[key] = saved[key] ?? state[key];
      }
    }
    const title = runTitle;
    if (runs.length) {
      pick(runs, title, "run", false, (r) => r.id, undefined, { label: "Run" });
      const run = runs.find((r) => r.id === state.run);
      const choose = (label, key, options) => {
        if (!options.some(([v]) => v === state[key])) state[key] = options[0][0];
        seg(label, options, state[key], (v) => (state[key] = v));
        return state[key];
      };
      const timing = choose("Timing", "track", [
        ["stream", "Streaming"], ["fresh_call", "Fresh call"], ["fresh_drop", "Fresh + drop"],
      ]);
      const track = run.tracks.find((t) => t.id === timing);
      const corpora = Object.keys(track.workloads).sort((a, b) =>
        (b === "wd-256") - (a === "wd-256") || (b === "wd-64") - (a === "wd-64") || a.localeCompare(b));
      const corpus = choose("Corpus", "corpus", corpora.map((c) => [c, c]));
      const workload = track.workloads[corpus];
      const choices = workload.backings.map((b) => [
        b, b.replace(/^(stream|guard) · vs /, "").replace(" · calloc_4k", ""),
      ]);
      const pairing = choices.length === 1 ? choices[0][0]
        : choose([33, 34].includes(run.pr) ? "Comparison" : "Backing", "pairing", choices);
      const series = workload.series.filter((s) => s.backing === pairing);
      const threads = [...new Set(series.flatMap((s) => s.points.map((p) => p.requested_threads)))].sort((a, b) => a - b);
      const t = choose("Threads", "threadsShown", [["all", "All"], ...threads.map((n) => [n, String(n)])]);
      const arm = choose("Arm", "arm", [["all", "All"], ...series.map((s) => [s.arm, s.label])]);
      const selection = { latest: iq.latest };
      for (const key of Object.keys(physicalDefaults)) selection[key] = state[key];
      comparisonState.physical = selection;
      saveState();
      const shown = series.filter((s) => arm === "all" || s.arm === arm).reverse();
      const counts = t === "all" ? threads : [t];
      const comparisons = workload.comparisons[pairing];
      const lead = el("p", { class: "bh-hero-focus" }, box);
      const boundary = {stream: "Streaming call", fresh_call: "Fresh call", fresh_drop: "Fresh call + release"}[timing];
      el("strong", { text: title(run) + " · " + boundary + " · " + corpus }, lead);
      const top = run.pr === 34 && counts.includes(10) ? 10 : counts.at(-1);
      const rates = shown.slice().reverse().flatMap((s) => {
        const p = s.points.find((p) => p.requested_threads === top);
        return p ? [{ label: s.label, ...p }] : [];
      });
      lead.append(" · " + pairing + ". At " + top + "T, ");
      if (run.pr === 34) {
        el("strong", { text: rates.map((p) => p.gbps.toFixed(2)).join(" vs ") + " GB/s" }, lead);
        lead.append(" (" + rates.map((p) => p.label).join(" vs ") + ").");
        if (rates.some((p) => p.variable)) lead.append(" Flagged as variable.");
      } else {
        lead.append(rates.map((p) => p.label + " " + p.gbps.toFixed(3)).join(" / ") + " GB/s.");
      }
      const verdict = el("p", { class: "bh-hero-commit" }, box);
      el("strong", { text: run.verdict + " · " }, verdict);
      if (run.pr === 34) {
        const d = run.decisions;
        const fresh = run.tracks.find((t) => t.id === "fresh_call").workloads["heldout-docs"];
        const guard = fresh.comparisons[fresh.backings[0]];
        const loss = (n) => ((guard[n].ratio[0] - 1) * 100).toFixed(1) + "%";
        verdict.append(`Streaming chunks 10T ${d["chunk10 stream"]} · 20T ${d["chunk20 stream"]} · guard ${d["guard stream"]}. `);
        el("strong", { text: "Fresh output guard " + d["guard oneshot"] + "." }, verdict);
        verdict.append(` On heldout-docs the fresh call took ${loss(10)} longer at 10T and ${loss(20)} longer at 20T. The streaming design informed 0.1.0. This run timed the research build.`);
      } else {
        verdict.append(run.pr === 33
          ? Object.entries(run.decisions).map(([key, v]) => key.split(" ")[0] + " " + v).join(" · ") + ". No W6 adoption."
          : run.pr === 30 ? "PASS on all five timings. Invalid code acceptance and slow multi-member decoding limit adoption."
          : "Single layout, shared process. 8/48 variable cells. Source at 4T has understated throughput.");
      }
      const point = (name, n) => {
        const s = shown.find((s) => s.label === name);
        const p = s.points.find((p) => p.requested_threads === n);
        if (!p) return null;
        const text = p.gbps.toFixed(3) + " GB/s · " + p.mean_ms.toFixed(3) + " ms mean · " +
          p.n + " samples" + (p.variable ? " · variable" : "") + (p.clock_caveat ? " · clock dip" : "");
        // The receipt's confidence interval is on the time ratio, never on GB/s.
        const c = comparisons[n];
        const decision = c.decision ? " · " + c.decision + " " + c.verdict : "";
        return { y: [p.gbps, p.gbps, p.gbps], text: text + decision };
      };
      releaseOverlayChart(box, {
        releases: shown.map((s) => s.label), point, unit: "GB/s",
        // the overview's axes: every thread count, and the corpus's one GB/s scale
        threads: t === "all" ? iq.overview.threads : counts, top: corpusTop(iq, corpus),
        // (and its colours: a decoder keeps its own in every view)
        colours: shown.map((s) => DECODER_COLOURS[s.label.replace(/ \(.*\)$/, "").replace("W5 1T", "W5")]),
        xLabel: pairing.includes("1T") ? "Candidate threads · W5 fixed at 1T" : "Requested threads",
        ariaLabel: title(run) + " " + boundary + " GB/s by requested threads on " + corpus,
      });
      const info = el("p", { class: "bh-hero-note" }, box);
      info.append(run.layout_scope + " · " + track.timing + ". " + run.id + " · " + run.head.slice(0, 8) + " · ");
      for (const [label, href] of [["Registration", run.registration_url], ["Result", run.journal_url], ["Bundle", run.bundle_url]]) {
        el("a", { text: label, href }, info);
        info.append(" ");
      }
      const details = el("details", { class: "bh-table" }, box);
      el("summary", { text: "Measurements and paired time ratios" }, details);
      const table = el("table", {}, el("div", { class: "bh-scroll" }, details));
      const row = (items, tag) => {
        const tr = el("tr", {}, table);
        items.forEach((text) => el(tag, { text }, tr));
      };
      row(["Candidate threads", "Arm", "GB/s", "Mean ms", "p95 ms", "Samples", "Candidate / control time (95%)"], "th");
      for (const n of counts) for (const s of shown) {
        const p = s.points.find((p) => p.requested_threads === n);
        if (!p) continue;
        const c = comparisons[n];
        const ratio = c.ratio || c.m3a_vs_m0;
        row([n, p.spec || s.label, p.gbps.toFixed(4), p.mean_ms.toFixed(4), p.p95_ms.toFixed(4), p.n,
          s.role === "candidate" ? ratio[0].toFixed(4) + " [" + ratio.slice(1).map((v) => v.toFixed(4)).join(", ") + "]" : "—"], "td");
      }
    } else {
      el("p", {text: "No verified physical receipt available."}, box);
    }
    ledger(iq, box);
  }
  function renderHistory(root, data) {
    root.textContent = "";
    root.classList.add("bh-root");
    trajectory(data, root);
    if (state.tView !== "ci") return;
    el("h2", {text: "Master records by runner"}, root);
    if (!data.commits.length) {
      el("p", { text: "No master commit is recorded yet: the first record appears once the Benchmark workflow has run on a push to master." }, root);
      return;
    }
    const controls = el("div", { class: "bh-controls" }, root);
    const pick = (label, options, value, set) => {
      const lab = el("label", {}, controls);
      lab.append(`${label} `);
      const sel = el("select", {}, lab);
      for (const [v, t] of options) el("option", { value: v, text: t, ...(v === value ? { selected: "" } : {}) }, sel);
      sel.addEventListener("change", () => {
        set(sel.value);
        renderHistory(root, data);
      });
    };
    pick("Figure", METRICS.map((m) => [m[0], `${m[1]} (${m[2]})`]), state.metric, (v) => (state.metric = v));
    const threads = [...new Set(data.series.map((s) => String(s.threads)))];
    pick("Threads", [["all", "all"], ...threads.map((t) => [t, t])], state.threads, (v) => (state.threads = v));
    const meta = data.classes_meta || [];
    const recs = {};
    for (const s of data.series) for (const l of s.lines) for (const p of l.points) {
      const cpu = (meta[l.class] || {}).cpu;
      if (cpu) (recs[cpu] = recs[cpu] || new Set()).add(p.c);
    }
    const cpus = Object.keys(recs).sort((a, b) => recs[b].size - recs[a].size);
    if (!cpus.includes(state.cpu)) state.cpu = data.default_cpu && cpus.includes(data.default_cpu) ? data.default_cpu : cpus[0] || "all";
    pick("Runner", [...cpus.map((c) => [c, `${c} (${recs[c].size} records)`])], state.cpu, (v) => (state.cpu = v));
    const shown = (cls) => (meta[cls] || {}).cpu === state.cpu;
    colourOf = new Map(data.classes.map((_, i) => i).filter(shown).map((cls, k) => [cls, k]));
    const legend = el("ul", { class: "bh-legend" }, root);
    data.classes.forEach((c, i) => {
      if (!shown(i)) return;
      const li = el("li", {}, legend);
      el("span", { class: "bh-swatch", style: `background:${slot(i)}` }, li);
      li.append(c);
    });
    const metric = METRICS.find((m) => m[0] === state.metric) || METRICS[0];
    const grid = el("div", { class: "bh-grid-charts" }, root);
    for (const s of data.series) {
      if (state.threads !== "all" && String(s.threads) !== state.threads) continue;
      chart(data, { ...s, lines: s.lines.filter((l) => shown(l.class)) }, metric, grid);
    }
    table(data, metric, root, shown);
    links(data, root);
    el("p", { class: "bh-generated", text: `${data.commits.length} commits recorded; data generated ${data.generated}.` }, root);
  }


  // =========================================================================
  // 2. ALTERNATIVES PAGE (#alternatives-hero)
  // =========================================================================
  const cmpFocus = { pinned: null, hover: null };
  function renderAlternatives(d, host) {
    host.textContent = "";
    host.classList.add("bh-root");
    const box = el("section", { class: "bh-hero" }, host);
    if (!d) { el("p", { text: "No master commit is recorded yet." }, box); return; }

    const othersAll = d.arms.filter((a) => a !== d.reference);
    const single = (a) => d.parallel?.[a] === false;
    const threadsAll = [...new Set(Object.values(d.figures).flatMap((f) => Object.keys(f)))].sort((a, b) => a - b);
    if (!threadsAll.includes(String(comparisonState.cmpThreads))) comparisonState.cmpThreads = threadsAll.includes("1") ? "1" : threadsAll[threadsAll.length - 1];
    if (!CMP_METRICS.some((m) => m[0] === comparisonState.cmpMetric)) comparisonState.cmpMetric = "wall";
    const metric = CMP_METRICS.find((m) => m[0] === comparisonState.cmpMetric);
    const T = String(comparisonState.cmpThreads);
    const many = T !== "1";

    const change = (fn, focusId) => {
      fn();
      saveState();
      renderAlternatives(d, host);
      if (focusId) host.querySelector(`[data-hero-id="${focusId}"]`)?.focus({ preventScroll: true });
    };

    const head = el("div", { class: "bh-hero-head" }, box);
    const topRow = el("div", { class: "bh-hero-top" }, head);
    el("h2", { class: "bh-hero-title", id: "every-alternative", text: "upigz and its alternatives, latest CI run" }, topRow);
    el("span", { class: "bh-badge bh-badge-safe", text: "Safe default build" }, topRow);
    const submenu = el("div", { class: "bh-submenu" }, head);
    makeRadiogroup(submenu, "Corpus", Object.keys(d.corpora || {}).map((c) => [c, c === "wikidata" ? "wikidata · 1 member, 256 MiB" : c]), "wikidata", () => {}, { prefix: "cmp-corpus" });
    makeRadiogroup(submenu, "Figure", CMP_METRICS.map(([k, l]) => [k, l]), comparisonState.cmpMetric, (v, id) => change(() => { comparisonState.cmpMetric = v; cmpFocus.pinned = null; }, id), { prefix: "cmp-metric" });
    makeRadiogroup(submenu, "Threads", threadsAll.map((t) => [t, `${t} thread${t === "1" ? "" : "s"}`]), T, (v, id) => change(() => { comparisonState.cmpThreads = v; cmpFocus.pinned = null; }, id), { prefix: "cmp-threads" });

    const tag = d.pr ? `#${d.pr}` : d.head.slice(0, 7);
    const sub = el("p", { class: "bh-hero-focus" }, box);
    sub.append("Master's latest record: ");
    el("a", { href: d.pr ? `${d.repo}/pull/${d.pr}` : `${d.repo}/commit/${d.head}`, text: `${tag} (${d.head.slice(0, 7)})` }, sub);
    sub.append(`, ${d.date.slice(0, 10)} · ${d.rounds} shuffled rounds on ${d.cpu} (${d.cores} cores)`);
    if (d.run) { sub.append(" · "); el("a", { href: d.run, text: "Actions run" }, sub); }

    const order = Object.keys(d.figures).sort((a, b) => (a === "wikidata" ? -1 : b === "wikidata" ? 1 : a.localeCompare(b)));
    const rows = order.filter((c) => d.figures[c][T]);
    const activeOthers = othersAll.filter((a) => rows.some((c) => d.figures[c][T].arms[a]?.[metric[2]]));
    const pts = [];
    for (const c of rows) for (const a of activeOthers) {
      const r = d.figures[c][T].arms[a]?.[metric[2]];
      if (r) pts.push({ c, a, r });
    }

    const body = el("div", { class: "bh-hero-chart" }, box);
    const legendBar = el("div", { class: "bh-legend-bar" }, box);
    const legend = el("div", { class: "bh-hero-legend", style: "flex:1 1 auto" }, legendBar);
    const resetBtn = el("button", { type: "button", class: "bh-reset-focus", text: "Reset focus", hidden: "" }, legendBar);
    const defaultRO = "Point at, tap or Tab to a decoder or row for exact paired ratios; click a decoder to pin focus.";
    const readout = el("p", { class: "bh-scaling-readout", "aria-live": "polite", text: defaultRO }, box);
    const tip = el("div", { class: "bh-tip", hidden: "", "aria-hidden": "true" }, body);

    if (!pts.length) {
      el("p", { text: "No figures for this selection." }, body);
      resetBtn.remove();
      return;
    }

    const lo = Math.min(1, ...pts.map((p) => p.r[1])), hi = Math.max(1, ...pts.map((p) => p.r[2]));
    const L0 = Math.log(lo) - 0.14, L1 = Math.log(hi) + 0.14;
    const W = Math.max(280, Math.round(body.clientWidth) || 700);
    const narrow = W < 560;
    const step = activeOthers.length === 1 ? 0 : (narrow ? 19 : 22);
    const rowH = Math.max(narrow ? 56 : 64, activeOthers.length * step + 28);
    const M = { l: narrow ? 86 : 188, r: 22, t: 28, b: 38 };
    const H = M.t + M.b + rows.length * rowH;
    const x = (v) => M.l + ((Math.log(v) - L0) * (W - M.l - M.r)) / (L1 - L0);
    const s = svg("svg", {
      viewBox: `0 0 ${W} ${H}`, width: W, height: H, role: "group",
      "aria-label": `Each alternative's ${metric[1]} over upigz's at ${T} thread${many ? "s" : ""}`,
    }, body);
    const meas = createMeasurer(s);
    const colour = (a) => CMP_COLORS[a] || "var(--bh-s6)";

    // Log ticks (collision-free)
    const cand = narrow ? [0.05, 0.1, 0.25, 0.5, 1, 2, 5, 10] : [0.05, 0.1, 0.2, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 3, 5, 10];
    const kept = [1];
    for (const t of cand.filter((v) => v !== 1 && Math.log(v) >= L0 && Math.log(v) <= L1)) {
      if (kept.every((k) => Math.abs(x(t) - x(k)) >= (narrow ? 34 : 38))) kept.push(t);
    }
    for (const t of kept) {
      svg("line", { x1: x(t), x2: x(t), y1: M.t, y2: H - M.b, class: t === 1 ? "bh-cmp-one" : "bh-grid" }, s);
      svg("text", { x: x(t), y: H - M.b + 16, "text-anchor": "middle", class: "bh-tick" }, s).textContent = `${t}×`;
    }
    svg("text", { x: x(1), y: M.t - 10, "text-anchor": "middle", class: "bh-tick bh-cmp-ref" }, s).textContent = "upigz (1.0×)";
    const lDir = `← alt ${comparisonState.cmpMetric === "rss" ? "leaner" : "faster"}`;
    const rDir = `upigz ${comparisonState.cmpMetric === "rss" ? "leaner" : "faster"} →`;
    if (Math.log(lo) < -0.02) svg("text", { x: Math.max(4, M.l), y: H - 5, class: "bh-tick" }, s).textContent = lDir;
    svg("text", { x: W - 4, y: H - 5, "text-anchor": "end", class: "bh-tick" }, s).textContent = rDir;

    const groups = new Map(activeOthers.map((a) => [a, svg("g", { class: "bh-cmp-arm", "data-arm": a }, s)]));
    const tc = Object.entries(d.toolchain || {});
    const verOf = (a) => {
      const hit = tc.find(([k]) => k === a) || tc.find(([k]) => k.startsWith(`${a} `));
      return hit ? `${a} ${String(hit[1])}` : a;
    };

    const showArm = (c, a, px, py) => {
      const f = d.figures[c][T], o = f.arms[a], me = f.arms[d.reference];
      if (!o || !me) return;
      const rr = o[metric[2]];
      const detail = `${o.mb_s.toFixed(o.mb_s < 100 ? 1 : 0)} MB/s · wall ${o.wall.toFixed(3)} s · CPU ${o.cpu.toFixed(3)} s · ${o.rss_mb.toFixed(1)} MB vs upigz (${me.mb_s.toFixed(0)} MB/s, ${me.rss_mb.toFixed(1)} MB) · ${rr[0].toFixed(3)}× [${rr[1].toFixed(3)}, ${rr[2].toFixed(3)}]`;
      readout.textContent = "";
      el("strong", { text: `${verOf(a)} on ${c} (${T}t): ` }, readout);
      readout.append(detail);
      tip.textContent = "";
      el("div", { class: "bh-tip-title", text: `${verOf(a)} · ${c} · ${T}t` }, tip);
      const tr = el("div", { class: "bh-tip-row is-on" }, tip);
      el("span", { class: `bh-swatch${single(a) ? " is-hollow" : ""}`, style: `${single(a) ? "border-color" : "background"}:${colour(a)}` }, tr);
      el("span", { text: detail }, tr);
      tip.hidden = false;
      clampTip(tip, s, body, W, px, py);
    };

    const paint = () => {
      const active = cmpFocus.pinned && activeOthers.includes(cmpFocus.pinned) ? cmpFocus.pinned : cmpFocus.hover;
      for (const [a, g] of groups) {
        g.classList.toggle("is-dim", !!active && a !== active);
        g.classList.toggle("is-on", a === active);
      }
      for (const b of legend.querySelectorAll(".bh-hero-item")) {
        b.classList.toggle("is-focus", b.dataset.key === active);
        b.setAttribute("aria-pressed", String(b.dataset.key === cmpFocus.pinned));
      }
      resetBtn.hidden = !(cmpFocus.pinned && activeOthers.includes(cmpFocus.pinned));
    };
    const clearFocus = () => {
      cmpFocus.pinned = null;
      cmpFocus.hover = null;
      tip.hidden = true;
      readout.textContent = defaultRO;
      paint();
    };
    resetBtn.addEventListener("click", clearFocus);

    rows.forEach((c, i) => {
      const y0 = M.t + i * rowH, yc = y0 + rowH / 2;
      if (i % 2) svg("rect", { x: 0, y: y0, width: W, height: rowH, class: "bh-cmp-band" }, s);
      const f = d.figures[c][T], me = f.arms[d.reference];
      svg("text", { x: 4, y: yc - 3, class: "bh-cmp-corpus" }, s).textContent = c;
      svg("text", { x: 4, y: yc + 11, class: "bh-tick" }, s).textContent =
        narrow ? `${me.mb_s.toFixed(0)} MB/s` : `upigz ${me.mb_s.toFixed(0)} MB/s · ${me.rss_mb.toFixed(0)} MB`;

      activeOthers.forEach((a, j) => {
        const r = f.arms[a]?.[metric[2]];
        if (!r) return;
        const yy = yc + (j - (activeOthers.length - 1) / 2) * step;
        const g = groups.get(a);
        const pt = svg("g", {
          class: "bh-pt bh-cmp-point",
          tabindex: 0,
          role: "button",
          "data-arm": a,
          "data-corpus": c,
          "data-threads": T,
          "data-metric": comparisonState.cmpMetric,
          "data-ratio": r[0].toFixed(4),
          "aria-label": `${a} on ${c} at ${T}t: ${r[0].toFixed(3)}× upigz`,
        }, g);
        svg("line", { x1: x(r[1]), x2: x(r[2]), y1: yy, y2: yy, stroke: colour(a), class: "bh-cmp-ci", "stroke-dasharray": single(a) ? "3 3" : null }, pt);
        svg("circle", single(a)
          ? { cx: x(r[0]), cy: yy, r: 4.5, stroke: colour(a), class: "bh-cmp-hollow" }
          : { cx: x(r[0]), cy: yy, r: 5, fill: colour(a), class: "bh-marker" }, pt);
        const vText = `${r[0].toFixed(2)}×`;
        const vw = meas.width(vText, "bh-tick bh-cmp-val");
        const sideRight = r[0] >= 1 ? (x(r[2]) + 8 + vw <= W - 4) : (x(r[1]) - 8 - vw < M.l);
        const lx = sideRight ? Math.min(W - 4, Math.max(x(r[0]) + 9, x(r[2]) + 6)) : Math.max(M.l + 2, Math.min(x(r[0]) - 9, x(r[1]) - 6));
        svg("text", { x: lx, y: yy + 4, "text-anchor": sideRight ? "start" : "end", class: "bh-tick bh-cmp-val" }, pt).textContent = vText;
        svg("circle", { cx: x(r[0]), cy: yy, r: 10, class: "bh-hit" }, pt);
        const onEnter = () => { cmpFocus.hover = a; paint(); showArm(c, a, x(r[0]), yy); };
        pt.addEventListener("pointerenter", onEnter);
        pt.addEventListener("focus", onEnter);
        pt.addEventListener("pointerleave", (ev) => { if (ev.pointerType !== "touch") { if (cmpFocus.hover === a) cmpFocus.hover = null; tip.hidden = true; paint(); } });
        pt.addEventListener("blur", () => { if (cmpFocus.hover === a) cmpFocus.hover = null; tip.hidden = true; paint(); });
        pt.addEventListener("click", (ev) => {
          ev.stopPropagation();
          cmpFocus.pinned = cmpFocus.pinned === a ? null : a;
          cmpFocus.hover = cmpFocus.pinned;
          paint();
          showArm(c, a, x(r[0]), yy);
        });
        pt.addEventListener("keydown", (ev) => {
          if (ev.key === "Escape") { ev.preventDefault(); clearFocus(); }
          else if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            cmpFocus.pinned = cmpFocus.pinned === a ? null : a;
            cmpFocus.hover = cmpFocus.pinned;
            paint();
            showArm(c, a, x(r[0]), yy);
          }
        });
      });
    });
    s.addEventListener("click", (ev) => { if (!ev.target.closest(".bh-pt")) clearFocus(); });

    const lgroups = [
      [`Parallel (${T} thread${many ? "s" : ""})`, activeOthers.filter((a) => !single(a))],
      ["Single-threaded (1 thread)", activeOthers.filter(single)],
    ].filter(([, as]) => as.length);
    for (const [title, as] of lgroups) {
      const lg = el("div", { class: "bh-hero-lgroup", role: "group", "aria-label": title }, legend);
      el("div", { class: "bh-hero-ghead", text: title }, lg);
      for (const a of as) {
        const b = el("button", { type: "button", class: "bh-hero-item", "aria-pressed": "false", "data-key": a }, lg);
        el("span", { class: `bh-swatch${single(a) ? " is-hollow" : ""}`, style: `${single(a) ? "border-color" : "background"}:${colour(a)}` }, b);
        el("span", { text: verOf(a) }, b);
        const wk = d.figures.wikidata?.[T]?.arms[a]?.[metric[2]];
        el("span", { class: "bh-num", text: wk ? `${wk[0].toFixed(2)}×` : "" }, b);
        b.addEventListener("click", () => { cmpFocus.pinned = cmpFocus.pinned === a ? null : a; cmpFocus.hover = cmpFocus.pinned; paint(); });
        b.addEventListener("pointerenter", () => { cmpFocus.hover = a; paint(); });
        b.addEventListener("focus", () => { cmpFocus.hover = a; paint(); });
        b.addEventListener("pointerleave", () => { if (cmpFocus.hover === a) cmpFocus.hover = null; paint(); });
        b.addEventListener("blur", () => { if (cmpFocus.hover === a) cmpFocus.hover = null; paint(); });
      }
    }

    if (many && othersAll.some(single)) {
      const call = el("div", { class: "bh-callout" }, box);
      el("strong", { text: "Single-threaded decoders run at 1 thread only in CI. " }, call);
      call.append(`At ${T} threads, only upigz and rapidgzip are measured. `);
      const acts = el("div", { class: "bh-callout-actions" }, call);
      const btn = el("button", { type: "button", class: "bh-callout-btn", text: "Compare single-threaded decoders at 1 thread" }, acts);
      btn.addEventListener("click", () => change(() => { comparisonState.cmpThreads = "1"; cmpFocus.pinned = null; }, "cmp-threads-0"));
    }

    const metaCall = el("div", { class: "bh-callout bh-screen-callout" }, box);
    el("strong", { text: "Runner snapshot, not a ranking · " }, metaCall);
    const modeDesc = (d.output_mode_by_threads || {})[T] || "";
    metaCall.append(`upigz runs its safe default build on single-member wd-256 (${modeDesc}). pigz decodes on 1 thread with I/O and CRC helper threads. rapidgzip 0.16.2 --verify checks CRC of decoded output but exits 0 on truncated input (see the truncation journal).`);

    meas.done();
    paint();
  }

  // =========================================================================
  // 3. RESEARCH HOST EXPLORER (#research-hero on journal/prototype.md)
  // =========================================================================
  const resFocus = { pinned: null, hover: null };
  function renderResearch(d, host) {
    host.textContent = "";
    host.classList.add("bh-root");
    const box = el("section", { class: "bh-hero" }, host);
    if (!d) { el("p", { text: "Research-host results could not be loaded." }, box); return; }

    const change = (fn, focusId) => {
      fn();
      saveState();
      renderResearch(d, host);
      if (focusId) host.querySelector(`[data-hero-id="${focusId}"]`)?.focus({ preventScroll: true });
    };

    const head = el("div", { class: "bh-hero-head" }, box);
    const topRow = el("div", { class: "bh-hero-top" }, head);
    el("h2", { class: "bh-hero-title", id: "research-explorer", text: "Research-host explorer (indicative 4-vCPU cloud VM)" }, topRow);
    makeRadiogroup(topRow, "Study", [
      ["parallel", "Parallel end-to-end"],
      ["single", "Single-thread kernel"],
    ], comparisonState.resStudy, (v, id) => change(() => { comparisonState.resStudy = v; resFocus.pinned = null; }, id), { bare: true, prefix: "res-study" });
    const submenu = el("div", { class: "bh-submenu" }, head);

    const isParallel = comparisonState.resStudy === "parallel";
    if (isParallel) {
      const raceOpts = [
        ["safe", "Wikidata 1.34 GB · safe vs unchecked"],
        ["sweep", "Wikidata 1.34 GB · thread sweep (unchecked)"],
      ];
      if (d.zbmath) raceOpts.push(["zbmath", "zbMATH 10.77 GB · safe vs unchecked"]);
      if (!raceOpts.some(([v]) => v === comparisonState.resRace)) comparisonState.resRace = "safe";
      makeRadiogroup(submenu, "Race", raceOpts, comparisonState.resRace, (v, id) => change(() => { comparisonState.resRace = v; resFocus.pinned = null; }, id), { prefix: "res-race" });
      makeRadiogroup(submenu, "Metric", [
        ["ratio", "Time ratio vs rapidgzip -P4"],
        ["gbps", "Throughput (GB/s)"],
      ], comparisonState.resMetric, (v, id) => change(() => { comparisonState.resMetric = v; }, id), { prefix: "res-metric" });

      const dataset = comparisonState.resRace === "safe" ? d.parallel_safe : comparisonState.resRace === "zbmath" ? d.zbmath : d.parallel;
      const orderMap = {
        safe: ["upigz-P4-safe", "upigz-P4-unchecked", "rapidgzip-P4"],
        sweep: ["upigz-P4-1M", "upigz-P4-2M", "upigz-P3-2M", "rapidgzip-P4-verify", "rapidgzip-P4", "igzip-1t", "upigz-P2-2M"],
        zbmath: ["upigz-P4", "upigz-unchecked-P4", "igzip-1t", "rapidgzip-P1", "rapidgzip-P4"],
      };
      const armColor = (a) => {
        if (a.includes("safe") || (comparisonState.resRace === "zbmath" && a === "upigz-P4")) return "var(--bh-safe)";
        if (a.startsWith("upigz")) return "var(--bh-unchecked)";
        if (a.startsWith("rapidgzip")) return "var(--bh-s1)";
        return "var(--bh-s4)";
      };
      const armLabel = (a) => {
        if (comparisonState.resRace === "zbmath" && a === "upigz-P4") return "upigz -P4 (safe)";
        if (comparisonState.resRace === "zbmath" && a === "upigz-unchecked-P4") return "upigz -P4 (unchecked)";
        if (a === "upigz-P4-safe") return "upigz -P4 (safe)";
        if (a === "upigz-P4-unchecked") return "upigz -P4 (unchecked)";
        if (comparisonState.resRace === "sweep" && a.startsWith("upigz")) return `${a} (unchecked)`;
        return a;
      };
      const arms = (orderMap[comparisonState.resRace] || Object.keys(dataset.arms)).filter((a) => dataset.arms[a]);
      const isRatio = comparisonState.resMetric === "ratio";

      const lead = el("p", { class: "bh-hero-focus" }, box);
      el("span", { class: "bh-badge bh-badge-cloud", text: "Cloud VM · no PMU" }, lead);
      lead.append(" ");
      const best = arms[0], bv = dataset.arms[best];
      el("strong", { text: `${armLabel(best)}: ${bv.gbps.toFixed(2)} GB/s, ${bv.ratio.toFixed(3)}× rapidgzip -P4` }, lead);
      lead.append(` [${bv.lo.toFixed(3)}, ${bv.hi.toFixed(3)}] · ${dataset.source} · ${bv.rounds} paired rounds.`);

      const body = el("div", { class: "bh-hero-chart" }, box);
      const legendBar = el("div", { class: "bh-legend-bar" }, box);
      const legend = el("div", { class: "bh-scaling-legend" }, legendBar);
      const resetBtn = el("button", { type: "button", class: "bh-reset-focus", text: "Reset focus", hidden: "" }, legendBar);
      const defaultRO = "Point at, tap or Tab to an arm for full figures; click to pin focus.";
      const readout = el("p", { class: "bh-scaling-readout", "aria-live": "polite", text: defaultRO }, box);

      const W = Math.max(280, Math.round(body.clientWidth) || 700);
      const narrow = W < 560;
      const rowH = narrow ? 30 : 34;
      const M = { l: narrow ? 128 : 178, r: narrow ? 62 : 108, t: 24, b: 32 };
      const H = M.t + M.b + arms.length * rowH;
      const plotW = W - M.l - M.r;
      const s = svg("svg", {
        viewBox: `0 0 ${W} ${H}`, width: W, height: H, role: "group",
        "aria-label": `${comparisonState.resRace} parallel race (${isRatio ? "time ratio vs rapidgzip -P4" : "GB/s"})`,
      }, body);
      const meas = createMeasurer(s);
      const xVals = isRatio ? arms.flatMap((a) => [dataset.arms[a].lo, dataset.arms[a].hi, 1]) : arms.map((a) => dataset.arms[a].gbps);
      const ts = isRatio
        ? coverTicks(ticks(Math.min(...xVals) * 0.96, Math.max(...xVals) * 1.04, narrow ? 4 : 5), Math.min(...xVals), Math.max(...xVals))
        : coverTicks(ticks(0, Math.max(...xVals) * 1.05, narrow ? 4 : 5), 0, Math.max(...xVals));
      const xOf = (v) => M.l + ((v - ts[0]) / (ts[ts.length - 1] - ts[0] || 1)) * plotW;

      for (const v of ts) {
        svg("line", { x1: xOf(v), x2: xOf(v), y1: M.t, y2: H - M.b, class: isRatio && Math.abs(v - 1) < 1e-6 ? "bh-cmp-one" : "bh-grid" }, s);
        svg("text", { x: xOf(v), y: H - M.b + 15, class: "bh-tick", "text-anchor": "middle" }, s).textContent = isRatio ? `${v.toFixed(2)}×` : v.toFixed(1);
      }
      const unitStr = isRatio
        ? (narrow ? "ratio vs rapidgzip -P4" : "time ratio vs rapidgzip -P4 (lower is faster)")
        : (narrow ? "GB/s (higher is better)" : "throughput GB/s (higher is better)");
      const unitW = meas.width(unitStr, "bh-unit");
      const unitX = M.l + unitW <= W - 4 ? M.l : Math.max(4, W - unitW - 4);
      svg("text", { x: unitX, y: 12, class: "bh-unit" }, s).textContent = unitStr;

      const groups = [];
      const buttons = [];
      const paint = () => {
        const active = resFocus.pinned && arms.includes(resFocus.pinned) ? resFocus.pinned : resFocus.hover;
        groups.forEach((g, i) => {
          g.classList.toggle("is-dim", !!active && arms[i] !== active);
          g.classList.toggle("is-on", arms[i] === active);
        });
        buttons.forEach((b, i) => {
          b.classList.toggle("is-focus", arms[i] === active);
          b.setAttribute("aria-pressed", String(arms[i] === resFocus.pinned));
        });
        resetBtn.hidden = !(resFocus.pinned && arms.includes(resFocus.pinned));
      };
      const show = (a) => {
        const v = dataset.arms[a];
        readout.textContent = "";
        el("strong", { text: `${armLabel(a)}: ` }, readout);
        const parts = [`${v.gbps.toFixed(3)} GB/s`, `ratio vs rapidgzip -P4 ${v.ratio.toFixed(3)} [${v.lo.toFixed(3)}, ${v.hi.toFixed(3)}]`];
        if (v.ratio_vs_igzip) parts.push(`vs igzip-1t ${v.ratio_vs_igzip[0].toFixed(3)} [${v.ratio_vs_igzip[1].toFixed(3)}, ${v.ratio_vs_igzip[2].toFixed(3)}]`);
        if (v.cpu_s !== undefined) parts.push(`${v.cpu_s.toFixed(1)} CPU s`);
        if (v.rss_mib !== undefined) parts.push(`${v.rss_mib.toFixed(1)} MiB peak RSS`);
        parts.push(`${v.rounds} paired rounds`);
        readout.append(parts.join(" · "));
      };
      const clearPin = () => { resFocus.pinned = null; resFocus.hover = null; readout.textContent = defaultRO; paint(); };
      resetBtn.addEventListener("click", clearPin);

      arms.forEach((a, i) => {
        const v = dataset.arms[a];
        const col = armColor(a);
        const cy = M.t + i * rowH + rowH / 2;
        const g = svg("g", { class: "bh-cmp-arm bh-pt", tabindex: 0, role: "button", "data-study": comparisonState.resRace, "data-arm": a, "data-value": (isRatio ? v.ratio : v.gbps).toFixed(3), "aria-label": `${armLabel(a)}: ${v.gbps.toFixed(2)} GB/s, ${v.ratio.toFixed(3)}×` }, s);
        groups.push(g);
        const lbl = narrow ? armLabel(a).replace(" (unchecked)", " (u)").replace(" (safe)", " (s)") : armLabel(a);
        svg("text", { x: M.l - 8, y: cy + 4, class: "bh-tick", "text-anchor": "end" }, g).textContent = lbl;
        if (isRatio) {
          if (v.hi > v.lo) svg("line", { x1: xOf(v.lo), x2: xOf(v.hi), y1: cy, y2: cy, stroke: col, class: "bh-cmp-ci" }, g);
          svg("circle", { cx: xOf(v.ratio), cy, r: 5, fill: col, class: a.includes("unchecked") || (comparisonState.resRace === "sweep" && a.startsWith("upigz")) ? "bh-cmp-hollow" : "bh-marker", stroke: col }, g);
          svg("text", { x: W - 4, y: cy + 4, class: "bh-tick bh-cmp-val", "text-anchor": "end" }, g).textContent = narrow ? `${v.ratio.toFixed(3)}` : `${v.ratio.toFixed(3)} [${v.lo.toFixed(2)},${v.hi.toFixed(2)}]`;
        } else {
          svg("rect", { x: M.l, y: cy - 8, width: plotW, height: 16, rx: 4, class: "bh-cmp-bar-track" }, g);
          svg("rect", { x: M.l, y: cy - 8, width: Math.max(2, xOf(v.gbps) - M.l), height: 16, rx: 4, fill: col }, g);
          svg("text", { x: W - 4, y: cy + 4, class: "bh-tick bh-cmp-val", "text-anchor": "end" }, g).textContent = `${v.gbps.toFixed(2)} GB/s`;
        }
        svg("rect", { x: 0, y: cy - rowH / 2, width: W, height: rowH, class: "bh-hit" }, g);
        const onEnter = () => { resFocus.hover = a; paint(); show(a); };
        g.addEventListener("pointerenter", onEnter);
        g.addEventListener("focus", onEnter);
        g.addEventListener("pointerleave", (ev) => { if (ev.pointerType !== "touch") { if (resFocus.hover === a) resFocus.hover = null; paint(); } });
        g.addEventListener("blur", () => { if (resFocus.hover === a) resFocus.hover = null; paint(); });
        g.addEventListener("click", (ev) => { ev.stopPropagation(); resFocus.pinned = resFocus.pinned === a ? null : a; resFocus.hover = resFocus.pinned; paint(); show(a); });
        g.addEventListener("keydown", (ev) => {
          if (ev.key === "Escape") { ev.preventDefault(); clearPin(); }
          else if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); resFocus.pinned = resFocus.pinned === a ? null : a; resFocus.hover = resFocus.pinned; paint(); show(a); }
        });

        const b = el("button", { type: "button", class: "bh-ws-item", "aria-pressed": "false", "data-key": a, style: `--rc:${col};--rf:${col}` }, legend);
        el("span", { class: `bh-swatch${a.includes("unchecked") || (comparisonState.resRace === "sweep" && a.startsWith("upigz")) ? " is-hollow" : ""}`, style: `${a.includes("unchecked") || (comparisonState.resRace === "sweep" && a.startsWith("upigz")) ? "border-color" : "background"}:${col}` }, b);
        el("span", { text: armLabel(a) }, b);
        buttons.push(b);
        b.addEventListener("click", () => { resFocus.pinned = resFocus.pinned === a ? null : a; resFocus.hover = resFocus.pinned; paint(); show(a); });
        b.addEventListener("pointerenter", onEnter);
        b.addEventListener("focus", onEnter);
        b.addEventListener("pointerleave", () => { if (resFocus.hover === a) resFocus.hover = null; paint(); });
        b.addEventListener("blur", () => { if (resFocus.hover === a) resFocus.hover = null; paint(); });
      });
      s.addEventListener("click", (ev) => { if (!ev.target.closest(".bh-pt")) clearPin(); });
      meas.done();
      paint();

      const call = el("div", { class: "bh-callout bh-screen-callout" }, box);
      el("strong", { text: "Indicative cloud VM · " }, call);
      const modeTxt = (dataset.output_mode || "Streaming zcat to /dev/null with CRC-32 and ISIZE checked").replace(/\.?$/, ".");
      call.append(`${modeTxt} Hollow dots mark the research unchecked build; solid dots mark the safe default build or reference decoder. Never mixed with CI runners or physical i9 qualification.`);
      return;
    }

    // Single-thread in-memory kernel study
    makeRadiogroup(submenu, "Run", [
      ["now", "Current (post-#16, k1)"],
      ["first", "First race (2026-11-22, sota)"],
    ], comparisonState.resSingleRun, (v, id) => change(() => { comparisonState.resSingleRun = v; resFocus.pinned = null; }, id), { prefix: "res-srun" });
    if (comparisonState.resSingleRun === "now") {
      makeRadiogroup(submenu, "Build", [
        ["both", "Both builds"],
        ["safe", "Safe default"],
        ["unchecked", "Unchecked research"],
      ], comparisonState.resBuild, (v, id) => change(() => { comparisonState.resBuild = v; resFocus.pinned = null; }, id), { prefix: "res-build" });
    }
    const corpora = [["wikidata", "Wikidata -6"], ["source", "source -6"], ["binary", "binary -6"]];
    const items = comparisonState.resSingleRun === "first"
      ? [
        { key: "fast", label: "upigz kernel (unchecked)", color: "var(--bh-unchecked)", hollow: true, get: (c) => d.single_thread[c].arms.fast },
        { key: "isal", label: "ISA-L 2.31", color: "var(--bh-s1)", hollow: false, get: (c) => d.single_thread[c].arms.isal },
        { key: "zlib-rs", label: "zlib-rs 0.6.8", color: "var(--bh-s4)", hollow: false, get: (c) => d.single_thread[c].arms["zlib-rs"] },
      ]
      : [
        ...(comparisonState.resBuild !== "safe" ? [{ key: "unchecked", label: "upigz kernel (unchecked)", color: "var(--bh-unchecked)", hollow: true, get: (c) => d.single_thread_now.unchecked[c].arms.fast }] : []),
        ...(comparisonState.resBuild !== "unchecked" ? [{ key: "safe", label: "upigz kernel (safe default)", color: "var(--bh-safe)", hollow: false, get: (c) => d.single_thread_now.release[c].arms.fast }] : []),
        { key: "isal", label: "ISA-L 2.31 (first race)", color: "var(--bh-s1)", hollow: false, get: (c) => d.single_thread[c].arms.isal },
        { key: "zlib-rs", label: "zlib-rs 0.6.8 (first race)", color: "var(--bh-s4)", hollow: false, get: (c) => d.single_thread[c].arms["zlib-rs"] },
      ];

    const lead = el("p", { class: "bh-hero-focus" }, box);
    el("span", { class: "bh-badge bh-badge-cloud", text: "In memory · reused buffer · no CRC" }, lead);
    lead.append(" Time ratio vs libdeflate 1.26.1 (1.0 = libdeflate; lower is faster). ");
    lead.append(comparisonState.resSingleRun === "now" ? "k1 runs: 10 timed rounds (11 including warm-up)." : "sota runs: 11 timed rounds (12 including warm-up).");

    const body = el("div", { class: "bh-hero-chart" }, box);
    const legendBar = el("div", { class: "bh-legend-bar" }, box);
    const legend = el("div", { class: "bh-scaling-legend" }, legendBar);
    const resetBtn = el("button", { type: "button", class: "bh-reset-focus", text: "Reset focus", hidden: "" }, legendBar);
    const defaultRO = "Point at, tap or Tab to a dot for its ratio, 95% CI, and GB/s.";
    const readout = el("p", { class: "bh-scaling-readout", "aria-live": "polite", text: defaultRO }, box);

    const W = Math.max(280, Math.round(body.clientWidth) || 700);
    const narrow = W < 560;
    const step = narrow ? 18 : 20;
    const rowH = Math.max(46, items.length * step + 18);
    const M = { l: narrow ? 88 : 132, r: narrow ? 48 : 66, t: 26, b: 34 };
    const H = M.t + M.b + corpora.length * rowH;
    const xVals = corpora.flatMap(([ck]) => items.flatMap((it) => { const v = it.get(ck); return [v.lo, v.hi, 1]; }));
    const ts = coverTicks(ticks(Math.min(0.92, ...xVals), Math.max(1.5, ...xVals), narrow ? 4 : 5), Math.min(...xVals), Math.max(...xVals));
    const xOf = (v) => M.l + ((v - ts[0]) / (ts[ts.length - 1] - ts[0] || 1)) * (W - M.l - M.r);
    const s = svg("svg", { viewBox: `0 0 ${W} ${H}`, width: W, height: H, role: "group", "aria-label": "Single-thread kernel time vs libdeflate 1.26.1" }, body);

    for (const v of ts) {
      svg("line", { x1: xOf(v), x2: xOf(v), y1: M.t, y2: H - M.b, class: Math.abs(v - 1) < 1e-6 ? "bh-cmp-one" : "bh-grid" }, s);
      svg("text", { x: xOf(v), y: H - M.b + 15, class: "bh-tick", "text-anchor": "middle" }, s).textContent = `${v.toFixed(1)}×`;
    }
    svg("text", { x: xOf(1), y: M.t - 10, class: "bh-tick bh-cmp-ref", "text-anchor": "middle" }, s).textContent = "libdeflate";

    const groups = new Map(items.map((it) => [it.key, svg("g", { class: "bh-cmp-arm", "data-arm": it.key }, s)]));
    const buttons = [];
    const paint = () => {
      const active = resFocus.pinned && groups.has(resFocus.pinned) ? resFocus.pinned : resFocus.hover;
      for (const [k, g] of groups) {
        g.classList.toggle("is-dim", !!active && k !== active);
        g.classList.toggle("is-on", k === active);
      }
      buttons.forEach((b) => {
        b.classList.toggle("is-focus", b.dataset.key === active);
        b.setAttribute("aria-pressed", String(b.dataset.key === resFocus.pinned));
      });
      resetBtn.hidden = !(resFocus.pinned && groups.has(resFocus.pinned));
    };
    const clearPin = () => { resFocus.pinned = null; resFocus.hover = null; readout.textContent = defaultRO; paint(); };
    resetBtn.addEventListener("click", clearPin);

    corpora.forEach(([ck, cl], i) => {
      const y0 = M.t + i * rowH, yc = y0 + rowH / 2;
      if (i % 2) svg("rect", { x: 0, y: y0, width: W, height: rowH, class: "bh-cmp-band" }, s);
      svg("text", { x: 4, y: yc + 4, class: "bh-cmp-corpus" }, s).textContent = cl;
      items.forEach((it, j) => {
        const v = it.get(ck);
        const yy = yc + (j - (items.length - 1) / 2) * step;
        const pt = svg("g", { class: "bh-pt", tabindex: 0, role: "button", "data-study": `single-${comparisonState.resSingleRun}`, "data-arm": it.key, "data-value": v.ratio.toFixed(3), "aria-label": `${it.label} on ${cl}: ${v.ratio.toFixed(3)}× libdeflate` }, groups.get(it.key));
        svg("line", { x1: xOf(v.lo), x2: xOf(v.hi), y1: yy, y2: yy, stroke: it.color, class: "bh-cmp-ci" }, pt);
        svg("circle", it.hollow
          ? { cx: xOf(v.ratio), cy: yy, r: 4.5, stroke: it.color, class: "bh-cmp-hollow" }
          : { cx: xOf(v.ratio), cy: yy, r: 4.5, fill: it.color, class: "bh-marker" }, pt);
        svg("text", { x: W - 4, y: yy + 4, class: "bh-tick bh-cmp-val", "text-anchor": "end" }, pt).textContent = v.ratio.toFixed(3);
        svg("circle", { cx: xOf(v.ratio), cy: yy, r: 9, class: "bh-hit" }, pt);
        const show = () => {
          readout.textContent = "";
          el("strong", { text: `${it.label} on ${cl}: ` }, readout);
          readout.append(`${v.ratio.toFixed(3)}× libdeflate [${v.lo.toFixed(3)}, ${v.hi.toFixed(3)}] · ${v.gbps.toFixed(3)} GB/s · ${v.rounds} paired rounds`);
        };
        pt.addEventListener("pointerenter", () => { resFocus.hover = it.key; paint(); show(); });
        pt.addEventListener("focus", () => { resFocus.hover = it.key; paint(); show(); });
        pt.addEventListener("pointerleave", (ev) => { if (ev.pointerType !== "touch") { if (resFocus.hover === it.key) resFocus.hover = null; paint(); } });
        pt.addEventListener("blur", () => { if (resFocus.hover === it.key) resFocus.hover = null; paint(); });
        pt.addEventListener("click", (ev) => { ev.stopPropagation(); resFocus.pinned = resFocus.pinned === it.key ? null : it.key; resFocus.hover = resFocus.pinned; paint(); show(); });
        pt.addEventListener("keydown", (ev) => {
          if (ev.key === "Escape") { ev.preventDefault(); clearPin(); }
          else if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); resFocus.pinned = resFocus.pinned === it.key ? null : it.key; resFocus.hover = resFocus.pinned; paint(); show(); }
        });
      });
    });
    s.addEventListener("click", (ev) => { if (!ev.target.closest(".bh-pt")) clearPin(); });

    items.forEach((it) => {
      const b = el("button", { type: "button", class: "bh-ws-item", "aria-pressed": "false", "data-key": it.key, style: `--rc:${it.color};--rf:${it.color}` }, legend);
      el("span", { class: `bh-swatch${it.hollow ? " is-hollow" : ""}`, style: `${it.hollow ? "border-color" : "background"}:${it.color}` }, b);
      el("span", { text: it.label }, b);
      buttons.push(b);
      b.addEventListener("click", () => { resFocus.pinned = resFocus.pinned === it.key ? null : it.key; resFocus.hover = resFocus.pinned; paint(); });
      b.addEventListener("pointerenter", () => { resFocus.hover = it.key; paint(); });
      b.addEventListener("focus", () => { resFocus.hover = it.key; paint(); });
      b.addEventListener("pointerleave", () => { if (resFocus.hover === it.key) resFocus.hover = null; paint(); });
      b.addEventListener("blur", () => { if (resFocus.hover === it.key) resFocus.hover = null; paint(); });
    });
    paint();
    const call = el("div", { class: "bh-callout bh-screen-callout" }, box);
    el("strong", { text: "In-memory kernel contract · " }, call);
    call.append("Raw DEFLATE decoded into a reused preallocated buffer with no CRC. Each ratio is measured against libdeflate in the same binary; ISA-L and zlib-rs are carried from the first race binary.");
  }

  // Resize, scheme change, and Zensical instant-navigation hooks
  // Public series. The build verifies receipts and computes the paired intervals.
  // Keep this state independent of the experimental charts and their saved settings.
  const contracts = {
    fresh: ["Fresh whole-output API", "First call with input in memory. Both decoders allocate a new output buffer. The clock stops on return."],
    cli: ["CLI end-to-end", "Launch through exit with a cached file and stdout sent to /dev/null. upigz streams the output. libdeflate buffers it."],
    stream: ["Bounded streaming API", "First decode_to call with input in memory and ordered writes to /dev/null. libdeflate has no matching streaming API."],
  };

  function renderReleases(root, data, state, focus) {
    const history = root.dataset.view === "all";
    const all = data.releases;
    const latest = all.at(-1);
    const selected = !history ? [latest] : all.filter((r) => !state.version || r.version === state.version);
    const { track } = state;
    const matched = track !== "stream";
    const measured = selected.filter((r) => r.tracks);
    const versions = measured.map((r) => r.version);
    const pending = selected.filter((r) => !r.tracks && !r.exclusion).map((r) => r.version);
    const excluded = selected.filter((r) => !r.tracks && r.exclusion);
    const reference = "libdeflate " + data.libdeflate;
    const unit = "Decoded GB/s";
    root.replaceChildren();
    const box = el("section", { class: "bh-hero rs-panel", "aria-label": "Release scaling" }, root);
    const header = el("div", { class: "bh-hero-top" }, box);
    const title = history ? "Release scaling" : "upigz " + latest.version;
    el("h2", { class: "bh-hero-title", text: title }, header);
    const mb = (data.decoded_bytes / 1e6).toFixed(1);
    el("span", { class: "rs-machine", text: `i9-10900K  ·  Wikidata  ·  ${mb} MB decoded` }, header);
    const controls = el("div", { class: "bh-submenu" }, box);
    const choose = (key, label, options) => makeRadiogroup(controls, label, options, state[key], (value, id) => {
      state[key] = value;
      renderReleases(root, data, state, id);
    });
    if (history && all.length === 1) {
      el("span", { class: "rs-version", text: "upigz " + latest.version }, header.firstChild);
    } else if (history) {
      const list = all.map((r) => [r.version, r.version]);
      list.unshift(["", "All releases"]);
      if (list.length <= 6) {
        choose("version", "Release", list);
      } else {
        const label = el("label", { class: "bh-control" }, controls);
        el("span", { class: "bh-control-label", text: "Release" }, label);
        const select = el("select", { "data-hero-id": "versions" }, label);
        for (const [value, text] of list) el("option", { value, text }, select);
        select.value = state.version;
        select.addEventListener("change", () => {
          state.version = select.value;
          renderReleases(root, data, state, "versions");
        });
      }
    }
    choose("track", "Measurement", Object.entries(contracts).map(([k, v]) => [k, v[0]]));
    el("p", { class: "rs-boundary", text: contracts[track][1] }, box);
    const live = el("div", { "aria-live": "polite" }, box);
    if (pending.length || excluded.length) {
      const note = el("div", { class: "rs-pending" }, live);
      for (const { version, exclusion } of excluded) {
        el("strong", { text: "No verified i9 result for upigz " + version }, note);
        note.append(exclusion.reason + " ");
        el("a", { href: exclusion.url, text: "Read the journal" }, note);
      }
      if (pending.length) {
        el("strong", { text: "Awaiting verified i9 measurements" }, note);
        el("span", { text: "upigz " + pending.join(", ") + " · " + contracts[track][0] }, note);
      }
      if (!measured.length) {
        const grid = el("div", { class: "rs-plan" }, note);
        const row = (name, value) => {
          const item = el("div", {}, grid);
          el("span", { text: name }, item);
          el("b", { text: value }, item);
        };
        row("Requested upigz workers", data.threads.join("  ·  "));
        if (matched) row("Reference", reference + " · 1 thread");
        row("Report", "Decoded GB/s · 95% interval");
      }
    }
    if (measured.length) {
      const format = (a, suffix) => a[0].toFixed(3) + suffix + " [" + a[1].toFixed(3) + ", " + a[2].toFixed(3) + "]";
      const cells = measured.map((r) => r.tracks[track]);
      if (matched) {
        const strip = el("div", { class: "rs-baselines" }, live);
        el("strong", { text: reference + " · 1 thread" }, strip);
        for (const [i, cell] of cells.entries()) {
          const value = el("span", { class: "rs-reference" }, strip);
          value.append("vs " + versions[i] + "  ");
          el("b", { text: cell.baseline[0].toFixed(3) + " GB/s" }, value);
        }
      }
      const describe = (p) => format(p.gbps, " GB/s") + (p.relative ? " · " + format(p.relative, "×") : "");
      // Each run timed libdeflate afresh, within about 1% of the others. The line is the newest
      // shown run's own figure, never an average; the strip above gives every run's.
      const ref = cells.at(-1).baseline;
      const refName = reference + " · 1 thread";
      releaseOverlayChart(box, {
        releases: versions, threads: data.threads, unit, seriesName: "release", shortUnit: "GB/s",
        ariaLabel: contracts[track][0] + " · " + unit + " by requested upigz workers",
        xLabel: "Requested upigz workers",
        point: (v, t) => {
          const p = cells[versions.indexOf(v)].points.find((a) => a.threads === t);
          return p && { y: p.gbps, text: describe(p) };
        },
        baseline: ref && {
          y: ref[0], label: refName,
          text: `${refName} · ${format(ref, " GB/s")} · timed with upigz ${versions.at(-1)}`,
        },
        legendExtras: ref ? [{
          label: `${refName} (timed with ${versions.at(-1)})`, swatchClass: "is-dotted", swatchStyle: "border-top:3px dotted var(--bh-ink-2)",
        }] : [],
      });
      const detail = el("details", { class: "rs-data" }, box);
      el("summary", { text: "Measurements and 95% intervals" }, detail);
      if (matched) {
        for (const [i, cell] of cells.entries()) {
          el("p", { text: `${reference} · 1 thread · ${format(cell.baseline, " GB/s")} with upigz ${versions[i]}` }, detail);
        }
      }
      const scroll = el("div", { class: "bh-scroll", tabindex: 0 }, detail);
      const table = el("table", {}, scroll);
      const headings = el("tr", {}, el("thead", {}, table));
      for (const text of ["Release", "Workers", "Decoded GB/s", ...(matched ? ["× libdeflate"] : [])]) {
        el("th", { scope: "col", text }, headings);
      }
      const body = el("tbody", {}, table);
      for (const [i, cell] of cells.entries()) {
        for (const p of cell.points) {
          const tr = el("tr", {}, body);
          for (const text of [versions[i], p.threads, format(p.gbps, ""), ...(matched ? [format(p.relative, "×")] : [])]) {
            el("td", { text }, tr);
          }
        }
      }
    }
    if (focus) box.querySelector('[data-hero-id="' + focus + '"]')?.focus({ preventScroll: true });
  }

  const drawn = { release: null, history: null, cmp: null, research: null };
  let lastWidth = window.innerWidth;
  let resizeT;
  window.addEventListener("resize", () => {
    const w = window.innerWidth;
    if (w === lastWidth) return;
    lastWidth = w;
    clearTimeout(resizeT);
    resizeT = setTimeout(() => {
      if (drawn.release?.[0].isConnected) renderReleases(...drawn.release);
      if (drawn.history && drawn.history[1].isConnected) renderHistory(drawn.history[1], drawn.history[0]);
      if (drawn.cmp && drawn.cmp[1].isConnected) renderAlternatives(drawn.cmp[0], drawn.cmp[1]);
      if (drawn.research && drawn.research[1].isConnected) renderResearch(drawn.research[0], drawn.research[1]);
    }, 150);
  });

  let schemeWatch = false;
  const watchScheme = () => {
    if (schemeWatch || typeof MutationObserver === "undefined") return;
    schemeWatch = true;
    const mo = new MutationObserver(() => {
      if (drawn.release?.[0].isConnected) renderReleases(...drawn.release);
      if (drawn.history && drawn.history[1].isConnected) renderHistory(drawn.history[1], drawn.history[0]);
      if (drawn.cmp && drawn.cmp[1].isConnected) renderAlternatives(drawn.cmp[0], drawn.cmp[1]);
      if (drawn.research && drawn.research[1].isConnected) renderResearch(drawn.research[0], drawn.research[1]);
    });
    for (const e of [document.documentElement, document.body]) {
      if (e) mo.observe(e, { attributes: true, attributeFilter: ["data-md-color-scheme"] });
    }
  };

  function init() {
    watchScheme();
    const release = document.getElementById("release-scaling");
    if (release) {
      fetch(release.dataset.src + (assetVersion ? "?v=" + assetVersion : ""))
        .then((r) => { if (!r.ok) throw new Error(r.status); return r.json(); })
        .then((data) => {
          if (!release.isConnected) return;
          const state = { version: data.releases.length === 1 ? data.releases[0].version : "", track: "fresh" };
          drawn.release = [release, data, state];
          renderReleases(...drawn.release);
        })
        .catch(() => { release.textContent = "Release data could not be loaded. Please reload the page."; });
    }
    const hist = document.getElementById("bench-history");
    if (hist) {
      fetch(hist.dataset.src + (assetVersion ? "?v=" + assetVersion : ""))
        .then((r) => { if (!r.ok) throw new Error(r.status); return r.json(); })
        .then((d) => { renderHistory(hist, d); drawn.history = [d, hist]; })
        .catch((e) => { hist.textContent = `The benchmark history could not be loaded (${e.message}).`; });
    }
    const alt = document.getElementById("alternatives-hero");
    if (alt) {
      fetch(alt.dataset.src)
        .then((r) => { if (!r.ok) throw new Error(r.status); return r.json(); })
        .then((d) => { renderAlternatives(d, alt); drawn.cmp = [d, alt]; })
        .catch((e) => { alt.textContent = `The comparison could not be loaded (${e.message}).`; });
    }
    const res = document.getElementById("research-hero");
    if (res) {
      fetch(res.dataset.src)
        .then((r) => { if (!r.ok) throw new Error(r.status); return r.json(); })
        .then((d) => { renderResearch(d, res); drawn.research = [d, res]; })
        .catch((e) => { res.textContent = `The research-host figures could not be loaded (${e.message}).`; });
    }
  }
  if (window.document$ && typeof window.document$.subscribe === "function") window.document$.subscribe(init);
  else if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
})();
