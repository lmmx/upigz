import {deepStrictEqual} from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {readFileSync} from "node:fs";
import {fileURLToPath} from "node:url";

// Independent check of the frozen central results and sensitivity to losing
// one complete sample cluster. No fitting, decoder, queue or network access.
// The CP28 measurement intervals and decision rule stay unchanged.
const A = "PREDICT_A_FASTER", B = "PREDICT_B_FASTER", SKIP = "PREDICT_ABSTAIN";
const M3 = "w3_m3a_lin_composed", M0 = "w3_m0_branchless_composed";
const layouts = ["default", "jcc32"];

function check(test, msg) {
    if (!test) throw new Error(msg);
}

function groups(rows, fn) {
    const result = new Map();
    for (const r of rows) {
        const k = fn(r);
        if (!result.has(k)) result.set(k, []);
        result.get(k).push(r);
    }
    return result;
}

function split(rows, fn, summarize) {
    const grouped = [...groups(rows, fn)].sort(([a], [b]) => a > b ? 1 : a < b ? -1 : 0);
    return Object.fromEntries(grouped.map(([k, v]) => [k, summarize(v)]));
}

function median(xs) {
    if (!xs.length) return null;
    xs.sort((a, b) => a - b);
    return (xs[(xs.length - 1) >> 1] + xs[xs.length >> 1]) / 2;
}

function indexed(rows, key = "key") {
    const table = new Map(rows.map(r => [r[key], r]));
    check(table.size === rows.length, "duplicate " + key);
    return table;
}

const med = (rows, fn) => median(rows.map(fn));
const pct = r => 100 * (r - 1);
const ae = (x, y) => Math.abs(pct(x / y));
const close = v => v >= 1 / 1.10 && v <= 1.10;
const side = v => v > 1 ? A : v < 1 ? B : "TIE";
const code = (...args) => args.join("|");

function panelName(p) {
    const body = [p.mode, p.how.replace("/", "+"), p.corpus, p.threads].join("-");
    return p.ctrl ? p.route + "-" + body + "-vs-" + p.ctrl.replaceAll(":", "_") : body;
}

// Assign the control its actual decoder, worker count and chunk size.
// W6 can face a different control at the same candidate setting.
function endpoint(plan, p, role) {
    const control = role === "ctrl";
    const spec = p.ctrl ? p[control ? "ctrl" : "cand"].replaceAll(":", "/") :
        [control ? M0 : M3, p.threads, plan.corpora[p.corpus].chunk_kib].join("/");
    const mode = p.mode === "stream" ? "streaming" :
        p.how === "calloc_4k" ? "fresh_4k_call" : "fresh_thp_call";
    return [p.corpus, spec, mode].join("/");
}

function measurements(study, trials, plan, model) {
    const vm = study === "vm";
    const lookup = new Map(plan?.panels.map((p, i) => [panelName(p), i]));
    if (!vm) check(lookup.size === plan.panels.length, "ambiguous registration");
    const series = new Map();
    const quota = [];
    let processes = 0, replicas = 0, api = 0;
    for (const r of trials) {
        const s = vm ? r.result : r;
        const i = vm ? 0 : lookup.get(r.panel);
        const p = vm ? null : plan.panels[i];
        const [role, suffix] = vm ? [] : r.arm.split("-");
        if (!vm) {
            check(p && r.termination === "success" && r.threads === p.threads, "invalid trial");
            check(["ctrl", "cand", "same"].includes(role) && ["D", "J"].includes(suffix), "invalid arm");
            const input = plan.corpora[p.corpus];
            check(s.hash === input.hash && s.out_bytes === input.raw_bytes, "invalid output");
        } else {
            if (r.quota.nr_throttled !== 0) {
                quota.push({key: r.key, layout: r.layout, aa: r.aa, step: r.step, ...r.quota});
            }
            check(r.step === processes && r.block >= 0 && r.block < 12, "bad trial order");
        }
        const label = vm ? r.key : endpoint(plan, p, role);
        const layout = vm ? r.layout : suffix === "D" ? layouts[0] : layouts[1];
        const same = vm ? r.aa : role === "same";
        const fresh = !label.endsWith("/streaming");
        const calls = fresh ? 1 : vm ? 3 : Number(p.how.split("/")[1]);
        const cluster = vm ? Math.floor(r.block / 2) : r.batch;
        const round = vm ? r.block % 2 : r.round - r.batch * plan.rounds_per_batch;
        const n = vm ? 6 : p.batches, m = vm ? 2 : plan.rounds_per_batch;
        check(layouts.includes(layout) && model.has(label) && n > 1, "unknown condition");
        check(cluster >= 0 && cluster < n && round >= 0 && round < m, "bad replication");
        check(s.api_ms.length === calls && s.cpu_ms.length === calls, "wrong counter count");
        check(s.drop_ms >= 0 && (fresh || s.drop_ms === 0), "bad release");
        check(s.out_bytes === model.get(label).raw_bytes, "wrong boundary length");
        const id = code(i, label, layout, same);
        if (!series.has(id)) {
            series.set(id, { i, label, layout, same, n, m, p, chunks: Array.from({length: n}, () => new Map()) });
        }
        const batch = series.get(id).chunks[cluster];
        check(!batch.has(round) && s.api_ms.every(v => v > 0 && Number.isFinite(v)), "invalid sample");
        batch.set(round, s);
        processes++;
        replicas += Number(same);
        api += calls;
    }
    const expected = { vm: [4080, 288], w3: [67536, 22512], w6: [71280, 23760] };
    const [count, aa] = expected[study];
    check(count === processes && aa === replicas, "wrong sample size");
    return {series, quota, counts: {processes, replicas, api}};
}

function summarizeArm(arm, inclusive) {
    const {chunks, m} = arm;
    check(chunks.every(b => b.size === m), "incomplete batch");
    const values = chunks.map(batch => [...batch.values()].flatMap(s =>
        s.api_ms.map(x => (x + (inclusive ? s.drop_ms : 0)) * 1e6)));
    const all = chunks.flatMap(batch => [...batch.values()]);
    const cpu = median(all.flatMap(s => s.cpu_ms.map(v => v * 1e6)));
    const drop = med(all, s => s.drop_ms * 1e6);
    const faults = median(all.flatMap(s => s.minflt));
    const observed = median(values.flat());
    // Delete matched blocks simultaneously in both arms. A block holds every
    // call of a process, and every round of its batch or mirrored VM pair.
    const leave = values.map((_, i) => median(values.flatMap((v, j) => i === j ? [] : v)));
    return {cpu, drop, faults, observed, leave};
}

function armRows(series, model, paths, outcomes) {
    const walls = new Map();
    for (const arm of series.values()) {
        const {i, label, layout, same, p} = arm;
        const path = paths.get(label);
        for (const inclusive of label.endsWith("_call") ? [false, true] : [false]) {
            const key = inclusive ? label.replace(/_call$/, "_drop") : label;
            const forecast = model.get(key);
            check(forecast && path, "missing price " + key);
            const [corpus, decoder, t, kib, boundary] = key.split("/");
            const route = p?.route ?? null, how = p?.how ?? null;
            const valid = !route || outcomes[route + " " + p.mode].verdict !== "INVALID";
            const data = summarizeArm(arm, inclusive);
            walls.set(code(i, key, layout, same), {
                i, key, layout, same, inclusive, corpus, decoder, t: Number(t), kib: Number(kib),
                boundary, route, how, valid, path, forecast, ...data,
            });
        }
    }
    return walls;
}

function pair(p, a, b) {
    check(a && b && a.i === b.i && a.layout === b.layout && a.leave.length === b.leave.length,
        "missing or mismatched pair " + p.id);
    const x = p.central, y = b.observed / a.observed;
    check(Math.abs(x - b.forecast.central / a.forecast.central) < 1e-8 * x, "wrong pair price");
    check((p.low > 1 ? A : p.high < 1 ? B : SKIP) === p.verdict, "wrong abstention");
    const calls = p.verdict !== SKIP;
    const sign = side(y), prediction = side(x);
    const loo = a.leave.map((v, i) => b.leave[i] / v);
    const stable = sign !== "TIE" && loo.every(v => side(v) === sign);
    const regret = prediction === A ? Math.max(0, pct(1 / y)) :
        prediction === B ? Math.max(0, pct(y)) : null;
    const driver = Object.entries(p.components).sort(([, x], [, y]) => y - x)[0][0];
    return {p, a, b, x, y, calls, hit: prediction !== "TIE" && sign === prediction, stable, regret,
        low: Math.min(...loo), high: Math.max(...loo), driver};
}

function matched(study, pairs, walls) {
    const measured = [];
    for (const p of pairs) {
        if (study === "w3" && !(p.source === "v4" && p.group === "w3_m3a_vs_m0")) continue;
        if (study === "w6" && p.source !== "registration_w6") continue;
        for (const layout of layouts) {
            const i = study === "w6" ? Number(p.id.split("/")[1]) :
                study === "vm" ? 0 : [...walls.values()].find(w => w.key === p.a && !w.same)?.i;
            const get = key => walls.get(code(i, key, layout, false));
            measured.push(pair(p, get(p.a), get(p.b)));
        }
    }
    const expected = {vm: 404, w3: 160, w6: 232};
    check(measured.length === expected[study], "incomplete comparisons");
    return measured;
}

function unique(rows) {
    // The same condition can face more than one opponent. For absolute
    // wall error, each distinct protocol and layout gets one observation.
    const buckets = groups(rows, w => code(w.key, w.layout, w.how));
    return [...buckets.values()].map(v => ({...v[0], observed: med(v, w => w.observed)}));
}

function absolute(rows) {
    if (!rows.length) return {n: 0};
    const residuals = rows.map(r => pct(r.forecast.central / r.observed));
    const ordered = residuals.map(Math.abs).sort((a, b) => a - b);
    const rank = .9 * (ordered.length - 1), i = Math.floor(rank);
    const mean = f => rows.reduce((acc, v) => acc + f(v), 0) / rows.length;
    return {
        measured_above_band: rows.filter(r => r.observed > r.forecast.high).length,
        measured_below_band: rows.filter(r => r.observed < r.forecast.low).length,
        band_outside_15pct: rows.filter(r => r.forecast.high <= .85 * r.observed ||
            r.forecast.low >= 1.15 * r.observed).length,
        n: rows.length, median_wall_pct: median(ordered), signed_pct: median(residuals),
        p90_wall_pct: ordered[i] + (rank - i) * (ordered[Math.ceil(rank)] - ordered[i]),
        throughput_mape_pct: mean(w => ae(w.observed, w.forecast.central)),
        covered: rows.filter(w => w.forecast.low <= w.observed && w.observed <= w.forecast.high).length,
    };
}

function component(rows) {
    const only = rows.filter(r => !r.inclusive);
    const fresh = only.filter(r => r.boundary !== "streaming");
    const occupied = r => r.path.totals.busy_ns / r.cpu;
    const concurrency = r => r.path.totals.busy_ns / r.forecast.central / (r.cpu / r.observed);
    for (const r of only) {
        check(Math.abs(occupied(r) / concurrency(r) - r.forecast.central / r.observed) < 1e-8,
            "bad parallelism identity");
    }
    return {
        n: only.length,
        median_api_error_pct: med(only, r => pct(r.forecast.central / r.observed)),
        median_occupied_error_pct: med(only, r => pct(occupied(r))),
        median_concurrency_error_pct: med(only, r => pct(concurrency(r))),
        median_occupied_slots: med(only, r => r.path.totals.busy_ns / r.forecast.central),
        median_cpu_over_wall: med(only, r => r.cpu / r.observed),
        n_with_release: fresh.filter(r => r.drop > 0).length,
        median_predicted_over_actual_release: med(fresh.filter(r => r.drop > 0), r => r.path.release_ns / r.drop),
        median_release_over_api_pct: med(fresh, r => 100 * r.drop / r.observed),
        hot_bound_above_observed: only.filter(r => r.path.totals.phase_bound_ns > r.observed).length,
    };
}

function rank(rows) {
    const called = rows.filter(r => r.calls), stable = rows.filter(r => r.stable);
    const good = v => v.filter(r => r.hit).length;
    const regrets = called.map(r => r.regret);
    return {
        n: rows.length, forced_correct: good(rows), called: called.length, correct: good(called),
        abstain: rows.length - called.length, measured_ties: rows.filter(r => r.y === 1).length,
        ratio_covered: rows.filter(r => r.p.low <= r.y && r.y <= r.p.high).length,
        ratio_median_abs_pct: med(rows, r => ae(r.x, r.y)),
        stable: stable.length, stable_forced_correct: good(stable),
        stable_called: stable.filter(r => r.calls).length, stable_correct: good(stable.filter(r => r.calls)),
        max_called_regret_pct: regrets.length ? Math.max(...regrets) : null,
        max_abstained_forced_regret_pct: rows.some(r => !r.calls && r.regret !== null) ?
            Math.max(...rows.filter(r => !r.calls && r.regret !== null).map(r => r.regret)) : null,
    };
}

function decisions(rows) {
    return {
        all: rank(rows),
        observed_close: rank(rows.filter(r => close(r.y))),
        forecast_close: rank(rows.filter(r => close(r.x))),
        widest_source_abstained: split(rows.filter(r => !r.calls), r => r.driver, v => v.length),
    };
}

function changes(rows, pairs, scenarios) {
    const result = {};
    scenarios.forEach(({name}, j) => {
        if (!name.startsWith("no_") && !["serialized_fills", "skip_discards"].includes(name)) return;
        const x = w => w.forecast.scenario_ns[j];
        const predicted = r => x(r.b) / x(r.a);
        const right = r => predicted(r) !== 1 && side(predicted(r)) === side(r.y);
        result[name] = {
            median_wall_pct: med(rows, r => ae(x(r), r.observed)),
            median_price_removed_pct: med(rows, r => 100 * (1 - x(r) / r.forecast.central)),
            median_ratio_abs_pct: med(pairs, r => ae(predicted(r), r.y)),
            forced_correct: pairs.filter(right).length,
            sign_changes: pairs.filter(r => side(predicted(r)) !== side(r.x)).length,
            hits_lost: pairs.filter(r => r.hit && !right(r)).length,
            hits_gained: pairs.filter(r => !r.hit && right(r)).length,
        };
    });
    return result;
}

function misses(rows) {
    return rows.filter(r => r.calls && !r.hit).map(r => ({
        a: r.a.key, b: r.b.key, layout: r.a.layout,
        forecast: [r.p.low, r.x, r.p.high], observed: r.y,
        omitted_range: [r.low, r.high], observed_regret_pct: r.regret,
        forecast_cost_ratio: r.b.path.totals.busy_ns / r.a.path.totals.busy_ns,
        actual_cpu_ratio: r.b.cpu / r.a.cpu,
        forecast_concurrency_ratio: r.b.path.totals.busy_ns / r.b.path.wall_ns /
            (r.a.path.totals.busy_ns / r.a.path.wall_ns),
        actual_concurrency_ratio: r.b.cpu / r.b.observed / (r.a.cpu / r.a.observed),
    }));
}

// Only API durations enter this partition. Service is counted once, at
// the first constraint on the simulated critical path. A minimum possible
// schedule at solo prices is a separate lower bound, not another charge.
function pathCosts(api) {
    const fractions = fn => api.reduce((s, r) => s + fn(r) / r.forecast.central, 0) * 100 / api.length;
    const costs = Object.fromEntries(Object.keys(api[0].path.mechanism).sort().map(k =>
        [k, fractions(r => r.path.mechanism[k])]));
    const total = d => Object.values(d).reduce((a, b) => a + b, 0);
    check(Math.abs(total(costs) - 100) < 1e-6, "bad service accounting");
    const lower = Object.fromEntries(["slot_floor_ns", "affinity_increment_ns", "precedence_increment_ns"]
        .map(k => [k, fractions(r => r.path.totals[k])]));
    check(Math.abs(total(lower) - fractions(r => r.path.totals.phase_bound_ns)) < 1e-6, "bad bound");
    return {n: api.length, mean_wall_share_pct: costs, lower_bound_shares_pct: lower, lower_pct: total(lower)};
}

// In a stream ratio B/A, wall = occupied time / occupied slots.
// Apply the same decomposition to observed process CPU and CPU/wall.
function relativeCost(rows) {
    const occupancy = r => r.path.totals.busy_ns / r.cpu;
    const concurrency = r => occupancy(r) * r.observed / r.forecast.central;
    const work = r => occupancy(r.b) / occupancy(r.a);
    const slots = r => concurrency(r.b) / concurrency(r.a);
    for (const r of rows) {
        check(!r.a.inclusive && Math.abs(work(r) / slots(r) - r.x / r.y) < 1e-8, "bad ratio decomposition");
    }
    return {
        n: rows.length, forced_correct: rows.filter(r => r.hit).length,
        signed_error_pct: med(rows, r => pct(r.x / r.y)),
        occupied_time_ratio_error_pct: med(rows, r => pct(work(r))),
        concurrency_ratio_error_pct: med(rows, r => pct(slots(r))),
    };
}

function streamCost(rows) {
    return {all: relativeCost(rows), wrong_signs: relativeCost(rows.filter(r => !r.hit))};
}

// Descriptive cross-panel changes. The two measurements are not paired
// processes. Do not score them as registered contrasts or assign a paired CI.
function hardware(rows, scenarios) {
    const byKey = new Map(rows.map(r => [code(r.key, r.layout), r]));
    const compare = (a, other) => {
        const b = byKey.get(code(other, a.layout));
        check(b && a.forecast.raw_bytes === b.forecast.raw_bytes, "unmatched hardware control");
        return {a, b, x: b.forecast.central / a.forecast.central, y: b.observed / a.observed};
    };
    function report(changes) {
        const altered = name => {
            const i = scenarios.findIndex(s => s.name === name);
            check(i > 0, "missing scenario");
            return med(changes, r => r.b.forecast.scenario_ns[i] / r.a.forecast.scenario_ns[i]);
        };
        const api = changes.filter(r => !r.a.inclusive);
        return {
            n: changes.length, predicted: med(changes, r => r.x), observed: med(changes, r => r.y),
            predicted_ties: changes.filter(r => r.x === 1).length,
            forced_hits: changes.filter(r => r.x !== 1 && side(r.x) === side(r.y)).length,
            n_api: api.length,
            cpu_a_over_b: med(api, r => r.a.cpu / r.b.cpu),
            measured_concurrency_a_over_b: med(api, r => r.a.cpu / r.a.observed / (r.b.cpu / r.b.observed)),
            no_smt: altered("no_smt"), no_scheduling: altered("no_scheduling"),
            no_page_or_release: altered("no_page_or_release"),
        };
    }
    const workers = rows.filter(w => w.t === 20).map(w => compare(w, w.key.replace("/20/", "/10/")));
    const huge = rows.filter(w => w.boundary.startsWith("fresh_thp"))
        .map(w => compare(w, w.key.replace("fresh_thp", "fresh_4k")));
    const fresh = rows.filter(w => w.boundary === "fresh_4k_call")
        .map(w => compare(w, w.key.replace("fresh_4k_call", "streaming")));
    check(workers.length === 80 && huge.length === 128 && fresh.length === 64, "incomplete changes");
    return {
        t20_vs_t10: report(workers), by_input: split(workers, r => r.a.corpus, report),
        thp_vs_4k: report(huge), fresh_vs_stream: report(fresh),
    };
}

function repeated(primary, retained) {
    const key = w => code(w.key, w.layout, w.how);
    const earlier = new Map(primary.map(r => [key(r.a), r.a]));
    const shared = retained.map(r => r.b).filter(w => earlier.has(key(w))).map(w => {
        const a = earlier.get(key(w));
        check(a.forecast.central === w.forecast.central, "different prices for repeated controls");
        return {boundary: a.boundary, drift: pct(w.observed / a.observed),
            early: pct(a.forecast.central / a.observed), late: pct(w.forecast.central / w.observed)};
    });
    check(shared.length === 62, "changed W3 readback overlap");
    function report(items) {
        return {
            n: items.length, median_change_pct: med(items, r => r.drift),
            median_abs_change_pct: med(items, r => Math.abs(r.drift)),
            max_abs_change_pct: Math.max(...items.map(r => Math.abs(r.drift))),
            earlier_bias_pct: med(items, r => r.early), later_bias_pct: med(items, r => r.late),
        };
    }
    const candidates = [...groups(retained.map(r => r.a), key).values()].filter(g => g.length > 1);
    const ranges = candidates.map(g => {
        const v = g.map(w => w.observed);
        return pct(Math.max(...v) / Math.min(...v));
    });
    return {
        w3_repeated: {all: report(shared), by_boundary: split(shared, r => r.boundary, report)},
        w6_multiple_opponents: {n: ranges.length, median_span_pct: median(ranges), max_span_pct: Math.max(...ranges)},
    };
}

function summarize(study, counts, walls, measured, scenarios) {
    const rows = [...walls.values()].filter(w => !w.same);
    const individual = unique(rows);
    const api = rows.filter(w => !w.inclusive);
    const result = {
        counts, positions: rows.length, scores: absolute(individual),
        by_boundary: split(individual, w => w.boundary, absolute),
        by_layout: split(individual, w => w.layout, absolute),
        by_decoder: split(individual, w => w.decoder, absolute),
        rank: decisions(measured),
        comparisons: split(measured, r => r.p.group, decisions),
        incorrect_calls: misses(measured),
        occupancy_positions: {
            all: component(api),
            workers: split(api, w => w.t, component),
            boundary: split(api, w => w.boundary, component),
            decoder: split(api, w => w.decoder, component),
        },
        critical_path: {
            all: pathCosts(api),
            workers: split(api, w => w.t, pathCosts),
            boundary: split(api, w => w.boundary, pathCosts),
        },
        ablations: changes(individual, measured, scenarios),
    };
    if (study === "w3") result.hardware = hardware(rows, scenarios);
    if (study === "w6") {
        const stream = measured.filter(r => r.a.route === "stream");
        result.relative_stream_cost = split(stream, r => r.a.t, streamCost);
        result.by_route = split(measured, r => r.a.route, v => ({
            wall: absolute(unique(v.flatMap(r => [r.a, r.b]))),
            rank: decisions(v),
            valid: v.every(r => r.a.valid),
        }));
        result.producer_valid = {
            scores: absolute(unique(rows.filter(w => w.valid))),
            rank: decisions(measured.filter(r => r.a.valid)),
        };
    }
    return result;
}


// Link every checked output to its pinned input, the decoded SHA-256
// and one observed panel/role. Keep the original process hashes as a
// second check on the timed runs. W3's old child has no path fields.
function exactness(study, plan, series, paths, checks, inputs) {
    const lookup = new Map(plan?.panels.map((p, i) => [panelName(p), i]));
    const seen = new Set(), geometry = [];
    for (const row of checks) {
        const vm = study === "vm";
        const i = vm ? 0 : lookup.get(row.panel);
        const [role, suffix] = vm ? [] : row.arm.split("-");
        if (!vm) {
            check(i !== undefined && ["cand", "same", "ctrl"].includes(role) &&
                ["D", "J"].includes(suffix) && row.termination === "success", "invalid exactness arm");
        }
        const layout = vm ? row.layout : layouts[Number(suffix === "J")];
        const label = vm ? row.key : endpoint(plan, plan.panels[i], role);
        const key = code(i, label, layout, role === "same");
        const s = series.get(key);
        check(s && !seen.has(key), "unmatched or duplicate exactness record");
        seen.add(key);
        const record = vm ? row.result : row;
        const [name, decoder, , , boundary] = label.split("/");
        const expected = inputs[name];
        check(record.sha256 === expected.raw_sha256 && record.out_bytes === expected.raw_bytes,
            "wrong decoded SHA-256 or length");
        for (const replicate of vm ? [s, series.get(code(i, label, layout, true))] : [s]) {
            if (!replicate) continue;
            for (const chunk of replicate.chunks) {
                for (const trial of chunk.values()) {
                    check(trial.hash === record.hash && trial.out_bytes === record.out_bytes,
                        "inconsistent timed output");
                }
            }
        }
        if (study === "w3") continue;
        const path = paths.get(label);
        if (decoder === "w6_retained") {
            const high = path.path === decoder;
            const route = {w6_retained: "HighThread", w5_direct_1t: "Direct1t",
                w5_split_direct_2t: "SplitDirect2t"}[path.path];
            check(route && record.path === route &&
                record.chunks_kept === (high ? path.input.surviving : 0) &&
                record.fp_recoveries === (high ? path.input.rejected : 0) &&
                record.direct_c0 === Number(high && boundary === "streaming"), "W6 path mismatch");
            geometry.push(route);
        } else {
            check(record.path === decoder, "wrong control path");
        }
    }
    const expected = {w3: 288, w6: 486, vm: 316}[study];
    check(seen.size === expected && seen.size === [...series.values()].filter(
        arm => study !== "vm" || !arm.same).length, "incomplete exactness records");
    return {outputs: seen.size, w6_routes: split(geometry, name => name, rows => rows.length)};
}

// Each cumulative reading is taken after the batch. Differences can
// include activity between batches. There is no baseline for batch zero.
function temperatures(plan, batches, measured) {
    const lookup = new Map(plan.panels.map((p, i) => [panelName(p), i]));
    const marked = plan.panels.map(() => []);
    const seen = new Set();
    let previous, increments = 0, peak = -Infinity;
    for (const r of batches) {
        const i = lookup.get(r.panel);
        const id = code(i, r.index);
        check(i !== undefined && Number.isInteger(r.index) &&
            r.index >= 0 && r.index < plan.panels[i].batches && !seen.has(id),
            "unregistered or repeated batch");
        seen.add(id);
        check(Number.isInteger(r.core_throttles) && r.core_throttles >= 0, "bad throttle count");
        if (r.package_c !== null) peak = Math.max(peak, r.package_c);
        if (previous) {
            const delta = r.core_throttles - previous.core_throttles;
            check(delta >= 0 && r.at > previous.at, "batch counters out of order");
            if (delta > 0) marked[i].push(r.index);
            increments += delta;
        }
        previous = r;
    }
    check(seen.size === plan.panels.reduce((n, p) => n + p.batches, 0), "missing batch");
    function details(rows) {
        const touched = rows.filter(r => marked[r.a.i].length > 0);
        const missed = rows.filter(r => !r.hit);
        const variations = touched.flatMap(r => marked[r.a.i].map(j => {
            const y = r.b.leave[j] / r.a.leave[j];
            return {change: ae(y, r.y), flip: side(y) !== side(r.y), call: r.calls};
        }));
        return {
            rows: rows.length, rows_with_mark: touched.length,
            forced_misses: missed.length, misses_with_mark: touched.filter(r => !r.hit).length,
            marked_omissions: variations.length, median_ratio_move_pct: med(variations, v => v.change),
            max_ratio_move_pct: variations.length ? Math.max(...variations.map(v => v.change)) : null,
            observed_sign_flips: variations.filter(v => v.flip).length,
            called_sign_flips: variations.filter(v => v.flip && v.call).length,
        };
    }
    const stream = measured.filter(r => r.a.boundary === "streaming" && (!r.a.route || r.a.route === "stream"));
    return {batches: seen.size, counter_transitions: seen.size - 1, increments, max_package_c: peak,
        marked_batches: marked.flat().length, panels_with_mark: marked.filter(js => js.length).length,
        all: details(measured), stream_by_candidate_threads: split(stream, r => r.a.t, details)};
}

// A separate implementation of the receipt join checks the primary point
// estimates. These deletion ranges are diagnostics, never confidence limits.
function analyze(study, modelRows, pathRows, pairs, scenarios, trials, plan, outcomes, batches, checks, inputs) {
    const model = indexed(modelRows), paths = indexed(pathRows);
    indexed(pairs, "id");
    const {series, quota, counts} = measurements(study, trials, plan, model);
    const walls = armRows(series, model, paths, outcomes);
    const measured = matched(study, pairs, walls);
    const result = summarize(study, counts, walls, measured, scenarios);
    const expected = {vm: 454, w3: 320, w6: 374};
    check(result.scores.n === expected[study], "unexpected wall coverage");
    result.exactness = exactness(study, plan, series, paths, checks, inputs);
    if (study === "vm") result.quota_events = quota;
    else result.thermal = temperatures(plan, batches, measured);
    return {result, measured};
}

// The executable takes no action on a decoder or a saved working tree. It
// reads two pinned Git blobs and a local VM receipt. GNU tar writes to stdout.
const root = fileURLToPath(new URL("../", import.meta.url));
const evidence = "evidence/v5/";
const freeze = "aa9aa14028e39e7c6513e6bce4f4366d5773578143a5d501d4d1021d74135315";
const receipts = {
    w3: ["269128ff8ae104b124a3a3f95a8ef0bd325a778e", "i9-physical/20261227T055836Z.tar.gz",
        "e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb"],
    w6: ["8f1a13e9b60e5ee0caf9d1b60ae7dad632e0dc09", "i9-w6/20261227T123656Z.tar.gz",
        "52b59060e9989c3eb4ac5747ab5f97d6e01711209a6a87be4dc8366f8fa52e5d"],
    vm_exact: ["validation/exact.jsonl", "99091725b1ba8d19f08f5535b5d8c9bac9f88f059714f888d28afb4db3c9061d"],
    vm: ["validation/trials.jsonl", "2d0da6c8ab131384cf4e4adeafed9ca9b0e40165af17fb3125d6de70d5c674ba"],
};

function checked(data, digest) {
    check(createHash("sha256").update(data).digest("hex") === digest, "input digest mismatch");
    return data.toString("utf8");
}

function* lines(raw) {
    let start = 0;
    while (start < raw.length) {
        const end = raw.indexOf("\n", start);
        if (end < 0) {
            yield JSON.parse(raw.slice(start));
            return;
        }
        yield JSON.parse(raw.slice(start, end));
        start = end + 1;
    }
}

function source(study, seal) {
    if (study === "vm") {
        const [position, sha] = receipts.vm;
        const [proof, exactDigest] = receipts.vm_exact;
        return {trials: lines(checked(readFileSync(root + evidence + position), sha)),
            checks: lines(checked(readFileSync(root + evidence + proof), exactDigest))};
    }
    const [commit, path, digest] = receipts[study];
    const options = {cwd: root, maxBuffer: 128 << 20, env: {...process.env, GIT_NO_LAZY_FETCH: "1"}};
    const bytes = execFileSync("git", ["cat-file", "blob", commit + ":" + path], options);
    check(createHash("sha256").update(bytes).digest("hex") === digest, "archive checksum mismatch");
    const folder = path.split("/")[1].split(".")[0] + "/run/";
    const get = name => execFileSync("tar", ["-xzOf", "-", folder + name],
        {...options, input: bytes, encoding: "utf8"});
    const plan = JSON.parse(get("plan.json"));
    const target = "v5/registration_" + study + ".json";
    deepStrictEqual(plan, JSON.parse(checked(readFileSync(root + target), seal.inputs[target])));
    const outcomes = JSON.parse(get("report.json")).decisions;
    return {trials: lines(get("samples.jsonl")), plan, outcomes,
        batches: lines(get("batches.jsonl")), checks: lines(get("exactness.jsonl"))};
}

function reproduce(study) {
    const prefix = evidence + "frozen/";
    const seal = JSON.parse(checked(readFileSync(root + prefix + "seal.json"), freeze));
    const product = suffix => {
        const name = (study === "vm" ? "vm/" : "i9/") + suffix;
        return checked(readFileSync(root + prefix + name), seal.products[name]);
    };
    const manifest = "corpus_split_v5.json";
    const inputs = JSON.parse(checked(readFileSync(root + manifest), seal.inputs[manifest])).corpora;
    const {trials, plan, outcomes, batches, checks} = source(study, seal);
    const records = base => [...lines(product(base + ".jsonl"))];
    return analyze(study, records("walls"), records("paths"), records("pairs"),
        JSON.parse(product("scenarios.json")).scenarios, trials, plan, outcomes, batches, checks, inputs);
}

const selected = process.argv.slice(2);
check(selected.every(k => ["vm", "w3", "w6"].includes(k)), "choose from vm w3 w6");
const studyNames = selected.length ? selected : ["vm", "w3", "w6"];
const data = Object.fromEntries(studyNames.map(k => [k, reproduce(k)]));
const results = Object.fromEntries(studyNames.map(k => [k, data[k].result]));
if (data.w3 && data.w6) results.overlap = repeated(data.w3.measured, data.w6.measured);
console.log(JSON.stringify({freeze, receipts, results},
    (_, x) => typeof x === "number" ? Number(x.toPrecision(10)) : x, 2));
