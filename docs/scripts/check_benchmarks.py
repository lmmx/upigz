"""Exercise History, Alternatives, and Benchmarks pages in live Chromium with Playwright.

Check the physical receipts, timing selectors, CI view, keyboard and touch focus,
desktop/tablet/mobile SVG bounds and numerical identity against generated data.
"""

import argparse
from math import hypot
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


def check_pointing(page, hero, layout):
    """A real click or tap at a mark's centre names and pins that mark's decoder, not a neighbour's."""
    keys = hero.get_by_role("group", name="Pin decoders")
    marks_js = """p => [...p.querySelectorAll('.bh-ov-point:not([aria-hidden])')].map(n => {
      const b = n.querySelector('.bh-dot').getBoundingClientRect();
      return [n.dataset.config, n.dataset.threads, b.x + b.width / 2, b.y + b.height / 2];
    })"""

    def click_at(panel, i):
        # (placed afresh each time, as the readout and Clear pins can move the chart)
        marks = panel.evaluate(marks_js)
        config, threads, x, y = marks[i]
        (page.touchscreen.tap if layout == "mobile" else page.mouse.click)(x, y)
        gap = min((hypot(x - a, y - b) for c, _, a, b in marks if c != config), default=99)
        pinned = keys.locator("[aria-pressed=true]").evaluate_all(
            "ns => ns.map(n => n.dataset.config)"
        )
        tip = panel.locator(".bh-tip:visible").inner_text()
        return config, threads, gap, pinned, tip

    def check(panel):
        panel.evaluate("p => p.scrollIntoView({block: 'center'})")
        separate = 0
        for i in range(len(panel.evaluate(marks_js))):
            config, threads, gap, pinned, tip = click_at(panel, i)
            where = f"{config} at {threads} threads, {gap:.1f} px from its neighbour"
            assert config in pinned and config in tip, f"{where}: pinned {pinned}, named {tip!r}"
            if gap >= 4:
                separate += 1
                assert pinned == [config], f"{where}: pinned {pinned}"
            page.keyboard.press("Escape")
            expect(keys.locator("[aria-pressed=true]")).to_have_count(0)

            # Pinned first, it is the only one a click there names, and the click unpins it.
            keys.locator(f'[data-config="{config}"]').evaluate("n => n.click()")
            _, _, _, pinned, tip = click_at(panel, i)
            assert pinned == [] and tip.startswith(config + " chunks"), f"{where}, pinned: {tip!r}"
        assert separate

    check(hero.locator(".is-threads"))
    for t in ("1", "4", "20", "10"):
        select_radio(hero, "Threads", t)
        check(hero.locator(".is-runs"))


def check_overview(page, hero, iq, output, layout, theme):
    """The default view: every comparable result, on axes that selection never moves."""
    o = iq["overview"]
    group = hero.get_by_role
    expect(group("radio", name="All results", exact=True)).to_have_attribute("aria-checked", "true")
    expect(
        hero.get_by_role("radiogroup", name="Experiment").get_by_role("radio", name="All")
    ).to_have_attribute("aria-checked", "true")
    left, right = hero.locator(".is-threads"), hero.locator(".is-runs")
    live = ".bh-ov-point:not([aria-hidden])"

    def expected(timing, corpus, pages, pr=None):
        return sorted(
            (f"{s['decoder']} · {'1 MiB' if s['chunk_kib'] == 1024 else str(s['chunk_kib']) + ' KiB'}",
             str(p["threads"]), f"{p['gbps']:.3f}")
            for s in o["series"]
            if (s["timing"], s["corpus"], s["pages"]) == (timing, corpus, pages)
            and pr in (None, s["pr"])
            for p in s["points"]
        )  # fmt: skip

    def shown(panel):
        rows = panel.locator(live).evaluate_all("ns => ns.map(n => n.dataset)")
        return sorted((r["config"], r["threads"], r["value"]) for r in rows)

    def axis():
        return left.locator("text.bh-tick").evaluate_all(
            "ts => ts.filter(t => /^[0-9.]+$/.test(t.textContent)).map(t => t.textContent)"
        )

    everything = expected("stream", "wd-256", "reused")
    assert shown(left) == everything
    assert shown(right) == [r for r in everything if r[1] == "10"]
    assert {
        n for n in right.locator(f"[data-run]:has({live})").evaluate_all("g=>g.map(x=>x.dataset.run)")
    } == {"24", "30", "33", "34"}  # fmt: skip
    scale = axis()
    check_layout(page, "#bench-history", layout, theme, "overview")
    save_shot(page, "#bench-hero", output, "overview", layout, theme)

    # Selecting an experiment keeps the axes and fades the rest.
    for run in iq["runs"]:
        hero.get_by_role("radiogroup", name="Experiment").locator(
            f"button:has-text('#{run['pr']} ')"
        ).click()
        assert shown(left) == expected("stream", "wd-256", "reused", run["pr"])
        assert axis() == scale
    select_radio(hero, "Experiment", "All")

    # Pins add up, survive a change of timing, and clear.
    pins = hero.get_by_role("group", name="Pin decoders")
    for name in ("M3a · 1 MiB", "M0 · 1 MiB"):
        pin = pins.get_by_role("button", name=name, exact=True)
        pin.tap() if layout == "mobile" else pin.click()
        expect(pin).to_have_attribute("aria-pressed", "true")
    expect(left.locator(".bh-ov-series.is-on")).to_have_count(2)
    select_radio(hero, "Timing", "First decode")
    expect(pins.locator("[aria-pressed=true]")).to_have_count(2)
    assert shown(left) == expected("new", "wd-256", "calloc_4k")
    assert axis() == scale
    expect(right).to_contain_text("none")
    select_radio(hero, "Clock stops", "After release")
    assert shown(left) == expected("new_drop", "wd-256", "calloc_4k")
    select_radio(hero, "Output pages", "Huge")
    assert shown(left) == expected("new_drop", "wd-256", "madv_hugepage")
    select_radio(hero, "Timing", "Repeat decode")
    assert shown(left) == expected("warm_drop", "wd-256", "madv_hugepage")
    assert axis() == scale
    check_layout(page, "#bench-history", layout, theme, "overview-fresh")
    select_radio(hero, "Timing", "Streaming")
    hero.get_by_role("button", name="Clear pins").click()
    expect(pins.locator("[aria-pressed=true]")).to_have_count(0)

    # A mark names every repeat of its result, by keyboard as well.
    point = left.locator('[data-config="M3a · 1 MiB"][data-threads="10"][tabindex="0"]')
    point.focus()
    for pr in ("#24: 6.57", "#30: 6.61", "#33: 6.62", "#34: 6.62"):
        expect(hero.locator(".bh-scaling-readout")).to_contain_text(pr)
    point.press("Enter")
    expect(left.locator(".bh-ov-series.is-on")).to_have_count(1)
    point.press("Escape")
    expect(hero.locator(".bh-ov-series.is-dim")).to_have_count(0)

    check_pointing(page, hero, layout)

    for corpus in sorted({s["corpus"] for s in o["series"]} - {"wd-256", "wd-64"}):
        hero.get_by_label("Other corpora").select_option(corpus)
        assert shown(left) == expected("stream", corpus, "reused"), corpus
        check_layout(page, "#bench-history", layout, theme, "overview-" + corpus)
    for t in ("1", "20"):
        select_radio(hero, "Threads", t)
        check_layout(page, "#bench-history", layout, theme, "overview-" + t)
    hero.get_by_text("Every result in this chart").click()
    check_layout(page, "#bench-history", layout, theme, "overview-table")
    expect(hero.locator(".bh-ledger")).not_to_have_attribute("open", "")

    # One experiment is a step away, and All results is what a new visit opens on.
    hero.get_by_role("button", name="Compare the arms of #33 W6").click()
    expect(hero.locator(".bh-hero-focus")).to_contain_text("#33 W6")
    page.reload(wait_until="networkidle")
    assert shown(left) == everything
    hero.get_by_role("button", name="Compare the arms of #34 Repaired M3a").click()


def open_detail(page, hero):
    """A reload opens on All results; the single-experiment view keeps its own selection."""
    page.reload(wait_until="networkidle")
    select_radio(hero, "View", "One experiment")


def check_history(browser, base_url, output, layout, theme):
    context, page, errors = make_context(browser, layout, theme)
    # Read the exact (versioned) JSON response consumed by the chart. An extra
    # unversioned fetch can return an older deployment from the Pages cache.
    with page.expect_response(
        lambda r: r.url.split("?")[0].endswith("/assets/bench-history.json")
    ) as response:
        page.goto(base_url + "journal/experiments/", wait_until="networkidle")
    assert response.value.ok, response.value.url
    data = response.value.json()
    # At localhost / an extra ../ resolves to the same URL. On Pages it escapes
    # the repository (or PR preview) prefix and the chart gets a 404.
    expect(page.locator("#bench-history")).to_have_attribute(
        "data-src", "../../assets/bench-history.json"
    )
    hero = page.locator("#bench-hero")
    expect(hero).to_be_visible()
    iq = data["i9_qualification"]
    runs = iq["runs"]
    assert [r["pr"] for r in runs] == [24, 30, 33, 34]
    assert iq["latest"] == runs[-1]["id"] and not iq["pending"]
    expect(hero).not_to_contain_text("All releases")
    check_overview(page, hero, iq, output, layout, theme)
    latest = hero.get_by_role("button", name="Latest run #34 Repaired M3a")
    older = hero.get_by_label("Other runs")
    expect(latest).to_have_attribute("aria-pressed", "true")
    assert older.locator("option").all_text_contents() == [
        "More runs",
        "#33 W6",
        "#30 M3a",
        "#24 Overnight",
    ]
    lead = hero.locator(".bh-hero-focus")
    expect(lead).to_contain_text(
        "At 10T, 8.61 vs 6.62 GB/s (Repaired M3a vs M3a). Flagged as variable."
    )
    expect(hero.locator(".bh-hero-commit").first).to_contain_text("Fresh output guard LOSS")
    expect(hero).to_contain_text("9.9% longer at 10T and 8.1% longer at 20T")
    points = hero.locator(".bh-scaling-point")
    expect(points).to_have_count(4)
    check_layout(page, "#bench-history", layout, theme, "latest")
    save_shot(page, "#bench-hero", output, "latest", layout, theme)
    hero.locator('.bh-scaling-point[data-thread="10"][data-arm="Repaired M3a"]').focus()
    expect(hero.locator(".bh-scaling-readout")).to_contain_text("chunk10 stream PASS")
    select_radio(hero, "Comparison", "Guard · both 1 MiB")
    expect(points).to_have_count(6)
    select_radio(hero, "Timing", "Fresh call")
    select_radio(hero, "Corpus", "heldout-docs")
    open_detail(page, hero)
    expect(lead).to_contain_text("Fresh call · heldout-docs")
    hero.get_by_text("Measurements and paired time ratios").click()
    expect(hero.locator("table")).to_contain_text("1.0985")
    expect(hero.locator("table")).to_contain_text("1.0806")
    check_layout(page, "#bench-history", layout, theme, "fresh-loss")
    select_radio(hero, "Timing", "Streaming")
    expect(lead).to_contain_text("Guard · both 1 MiB")
    select_radio(hero, "Corpus", "wd-256")
    older.select_option(runs[2]["id"])
    expect(hero.locator(".bh-hero-focus")).to_contain_text("#33 W6")
    expect(hero.locator(".bh-hero-commit").first).to_contain_text("stored INVALID")
    check_layout(page, "#bench-history", layout, theme, "w6")
    expect(points).to_have_count(6)
    target = hero.locator('.bh-scaling-point[data-thread="10"][data-arm="W6"]')
    target.focus()
    expect(hero.locator(".bh-scaling-readout")).to_contain_text("6.249 GB/s")
    target.press("Enter")
    reset = hero.get_by_role("button", name="Reset focus")
    expect(reset).to_be_visible()
    target.press("Escape")
    expect(reset).to_be_hidden()
    button = hero.locator('.bh-ws-item[data-key="W6"]')
    if layout == "mobile":
        button.tap()
    else:
        button.click()
    expect(button).to_have_attribute("aria-pressed", "true")
    reset.click()
    expect(reset).to_be_hidden()
    select_radio(hero, "Threads", "10")
    select_radio(hero, "Arm", "W6")
    expect(points).to_have_count(1)
    select_radio(hero, "Comparison", "M3a · 256 KiB")
    expect(points).to_have_attribute("data-value", "7.365")
    select_radio(hero, "View", "CI, merge by merge")
    expect(points).to_have_count(0)
    select_radio(hero, "View", "One experiment")
    expect(older).to_have_value(runs[2]["id"])
    expect(points).to_have_attribute("data-value", "7.365")
    open_detail(page, hero)
    expect(older).to_have_value(runs[2]["id"])
    expect(points).to_have_count(1)
    expect(points).to_have_attribute("data-value", "7.365")
    select_radio(hero, "Threads", "All")
    select_radio(hero, "Arm", "All")
    select_radio(hero, "Corpus", "wd-64")
    select_radio(hero, "Corpus", "wd-256")

    for run in reversed(runs):
        if run["id"] == iq["latest"]:
            latest.click()
        else:
            older.select_option(run["id"])
        for track, label in zip(
            run["tracks"], ["Streaming", "Fresh call", "Fresh + drop"], strict=True
        ):
            select_radio(hero, "Timing", label)
            work = track["workloads"]["wd-256"]
            pairing = work["backings"][0]
            if len(work["backings"]) > 1:
                select_radio(
                    hero,
                    "Comparison" if run["pr"] in (33, 34) else "Backing",
                    pairing.removeprefix("stream · vs "),
                )
            expected = {
                (s["label"], p["requested_threads"]): p["gbps"]
                for s in work["series"]
                if s["backing"] == pairing
                for p in s["points"]
            }
            actual = points.evaluate_all("pts => pts.map(p=>p.dataset)")
            assert len(actual) == len(expected)
            for p in actual:
                assert_close(
                    float(p["value"]), expected[p["arm"], int(p["thread"])], 0.00051, label
                )
            check_layout(page, "#bench-history", layout, theme, label)
    hero.get_by_text("Attempt ledger").click()
    expect(hero).to_contain_text("REFUSED")
    expect(hero).not_to_contain_text("RUNNING")
    expect(hero).to_contain_text("#37 · INVALID (MACHINERY)")
    expect(hero).to_contain_text("#39 · INVALID (quality)")
    expect(hero).to_contain_text("No calibration released")
    expect(hero).to_contain_text("61/167")
    expect(hero).to_contain_text("#32 · INVALID (MACHINERY)")
    expect(hero).to_contain_text("146/176")
    expect(hero).to_contain_text("#41 · INVALID ·")
    expect(hero).to_contain_text("before its first decode")
    if any(a.get("pr") == 51 for a in iq["attempts"]):
        expect(hero).to_contain_text("#51 · INVALID (A/A)")
        expect(hero).to_contain_text("10-worker streaming")
    for attempt in iq["attempts"]:
        expect(hero).to_contain_text(attempt["sha256"])
    check_layout(page, "#bench-history", layout, theme, "attempts")
    hero.get_by_role("radio", name="One experiment").press("ArrowRight")
    expect(hero.get_by_role("radio", name="CI, merge by merge")).to_be_focused()
    expect(points).to_have_count(0)
    expect(hero.locator(".bh-pt")).to_have_count(len(data["links"]))
    select_radio(hero, "Scale", "Absolute")
    for fig in ("Throughput", "CPU time", "Peak RSS"):
        select_radio(hero, "Figure", fig)
        check_layout(page, "#bench-history", layout, theme, "ci-" + fig)
    page.locator(".bh-controls select").last.select_option(index=1)
    expect(page.locator(".bh-legend li")).to_have_count(1)
    save_shot(page, "#bench-hero", output, "ci", layout, theme)
    assert not errors, errors
    context.close()


def check_alternatives(browser, base_url, output, layout, theme):
    context, page, errors = make_context(browser, layout, theme)
    page.goto(base_url + "benchmarks/ci/", wait_until="networkidle")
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
    page.goto(base_url + "journal/prototype/", wait_until="networkidle")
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
    page.mouse.move(0, 0)  # the chart can redraw under the pointer, and hovering outranks focus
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


def check_baseline(root, cells):
    """libdeflate's line is the newest shown run's own figure, at its height on the GB/s axis."""
    expect(root.get_by_role("radiogroup", name="Scale")).to_have_count(0)
    line = root.locator(".rs-baseline")
    key = root.locator(".bh-scaling-legend .is-dotted")
    measured = cells[-1]["baseline"]
    expect(line).to_have_count(int(measured is not None))
    expect(key).to_have_count(int(measured is not None))
    if measured is None:
        return
    expect(line.locator("text")).to_contain_text("libdeflate")
    assert_close(float(line.get_attribute("data-value")), measured[0], 0.000501, "baseline")
    drawn = root.locator(".bh-whole-output-chart svg").evaluate("""s => {
      const ticks = [...s.querySelectorAll('text.bh-tick[text-anchor="end"]')]
        .filter(t => !t.dataset.thread && !t.closest('.rs-baseline') && /^[0-9.]+$/.test(t.textContent))
        .map(t => [+t.textContent, +t.getAttribute('y') - 4]);
      const [a, b] = [ticks[0], ticks.at(-1)], l = s.querySelector('.rs-baseline line');
      const at = k => a[0] + (l.getAttribute(k) - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
      return [at('y1'), at('y2')];
    }""")
    for rate in drawn:
        assert_close(rate, measured[0], 0.001, "baseline height")


def check_release_points(page, root, shown, layout, theme):
    """Match every plotted worker count to the replayed release series."""
    measured = [r for r in shown if r["tracks"]]
    if not measured:
        return
    for track, label in (
        ("fresh", "Fresh whole-output API"),
        ("cli", "CLI end-to-end"),
        ("stream", "Bounded streaming API"),
    ):
        select_radio(root, "Measurement", label)
        cells = {r["version"]: r["tracks"][track] for r in measured}
        matched = track != "stream"
        expect(root.locator(".bh-rel")).to_have_count(len(cells))
        # Each run's libdeflate figure is in the closed table, never above the chart.
        refs = root.locator(".rs-reference")
        expect(refs).to_have_count(len(cells) if matched else 0)
        expect(root.locator(".rs-data .rs-reference")).to_have_count(refs.count())
        expect(refs.filter(visible=True)).to_have_count(0)
        if matched:
            for i, (version, cell) in enumerate(cells.items()):
                ref = refs.nth(i)
                expect(ref).to_contain_text(version)
                rate = float(ref.text_content().split(" · ")[2].split()[0])
                assert_close(rate, cell["baseline"][0], 0.000501, (track, version))
        else:
            expect(root.locator(".rs-data th")).to_have_count(3)
        check_baseline(root, list(cells.values()))

        points = {(v, p["threads"]): p for v, c in cells.items() for p in c["points"]}
        expect(root.locator(".rs-data tbody tr")).to_have_count(len(points))
        marks = root.locator(".bh-scaling-point").evaluate_all(
            "marks => marks.map(m => [m.dataset.arm, +m.dataset.thread, +m.dataset.value])"
        )
        assert len(marks) == len(points)
        assert {(version, t) for version, t, _ in marks} == points.keys()
        for version, t, rate in marks:
            assert_close(rate, points[version, t]["gbps"][0], 0.000501, (version, track, t))
        check_layout(page, "#release-scaling", layout, theme, track)
        root.locator(".rs-data summary").click()
        expect(root.locator(".rs-data tbody tr").first).to_be_visible()
        table = root.locator(".rs-data .bh-scroll")
        assert table.evaluate("el => el.scrollWidth <= el.clientWidth + 1"), (layout, track)
        check_layout(page, "#release-scaling", layout, theme, (track, "table"))


def check_releases(browser, base_url, output, layout, theme):
    """Exercise the public pages first, then simulated receipts without writing fixture data."""
    context, page, errors = make_context(browser, layout, theme)
    root = page.locator("#release-scaling")
    for route in ("benchmarks/", "benchmarks/history/"):
        with page.expect_response(
            lambda r: r.url.split("?")[0].endswith("/assets/release-scaling.json")
        ) as response:
            page.goto(base_url + route, wait_until="networkidle")
        assert response.value.ok
        # At the domain root an extra ../ goes unnoticed. On Pages it escapes the site.
        prefix = "../" if route == "benchmarks/" else "../../"
        expect(root).to_have_attribute("data-src", prefix + "assets/release-scaling.json")
        data = response.value.json()
        assert data["releases"][0]["version"] == "0.1.0"
        expect(root).to_contain_text("libdeflate " + data["libdeflate"])
        expect(page.locator("#research-hero, #bench-history")).to_have_count(0)
        shown = data["releases"][-1:] if route == "benchmarks/" else data["releases"]
        if any(not r["tracks"] and not r.get("exclusion") for r in shown):
            expect(root).to_contain_text("Awaiting verified")
        for release in shown:
            if reason := release.get("exclusion"):
                expect(root).to_contain_text(
                    "No verified i9 result for upigz " + release["version"]
                )
                expect(root).to_contain_text(reason["reason"])
                expect(root.locator(f'a[href="{reason["url"]}"]')).to_have_count(1)
        if not any(r["tracks"] for r in shown):
            expect(root.locator(".bh-scaling-point")).to_have_count(0)
            expect(root.locator(".rs-reference")).to_have_count(0)
        check_layout(page, "#release-scaling", layout, theme, route)
        save_shot(
            page, "#release-scaling", output, route.strip("/").replace("/", "-"), layout, theme
        )
        root.get_by_role("radio", name="Fresh whole-output API").press("ArrowRight")
        expect(root.get_by_role("radio", name="CLI end-to-end")).to_be_focused()
        select_radio(root, "Measurement", "Bounded streaming API")
        expect(root.get_by_role("radiogroup", name="Scale")).to_have_count(0)
        expect(root).to_contain_text("no matching streaming API")
        check_layout(page, "#release-scaling", layout, theme, "stream")
        check_release_points(page, root, shown, layout, theme)

    # Two different baseline measurements. Each version has one point per upigz thread.
    from release_scaling import protocol

    def fixture(index):
        rows = []
        for r, track, arm, t in protocol.plan():
            factor = {"fresh": 1, "cli": 2, "stream": 3}[track]
            ns = index * 200_000_000 if arm == "libdeflate" else factor * 600_000_000 // t
            rows.append([r, track, arm, t, ns])
        return {"version": f"0.{index}.0", "tracks": protocol.score(rows)}

    page.route("**/assets/release-scaling.json*", lambda route: route.fulfill(json=data))
    # A later valid release must not fill a gap for an excluded predecessor.
    if data["releases"][0].get("exclusion"):
        data["releases"] = [data["releases"][0], fixture(2)]
        page.reload(wait_until="networkidle")
        expect(root).to_contain_text("No verified i9 result for upigz 0.1.0")
        expect(root.locator(".rs-reference")).to_have_count(1)
        expect(root.locator(".bh-scaling-point")).to_have_count(len(data["threads"]))
        expect(root.locator('.bh-scaling-point[data-arm="0.1.0"]')).to_have_count(0)
        select_radio(root, "Release", "0.1.0")
        expect(root.locator(".rs-data, .rs-reference, .bh-scaling-point")).to_have_count(0)
    data["releases"] = [fixture(1), fixture(2)]
    page.reload(wait_until="networkidle")
    expect(root.get_by_role("radio", name="All releases")).to_have_attribute("aria-checked", "true")
    expect(root.locator(".rs-reference")).to_have_count(2)
    expect(root.locator(".bh-scaling-point")).to_have_count(2 * len(data["threads"]))
    expect(root.locator(".bh-rel")).to_have_count(2)
    point = root.locator('.bh-scaling-point[data-arm="0.2.0"][data-thread="6"]')
    expect(point).to_have_attribute("data-value", "2.684")
    check_layout(page, "#release-scaling", layout, theme, "overlay")
    check_baseline(root, [r["tracks"]["fresh"] for r in data["releases"]])
    point.focus()
    point.press("Enter")
    expect(root.locator(".bh-scaling-readout")).to_contain_text("4.000×")
    raised = root.locator(".bh-raise")
    expect(raised.locator(".bh-dot")).to_have_count(len(data["threads"]))
    expect(raised.locator(".bh-hit, [tabindex], text")).to_have_count(0)
    assert raised.locator(".bh-dot").first.evaluate(
        "dot => getComputedStyle(dot).fill"
    ) == point.locator(".bh-dot").evaluate("dot => getComputedStyle(dot).fill")
    point.press("Escape")
    expect(root.locator(".bh-reset-focus")).to_be_hidden()
    expect(raised.locator(".bh-dot")).to_have_count(0)
    select_radio(root, "Release", "0.2.0")
    select_radio(root, "Measurement", "CLI end-to-end")
    expect(root.locator(".bh-rel")).to_have_count(1)
    expect(point).to_have_attribute("data-value", "1.342")
    root.locator("summary").click()
    expect(root.locator("tbody tr")).to_have_count(len(data["threads"]))
    check_layout(page, "#release-scaling", layout, theme, "release detail")
    select_radio(root, "Measurement", "Bounded streaming API")
    expect(root.locator(".rs-reference, .rs-baseline")).to_have_count(0)
    expect(point).to_have_attribute("data-value", "0.895")
    check_release_points(page, root, data["releases"][-1:], layout, theme)
    assert not errors, errors
    context.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", help="Check a deployed site instead of the local build")
    parser.add_argument(
        "--releases-only",
        action="store_true",
        help="Only the release pages, including synthetic overlays",
    )
    parser.add_argument("--site", type=Path, default=ROOT / "site")
    parser.add_argument("--chromium", default=DEFAULT_CHROMIUM)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--layout", choices=tuple(VIEWPORTS), action="append")
    args = parser.parse_args()
    if args.out:
        args.out.mkdir(parents=True, exist_ok=True)
    server, base_url = (
        (None, args.base_url.rstrip("/") + "/") if args.base_url else serve(args.site)
    )
    try:
        with sync_playwright() as p:
            browser = p.chromium.launch(executable_path=args.chromium)
            try:
                for layout in args.layout or VIEWPORTS:
                    themes = (
                        ("default", "slate") if layout in ("desktop", "mobile") else ("default",)
                    )
                    for theme in themes:
                        check_releases(browser, base_url, args.out, layout, theme)
                        if args.releases_only:
                            print(f"chromium: {layout}, {theme} passed (release pages)", flush=True)
                            continue
                        check_history(browser, base_url, args.out, layout, theme)
                        check_alternatives(browser, base_url, args.out, layout, theme)
                        check_benchmarks(browser, base_url, args.out, layout, theme)
                        print(f"chromium: {layout}, {theme} passed (all 5 pages)", flush=True)
            finally:
                browser.close()
    finally:
        if server:
            server.shutdown()


if __name__ == "__main__":
    main()
