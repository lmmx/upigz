# New local confirmation

Source and harness d7a5afc. Child source, manifest and lockfile byte-identical
to d669270d's physical child. Both compiler commands checked against the
expected flags for all three crates. See the separate layout record.
The analysis in bench/fresh_climb/measure.py flagged zero local guard cells.
The planned diagnostic exited before any build or measurement (guard.txt).
No extra cells, revised sample sizes or exclusions. Local confirmation
has 19/48 copy intervals inside the band. It does not establish qualification.

    taskset -c 0-3 python3 bench/fresh_climb/measure.py NEW_DIR d7a5afc --set validate --pairs 60 --seed 2991
    taskset -c 0-3 python3 bench/fresh_climb/measure.py CONDITIONAL_NEW_DIR d7a5afc --set guard --recheck NEW_DIR --pairs 80 --seed 2994

Use pretest/check_layouts.py with the parent build directory and validate.
