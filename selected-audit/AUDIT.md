# Independent local price audit

Run after the decoder choice and evidence commit are frozen, using Python 3.11 or newer.

    python3 -I post_audit.py --self-test
    python3 -I post_audit.py frozen.json > recomputed.json

The program reads local git objects and optional retained files. It does not invoke a decoder, compiler, network client, timing executable or project analysis code. Supply exact commit hashes. The selected revision may include documentation updates over the decoder commit. Their decoder source and crate manifest must agree.

    {
      "repo": "/workspace/upigz",
      "evidence": "EVIDENCE_COMMIT",
      "selected": "SELECTED_COMMIT",
      "decoder": "DECODER_COMMIT",
      "corpus": "/workspace/upigz/target/i9-qual/corpus",
      "extra_inputs": "/workspace/scratch/climb/extra-inputs",
      "buildroot": "/workspace/scratch/climb",
      "rounds": {
        "r7": {},
        "r9": {},
        "r9b": {},
        "validate": {},
        "extra": {},
        "small": {},
        "guard": {}
      }
    }

Include guard only if the confirmation triggered it. In each round use dir to specify the evidence directory, builddir for a distinct retained build directory, and harness for a separate runner commit. The default harness is the candidate commit except for R9b which uses d277db2. An explicitly partial check may set partial to true to skip whole rounds. Without corpus, extra_inputs or buildroot the corresponding optional file checks are absent from the report.

The original d669270 source supplies the physical fresh grid, child and control. W5 supplies the extra SHA-256 pins. Reserved short hashes and the small gzip hash were recorded before selection. All original byte lengths, output hashes and SHA-256 preflights must agree. Process counts are the scheduled child calls. The archive contains no per-row PID. The qualified child exposes no chunk census.

| Round | Seed | Mirrored pairs per layout | Timed calls | Preflight |
|---|---:|---:|---:|---:|
| R7 | 2907 | 35 | 4900 | 70 |
| R9 | 2909 | 40 | 4000 | 50 |
| R9b | 2912 | 60 | 3600 | 30 |
| Confirmation | 2991 | 60 | 8640 | 72 |
| Reserved files | 2992 | 24 | 1536 | 32 |
| Small members | 2993 | 12 | 288 | 12 |
| Additional guard | 2994 | 80 | 1280 per flagged cell | 8 per flagged cell |

The audit adds release time to each API observation before computing log contrasts. Each Student interval uses one observation per mirrored pair ID for each layout, or the mean of that pair across D and J for DJ. The independent t quantile uses a trigonometric integral recurrence. Results are [geometric ratio, lower, upper]. The audit checks every archived summary and R7 interaction along with R7's rounded log table. Ratios below one favor the numerator. R7's overlap_screen is R6/R7. The continuation ratio is always incumbent/R9, using prev/cand in R9 and cand/prev in R9b. These comparisons use different layouts and remain separate. The identical copy always tests cand/same. copy_outside lists intervals extending outside [0.95,1.05] by layout group and metric. Stats list median, interpolated p95 and maximum.

The follow-up must contain only the triggered confirmation cells in original order. The audit verifies the summary against the raw rows, enumerates reasons using the archived five-decimal values, recomputes them independently, and lists any precision-sensitive thresholds. It checks the confirming summary's exact SHA-256 against the four-arm diagnostic input metadata. For primary cells each metric triggers on either layout estimate or pooled upper above 1.03. For secondary cells each metric triggers on D or pooled upper or J estimate above 1.05. Every cell also triggers on a median RSS ratio above 1.10. Equality does not trigger. The report keeps both experiments and flags repeated adverse points for investigation. No local interval accounts for selection or supplies physical qualification.

The original fallback for binary/4T would have used 1 MiB but 9c6d4ec sets 256 KiB. The 50 raw R9 preflight records show that all eight repaired rows per cell retain 14 docs chunks with three recoveries at 4/10/20T and 19 binary chunks with no recoveries at 4/20T, each in one stretch. The script rechecks this after freezing, including R9b at 4/10/20T. Only static and synthetic checks were performed while preparing this extension.
