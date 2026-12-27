import {throws} from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {readFileSync} from "node:fs";
import {fileURLToPath} from "node:url";

// Read-only diagnostic using the supplementary settings of the W3 archive.
// All prices come from CP28. There is no prediction for restricted placement.
const arms = ["m3a_lin_composed", "m1_lin_composed", "m0_branchless_composed"];
const names = [...arms, arms[0] + "_aa1", arms[0] + "_aa2", "m0_master"];
const chunks = {"wd-256": 1024, "wd-64": 1024, binary: 256, source: 64};
const settings = ["default-10", "default-20", "one-a-core-10", "quarter-chunks-10", "quarter-chunks-20"];
const edges = ["streaming", "fresh_4k_call", "fresh_4k_drop"];
const header = "round,track,corpus,chunk_kib,threads,arm,alloc_mode,metric,ms,drop_ms,minflt," +
    "sys_ms,maxrss_kb,anon_huge_kb,madvise_rc,status,exact";

function check(ok, reason) {
    if (!ok) throw new Error(reason);
}

function readStart(csv, start, setting) {
    const lines = csv.trimEnd().split(/\r?\n/);
    check(lines.shift() === header, "unexpected CSV header");
    const stream = start.track === "stream";
    const divisor = setting.startsWith("quarter") ? 4 : 1;
    const cells = new Map();
    const order = [];
    for (const line of lines) {
        const fields = line.split(",");
        const [r, track, name, chunk, t, arm, mode, metric, ms, drop] = fields;
        check(fields.length === 17 && fields.slice(-3).join() === "0,0,true", "bad decode or allocation");
        check(+t === start.threads && track === start.track && names.includes(arm) &&
            +chunk === chunks[name] / divisor, "wrong cell");
        check(mode === (stream ? "stream_bounded" : "calloc_4k"), "wrong boundary");
        check(metric === "call_ms" || (!stream && metric === "drop_inc_ms"), "wrong metric");
        const edge = stream ? edges[0] : edges[metric === "call_ms" ? 1 : 2];
        const key = [name, arm, edge].join("/");
        if (!cells.has(key)) cells.set(key, []);
        const series = cells.get(key);
        check(r === String(series.length) && series.length < 41, "wrong round");
        check(+ms > 0 && Number.isFinite(+ms) && drop !== "" && +drop >= 0 &&
            Number.isFinite(+drop) && (!stream || +drop === 0), "bad clock");
        if (metric === "call_ms") order.push([r, name, arm].join("/"));
        series.push([+ms, +drop]);
    }
    for (const name of Object.keys(chunks)) {
        for (const arm of names) {
            const select = boundary => cells.get([name, arm, boundary].join("/"));
            for (const edge of stream ? edges.slice(0, 1) : edges.slice(1)) {
                check(select(edge)?.length === 41, "incomplete diagnostic start");
            }
            if (stream) continue;
            const calls = select(edges[1]);
            select(edges[2]).forEach(([ms, drop], i) => {
                const [call, release] = calls[i];
                check(release === drop && Math.abs(ms - call - drop) < 0.000151,
                    "unmatched release charge");
            });
        }
    }
    return {order: order.join("|"), cells: new Map([...cells].map(([key, series]) =>
        [key, series.slice(1).map(([ms]) => ms)]))};
}

function collect(get) {
    const starts = get("starts.jsonl").trim().split("\n").map(x => JSON.parse(x))
        .filter(r => r.name.startsWith("d"));
    check(starts.length === 40, "missing diagnostic starts");
    const data = {};
    for (let pass = 0, i = 0; pass < 4; pass++) {
        const baseline = {};
        const armOrder = starts[i].arms;
        check([...armOrder].sort().join() === [...names].sort().join(), "wrong arms");
        for (const label of settings.slice(pass).concat(settings.slice(0, pass))) {
            data[label] ??= new Map();
            for (const track of ["stream", "fresh"]) {
                const s = starts[i++];
                const id = "d" + (pass + 1) + "-" + label + "-" + track;
                check(s.name === id && s.arms.join() === armOrder.join() && s.track === track &&
                    s.threads === +label.split("-").at(-1) && s.exit === 0 && s.rounds === 41,
                    "wrong diagnostic schedule for " + id);
                const {cells, order} = readStart(get(id + ".csv"), s, label);
                baseline[track] ??= order;
                check(baseline[track] === order, "different within-pass cell order");
                for (const [key, sample] of cells) {
                    if (!data[label].has(key)) data[label].set(key, []);
                    const prior = data[label].get(key);
                    check(prior.length === pass, "missing pass");
                    prior.push(sample);
                }
            }
        }
    }
    return {data, starts};
}

function quantile(v, p) {
    const s = [...v].sort((a, b) => a - b);
    const h = (s.length - 1) * p, i = Math.floor(h);
    return s[i] + (h - i) * (s[Math.ceil(h)] - s[i]);
}

const median = values => quantile(values, 0.5);
const draws = Array.from({length: 256}, (_, i) =>
    [i & 3, (i >> 2) & 3, (i >> 4) & 3, i >> 6].sort().join(""));

function sample(passes) {
    const single = passes.map(median);
    const memo = new Map();
    const all = draws.map(indices => {
        if (!memo.has(indices)) memo.set(indices, median([...indices].flatMap(i => passes[i])));
        return memo.get(indices);
    });
    return {single, all, center: median(passes.flat())};
}

function compare(a, b) {
    const ratios = a.all.map((x, i) => x / b.all[i]);
    const r = a.center / b.center;
    return [r, quantile(ratios, 0.025), quantile(ratios, 0.975),
        a.single.filter((x, i) => x > b.single[i]).length];
}

function makeTable(data, walls, scenarios) {
    const forecasts = new Map(walls.map(w => [w.key, w.scenario_ns]));
    const indices = ["central", "no_smt", "no_scheduling"].map(
        name => scenarios.findIndex(s => s.name === name));
    check(indices.every(i => i >= 0) && indices[0] === 0, "missing ablation");
    const ratioNames = ["t10_mask", "t10_t20", "mask_t20", "q10_q20"];
    const columns = ["corpus", "chunk_kib", "arm", "boundary", "t10_ms", "mask_ms", "t20_ms",
        "q10_ms", "q20_ms", ...ratioNames.flatMap(name =>
            [name, name + "_lo", name + "_hi", name + "_gt1_passes"]),
        "frozen", "no_smt", "no_scheduling", "quarter_frozen", "quarter_no_smt", "quarter_no_scheduling",
        "aa1_t10_mask", "aa2_t10_mask", "max_abs_aa_pct"];
    const rows = [columns];
    for (const [name, k] of Object.entries(chunks)) {
        for (const arm of arms) {
            for (const edge of edges) {
                const samples = id => settings.map(l => sample(data[l].get([name, id, edge].join("/"))));
                const [ten, twenty, mask, q10, q20] = samples(arm);
                const predicted = chunk => {
                    const f = t => forecasts.get([name, "w3_" + arm, t, chunk, edge].join("/"));
                    const a = f(10), b = f(20);
                    check(a?.length === scenarios.length && b?.length === scenarios.length,
                        "missing forecast");
                    return indices.map(i => a[i] / b[i]);
                };
                const controls = ["NA", "NA", "NA"];
                if (arm === arms[0]) {
                    const diffs = [];
                    for (const i of [0, 1]) {
                        const replicas = samples(arm + "_aa" + (i + 1));
                        controls[i] = replicas[0].center / replicas[2].center;
                        [ten, twenty, mask, q10, q20].forEach((x, j) =>
                            diffs.push(100 * Math.abs(replicas[j].center / x.center - 1)));
                    }
                    controls[2] = Math.max(...diffs);
                }
                const record = [name, k, arm, edge, ten.center, mask.center, twenty.center,
                    q10.center, q20.center, ...compare(ten, mask), ...compare(ten, twenty),
                    ...compare(mask, twenty), ...compare(q10, q20), ...predicted(k), ...predicted(k / 4),
                    ...controls];
                check(record.length === columns.length && record.every(x =>
                    typeof x !== "number" || Number.isFinite(x)), "non-finite diagnostic");
                rows.push(record.map(x => typeof x === "number" ? Number(x.toPrecision(10)) : x));
            }
        }
    }
    return rows.map(r => r.join("\t")).join("\n") + "\n";
}

// Local Git objects only. Feed the archive to GNU tar on stdin, reading
// named regular files on stdout. Do not extract files into the checkout.
const root = fileURLToPath(new URL("../", import.meta.url));
const frozen = root + "evidence/v5/frozen/";
const options = {cwd: root, maxBuffer: 128 << 20, env: {...process.env, GIT_NO_LAZY_FETCH: "1"}};
const position = "832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba:i9-qual-overnight/20261227T013206Z.tar.gz";
const bytes = execFileSync("git", ["cat-file", "blob", position], options);

function checked(data, digest) {
    check(createHash("sha256").update(data).digest("hex") === digest, "input digest mismatch");
    return data;
}

checked(bytes, "4ae1d2df8426e400504bf38d60be90d236cbcee154254f296ae8bca9baebf907");
const seal = JSON.parse(checked(readFileSync(frozen + "seal.json"),
    "aa9aa14028e39e7c6513e6bce4f4366d5773578143a5d501d4d1021d74135315").toString("utf8"));
const product = name => checked(readFileSync(frozen + name), seal.products[name]).toString("utf8");
const get = file => execFileSync("tar", ["-xzOf", "-", "20261227T013206Z/run/" + file],
    {...options, input: bytes, encoding: "utf8"});

const {data, starts} = collect(get);
const first = starts[0];
const csv = get(first.name + ".csv");
throws(() => readStart(csv.trimEnd().split("\n").slice(0, -1).join("\n"), first, settings[0]),
    /incomplete/);
throws(() => readStart(csv.replace(",true", ",false"), first, settings[0]), /bad decode/);
throws(() => readStart(csv.replace("\n0,", "\n1,"), first, settings[0]), /wrong round/);
const fresh = get(starts[1].name + ".csv");
throws(() => readStart(fresh.replace(/,drop_inc_ms,[^,]+,/, ",drop_inc_ms,987654,"),
    starts[1], settings[0]), /unmatched release/);
check(JSON.stringify(compare(sample([[1], [2], [1], [2]]), sample([[2], [4], [2], [4]]))) ===
    "[0.5,0.5,0.5,0]", "resample pairing changed");
const walls = product("i9/walls.jsonl").trim().split("\n").map(s => JSON.parse(s));
const scenarios = JSON.parse(product("i9/scenarios.json")).scenarios;
process.stdout.write(makeTable(data, walls, scenarios));
