#!/usr/bin/env python3
"""Use the Competitor comparison's charts in Chromium, on the built site or a deployed copy.

    uv run --no-project -p 3.13 --with playwright==1.56.0 python docs/scripts/check_compete.py \
        [--site DIR | --base-url URL] [--chromium PATH]

At a desktop and a phone width, with the page's own figures and then with the same figures spread over
worker counts 1 to 20 (a layout test, never published):

- the scaling chart puts every measurement at its own coordinates, on one scale, and its tooltip gives the figure;
- every view, measure and worker count draws a panel for each measured file and contract, with every decoder;
- the matrix's squares lead to their panel, the arrow keys move a control, and a legend chip picks out its decoder;
- nothing overflows or scrolls sideways, and there is no script error;
- without scripts, the static bars are there.
"""

import argparse
import json
import sys
from pathlib import Path

from check_perf_model import base_path, serve
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[2]
PAGE = "benchmarks/alternatives/"
DATA = "assets/competition.json"
VIEWPORTS = {"desktop": (1280, 900), "phone": (390, 844)}
TOO_WIDE = """() => document.documentElement.scrollWidth > innerWidth ||
  [...document.querySelectorAll('.cp-app :is(li, button, h4)')].some((e) => e.scrollWidth > e.clientWidth + 1)"""
# Each panel's scale, and every drawn point as [decoder, workers, x, the value its height stands for, marker]
POINTS = """() => [...document.querySelectorAll('.cp-file')].map((g) => {
  const { file, base, k, limit } = g.dataset;
  const mid = (e) => e.tagName === 'image'
    ? [+e.getAttribute('x') + e.getAttribute('width') / 2, +e.getAttribute('y') + e.getAttribute('height') / 2]
    : [+e.getAttribute('cx'), +e.getAttribute('cy')];
  return { file, k: +k, limit: +limit, points: [...g.querySelectorAll('[data-t]')].map((e) => {
    const [x, y] = mid(e);
    return [e.closest('[data-arm]').dataset.arm, +e.dataset.t, x, (base - y) / k, e.tagName];
  }) };
})"""
FADED = """() => [...document.querySelectorAll('.cp-line')]
  .filter((e) => getComputedStyle(e).opacity < 0.5).map((e) => e.dataset.arm)"""
# Curves that leave the range of the two measurements they join, sampled between them
BULGES = """() => [...document.querySelectorAll('.cp-curve')].filter((path) => {
  const g = path.parentNode, points = [...g.querySelectorAll('[data-t]')].map((e) => e.tagName === 'image'
    ? [+e.getAttribute('x') + e.getAttribute('width') / 2, +e.getAttribute('y') + e.getAttribute('height') / 2]
    : [+e.getAttribute('cx'), +e.getAttribute('cy')]);
  const all = path.getTotalLength();
  for (let i = 0; i <= 200; i++) {
    const { x, y } = path.getPointAtLength((all * i) / 200);
    const k = Math.max(1, points.findIndex((p) => p[0] >= x - 0.01));
    const [a, b] = [points[k - 1][1], points[k][1]];
    if (y < Math.min(a, b) - 0.1 || y > Math.max(a, b) + 0.1) return true;
  }
  return false;
}).map((e) => e.parentNode.dataset.arm)"""
FIGURE = {
    "gbps": lambda r, n: r["g"][0],
    "wall": lambda r, n: n / r["g"][0] / 1e6,
    "cpu": lambda r, n: r["cpu"][0] * 1e3,
    "rss": lambda r, n: r["rss"],
}


def every_count(d):
    """The same figures at each count from 1 to 20. Above 1, each takes the nearest measured count's above 1."""
    was, d["workers"] = d["workers"], list(range(1, 21))
    old = {part: d[part] for part in ("cells", "refs")}
    d["cells"], d["refs"] = {}, {}
    for c in d["contracts"]:
        for f in d["files"]:
            many = [n for n in was if n > 1 and f"{c}|{f}|{n}" in old["cells"]]
            for t in d["workers"]:
                near = 1 if t == 1 else min(many, key=lambda n: abs(n - t))
                for part in old:
                    if f"{c}|{f}|{near}" in old[part]:
                        d[part][f"{c}|{f}|{t}"] = old[part][f"{c}|{f}|{near}"]
    return d


def choose(page, key, value):
    page.click(f'.cp-by-{key} button[data-value="{value}"]')


def check_coordinates(page, d, c, measure, fail):
    where = f"scaling {c} {measure}"
    serial = {x["id"] for x in d["decoders"] if x["serial"]}
    panels = page.evaluate(POINTS)
    if [p["file"] for p in panels] != list(d["files"]):
        fail(f"{where}: panels {[p['file'] for p in panels]}")
    if measure == "gbps" and len({round(p["k"], 6) for p in panels}) != 1:
        fail(f"{where}: more than one scale")
    across = {}
    for p in panels:
        f = p["file"]
        rows = [(t, r) for t in d["workers"] for r in d["cells"].get(f"{c}|{f}|{t}", [])]
        want = {(r["a"], t): FIGURE[measure](r, d["bytes"][f]) for t, r in rows}
        got = {(a, t): v for a, t, _, v, _ in p["points"]}
        for a, t in set(want) - set(got):
            # Only a one-thread reference above a lower-is-better panel may be left out.
            if measure == "gbps" or a not in serial or want[a, t] <= p["limit"]:
                fail(f"{where} {f}: {a} at {t} isn't drawn")
        for key, v in got.items():
            if key not in want or abs(v - want[key]) > 1e-3 * p["limit"]:
                fail(f"{where} {f}: {key} is drawn at {v}, not {want.get(key)}")
        top = max(r["g"][2] for _, r in rows)
        if measure == "gbps" and not 1 <= p["limit"] / top <= 1.05:
            fail(f"{where} {f}: the panel ends at {p['limit']}, for {top}")
        for a, t, x, _, tag in p["points"]:
            if (tag == "image") != (a == "upigz"):
                fail(f"{where} {f}: {a} has the wrong marker")
            across.setdefault(t, set()).add(round(x, 3))
    gaps = {round((min(xs) - min(across[1])) / (t - 1), 2) for t, xs in across.items() if t > 1}
    if any(len(xs) > 1 for xs in across.values()) or len(gaps) != 1:
        fail(f"{where}: the worker axis isn't linear, or isn't shared")


def check_scaling(page, d, fail, touch):
    """The chart's coordinates against the figures, then its tooltip and its legend."""
    for c in d["contracts"]:
        choose(page, "output", c)
        for measure in FIGURE:
            choose(page, "metric", measure)
            check_coordinates(page, d, c, measure, fail)
            for arm in page.evaluate(BULGES):
                fail(f"scaling {c} {measure}: {arm}'s curve leaves the range of its measurements")
            if page.evaluate(TOO_WIDE):
                fail(f"scaling {c} {measure}: too wide")
    choose(page, "output", "cli")
    choose(page, "metric", "gbps")
    at = page.locator('.cp-file[data-file="wd-256"] image[data-t="10"]')
    at.evaluate("(e) => scrollBy(0, e.getBoundingClientRect().top - innerHeight / 2)")
    box = at.bounding_box()
    x, y = box["x"] + box["width"] / 2, box["y"] + box["height"] / 2
    if touch:
        page.touchscreen.tap(x, y)
    else:
        page.mouse.move(x, y)
    page.wait_for_timeout(100)
    tip = page.locator(".cp-tip")
    said = tip.inner_text() if tip.is_visible() else ""
    us = next(r for r in d["cells"]["cli|wd-256|10"] if r["a"] == "upigz")
    figure = f"{us['g'][0]:.2f} GB/s"
    for part in (f"upigz {d['version']}", "10 workers", figure, "95% interval", "the quickest"):
        if part not in said:
            fail(f"the tooltip lacks {part!r}: {said!r}")
    page.locator("#scaling .cp-chip", has_text="gzippy").click()
    page.mouse.move(0, 0)
    faded = set(page.evaluate(FADED))
    if {"gzippy", "upigz"} & faded or "rapidgzip" not in faded:
        fail(f"the legend fades {sorted(faded)}")
    page.click("#scaling .cp-reset")


def check_controls(page, d, fail):
    """The ranked bars and paired intervals, and the ways to them."""

    def want(ok, why):
        if not ok:
            fail(why)

    for view in ("bars", "paired"):
        choose(page, "view", view)
        for measure in FIGURE:
            choose(page, "measure", measure)
            for t in d["workers"]:
                choose(page, "workers", t)
                cells = [k for k in d["cells"] if k.endswith(f"|{t}")]
                panels = page.locator("#compete .cp-panel").count()
                want(panels == len(cells), f"{view} {measure} {t}: {panels} panels")
                rows = sum(len(d["cells"][k]) + len(d["refs"].get(k, {})) for k in cells)
                rows -= len(cells) if view == "paired" else 0
                drawn = page.locator("#compete li[data-arm]").count()
                want(drawn == rows, f"{view} {measure} {t}: {drawn} rows, not {rows}")
            want(not page.evaluate(TOO_WIDE), f"{view} {measure}: too wide")

    on = page.locator(".cp-by-workers [aria-checked=true]")
    square = page.locator(".cp-matrix").first.locator("a.cp-cell").last
    _, t, c, f = square.evaluate("(a) => a.hash").removeprefix("#" + d["key"]).split("-", 3)
    square.click()
    want(on.inner_text() == t, "the matrix's worker count")
    want(page.locator(f"#{d['key']}-now-{c}-{f}.cp-target").count() == 1, "the matrix's panel")
    on.focus()
    page.keyboard.press("ArrowRight")
    want(on.inner_text() == str(d["workers"][0]), "arrow keys")
    chip = page.locator("#compete .cp-chip", has_text="libdeflate")
    chip.click()
    page.mouse.move(0, 0)
    faded = "(e) => getComputedStyle(e).opacity < 0.5"
    want(chip.get_attribute("aria-pressed") == "true", "the chip isn't pressed")
    want(page.locator("#compete li[data-arm=gzip]").first.evaluate(faded), "gzip isn't faded")
    row = page.locator("#compete li[data-arm=libdeflate]").first
    want(not row.evaluate(faded), "libdeflate is faded")
    page.click("#compete .cp-reset")
    row.click()
    want("CPU" in page.locator(".cp-detail").inner_text(), "a row's detail")
    want(not page.evaluate(TOO_WIDE), "the detail is too wide")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--site", type=Path, default=ROOT / "site")
    parser.add_argument("--base-url")
    parser.add_argument("--chromium")
    args = parser.parse_args()
    url = args.base_url or serve(args.site, base_path(args.site))
    failures = []
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=args.chromium)
        page = browser.new_page()
        page.goto(url + PAGE)
        text = page.evaluate(f"fetch('../../{DATA}').then((r) => r.text())")
        page.close()
        for name, (w, h) in VIEWPORTS.items():
            for wide in (False, True):
                touch = name == "phone"
                context = browser.new_context(viewport={"width": w, "height": h}, has_touch=touch)
                page = context.new_page()
                page.set_default_timeout(10_000)
                label = f"{name}, {'1 to 20 workers' if wide else 'as published'}"
                fail = lambda why, label=label: failures.append(f"{label}: {why}")  # noqa: E731
                page.on("pageerror", lambda e, fail=fail: fail(str(e)))
                shown = every_count(json.loads(text)) if wide else json.loads(text)
                if wide:
                    body = json.dumps(shown)
                    page.route(f"**/{DATA}*", lambda r, _, body=body: r.fulfill(body=body))
                page.goto(url + PAGE)
                page.wait_for_selector(".cp-scaling svg")
                check_scaling(page, shown, fail, touch)
                check_controls(page, shown, fail)
                context.close()
                print("checked", label, flush=True)
        context = browser.new_context(java_script_enabled=False)
        page = context.new_page()
        page.goto(url + PAGE)
        if page.locator("#compete .cp-panel").count() < 9:
            failures.append("no static bars without scripts")
        browser.close()
    for f in failures:
        print("FAIL", f)
    sys.exit(bool(failures))


if __name__ == "__main__":
    main()
