"""Generate deterministic pure-stdlib SVG summarizing three-host identifiability and model falsification.

Four panels derived live from recovered EPYC/#39 traces and sealed Xeon VM controls:
  Panel A: Algebraic rank & nullity before (EPYC traces) vs after (Xeon S1-S5 controls).
  Panel B: Fair NNLS negative controls across matched non-page targets (including full-rank
           18/18 Xeon -> EPYC and #39 i9).
  Panel C: Competing models M0-M3 directional accuracy, wrong calls, and abstention discipline
           (retrospective EPYC/#39 + prospective unseen Xeon VM).
  Panel D: Cross-host log2-ratio spectrum separating Tier-2 portable signs from Tier-4 sign
           flips across EPYC VM, Xeon VM, and spent #39 diagnostic i9.

Preserves #39 INVALID and CP71 calibration HOLD. No external dependencies; byte-exact replayable.
"""

from __future__ import annotations

import html
import math
from pathlib import Path
import sys

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from composable.identifiability import _paired_sign_counts, cross_host_identifiability_audit
    from composable.interface import DEFAULT_XEON_DIR, synthesize_three_host_evidence
    from composable.recover import recover_all
    from composable.xeon_eval import evaluate_xeon
else:
    from .identifiability import _paired_sign_counts, cross_host_identifiability_audit
    from .interface import DEFAULT_XEON_DIR, synthesize_three_host_evidence
    from .recover import recover_all
    from .xeon_eval import evaluate_xeon

HERE = Path(__file__).resolve().parent
OUT_SVG = HERE / "identifiability.svg"

BG = "#fcfcfd"
CARD = "#ffffff"
BORDER = "#d8dee9"
INK = "#1f2933"
MUTED = "#52606d"
GRID = "#e5e9f0"
GREEN = "#1b7f5a"
TEAL = "#0b7285"
BLUE = "#2b5c8f"
AMBER = "#c06c14"
RED = "#b83232"
SLATE = "#64748b"


def _esc(text: str) -> str:
    return html.escape(text, quote=True)


def render_svg(xeon_dir: Path = DEFAULT_XEON_DIR) -> str:
    recovered = recover_all()
    synth = synthesize_three_host_evidence(xeon_dir)
    retro_ident = cross_host_identifiability_audit(recovered)
    prosp = evaluate_xeon(xeon_dir, recovered)
    inv_counts = synth["record_inventory"]

    W, H = 1360, 748
    parts: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">',
        "<style>",
        "text { font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif; }",
        ".mono { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }",
        "</style>",
        f'<rect x="0" y="0" width="{W}" height="{H}" fill="{BG}"/>',
        f'<text x="28" y="34" font-size="19" font-weight="700" fill="{INK}">'
        "Composable Structural Performance Interface: Three-Host Identifiability &amp; Falsification"
        "</text>",
        f'<text x="28" y="55" font-size="12" fill="{MUTED}">'
        f"{inv_counts['total_records']:,} observation records "
        f"({inv_counts['recovered_epyc_and_i9_records']:,} EPYC/#39 recovered + "
        f"{inv_counts['independent_xeon_vm_records']:,} Xeon VM controls; "
        f"{inv_counts['calibration_eligible_records']} calibration-eligible) | "
        f"Status: {synth['status']} | #39: {synth['audit39_status']} | Calibration map: empty"
        "</text>",
    ]

    # ---------- Panel A: Algebraic Rank & Nullity (top-left) ----------
    ax, ay, aw, ah = 28, 76, 412, 290
    parts.append(f'<rect x="{ax}" y="{ay}" width="{aw}" height="{ah}" rx="6" fill="{CARD}" stroke="{BORDER}"/>')
    parts.append(
        f'<text x="{ax + 16}" y="{ay + 24}" font-size="13.5" font-weight="700" fill="{INK}">'
        "A. Algebraic Rank Audit (18 Design Features)"
        "</text>"
    )
    parts.append(
        f'<text x="{ax + 16}" y="{ay + 41}" font-size="11" fill="{MUTED}">'
        "Deterministic feature matrix before vs after S1-S5 controls"
        "</text>"
    )

    ra = retro_ident["algebraic_rank_audits"]
    xeon_ra = synth["algebraic_rank_comparison"]["xeon_controls_arm_A"]
    rank_rows = [
        ("EPYC panel_vm", ra["panel_vm_arm_A"]["rank"], len(ra["panel_vm_arm_A"]["active_features"]), ra["panel_vm_arm_A"]["nullity"], "inf", AMBER),
        ("EPYC return_path", ra["return_path_arm_A"]["rank"], len(ra["return_path_arm_A"]["active_features"]), ra["return_path_arm_A"]["nullity"], "inf", AMBER),
        ("EPYC combined", ra["epyc_combined_arm_A"]["rank"], len(ra["epyc_combined_arm_A"]["active_features"]), ra["epyc_combined_arm_A"]["nullity"], "inf", RED),
        ("Xeon S1-S5 (new)", xeon_ra["rank"], xeon_ra["active_features"], xeon_ra["nullity"], f"{xeon_ra['condition_number']:.1f}", GREEN),
    ]
    bar_x0 = ax + 132
    bar_w = 182
    for idx, (label, rk, act, nul, cond_s, col) in enumerate(rank_rows):
        ry = ay + 68 + idx * 46
        parts.append(f'<text x="{ax + 16}" y="{ry + 14}" font-size="11.5" font-weight="600" fill="{INK}">{_esc(label)}</text>')
        parts.append(f'<rect x="{bar_x0}" y="{ry}" width="{bar_w}" height="18" rx="3" fill="{GRID}"/>')
        act_w = bar_w * (act / 18.0)
        parts.append(f'<rect x="{bar_x0}" y="{ry}" width="{act_w:.1f}" height="18" rx="3" fill="#cbd5e1"/>')
        rk_w = bar_w * (rk / 18.0)
        parts.append(f'<rect x="{bar_x0}" y="{ry}" width="{rk_w:.1f}" height="18" rx="3" fill="{col}"/>')
        parts.append(
            f'<text x="{bar_x0 + bar_w + 8}" y="{ry + 13}" font-size="10.6" class="mono" fill="{INK}">'
            f"{rk}/{act} (n={nul})"
            "</text>"
        )
        parts.append(
            f'<text x="{bar_x0}" y="{ry + 31}" font-size="10" fill="{MUTED}">'
            f"unexercised={18 - act}, nullity={nul}, cond={cond_s}"
            "</text>"
        )
    parts.append(
        f'<text x="{ax + 16}" y="{ay + ah - 15}" font-size="9.6" fill="{MUTED}">'
        "Color = independent rank; gray = collinear active; track = 18 total."
        "</text>"
    )

    # ---------- Panel B: Fair NNLS Negative Controls (bottom-left, matched non-page) ----------
    bx, by, bw, bh = 28, 384, 412, 336
    parts.append(f'<rect x="{bx}" y="{by}" width="{bw}" height="{bh}" rx="6" fill="{CARD}" stroke="{BORDER}"/>')
    parts.append(
        f'<text x="{bx + 16}" y="{by + 24}" font-size="13.5" font-weight="700" fill="{INK}">'
        "B. Fair NNLS Negative Controls (Matched Non-Page)"
        "</text>"
    )
    parts.append(
        f'<text x="{bx + 16}" y="{by + 41}" font-size="10.5" fill="{MUTED}">'
        "Zero-intercept, per-lane wall, 1/y^2 weighted, 0 negative weights"
        "</text>"
    )
    fc = synth["fair_linear_negative_controls"]
    epyc_nnls = fc["epyc_to_return_path_and_i9"]["M4_FairNNLS"]["wall"]["evaluation"]
    epyc_to_xeon = fc["epyc_to_xeon_prospective"]["M4_FairNNLS"]["wall"]
    fr_xeon = fc["full_rank_18_xeon_to_epyc_and_i9"]["targets"]
    nnls_rows = [
        ("EPYC -> return_path", epyc_nnls["out_of_study_return_path"]["median_abs_err_pct"], epyc_nnls["out_of_study_return_path"]["worst_abs_err_pct"], AMBER),
        ("EPYC -> Xeon (prosp.)", epyc_to_xeon["median_abs_err_pct"], epyc_to_xeon["worst_abs_err_pct"], RED),
        ("EPYC -> #39 non-page", epyc_nnls["cross_host_i9_39_diagnostic"]["median_abs_err_pct"], epyc_nnls["cross_host_i9_39_diagnostic"]["worst_abs_err_pct"], RED),
        ("Xeon 18/18 -> EPYC", fr_xeon["epyc_nonpage_clean"]["M4_FullRank_Xeon_NNLS"]["wall"]["median_abs_err_pct"], fr_xeon["epyc_nonpage_clean"]["M4_FullRank_Xeon_NNLS"]["wall"]["worst_abs_err_pct"], RED),
        ("Xeon 18/18 -> #39", fr_xeon["i9_39_nonpage_diagnostic"]["M4_FullRank_Xeon_NNLS"]["wall"]["median_abs_err_pct"], fr_xeon["i9_39_nonpage_diagnostic"]["M4_FullRank_Xeon_NNLS"]["wall"]["worst_abs_err_pct"], "#7f1d1d"),
    ]
    max_pct = 150.0
    nx0 = bx + 150
    nw = 165
    for idx, (label, med_e, worst_e, col) in enumerate(nnls_rows):
        ry = by + 68 + idx * 44
        parts.append(f'<text x="{bx + 16}" y="{ry + 13}" font-size="11" font-weight="600" fill="{INK}">{_esc(label)}</text>')
        parts.append(f'<rect x="{nx0}" y="{ry}" width="{nw}" height="16" rx="3" fill="{GRID}"/>')
        fw = nw * min(med_e, max_pct) / max_pct
        parts.append(f'<rect x="{nx0}" y="{ry}" width="{fw:.1f}" height="16" rx="3" fill="{col}"/>')
        parts.append(
            f'<text x="{nx0 + nw + 8}" y="{ry + 12}" font-size="10.5" class="mono" fill="{INK}">'
            f"{med_e:.1f}%"
            "</text>"
        )
        parts.append(
            f'<text x="{nx0}" y="{ry + 29}" font-size="9.8" fill="{MUTED}">'
            f"worst |err| = {worst_e:.0f}% (wall med |err|)"
            "</text>"
        )
    parts.append(
        f'<text x="{bx + 16}" y="{by + bh - 26}" font-size="9.8" font-weight="600" fill="{RED}">'
        "Even full-rank 18/18 NNLS collapses on matched non-page targets:"
        "</text>"
    )
    parts.append(
        f'<text x="{bx + 16}" y="{by + bh - 12}" font-size="9.8" font-weight="600" fill="{RED}">'
        "cross-host failure is physical/structural, not rank deficiency."
        "</text>"
    )

    # ---------- Panel C: Competing Models Directional Scorecard (top-right) ----------
    cx, cy, cw, ch = 458, 76, 874, 240
    parts.append(f'<rect x="{cx}" y="{cy}" width="{cw}" height="{ch}" rx="6" fill="{CARD}" stroke="{BORDER}"/>')
    parts.append(
        f'<text x="{cx + 16}" y="{cy + 24}" font-size="13.5" font-weight="700" fill="{INK}">'
        "C. Competing Models M0-M3: Directional Accuracy, Wrong Calls &amp; Abstention Discipline"
        "</text>"
    )
    parts.append(
        f'<text x="{cx + 16}" y="{cy + 41}" font-size="11" fill="{MUTED}">'
        "Left: Retrospective EPYC + #39 (62 contrasts) | Right: Prospective unseen Xeon VM (40 contrasts, frozen models.py)"
        "</text>"
    )

    retro_sc = synth["retrospective_scorecard"]
    prosp_sc = synth["prospective_xeon_scorecard"]
    models_disp = [
        ("M0_AdditiveWarm", "M0 AdditiveWarm", SLATE),
        ("M1_FirstTourAdditive", "M1 FirstTourAdd", BLUE),
        ("M2_OccScaledHeuristic", "M2 OccHeuristic (neg.)", AMBER),
        ("M3_ComposableInterface", "M3 ComposableInterface", GREEN),
    ]
    for title, sc, sx in (
        ("Retrospective (EPYC + #39)", retro_sc, cx + 16),
        ("Prospective (Unseen Xeon VM)", prosp_sc, cx + 450),
    ):
        parts.append(f'<text x="{sx}" y="{cy + 65}" font-size="11.5" font-weight="700" fill="{INK}">{_esc(title)}</text>')
        bx0 = sx + 158
        bw0 = 152
        for m_idx, (m_key, m_lbl, col) in enumerate(models_disp):
            row = sc[m_key]
            acc = (row["accuracy_on_resolved_calls"] or 0.0) * 100.0
            ry = cy + 80 + m_idx * 36
            parts.append(f'<text x="{sx}" y="{ry + 13}" font-size="11" font-weight="600" fill="{INK}">{_esc(m_lbl)}</text>')
            parts.append(f'<rect x="{bx0}" y="{ry}" width="{bw0}" height="16" rx="3" fill="{GRID}"/>')
            parts.append(f'<rect x="{bx0}" y="{ry}" width="{bw0 * acc / 100.0:.1f}" height="16" rx="3" fill="{col}"/>')
            parts.append(
                f'<text x="{bx0 + bw0 + 8}" y="{ry + 12}" font-size="10.5" class="mono" fill="{INK}">'
                f"{acc:5.1f}% ({row['correct']}/{row['called_resolved']})"
                "</text>"
            )
            tie_calls = row.get("called_on_unresolved_tie", 0)
            ref_total = row.get("refused", 0) + row.get("closure_refused", 0)
            parts.append(
                f'<text x="{bx0}" y="{ry + 28}" font-size="9.6" fill="{MUTED}">'
                f"wrong={row['wrong']}  tie_calls={tie_calls}  refused={ref_total}"
                "</text>"
            )

    # ---------- Panel D: Cross-Host Log-Ratio Spectrum (bottom-right) ----------
    dx, dy, dw, dh = 458, 334, 874, 386
    parts.append(f'<rect x="{dx}" y="{dy}" width="{dw}" height="{dh}" rx="6" fill="{CARD}" stroke="{BORDER}"/>')
    parts.append(
        f'<text x="{dx + 16}" y="{dy + 24}" font-size="13.5" font-weight="700" fill="{INK}">'
        "D. Cross-Host Ratio Spectrum: Tier-2 Portable Signs vs Tier-4 Sign Flips (Log2 Scale)"
        "</text>"
    )
    parts.append(
        f'<text x="{dx + 16}" y="{dy + 41}" font-size="11" fill="{MUTED}">'
        "Dashed vertical line = 1.0x parity. Tier-2 stays strictly &gt;1.0x across all 3 hosts; every Tier-4 row crosses 1.0x."
        "</text>"
    )

    cls = retro_ident["classifications"]
    h4 = prosp["H4_signalling_asymmetry"]
    h5 = prosp["H5_commit_and_bw_crossover"]["inside_over_outside"]
    h2 = prosp["H2_first_use_deconfounding"]
    h6c = prosp["H6_prospective_models"]["cases"]
    i9_alloc_short = _paired_sign_counts(
        recovered["i9_39_diagnostic"],
        lambda r: r.key == "allocate/4096/20/spread/run",
        lambda r: r.key == "inside/4096/20/spread/run",
    )

    # Each point: (label, ratio, color, placement) where placement is (above_bool, anchor, dx_px)
    spectrum_rows = [
        (
            "Page first / rewrite (wall)",
            "Tier 2",
            [
                ("#39", cls["first_use.page_first_touch_gt_rewrite"]["evidence"]["i9_base_4w_diag"]["wall_ratio_median"], RED, (True, "middle", 0)),
                ("Xeon", h6c["xeon_page_first_vs_rewrite_base/wall"]["paired_ratio_median"], TEAL, (False, "middle", 0)),
                ("EPYC", cls["first_use.page_first_touch_gt_rewrite"]["evidence"]["epyc_base_2w"]["wall_ratio_median"], BLUE, (True, "middle", 0)),
            ],
        ),
        (
            "Broadcast / signal (CPU)",
            "Tier 2",
            [
                ("Xeon n3d", h4["n3_unoversub_bcast_over_signal_dedicated"]["cpu"]["ratio_median"], TEAL, (True, "middle", 0)),
                ("#39 long", cls["signalling.broadcast_cpu_gt_signal_cpu"]["evidence"]["i9_20w_long_diag"]["cpu_ratio_median"], RED, (False, "middle", 0)),
                ("Xeon n12s", h4["n12_oversub_bcast_over_signal_shared"]["cpu"]["ratio_median"], GREEN, (True, "middle", 0)),
                ("EPYC", cls["signalling.broadcast_cpu_gt_signal_cpu"]["evidence"]["epyc_20w"]["cpu_ratio_median"], BLUE, (False, "middle", 0)),
            ],
        ),
        (
            "Inside / outside commit (wall)",
            "Tier 2",
            [
                ("EPYC", cls["commit.inside_wall_gt_outside_wall"]["evidence"]["epyc_4w"]["wall_ratio_median"], BLUE, (True, "end", -5)),
                ("Xeon n4", h5["n4_all4_s131072"]["wall"]["ratio_median"], TEAL, (False, "middle", 0)),
                ("#39 20w", cls["commit.inside_wall_gt_outside_wall"]["evidence"]["i9_20w_diag"]["wall_ratio_median"], RED, (True, "start", 5)),
            ],
        ),
        (
            "Broadcast / signal (wall)",
            "Tier 4",
            [
                ("#39 long", cls["signalling.broadcast_minus_signal_wall"]["evidence"]["i9_20w_20lane_long_wall_ratio_diag"], RED, (True, "middle", 0)),
                ("Xeon n3d", h4["n3_unoversub_bcast_over_signal_dedicated"]["wall"]["ratio_median"], TEAL, (False, "end", -6)),
                ("Xeon n3s", h4["n3_unoversub_bcast_over_signal_shared"]["wall"]["ratio_median"], GREEN, (True, "middle", 0)),
                ("EPYC", cls["signalling.broadcast_minus_signal_wall"]["evidence"]["epyc_20w_4lane_wall_ratio"], BLUE, (False, "middle", 0)),
            ],
        ),
        (
            "Inside / outside commit (CPU)",
            "Tier 4",
            [
                ("#39 20w", cls["commit.inside_minus_outside_cpu"]["evidence"]["i9_20w_cpu_ratio_diag"], RED, (True, "middle", 0)),
                ("Xeon n4", h5["n4_all4_s131072"]["cpu"]["ratio_median"], TEAL, (False, "end", -6)),
                ("EPYC", cls["commit.inside_minus_outside_cpu"]["evidence"]["epyc_4w_cpu_ratio"], BLUE, (True, "middle", 0)),
                ("Xeon n2", h5["n2_packed_s32768"]["cpu"]["ratio_median"], GREEN, (False, "start", 6)),
            ],
        ),
        (
            "Cross-CPU wake (wall)",
            "Tier 4",
            [
                ("#39 4v1", cls["signalling.cross_cpu_wake_wall_direction"]["evidence"]["i9_4w_vs_1w_short_diag"]["wall_ratio_median"], RED, (True, "end", -6)),
                ("EPYC ded", cls["signalling.cross_cpu_wake_wall_direction"]["evidence"]["epyc_ded_vs_shared_20w"]["wall_ratio_median"], BLUE, (False, "start", 6)),
                ("Xeon n1", h4["n1_cross_core_over_shared"]["wall"]["ratio_median"], TEAL, (True, "middle", 0)),
            ],
        ),
        (
            "SMT packed / spread (wall)",
            "Tier 4",
            [
                ("#39 8M", cls["occupancy.smt_packed_vs_spread"]["evidence"]["i9_8m_10w_diag"]["wall_ratio_median"], RED, (True, "end", -7)),
                ("Xeon walk", h2["smt_walks"]["packed_over_spread_2w"]["wall"]["ratio_median"], TEAL, (False, "middle", 0)),
                ("#39 128K", cls["occupancy.smt_packed_vs_spread"]["evidence"]["i9_128k_10w_diag"]["wall_ratio_median"], RED, (True, "start", 7)),
            ],
        ),
        (
            "Allocate / inside (wall)",
            "Tier 4",
            [
                ("Xeon 128K", prosp["H5_commit_and_bw_crossover"]["alloc_contrasts"]["n4_all4_s131072_in_alloc_over_in"]["wall"]["ratio_median"], TEAL, (True, "end", -7)),
                ("#39 long", cls["commit.allocate_minus_inside"]["evidence"]["i9_20w_long_diag"]["wall_ratio_median"], RED, (False, "end", -7)),
                ("EPYC 4w", cls["commit.allocate_minus_inside"]["evidence"]["epyc_4w"]["wall_ratio_median"], BLUE, (False, "start", 7)),
                ("#39 short", i9_alloc_short["wall_ratio_median"], RED, (True, "start", 7)),
            ],
        ),
    ]

    px0 = dx + 275
    pw = 560
    log_min, log_max = math.log2(0.30), math.log2(8.0)

    def x_for(ratio: float) -> float:
        lr = max(log_min, min(log_max, math.log2(ratio)))
        return px0 + pw * (lr - log_min) / (log_max - log_min)

    ticks = [0.35, 0.5, 1.0, 2.0, 4.0, 7.0]
    plot_top = dy + 62
    plot_bot = dy + dh - 44
    for tk in ticks:
        tx = x_for(tk)
        dash = ' stroke-dasharray="4,3"' if tk == 1.0 else ""
        stroke = INK if tk == 1.0 else GRID
        sw = "1.4" if tk == 1.0 else "1"
        parts.append(f'<line x1="{tx:.1f}" y1="{plot_top}" x2="{tx:.1f}" y2="{plot_bot}" stroke="{stroke}" stroke-width="{sw}"{dash}/>')
        parts.append(f'<text x="{tx:.1f}" y="{plot_bot + 16}" text-anchor="middle" font-size="10.2" class="mono" fill="{MUTED}">{tk:g}x</text>')

    sep_y = plot_top + 3 * 35 - 4
    parts.append(f'<line x1="{dx + 16}" y1="{sep_y}" x2="{dx + dw - 16}" y2="{sep_y}" stroke="{BORDER}" stroke-dasharray="3,3"/>')

    for r_idx, (r_label, tier_tag, pts) in enumerate(spectrum_rows):
        ry = plot_top + 16 + r_idx * 35 + (6 if r_idx >= 3 else 0)
        tag_col = GREEN if tier_tag == "Tier 2" else RED
        parts.append(f'<rect x="{dx + 16}" y="{ry - 10}" width="44" height="15" rx="3" fill="{tag_col}" fill-opacity="0.14"/>')
        parts.append(f'<text x="{dx + 38}" y="{ry + 1}" text-anchor="middle" font-size="9.6" font-weight="700" fill="{tag_col}">{tier_tag}</text>')
        parts.append(f'<text x="{dx + 68}" y="{ry + 2}" font-size="11" font-weight="600" fill="{INK}">{_esc(r_label)}</text>')

        xs = [x_for(val) for _, val, _, _ in pts]
        parts.append(f'<line x1="{min(xs):.1f}" y1="{ry - 2}" x2="{max(xs):.1f}" y2="{ry - 2}" stroke="#94a3b8" stroke-width="2"/>')
        for h_lbl, val, col, (above, anchor, dx_px) in pts:
            px = x_for(val)
            parts.append(f'<circle cx="{px:.1f}" cy="{ry - 2}" r="4.5" fill="{col}" stroke="#ffffff" stroke-width="1"/>')
            ly = ry - 9 if above else ry + 11
            parts.append(
                f'<text x="{px + dx_px:.1f}" y="{ly}" text-anchor="{anchor}" font-size="9" class="mono" fill="{col}">'
                f"{_esc(h_lbl)} {val:.2f}x"
                "</text>"
            )

    legend_y = dy + dh - 12
    for idx, (lbl, col) in enumerate(
        [
            ("EPYC VM (4-CPU quota)", BLUE),
            ("Xeon VM (Skylake-SP, S1-S5)", TEAL),
            ("Xeon VM (alternate regime)", GREEN),
            ("#39 i9-10900K (INVALID diagnostic)", RED),
        ]
    ):
        lx = dx + 18 + idx * 212
        parts.append(f'<circle cx="{lx}" cy="{legend_y - 4}" r="4" fill="{col}"/>')
        parts.append(f'<text x="{lx + 9}" y="{legend_y}" font-size="10" fill="{MUTED}">{_esc(lbl)}</text>')

    parts.append("</svg>\n")
    return "\n".join(parts)


def main() -> None:
    target = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_XEON_DIR
    svg = render_svg(target)
    OUT_SVG.write_text(svg, encoding="utf-8")
    print(f"wrote {OUT_SVG} ({len(svg)} bytes)")


if __name__ == "__main__":
    main()
