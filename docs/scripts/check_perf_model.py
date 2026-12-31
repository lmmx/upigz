#!/usr/bin/env python3
"""Load the Performance model page in Chromium and check that its data arrives and is drawn.

    uv run --no-project -p 3.13 --with playwright==1.56.0 python docs/scripts/check_perf_model.py \
        [--site DIR | --base-url URL] [--commit SHA] [--chromium PATH]

Without --base-url it serves the built site under its own base path (the page's canonical URL:
/upigz/ in production, /upigz/pr-preview/pr-N/ for a preview), so a data address that only works
at the root fails here, before a deployment. With --base-url it checks a deployed copy.

It opens the page directly, and from Benchmarks by its link (the theme then replaces the page
without loading it again), at a desktop and a phone width. Each time:

- the page's data-src must resolve to assets/performance-model.json under the base path, answer
  200 with the right schema and, with --commit, come from that commit;
- every contract must be drawn, and none may show another's studies;
- there must be no console error, no failed request and no sideways scrolling.
"""

import argparse
import functools
import http.server
import re
import sys
import threading
from pathlib import Path
from urllib.parse import urlparse

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[2]
PAGE = "benchmarks/performance-model/"
DATA = "assets/performance-model.json"
VIEWPORTS = {"desktop": (1280, 900), "phone": (390, 844)}
CONTRACTS = {"fresh": "Fresh output", "streaming": "Streaming", "cli": "Command"}


def base_path(site):
    """The path the build expects to be served under, from the page's canonical link."""
    html = (site / PAGE / "index.html").read_text()
    canonical = re.search(r'<link[^>]*rel="?canonical"?[^>]*>', html)[0]
    path = urlparse(re.search(r'href="?([^">\s]+)', canonical)[1]).path
    if not path.endswith(PAGE):
        sys.exit(f"unexpected canonical address: {path}")
    return path.removesuffix(PAGE)


def serve(site, base):
    """Serve the build under its base path, and nothing outside it."""

    class Handler(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def send_head(self):
            if not self.path.startswith(base):
                self.send_error(404)
                return None
            self.path = "/" + self.path[len(base) :]
            return super().send_head()

    server = http.server.ThreadingHTTPServer(
        ("127.0.0.1", 0), functools.partial(Handler, directory=str(site))
    )
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return f"http://127.0.0.1:{server.server_address[1]}{base}"


def check(browser, base, viewport, direct, commit):
    """One visit. Returns what went wrong."""
    width, height = VIEWPORTS[viewport]
    context = browser.new_context(viewport={"width": width, "height": height})
    page = context.new_page()
    problems, answers = [], []

    def ours(url):
        return url.startswith(base)

    page.on("pageerror", lambda e: problems.append(f"uncaught exception: {str(e)[:200]}"))
    page.on(
        "console",
        lambda m: (
            m.type == "error"
            and "Failed to load resource" not in m.text
            and "api.github.com" not in m.text
            and problems.append(f"console error: {m.text[:200]}")
        ),
    )
    page.on(
        "response",
        lambda r: ours(r.url) and r.status >= 400 and problems.append(f"HTTP {r.status}: {r.url}"),
    )
    page.on("response", lambda r: DATA in r.url and answers.append(r))
    if direct:
        page.goto(base + PAGE)
    else:
        # Instant navigation takes a link only once the page has its sitemap, which it fetches
        # after load. A click before that opens a new document, as a reader's would.
        page.goto(base + "benchmarks/", wait_until="networkidle")
        page.evaluate("window.sameDocument = true")
        page.locator(f'a[href*="performance-model"]').first.evaluate("a => a.click()")
    root = page.locator("#perf-model")
    try:
        page.wait_for_selector("#perf-model[data-ready], #perf-model[data-error]", timeout=20_000)
    except Exception:
        context.close()
        return problems + ["the page's data was never drawn"]
    if root.get_attribute("data-error"):
        problems.append(f"the page says: {root.inner_text()[:200]}")
    if not direct and not page.evaluate("window.sameDocument === true"):
        problems.append("the link loaded a new document, so instant navigation wasn't tested")

    want = base + DATA
    got = [a for a in answers if a.url.split("?")[0] == want]
    if len(got) != 1 or len(answers) != 1:
        problems.append(f"expected one request for {want}, saw {[a.url for a in answers]}")
    else:
        data = got[0].json()
        if got[0].status != 200 or data.get("schema") != "perf-model-readout/v1":
            problems.append(f"{want}: status {got[0].status}, schema {data.get('schema')}")
        served = data["project"]["current_commit"]
        if commit and served != commit:
            problems.append(f"{want} is from {served}, not {commit}")
        studies = data["evaluations"] + data["extensions"]["planned_studies"]
        for contract, label in CONTRACTS.items():
            page.get_by_role("radio", name=label, exact=True).click()
            page.wait_for_selector(f'#perf-model[data-ready="{contract}"]')
            shown = page.locator("#perf-model .pm-study-head b").all_inner_texts()
            own = [s["title"] for s in studies if s["contract"] == contract]
            if shown != own:
                problems.append(f"{contract}: shows {shown}, not {own}")
            if page.locator("#perf-model svg").count() < 3:
                problems.append(f"{contract}: charts are missing")
            wide = page.evaluate(
                "() => { const r = document.getElementById('perf-model').getBoundingClientRect();"
                "return document.documentElement.scrollWidth > innerWidth + 1 ? ['the page'] :"
                "[...document.querySelectorAll('#perf-model .pm-panel *')].filter((e) => {"
                "const b = e.getBoundingClientRect(); return b.width && b.right > r.right + 1; })"
                ".map((e) => e.outerHTML.slice(0, 80)); }"
            )
            if wide:
                problems.append(f"{contract}: reaches past the page's edge: {wide[:3]}")
    context.close()
    return problems


def main():
    """Check every way in, at both widths."""
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--site", type=Path, default=ROOT / "site")
    ap.add_argument("--base-url", help="a deployed site's address, instead of a local build")
    ap.add_argument("--commit", help="the commit the data must come from")
    ap.add_argument("--chromium", help="a Chromium binary, instead of Playwright's own")
    a = ap.parse_args()
    base = a.base_url.rstrip("/") + "/" if a.base_url else serve(a.site, base_path(a.site))
    failed = 0
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=a.chromium)
        for viewport in VIEWPORTS:
            for direct in (True, False):
                for problem in check(browser, base, viewport, direct, a.commit):
                    failed += 1
                    print(f"{viewport}, {'opened' if direct else 'by link'}: {problem}")
        browser.close()
    if failed:
        sys.exit(1)
    print(f"{base}{PAGE}: data loaded and drawn, 2 widths, opened and by link")


if __name__ == "__main__":
    main()
