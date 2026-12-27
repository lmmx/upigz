"""Exercise History, Alternatives, and Benchmarks pages in live Chromium with Playwright.

Verifies navigation hierarchy, keyboard roving tabindex, localStorage migration,
focus/pin/reset/Escape behavior, runner & build separation, pending physical i9 gate
(plus synthetic verified-i9 fixture route test), non-grey alternative decoder colours,
desktop/tablet/mobile SVG bounds & overflow, and exact numerical identity against JSON data.
"""

import argparse
import json
import math
from pathlib import Path

from look_pages import ROOT, serve
from playwright.sync_api import expect, sync_playwright

DEFAULT_CHROMIUM = "/opt/ms-playwright/chromium-1255/chrome-linux64/chrome"
VIEWPORTS = {
    "desktop": (1440, 1000),
    "ipad-portrait": (834, 1194),
    "ipad-landscape": (1194, 834),
    "mobile": (390, 844),
}

SVG_BOUNDS_JS = r"""
(selector) => {
  const problems = [];
  const root = document.querySelector(selector);
  if (!root) return [`missing ${selector}`];
  for (const svg of root.querySelectorAll('svg')) {
    const box = svg.getBoundingClientRect();
    if (box.width === 0 || box.height === 0) continue;
    for (const t of svg.querySelectorAll('text')) {
      const r = t.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) continue;
      if (r.left < box.left - 2 || r.right > box.right + 2 || r.top < box.top - 2 || r.bottom > box.bottom + 2) {
        problems.push(`SVG text out of bounds: "${t.textContent.trim().slice(0, 50)}" (${Math.round(r.left)}..${Math.round(r.right)}, ${Math.round(r.top)}..${Math.round(r.bottom)} vs ${Math.round(box.left)}..${Math.round(box.right)}, ${Math.round(box.top)}..${Math.round(box.bottom)})`);
      }
    }
  }
  return [...new Set(problems)];
}
"""

SYNTHETIC_I9_RUNS = [
    {
        "id": "i9-valid-fixture",
        "host_class": "physical_i9",
        "valid": True,
        "kind": "qualification",
        "tracks": [
            {
                "id": "stream",
                "workloads": {
                    "wikidata-single": {
                        "workload_class": "single member",
                        "series": [
                            {
                                "arm": "upigz",
                                "build": "safe",
                                "timing": "call_ms",
                                "points": [
                                    {
                                        "requested_threads": 4,
                                        "active_workers": 5,
                                        "gbps": 2.41,
                                        "lo": 2.35,
                                        "hi": 2.47,
                                    },
                                    {
                                        "requested_threads": 10,
                                        "active_workers": 11,
                                        "gbps": 4.12,
                                        "lo": 4.01,
                                        "hi": 4.23,
                                    },
                                ],
                            },
                            {
                                "arm": "upigz",
                                "build": "unchecked",
                                "timing": "call_ms",
                                "points": [
                                    {
                                        "requested_threads": 4,
                                        "active_workers": 5,
                                        "gbps": 2.65,
                                        "lo": 2.58,
                                        "hi": 2.72,
                                    },
                                    {
                                        "requested_threads": 10,
                                        "active_workers": 11,
                                        "gbps": 4.44,
                                        "lo": 4.30,
                                        "hi": 4.58,
                                    },
                                ],
                            },
                        ],
                    }
                },
            },
            {
                "id": "fresh",
                "workloads": {
                    "wikidata-single": {
                        "workload_class": "single member",
                        "series": [
                            {
                                "arm": "upigz",
                                "build": "safe",
                                "timing": "call_ms",
                                "backing": "madv_hugepage",
                                "points": [
                                    {
                                        "requested_threads": 10,
                                        "active_workers": 10,
                                        "gbps": 3.85,
                                        "lo": 3.74,
                                        "hi": 3.96,
                                    },
                                ],
                            }
                        ],
                    }
                },
            },
        ],
    },
    {
        "id": "cloud-vm-rejected",
        "host_class": "cloud_vm",
        "valid": True,
        "kind": "qualification",
        "tracks": [],
    },
    {
        "id": "w5-model-rejected",
        "host_class": "physical_i9",
        "valid": True,
        "kind": "model_forecast",
        "tracks": [],
    },
]


def assert_close(actual, expected, tol, label):
    assert abs(actual - expected) <= tol, f"{label}: got {actual}, expected {expected} (tol {tol})"


def make_context(browser, layout, theme):
    width, height = VIEWPORTS[layout]
    touch = layout.startswith("ipad") or layout == "mobile"
    context = browser.new_context(viewport={"width": width, "height": height}, has_touch=touch)
    page = context.new_page()
    errors = []
    page.on("pageerror", lambda e: errors.append(f"pageerror: {e}"))
    page.on(
        "console",
        lambda m: (
            m.type == "error"
            and "api.github.com" not in m.text
            and not m.text.startswith("Failed to load resource")
            and errors.append(f"console: {m.text}")
        ),
    )
    if theme == "slate":
        page.add_init_script("""
          localStorage.setItem('/upigz/.__palette', JSON.stringify({
            index: 1, color: { scheme: 'slate', primary: 'custom', accent: 'custom' }
          }));
        """)
        page.emulate_media(color_scheme="dark")
    return context, page, errors


def check_layout(page, selector, layout, theme, stage):
    sw = page.evaluate("document.documentElement.scrollWidth")
    iw = page.evaluate("window.innerWidth")
    assert sw <= iw + 1, f"{layout}/{theme} {stage}: horizontal overflow {sw} > {iw}"
    probs = page.evaluate(SVG_BOUNDS_JS, selector)
    assert not probs, f"{layout}/{theme} {stage}: {probs}"


def save_shot(page, selector, output, name, layout, theme):
    if not output:
        return
    page.evaluate("document.fonts.ready")
    target = page.locator(selector).first
    if layout == "mobile":
        target.screenshot(path=output / f"{layout}-{theme}-{name}.png")
    else:
        page.evaluate(
            f"window.scrollTo(0, Math.max(0, document.querySelector('{selector}').offsetTop - 84))"
        )
        page.screenshot(path=output / f"{layout}-{theme}-{name}.png")


def select_radio(hero, group, label):
    hero.get_by_role("radiogroup", name=group, exact=True).get_by_role(
        "radio", name=label, exact=True
    ).click()


def check_history(browser, base_url, output, layout, theme):
    context, page, errors = make_context(browser, layout, theme)
    page.goto(base_url + "benchmarks/history/", wait_until="networkidle")
    hero = page.locator("#bench-hero")
    expect(hero).to_be_visible()

    data = page.evaluate(
        "fetch(document.querySelector('#bench-history').dataset.src).then(r => r.json())"
    )
    view_group = hero.get_by_role("radiogroup", name="View", exact=True)
    expect(view_group.get_by_role("radio")).to_have_count(3)
    expect(
        view_group.get_by_role("radio", name="Chained CI changes", exact=True)
    ).to_have_attribute("aria-checked", "true")

    # 1. Chained CI changes (default 4 threads, relative)
    idx16 = next(i for i, l in enumerate(data["links"]) if l["pr"] == 16)
    idx21 = next(i for i, l in enumerate(data["links"]) if l["pr"] == 21)
    pt16 = hero.locator('.bh-ci-point[data-pr="16"]')
    expect(pt16).to_be_visible()
    expected_own16 = 100 * (math.exp(-data["changes"]["wikidata|4"]["wall"][idx16][0]) - 1)
    assert_close(float(pt16.get_attribute("data-own")), expected_own16, 0.05, "ci 4t PR#16 own")
    check_layout(page, "#bench-hero", layout, theme, "hist-ci-4t-rel")
    save_shot(page, "#bench-hero", output, "history-ci-4t", layout, theme)

    # Pin focus + Reset focus + Escape
    reset_btn = hero.get_by_role("button", name="Reset focus", exact=True)
    expect(reset_btn).to_be_hidden()
    pt16.focus()
    pt16.press("Enter")
    expect(reset_btn).to_be_visible()
    expect(hero.locator(".bh-scaling-readout")).to_contain_text("#16")
    reset_btn.click()
    expect(reset_btn).to_be_hidden()
    pt16.focus()
    pt16.press("Enter")
    expect(reset_btn).to_be_visible()
    pt16.press("Escape")
    expect(reset_btn).to_be_hidden()

    # 1 thread mode shift at PR #21 (Peak RSS)
    select_radio(hero, "Threads", "1 thread")
    select_radio(hero, "Figure", "Peak RSS")
    pt21 = hero.locator('.bh-ci-point[data-pr="21"]')
    expected_rss21 = 100 * (math.exp(data["changes"]["wikidata|1"]["rss"][idx21][0]) - 1)
    assert_close(float(pt21.get_attribute("data-own")), expected_rss21, 0.1, "ci 1t PR#21 rss own")
    expect(hero.locator(".bh-hero-chart svg")).to_contain_text("#21")
    check_layout(page, "#bench-hero", layout, theme, "hist-ci-1t-rss")

    # All threads overlay (Absolute)
    select_radio(hero, "Figure", "Throughput")
    select_radio(hero, "Threads", "All threads")
    select_radio(hero, "Scale", "Absolute")
    expect(hero.locator(".bh-ovl-series")).to_have_count(3)
    check_layout(page, "#bench-hero", layout, theme, "hist-ci-all-abs")
    if layout == "desktop" and theme == "default":
        save_shot(page, "#bench-hero", output, "history-ci-all", layout, theme)

    # 2. Absolute by runner (never mix runner CPU models on one axis)
    select_radio(hero, "View", "Absolute by runner")
    select_radio(hero, "Runner", "EPYC 7763 (2)")
    select_radio(hero, "Figure", "Peak RSS")
    for t_str in ("1", "4"):
        sr = next(
            s for s in data["series"] if s["corpus"] == "wikidata" and str(s["threads"]) == t_str
        )
        exp_rss = next(
            p["rss_mb"][0]
            for line in sr["lines"]
            if data["classes_meta"][line["class"]]["cpu"] == "EPYC 7763"
            for p in line["points"]
            if data["commits"][p["c"]]["pr"] == 22
        )
        expect(
            hero.locator(f'.bh-scaling-point[data-series="{t_str}"][data-pr="22"]')
        ).to_have_attribute("data-value", f"{exp_rss:.4f}")
    check_layout(page, "#bench-hero", layout, theme, "hist-abs-7763-rss")

    select_radio(hero, "Runner", "All runners (separate)")
    expect(hero.locator(".bh-runner-card")).to_have_count(2)
    expect(hero.locator(".bh-runner-card svg")).to_have_count(2)
    check_layout(page, "#bench-hero", layout, theme, "hist-abs-separate")
    if layout in ("desktop", "mobile") and theme == "default":
        save_shot(page, "#bench-hero", output, "history-abs-runners", layout, theme)

    # 3. Physical i9 qualification (reconciled W3 evidence: REFUSED, INVALID, VALID_PASS + #30 running)
    select_radio(hero, "View", "Physical i9 qualification")
    expect(hero).to_contain_text("VALID_PASS")
    expect(hero).to_contain_text("20261227T013206Z")
    expect(hero).to_contain_text("832366c2")
    expect(hero).to_contain_text("4ae1d2df8426e400")
    expect(hero).to_contain_text("REFUSED")
    expect(hero).to_contain_text("20261122T160855Z")
    expect(hero).to_contain_text("INVALID")
    expect(hero).to_contain_text("20261227T002842Z")
    expect(hero).to_contain_text("#30 running")
    expect(hero).to_contain_text("single layout")
    expect(hero).to_contain_text("8/48")

    # Streaming (call_ms) default on wd-256
    run = data["i9_qualification"]["runs"][0]
    stream_t = next(t for t in run["tracks"] if t["id"] == "stream")
    wd256_m3a = next(
        s for s in stream_t["workloads"]["wd-256"]["series"] if s["arm"] == "m3a_lin_composed"
    )
    exp_stream_10 = next(p["gbps"] for p in wd256_m3a["points"] if p["requested_threads"] == 10)
    expect(
        hero.locator('.bh-scaling-point[data-series="m3a_lin_composed"][data-x="10"]')
    ).to_have_attribute("data-value", f"{exp_stream_10:.4f}")
    check_layout(page, "#bench-hero", layout, theme, "hist-i9-stream")
    if layout in ("desktop", "mobile") and theme == "default":
        save_shot(page, "#bench-hero", output, "history-i9-stream", layout, theme)

    # Fresh output (call_ms) calloc_4k
    select_radio(hero, "Measurement", "Fresh output (call_ms)")
    select_radio(hero, "Backing", "calloc_4k")
    fc_t = next(t for t in run["tracks"] if t["id"] == "fresh_call")
    fc_m3a = next(
        s
        for s in fc_t["workloads"]["wd-256"]["series"]
        if s["backing"] == "calloc_4k" and s["arm"] == "m3a_lin_composed"
    )
    exp_fc_20 = next(p["gbps"] for p in fc_m3a["points"] if p["requested_threads"] == 20)
    expect(
        hero.locator('.bh-scaling-point[data-series="m3a_lin_composed"][data-x="20"]')
    ).to_have_attribute("data-value", f"{exp_fc_20:.4f}")
    check_layout(page, "#bench-hero", layout, theme, "hist-i9-fresh-call")
    if layout in ("desktop", "mobile") and theme == "default":
        save_shot(page, "#bench-hero", output, "history-i9-fresh-call", layout, theme)

    # Fresh output (drop_inc_ms) calloc_4k
    select_radio(hero, "Measurement", "Fresh output (drop_inc_ms)")
    fd_t = next(t for t in run["tracks"] if t["id"] == "fresh_drop")
    fd_m3a = next(
        s
        for s in fd_t["workloads"]["wd-256"]["series"]
        if s["backing"] == "calloc_4k" and s["arm"] == "m3a_lin_composed"
    )
    exp_fd_20 = next(p["gbps"] for p in fd_m3a["points"] if p["requested_threads"] == 20)
    expect(
        hero.locator('.bh-scaling-point[data-series="m3a_lin_composed"][data-x="20"]')
    ).to_have_attribute("data-value", f"{exp_fd_20:.4f}")
    check_layout(page, "#bench-hero", layout, theme, "hist-i9-fresh-drop")
    if layout == "desktop" and theme == "default":
        save_shot(page, "#bench-hero", output, "history-i9-fresh-drop", layout, theme)

    # Paired M3a / M0 time ratio on wd-64 (variable cells)
    select_radio(hero, "Workload", "wd-64")
    select_radio(hero, "Figure", "M3a / M0 time ratio")
    exp_rat_10 = fd_t["workloads"]["wd-64"]["comparisons"]["calloc_4k"]["10"]["m3a_vs_m0"][0]
    expect(
        hero.locator('.bh-scaling-point[data-series="m3a_vs_m0"][data-x="10"]')
    ).to_have_attribute("data-value", f"{exp_rat_10:.4f}")
    expect(hero.locator(".bh-hero-chart svg")).to_contain_text("10")
    check_layout(page, "#bench-hero", layout, theme, "hist-i9-ratio")
    if layout == "desktop" and theme == "default":
        save_shot(page, "#bench-hero", output, "history-i9-ratio", layout, theme)

    # Keyboard navigation & legacy localStorage migration
    select_radio(hero, "View", "Chained CI changes")
    view_group.get_by_role("radio", name="Chained CI changes").press("ArrowRight")
    expect(view_group.get_by_role("radio", name="Absolute by runner")).to_be_focused()
    page.evaluate("localStorage.setItem('upigz-bench', JSON.stringify({tView: 'ws'}))")
    page.reload(wait_until="networkidle")
    expect(
        hero.get_by_role("radiogroup", name="View", exact=True).get_by_role(
            "radio", name="Physical i9 qualification"
        )
    ).to_have_attribute("aria-checked", "true")

    # Route-mocked pending/empty-runs state (zero chart SVGs) and cloud/forecast rejection check
    if layout == "desktop" and theme == "default":
        pending_mock = dict(data)
        pending_mock["i9_qualification"] = dict(data["i9_qualification"])
        pending_mock["i9_qualification"]["status"] = "pending"
        pending_mock["i9_qualification"]["runs"] = []
        page.route(
            "**/assets/bench-history.json",
            lambda route: route.fulfill(
                content_type="application/json", body=json.dumps(pending_mock)
            ),
        )
        page.reload(wait_until="networkidle")
        expect(hero.locator(".bh-hero-focus")).to_contain_text(
            "No verified physical i9-10900K measurements exist yet"
        )
        expect(hero.locator(".bh-hero-chart svg")).to_have_count(0)
        page.unroute("**/assets/bench-history.json")

        mock = dict(data)
        mock["i9_qualification"] = dict(data["i9_qualification"])
        mock["i9_qualification"]["status"] = "verified"
        mock["i9_qualification"]["runs"] = SYNTHETIC_I9_RUNS
        page.route(
            "**/assets/bench-history.json",
            lambda route: route.fulfill(content_type="application/json", body=json.dumps(mock)),
        )
        page.reload(wait_until="networkidle")
        expect(hero.locator(".bh-ovl-series")).to_have_count(2)
        expect(
            hero.locator(
                '.bh-scaling-point[data-series="i9-valid-fixture:upigz:safe"][data-x="10"]'
            )
        ).to_have_attribute("data-value", "4.1200")
        expect(
            hero.locator(
                '.bh-scaling-point[data-series="i9-valid-fixture:upigz:unchecked"][data-x="10"]'
            )
        ).to_have_attribute("data-value", "4.4400")
        expect(hero).not_to_contain_text("cloud-vm-rejected")
        expect(hero).not_to_contain_text("w5-model-rejected")
        select_radio(hero, "Measurement", "Fresh output")
        expect(hero.locator(".bh-ovl-series")).to_have_count(1)
        expect(hero.locator(".bh-scaling-point").first).to_have_attribute("data-value", "3.8500")
        check_layout(page, "#bench-hero", layout, theme, "hist-i9-synthetic")

    assert not errors, f"history {layout}/{theme}: {errors}"
    context.close()


def check_alternatives(browser, base_url, output, layout, theme):
    context, page, errors = make_context(browser, layout, theme)
    page.goto(base_url + "benchmarks/alternatives/", wait_until="networkidle")
    hero = page.locator("#alternatives-hero .bh-hero")
    expect(hero).to_be_visible()
    d = page.evaluate(
        "fetch(document.querySelector('#alternatives-hero').dataset.src).then(r => r.json())"
    )

    # Reset to 1 thread to verify all 5 decoders with distinct non-grey colors
    select_radio(hero, "Threads", "1 thread")
    select_radio(hero, "Figure", "Wall time")
    expect(hero.locator(".bh-cmp-point")).to_have_count(5)
    fills = page.evaluate(
        """() => [...document.querySelectorAll('#alternatives-hero .bh-cmp-point circle:not(.bh-hit)')].map(c => getComputedStyle(c).fill === 'rgb(255, 255, 255)' || c.classList.contains('bh-cmp-hollow') ? getComputedStyle(c).stroke : getComputedStyle(c).fill)"""
    )
    assert len(set(fills)) == 5, f"expected 5 distinct decoder colors, got {fills}"
    assert "rgb(163, 162, 155)" not in fills and "rgb(109, 108, 103)" not in fills, (
        f"grey slot used: {fills}"
    )
    for arm in ("rapidgzip", "igzip", "libdeflate", "pigz", "gzip"):
        pt = hero.locator(f'.bh-cmp-point[data-arm="{arm}"]')
        exp = d["figures"]["wikidata"]["1"]["arms"][arm]["wall_ratio"][0]
        assert_close(float(pt.get_attribute("data-ratio")), exp, 0.001, f"alt 1t {arm}")
    check_layout(page, "#alternatives-hero", layout, theme, "alt-1t-wall")
    save_shot(page, "#alternatives-hero", output, "alternatives-1t", layout, theme)

    # Pin / Reset / Escape on igzip
    reset_btn = hero.get_by_role("button", name="Reset focus", exact=True)
    ig_pt = hero.locator('.bh-cmp-point[data-arm="igzip"]')
    ig_pt.focus()
    ig_pt.press("Enter")
    expect(reset_btn).to_be_visible()
    ig_pt.press("Escape")
    expect(reset_btn).to_be_hidden()

    # 4 threads: only rapidgzip plotted + callout button back to 1 thread
    select_radio(hero, "Threads", "4 threads")
    expect(hero.locator(".bh-cmp-point")).to_have_count(1)
    expect(hero.locator('.bh-cmp-point[data-arm="rapidgzip"]')).to_be_visible()
    check_layout(page, "#alternatives-hero", layout, theme, "alt-4t-wall")
    hero.get_by_role(
        "button", name="Compare single-threaded decoders at 1 thread", exact=True
    ).click()
    expect(hero.locator(".bh-cmp-point")).to_have_count(5)

    assert not errors, f"alternatives {layout}/{theme}: {errors}"
    context.close()


def check_benchmarks(browser, base_url, output, layout, theme):
    context, page, errors = make_context(browser, layout, theme)
    page.goto(base_url + "benchmarks/", wait_until="networkidle")
    hero = page.locator("#research-hero .bh-hero")
    expect(hero).to_be_visible()
    d = page.evaluate(
        "fetch(document.querySelector('#research-hero').dataset.src).then(r => r.json())"
    )

    # Parallel safe vs unchecked (default)
    expect(hero.locator('.bh-pt[data-arm="upigz-P4-safe"]')).to_have_attribute(
        "data-value", "0.750"
    )
    expect(hero.locator('.bh-pt[data-arm="upigz-P4-unchecked"]')).to_have_attribute(
        "data-value", "0.722"
    )
    check_layout(page, "#research-hero", layout, theme, "res-par-safe")
    save_shot(page, "#research-hero", output, "benchmarks-parallel-safe", layout, theme)

    # zbMATH 10.77 GB race
    select_radio(hero, "Race", "zbMATH 10.77 GB · safe vs unchecked")
    zb_pt = hero.locator('.bh-pt[data-arm="upigz-P4"]')
    assert_close(
        float(zb_pt.get_attribute("data-value")),
        d["zbmath"]["arms"]["upigz-P4"]["ratio"],
        0.001,
        "zbmath safe ratio",
    )
    zb_pt.focus()
    expect(hero.locator(".bh-scaling-readout")).to_contain_text("1882.3 MiB peak RSS")
    check_layout(page, "#research-hero", layout, theme, "res-par-zbmath")
    if layout == "desktop" and theme == "default":
        save_shot(page, "#research-hero", output, "benchmarks-zbmath", layout, theme)

    # Single-thread kernel
    select_radio(hero, "Study", "Single-thread kernel")
    expect(hero.locator('.bh-pt[data-arm="unchecked"]').first).to_have_attribute(
        "data-value", "1.000"
    )
    expect(hero.locator('.bh-pt[data-arm="safe"]').first).to_have_attribute("data-value", "1.102")
    check_layout(page, "#research-hero", layout, theme, "res-single-now")
    check_layout(page, "article", layout, theme, "res-article-full")

    assert not errors, f"benchmarks {layout}/{theme}: {errors}"
    context.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--site", type=Path, default=ROOT / "site")
    parser.add_argument("--chromium", default=DEFAULT_CHROMIUM)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--layout", choices=tuple(VIEWPORTS), action="append")
    args = parser.parse_args()
    if args.out:
        args.out.mkdir(parents=True, exist_ok=True)
    server, base_url = serve(args.site)
    try:
        with sync_playwright() as p:
            browser = p.chromium.launch(executable_path=args.chromium)
            try:
                for layout in args.layout or VIEWPORTS:
                    themes = (
                        ("default", "slate") if layout in ("desktop", "mobile") else ("default",)
                    )
                    for theme in themes:
                        check_history(browser, base_url, args.out, layout, theme)
                        check_alternatives(browser, base_url, args.out, layout, theme)
                        check_benchmarks(browser, base_url, args.out, layout, theme)
                        print(f"chromium: {layout}, {theme} passed (all 3 pages)", flush=True)
            finally:
                browser.close()
    finally:
        server.shutdown()


if __name__ == "__main__":
    main()
