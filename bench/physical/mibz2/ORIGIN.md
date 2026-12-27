# From mibz2

`coop_measure.py` is [lmmx/mibz2](https://github.com/lmmx/mibz2)'s `bench/coop_measure.py`, byte for
byte, at `e332590763d5760baada98188a9f3f83b0f0150c` (the head of its #4111). Fix it there and copy it
back. `bench/physical/test_physical.py` checks its SHA-256:

    1ae4a4443ae4ab8eec59407f727f9fc3121613516419854d1b957cdbac07547d

upigz uses its registered order (`arm_order`, `expected_cells`, `batch_rounds`) and its refusal of
any grid that departs from it (`verify_grid`). What starts the processes (`measure_batch`) is not
used: it calls mibz2's `ab`, and `bench/physical/run.py` stands in its place.
