# The docs toolchain, pinned as in .github/workflows/site.yml (change both together).
docs_with := "--with zensical==0.0.71 --with ruff==0.17.1"

# Build the site, serve it and rebuild on change
docs-serve: docs-data
   uv run --no-project -p 3.13 {{docs_with}} zensical serve

# A clean, strict build into site/
docs-build: docs-data
   uv run --no-project -p 3.13 {{docs_with}} zensical build --clean --strict

# The build, the site checks and the examples in the pages
docs-check: docs-build
   uv run --no-project -p 3.13 python docs/scripts/check_site.py
   uv run --no-project -p 3.13 python docs/scripts/check_render.py
   uv run --no-project -p 3.13 --with jsonschema==4.25.1 python -m unittest docs/scripts/test_performance_model.py
   uv run --no-project -p 3.13 --with playwright==1.56.0 python docs/scripts/check_perf_model.py
   uv run --no-project -p 3.13 --with playwright==1.56.0 python docs/scripts/check_compete.py

# Open the pages changed since BASE in Chromium: checks, and screenshots in site-shots/
docs-look BASE="origin/master": docs-build
   uv run --no-project -p 3.13 --with playwright==1.56.0 python docs/scripts/look_pages.py --changed {{BASE}}

# Generate the same release series, evidence charts and snippets as site.yml.
docs-data:
   uv run --no-project -p 3.13 python docs/scripts/bench_history.py
   uv run --no-project -p 3.13 python docs/scripts/competition.py
   uv run --no-project -p 3.13 python docs/scripts/performance_model.py

# What the newest release still has to measure for the performance model (docs/RELEASING.md §6)
model-due:
   uv run --no-project -p 3.13 python docs/scripts/performance_model.py --due
