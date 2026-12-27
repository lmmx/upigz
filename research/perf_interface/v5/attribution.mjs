import {throws} from "node:assert/strict";
import {readFileSync} from "node:fs";

// Exact algebra on the public readback. Each API boundary and release
// is accounted for once per position. No price or prediction is generated.
const numeric = x => {
    const v = Number(x);
    if (!Number.isFinite(v) || x === "") throw new Error("bad numerical field");
    return v;
};
const check = (condition, why) => { if (!condition) throw new Error(why); };
const mean = a => a.reduce((x, y) => x + y, 0) / a.length;
const median = values => {
    const a = [...values].sort((u, v) => u - v);
    return (a[(a.length - 1) >> 1] + a[a.length >> 1]) / 2;
};
const id = (row, key = row.key) => [row.study, row.panel, row.layout, key].join("|");

function parse(tsv, key = id) {
    const [header, ...input] = tsv.trimEnd().split(/\r?\n/);
    const names = header.split("\t");
    const index = new Map();
    for (const line of input) {
        const fields = line.split("\t");
        check(names.length === fields.length, "truncated ledger");
        const row = Object.fromEntries(names.map((name, i) => [name, fields[i]]));
        check(!index.has(key(row)), "duplicate key");
        index.set(key(row), row);
    }
    return index;
}

function decompose(index) {
    const endpoints = [];
    const reached = new Set();
    for (const row of index.values()) {
        if (row.key.endsWith("_drop")) continue;
        const [corpus, decoder, threads, kib, boundary] = row.key.split("/");
        const fresh = boundary.endsWith("_call");
        check(fresh || boundary === "streaming", "unknown boundary");
        const call = numeric(row.observed_ns), predicted = numeric(row.predicted_ns);
        const cpu = numeric(row.api_cpu_ns), slots = numeric(row.occupied_slots);
        check(Math.min(call, predicted, cpu, slots) > 0, "bad clocks or slot time");
        const concurrency = cpu / call, busy = slots * predicted;
        const work = (cpu - busy) * (1 / slots + 1 / concurrency) / 2;
        const overlap = (cpu + busy) * (1 / concurrency - 1 / slots) / 2;
        check(Math.abs(work + overlap - (call - predicted)) < 1e-4, "broken API identity");
        const base = {study: row.study, panel: row.panel, layout: row.layout,
            verdict: row.producer_verdict, corpus, decoder, threads: numeric(threads), kib: numeric(kib)};
        const add = (r, y, x, release, remainder) => {
            const residual = y - x;
            check(Math.abs(residual - work - overlap - release - remainder) < 1e-4,
                "broken accounting identity");
            reached.add(id(r));
            endpoints.push({...base, key: r.key, boundary: r.key.split("/").at(-1),
                y, x, call, predicted, work, overlap, release, remainder, residual, slots, concurrency, cpu, busy,
                drop: numeric(row.release_ns), faults: numeric(row.minflt)});
        };
        add(row, call, predicted, 0, 0);
        if (!fresh) continue;
        const inc = index.get(id(row, row.key.replace(/_call$/, "_drop")));
        check(inc && ["api_cpu_ns", "occupied_slots", "release_ns", "minflt",
            "producer_verdict", "producer_aa"].every(k => row[k] === inc[k]), "unmatched inclusive clock");
        const y = numeric(inc.observed_ns), x = numeric(inc.predicted_ns);
        const drop = numeric(row.release_ns);
        check(y >= call && x >= predicted && drop >= 0, "negative release");
        add(inc, y, x, drop - (x - predicted), y - call - drop);
    }
    check(index.size === reached.size, "unmatched position");
    return endpoints;
}

function summarize(rows) {
    const n = rows.length;
    const result = {n};
    for (const field of ["work", "overlap", "release", "remainder", "residual"]) {
        const pct = rows.map(r => 100 * r[field] / r.y);
        result[field + "_pp"] = mean(pct);
        result[field + "_median_abs_pp"] = median(pct.map(Math.abs));
    }
    const total = result.work_pp + result.overlap_pp + result.release_pp + result.remainder_pp;
    check(Math.abs(total - result.residual_pp) < 1e-8, "bad aggregate");
    return result;
}

// The log error of B/A is the log error of B minus that of A. Use API
// clocks only for resource use. Account for the inclusive expansion last.
function paired(walls, pairs) {
    const ix = new Map(walls.map(r => [id(r), r]));
    const result = [];
    for (const p of pairs.values()) {
        const a = ix.get(id(p, p.a)), b = ix.get(id(p, p.b));
        check(a && b && a.boundary === b.boundary && a.corpus === b.corpus &&
            a.verdict === b.verdict && a.verdict === p.producer_verdict, "mismatched pair");
        const x = numeric(p.predicted), y = numeric(p.observed);
        check(Math.abs(b.x / a.x / x - 1) < 2e-8 && Math.abs(b.y / a.y / y - 1) < 2e-8,
            "broken paired ratio");
        const delta = f => 100 * Math.log(f(b) / f(a));
        const work = delta(r => r.busy / r.cpu);
        const overlap = delta(r => r.concurrency / r.slots);
        const release = delta(r => (r.x / r.predicted) / (r.y / r.call));
        const residual = 100 * Math.log(x / y);
        check(Math.abs(work + overlap + release - residual) < 3e-6, "broken log identity");
        const close = numeric(p.measured_close) === 1, hit = numeric(p.forced_hit) === 1;
        const call = p.decision !== "SKIP";
        check((Math.max(y, 1 / y) <= 1.10) === close &&
            ((x - 1) * (y - 1) > 0) === hit && (!call || hit === (p.decision === "HIT")),
            "rounding changed a direction or subset");
        result.push({study: p.study, id: p.id, layout: p.layout, corpus: a.corpus,
            threads: a.threads, boundary: a.boundary, decoderA: a.decoder, decoderB: b.decoder,
            valid: a.verdict !== "INVALID", close, call, hit, work, overlap, release, residual});
    }
    return result;
}

function ratioSummary(rows) {
    const result = {n: rows.length, forced: rows.filter(r => r.hit).length,
        called: rows.filter(r => r.call).length, correct: rows.filter(r => r.call && r.hit).length};
    for (const field of ["work", "overlap", "release", "residual"]) {
        const values = rows.map(r => r[field]);
        result[field + "_log"] = mean(values);
        result[field + "_median_abs_log"] = median(values.map(Math.abs));
    }
    result.counteracting = rows.filter(r => r.work * r.overlap < 0).length;
    return result;
}

function split(rows, field, report) {
    const groups = new Map();
    for (const r of rows) {
        const k = r[field];
        if (!groups.has(k)) groups.set(k, []);
        groups.get(k).push(r);
    }
    return Object.fromEntries([...groups.keys()].sort().map(k => [k, report(groups.get(k))]));
}

function wallReport(rows) {
    const api = rows.filter(r => !r.boundary.endsWith("_drop"));
    const result = {boundary: split(rows, "boundary", summarize),
        api_threads: split(api, "threads", summarize), api_decoder: split(api, "decoder", summarize)};
    if (rows[0].study === "primary") {
        result.api_detail = split(api, "boundary", a => split(a, "decoder", summarize));
    }
    if (rows[0].study === "vm") {
        result.api_detail = split(api, "boundary", a => split(a, "threads", summarize));
    }
    if (rows.some(r => r.verdict === "INVALID")) {
        result.valid_boundary = split(rows.filter(r => r.verdict !== "INVALID"), "boundary", summarize);
    }
    return result;
}

function pairReport(rows) {
    const result = {all: ratioSummary(rows), boundary: split(rows, "boundary", ratioSummary)};
    const valid = rows.filter(r => r.valid);
    const close = valid.filter(r => r.close);
    const stream = valid.filter(r => r.boundary === "streaming");
    const mistakes = valid.filter(r => r.call && !r.hit);
    if (valid.length !== rows.length) result.valid = ratioSummary(valid);
    if (close.length) result.valid_close = ratioSummary(close);
    if (stream.length) result.valid_stream_threads = split(stream, "threads", ratioSummary);
    if (rows[0].study === "retained") {
        const high = stream.filter(r => r.decoderB === "w3_m3a_lin_composed" || r.decoderB === "w5_highthread");
        check(high.length === 84, "unexpected retained streaming coverage");
        result.high_stream_threads = split(high, "threads", ratioSummary);
        result.high_stream_wrong_signs = split(high.filter(r => !r.hit), "threads", ratioSummary);
    }
    if (mistakes.length) result.wrong_calls = mistakes;
    return result;
}

function attribution(wallText, pairText) {
    const rows = decompose(parse(wallText));
    const pairs = paired(rows, parse(pairText, p => id(p, p.id)));
    check(rows.length === 1238 && pairs.length === 796, "unexpected readback coverage");
    return {wall_positions: split(rows, "study", wallReport), ratios: split(pairs, "study", pairReport)};
}

function selfTest() {
    const key = "example/decoder/1/256/fresh_4k_";
    const row = {key: key + "call", observed_ns: "30", predicted_ns: "20", api_cpu_ns: "60",
        occupied_slots: "3", release_ns: "7", minflt: "1"};
    const inc = {...row, key: key + "drop", observed_ns: "38", predicted_ns: "24"};
    const index = new Map([row, inc].map(r => [id(r), r]));
    const parts = decompose(index);
    check(parts[0].work === 0 && Math.abs(parts[0].overlap - 10) < 1e-10 &&
        parts[1].release === 3 && parts[1].remainder === 1, "wrong attribution");
    throws(() => decompose(new Map([[id(row), row]])), /unmatched inclusive/);
    inc.api_cpu_ns = "58";
    throws(() => decompose(index), /unmatched inclusive/);
    throws(() => parse("study\tkey\na\tb\na\tb\n"), /duplicate key/);
}

selfTest();
const source = name => readFileSync(new URL("../evidence/v5/readback/" + name + ".tsv", import.meta.url), "utf8");
const results = attribution(source("walls"), source("pairs"));
console.log(JSON.stringify(results, (_, x) => typeof x === "number" ? Number(x.toFixed(6)) : x, 2));
