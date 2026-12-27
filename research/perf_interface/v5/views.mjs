import {mkdirSync, readFileSync, writeFileSync} from "node:fs";
import {join} from "node:path";
import {fileURLToPath} from "node:url";

// Rebuild the figures from published observations and frozen tables alone.
// Ratios are B/A, so larger than one always favors the first named arm.
const ink = "#152f43", gray = "#506675", lighter = "#7b8993";
const blue = "#155896", green = "#007667", purple = "#884d92", rust = "#bb4a24";
const rule = "#d5e0e6", sky = "#e9f1f8";
const fmt = x => Number(x.toFixed(3));
const esc = x => String(x).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
const need = (ok, why) => { if (!ok) throw Error(why); };

function readTsv(text) {
    const [first, ...lines] = text.trimEnd().split("\n");
    const cols = first.split("\t");
    return lines.map(line => {
        const values = line.split("\t");
        need(values.length === cols.length, "inconsistent row width");
        return Object.fromEntries(cols.map((k, i) => [k, values[i]]));
    });
}

function median(values) {
    const v = values.sort((a, b) => a - b);
    return (v[v.length >> 1] + v[(v.length - 1) >> 1]) / 2;
}

function canvas(width, height, title, subtitle) {
    const parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" role="img" width="' + width + '" height="' + height +
        '" viewBox="0 0 ' + width + " " + height + '">',
        "<title>" + esc(title) + "</title><desc>" + esc(subtitle) + "</desc>",
        '<rect width="100%" height="100%" fill="#fff"/>',
        '<g font-family="DejaVu Sans, Arial, sans-serif" font-variant-numeric="tabular-nums">',
    ];
    function add(tag, attrs, body = "") {
        const entries = Object.entries(attrs).map(([k, v]) => k + '="' +
            (typeof v === "number" ? fmt(v) : v) + '"');
        parts.push("<" + tag + " " + entries.join(" ") + (body ? ">" + body + "</" + tag + ">" : "/>"));
    }
    function text(x, y, str, size = 13, fill = ink, anchor = "start", bold = false) {
        add("text", {x, y, "font-size": size, "text-anchor": anchor,
            "font-weight": bold ? 700 : 400, fill}, esc(str));
    }
    function line(x1, y1, x2, y2, stroke = rule, sw = 1, extra = {}) {
        add("line", {x1, y1, x2, y2, stroke, "stroke-width": sw, ...extra});
    }
    const rect = (x, y, width, height, fill) => add("rect", {x, y, width, height, fill});
    function dot(cx, cy, r, fill, note = "", extra = {}) {
        add("circle", {cx, cy, r, fill, ...extra}, note ? "<title>" + esc(note) + "</title>" : "");
    }
    text(28, 38, title, 24, ink, "start", true);
    text(28, 64, subtitle, 14, gray);
    return {text, line, rect, dot, finish: () => [...parts, "</g></svg>"].join("\n") + "\n"};
}

const W3 = "w3_m3a_lin_composed", W5 = "w5_highthread", W6 = "w6_retained";
const columns = [[W6, W3], [W6, W5], [W5, W3]];
const columnsTxt = ["W6 vs W3 M3a", "W6 vs W5 high", "W5 high vs W3 M3a"];
const near = [1 / 1.1, 1.1];

function streamRows(vm, pairs, exploratory) {
    need(pairs.length === 796 && exploratory.length === 84, "incomplete comparison ledgers");
    const table = new Map();
    const direct = pairs.filter(p => p.study === (vm ? "vm" : "retained"));
    const cross = exploratory.filter(p => p.method === "w5_w3");
    for (const p of vm ? direct : [...direct, ...cross]) {
        if (vm && p.id.startsWith("local/small_input_bypass_vs_w3/")) continue;
        const [name, a, t, k, mode] = p.a.split("/");
        const [other, b, t2, k2, mode2] = p.b.split("/");
        const col = columns.findIndex(([u, v]) => a === u && b === v);
        if (mode !== "streaming" || col < 0 || k !== k2 || t !== t2) continue;
        need(name === other && mode === mode2, "unmatched configuration");
        const key = [name, k, t].join("/");
        if (!table.has(key)) table.set(key, {name, k: +k, t: +t, comparisons: [{}, {}, {}]});
        const cell = table.get(key).comparisons[col];
        need(!cell[p.layout] && (vm || (col === 2) === Boolean(p.method)), "ambiguous stream edge");
        cell[p.layout] = p;
    }
    const rows = [...table.values()];
    need(rows.length === (vm ? 17 : 24), "incomplete streams");
    let seen = 0;
    for (const r of rows) for (const {default: a, jcc32: b} of r.comparisons) {
        if (!a && !b && !vm) continue;
        need(a && b && ["predicted", "band_lo", "band_hi", "verdict"].every(k => a[k] === b[k]),
            "inconsistent layouts");
        ++seen;
    }
    need(seen === (vm ? 51 : 57), "unexpected coverage");
    return rows.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0) || a.k - b.k || a.t - b.t);
}

function streams(vm, pairs, exploratory) {
    const rows = streamRows(vm, pairs, exploratory);
    // The stored-block cases span two orders of magnitude. Repeat the axis
    // at every change of scale instead of clipping them at the page edge.
    const sections = vm ? [
        {rows: rows.filter(r => !["test5-interleave", "test5-noise", "test5-repeats"].includes(r.name)),
            limits: [.59, 1.55], ticks: [.65, .8, 1, 1.25, 1.5]},
        {rows: rows.filter(r => r.name.endsWith("repeats")), limits: [.75, 2.55], ticks: [.8, 1, 1.3, 1.75, 2.4]},
        {rows: rows.filter(r => r.name.endsWith("interleave")), limits: [.75, 10], ticks: [1, 2, 4, 8]},
        {rows: rows.filter(r => r.name.endsWith("noise")), limits: [.75, 145], ticks: [1, 4, 16, 64, 128]},
    ] : [{rows, limits: [.59, 2.21], ticks: [.65, .8, 1, 1.25, 1.55, 2]}];
    const rowHeight = 44, top = 178;
    const footer = top + sections.length * 35 + rowHeight * rows.length;
    const title = vm ? "New VM inputs   /   three streaming decoders" : "i9 W6 archive   /   streaming comparisons";
    const sub = "Time of second arm divided by time of first. Left of 1 favors the second arm. Right of 1 favors the first.";
    const {text, line, rect, dot, finish} = canvas(1300, footer + 58, title, sub);
    for (const [x, color, key] of [[28, blue, "v5 call"], [178, lighter, "v5 abstention"],
        [367, green, "Default"], [526, purple, "JCC32"]]) {
        line(x, 95, x + 32, 95, color, 2);
        dot(x + 16, 95, 4, color);
        text(x + 44, 100, key);
    }
    rect(695, 85, 34, 19, sky);
    text(739, 100, "Within a factor of 1.10 of parity");
    text(28, 128, "Each group shows one forecast and its sensitivity band above both observed ratios and their 95% batch intervals.", 14, gray);
    const mids = [430, 770, 1110], half = 151;
    const header = (x, v, anchor) => text(x, 166, v, 14, ink, anchor, true);
    header(28, "Input", "start");
    header(186, "KiB", "end");
    header(240, "t", "end");
    mids.forEach((x, i) => header(x, columnsTxt[i] + (!vm && i === 2 ? "   (unpaired)" : ""), "middle"));
    let y = top;
    for (const section of sections) {
        const [left, right] = section.limits;
        const height = rowHeight * section.rows.length;
        y += 35;
        if (y > top + 35) text(28, y - 10, "Scale changes here", 12, gray, "start", true);
        for (let i = 0; i < 3; i++) {
            const pos = v => {
                need(+v >= left && +v <= right, "ratio outside plotting range " + v);
                return mids[i] - half + 2 * half * Math.log(v / left) / Math.log(right / left);
            };
            rect(pos(near[0]), y, pos(near[1]) - pos(near[0]), height, sky);
            for (const t of section.ticks) {
                line(pos(t), y, pos(t), y + height, t === 1 ? lighter : rule, t === 1 ? 1.4 : 1);
                text(pos(t), y - 10, t, 12, t === 1 ? ink : gray, "middle", t === 1);
            }
            for (const [j, r] of section.rows.entries()) {
                const yy = y + j * rowHeight;
                const label = r.name.replace("test5-", "");
                if (!i) {
                    const newName = j === 0 || r.name !== section.rows[j - 1].name;
                    line(23, yy, 1278, yy, newName ? "#b6cad7" : rule);
                    if (newName) text(28, yy + 26, label, 13, ink, "start", true);
                    text(186, yy + 26, r.k, 13, ink, "end");
                    text(240, yy + 26, r.t, 13, ink, "end");
                }
                const {default: a, jcc32: b} = r.comparisons[i];
                if (!a) {
                    rect(mids[i] - half, yy + 1, 2 * half, rowHeight - 2, "#f6f8fa");
                    const peers = section.rows.filter(v => v.name === r.name && !v.comparisons[i].default);
                    if (r === peers[Math.floor(peers.length / 2)]) {
                        text(mids[i], yy + 26, i === 2 ? "No frozen W5/W3 pair" : "No matched panel",
                            12, gray, "middle");
                    }
                    continue;
                }
                const samples = [
                    ["v5", a.verdict === "PREDICT_ABSTAIN" ? lighter : blue, a.predicted, a.band_lo, a.band_hi],
                    ["D", green, a.observed, a.ci_lo, a.ci_hi],
                    ["J", purple, b.observed, b.ci_lo, b.ci_hi],
                ];
                samples.forEach(([tag, color, center, lo, hi], j) => {
                    const cy = yy + 11 + 11 * j;
                    line(pos(lo), cy, pos(hi), cy, color, j ? 1.6 : 2.2);
                    const note = [r.name, r.k + " KiB", "t" + r.t, columnsTxt[i], tag,
                        Number(center).toFixed(4), "[" + Number(lo).toFixed(4) + ", " + Number(hi).toFixed(4) + "]"];
                    dot(pos(center), cy, j ? 3.3 : 4, color, note.join("  "));
                });
            }
        }
        y += height;
        line(23, y, 1278, y);
    }
    need(y === footer, "lost section");
    text(28, y + 32, vm ?
        "Logarithmic axes change by input group. Each edge uses matched mirrored blocks. The same v5 forecast applies to both layouts." :
        "All W6 comparisons are paired. The last column uses two separate control panels. No cross-panel estimate enters a direct success count.",
        13, gray);
    return finish();
}

function wallErrors(walls, v4, aliases) {
    const rows = walls.filter(w => w.study === "primary");
    const old = new Map(v4.cells.map(c => [aliases.v4[c.cell], c.raw_bytes / c.gbs_central]));
    need(rows.length === 320 && old.size === 223, "wrong W3 or CP11 grid");
    const {text, line, rect, dot, finish} = canvas(1080, 840,
        "W3 on the i9   /   absolute wall error",
        "Each median covers four inputs, both decoders and both layouts. Negative signed error means v5 predicts too little time.");
    for (const [x, label, color] of [[28, "CP11", lighter], [150, "v5", blue]]) {
        dot(x, 97, 5, color);
        text(x + 12, 102, label);
    }
    line(242, 86, 242, 107, rust, 2, {"stroke-dasharray": "4 2"});
    text(254, 102, "15% target");
    text(456, 102, "Total includes the release from the same process.", 13, gray);
    for (const [x, label] of [[28, "Threads"], [112, "Boundary"], [858, "CP11"], [942, "v5"], [1050, "v5 signed"]]) {
        text(x, 143, label, 13, gray, x > 800 ? "end" : "start", true);
    }
    const X = v => {
        need(v >= 0 && v <= 80, "unplottable error");
        return 236 + v * 6.7;
    };
    for (let j = 0; j < 4; j += 2) rect(20, 156 + 157 * j, 1040, 155, "#f4f7fa");
    for (let i = 0; i <= 8; i++) {
        line(X(i * 10), 156, X(i * 10), 782);
        text(X(i * 10), 143, i * 10 + "%", 12, gray, "middle");
    }
    line(X(15), 156, X(15), 782, rust, 1.7, {"stroke-dasharray": "5 4"});
    const labels = [
        ["streaming", "Stream"], ["fresh_4k_call", "4K call"], ["fresh_4k_drop", "4K total"],
        ["fresh_thp_call", "THP call"], ["fresh_thp_drop", "THP total"],
    ];
    [1, 4, 10, 20].forEach((t, j) => {
        for (const [i, [mode, label]] of labels.entries()) {
            const y = 174 + j * 157 + i * 30;
            const group = rows.filter(w => w.key.split("/")[2] === String(t) && w.key.endsWith("/" + mode));
            need(group.length === 16, "unbalanced W3 cell");
            const prev = median(group.map(w => 100 * Math.abs(old.get(w.key) / w.observed_ns - 1)));
            const now = group.map(w => 100 * (w.predicted_ns / w.observed_ns - 1));
            const ae = median(now.map(Math.abs)), sign = median(now);
            if (!i) text(28, y + 5, t, 15, ink, "start", true);
            text(112, y + 5, label);
            line(X(prev), y, X(ae), y, "#a8bac5", 2.6);
            dot(X(prev), y, 5, lighter);
            dot(X(ae), y, 4.5, blue, "", {stroke: "white", "stroke-width": .9});
            text(858, y + 5, prev.toFixed(1) + "%", 13, gray, "end");
            text(942, y + 5, ae.toFixed(1) + "%", 13, blue, "end", true);
            text(1050, y + 5, (sign > 0 ? "+" : "") + sign.toFixed(1) + "%", 13, ink, "end");
        }
    });
    line(20, 792, 1060, 792);
    text(28, 818, "The target applies to the pooled median. Each slice above has 16 wall measurements.", 13, gray);
    return finish();
}

function plots(data) {
    const walls = readTsv(data.walls), pairs = readTsv(data.pairs), extra = readTsv(data.exploratory);
    return {
        "primary.svg": wallErrors(walls, data.v4, data.aliases),
        "retained.svg": streams(false, pairs, extra),
        "vm.svg": streams(true, pairs, extra),
    };
}

const root = fileURLToPath(new URL("../", import.meta.url));
const read = name => readFileSync(root + name, "utf8");
const tsv = name => read("evidence/v5/readback/" + name + ".tsv");
const files = plots({
    walls: tsv("walls"), pairs: tsv("pairs"), exploratory: tsv("exploratory"),
    v4: JSON.parse(read("i9_calibration/predictions_frozen_v4_contrasts.json")),
    aliases: JSON.parse(read("evidence/v5/frozen/i9/legacy_labels.json")),
});
const dest = process.argv[2];
need(dest && process.argv.length === 3, "usage: node v5/views.mjs NEW_DIRECTORY");
mkdirSync(dest);
for (const [name, body] of Object.entries(files)) writeFileSync(join(dest, name), body, {flag: "wx"});
