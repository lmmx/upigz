// Interactive benchmark charts for upigz:
//   - History (#bench-history -> #bench-hero): chained paired CI changes, absolute
//     runner-specific metrics, and physical i9 qualification (verified runs only).
//   - Alternatives (#alternatives-hero): latest master CI snapshot vs other decoders.
//   - Benchmarks (#research-hero): archived research-host races from assets/data/results.json.
//
// Interaction grammar, two-level submenu layout, OKLab overlay ramp, focus/pin/reset and
// dynamic SVG text-margin measurement adapted from lmmx/mibz2 (#4116), tailored strictly to
// upigz's measured data and honest evidence boundaries.
(() => {
  "use strict";
  const SVG = "http://www.w3.org/2000/svg";
  const STORE_KEY = "upigz-bench";
  const GH = "https://github.com/lmmx/upigz";

  const TRAJ = [
    ["wall", "Throughput", -1],
    ["cpu", "CPU time", 1],
    ["rss", "Peak RSS", 1],
  ];
  const ABS = {
    wall: { key: "mb_s", label: "Throughput", unit: "MB/s", short: "MB/s", axis: "MB/s of output", what: "MB/s", fmt: (v) => fmtMB(v), fmtH: (v) => fmtMB(v), better: "Up is faster." },
    cpu: { key: "cpu_s", label: "CPU time", unit: "CPU seconds", short: "CPU s", axis: "CPU seconds", what: "CPU seconds", fmt: (v) => v.toPrecision(3), fmtH: (v) => String(+v.toPrecision(2)), better: "Down is less CPU time." },
    wall_s: { key: "wall_s", label: "Wall time", unit: "s", short: "s", axis: "wall seconds", what: "wall seconds", fmt: (v) => v.toFixed(3), fmtH: (v) => String(+v.toPrecision(2)), better: "Down is faster." },
    rss: { key: "rss_mb", label: "Peak RSS", unit: "MB", short: "MB", axis: "MB of peak RSS", what: "peak RSS", fmt: (v) => v.toFixed(1), fmtH: (v) => String(+v.toPrecision(2)), better: "Down is less memory." },
  };
  const ABS_METRICS = [
    ["mb_s", "Throughput", "MB/s of output", (v) => fmtMB(v), "MB/s"],
    ["cpu_s", "CPU time", "CPU seconds (user + sys)", (v) => v.toFixed(3), "CPU s"],
    ["wall_s", "Wall time", "wall seconds", (v) => v.toFixed(3), "s"],
    ["rss_mb", "Peak RSS", "MB", (v) => v.toFixed(1), "MB"],
  ];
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
    tView: "ci",
    tCorpus: "wikidata",
    tThreads: "4",
    tFig: "wall",
    tScale: "rel",
    absCpu: null,
    absMetric: "mb_s",
    absThreads: "all",
    cmpMetric: "wall",
    cmpThreads: "1",
    resStudy: "parallel",
    resRace: "safe",
    resMetric: "ratio",
    resSingleRun: "now",
    resBuild: "both",
    i9Track: "stream",
    i9Workload: null,
    i9Build: "all",
    i9Timing: null,
    i9Backing: null,
    i9Metric: "gbps",
    i9Scale: "abs",
  };

  let state = { ...DEFAULT_STATE };
  try {
    const raw = JSON.parse(localStorage.getItem(STORE_KEY) || "{}");
    if (raw && typeof raw === "object") {
      state = { ...state, ...raw };
      if (raw.tView === "ws") state.tView = "i9";
      if (!raw.absCpu && raw.cpu) state.absCpu = raw.cpu;
      if (!raw.absMetric && raw.metric) state.absMetric = raw.metric;
      if (!raw.absThreads && raw.threads) state.absThreads = raw.threads;
    }
  } catch (e) { /* no storage */ }

  const saveState = () => {
    try { localStorage.setItem(STORE_KEY, JSON.stringify(state)); } catch (e) { /* no storage */ }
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
  const fmtMB = (v) => v.toFixed(Math.abs(v) < 100 ? 1 : 0);
  const fmtPct = (v) => {
    const a = Math.abs(v).toFixed(Math.abs(v) < 10 ? 1 : 0);
    return `${+a === 0 ? "" : v >= 0 ? "+" : "−"}${a}%`;
  };
  const pct = (L, sign) => 100 * (Math.exp(sign * L) - 1);
  const linkTag = (l) => (l.pr ? `#${l.pr}` : l.sha.slice(0, 7));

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
  const fmtStep = (ts) => {
    const st = ts.length > 1 ? Math.abs(ts[1] - ts[0]) : 1;
    let d = 0;
    while (d < 6 && Math.abs(st * 10 ** d - Math.round(st * 10 ** d)) > 1e-6) d++;
    return (v) => v.toFixed(d);
  };

  // OKLab / OKLCH ramp (equal perceived steps, scheme-aware stops from bench.css)
  const Ok = (() => {
    const lin = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
    const gam = (c) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055);
    const lab = (hex) => {
      const h = hex.trim();
      const [r, g, b] = [1, 3, 5].map((k) => lin(parseInt(h.slice(k, k + 2), 16) / 255));
      const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
      const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
      const q = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
      return [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * q,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * q,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * q,
      ];
    };
    const lch = (hex) => {
      const [L, a, b] = lab(hex);
      return [L, Math.hypot(a, b), ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360];
    };
    const hex = ([L, C, h]) => {
      const a = C * Math.cos((h * Math.PI) / 180), b = C * Math.sin((h * Math.PI) / 180);
      const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
      const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
      const q = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
      const rgb = [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * q,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * q,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * q,
      ];
      return "#" + rgb.map((c) => Math.round(255 * gam(Math.min(1, Math.max(0, c)))).toString(16).padStart(2, "0")).join("");
    };
    const mix = (p, q, t) => {
      let dh = q[2] - p[2];
      if (dh > 180) dh -= 360;
      if (dh < -180) dh += 360;
      return [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, (p[2] + dh * t + 360) % 360];
    };
    const dE = (p, q) => {
      const a = lab(p), b = lab(q);
      return Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    };
    const ramp = (stops) => {
      const S = stops.map(lch), N = 300, pts = [], cum = [0];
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
    return { ramp };
  })();

  const rampColors = (box, count) => {
    const cs = getComputedStyle(box);
    const cv = (k) => cs.getPropertyValue(k).trim();
    const stops = [0, 1, 2, 3, 4].map((k) => cv(`--bh-rel-${k}`));
    if (stops.some((v) => !v)) return Array.from({ length: count }, (_, i) => `var(--bh-s${(i % 4) + 1})`);
    const full = Ok.ramp(stops);
    return Array.from({ length: count }, (_, i) => (count < 2 ? full(0.55) : full(i / (count - 1))));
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

  // Shared-axes multi-series overlay chart (adapted from mibz2's releaseOverlayChart)
  // seriesList: [{ key, label, color, shortLabel?, points: [{ x, label, y, lo, hi, text, aria, attrs }] }]
  function overlayChart(box, cfg) {
    const {
      xTicks,
      xLabel,
      yUnit,
      shortUnit,
      fmtY,
      yMinZero = false,
      yIncludeZero = false,
      seriesList,
      ariaLabel,
      defaultReadout,
      annotations = [],
      showBands = false,
      noteText = null,
      uidPrefix = "ovl",
      discrete = false,
      refLine = null,
      onPin = null,
    } = cfg;
    const body = el("div", { class: "bh-hero-chart" }, box);
    const legendBar = el("div", { class: "bh-legend-bar" }, box);
    const legend = el("div", { class: "bh-scaling-legend", role: "group", "aria-label": "Series focus" }, legendBar);
    const resetBtn = el("button", { type: "button", class: "bh-reset-focus", text: "Reset focus", hidden: "" }, legendBar);
    const readout = el("p", { class: "bh-scaling-readout", "aria-live": "polite", text: defaultReadout || "Point at, tap or Tab to a point for its figures; select a series to pin focus." }, box);
    const tip = el("div", { class: "bh-tip", hidden: "", "aria-hidden": "true" }, body);

    const allPts = seriesList.flatMap((sr) => sr.points.filter(Boolean));
    if (!allPts.length || !xTicks.length) {
      readout.textContent = "No comparable measurements for this selection.";
      resetBtn.remove();
      return;
    }
    const vals = allPts.flatMap((p) => [p.lo ?? p.y, p.hi ?? p.y]);
    if (yMinZero) vals.push(0);
    if (yIncludeZero) vals.push(0);
    if (refLine !== null) vals.push(refLine);
    let lo = Math.min(...vals), hi = Math.max(...vals);
    if (yMinZero) lo = 0;
    const W = Math.max(260, Math.round(body.clientWidth) || 700);
    const narrow = W < 560;
    const H = narrow ? 268 : 316;
    const yt = coverTicks(ticks(lo, hi, narrow ? 4 : 5), lo, hi);
    const fmtTick = fmtY || fmtStep(yt);

    const s = svg("svg", {
      viewBox: `0 0 ${W} ${H}`, width: W, height: H, role: "group", "aria-label": ariaLabel,
    }, body);
    const meas = createMeasurer(s);
    const maxTickW = Math.max(26, ...yt.map((v) => meas.width(fmtTick(v))));
    const endCandidates = seriesList.map((sr, i) => {
      const last = [...sr.points].reverse().find(Boolean);
      return last ? { i, key: sr.key, label: sr.shortLabel || sr.label, p: last } : null;
    }).filter(Boolean);
    const showEnds = !narrow && endCandidates.length > 0 && endCandidates.length <= 6;
    const maxEndW = showEnds ? Math.max(...endCandidates.map((e) => meas.width(e.label))) : 0;
    const M = {
      l: Math.ceil(maxTickW) + 12,
      r: showEnds ? Math.ceil(maxEndW) + 20 : 16,
      t: annotations.length ? 30 : 22,
      b: 38,
    };
    const right = W - M.r, bottom = H - M.b, plotW = right - M.l;
    const xMap = new Map();
    if (discrete && xTicks.length === 2) {
      xMap.set(xTicks[0].key, M.l + plotW * 0.24);
      xMap.set(xTicks[1].key, M.l + plotW * 0.76);
    } else {
      const pad = Math.min(14, plotW * 0.04);
      xTicks.forEach((t, j) => {
        xMap.set(t.key, xTicks.length === 1 ? M.l + plotW / 2 : M.l + pad + (j * (plotW - 2 * pad)) / (xTicks.length - 1));
      });
    }
    const xOf = (k) => xMap.get(k);
    const yOf = (v) => M.t + (bottom - M.t) * (1 - (v - yt[0]) / (yt[yt.length - 1] - yt[0] || 1));

    // Grid and Y ticks
    for (const v of yt) {
      svg("line", { x1: M.l, x2: right, y1: yOf(v), y2: yOf(v), class: v === 0 && !yMinZero ? "bh-zero" : "bh-grid" }, s);
      svg("text", { x: M.l - 6, y: yOf(v) + 4, class: "bh-tick", "text-anchor": "end" }, s).textContent = fmtTick(v);
    }
    if (refLine !== null) {
      svg("line", { x1: M.l, x2: right, y1: yOf(refLine), y2: yOf(refLine), class: "bh-zero" }, s);
    }
    // Unit label clamped inside [4, W - 4]
    const uStr = narrow && shortUnit ? shortUnit : yUnit;
    const uW = meas.width(uStr, "bh-unit");
    svg("text", { x: M.l + uW <= W - 4 ? M.l : Math.max(4, W - uW - 4), y: 12, class: "bh-unit" }, s).textContent = uStr;

    // Annotations (e.g. PR #21 mode switch or bench gap)
    for (const ann of annotations) {
      if (!xMap.has(ann.xKey)) continue;
      const ax = xOf(ann.xKey);
      svg("line", { x1: ax, x2: ax, y1: M.t, y2: bottom, class: ann.cls || "bh-mode-shift" }, s);
      const txt = narrow && ann.shortLabel ? ann.shortLabel : ann.label;
      const tw = meas.width(txt, "bh-mode-shift-label");
      const anchor = ax + 4 + tw <= right ? "start" : ax - 4 - tw >= M.l ? "end" : "middle";
      const lx = anchor === "middle" ? Math.max(M.l + tw / 2, Math.min(right - tw / 2, ax)) : anchor === "start" ? ax + 4 : ax - 4;
      svg("text", { x: lx, y: M.t - 6, class: ann.labelCls || "bh-mode-shift-label", "text-anchor": anchor }, s).textContent = txt;
    }

    // X ticks (collision-free, keeping first and last visible)
    const placed = [];
    xTicks.forEach((t, j) => {
      const tx = xOf(t.key);
      const isFirst = j === 0, isLast = j === xTicks.length - 1;
      const tw = meas.width(t.label);
      const anchor = isFirst && tx - tw / 2 < 4 ? "start" : isLast && tx + tw / 2 > W - 4 ? "end" : "middle";
      const lx = anchor === "start" ? tx : anchor === "end" ? tx - tw : tx - tw / 2;
      const rx = lx + tw;
      if (!isFirst && !isLast && placed.some((p) => lx < p.rx + 8 && rx > p.lx - 8)) return;
      if (isLast && placed.length > 1) {
        while (placed.length > 1 && lx < placed[placed.length - 1].rx + 8) placed.pop().el.remove();
      }
      const elT = svg("text", { x: tx, y: bottom + 15, class: "bh-tick", "data-x": t.key, "text-anchor": anchor }, s);
      elT.textContent = t.label;
      placed.push({ lx, rx, el: elT });
    });
    if (xLabel) {
      const cw = meas.width(xLabel);
      const cx = Math.max(4 + cw / 2, Math.min(W - 4 - cw / 2, M.l + plotW / 2));
      svg("text", { x: cx, y: H - 5, class: "bh-tick", "text-anchor": "middle" }, s).textContent = xLabel;
    }

    let hover = null, pinned = null, groups = [], buttons = [];
    const uid = `${uidPrefix}-${Math.random().toString(36).slice(2, 8)}`;
    const raise = svg("use", { class: "bh-raise", "aria-hidden": "true" }, s);

    const hideTip = () => { tip.hidden = true; };
    const showTip = (title, text, px, py, color) => {
      tip.textContent = "";
      el("div", { class: "bh-tip-title", text: title }, tip);
      const row = el("div", { class: "bh-tip-row is-on" }, tip);
      el("span", { class: "bh-swatch", style: `background:${color}` }, row);
      el("span", { text }, row);
      readout.textContent = "";
      el("strong", { text: `${title} ` }, readout);
      readout.append(text);
      tip.hidden = false;
      clampTip(tip, s, body, W, px, py);
    };

    const applyHighlight = () => {
      const active = pinned !== null ? pinned : hover;
      groups.forEach((g, i) => {
        g.classList.toggle("is-on", active === i);
        g.classList.toggle("is-dim", active !== null && active !== i);
      });
      buttons.forEach((b, i) => {
        b.classList.toggle("is-focus", active === i);
        b.setAttribute("aria-pressed", String(pinned === i));
      });
      if (active !== null && groups[active]) raise.setAttribute("href", `#${groups[active].id}`);
      else raise.removeAttribute("href");
      resetBtn.hidden = pinned === null;
    };

    const clearFocus = () => {
      pinned = null;
      hover = null;
      hideTip();
      readout.textContent = defaultReadout || "Point at, tap or Tab to a point for its figures; select a series to pin focus.";
      applyHighlight();
      if (onPin) onPin(null);
    };
    resetBtn.addEventListener("click", clearFocus);

    const setPin = (i) => {
      pinned = pinned === i ? null : i;
      hover = pinned;
      applyHighlight();
      if (onPin) onPin(pinned !== null ? seriesList[pinned].key : null);
    };

    seriesList.forEach((sr, i) => {
      const style = `--rc:${sr.color};--rf:${sr.color}`;
      const g = svg("g", {
        id: `${uid}-${i}`,
        class: "bh-rel bh-ovl-series",
        "data-series": sr.key,
        style,
      }, s);
      groups.push(g);

      // Break polylines and bands across missing cells: never bridge gaps
      let seg = [];
      const flush = () => {
        if (seg.length > 1) {
          if (showBands) {
            const upper = seg.map((p) => `${xOf(p.x)},${yOf(p.hi ?? p.y)}`);
            const lower = seg.map((p) => `${xOf(p.x)},${yOf(p.lo ?? p.y)}`).reverse();
            svg("polygon", { points: [...upper, ...lower].join(" "), class: "bh-band-series" }, g);
          }
          const lineAttr = seg.map((p) => `${xOf(p.x)},${yOf(p.y)}`).join(" ");
          svg("polyline", { points: lineAttr, class: "bh-line", fill: "none" }, g);
          const lh = svg("polyline", { points: lineAttr, class: "bh-line-hit", fill: "none" }, g);
          lh.addEventListener("pointerenter", () => { hover = i; applyHighlight(); });
          lh.addEventListener("pointerleave", (ev) => {
            if (ev.pointerType !== "touch") { if (hover === i) hover = null; applyHighlight(); hideTip(); }
          });
          lh.addEventListener("click", (ev) => { ev.stopPropagation(); setPin(i); });
        }
        seg = [];
      };
      sr.points.forEach((p) => { if (p && xMap.has(p.x)) seg.push(p); else flush(); });
      flush();

      sr.points.forEach((p) => {
        if (!p || !xMap.has(p.x)) return;
        const px = xOf(p.x), py = yOf(p.y);
        const mark = svg("g", {
          class: "bh-pt bh-scaling-point",
          tabindex: 0,
          role: "button",
          "data-series": sr.key,
          "data-x": p.x,
          "data-value": Number(p.y).toFixed(4),
          "aria-label": p.aria || `${sr.label} · ${p.label}: ${p.text}`,
          ...(p.attrs || {}),
        }, g);
        if (p.lo !== undefined && p.hi !== undefined && p.hi > p.lo) {
          svg("line", { x1: px, x2: px, y1: yOf(p.lo), y2: yOf(p.hi), class: "bh-whisker" }, mark);
        }
        svg("circle", { cx: px, cy: py, r: 10, class: "bh-hit" }, mark);
        svg("circle", { cx: px, cy: py, r: 3.5, class: "bh-dot", "pointer-events": "none" }, mark);
        svg("title", {}, mark).textContent = `${sr.label} · ${p.label}: ${p.text}`;
        const onShow = () => { hover = i; applyHighlight(); showTip(`${sr.label} · ${p.label}`, p.text, px, py, sr.color); };
        mark.addEventListener("pointerenter", onShow);
        mark.addEventListener("focus", onShow);
        mark.addEventListener("pointerleave", (ev) => {
          if (ev.pointerType !== "touch") { if (hover === i) hover = null; applyHighlight(); hideTip(); }
        });
        mark.addEventListener("blur", () => { if (hover === i) hover = null; applyHighlight(); hideTip(); });
        mark.addEventListener("click", (ev) => { ev.stopPropagation(); setPin(i); showTip(`${sr.label} · ${p.label}`, p.text, px, py, sr.color); });
        mark.addEventListener("keydown", (ev) => {
          if (ev.key === "Escape") { ev.preventDefault(); clearFocus(); }
          else if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            setPin(i);
            showTip(`${sr.label} · ${p.label}`, p.text, px, py, sr.color);
          }
        });
      });
    });

    s.appendChild(raise);
    s.addEventListener("click", (ev) => { if (!ev.target.closest(".bh-pt, .bh-line-hit, .bh-end")) clearFocus(); });

    if (showEnds) {
      const ends = endCandidates.map((e) => ({ ...e, x0: xOf(e.p.x), y0: yOf(e.p.y), y: yOf(e.p.y) })).sort((a, b) => a.y0 - b.y0);
      const gap = 12;
      for (let q = 1; q < ends.length; q++) ends[q].y = Math.max(ends[q].y, ends[q - 1].y + gap);
      const over = ends[ends.length - 1].y - (bottom - 2);
      if (over > 0) for (const e of ends) e.y -= over;
      for (let q = ends.length - 2; q >= 0; q--) ends[q].y = Math.min(ends[q].y, ends[q + 1].y - gap);
      for (const e of ends) {
        const lg = svg("g", { class: "bh-end", style: `--rc:${seriesList[e.i].color};--rf:${seriesList[e.i].color}` }, groups[e.i]);
        svg("line", { x1: e.x0 + 4, x2: e.x0 + 11, y1: e.y0, y2: e.y, class: "bh-leader" }, lg);
        svg("text", { x: e.x0 + 14, y: e.y + 4, class: "bh-tick bh-end-label" }, lg).textContent = e.label;
        lg.addEventListener("pointerenter", () => { hover = e.i; applyHighlight(); });
        lg.addEventListener("pointerleave", () => { if (hover === e.i) hover = null; applyHighlight(); });
        lg.addEventListener("click", (ev) => { ev.stopPropagation(); setPin(e.i); });
      }
    }

    seriesList.forEach((sr, i) => {
      const b = el("button", {
        type: "button",
        class: "bh-ws-item",
        "aria-pressed": "false",
        "data-key": sr.key,
        style: `--rc:${sr.color};--rf:${sr.color}`,
      }, legend);
      el("span", { class: "bh-swatch" }, b);
      el("span", { text: sr.label }, b);
      buttons.push(b);
      b.addEventListener("click", () => setPin(i));
      b.addEventListener("pointerenter", () => { hover = i; applyHighlight(); });
      b.addEventListener("focus", () => { hover = i; applyHighlight(); });
      b.addEventListener("pointerleave", () => { if (hover === i) hover = null; applyHighlight(); });
      b.addEventListener("blur", () => { if (hover === i) hover = null; applyHighlight(); });
    });

    meas.done();
    applyHighlight();
    if (noteText) el("p", { class: "bh-hero-note", text: noteText }, box);
  }

  // Anchor a relative CI chain to one runner model's newest master record at a chained merge
  function ciAnchor(data, corpus, T, chain, field = "mb_s") {
    const sr = (data.series || []).find((q) => q.corpus === corpus && String(q.threads) === String(T));
    if (!sr) return null;
    const linkIdx = new Map((data.links || []).map((l, i) => [l.sha, i]));
    const cpuOf = (c) => ((data.classes_meta || [])[c] || {}).cpu || data.classes[c];
    const recs = sr.lines.flatMap((l) => l.points.filter((p) => p[field]).map((p) => ({
      p, cpu: cpuOf(l.class), i: linkIdx.get(data.commits[p.c].sha),
    })));
    const count = new Map(), newest = new Map(), latest = new Map();
    for (const r of recs) {
      count.set(r.cpu, (count.get(r.cpu) || 0) + 1);
      newest.set(r.cpu, Math.max(newest.get(r.cpu) ?? -1, r.p.c));
      if (!latest.has(r.cpu) || r.p.c > latest.get(r.cpu).p.c) latest.set(r.cpu, r);
    }
    const lv = [...latest.values()].map((r) => r.p[field][0]);
    const spread = { lo: Math.min(...lv), hi: Math.max(...lv), models: lv.length };
    const cpus = [...count.keys()].sort((a, b) => count.get(b) - count.get(a) || newest.get(b) - newest.get(a));
    for (const cpu of cpus) {
      const at = recs.filter((r) => r.cpu === cpu && r.i !== undefined && chain[r.i]).sort((a, b) => b.p.c - a.p.c)[0];
      if (!at) continue;
      const [v, h] = at.p[field], cm = data.commits[at.p.c];
      return { cpu, i: at.i, v, h, r: Math.log1p(h / v), n: at.p.n, sha: cm.sha.slice(0, 7), pr: cm.pr, count: count.get(cpu), total: recs.length, spread };
    }
    return null;
  }

  function runnerNote(figKey, anc, ax) {
    const sp = anc.spread;
    const range = sp && sp.models > 1
      ? `master's newest records on the ${sp.models} runner models range from ${ax.fmt(sp.lo)} to ${ax.fmt(sp.hi)} ${ax.unit}`
      : "";
    const across = `Reads as what an ${anc.cpu} would measure if relative changes hold across runners`;
    if (figKey === "wall") return `${across}; other cloud runner models differ in absolute speed.`;
    if (figKey === "cpu") return `${across}. CPU time scales with runner speed${range ? ` (${range})` : ""}.`;
    const apart = range ? (100 * (sp.hi / sp.lo - 1)).toFixed(1) : null;
    if (range && +apart <= 10) return `${across}. Peak RSS barely depends on runner CPU (${range}, within ${apart}%).`;
    return `${across}${range ? ` (${range}, ${apart}% apart)` : ""}.`;
  }

  // =========================================================================
  // 1. HISTORY PAGE (#bench-history -> #bench-hero)
  // =========================================================================
  function renderHistory(root, data) {
    root.textContent = "";
    root.classList.add("bh-root");
    const box = el("section", { class: "bh-hero", id: "bench-hero" }, root);
    const head = el("div", { class: "bh-hero-head" }, box);
    const topRow = el("div", { class: "bh-hero-top" }, head);
    const views = [
      ["ci", "Chained CI changes"],
      ["abs", "Absolute by runner"],
      ["i9", "Physical i9 qualification"],
    ];
    if (!views.some(([v]) => v === state.tView)) state.tView = "ci";
    const titles = {
      ci: "CI history: merge by merge, chained",
      abs: "CI history: absolute figures by runner",
      i9: "Physical i9-10900K qualification",
    };
    el("h2", { class: "bh-hero-title", id: "trajectory", text: titles[state.tView] }, topRow);

    const change = (fn, focusId) => {
      fn();
      saveState();
      renderHistory(root, data);
      if (focusId) root.querySelector(`[data-hero-id="${focusId}"]`)?.focus({ preventScroll: true });
    };

    makeRadiogroup(topRow, "View", views, state.tView, (v, id) => change(() => { state.tView = v; }, id), { bare: true, prefix: "hist-view" });
    const submenu = el("div", { class: "bh-submenu" }, head);

    if (state.tView === "i9") {
      renderI9View(data, box, submenu, change);
      return;
    }
    if (!data.commits || !data.commits.length) {
      el("p", { class: "bh-hero-note", text: "No master commit is recorded yet: the first record appears once the Benchmark workflow runs on master." }, box);
      return;
    }
    if (state.tView === "abs") {
      renderAbsoluteView(data, box, submenu, change);
      return;
    }
    renderChainedCiView(data, box, submenu, change);
  }

  function renderChainedCiView(data, box, submenu, change) {
    const ch = data.chain || {};
    const start = ch.start;
    if (start === null || start === undefined || !data.links || !data.links.length) {
      el("p", { class: "bh-hero-note", text: "No merged pull request's paired benchmark is linked yet (bench/links.py)." }, box);
      return;
    }
    const keys = Object.keys(ch.series || {});
    const corpora = [...new Set(keys.map((k) => k.split("|")[0]))].sort((a, b) => (a !== "wikidata") - (b !== "wikidata") || a.localeCompare(b));
    if (!corpora.includes(state.tCorpus)) state.tCorpus = corpora[0];
    if (!TRAJ.some((f) => f[0] === state.tFig)) state.tFig = "wall";
    const ciThreads = [...new Set(keys.filter((k) => k.startsWith(`${state.tCorpus}|`)).map((k) => k.split("|")[1]))].sort((a, b) => a - b);
    const tOpts = ciThreads.map((t) => [t, `${t} thread${t === "1" ? "" : "s"}`]);
    if (ciThreads.length > 1) tOpts.push(["all", "All threads"]);
    if (!tOpts.some((o) => o[0] === state.tThreads)) state.tThreads = ciThreads.includes("4") ? "4" : ciThreads[ciThreads.length - 1];

    makeRadiogroup(submenu, "Corpus", corpora.map((c) => [c, c === "wikidata" ? "wikidata · 1 member, 256 MiB" : c]), state.tCorpus, (v, id) => change(() => { state.tCorpus = v; }, id), { prefix: "ci-corpus" });
    makeRadiogroup(submenu, "Threads", tOpts, state.tThreads, (v, id) => change(() => { state.tThreads = v; }, id), { prefix: "ci-threads" });
    makeRadiogroup(submenu, "Figure", TRAJ.map(([k, l]) => [k, l]), state.tFig, (v, id) => change(() => { state.tFig = v; }, id), { prefix: "ci-fig" });
    makeRadiogroup(submenu, "Scale", [["rel", "Relative"], ["abs", "Absolute"]], state.tScale, (v, id) => change(() => { state.tScale = v; }, id), { prefix: "ci-scale" });

    const fig = TRAJ.find((f) => f[0] === state.tFig);
    const sign = fig[2];
    const ax = ABS[fig[0]];
    const abs = state.tScale === "abs";
    const transitions = ((data.workload_notes || {}).output_mode_transitions) || [];
    const mode21 = transitions.find((tr) => tr.pr === 21);

    // All threads overlay
    if (state.tThreads === "all") {
      const idx = [];
      for (let i = start; i < data.links.length; i++) idx.push(i);
      const colors = rampColors(box, ciThreads.length);
      const lead = el("p", { class: "bh-hero-focus" }, box);
      const summary = ciThreads.map((t, j) => {
        const chain = ch.series[`${state.tCorpus}|${t}`][fig[0]];
        const last = [...idx].reverse().find((i) => chain[i]);
        if (last === undefined) return `${t}t: n/a`;
        if (abs) {
          const anc = ciAnchor(data, state.tCorpus, t, chain, ax.key);
          if (!anc) return `${t}t: unanchored`;
          const val = anc.v * Math.exp(sign * (chain[last][0] - chain[anc.i][0]));
          return `${t}t ${ax.fmt(val)} ${ax.short}`;
        }
        return `${t}t ${fmtPct(pct(chain[last][0], sign))}`;
      }).join(" · ");
      el("strong", { text: `${fig[1]}, ${state.tCorpus} (safe default build, all CI threads): ${summary}. ` }, lead);
      lead.append(abs
        ? `Each thread count is anchored independently to master's newest record on the primary CI runner model. ${ax.better}`
        : `Paired head-vs-base ratios chained from ${linkTag(data.links[idx[0]])}'s base to ${linkTag(data.links[idx[idx.length - 1]])}. ${ax.better}`);

      const seriesList = ciThreads.map((t, j) => {
        const chain = ch.series[`${state.tCorpus}|${t}`][fig[0]];
        const own = (data.changes[`${state.tCorpus}|${t}`] || {})[fig[0]] || [];
        const anc = abs ? ciAnchor(data, state.tCorpus, t, chain, ax.key) : null;
        return {
          key: t,
          label: t === "1" ? "1 thread (fresh from #21)" : `${t} threads (streaming)`,
          shortLabel: `${t}t`,
          color: colors[j],
          points: idx.map((i) => {
            const c = chain[i];
            if (!c) return null;
            if (abs && (!anc || c[2] !== chain[anc.i][2])) return null;
            const l = data.links[i];
            const val = abs ? anc.v * Math.exp(sign * (c[0] - chain[anc.i][0])) : pct(c[0], sign);
            const [lo, hi] = abs
              ? (() => { const w = Math.sqrt(Math.abs(c[1] ** 2 - chain[anc.i][1] ** 2) + anc.r ** 2); return [val * Math.exp(-w), val * Math.exp(w)]; })()
              : (() => { const a = pct(c[0] - c[1], sign), b = pct(c[0] + c[1], sign); return [Math.min(a, b), Math.max(a, b)]; })();
            const o = own[i];
            const ownStr = o ? `own ${fmtPct(pct(o[0], sign))}` : "not measured";
            const modeStr = t === "1" && l.pr >= 21 ? " · fresh whole-output" : " · bounded streaming";
            return {
              x: i,
              label: linkTag(l),
              y: val,
              lo,
              hi,
              text: `${abs ? `${ax.fmt(val)} ${ax.unit}` : fmtPct(val)} (95%: ${abs ? `${ax.fmt(lo)} to ${ax.fmt(hi)}` : `${fmtPct(lo)} to ${fmtPct(hi)}`}) · ${ownStr} · ${l.cpu}${l.decoder ? "" : " · A/A"}${modeStr}`,
              aria: `${t} threads, ${linkTag(l)}: ${abs ? `${ax.fmt(val)} ${ax.unit}` : fmtPct(val)}`,
              attrs: { "data-sha": l.sha.slice(0, 7), "data-pr": l.pr || "" },
            };
          }),
        };
      });
      const anns = [];
      if (mode21) {
        const i21 = data.links.findIndex((l) => l.sha === mode21.sha);
        if (i21 >= start) anns.push({ xKey: i21, label: "#21: 1t → fresh buffer", shortLabel: "#21 1t" });
      }
      overlayChart(box, {
        xTicks: idx.map((i) => ({ key: i, label: linkTag(data.links[i]) })),
        xLabel: "Merged pull requests (first-parent order)",
        yUnit: abs ? `${ax.axis} (primary runner scale)` : "Change since start (%)",
        shortUnit: abs ? ax.short : "% vs start",
        fmtY: abs ? ax.fmt : fmtPct,
        yIncludeZero: !abs,
        seriesList,
        ariaLabel: `Chained CI ${fig[1]} across 1, 2 and 4 threads`,
        showBands: true,
        annotations: anns,
        uidPrefix: "ci-ovl",
        noteText: "Lines join balanced paired PR comparisons on GitHub Actions ubuntu-latest VMs (safe default build). At 2 and 4 requested threads, upigz zcat runs T workers plus 1 coordinator; at 1 thread, PR #21 switched from par::stream to a fresh whole-output buffer.",
      });
      ciCallout(data, box, "all");
      linksTable(data, box, state.tCorpus, "4", fig);
      return;
    }

    // Single thread count: two-panel chained + per-merge own change chart
    const T = state.tThreads;
    const tWord = `${T} thread${T === "1" ? "" : "s"}`;
    const key = `${state.tCorpus}|${T}`;
    const chain = ch.series[key][fig[0]];
    const own = (data.changes[key] || {})[fig[0]] || [];
    const idx = [];
    for (let i = start; i < data.links.length; i++) idx.push(i);
    const anc = abs ? ciAnchor(data, state.tCorpus, T, chain, ax.key) : null;
    const pts = idx.filter((i) => chain[i] && (!abs || (anc && chain[i][2] === chain[anc.i][2])));
    const unanchored = anc ? new Set(idx.filter((i) => chain[i] && chain[i][2] !== chain[anc.i][2]).map((i) => chain[i][2])).size : 0;

    const lead = el("p", { class: "bh-hero-focus" }, box);
    const body = el("div", { class: "bh-hero-chart" }, box);
    const legendBar = el("div", { class: "bh-legend-bar" }, box);
    const legend = el("div", { class: "bh-scaling-legend" }, legendBar);
    const resetBtn = el("button", { type: "button", class: "bh-reset-focus", text: "Reset focus", hidden: "" }, legendBar);
    const readout = el("p", { class: "bh-scaling-readout", "aria-live": "polite" }, box);

    if (!pts.length) {
      el("p", { text: abs ? `No master record at a chained merge anchors this chain in ${ax.unit}.` : "No link measured this figure." }, body);
      resetBtn.remove();
      return;
    }
    const decoderLinks = pts.filter((i) => data.links[i].decoder);
    const last = pts[pts.length - 1];
    const [L, S, sg] = chain[last];
    const segStart = pts.find((i) => chain[i][2] === sg);
    const cpus = [...new Set(decoderLinks.map((i) => data.links[i].cpu))];
    const cv = (i) => (abs ? anc.v * Math.exp(sign * (chain[i][0] - chain[anc.i][0])) : pct(chain[i][0], sign));
    const cb = (i) => {
      if (abs) {
        const w = Math.sqrt(Math.abs(chain[i][1] ** 2 - chain[anc.i][1] ** 2) + anc.r ** 2);
        const m = cv(i);
        return [m * Math.exp(-w), m * Math.exp(w)];
      }
      const a = pct(chain[i][0] - chain[i][1], sign), b = pct(chain[i][0] + chain[i][1], sign);
      return [Math.min(a, b), Math.max(a, b)];
    };
    const fmtV = abs ? ax.fmt : fmtPct;
    const ancName = anc ? `${anc.sha}${anc.pr ? ` (#${anc.pr})` : ""}` : "";
    if (abs) {
      const [lo, hi] = cb(last);
      el("strong", { text: `${fig[1]}, ${state.tCorpus} at ${tWord}: ${fmtV(cv(last))} ${ax.unit} on ${anc.cpu}'s scale` }, lead);
      lead.append(` (95%: ${fmtV(lo)} to ${fmtV(hi)}) at ${linkTag(data.links[last])}. Anchored at ${ancName} (${fmtV(anc.v)} ± ${ax.fmtH(anc.h)} ${ax.unit}, ${anc.n} rounds; ${anc.count} of ${anc.total} records). ${ax.better}`);
      if (unanchored) lead.append(` ${unanchored} earlier segment${unanchored === 1 ? "" : "s"} before a gap cannot be anchored.`);
    } else {
      const lv = pct(L, sign), lo = pct(L - S, sign), hi = pct(L + S, sign);
      el("strong", { text: `${fig[1]}, ${state.tCorpus} at ${tWord}: ${fmtPct(lv)}` }, lead);
      lead.append(` (95%: ${fmtPct(Math.min(lo, hi))} to ${fmtPct(Math.max(lo, hi))}) from ${linkTag(data.links[segStart])}'s base to ${linkTag(data.links[last])} over ${decoderLinks.filter((i) => chain[i][2] === sg).length} decoder merges (${cpus.join(", ")}). ${ax.better}`);
    }

    const W = Math.max(280, Math.round(body.clientWidth) || 700);
    const narrow = W < 560;
    const H1 = narrow ? 215 : 265, H2 = narrow ? 124 : 145, gapY = 38;
    const H = H1 + gapY + H2;
    const s = svg("svg", {
      viewBox: `0 0 ${W} ${H}`, width: W, height: H, role: "group",
      "aria-label": `${fig[1]} of ${state.tCorpus} at ${tWord}: chained change and each merge's own paired change`,
    }, body);

    const bandVals = pts.flatMap(cb);
    const t1 = abs
      ? coverTicks(ticks(Math.min(...bandVals), Math.max(...bandVals), narrow ? 4 : 5), Math.min(...bandVals), Math.max(...bandVals))
      : coverTicks(ticks(Math.min(0, ...bandVals), Math.max(0, ...bandVals), narrow ? 4 : 5), Math.min(0, ...bandVals), Math.max(0, ...bandVals));
    const fmtTop = abs ? (fig[0] === "wall" ? fmtMB : fmtStep(t1)) : fmtPct;
    const ownVals = idx.filter((i) => own[i]).flatMap((i) => [pct(own[i][0] - own[i][1], sign), pct(own[i][0] + own[i][1], sign)]);
    const t2 = coverTicks(ticks(Math.min(0, ...ownVals), Math.max(0, ...ownVals), 3), Math.min(0, ...ownVals), Math.max(0, ...ownVals));

    const meas = createMeasurer(s);
    const maxTw = Math.max(26, ...t1.map((v) => meas.width(fmtTop(v))), ...t2.map((v) => meas.width(fmtPct(v))));
    const M = { l: Math.ceil(maxTw) + 12, r: 14, t: abs ? 30 : 22, b: 26 };
    const inner = W - M.l - M.r;
    const xs = new Map(idx.map((i, k) => [i, M.l + (idx.length === 1 ? inner / 2 : 10 + (k * (inner - 20)) / (idx.length - 1))]));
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
    const topUnit = abs
      ? (narrow ? `${ax.short}, ${anc.cpu} scale` : `${ax.axis}, anchored at ${ancName} (${anc.cpu})`)
      : (narrow ? "chained change (%)" : "cumulative chained change (%, 95% band)");
    const tuW = meas.width(topUnit, "bh-unit");
    svg("text", { x: M.l + tuW <= W - 4 ? M.l : Math.max(4, W - tuW - 4), y: 12, class: "bh-unit" }, s).textContent = topUnit;
    const botUnit = narrow ? "each merge's own change (%)" : "each merge's own paired change (95% CI; hollow = decoder unchanged A/A)";
    const buW = meas.width(botUnit, "bh-unit");
    svg("text", { x: M.l + buW <= W - 4 ? M.l : Math.max(4, W - buW - 4), y: top2 - 11, class: "bh-unit" }, s).textContent = botUnit;

    // Mode-shift marker for PR #21 at 1 thread
    if (T === "1" && mode21) {
      const i21 = data.links.findIndex((l) => l.sha === mode21.sha);
      if (xs.has(i21)) {
        const xm = xs.get(i21);
        svg("line", { x1: xm, x2: xm, y1: M.t, y2: H - M.b, class: "bh-mode-shift" }, s);
        const ml = narrow ? "fresh buf" : "#21: 1t → fresh buffer";
        const mlw = meas.width(ml, "bh-mode-shift-label");
        const anchor = xm - 4 - mlw >= M.l ? "end" : "start";
        svg("text", { x: anchor === "end" ? xm - 4 : xm + 4, y: M.t + 10, class: "bh-mode-shift-label", "text-anchor": anchor }, s).textContent = ml;
      }
    }

    // Segments of the chain (never bridged across gaps)
    const segs = [];
    for (const i of pts) {
      const g = chain[i][2];
      if (!segs.length || segs[segs.length - 1].g !== g) segs.push({ g, pts: [] });
      segs[segs.length - 1].pts.push(i);
    }
    for (const sgm of segs) {
      const p = sgm.pts;
      const upper = p.map((i) => `${xs.get(i)},${y1(cb(i)[1])}`);
      const lower = p.map((i) => `${xs.get(i)},${y1(cb(i)[0])}`).reverse();
      svg("polygon", { points: [...upper, ...lower].join(" "), class: "bh-band" }, s);
      svg("polyline", { points: p.map((i) => `${xs.get(i)},${y1(cv(i))}`).join(" "), class: "bh-chain" }, s);
      if (sgm !== segs[0]) {
        const xg = xs.get(p[0]) - 6;
        svg("line", { x1: xg, x2: xg, y1: M.t, y2: H - M.b, class: "bh-gap" }, s);
      }
    }
    if (anc && pts.length) {
      svg("circle", { cx: xs.get(anc.i), cy: y1(cv(anc.i)), r: 7, class: "bh-anchor" }, s);
    }

    // X labels
    const minGap = narrow ? 38 : 44;
    const drawn = [];
    idx.forEach((i, k) => {
      const xx = xs.get(i), isLast = k === idx.length - 1;
      if (!isLast && drawn.length && xx - drawn[drawn.length - 1].x < minGap) return;
      if (isLast) while (drawn.length && xx - drawn[drawn.length - 1].x < minGap) drawn.pop().el.remove();
      const anchor = idx.length > 1 && k === 0 ? "start" : isLast && idx.length > 1 ? "end" : "middle";
      const t = svg("text", { x: xx, y: H - 8, class: "bh-tick", "text-anchor": anchor }, s);
      t.textContent = linkTag(data.links[i]);
      drawn.push({ x: xx, el: t });
    });

    // Pin indicator overlay
    const pinGuide = svg("line", { class: "bh-pin-line", hidden: "", x1: 0, x2: 0, y1: M.t, y2: H - M.b }, s);
    const pinRing = svg("circle", { class: "bh-pin-ring", hidden: "", cx: 0, cy: 0, r: 6.5 }, s);
    const on = new Set(pts);
    let pinnedIdx = null;

    const show = (i) => {
      const l = data.links[i];
      readout.textContent = "";
      el("strong", { text: `${linkTag(l)} ` }, readout);
      readout.append(`${l.subject.replace(/\s*\(#\d+\)\s*$/, "")} · ${l.date.slice(0, 10)} · ${l.cpu} · ${l.source || "ci"} · bench ${l.bench}`);
      const o = own[i];
      if (o) {
        const a = pct(o[0] - o[1], sign), b = pct(o[0] + o[1], sign);
        readout.append(` · own ${fmtPct(pct(o[0], sign))} (95%: ${fmtPct(Math.min(a, b))} to ${fmtPct(Math.max(a, b))}, ${o[2]} rounds)`);
      }
      if (!l.decoder) readout.append(" · decoder unchanged (A/A)");
      if (abs && on.has(i)) {
        const [lo, hi] = cb(i);
        readout.append(` · chained ${fmtV(cv(i))} ${ax.unit} (95%: ${fmtV(lo)} to ${fmtV(hi)})`);
        if (i === anc.i) readout.append(" · anchor record");
      } else if (!abs && chain[i]) {
        readout.append(` · chained ${fmtPct(pct(chain[i][0], sign))}`);
      }
      if (T === "1" && l.pr === 21) readout.append(" · 1t switched streaming → fresh whole-output buffer");
      if (l.base_ok === false || l.head_ok === false) readout.append(" · run base/head differs from merge parent/commit");
      readout.append(" · ");
      if (l.run) { el("a", { href: l.run, text: "run" }, readout); readout.append(" · "); }
      el("a", { href: `${data.repo}/pull/${l.pr}`, text: "PR" }, readout);
    };

    const setPin = (i) => {
      pinnedIdx = pinnedIdx === i ? null : i;
      if (pinnedIdx !== null) {
        pinGuide.removeAttribute("hidden");
        pinGuide.setAttribute("x1", xs.get(pinnedIdx));
        pinGuide.setAttribute("x2", xs.get(pinnedIdx));
        if (on.has(pinnedIdx)) {
          pinRing.removeAttribute("hidden");
          pinRing.setAttribute("cx", xs.get(pinnedIdx));
          pinRing.setAttribute("cy", y1(cv(pinnedIdx)));
        } else {
          pinRing.setAttribute("hidden", "");
        }
        resetBtn.hidden = false;
        show(pinnedIdx);
      } else {
        clearPin();
      }
    };
    const clearPin = () => {
      pinnedIdx = null;
      pinGuide.setAttribute("hidden", "");
      pinRing.setAttribute("hidden", "");
      resetBtn.hidden = true;
      show(last);
    };
    resetBtn.addEventListener("click", clearPin);

    for (const i of idx) {
      const l = data.links[i];
      const o = own[i];
      const g = svg("g", {
        tabindex: 0,
        class: "bh-pt bh-ci-point",
        role: "button",
        "data-sha": l.sha.slice(0, 7),
        "data-pr": l.pr || "",
        "data-value": on.has(i) ? cv(i).toFixed(4) : "",
        "data-own": o ? pct(o[0], sign).toFixed(4) : "",
        "aria-label": `${linkTag(l)}: ${on.has(i) ? (abs ? `${fmtV(cv(i))} ${ax.unit}` : fmtPct(cv(i))) : "unanchored"}`,
      }, s);
      if (on.has(i)) svg("circle", { cx: xs.get(i), cy: y1(cv(i)), r: l.decoder ? 3.5 : 2.5, class: l.decoder ? "bh-dot-chain" : "bh-dot-aa" }, g);
      if (o) {
        const a = pct(o[0] - o[1], sign), b = pct(o[0] + o[1], sign);
        const excl = Math.min(a, b) > 0 || Math.max(a, b) < 0;
        svg("line", { x1: xs.get(i), x2: xs.get(i), y1: y2(Math.min(a, b)), y2: y2(Math.max(a, b)), class: "bh-whisker", stroke: "var(--bh-ink-2)" }, g);
        svg("circle", { cx: xs.get(i), cy: y2(pct(o[0], sign)), r: 3.5, class: l.decoder ? (excl ? "bh-dot-own bh-dot-excl" : "bh-dot-own") : "bh-dot-aa" }, g);
      }
      svg("rect", { x: xs.get(i) - Math.max(4, inner / idx.length / 2), y: M.t, width: Math.max(8, inner / idx.length), height: H - M.t - M.b, class: "bh-hit" }, g);
      svg("title", {}, g).textContent = `${linkTag(l)} ${l.subject}`;
      g.addEventListener("pointerenter", () => { if (pinnedIdx === null) show(i); });
      g.addEventListener("focus", () => show(i));
      g.addEventListener("click", (ev) => { ev.stopPropagation(); setPin(i); });
      g.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape") { ev.preventDefault(); clearPin(); }
        else if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); setPin(i); }
      });
    }
    s.addEventListener("click", (ev) => { if (!ev.target.closest(".bh-pt")) clearPin(); });
    meas.done();

    // Key row
    const addKey = (cls, text, style = null) => {
      const sp = el("span", { class: "bh-ws-key" }, legend);
      el("span", { class: `bh-swatch ${cls}`, style }, sp);
      sp.append(text);
    };
    addKey("is-line", "Chained (decoder changes solid, A/A hollow)", "border-color:var(--bh-s1)");
    addKey("is-band", "95% band");
    if (abs) addKey("is-hollow", "Master anchor record", "border-color:var(--bh-s1)");
    show(last);

    ciCallout(data, box, T, abs ? runnerNote(fig[0], anc, ax) : null);
    linksTable(data, box, state.tCorpus, T, fig);
  }

  function ciCallout(data, box, T, extra = null) {
    const call = el("div", { class: "bh-callout" }, box);
    el("strong", { text: "Method boundary · Safe default build · " }, call);
    const workers = T === "1"
      ? "At 1 thread, PR #21 switched from par::stream (1 worker + coordinator, ~132 MB RSS) to a fresh whole-output buffer (1 thread, ~553 MB RSS)."
      : T === "all"
        ? "At 2 and 4 requested threads, upigz zcat runs T worker threads plus 1 coordinator/writer thread (bounded streaming, compressed file read upfront). At 1 thread, PR #21 switched to a fresh whole-output buffer."
        : `At ${T} requested threads, upigz zcat runs ${T} worker threads plus 1 coordinator/writer thread (cap = ${+T + 2} chunks in flight; compressed file read upfront).`;
    call.append(`${workers} Each link is head vs base on one GitHub runner in shuffled order; chaining multiplies paired ratios assuming relative changes hold across runners.`);
    if (extra) call.append(` ${extra}`);
  }

  function linksTable(data, root, corpus, T, fig) {
    if (!data.links || !data.links.length) return;
    const d = el("details", { class: "bh-table" }, root);
    el("summary", { text: `Every merge's own paired benchmark (${data.links.length} linked pull requests)` }, d);
    const key = `${corpus}|${T}`;
    const own = (data.changes[key] || {})[fig[0]] || [];
    const chain = ((data.chain.series || {})[key] || {})[fig[0]] || [];
    const t = el("table", {}, el("div", { class: "bh-scroll" }, d));
    const hr = el("tr", {}, el("thead", {}, t));
    for (const h of ["merge", "PR", "source", "runner", "bench", "decoder", `${fig[1]}, ${corpus} ${T}t (95%)`, "chained"]) el("th", { text: h }, hr);
    const tb = el("tbody", {}, t);
    data.links.forEach((l, i) => {
      const tr = el("tr", {}, tb);
      el("a", { href: `${data.repo}/commit/${l.sha}`, text: l.sha.slice(0, 7) }, el("td", {}, tr)).title = l.subject;
      el("a", { href: `${data.repo}/pull/${l.pr}`, text: `#${l.pr}` }, el("td", {}, tr));
      el("td", { text: l.source || "ci" }, tr);
      el("td", { text: l.cpu }, tr);
      el("td", { text: l.bench }, tr);
      el("td", { text: l.decoder ? "changed" : "unchanged (A/A)" }, tr);
      const o = own[i];
      const a = o && pct(o[0] - o[1], fig[2]), b = o && pct(o[0] + o[1], fig[2]);
      el("td", { text: o ? `${fmtPct(pct(o[0], fig[2]))} (${fmtPct(Math.min(a, b))}, ${fmtPct(Math.max(a, b))})` : "–" }, tr);
      el("td", { text: chain[i] ? fmtPct(pct(chain[i][0], fig[2])) : "–" }, tr);
    });
    if (data.gaps && data.gaps.length) {
      el("p", { text: `Decoder changes with no link (chain breaks at each): ${data.gaps.map((g) => (g.pr ? `#${g.pr}` : g.sha.slice(0, 7))).join(", ")}.` }, d);
    }
  }

  // Absolute figures view: strictly one runner CPU model per chart
  function renderAbsoluteView(data, box, submenu, change) {
    const meta = data.classes_meta || [];
    const recsByCpu = {};
    for (const s of data.series) for (const l of s.lines) for (const p of l.points) {
      const cpu = (meta[l.class] || {}).cpu;
      if (cpu) (recsByCpu[cpu] = recsByCpu[cpu] || new Set()).add(p.c);
    }
    const cpus = Object.keys(recsByCpu).sort((a, b) => recsByCpu[b].size - recsByCpu[a].size);
    if (state.absCpu !== "all" && !cpus.includes(state.absCpu)) {
      state.absCpu = data.default_cpu && cpus.includes(data.default_cpu) ? data.default_cpu : cpus[0];
    }
    if (!ABS_METRICS.some((m) => m[0] === state.absMetric)) state.absMetric = "mb_s";
    const threads = [...new Set(data.series.map((s) => String(s.threads)))].sort((a, b) => a - b);
    const tOpts = [["all", "All threads"], ...threads.map((t) => [t, `${t} thread${t === "1" ? "" : "s"}`])];
    if (!tOpts.some(([v]) => v === String(state.absThreads))) state.absThreads = "all";

    const rOpts = [...cpus.map((c) => [c, `${c} (${recsByCpu[c].size})`])];
    if (cpus.length > 1) rOpts.push(["all", "All runners (separate)"]);

    makeRadiogroup(submenu, "Runner", rOpts, state.absCpu, (v, id) => change(() => { state.absCpu = v; }, id), { prefix: "abs-runner" });
    makeRadiogroup(submenu, "Figure", ABS_METRICS.map(([k, l]) => [k, l]), state.absMetric, (v, id) => change(() => { state.absMetric = v; }, id), { prefix: "abs-fig" });
    makeRadiogroup(submenu, "Threads", tOpts, state.absThreads, (v, id) => change(() => { state.absThreads = v; }, id), { prefix: "abs-threads" });

    const metric = ABS_METRICS.find((m) => m[0] === state.absMetric);
    const [mKey, mLabel, mUnit, mFmt, mShort] = metric;
    const selectedThreads = state.absThreads === "all" ? threads : [String(state.absThreads)];

    const buildRunnerPanel = (cpu, targetBox, compact = false) => {
      const commitSet = new Set();
      const byT = new Map();
      for (const sr of data.series) {
        const t = String(sr.threads);
        if (!selectedThreads.includes(t)) continue;
        for (const line of sr.lines) {
          if ((meta[line.class] || {}).cpu !== cpu) continue;
          for (const p of line.points) {
            if (!p[mKey]) continue;
            commitSet.add(p.c);
            const arr = byT.get(t) || [];
            arr.push({ ...p, cls: line.class, content: line.content, corpus: sr.corpus });
            byT.set(t, arr);
          }
        }
      }
      const cList = [...commitSet].sort((a, b) => a - b);
      const colors = rampColors(targetBox, selectedThreads.length);
      if (compact) {
        const h = el("h3", { class: "bh-runner-title" }, targetBox);
        el("span", { text: `${cpu} · ${cList.length} commit${cList.length === 1 ? "" : "s"}` }, h);
        el("span", { class: "bh-badge bh-badge-cloud", text: "GitHub runner" }, h);
        el("span", { class: "bh-badge bh-badge-safe", text: "Safe build" }, h);
      } else {
        const lead = el("p", { class: "bh-hero-focus" }, targetBox);
        const latestC = cList[cList.length - 1];
        const cm = data.commits[latestC];
        const latestVals = selectedThreads.map((t) => {
          const hit = (byT.get(t) || []).find((p) => p.c === latestC);
          return hit ? `${t}t ${mFmt(hit[mKey][0])}` : null;
        }).filter(Boolean).join(" · ");
        el("strong", { text: `${mLabel} on ${cpu} (${cList.length} records, safe default build): ` }, lead);
        lead.append(`${latestVals} ${mShort} at ${cm.pr ? `#${cm.pr}` : cm.sha.slice(0, 7)} (${cm.sha.slice(0, 7)}). `);
        lead.append(mKey === "mb_s" ? "Up is faster." : mKey === "rss_mb" ? "Down is less memory." : "Down is faster.");
      }

      const seriesList = selectedThreads.map((t, j) => {
        const map = new Map((byT.get(t) || []).map((p) => [p.c, p]));
        return {
          key: t,
          label: t === "1" ? "1 thread" : `${t} threads (streaming)`,
          shortLabel: `${t}t`,
          color: colors[j],
          points: cList.map((c) => {
            const p = map.get(c);
            if (!p) return null;
            const cm = data.commits[c];
            const [m, h] = p[mKey];
            const lbl = cm.pr ? `#${cm.pr}` : cm.sha.slice(0, 7);
            const modeStr = t === "1" ? (cm.pr >= 21 ? " · fresh buffer" : " · streaming") : " · streaming";
            return {
              x: c,
              label: lbl,
              y: m,
              lo: Math.max(0, m - h),
              hi: m + h,
              text: `${mFmt(m)} ± ${mFmt(h)} ${mShort} (95%, ${p.n} rounds) · ${cm.date.slice(0, 10)} · bench ${cm.bench}${modeStr}${p.same_bytes ? "" : " · BYTES DIFFER"}`,
              aria: `${cpu}, ${t} threads, ${lbl}: ${mFmt(m)} ${mShort}`,
              attrs: { "data-cpu": cpu, "data-sha": cm.sha.slice(0, 7), "data-pr": cm.pr || "" },
            };
          }),
        };
      });

      const anns = [];
      const c21 = cList.find((c) => data.commits[c].pr === 21);
      if (c21 !== undefined && selectedThreads.includes("1")) {
        anns.push({ xKey: c21, label: "#21: 1t → fresh buffer", shortLabel: "#21 1t" });
      }
      overlayChart(targetBox, {
        xTicks: cList.map((c) => ({ key: c, label: data.commits[c].pr ? `#${data.commits[c].pr}` : data.commits[c].sha.slice(0, 7) })),
        xLabel: `${cpu} recorded master commits`,
        yUnit: mUnit,
        shortUnit: mShort,
        fmtY: mFmt,
        yMinZero: mKey === "mb_s",
        seriesList,
        ariaLabel: `${mLabel} on ${cpu} across master commits`,
        annotations: anns,
        uidPrefix: `abs-${cpu.replace(/[^a-z0-9]/gi, "")}`,
      });
    };

    if (state.absCpu === "all") {
      const lead = el("p", { class: "bh-hero-focus" }, box);
      el("strong", { text: `${mLabel}, ${cpus.length} runner CPU models kept on separate axes: ` }, lead);
      lead.append("cloud runner models differ in clock and core generation, so they are shown side by side without sharing a scale.");
      const grid = el("div", { class: "bh-runner-grid" }, box);
      for (const cpu of cpus) {
        const card = el("div", { class: "bh-runner-card" }, grid);
        buildRunnerPanel(cpu, card, true);
      }
    } else {
      buildRunnerPanel(state.absCpu, box, false);
    }

    const call = el("div", { class: "bh-callout" }, box);
    el("strong", { text: "Runner isolation · " }, call);
    call.append("Each chart includes only one runner CPU model, bench meaning major, and corpus SHA-256. EPYC 9V74 holds backfilled merges #10–#20 (1t streaming, ~132 MB peak RSS); EPYC 7763 holds #21–#22 (1t fresh whole-output buffer, ~553 MB RSS; 2t/4t bounded streaming, 189–261 MB RSS). These cloud-runner figures are a trend, not a ranking.");

    absTable(data, metric, box, state.absCpu, selectedThreads);
    el("p", { class: "bh-generated", text: `${data.commits.length} master commits recorded; data generated ${data.generated}.` }, box);
  }

  function absTable(data, metric, root, cpuFilter, selectedThreads) {
    const [key, label, unit, fmt] = metric;
    const meta = data.classes_meta || [];
    const d = el("details", { class: "bh-table" }, root);
    el("summary", { text: `Every recorded master point (${label}, ${unit})` }, d);
    const t = el("table", {}, el("div", { class: "bh-scroll" }, d));
    const hr = el("tr", {}, el("thead", {}, t));
    for (const h of ["corpus", "threads", "commit", "date", "runner", `${label} (${unit})`, "± 95%", "rounds"]) el("th", { text: h }, hr);
    const tb = el("tbody", {}, t);
    for (const s of data.series) {
      if (!selectedThreads.includes(String(s.threads))) continue;
      for (const l of s.lines) {
        const cpu = (meta[l.class] || {}).cpu || "";
        if (cpuFilter !== "all" && cpu !== cpuFilter) continue;
        for (const p of l.points) {
          if (!p[key]) continue;
          const cm = data.commits[p.c];
          const tr = el("tr", {}, tb);
          el("td", { text: s.corpus }, tr);
          el("td", { text: s.threads }, tr);
          el("a", { href: `${data.repo}/commit/${cm.sha}`, text: cm.sha.slice(0, 7) }, el("td", {}, tr)).title = cm.subject;
          el("td", { text: cm.date.slice(0, 10) }, tr);
          el("td", { text: cpu || data.classes[l.class] }, tr);
          el("td", { text: fmt(p[key][0]) }, tr);
          el("td", { text: fmt(p[key][1]) }, tr);
          el("td", { text: p.n }, tr);
        }
      }
    }
  }

  // Physical i9-10900K qualification tab: strictly verified physical_i9 runs only
  const isVerifiedI9 = (r) => r && r.valid === true && r.host_class === "physical_i9"
    && !["model_forecast", "cost_model", "dry_run", "cloud_dry_run", "estimate"].includes(String(r.kind || "").toLowerCase());

  const i9OutcomeBadge = (outcome) => {
    const o = String(outcome || "").toUpperCase();
    if (o === "VALID_PASS" || o === "PASS") return "bh-badge-safe";
    if (o === "INVALID") return "bh-badge-invalid";
    return "bh-badge-refused";
  };

  function renderI9AttemptsAndTracks(iq, box) {
    if ((iq.attempts || []).length) {
      const h = el("h3", { class: "bh-runner-title", text: "Archived workstation attempts" }, box);
      const anyValid = iq.attempts.some((a) => String(a.outcome || "").toUpperCase() === "VALID_PASS");
      el("span", {
        class: `bh-badge ${anyValid ? "bh-badge-safe" : "bh-badge-refused"}`,
        text: anyValid ? "All outcomes preserved" : "No timing produced",
      }, h);
      const tbl = el("table", { class: "bh-meta-table" }, el("div", { class: "bh-scroll" }, box));
      const hr = el("tr", {}, el("thead", {}, tbl));
      for (const col of ["Attempt", "Date", "Outcome", "Commit", "Receipt / SHA-256", "Reason", "Links"]) el("th", { text: col }, hr);
      const tb = el("tbody", {}, tbl);
      for (const a of iq.attempts) {
        const tr = el("tr", {}, tb);
        el("td", { class: "bh-nowrap", text: a.id || a.recipe }, tr);
        el("td", { class: "bh-nowrap", text: a.date || "–" }, tr);
        const ot = el("td", { class: "bh-nowrap" }, tr);
        el("span", { class: `bh-badge ${i9OutcomeBadge(a.outcome)}`, text: a.outcome || "REFUSED" }, ot);
        el("td", { class: "bh-nowrap", text: a.head ? a.head.slice(0, 7) : "–", title: a.head || "" }, tr);
        const rc = el("td", { class: "bh-nowrap" }, tr);
        if (a.evidence_commit || a.sha256) {
          const ev = a.evidence_commit ? a.evidence_commit.slice(0, 8) : "–";
          const dg = a.sha256 ? a.sha256.slice(0, 12) : "–";
          const span = el("code", { text: `${ev} · ${dg}…` }, rc);
          if (a.sha256) span.title = `evidence ${a.evidence_commit || ""} sha256 ${a.sha256}`;
        } else {
          rc.textContent = "–";
        }
        el("td", { text: a.reason || "–" }, tr);
        const lk = el("td", { class: "bh-nowrap" }, tr);
        const parts = [];
        if (a.bundle_url) parts.push([a.bundle_url, "evidence"]);
        if (a.registration_url) parts.push([a.registration_url, "registration"]);
        if (a.journal_url) parts.push([a.journal_url, "journal"]);
        parts.forEach(([href, txt], i) => {
          if (i) lk.append(" · ");
          el("a", { href, text: txt }, lk);
        });
      }
    }

    if ((iq.tracks || []).length) {
      el("h3", { class: "bh-runner-title", text: "Qualification contracts & current queue" }, box);
      const tbl = el("table", { class: "bh-meta-table" }, el("div", { class: "bh-scroll" }, box));
      const hr = el("tr", {}, el("thead", {}, tbl));
      for (const col of ["Track", "Status", "Output / timing contract", "Builds", "Threads"]) el("th", { text: col }, hr);
      const tb = el("tbody", {}, tbl);
      for (const t of iq.tracks) {
        const tr = el("tr", {}, tb);
        const nt = el("td", { class: "bh-nowrap" }, tr);
        if (t.registration_url) el("a", { href: t.registration_url, text: t.name }, nt);
        else nt.textContent = t.name;
        const stTd = el("td", { class: "bh-nowrap" }, tr);
        if (String(t.status || "").toLowerCase().startsWith("running")) {
          el("span", { class: "bh-badge bh-badge-running", text: t.status }, stTd);
          if (t.started_utc) stTd.append(el("div", { text: `started ${t.started_utc}` }));
        } else {
          stTd.textContent = t.status;
        }
        const om = el("td", { text: t.output_mode }, tr);
        if (t.note) om.append(` ${t.note}`);
        el("td", { text: (t.builds || []).join("; ") }, tr);
        el("td", { class: "bh-nowrap", text: (t.threads || []).join(", ") }, tr);
      }
    }
  }

  function renderI9CellTable(run, track, backing, box) {
    const d = el("details", { class: "bh-table" }, box);
    el("summary", {
      text: `All cells: ${track.label || track.id} · ${backing} (${Object.keys(track.workloads || {}).length} corpora × 4 thread counts)`,
    }, d);
    const t = el("table", {}, el("div", { class: "bh-scroll" }, d));
    const hr = el("tr", {}, el("thead", {}, t));
    for (const h of ["corpus", "threads", "M3a GB/s", "M0 GB/s", "M1 GB/s", "M0 master", "M3a / M0 (95% CI)", "A/A (95% CI)", "M3a p50 / p95 / p99 ms", "M3a CV", "notes"]) {
      el("th", { text: h }, hr);
    }
    const tb = el("tbody", {}, t);
    for (const [corpus, wl] of Object.entries(track.workloads || {})) {
      const comps = (wl.comparisons || {})[backing] || {};
      const byArm = new Map();
      for (const sr of wl.series || []) {
        if (sr.backing !== backing) continue;
        byArm.set(sr.arm, new Map((sr.points || []).map((p) => [String(p.requested_threads), p])));
      }
      const ts = [...new Set([...Object.keys(comps), ...([...byArm.values()].flatMap((m) => [...m.keys()]))])].sort((a, b) => Number(a) - Number(b));
      for (const tn of ts) {
        const tr = el("tr", {}, tb);
        const m3a = byArm.get("m3a_lin_composed")?.get(tn);
        const m0 = byArm.get("m0_branchless_composed")?.get(tn);
        const m1 = byArm.get("m1_lin_composed")?.get(tn);
        const mast = byArm.get("m0_master")?.get(tn);
        const c = comps[tn];
        el("td", { class: "bh-nowrap", text: corpus }, tr);
        el("td", { class: "bh-nowrap", text: `${tn}T` }, tr);
        el("td", { class: "bh-nowrap", text: m3a ? m3a.gbps.toFixed(2) : "–" }, tr);
        el("td", { class: "bh-nowrap", text: m0 ? m0.gbps.toFixed(2) : "–" }, tr);
        el("td", { class: "bh-nowrap", text: m1 ? m1.gbps.toFixed(2) : "–" }, tr);
        el("td", { class: "bh-nowrap", text: mast ? mast.gbps.toFixed(2) : "–" }, tr);
        el("td", { class: "bh-nowrap", text: c?.m3a_vs_m0 ? `${c.m3a_vs_m0[0].toFixed(3)} [${c.m3a_vs_m0[1].toFixed(3)}, ${c.m3a_vs_m0[2].toFixed(3)}]` : "–" }, tr);
        el("td", { class: "bh-nowrap", text: c?.aa ? `${c.aa[0].toFixed(3)} [${c.aa[1].toFixed(3)}, ${c.aa[2].toFixed(3)}]` : "–" }, tr);
        el("td", { class: "bh-nowrap", text: m3a?.p50_ms !== undefined ? `${m3a.p50_ms.toFixed(1)} / ${m3a.p95_ms.toFixed(1)} / ${m3a.p99_ms.toFixed(1)}` : "–" }, tr);
        el("td", { class: "bh-nowrap", text: m3a?.cv !== undefined ? `${(m3a.cv * 100).toFixed(1)}%` : "–" }, tr);
        const notes = el("td", {}, tr);
        const tags = [];
        if (c?.variable_all) tags.push(c.variable_late ? "variable (early & late)" : "variable (mostly warm-up)");
        if (c?.clock_caveat) tags.push("clock dip");
        if (c?.madv_over_1_5x) tags.push("madv > 1.5×");
        if (m1 && m3a && m1.gbps > m3a.gbps * 1.005) tags.push("M1 faster");
        if (tags.length) {
          tags.forEach((tg, i) => {
            if (i) notes.append(" ");
            el("span", { class: "bh-var-tag", text: tg }, notes);
          });
        } else {
          notes.textContent = "–";
        }
      }
    }
  }

  function renderI9View(data, box, submenu, change) {
    const iq = data.i9_qualification || { status: "pending", machine: "Intel Core i9-10900K", attempts: [], tracks: [], runs: [] };
    const verified = (iq.runs || []).filter(isVerifiedI9);
    el("span", { class: "bh-single-pill", text: iq.machine || "Intel Core i9-10900K" }, submenu);

    if (!verified.length) {
      const lead = el("p", { class: "bh-hero-focus" }, box);
      el("span", { class: "bh-badge bh-badge-pending", text: "Pending physical data" }, lead);
      lead.append(" ");
      el("strong", { text: "No verified physical i9-10900K measurements exist yet." }, lead);

      const call = el("div", { class: "bh-callout bh-screen-callout" }, box);
      el("strong", { text: "Strict evidence gate · " }, call);
      call.append("This view accepts only valid, SHA-256-verified runs executed on the physical i9-10900K workstation. GitHub Actions runners, the 4-vCPU cloud research VM, cloud VM dry runs, and W3/W5 analytical cost-model forecasts are excluded and never plotted as results (RULES C5). No release scaling curves exist because upigz has no releases yet.");

      renderI9AttemptsAndTracks(iq, box);

      const cards = el("div", { class: "bh-status-grid" }, box);
      for (const [title, body] of [
        ["Streaming vs fresh output", "Track B measures bounded-memory streaming zcat (call_ms). Track A measures fresh whole-output allocation (call_ms and drop_inc_ms across calloc_4k, madv_hugepage, map_hugetlb)."],
        ["Safe vs unchecked builds", "The safe Rust build (#![forbid(unsafe_code)] in qualification; default cargo build --release) decides defaults; unchecked builds are reported separately when run."],
        ["Requested vs active workers", "Labels record both requested threads (e.g. 10 physical cores / 20 SMT threads) and active worker count (e.g. T workers + 1 coordinator in streaming mode)."],
        ["Single-member vs other workloads", "Single-member Wikidata/zbMATH dumps are kept strictly separate from multi-member archives (source/binary tar, BGZF, m1M)."],
      ]) {
        const card = el("div", { class: "bh-status-card" }, cards);
        el("h3", { text: title }, card);
        el("p", { text: body }, card);
      }
      return;
    }

    // Verified physical i9 runs exist: separate streaming, fresh call, and fresh drop_inc views
    const tracks = [...new Set(verified.flatMap((r) => (r.tracks || []).map((t) => t.id)))];
    if (!tracks.includes(state.i9Track)) state.i9Track = tracks[0];
    const trackLabelOf = (id) => {
      const hit = verified.flatMap((r) => r.tracks || []).find((t) => t.id === id);
      if (hit?.label) return hit.label;
      if (id === "stream") return "Streaming (call_ms)";
      if (id === "fresh_call") return "Fresh output (call_ms)";
      if (id === "fresh_drop") return "Fresh output (drop_inc_ms)";
      if (id === "fresh") return "Fresh output";
      return id;
    };
    makeRadiogroup(submenu, "Measurement", tracks.map((id) => [id, trackLabelOf(id)]), state.i9Track, (v, id) => change(() => { state.i9Track = v; }, id), { prefix: "i9-track" });

    const trackItems = verified.flatMap((r) => (r.tracks || []).filter((t) => t.id === state.i9Track).map((t) => ({ run: r, track: t })));
    const workloads = [...new Set(trackItems.flatMap((x) => Object.keys(x.track.workloads || {})))];
    if (!workloads.includes(state.i9Workload)) state.i9Workload = workloads[0];
    makeRadiogroup(submenu, "Workload", workloads.map((w) => [w, w]), state.i9Workload, (v, id) => change(() => { state.i9Workload = v; }, id), { prefix: "i9-workload" });

    const wItems = trackItems.map((x) => ({ run: x.run, track: x.track, wl: x.track.workloads?.[state.i9Workload] })).filter((x) => x.wl);
    const seriesAll = wItems.flatMap((x) => (x.wl.series || []).map((sr) => ({ run: x.run, track: x.track, wl: x.wl, sr })));
    const backings = [...new Set(seriesAll.map((x) => x.sr.backing).filter(Boolean))];
    if (backings.length && !backings.includes(state.i9Backing)) state.i9Backing = backings[0];
    if (backings.length > 1) {
      makeRadiogroup(submenu, "Backing", backings.map((b) => [b, b]), state.i9Backing, (v, id) => change(() => { state.i9Backing = v; }, id), { prefix: "i9-backing" });
    } else if (backings.length === 1) {
      state.i9Backing = backings[0];
      el("span", { class: "bh-single-pill", text: backings[0] === "stream_bounded" ? "stream_bounded (reused scratch)" : backings[0] }, submenu);
    }

    const builds = [...new Set(seriesAll.map((x) => x.sr.build).filter(Boolean))];
    if (builds.length > 1) {
      makeRadiogroup(submenu, "Build", [["all", "All builds"], ...builds.map((b) => [b, b])], state.i9Build, (v, id) => change(() => { state.i9Build = v; }, id), { prefix: "i9-build" });
    } else {
      state.i9Build = "all";
    }

    const activeBacking = backings.length ? state.i9Backing : null;
    const compMap = activeBacking ? (wItems[0]?.wl?.comparisons?.[activeBacking] || {}) : {};
    const hasComparisons = Object.keys(compMap).length > 0;
    if (!hasComparisons || !["gbps", "ratio"].includes(state.i9Metric)) state.i9Metric = "gbps";
    if (hasComparisons) {
      makeRadiogroup(submenu, "Figure", [
        ["gbps", "Throughput (GB/s)"],
        ["ratio", "M3a / M0 time ratio"],
      ], state.i9Metric, (v, id) => change(() => { state.i9Metric = v; }, id), { prefix: "i9-metric" });
    }

    const filtered = seriesAll.filter(({ sr }) =>
      (!activeBacking || sr.backing === activeBacking)
      && (state.i9Build === "all" || sr.build === state.i9Build));
    const activeRun = wItems[0]?.run || verified[0];
    const activeTrack = wItems[0]?.track;
    const activeWl = wItems[0]?.wl;

    // Status badges and exact receipt strip
    const lead = el("p", { class: "bh-hero-focus" }, box);
    el("span", { class: "bh-badge bh-badge-safe", text: `${activeRun.verdict || "VALID_PASS"} · single layout` }, lead);
    if (activeRun.limitations?.variability) {
      lead.append(" ");
      el("span", { class: "bh-badge bh-badge-pending", text: `${activeRun.limitations.variability.all_count}/${activeRun.limitations.variability.total_cells} cells variable` }, lead);
    }
    const runningTrack = (iq.tracks || []).find((t) => String(t.status || "").toLowerCase().startsWith("running"));
    if (runningTrack) {
      lead.append(" ");
      el("span", { class: "bh-badge bh-badge-running", text: "#30 running · not a result" }, lead);
    }
    lead.append(" ");
    el("strong", { text: `${trackLabelOf(state.i9Track)} · ${activeWl?.workload_class || state.i9Workload}` }, lead);
    lead.append(state.i9Metric === "ratio" ? " — paired M3a / M0 time ratio (below 1.00 is faster)." : " — decoded bytes over mean time (up is faster).");

    if (activeRun.bundle_sha256 || activeRun.validity) {
      const rec = el("div", { class: "bh-receipt" }, box);
      el("strong", { text: "Exact receipt: " }, rec);
      el("code", { text: activeRun.id }, rec);
      if (activeRun.evidence_commit) {
        rec.append(" · evidence ");
        el("code", { text: activeRun.evidence_commit.slice(0, 8), title: activeRun.evidence_commit }, rec);
      }
      if (activeRun.bundle_sha256) {
        rec.append(" · sha256 ");
        el("code", { text: `${activeRun.bundle_sha256.slice(0, 16)}…`, title: activeRun.bundle_sha256 }, rec);
      }
      if (activeRun.candidate) {
        rec.append(` · candidate ${activeRun.candidate.slice(0, 8)} vs ${activeRun.control_arm || "m0"}`);
      }
      if (activeRun.validity) {
        const v = activeRun.validity;
        rec.append(` · A/A ${v.aa_pass}/${v.aa_total} [${v.aa_ci_low_min.toFixed(3)}, ${v.aa_ci_high_max.toFixed(3)}] · exact ${v.adversarial_pass}/${v.adversarial_total} · max ${v.package_c_max} °C · ${v.throttles} throttles`);
      }
      const rLinks = [];
      if (activeRun.bundle_url) rLinks.push([activeRun.bundle_url, "evidence"]);
      if (activeRun.registration_url) rLinks.push([activeRun.registration_url, "registration"]);
      if (activeRun.journal_url) rLinks.push([activeRun.journal_url, "journal"]);
      if (rLinks.length) {
        rec.append(" · ");
        rLinks.forEach(([href, txt], i) => {
          if (i) rec.append(" · ");
          el("a", { href, text: txt }, rec);
        });
      }
    }

    const threadNums = [...new Set(filtered.flatMap(({ sr }) => (sr.points || []).map((p) => Number(p.requested_threads))))].sort((a, b) => a - b);
    const anns = [];
    if (state.i9Workload === "source" && threadNums.includes(4)) {
      anns.push({ xKey: 4, label: "4T: clock dip (ratios hold)", shortLabel: "4T clock dip" });
    }
    const varTs = threadNums.filter((t) => compMap[String(t)]?.variable_all);
    if (varTs.length) {
      const vt = varTs[0];
      anns.push({ xKey: vt, label: varTs.length === 1 ? `${vt}T: M3a variable` : `variable: ${varTs.join("/")}T`, shortLabel: `var ${varTs.join("/")}T` });
    }

    if (state.i9Metric === "ratio" && hasComparisons) {
      const ratioSeries = [
        {
          key: "m3a_vs_m0",
          label: "M3a / M0 (95% CI)",
          shortLabel: "M3a / M0",
          color: "var(--bh-s1)",
          points: threadNums.map((t) => {
            const c = compMap[String(t)];
            if (!c?.m3a_vs_m0) return null;
            const [gm, lo, hi] = c.m3a_vs_m0;
            const flags = [
              c.variable_all ? (c.variable_late ? "VARIABLE (persists)" : "VARIABLE (mostly warm-up)") : null,
              c.clock_caveat ? "clock blind spot (paired ratio holds)" : null,
              c.madv_over_1_5x ? "madv_hugepage > 1.5× rule" : null,
            ].filter(Boolean).join(" · ");
            return {
              x: t,
              label: `${t}T requested`,
              y: gm,
              lo,
              hi,
              text: `${gm.toFixed(3)}× [${lo.toFixed(3)}, ${hi.toFixed(3)}] (${c.n_starts} starts${c.verdict ? `, ${c.verdict}` : ""})${flags ? ` · ${flags}` : ""}`,
              aria: `M3a / M0 at ${t} requested threads: ${gm.toFixed(3)}`,
            };
          }),
        },
        {
          key: "aa",
          label: "A/A control (95% CI)",
          shortLabel: "A/A",
          color: "var(--bh-s3)",
          points: threadNums.map((t) => {
            const c = compMap[String(t)];
            if (!c?.aa) return null;
            const [gm, lo, hi] = c.aa;
            return {
              x: t,
              label: `${t}T requested`,
              y: gm,
              lo,
              hi,
              text: `A/A ${gm.toFixed(3)}× [${lo.toFixed(3)}, ${hi.toFixed(3)}] (${c.n_starts} starts; gate [0.95, 1.05])`,
              aria: `A/A at ${t} requested threads: ${gm.toFixed(3)}`,
            };
          }),
        },
      ];
      overlayChart(box, {
        xTicks: threadNums.map((t) => ({ key: t, label: `${t}T` })),
        xLabel: "Requested threads (unpinned; scheduler places workers)",
        yUnit: "time ratio vs M0 (below 1.00 is faster)",
        shortUnit: "ratio vs M0 (<1 faster)",
        fmtY: (v) => `${v.toFixed(2)}×`,
        yMinZero: false,
        refLine: 1.0,
        discrete: threadNums.length <= 4,
        annotations: anns,
        seriesList: ratioSeries,
        ariaLabel: `Physical i9-10900K paired M3a / M0 ratio for ${trackLabelOf(state.i9Track)} on ${state.i9Workload}`,
        uidPrefix: "i9-rat",
      });
    } else {
      const armColor = {
        candidate: "var(--bh-s1)",
        control: "var(--bh-s3)",
        reference: "var(--bh-s4)",
        baseline: "var(--bh-ink-2)",
      };
      const fallbackColors = rampColors(box, filtered.length);
      overlayChart(box, {
        xTicks: threadNums.map((t) => ({ key: t, label: `${t}T` })),
        xLabel: "Requested threads (unpinned; scheduler places workers)",
        yUnit: "GB/s (physical i9-10900K, single layout)",
        shortUnit: "GB/s (i9, 1 layout)",
        fmtY: (v) => v.toFixed(2),
        yMinZero: true,
        discrete: threadNums.length <= 4,
        annotations: anns,
        seriesList: filtered.map(({ run, sr }, j) => {
          const byT = new Map((sr.points || []).map((p) => [Number(p.requested_threads), p]));
          const skey = run.id === "i9-qual-overnight/20261227T013206Z" ? sr.arm : `${run.id}:${sr.arm}:${sr.build || ""}`;
          return {
            key: skey,
            label: sr.label || `${sr.arm}${sr.build ? ` (${sr.build})` : ""}`,
            shortLabel: sr.label || sr.arm,
            color: armColor[sr.role] || fallbackColors[j],
            points: threadNums.map((t) => {
              const p = byT.get(t);
              if (!p) return null;
              const c = compMap[String(t)];
              const parts = [`${p.gbps.toFixed(2)} GB/s`];
              if (p.active_workers !== undefined) parts.push(`${p.active_workers} active workers`);
              if (p.p50_ms !== undefined) parts.push(`p50 ${p.p50_ms.toFixed(1)} / p95 ${p.p95_ms.toFixed(1)} / p99 ${p.p99_ms.toFixed(1)} ms`);
              if (p.cv !== undefined) parts.push(`CV ${(p.cv * 100).toFixed(1)}%`);
              if (sr.role === "candidate" && c?.m3a_vs_m0) parts.push(`M3a/M0 ${c.m3a_vs_m0[0].toFixed(3)} [${c.m3a_vs_m0[1].toFixed(3)}, ${c.m3a_vs_m0[2].toFixed(3)}]`);
              if (p.variable) parts.push(p.variable_late ? "VARIABLE (persists)" : "VARIABLE (mostly warm-up)");
              if (p.clock_caveat) parts.push("clock dip: absolute GB/s understated");
              if (c?.madv_over_1_5x) parts.push("madv_hugepage > 1.5× rule");
              if (sr.build) parts.push(`${sr.build} build`);
              if (sr.backing) parts.push(sr.backing);
              return {
                x: t,
                label: `${t}T requested`,
                y: p.gbps,
                lo: p.lo ?? p.gbps,
                hi: p.hi ?? p.gbps,
                text: parts.join(" · "),
                aria: `${sr.label || sr.arm} at ${t} requested threads: ${p.gbps.toFixed(2)} GB/s`,
              };
            }),
          };
        }),
        ariaLabel: `Verified physical i9-10900K ${trackLabelOf(state.i9Track)} throughput on ${state.i9Workload}`,
        uidPrefix: "i9-ovl",
      });
    }

    // Limitations and running #30 callout
    if (activeRun.limitations) {
      const lim = activeRun.limitations;
      const call = el("div", { class: "bh-callout bh-screen-callout" }, box);
      el("strong", { text: "Limitations & caveats · " }, call);
      call.append(`Variability persists in ${lim.variability.all_count}/${lim.variability.total_cells} cells (${lim.variability.late_count} late): fresh wd-64 at 10T/20T shows a ~1-in-5 slow decode (24–27% tail; drops to 5.3% one-a-core and 5.8%/3.1% quarter-chunks), while streaming wd-64 (4T/10T/20T) and binary (10T) are mostly warm-up. `);
      call.append(`${lim.single_layout} `);
      call.append(`${lim.clock_blind_spot} `);
      if ((lim.madv_hugepage_over_1_5x || []).length) {
        call.append(`madv_hugepage exceeds the 1.5× rule in ${lim.madv_hugepage_over_1_5x.join(" and ")}. `);
      }
      if (runningTrack) {
        el("strong", { text: `Running now (not a result): ` }, call);
        call.append(`${runningTrack.name} started ${runningTrack.started_utc} at ${runningTrack.head.slice(0, 8)} — ${runningTrack.note}`);
      }
    }

    if (activeTrack && activeBacking && activeRun.bundle_sha256) {
      renderI9CellTable(activeRun, activeTrack, activeBacking, box);
    }
    renderI9AttemptsAndTracks(iq, box);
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
    if (!threadsAll.includes(String(state.cmpThreads))) state.cmpThreads = threadsAll.includes("1") ? "1" : threadsAll[threadsAll.length - 1];
    if (!CMP_METRICS.some((m) => m[0] === state.cmpMetric)) state.cmpMetric = "wall";
    const metric = CMP_METRICS.find((m) => m[0] === state.cmpMetric);
    const T = String(state.cmpThreads);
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
    makeRadiogroup(submenu, "Figure", CMP_METRICS.map(([k, l]) => [k, l]), state.cmpMetric, (v, id) => change(() => { state.cmpMetric = v; cmpFocus.pinned = null; }, id), { prefix: "cmp-metric" });
    makeRadiogroup(submenu, "Threads", threadsAll.map((t) => [t, `${t} thread${t === "1" ? "" : "s"}`]), T, (v, id) => change(() => { state.cmpThreads = v; cmpFocus.pinned = null; }, id), { prefix: "cmp-threads" });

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
    const lDir = `← alt ${state.cmpMetric === "rss" ? "leaner" : "faster"}`;
    const rDir = `upigz ${state.cmpMetric === "rss" ? "leaner" : "faster"} →`;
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
          "data-metric": state.cmpMetric,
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
      btn.addEventListener("click", () => change(() => { state.cmpThreads = "1"; cmpFocus.pinned = null; }, "cmp-threads-0"));
    }

    const metaCall = el("div", { class: "bh-callout bh-screen-callout" }, box);
    el("strong", { text: "Runner snapshot, not a ranking · " }, metaCall);
    const modeDesc = (d.output_mode_by_threads || {})[T] || "";
    metaCall.append(`upigz runs its safe default build on single-member wd-256 (${modeDesc}). pigz decodes on 1 thread with I/O and CRC helper threads. rapidgzip 0.16.2 --verify checks CRC of decoded output but exits 0 on truncated input (see the truncation journal).`);

    meas.done();
    paint();
  }

  // =========================================================================
  // 3. RESEARCH HOST EXPLORER (#research-hero on benchmarks/index.md)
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
    ], state.resStudy, (v, id) => change(() => { state.resStudy = v; resFocus.pinned = null; }, id), { bare: true, prefix: "res-study" });
    const submenu = el("div", { class: "bh-submenu" }, head);

    const isParallel = state.resStudy === "parallel";
    if (isParallel) {
      const raceOpts = [
        ["safe", "Wikidata 1.34 GB · safe vs unchecked"],
        ["sweep", "Wikidata 1.34 GB · thread sweep (unchecked)"],
      ];
      if (d.zbmath) raceOpts.push(["zbmath", "zbMATH 10.77 GB · safe vs unchecked"]);
      if (!raceOpts.some(([v]) => v === state.resRace)) state.resRace = "safe";
      makeRadiogroup(submenu, "Race", raceOpts, state.resRace, (v, id) => change(() => { state.resRace = v; resFocus.pinned = null; }, id), { prefix: "res-race" });
      makeRadiogroup(submenu, "Metric", [
        ["ratio", "Time ratio vs rapidgzip -P4"],
        ["gbps", "Throughput (GB/s)"],
      ], state.resMetric, (v, id) => change(() => { state.resMetric = v; }, id), { prefix: "res-metric" });

      const dataset = state.resRace === "safe" ? d.parallel_safe : state.resRace === "zbmath" ? d.zbmath : d.parallel;
      const orderMap = {
        safe: ["upigz-P4-safe", "upigz-P4-unchecked", "rapidgzip-P4"],
        sweep: ["upigz-P4-1M", "upigz-P4-2M", "upigz-P3-2M", "rapidgzip-P4-verify", "rapidgzip-P4", "igzip-1t", "upigz-P2-2M"],
        zbmath: ["upigz-P4", "upigz-unchecked-P4", "igzip-1t", "rapidgzip-P1", "rapidgzip-P4"],
      };
      const armColor = (a) => {
        if (a.includes("safe") || (state.resRace === "zbmath" && a === "upigz-P4")) return "var(--bh-safe)";
        if (a.startsWith("upigz")) return "var(--bh-unchecked)";
        if (a.startsWith("rapidgzip")) return "var(--bh-s1)";
        return "var(--bh-s4)";
      };
      const armLabel = (a) => {
        if (state.resRace === "zbmath" && a === "upigz-P4") return "upigz -P4 (safe)";
        if (state.resRace === "zbmath" && a === "upigz-unchecked-P4") return "upigz -P4 (unchecked)";
        if (a === "upigz-P4-safe") return "upigz -P4 (safe)";
        if (a === "upigz-P4-unchecked") return "upigz -P4 (unchecked)";
        if (state.resRace === "sweep" && a.startsWith("upigz")) return `${a} (unchecked)`;
        return a;
      };
      const arms = (orderMap[state.resRace] || Object.keys(dataset.arms)).filter((a) => dataset.arms[a]);
      const isRatio = state.resMetric === "ratio";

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
        "aria-label": `${state.resRace} parallel race (${isRatio ? "time ratio vs rapidgzip -P4" : "GB/s"})`,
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
        const g = svg("g", { class: "bh-cmp-arm bh-pt", tabindex: 0, role: "button", "data-study": state.resRace, "data-arm": a, "data-value": (isRatio ? v.ratio : v.gbps).toFixed(3), "aria-label": `${armLabel(a)}: ${v.gbps.toFixed(2)} GB/s, ${v.ratio.toFixed(3)}×` }, s);
        groups.push(g);
        const lbl = narrow ? armLabel(a).replace(" (unchecked)", " (u)").replace(" (safe)", " (s)") : armLabel(a);
        svg("text", { x: M.l - 8, y: cy + 4, class: "bh-tick", "text-anchor": "end" }, g).textContent = lbl;
        if (isRatio) {
          if (v.hi > v.lo) svg("line", { x1: xOf(v.lo), x2: xOf(v.hi), y1: cy, y2: cy, stroke: col, class: "bh-cmp-ci" }, g);
          svg("circle", { cx: xOf(v.ratio), cy, r: 5, fill: col, class: a.includes("unchecked") || (state.resRace === "sweep" && a.startsWith("upigz")) ? "bh-cmp-hollow" : "bh-marker", stroke: col }, g);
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
        el("span", { class: `bh-swatch${a.includes("unchecked") || (state.resRace === "sweep" && a.startsWith("upigz")) ? " is-hollow" : ""}`, style: `${a.includes("unchecked") || (state.resRace === "sweep" && a.startsWith("upigz")) ? "border-color" : "background"}:${col}` }, b);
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
    ], state.resSingleRun, (v, id) => change(() => { state.resSingleRun = v; resFocus.pinned = null; }, id), { prefix: "res-srun" });
    if (state.resSingleRun === "now") {
      makeRadiogroup(submenu, "Build", [
        ["both", "Both builds"],
        ["safe", "Safe default"],
        ["unchecked", "Unchecked research"],
      ], state.resBuild, (v, id) => change(() => { state.resBuild = v; resFocus.pinned = null; }, id), { prefix: "res-build" });
    }
    const corpora = [["wikidata", "Wikidata -6"], ["source", "source -6"], ["binary", "binary -6"]];
    const items = state.resSingleRun === "first"
      ? [
        { key: "fast", label: "upigz kernel (unchecked)", color: "var(--bh-unchecked)", hollow: true, get: (c) => d.single_thread[c].arms.fast },
        { key: "isal", label: "ISA-L 2.31", color: "var(--bh-s1)", hollow: false, get: (c) => d.single_thread[c].arms.isal },
        { key: "zlib-rs", label: "zlib-rs 0.6.8", color: "var(--bh-s4)", hollow: false, get: (c) => d.single_thread[c].arms["zlib-rs"] },
      ]
      : [
        ...(state.resBuild !== "safe" ? [{ key: "unchecked", label: "upigz kernel (unchecked)", color: "var(--bh-unchecked)", hollow: true, get: (c) => d.single_thread_now.unchecked[c].arms.fast }] : []),
        ...(state.resBuild !== "unchecked" ? [{ key: "safe", label: "upigz kernel (safe default)", color: "var(--bh-safe)", hollow: false, get: (c) => d.single_thread_now.release[c].arms.fast }] : []),
        { key: "isal", label: "ISA-L 2.31 (first race)", color: "var(--bh-s1)", hollow: false, get: (c) => d.single_thread[c].arms.isal },
        { key: "zlib-rs", label: "zlib-rs 0.6.8 (first race)", color: "var(--bh-s4)", hollow: false, get: (c) => d.single_thread[c].arms["zlib-rs"] },
      ];

    const lead = el("p", { class: "bh-hero-focus" }, box);
    el("span", { class: "bh-badge bh-badge-cloud", text: "In memory · reused buffer · no CRC" }, lead);
    lead.append(" Time ratio vs libdeflate 1.26.1 (1.0 = libdeflate; lower is faster). ");
    lead.append(state.resSingleRun === "now" ? "k1 runs: 10 timed rounds (11 including warm-up)." : "sota runs: 11 timed rounds (12 including warm-up).");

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
        const pt = svg("g", { class: "bh-pt", tabindex: 0, role: "button", "data-study": `single-${state.resSingleRun}`, "data-arm": it.key, "data-value": v.ratio.toFixed(3), "aria-label": `${it.label} on ${cl}: ${v.ratio.toFixed(3)}× libdeflate` }, groups.get(it.key));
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
  const drawn = { history: null, cmp: null, research: null };
  let lastWidth = window.innerWidth;
  let resizeT;
  window.addEventListener("resize", () => {
    const w = window.innerWidth;
    if (w === lastWidth) return;
    lastWidth = w;
    clearTimeout(resizeT);
    resizeT = setTimeout(() => {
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
    const hist = document.getElementById("bench-history");
    if (hist) {
      fetch(hist.dataset.src)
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
