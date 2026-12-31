/* The Competitor comparison: the chart of scaling against alternatives, then the controls of the ranked bars and
   paired intervals. Both draw the newest i9 receipt's figures (docs/scripts/competition.py writes those, and the
   static bars that this replaces). */
(() => {
  "use strict";
  const VIEWS = { bars: "Ranked bars", paired: "Paired intervals" };
  const MEASURES = {
    gbps: { label: "GB/s", long: "Decoded GB/s, higher is better.", vs: "the fastest rival", of: (r) => r.g[0], range: (r) => r.g, up: true, text: (v) => v.toFixed(2) },
    wall: { label: "Wall time", long: "Wall time, lower is better.", vs: "the fastest rival", of: (r, n) => n / r.g[0] / 1e9, range: (r, n) => [r.g[0], r.g[2], r.g[1]].map((g) => n / g / 1e9), text: ms },
    cpu: { label: "CPU time", long: "CPU time over every thread, lower is better.", vs: "the rival that uses least", of: (r) => r.cpu[0], range: (r) => r.cpu, text: ms },
    rss: { label: "Peak RSS", long: "The most memory held in any round, lower is better.", vs: "the rival that uses least", of: (r) => r.rss, text: (v) => `${v < 10 ? v.toFixed(1) : Math.round(v).toLocaleString("en")} MiB` },
  };
  function ms(s) { return s < 0.9995 ? `${(1000 * s).toFixed(s < 0.01 ? 1 : 0)} ms` : `${s.toFixed(2)} s`; }
  const SVG = "http://www.w3.org/2000/svg";

  function el(tag, attrs = {}, parent = null, ns = null) {
    const e = ns ? document.createElementNS(ns, tag) : document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) {
      if (k === "text") e.textContent = v;
      else if (v !== null && v !== false) e.setAttribute(k, v);
    }
    if (parent) parent.append(e);
    return e;
  }
  const svg = (tag, attrs, parent) => el(tag, attrs, parent, SVG);
  const SHORT = { cli: "CLI", fresh: "Whole output", stream: "Streaming" };
  const percent = (x) => `${x >= 0 ? "+" : "−"}${Math.abs(100 * x).toFixed(Math.abs(100 * x) < 0.95 ? 1 : 0)}%`;
  const workersText = (t) => `${t} worker${t === 1 ? "" : "s"}`;
  const interval = (r) => `${r[0].toFixed(2)}× [${r[1].toFixed(2)}, ${r[2].toFixed(2)}]`;

  /* One radio group, arrow keys included. Returns what marks the chosen button. */
  function group(controls, state, set, key, label, options) {
    const box = el("div", { class: `cp-control cp-by-${key}` }, controls);
    el("span", { text: label, id: `cp-${key}` }, box);
    const seg = el("div", { role: "radiogroup", "aria-labelledby": `cp-${key}` }, box);
    const buttons = options.map(([value, text, long]) => {
      const b = el("button", { type: "button", role: "radio", text, "aria-label": long, "data-value": value }, seg);
      b.addEventListener("click", () => set({ [key]: value }));
      return b;
    });
    seg.addEventListener("keydown", (e) => {
      const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
      if (!step) return;
      e.preventDefault();
      const next = buttons[(buttons.indexOf(document.activeElement) + step + buttons.length) % buttons.length];
      next.focus();
      next.click();
    });
    return () => {
      for (const b of buttons) {
        const on = b.dataset.value === String(state[key]);
        b.setAttribute("aria-checked", on);
        b.tabIndex = on ? 0 : -1;
      }
    };
  }

  /* What is picked out, on the whole page. upigz never fades. */
  const pinned = new Set();
  const chips = [];
  function focus(over) {
    const on = over ? new Set([over]) : pinned;
    for (const root of document.querySelectorAll(".cp-app")) {
      root.classList.toggle("cp-focus", on.size > 0);
      for (const e of root.querySelectorAll("[data-arm]")) e.classList.toggle("cp-on", on.has(e.dataset.arm) || e.dataset.arm === "upigz");
    }
    for (const b of chips) b.setAttribute("aria-pressed", pinned.has(b.dataset.chip));
    for (const b of document.querySelectorAll(".cp-reset")) b.hidden = !pinned.size;
  }

  /* A decoder's chip marks it everywhere. A filled dot takes a worker count; a hollow one has one decoding thread. */
  function legendOf(legend, d) {
    const row = (label, list) => {
      const div = el("div", {}, legend);
      el("span", { text: label }, div);
      for (const x of list) {
        const b = el("button", { type: "button", class: `cp-chip ${x.cls}${x.serial ? " cp-serial" : ""}`, "aria-pressed": "false", "data-chip": x.id }, div);
        el("i", { class: x.id === "upigz" ? "cp-pig" : "cp-dot" }, b);
        b.append(x.name);
        b.addEventListener("click", () => { if (!pinned.delete(x.id)) pinned.add(x.id); focus(); });
        b.addEventListener("pointerenter", (e) => e.pointerType === "mouse" && focus(x.id));
        b.addEventListener("pointerleave", () => focus());
        chips.push(b);
      }
    };
    row("Takes a worker count", d.decoders.filter((x) => !x.serial));
    row("One decoding thread", d.decoders.filter((x) => x.serial));
    const reset = el("button", { type: "button", class: "cp-reset", text: "Show all equally", hidden: "" }, legend);
    reset.addEventListener("click", () => { pinned.clear(); focus(); });
  }

  function remember(change) {
    const q = new URLSearchParams(location.search);
    for (const [k, v] of Object.entries(change)) q.set(k, v);
    history.replaceState(history.state, "", `${location.pathname}?${q}${location.hash}`);
  }

  /* upigz against the best rival by one measure, given the same workers: {row, rival, difference, tone} */
  function against(d, c, f, t, key) {
    const m = MEASURES[key];
    const n = d.bytes[f];
    const rows = d.cells[`${c}|${f}|${t}`];
    const us = rows.find((r) => r.a === "upigz");
    const best = rows.filter((r) => r !== us).sort((a, b) => (m.up ? -1 : 1) * (m.of(a, n) - m.of(b, n)))[0];
    const x = m.of(us, n) / m.of(best, n) - 1;
    const unclear = key === "cpu" ? best.rc[1] <= 1 && best.rc[2] >= 1
      : key === "rss" ? false : best.v === "level" || best.v === "unresolved";
    return { row: us, rival: best.a, x, tone: unclear ? "close" : x > 0 === !!m.up ? "pos" : "neg" };
  }

  /* A curve through every point that never passes the higher or the lower of its two neighbours (Steffen's
     monotone cubic). `points` are pixels, left to right. */
  function smooth(points) {
    const n = points.length;
    if (n < 2) return "";
    const h = [], g = [];
    for (let i = 0; i < n - 1; i++) {
      h.push(points[i + 1][0] - points[i][0]);
      g.push((points[i + 1][1] - points[i][1]) / h[i]);
    }
    const slope = points.map((_, i) => {
      if (!i || i === n - 1) return null;
      const p = (g[i - 1] * h[i] + g[i] * h[i - 1]) / (h[i - 1] + h[i]);
      return (Math.sign(g[i - 1]) + Math.sign(g[i])) * Math.min(Math.abs(g[i - 1]), Math.abs(g[i]), Math.abs(p) / 2);
    });
    const end = (chord, inner) => (inner === null ? chord : (3 * chord - inner) / 2);
    slope[0] = end(g[0], n > 2 ? slope[1] : null);
    slope[n - 1] = end(g[n - 2], n > 2 ? slope[n - 2] : null);
    let out = "";
    for (let i = 0; i < n - 1; i++) {
      const [x0, y0] = points[i], [x1, y1] = points[i + 1], d = h[i] / 3;
      out += `C${[x0 + d, y0 + d * slope[i], x1 - d, y1 - d * slope[i + 1], x1, y1].map((v) => v.toFixed(2)).join(" ")}`;
    }
    return out;
  }

  /* Throughput against requested workers: one panel for each file, all at the same pixels per GB/s, each as tall as
     its own highest measurement needs. Areas are laid over one another from zero, never added. Beside each panel are
     upigz's figure and lead at ten workers, the i9's cores. */
  const PANEL = { gbps: { unit: "GB/s", at: (v) => v }, wall: { unit: "ms", at: (v) => 1000 * v }, cpu: { unit: "CPU ms", at: (v) => 1000 * v }, rss: { unit: "MiB", at: (v) => v } };
  function scaling(root, d) {
    const query = new URLSearchParams(location.search);
    const pick = (key, options, fallback) => (options.includes(query.get(key)) ? query.get(key) : fallback);
    const state = {
      output: pick("output", Object.keys(d.contracts), "stream"),
      metric: pick("metric", Object.keys(MEASURES), "gbps"),
    };
    const who = Object.fromEntries(d.decoders.map((x) => [x.id, x]));
    const logo = new URL("images/favicon.svg", new URL(root.dataset.src, location.href)).href;
    root.replaceChildren();
    const controls = el("div", { class: "cp-controls" }, root);
    const set = (change) => { Object.assign(state, change); remember(change); draw(); };
    const refresh = [
      group(controls, state, set, "output", "Output contract", ["stream", "fresh", "cli"].filter((c) => d.contracts[c]).map((c) => [c, SHORT[c], d.contracts[c]])),
      group(controls, state, set, "metric", "Measure", Object.entries(MEASURES).map(([k, m]) => [k, m.label])),
    ];
    const legend = el("div", { class: "cp-legend cp-sticky", role: "group", "aria-label": "Highlight decoders" }, root);
    legendOf(legend, d);
    const own = [...legend.querySelectorAll("[data-chip]")];
    const holder = el("div", { class: "cp-scaling" }, root);
    const tip = el("div", { class: "cp-tip", role: "status", hidden: "" }, holder);
    const caption = el("p", { class: "cp-caption" }, root);
    let picture = null;

    function draw() {
      refresh.forEach((f) => f());
      picture?.remove();
      tip.hidden = true;
      const m = MEASURES[state.metric];
      const { unit, at } = PANEL[state.metric];
      const c = state.output;
      for (const b of own) b.hidden = !Object.keys(d.files).some((f) => (d.cells[`${c}|${f}|1`] || []).some((r) => r.a === b.dataset.chip));
      const W = Math.max(280, holder.clientWidth);
      const phone = W < 600;
      const L = phone ? 26 : 250, R = phone ? 68 : 84, T = phone ? 48 : 10, FOOT = phone ? 38 : 48;
      const last = Math.max(20, d.workers.at(-1));
      const px = (t) => L + 8 + ((W - L - R - 16) * (t - 1)) / (last - 1);
      const heading = d.workers.includes(10) ? 10 : d.workers.at(-1);

      const speed = (x) => (x.points.find((q) => q.t === heading) || x.points.at(-1)).v;
      const panels = Object.keys(d.files).map((f) => {
        const n = d.bytes[f];
        const lines = d.decoders.map((w) => ({
          w,
          points: d.workers.map((t) => [t, (d.cells[`${c}|${f}|${t}`] || []).find((r) => r.a === w.id)]).filter((x) => x[1])
            .map(([t, r]) => ({ t, r, v: at(m.of(r, n)), band: (m.range ? m.range(r, n) : [m.of(r, n)]).map(at) })),
        })).filter((x) => x.points.length);
        // A one-thread decoder that is far above everything else would flatten a lower-is-better panel.
        const inside = m.up ? lines : lines.filter((x) => !x.w.serial);
        return { f, lines, limit: Math.max(...inside.flatMap((x) => x.points.flatMap((p) => p.band))) * 1.04 };
      }).filter((p) => p.lines.length);
      const total = panels.reduce((a, p) => a + p.limit, 0);
      const k = Math.min(phone ? 60 : 72, (phone ? 500 : 690) / total);
      for (const p of panels) p.k = m.up ? k : (phone ? 150 : 190) / p.limit;
      // A phone has each panel's heading above it. Beside a short panel, the heading sets the row's height.
      for (const p of panels) p.gap = phone ? 58 : Math.max(18, 122 - p.limit * p.k);
      const H = T + panels.reduce((a, p) => a + p.limit * p.k + p.gap, 0) - panels.at(-1).gap + FOOT;

      const s = svg("svg", {
        width: W, height: Math.ceil(H), viewBox: `0 0 ${W} ${Math.ceil(H)}`, tabindex: "0", role: "group",
        "aria-label": `${d.contracts[c]}: ${m.label} against requested workers, ${panels.length} files. Left and right arrows change the worker count, up and down the decoder, Page Down the file.`,
      }, holder);
      picture = s;
      const hits = [];
      let top = T;
      for (const p of panels) {
        const h = p.limit * p.k;
        const base = top + h;
        const py = (v) => base - v * p.k;
        const g = svg("g", { class: "cp-file", "data-file": p.f, "data-limit": p.limit, "data-base": base, "data-k": p.k }, s);
        const least = (phone ? 26 : 40) / p.k;
        const mag = 10 ** Math.floor(Math.log10(least));
        const step = [1, 2, 5, 10].map((x) => x * mag).find((x) => x >= least);
        for (const t of d.workers.length > 8 ? [1, 5, 10, 15, 20] : d.workers) svg("line", { x1: px(t), x2: px(t), y1: top - 6, y2: base + 5, class: "cp-gridline" }, g);
        for (let v = step; v <= p.limit; v += step) {
          svg("line", { x1: L - 4, x2: L + 4, y1: py(v), y2: py(v), class: "cp-tick" }, g);
          svg("text", { x: L - 8, y: py(v) + 3, "text-anchor": "end", text: (+v.toFixed(6)).toLocaleString("en") }, g);
        }
        const curve = (ps) => smooth(ps.map((q) => [px(q.t), py(q.v)]));
        const from = (ps) => `${px(ps[0].t).toFixed(2)} ${py(ps[0].v).toFixed(2)}`;
        const many = p.lines.filter((x) => !x.w.serial).sort((a, b) => speed(b) - speed(a));
        // Solid fills, the fastest at the heading's worker count at the back, so that every slower one keeps its own colour.
        if (m.up) for (const { w, points } of many) {
          svg("path", { class: `cp-area ${w.cls}`, "data-arm": w.id, d: `M${px(points[0].t).toFixed(2)} ${base}L${from(points)}${curve(points)}L${px(points.at(-1).t).toFixed(2)} ${base}Z` }, g);
        }
        svg("line", { x1: L - 4, x2: W - R, y1: base, y2: base, class: "cp-zero" }, g);
        // The one-thread references, named at the right without overlapping
        const refs = p.lines.filter((x) => x.w.serial && x.points[0].v <= p.limit).sort((a, b) => a.points[0].v - b.points[0].v);
        let floor = base + 3;
        const spots = refs.map((x) => (floor = Math.min(py(x.points[0].v) + 3, floor - 9.5)));
        const over = Math.max(0, top + 7 - Math.min(...spots, base));
        refs.forEach(({ w, points: [q] }, i) => {
          const e = svg("g", { class: `cp-ref ${w.cls}`, "data-arm": w.id }, g);
          const y = py(q.v), ly = spots[i] + over;
          svg("path", { d: `M${px(1)} ${y}H${W - R}`, class: "cp-dash" }, e);
          svg("path", { d: `M${W - R} ${y}L${W - R + 7} ${ly - 3}`, class: "cp-lead" }, e);
          svg("text", { x: W - R + 9, y: ly, text: w.name }, e);
          svg("circle", { cx: px(1), cy: y, r: 2.4, "data-t": 1 }, e);
          hits.push({ p, w, q, x: px(1), y });
        });
        for (const { w, points } of [...many].sort((a, b) => (a.w.id === "upigz") - (b.w.id === "upigz"))) {
          const e = svg("g", { class: `cp-line ${w.cls}${w.id === "upigz" ? " cp-us" : ""}`, "data-arm": w.id }, g);
          for (const kind of ["cp-halo", "cp-curve"]) svg("path", { d: `M${from(points)}${curve(points)}`, class: kind }, e);
          for (const q of points) {
            const x = px(q.t), y = py(q.v), size = phone ? 13 : d.workers.length > 8 ? 19 : 23;
            if (m.range) svg("line", { x1: x, x2: x, y1: py(q.band[1]), y2: py(q.band[2]), class: "cp-whisk" }, e);
            if (w.id === "upigz") svg("image", { href: logo, x: x - size / 2, y: y - size / 2, width: size, height: size, "data-t": q.t }, e);
            else svg("circle", { cx: x, cy: y, r: phone ? 2.6 : 3.8, "data-t": q.t }, e);
            hits.push({ p, w, q, x, y });
          }
        }
        titleOf(g, p, phone ? top - 14 : top + Math.max(0, (h - 104) / 2), phone);
        top = base + p.gap;
      }

      /* The file's name and size, then upigz's figure and its lead at ten workers */
      function titleOf(g, p, y, small) {
        const [file, ...size] = d.files[p.f].split(" ");
        const { row, rival, x, tone } = against(d, c, p.f, heading, state.metric);
        const [figure, ...rest] = m.up ? [row.g[0].toFixed(2), "GB/s"] : m.text(m.of(row, d.bytes[p.f])).split(" ");
        const box = svg("g", { class: "cp-title" }, g);
        const lead = `${percent(x)} ${m.up && x > 0 ? "over" : "against"} ${who[rival].name}`;
        const at = (cls, dx, dy, text, end) => svg("text", { x: dx, y: y + dy, class: cls, text, "text-anchor": end ? "end" : "start" }, box);
        const held = d.valid[`${c}|${p.f}`] ? "" : ", control failed: no verdicts";
        if (small) {
          at("cp-file-name", 0, -13, file);
          at("cp-small", 0, 2, size.join(" ") + held);
          at("cp-small", W, 2, `${lead}, ${workersText(heading)}`, true).classList.add(`cp-${tone}`);
          const big = at("cp-big", W, -13, figure, true);
          svg("tspan", { class: "cp-small", text: ` ${rest.join(" ")}` }, big);
        } else {
          at("cp-file-name", 0, 24, file);
          at("cp-small", 0, 41, size.join(" ") + held);
          const big = at("cp-big", 0, 76, figure);
          svg("tspan", { class: "cp-small", dx: 7, text: rest.join(" ") }, big);
          at("cp-lead-text", 0, 95, lead).classList.add(`cp-${tone}`);
          at("cp-small", 0, 110, `with ${workersText(heading)}`);
        }
      }
      const foot = top - panels.at(-1).gap;
      for (let t = 1; t <= last; t++) if (d.workers.length < 8 ? d.workers.includes(t) || (!phone && t % 2 === 0) : !phone || t === 1 || t % 5 === 0) {
        svg("text", { x: px(t), y: foot + (phone ? 17 : 22), "text-anchor": "middle", class: d.workers.includes(t) ? "cp-ran" : "", text: String(t) }, s);
      }
      svg("text", { x: (px(1) + px(last)) / 2, y: foot + (phone ? 33 : 43), "text-anchor": "middle", class: "cp-axis-name", text: "Requested workers" }, s);
      const ring = svg("circle", { r: phone ? 9 : 15, class: "cp-ring", visibility: "hidden" }, s);

      let now = null;
      function show(h) {
        now = h;
        ring.setAttribute("cx", h.x);
        ring.setAttribute("cy", h.y);
        ring.setAttribute("class", `cp-ring ${h.w.cls}`);
        ring.setAttribute("visibility", "visible");
        describe(h, c, m);
        tip.hidden = false;
        const wide = tip.offsetWidth, tall = tip.offsetHeight;
        tip.style.left = `${Math.max(0, Math.min(W - wide, h.x + (h.x > W / 2 ? -wide - 14 : 14)))}px`;
        tip.style.top = `${Math.max(0, Math.min(H - tall, h.y - tall - 12 < 0 ? h.y + 14 : h.y - tall - 12))}px`;
      }
      const hide = () => { now = null; tip.hidden = true; ring.setAttribute("visibility", "hidden"); };
      const point = (e, reach) => {
        const box = s.getBoundingClientRect();
        const x = e.clientX - box.left, y = e.clientY - box.top;
        const live = hits.filter((h) => !pinned.size || pinned.has(h.w.id) || h.w.id === "upigz");
        // A reference is the same line at every count, so any part of it answers.
        const far = (h) => Math.hypot(h.w.serial ? Math.max(0, h.x - x, x - (W - R)) + 4 : h.x - x, h.y - y);
        const best = live.reduce((a, b) => (far(b) < far(a) ? b : a));
        if (far(best) <= reach) show(best); else hide();
      };
      s.addEventListener("pointermove", (e) => e.pointerType === "mouse" && point(e, 28));
      s.addEventListener("pointerleave", (e) => e.pointerType === "mouse" && hide());
      s.addEventListener("click", (e) => point(e, 44));
      s.addEventListener("keydown", (e) => {
        if (e.key === "Escape") return hide();
        if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "PageUp", "PageDown"].includes(e.key)) return;
        e.preventDefault();
        if (!now) return show(hits.find((h) => h.w.id === "upigz"));
        const forward = e.key === "ArrowRight" || e.key === "PageDown" || e.key === "ArrowUp";
        let next;
        if (e.key.startsWith("Page")) {
          const p = panels[panels.indexOf(now.p) + (forward ? 1 : -1)];
          next = hits.find((h) => h.p === p && h.w === now.w) || hits.find((h) => h.p === p && h.w.id === "upigz");
        } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
          const row = hits.filter((h) => h.p === now.p && h.w === now.w);
          next = row[row.indexOf(now) + (forward ? 1 : -1)];
        } else {
          const column = hits.filter((h) => h.p === now.p && h.q.t === now.q.t).sort((a, b) => b.y - a.y);
          next = column[column.indexOf(now) + (forward ? 1 : -1)];
        }
        if (next) show(next);
      });

      const say = [m.up ? "GB/s on one vertical scale." : `${m.long} Each panel has its own scale.`];
      say.push(`The pig and the dots are measurements${d.workers.length < last ? `, at ${d.workers.slice(0, -1).join(", ")} and ${d.workers.at(-1)} workers only` : ""}. The smooth curve between them is a visual guide, not a measurement.`);
      const dashed = panels.some((p) => p.lines.some((x) => x.w.serial && x.points[0].v > p.limit));
      say.push("A dashed line is a decoder with one decoding thread, from the same rounds.", dashed ? "Those above a panel's top are left out." : "");
      if (m.range) say.push("Select a point for its 95% interval. Most are smaller than the marker.");
      caption.textContent = say.join(" ").trim();
      focus();
    }
    /* The tooltip: what was measured, and how it compares with the quickest other decoder given the same workers */
    function describe({ p, w, q }, c, m) {
      const rows = d.cells[`${c}|${p.f}|${q.t}`];
      const n = d.bytes[p.f];
      const other = rows.filter((r) => r.a !== w.id).sort((a, b) => b.g[0] - a.g[0])[0];
      const x = q.r.g[0] / other.g[0] - 1;
      tip.replaceChildren();
      const head = el("b", { class: w.cls }, tip);
      el("i", { class: w.id === "upigz" ? "cp-pig" : "cp-dot" }, head);
      head.append(`${w.name} ${w.version}`);
      el("span", { text: `${d.files[p.f]}, ${w.serial ? "one decoding thread" : workersText(q.t)}` }, tip);
      const range = m.range?.(q.r, n);
      el("strong", { text: m.up ? `${q.r.g[0].toFixed(2)} GB/s` : m.text(m.of(q.r, n)) }, tip);
      if (range) el("span", { text: `95% interval ${m.text(Math.min(...range))} to ${m.text(Math.max(...range))}` }, tip);
      // The run paired every decoder with upigz only, so only those comparisons have an interval.
      let paired = null;
      if (w.id === "upigz") paired = [other.r, other.v];
      else if (other.a === "upigz") paired = [[1 / q.r.r[0], 1 / q.r.r[2], 1 / q.r.r[1]], null];
      const line = el("span", {}, tip);
      line.append(`${percent(x)} GB/s against ${who[other.a].name}, the quickest other${q.t === 1 ? " with 1 worker" : ""}`);
      if (paired) line.append(` (${paired[0][0].toFixed(2)}×, ${paired[0][1].toFixed(2)} to ${paired[0][2].toFixed(2)}${paired[1] ? `: ${paired[1]}` : ""})`);
    }

    draw();
    let was = holder.clientWidth;
    new ResizeObserver(() => { if (holder.isConnected && Math.abs(holder.clientWidth - was) > 1) { was = holder.clientWidth; draw(); } }).observe(holder);
  }

  function start(root, d) {
    const who = Object.fromEntries(d.decoders.map((x) => [x.id, x]));
    const query = new URLSearchParams(location.search);
    const pick = (key, options, fallback) => (options.includes(query.get(key)) ? query.get(key) : fallback);
    const state = {
      view: pick("view", Object.keys(VIEWS), "bars"),
      measure: pick("measure", Object.keys(MEASURES), "gbps"),
      workers: +pick("workers", d.workers.map(String), d.workers.includes(10) ? "10" : String(d.workers.at(-1))),
      contract: pick("contract", ["all", ...Object.keys(d.contracts)], "all"),
      file: pick("file", ["all", ...Object.keys(d.files)], "all"),
    };
    root.replaceChildren();
    const controls = el("div", { class: "cp-controls" }, root);
    const legend = el("div", { class: "cp-legend", role: "group", "aria-label": "Highlight decoders" }, root);
    const title = el("h3", { class: "cp-sheet", id: `${d.key}-bars` }, root);
    const caption = el("p", { class: "cp-caption", "aria-live": "polite" }, root);
    const grid = el("div", { class: "cp-grid" }, root);

    const refresh = [
      group(controls, state, set, "view", "Show", Object.entries(VIEWS)),
      group(controls, state, set, "measure", "Measure", Object.entries(MEASURES).map(([k, m]) => [k, m.label])),
      group(controls, state, set, "workers", "Requested workers", d.workers.map((t) => [t, String(t), workersText(t)])),
      group(controls, state, set, "contract", "Output contract", [["all", "All"], ...Object.entries(d.contracts).map(([k, v]) => [k, SHORT[k] || v, v])]),
      group(controls, state, set, "file", "File", [["all", "All"], ...Object.entries(d.files).map(([k, v]) => [k, v.replace("Wikidata", "Wiki"), v])]),
    ];
    controls.classList.toggle("cp-many", d.workers.length > 10);

    function set(change) {
      if ("workers" in change) change.workers = +change.workers;
      Object.assign(state, change);
      remember(change);
      draw();
    }

    legendOf(legend, d);

    const rowsAt = (c, f, t) => d.cells[`${c}|${f}|${t}`] || [];
    /* One-thread decoders at t workers: their one-worker rows, with the ratio to upigz at t. */
    function references(c, f, t) {
      const ratios = d.refs[`${c}|${f}|${t}`];
      return ratios ? rowsAt(c, f, 1).filter((r) => ratios[r.a]).map((r) => ({ ...r, ...ratios[r.a], v: null, ref: true })) : [];
    }
    const shown = () => Object.keys(d.contracts).filter((c) => state.contract === "all" || c === state.contract)
      .flatMap((c) => Object.keys(d.files).filter((f) => state.file === "all" || f === state.file).map((f) => [c, f]));

    function panel(c, f) {
      const p = el("section", { class: "cp-panel", id: `${d.key}-now-${c}-${f}` }, grid);
      const h = el("h4", { text: `${d.contracts[c]} ` }, p);
      el("br", {}, h);
      h.append(d.files[f]);
      return p;
    }

    function detail(li, r, f, t) {
      const n = d.bytes[f];
      const parts = [
        `${r.g[0].toFixed(3)} GB/s [${r.g[1].toFixed(3)}, ${r.g[2].toFixed(3)}]`, `${ms(n / r.g[0] / 1e9)} wall`,
        `${ms(r.cpu[0])} CPU`, MEASURES.rss.text(r.rss),
      ];
      if (r.r) parts.push(`upigz's speed is ${interval(r.r)} its own${r.v ? `: ${r.v}` : r.ref ? ` with ${workersText(t)}, no verdict` : ""}`);
      const text = parts.join(" · ");
      li.title = text;
      li.tabIndex = 0;
      const toggle = () => {
        const old = li.nextElementSibling;
        if (old?.classList.contains("cp-detail")) old.remove();
        else { const x = el("li", { class: "cp-detail", text }); li.after(x); }
      };
      li.addEventListener("click", toggle);
      li.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggle(); } });
    }

    function bars(list, m) {
      const n = (f) => d.bytes[f];
      const t = state.workers;
      const tops = list.map(([c, f]) => Math.max(...[...rowsAt(c, f, t), ...(m.up ? references(c, f, t) : [])].map((r) => m.of(r, n(f)))));
      const common = Math.max(...tops);
      list.forEach(([c, f], i) => {
        const p = panel(c, f);
        const order = (a, b) => (m.up ? -1 : 1) * (m.of(a, n(f)) - m.of(b, n(f)));
        const matched = rowsAt(c, f, t).slice().sort(order);
        const refs = references(c, f, t).sort(order);
        const top = m.up ? common : tops[i];
        const ol = el("ol", {}, p);
        const row = (r, first) => {
          const v = m.of(r, n(f));
          const us = r.a === "upigz";
          const li = el("li", {
            class: `${who[r.a].cls}${us ? " cp-us" : ""}${first ? " cp-first" : ""}${r.ref ? " cp-ref" : ""}${v > top ? " cp-over" : ""}`,
            style: `--w:${Math.min(100, (100 * v) / top).toFixed(1)}%`, "data-arm": r.a,
          }, ol);
          el("span", { text: who[r.a].name }, li);
          const value = el("span", { text: m.text(v) }, li);
          if (us) {
            const { x, tone } = against(d, c, f, t, state.measure);
            el("i", { class: "cp-pig" }, value);
            el("b", { class: `cp-pc cp-${tone}`, text: percent(x) }, value);
          }
          detail(li, r, f, t);
        };
        matched.forEach((r, k) => row(r, k === 0));
        if (refs.length) {
          el("li", { class: "cp-divider", text: "One decoding thread, for reference" }, ol);
          refs.forEach((r) => row(r));
        }
      });
    }

    /* upigz over each rival, in the same rounds: a dot and its 95% interval on one log axis */
    function pairedPlot(list) {
      const t = state.workers;
      const cpu = state.measure === "cpu";
      const rss = state.measure === "rss";
      const sets = list.map(([c, f]) => {
        const us = rowsAt(c, f, t).find((r) => r.a === "upigz");
        const ratio = (r) => (rss ? [r.rss / us.rss] : cpu ? r.rc : r.r);
        const sort = (rows) => rows.map((r) => [r, ratio(r)]).sort((a, b) => a[1][0] - b[1][0]);
        return [c, f, sort(rowsAt(c, f, t).filter((r) => r.a !== "upigz")), sort(references(c, f, t))];
      });
      const all = sets.flatMap(([, , a, b]) => [...a, ...b].flatMap(([, r]) => r));
      const lo = Math.log(Math.min(...all, 0.8) / 1.08);
      const hi = Math.log(Math.max(...all, 1.25) * 1.08);
      const x = (v) => (100 * (Math.log(v) - lo)) / (hi - lo);
      const marks = [0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 50, 100].filter((v) => x(v) >= 0 && x(v) <= 97);
      for (const [c, f, matched, refs] of sets) {
        const p = panel(c, f);
        p.classList.add("cp-paired");
        const ol = el("ol", {}, p);
        const row = ([r, q]) => {
          const li = el("li", { class: `${who[r.a].cls}${r.ref ? " cp-ref" : ""}`, "data-arm": r.a }, ol);
          el("span", { text: who[r.a].name }, li);
          const plot = el("span", { class: "cp-axis", style: `--one:${x(1).toFixed(2)}%` }, li);
          if (q.length > 1) el("i", { class: "cp-whisker", style: `left:${x(q[1]).toFixed(2)}%;width:${(x(q[2]) - x(q[1])).toFixed(2)}%` }, plot);
          el("i", { class: "cp-point", style: `left:${x(q[0]).toFixed(2)}%` }, plot);
          const say = el("span", { text: `${q[0].toFixed(2)}×` }, li);
          if (q.length > 1) el("small", { text: ` ${q[1].toFixed(2)} to ${q[2].toFixed(2)}` }, say);
          detail(li, r, f, t);
        };
        matched.forEach(row);
        if (refs.length) {
          el("li", { class: "cp-divider", text: "One decoding thread, for reference" }, ol);
          refs.forEach(row);
        }
        const axis = el("div", { class: "cp-ticks", "aria-hidden": "true" }, p);
        el("span", {}, axis);
        const scale = el("span", { class: "cp-axis" }, axis);
        for (const v of marks) el("i", { style: `left:${x(v).toFixed(2)}%`, text: `${v}×` }, scale);
        el("span", {}, axis);
      }
    }

    function draw() {
      refresh.forEach((f) => f());
      const m = MEASURES[state.measure];
      const t = state.workers;
      const list = shown().filter(([c, f]) => rowsAt(c, f, t).length);
      grid.replaceChildren();
      grid.style.setProperty("--n", Math.max(1, state.file === "all" ? new Set(list.map((x) => x[1])).size : list.length));
      title.replaceChildren(`${t} requested worker${t === 1 ? "" : "s"} `);
      if (state.view === "bars" && m.up && list.length) {
        const leads = list.filter(([c, f]) => rowsAt(c, f, t).filter((r) => r.a !== "upigz").sort((a, b) => b.g[0] - a.g[0])[0].v === "ahead").length;
        el("span", { text: `upigz clearly leads ${leads} of ${list.length}` }, title);
      }
      const say = [];
      if (!list.length) say.push(`This file wasn't run with ${workersText(t)}.`);
      else if (state.view === "bars") {
        say.push(m.long, m.up ? "Every bar here is on one scale." : "Each panel has its own scale.", `The percentage is upigz against ${m.vs} that was given the same workers.`);
        if (t > 1) say.push("Hollow bars are the decoders with one decoding thread, from the same rounds.");
      } else if (state.view === "paired") {
        const what = { cpu: "CPU time", rss: "peak memory" }[state.measure] || "wall time";
        say.push(`Each decoder's ${what} over upigz's${state.measure === "rss" ? "" : " in the same rounds"}. Right of 1×, upigz takes less.`);
        say.push(state.measure === "rss" ? "Peak memory is one figure for the whole run, so it has no interval." : "The whisker is a 95% interval, corrected for the number of rivals.");
        if (state.measure === "cpu") say.push("Only wall time had registered verdicts.");
        if (t > 1) say.push(`A hollow dot is a decoder with one decoding thread, against upigz with ${t}: a reference, with no verdict.`);
      }
      caption.textContent = say.join(" ");
      if (state.view === "bars") bars(list, m);
      else pairedPlot(list);
      focus();
    }

    /* The matrix links to a panel at its worker count */
    const link = new RegExp(`^#${d.key}-(\\d+)(?:-([a-z]+)-(.+))?$`);
    function follow(hash) {
      const to = hash.match(link);
      if (!to || !d.workers.includes(+to[1])) return false;
      const wide = to[2] && ((state.contract !== "all" && state.contract !== to[2]) || (state.file !== "all" && state.file !== to[3]));
      set({ view: "bars", measure: "gbps", workers: +to[1], ...(wide ? { contract: "all", file: "all" } : {}) });
      const target = to[2] ? document.getElementById(`${d.key}-now-${to[2]}-${to[3]}`) : title;
      for (const e of root.querySelectorAll(".cp-target")) e.classList.remove("cp-target");
      target?.classList.add("cp-target");
      target?.scrollIntoView({ block: "start" });
      return true;
    }
    // Before the theme's own handler, which would drop the query. It also makes each link absolute.
    document.querySelector(".cp-matrix")?.addEventListener("click", (e) => {
      const a = e.target.closest("a");
      if (!a || e.metaKey || e.ctrlKey || !follow(a.hash)) return;
      e.preventDefault();
      e.stopPropagation();
    }, true);
    draw();
    follow(location.hash);
  }

  const version = new URL(document.currentScript?.src || location.href).searchParams.get("v");
  function init() {
    const root = document.getElementById("compete");
    if (!root || root.dataset.ready) return;
    root.dataset.ready = "1";
    // Without the figures the page keeps its static bars.
    fetch(root.dataset.src + (version ? `?v=${version}` : ""))
      .then((r) => { if (!r.ok) throw new Error(r.status); return r.json(); })
      .then((d) => {
        if (!root.isConnected) return;
        chips.length = 0;
        const chart = document.getElementById("scaling");
        if (chart) scaling(chart, d);
        start(root, d);
      })
      .catch((e) => console.error("compete.js", e));
  }
  if (window.document$?.subscribe) window.document$.subscribe(init);
  else if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
})();
