# APP-087: parser packaging residuals (2026-12-02)

The dated residuals section that [APP-087](../../../Tickets/3-in-review/APP-087.md) asks for. It closes or dispositions what the [independent review](independent-review.md) of 2026-10-29 left open: M4, m1, m5, m6, m7, n1–n6 and the open items. Work was done on branch `fix/app-087-parser-residuals` from `main` at `94369e2f`. No image was pushed, nothing was deployed and no AWS call was made. GitHub was read through `gh api` only.

## 1. The fuel bound (M4): decided, ADR-009 B25

**Decision.** Fuel stays 5 × 10⁹ and the guest is unchanged, so no bytes are requalified. The promised bounds drop to **CSV ≤ min(100,000, ⌊50,000 / columns⌋) records** (10,000 for five columns) and **XLSX ≤ 40,000 cells**. Each is the largest round cell count at which a file whose cells average 128 characters still parses. A larger or more text-heavy file ends `failed` with `fuel_exhausted`, never a partial result. This is ADR-009 amendment B25, which lowers B24's promise. It is recorded in the [ADR-009 amendment ledger](../../../docs/architecture/ADR-009-AMENDMENTS.md) (section "2026-12-02: B25"), not in [ADR-009](../../../docs/architecture/ADR-009-PHASE-2-DATA-PLANE.md) itself, because `contracts/lock.py` pins ADR-009's bytes and APP-087 opens no contract edition; the next edition copies it into ADR-009.

**Why B24's figures could not stand.** B24 promised the largest sizes the review saw parse once: 80,000 CSV cells and 50,000 XLSX cells. The cost of a cell grows with its length, so those figures hold only for very short cells. 16,000 five-column records parse at 99% of the fuel with 8-character cells and end `fuel_exhausted` at 16 characters. 50,000 XLSX cells parse at 97% with 48-character cells and end `fuel_exhausted` at 64. A member with an ordinary export would have found the limit by failing.

**Why not the other two options.** Raising fuel breaks the plan's rule that limits only ever reduce, and the design's wording is "120 s of fuel". Cutting the guest's per-cell cost changes `parser/`, a sealed workspace, and requalifies the bytes; it stays the way to raise the bound later.

**Measurement.** `python3 residuals-2026-12-02-fuel-measure.py <parser target dir> <scratch dir>` ([script](residuals-2026-12-02-fuel-measure.py)), against `just parser` at `94369e2f` (guest `sha256:c1bbb9e5…862ad0`, host `sha256:fa858229…8bd650`, a local development build), demo profile, operator form. Fuel is a count of guest instructions, so the machine that runs the guest does not change it, but the machine that builds it can: the guest's bytes change with the build platform (the `linux/amd64` release guest is `3e1ea7b8…`, the `linux/arm64` guest beta runs is `d8328ee7…`, and their code sections differ). Every figure below was measured again on 2026-12-03 against the bytes of the `linux/arm64` image (guest `d8328ee7…`, host `f5c9cd36…`) and came out the same (§8).

| Input | Cells | Size | Outcome | Fuel of 5e9 |
| --- | --- | --- | --- | --- |
| CSV 10,000 x 5 Northstar-shaped | 50,000 | 0.7 MB | parsed | 3.16e9, 63176 per cell, 63% |
| CSV 16,000 x 5 Northstar-shaped | 80,000 | 1.1 MB | fuel_exhausted | all |
| CSV 15,000 x 5 Northstar-shaped | 75,000 | 1.0 MB | parsed | 4.74e9, 63208 per cell, 94% |
| CSV 32,000 x 5 Northstar-shaped | 160,000 | 2.1 MB | fuel_exhausted | all |
| CSV 10000 x 5, 1-character cells | 50,000 | 0.1 MB | parsed | 3.03e9, 60510 per cell, 60% |
| CSV 10000 x 5, 8-character cells | 50,000 | 0.5 MB | parsed | 3.11e9, 62131 per cell, 62% |
| CSV 10000 x 5, 16-character cells | 50,000 | 0.9 MB | parsed | 3.20e9, 64014 per cell, 64% |
| CSV 10000 x 5, 32-character cells | 50,000 | 1.7 MB | parsed | 3.40e9, 67994 per cell, 67% |
| CSV 10000 x 5, 64-character cells | 50,000 | 3.3 MB | parsed | 3.77e9, 75342 per cell, 75% |
| CSV 10000 x 5, 128-character cells | 50,000 | 6.5 MB | parsed | 4.51e9, 90107 per cell, 90% |
| CSV 10000 x 5, 256-character cells | 50,000 | 12.9 MB | input_limit | - |
| CSV 16000 x 5, 1-character cells | 80,000 | 0.2 MB | parsed | 4.84e9, 60547 per cell, 96% |
| CSV 16000 x 5, 8-character cells | 80,000 | 0.7 MB | parsed | 4.97e9, 62167 per cell, 99% |
| CSV 16000 x 5, 16-character cells | 80,000 | 1.4 MB | fuel_exhausted | all |
| CSV 16000 x 5, 32-character cells | 80,000 | 2.6 MB | fuel_exhausted | all |
| CSV 16000 x 5, 64-character cells | 80,000 | 5.2 MB | fuel_exhausted | all |
| CSV 16000 x 5, 128-character cells | 80,000 | 10.3 MB | fuel_exhausted | all |
| CSV 16000 x 5, 256-character cells | 80,000 | 20.6 MB | input_limit | - |
| CSV 1562 x 32, 1-character cells | 49,984 | 0.1 MB | parsed | 3.03e9, 60605 per cell, 60% |
| CSV 1562 x 32, 8-character cells | 49,984 | 0.4 MB | parsed | 3.11e9, 62226 per cell, 62% |
| CSV 1562 x 32, 16-character cells | 49,984 | 0.8 MB | parsed | 3.20e9, 64110 per cell, 64% |
| CSV 1562 x 32, 32-character cells | 49,984 | 1.6 MB | parsed | 3.40e9, 68094 per cell, 68% |
| CSV 1562 x 32, 64-character cells | 49,984 | 3.2 MB | parsed | 3.77e9, 75429 per cell, 75% |
| CSV 1562 x 32, 128-character cells | 49,984 | 6.4 MB | parsed | 4.51e9, 90173 per cell, 90% |
| CSV 1562 x 32, 256-character cells | 49,984 | 12.8 MB | input_limit | - |
| XLSX 10000 x 5, 8-character cells | 50,000 | 0.2 MB | parsed | 4.35e9, 87014 per cell, 87% |
| XLSX 10000 x 5, 32-character cells | 50,000 | 0.2 MB | parsed | 4.66e9, 93263 per cell, 93% |
| XLSX 10000 x 5, 48-character cells | 50,000 | 0.2 MB | parsed | 4.87e9, 97438 per cell, 97% |
| XLSX 10000 x 5, 64-character cells | 50,000 | 0.2 MB | fuel_exhausted | all |
| XLSX 8000 x 5, 64-character cells | 40,000 | 0.2 MB | parsed | 4.08e9, 101920 per cell, 81% |
| XLSX 8000 x 5, 128-character cells | 40,000 | 0.2 MB | parsed | 4.74e9, 118402 per cell, 94% |
| XLSX 1562 x 32, 8-character cells | 49,984 | 0.2 MB | parsed | 4.26e9, 85228 per cell, 85% |
| XLSX 10000 x 32, 8-character cells | 320,000 | 1.2 MB | fuel_exhausted | all |
| XLSX 8000 x 5, shared strings, 32-character text | 40,000 | 0.3 MB | parsed | 3.93e9, 98248 per cell, 78% |
| XLSX 8000 x 5, shared strings, 128-character text | 40,000 | 0.3 MB | parsed | 4.93e9, 123361 per cell, 98% |
| XLSX 8000 x 5, shared strings, number and date columns, 32-character text | 40,000 | 0.3 MB | parsed | 3.89e9, 97295 per cell, 77% |
| XLSX 8000 x 5, shared strings, number and date columns, 128-character text | 40,000 | 0.3 MB | parsed | 4.50e9, 112447 per cell, 89% |
| XLSX 10000 x 5, shared strings, number and date columns, 128-character text | 50,000 | 0.4 MB | fuel_exhausted | all |

Reading: about 60,500 fuel for a one-character CSV cell plus about 230 for each further character; about 85,000 plus about 260 for XLSX. Columns do not matter, cells do (10,000 × 5 and 1,562 × 32 agree to 0.2%). At the promised bounds, cells averaging 128 characters use 90% (CSV) and 94% (XLSX) of the fuel. Beyond about 170 characters per cell a 50,000-cell CSV ends `fuel_exhausted`, and beyond about 209 it meets the 10 MiB input cap first. The review's 16,000 Northstar-shaped records parsed at 4.88e9; this script's records carry longer cells (about 13 characters on average) and end `fuel_exhausted`. The outcome at B24's bound depends on cell length, which is why B24's figure could not be a promise.

**The export shape (review fix, 2026-12-02).** The first eight XLSX rows are one synthetic shape: inline-string text cells, no shared strings, no typed cells and no styles. A spreadsheet program writes a shared-string table, a style sheet and typed number and date cells, so the last five rows measure that shape (`xlsx_export` in the script), with every string distinct, the costliest case for the table. A shared-string text cell costs about 90,000 fuel plus about 260 per character, about 5% more than an inline one; a number or date cell costs about 96,000, as much as a text cell of about 24 characters. At the promised 40,000 cells, 128-character text uses 98% of the fuel when every cell is text and 89% when two columns in five are a number and a date; 32-character text uses 78%. 50,000 such cells end `fuel_exhausted`. The XLSX promise therefore stands at 40,000 cells and is not lowered, but its margin at 128 characters is 2% in the all-text export shape, not the 6% of the inline shape. That is the shape the XLSX bound test must use (carried to APP-017).

**The test.** `imports::sandbox::tests::csv_record_bound_is_fuel_derived` (`app/src/imports/sandbox.rs`) runs the actual parser through `parse_with`, the call an import job makes: 10,000 five-column Northstar-shaped records parse with at least a quarter of the fuel left; 10,000 five-column records of 128-character cells, the case that defines the bound, parse with at most 95% of the fuel used (review fix, 2026-12-02); and 32,000 Northstar-shaped records end as the `fuel_exhausted` refusal. It is the test the plan's Task A5 names, written at the sandbox boundary so it does not wait for import jobs.

    GENUI_TEST_PARSER_MANIFEST=<manifest naming the local build> just campaign parser-bound
    CSV_RECORD_BOUND wasm_sha256=c1bbb9e5447b3f10c804bc6b76b7c82ccf6232b61f65b68d32830798cb862ad0 cells=50000 fuel_consumed=3158821693 fuel_consumed_128_character_cells=4505356216 fuel_budget=5000000000
    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 576 filtered out

`just campaign parser-sandbox` against the same build: 1 passed.

Limits: the test is an ignored probe (it needs a built parser), so no workflow runs it. The XLSX bound is measured here, in the inline and the export shape, and has no test.

## 2. A release image never takes its parser from a cache (m1)

**Decision.** The Dockerfiles are not changed. `app/Dockerfile` and `app/operator/Dockerfile` feed the deployment contract digest, so a change to them stops automated promotion until a reviewed contract-only release. That price is not worth paying for a hazard that cannot reach a release image: since the APP-167 cutover release images are built only by the promotion's `qualify` job, on a hosted runner with a new `docker-container` builder and no cache import.

**The check.** That is now checked instead of assumed. `ops/promotion/build.py` refuses the build unless the service image's build log shows cargo compiling `parser-guest` and `parser-host` at the image's fixed paths (`parser_record.compiled_cold`). A parser stage served from a cached layer or from a stale target directory prints neither line. The operator image's parser must equal the service image's (`ops/beta/image_record.py`), so one proof covers both. Tests hold the patterns against the lines of run 47022560148 (`#35 27.23    Compiling parser-guest v0.1.0 (/source/parser/guest)`, `#35 224.3    Compiling parser-host v0.1.0 (/source/parser/host)`), a cached stage and a stale target directory, and pin the qualify job to a hosted runner, a `docker-container` builder and no cache flags.

**The build is reproducible.** Three cold `push` runs of `parser-release.yml` on `main` (43808743215 on 2026-11-16, 47022522136 and 47022560148 on 2026-12-03 UTC, three commits) produced the same guest `3e1ea7b8…`, host `144a5679…` and whole manifest. A record composed at one commit therefore admits the image of a later commit while `parser/` is unchanged.

Limits: a local image (`just images`) can still carry the m1 hazard; local images are never released. The log check has not run in the `qualify` job yet: the first promotion after this merges is its first real run. The line form of that job's builder is checked as far as it can be without a promotion (review fix, 2026-12-02): a probe build through a `docker-container` Buildx builder with `build.py`'s own flags (two exporters, output to a file; Buildx v0.37.2, BuildKit v0.35.1, local) prints `#6 0.043    Compiling parser-guest v0.1.0 (/source/parser/guest)`, the same form as the plain `docker build` lines, and `ColdBuildTests` holds the pattern against that log. The job pins Buildx v0.38.1, which was not run. If Buildx there prints cargo's lines in another form, `qualify` fails before any AWS call; [BETA-PROMOTION.md](../../../docs/pitch/BETA-PROMOTION.md#parser-record-check) says where to take the log and what to change.

## 3. The record check in the activation preflight (m5)

**What is wired.** `Runner.prepare` is the activation preflight of a promotion. Right after the bundle is validated, and before the lease, the reservation and the change set, it gives the bundle's `parser-manifest-service.json` (the manifest of the exact service image) to `ops/promotion/parser_record.py`, which runs `scripts/check-parser-record.py --manifest` with the job's authenticated `gh`. The module cannot pass `--github-api-fixture`, and an answer that does not say `origin_verification: github-api` never admits. The verdict is stored in the prepared packet as `parser_record`.

**It reports; it does not refuse yet.** `ENFORCED = False`. This is a decision, for three reasons:

1. Uploads already reach the parser on beta (`app/src/boxes/inspect.rs`, since APP-108), and no beta image has ever had a record. Refusing now would stop every promotion.
2. No record could admit a beta image before this change: beta runs `linux/arm64` and `parser-release.yml` qualified `linux/amd64`. The workflow now builds `linux/arm64` on `ubuntu-24.04-arm`, the platform and runner type of the promotion's build.
3. Arming carries a duty that needs an owner. A record can be verified only while its run's artifact exists (90 days). A fresh record must be committed before then, and after any change to `parser/`, its toolchain or its base image, or promotion stops.

**Arming it** (three small steps, in order): commit the record that a `main` push run uploads as `app-017-parser-record` to `evidence/APP-017/parser-records/`; see a promotion whose packet shows `admitted: true`; set `ENFORCED = True` in a reviewed change. The promotion suites' runners take a stub check since 2026-12-03 (`admitted_parser` in `ops/promotion/test_runner.py`, §8), so arming changes only the switch.

**Shown with enforcement on.** Tests: a manifest with no record is refused `parser record refused: no_record` by the shipped script; `prepare` then stops before the lease and before any change; with the switch on, the default check refuses.

**Shown through the live GitHub API** (read-only, 2026-12-03 UTC), with the manifest extracted from the image that cold run 47022560148 built (`app-017-parser-evidence`) and that run's record (`app-017-parser-record`) in a scratch records directory:

    python3 scripts/check-parser-record.py --manifest <parser-manifest.json of that image> --records <dir with the run's record>
    {"admitted": true, "wasm_sha256": "3e1ea7b8620254e91944780b080baba3e54ec0a84a6219bef67a09c3ceb8a900", "host_sha256": "144a5679b52d574d2ad33c8b4bed247dfd3b7840ea24eb0f5dfb3b00f794325b", "origin_verification": "github-api", "run_url": "https://github.com/getforma-dev/forma-app-platform/actions/runs/47022560148/attempts/1", "reasons": []}   exit 0
    python3 scripts/check-parser-record.py --manifest <the same> --records <empty dir>
    {"admitted": false, ..., "origin_verification": "github-api", "reasons": ["no_record"]}   exit 1
    parser_record.gate(manifest, records=<dir with the record>, enforced=True)  ->  admitted True, enforced True
    parser_record.gate(manifest, records=<empty dir>, enforced=True)            ->  Refused: parser record refused: no_record

That record is `linux/amd64`, so it is not committed: it could never admit a beta image. Records are named by the guest's SHA-256, and the `linux/arm64` guest differs (`d8328ee7…`, §8), so the first `linux/arm64` record has its own file name and the two never collide.

Limits: no `linux/arm64` record exists yet, and the `ubuntu-24.04-arm` job has not run before this branch's own push. The acceptance clause "the activation preflight refuses an image whose manifest has no record" is met in code and tests and is switched off on beta until the three steps above are done.

## 4. Run 40963687082, later runs and the foundation timeout

**`provenance_document_drift` explained.** At `e195ebf` the APP-011 fixture manifest (`fixtures/phase-one/v1/manifest.json`) named three provenance documents at paths that later work rewrites: `contracts/implementation-lock.json`, `contracts/fixtures/northstar.json` and `contracts/fixtures/spend-review.json`. Commit `90c7d3b8` (edition `impl-2026-10-29.2`) changed those files, so their digests no longer matched and `fixtures/verify.py:71` refused. The parser was not involved. Checked by hashing each named document at `e195ebf`: two match, those three differ.

**Fixed** by `faf4b6cb` (2026-10-29), which binds the provenance to the retained edition-one fixtures under `contracts/fixtures/impl-2026-10-28.1/`. At `94369e2f` all four named documents match.

**A later push run composes a record.** Run 47022560148 (`push`, `main`, `9e5ccd77`): success, artifact `app-017-parser-record` (id 15682771512, digest `sha256:9f0b4fec…7116`), record `passed: true`, sections `tests/job.rs` 9 and `tests/qualification.rs` 23.

**The foundation timeout is confirmed on real runs.** `f3e1655a` raised it from 20 to 30 minutes. The job that builds the parser stage took 17 min 54 s in run 47028953689 (`main`, `94369e2f`) and 17 min 34 s in run 47022560300.

## 5. m7 and the nits

| Item | Disposition |
| --- | --- |
| m7, the 1.5 GiB line at the output cap | **Recorded as a limit, partly measured.** The 128 MiB output cap cannot be reached inside the fuel budget: the heaviest files that still parse produce 32.1 MB (CSV 10,000 × 5, 128-character cells) and 30.9 MB (CSV 15,000 × 5) of JSON, with the parser child at 446 MiB peak RSS or less. By the review's factor of about 12 for the `serde_json::Value` decode, the service holds roughly 0.4 GiB for such a file, well inside the line. That factor was not re-measured in the serving process; APP-017 measures it when the import job exists and takes the typed decode if it is tight. |
| n1, `set_var` in a parallel test binary | **Limit.** Test-only, and the leak probe has been stable; changing it touches `imports/sandbox.rs`, a Tier A file, for no behaviour. Left for the next change there. |
| n2, exit 1 drops the child's closed reason | **Limit.** The member sees `parser_failure`; `wasm_digest_mismatch` is also caught by the startup manifest check and by the parent's digest comparison. Mapping the closed set into the refusal is a Tier A change; it belongs with APP-017's failure codes. |
| n3, stdout `Vec` capacity | **Recorded.** For a 129 MiB stdout the capacity reached 224 MiB. Under the fuel budget stdout stays near 32 MB, so the capacity stays near 64 MiB. |
| n4, `GENUI_PARSER_MANIFEST_FILE` absence fatal in `serve` | **Limit.** The image sets the variable and `app/runtime/qualify_image.py` asserts it; a set variable with wrong bytes already refuses startup. Without it the folder routes have no parser and refuse to parse. Making absence fatal changes how the binary starts in local runs and tests; APP-017 does it with the import job. |
| n5, evidence path | **Fixed.** The plan now names `evidence/APP-017/parser-packaging/`. |
| n6, the shipped operator CLI form | **Recorded as intended.** It is reachable only by exec inside the container, and the operator image uses it on purpose (`app/operator/operator.py`, `ParserBinding.run`). |
| m6, the foundation timeout | Confirmed (section 4). |

## 6. Open items

- **SR8 "signed release"** stays open. The record is verified through the API and is not a signature. Attestation needs a public repository or GitHub Enterprise Cloud; signing at the release step is the release owner's decision.
- **Plan Task A4's interface line** now names `--manifest` (fixed in the plan).
- **An independent review** of this change has not happened. Tier A applies to the test added in `app/src/imports/sandbox.rs`.

## 7. Review fixes (2026-12-02)

The independent review of PR #186 returned one merge gate, three minor findings and three nits. What was done:

| Finding | Disposition |
| --- | --- |
| MAJOR, a merge gate and not a code defect: the image-bytes job has never run on `ubuntu-24.04-arm` | **Gate kept, not closed here.** The job on the pull request's head must be green before the merge; the coordinator reads it once. Two of its risks were retired without a runner: `pip download --require-hashes --only-binary=:all:` for Python 3.11 on `manylinux_2_17`–`2_39` `aarch64` finds a hash-matching wheel for every pin in `contracts/requirements.lock`, `spikes/APP-005/requirements.lock` and `app/runtime/requirements.lock` (16 wheels, exit 0); and `app/runtime/qualify_image.py` already runs on that runner type in every promotion (`ops/promotion/build.py`). The hostile suite and `fixtures/qualify.py` on ARM64 Linux are still proven only by that job. |
| MINOR, the cold-build refusal has never read a `qualify` job log | **Narrowed.** The pattern is now tested against a log from a `docker-container` Buildx builder with `build.py`'s flags (section 2), and the promotion guide says what to do if the refusal appears on a cold build. Buildx v0.38.1 itself is first seen on a promotion. |
| MINOR, the 128-character case that defines the CSV bound was asserted nowhere | **Fixed.** The probe now parses 10,000 × 5 records of 128-character cells and asserts `parsed`, 10,001 rows and at most 95% of the fuel (measured 4,505,356,216, 90.1%). It is still an ignored probe. |
| MINOR, the XLSX promise rested on one synthetic shape | **Measured, test still carried.** Section 1, "The export shape": 40,000 cells parse at 98% (all text) and 89% (with number and date columns) at 128 characters. APP-017's Log names the shape for its test. |
| NIT, "meets the 10 MiB input cap first" | **Fixed** (section 1, Reading). |
| NIT, `TIMEOUT_SECONDS = 900` can hold `prepare` for 15 minutes | **Recorded** in the promotion guide; no change until `ENFORCED` is armed. |
| NIT, three links to `Tickets/3-in-review/APP-087.md` | **Left for the change that moves APP-087 to done**; the ticket's Log names the three files. |

Checks for these fixes are in the pull request's "Review fixes (2026-12-02)" section.

## 8. Contract qualification and the merge gate (2026-12-03)

**Contract qualification was red because ADR-009 changed.** On `6e3db280` both `contracts` runs (47047785953, 47047790999) failed `contracts/lock.py check` with "Contract lock stale or artifact drifted". Comparing the lock with `expected()` names one artifact: `docs/architecture/ADR-009-PHASE-2-DATA-PLANE.md`, which the lock pins whole and which this pull request had edited to add the B25 row, the D9.2 sentence and a disposition row. Rewriting `contracts/implementation-lock.json` for it would rewrite a published edition's lock in place, which ADR-002 forbids (B24's own lock rewrite of 2026-10-29 predates the ledger rule). The sanctioned route is the one the [ADR-009 amendment ledger](../../../docs/architecture/ADR-009-AMENDMENTS.md) was made for (its 2026-11-12 decision): ADR-009 is back at its locked bytes (SHA-256 `8a52d3cb…5172f`), and B25 is a dated ledger section, "2026-12-02: B25", which controls over ADR-009:33, :45 and :237 and which the next contract edition copies into ADR-009. The decision, the figures and the test are unchanged. `python3 contracts/lock.py check` → "Contract edition impl-2026-12-02.1 lock matches 85 artifacts, 35 artifacts of 6 retained editions and both frozen source identities".

**The merge gate of section 7 is closed for `6e3db280` only** (corrected 2026-12-03, §9: the head has moved since, and the gate applies to the head that merges). "qualify the parser bytes extracted from the built image" ran on `ubuntu-24.04-arm` on the head `6e3db280` and passed every step, in the `pull_request` run 47047790949 (job 144051789547) and the `push` run 47047785911 (job 144051771922; hostile suite, job mode, fixture qualification, runtime controls and the release record gate all `success`). The push run composed `app-017-parser-record`: `schema` `genui-parser-record/2`, `image_platform` `linux/arm64`, `passed: true`, guest `sha256:d8328ee7…0151aa`, host `sha256:f5c9cd36…8030fe`. So the hostile suite and `fixtures/qualify.py` are now proven on ARM64 Linux against the image's own bytes.

## 9. Second review fixes (2026-12-03)

A review of the head `f5ce48a0` returned three minor findings and three nits. What was done:

| Finding | Disposition |
| --- | --- |
| MINOR, §8 calls the merge gate closed, but only for `6e3db280`; the branch has since merged `integration/2026-12-03` (`52b5fb01`) and added `f5ce48a0`, and the image-bytes job is pending there | **Gate reopened for the current head, no code change.** §8's runs prove the job on `ubuntu-24.04-arm` for `6e3db280` only. The merge waits until "qualify the parser bytes extracted from the built image" is green on the head the coordinator merges, read once with one background `gh pr checks 186 --watch`. The ticket's Branch / PR field says so. |
| MINOR, B25 was measured on a local guest (`c1bbb9e5…`), the record called the release guest `3e1ea7b8…` (the `linux/amd64` one) and said it differed "only in remapped paths", and §3 said the first `linux/arm64` record "will have the same file name" | **Measured on the bytes beta runs; both sentences corrected.** The `linux/arm64` guest is `d8328ee7…` with host `f5c9cd36…`: the bytes of push run 47047785911 (`app-017-parser-evidence`) and the identity in beta's build record (`evidence/APP-130/build-3979034.json`, `parser.identity`). Its code, type and function sections differ from the `linux/amd64` guest's (code section 578,611 bytes against 578,609), so the guest does change with the build platform. Run on those exact bytes in a native `linux/arm64` container (`rust:1.93.1-bookworm`), both measurements match the local figures exactly ([log](residuals-2026-12-03-arm64-image-bytes.log)): every row of the §1 table is identical, and the parser-bound probe (the campaign's own `cargo test` command, with the image's manifest remapped to the mount) passes with `wasm_sha256=d8328ee7…`, `fuel_consumed=3158821693`, `fuel_consumed_128_character_cells=4505356216` (90.1%). So the XLSX export shape's 98% at 40,000 cells of 128 characters holds on the beta guest too; its margin is still 2%, and any change to the guest's build must measure it again. §1 and §3 now say so. |
| MINOR, the ticket's Branch / PR field still said CI had not been read | **Fixed** (the field names PR #188, both `6e3db280` runs and the current-head gate). |
| NIT, runners built without `parser_record=` run the real `scripts/check-parser-record.py` inside `prepare` | **Fixed.** `ops/promotion/test_runner.py` has a stub `admitted_parser`, which `LifecycleTests` (and through it `test_maintenance`) and `test_schema_release` pass. The suites no longer start the script or print `PARSER_RECORD_NOT_ENFORCED`, and they pass with `parser_record.ENFORCED` patched to `True` (before the fix: 76 errors and 4 failures). Arming changes only the switch; the promotion guide says so. |
| NIT, the cold-build refusal in `build()` was tested by matching source text | **Fixed.** `ops/promotion/build.py` reads the log and requires it in `require_cold(logs)`. `test_the_release_build_refuses_a_service_log_without_both_compiling_lines` drives it with cached-layer, stale-target and empty logs (refused), both cold log forms (accepted) and a cold operator log beside a cached service log (refused). Disabling the refusal fails 4 subtests. The remaining source check only pins that `build()` calls it before qualifying images. |
| NIT, the bound test is ignored and covers five columns only | **No change here, as the finding says.** APP-017's Log (2026-12-03) names a CI-run variant of the probe against image bytes, ⌊50,000 / columns⌋ at other column counts, and the XLSX test in the export shape. |
