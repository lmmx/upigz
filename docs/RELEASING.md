# Releasing upigz

The release runbook. The coordinator follows it for every release, and it is referenced from
`CLAUDE.md`. It is mibz2's runbook (lmmx/mibz2's `docs/RELEASING.md`), cut to what applies to a
Rust crate whose Python package holds only its command.

The maintainer's standing instruction (in mibz2, carried over) is that the coordinator releases
itself, without asking first, whenever merged work is worth releasing.

## 1. Is there something worth releasing?

After every merge to master, look at what has merged since the last tag:

```sh
git log <last tag>..master -- src Cargo.toml
```

Worth releasing:
- **A performance gain** shown under its PR's registered rule: the CI bench once it exists, or
  a registered workstation run on the i9 admitted under RULES C5.
- **A memory gain** accepted under PERFORMANCE-POLICY.md §2 ("A memory gain is a gain").
- **A change that is definitely committed to:** a fix users need, or an interface or
  packaging change.

Docs, journal, bench-harness or blog changes alone are not.

## 2. When

- **Release unless the maintainer has said they are asleep or otherwise indisposed.** A broken
  release needs someone to hear of it. Never infer indisposition from silence, a quiet session
  or the time of day (Louis, 17 November 2026, in mibz2).
- **If work becomes releasable while they are indisposed,** release it when they are next
  available, and say so.

## 3. The release's pull request

One pull request prepares a version, and holds everything the release will be checked against:

1. **The version** in `Cargo.toml` and `Cargo.lock`: patch, or minor for an interface change (before
   1.0, a minor version is the one that may break).
2. **`CHANGELOG.md`:** a dated section, `## [X.Y.Z] - YYYY-MM-DD`, saying what changed for users.
   Internal work isn't in it. It is written by hand, and becomes the GitHub release's notes.
3. **The release record,** `bench/releases/X.Y.Z.toml`:
   - `source`: the exact source that is qualified, as `git rev-parse HEAD:<path>` gives it for `src`,
     `Cargo.toml` and `Cargo.lock`;
   - `evidence`: each i9 bundle it rests on, with its commit on `evidence`, SHA-256 and verdict, a
     LOSS included;
   - `decision`: the journal that says why that evidence is enough;
   - `qualified`: `true` only when nothing is outstanding. Until then, `false` with `waiting_for`.
4. **CI:** the tests on x86-64, ARM, Windows and 32-bit, the oldest Rust promised, and the packaged
   crate built, tested and installed by itself. The bench compares the head with master. It checks that nothing got
   worse, and is not re-run until it looks good.

After the merge, the **candidate** is the merge commit. Check it, once its own Test run has passed:

```sh
python3 bench/release.py verify --version X.Y.Z --commit <full SHA>
python3 bench/release.py package --commit <full SHA> --out target/release-package
```

A later commit doesn't change the candidate. If any of those three changes, the record has to be looked at again.

## 4. The release

### The first version (0.1.0), by the maintainer

crates.io doesn't let a workflow create a crate, so Louis publishes the first version, from the
candidate, then hands publication over:

1. **Publish.** Sign in at <https://crates.io> with GitHub and check the email address is verified. At
   <https://crates.io/settings/tokens/new> make a token with the scope `publish-new`, for the crate
   `upigz`, with a short expiry. Then:

   ```sh
   git clone https://github.com/lmmx/upigz upigz-release && cd upigz-release
   git checkout --detach <the candidate's full SHA>
   python3 bench/release.py verify --version 0.1.0 --commit <the same SHA>   # stop if it refuses
   cargo publish --locked --dry-run
   cargo login        # paste the token
   cargo publish --locked
   cargo logout
   ```

   Then revoke the token. A version can't be replaced or deleted once published, only yanked.
2. **Trusted Publisher.** At <https://crates.io/crates/upigz/settings>, add a GitHub publisher:
   owner `lmmx`, repository `upigz`, workflow `release.yml`, environment `crates-io`.

The coordinator then runs the workflow below for 0.1.0. It finds the version published, checks that the
published file is the candidate's file for file, and tags and announces it.

### Every version

1. **Run [Release](https://github.com/lmmx/upigz/actions/workflows/release.yml)** from master with
   the version and the candidate's full SHA. It refuses unless `verify` passes, then publishes with a
   short-lived token, checks the published file, tags `vX.Y.Z`, makes the GitHub release from the
   changelog and rebuilds the site, whose History page lists the version.
2. **Verify:** crates.io has the version, docs.rs has built it, the GitHub release exists, and the
   History page lists it.
3. **A run that stops half-way is run again** with the same inputs: each step that is done is
   recognised. A partial publication is never left unresolved. A bad version is fixed with a patch
   release.

### PyPI

The wheels install the `upigz` command. As in mibz2, run
[Tag Release](https://github.com/lmmx/upigz/actions/workflows/tag.yml) from master with the version's commit. It refuses
unless `verify` passes, tags the commit `py-X.Y.Z` and starts
[CI](https://github.com/lmmx/upigz/actions/workflows/CI.yml) on the tag, which builds a wheel for each
platform and a source distribution, and publishes them with PyPI's Trusted Publishing (`CI.yml`, environment `pypi`).
The version is Cargo.toml's, and a tag that names another is refused. Then check that PyPI has five wheels and the
source distribution.

Nothing else publishes or tags. To switch crate releasing off, remove the publisher in the crate's settings.

## 5. Release scaling: the published crate on the workstation

Once crates.io has the version, its crate is timed at 1 to 20 threads on wd-256, against one thread of libdeflate in the same
rounds, and a valid receipt gives it its curves in History. [`bench/README.md`](../bench/README.md) ("Extending the release
charts") has the steps: the pin, a registration under the v2 method, a review, the queue, then the receipt. It decides nothing about
the release. The paired comparison with the last version is the one that qualified it.

## 6. After

**Recalibrate the performance model,** once §5's receipt is in `series.json`. It is part of every release, and most releases
need no new measurement:

```sh
just model-due
```

1. **The i9 anchors** reprice themselves from the release run, on the next documentation build. Nothing is run for them.
2. **Prices whose code didn't change** since they were last supported are kept. The command lists them as reused.
3. **Prices whose code did change** are marked invalidated on the site at once. If the paired qualification already shows that
   the work costs the same, set the price's `valid_at` to the release's source, and say so in `revalidated_by`.
   Otherwise leave it invalidated. It needs fitting again only before a forecast that uses it, never for the page's sake.
4. **A price that the release contradicted,** or whose work is gone, gets `status = "stale"` and a note.
5. **Forecasts of this release** get their `[[study]]` moved to `measured`, and its paired run a `[[paired]]` entry.
   Forecast files are never edited: the build refuses one that differs from its frozen commit.
6. **Add the release's `[[followup]]`** with one sentence on what was kept and what wasn't. Until then the
   [Performance model](https://lmmx.github.io/upigz/benchmarks/performance-model/) page says that it is due.

All of it is in [`research/resource_model/readout.toml`](../research/resource_model/readout.toml), whose header has the format.

**Report the release:** to the maintainer, in one short message; in the channel log, as a LOG on #2;
and to the Observer, as a CHECKPOINT. Add its line to `docs/team/DELIVERED.md`.
