# APP-124: the box campaign, run on 2026-12-02

The review of PR #176 (MAJOR) found that APP-124's boxes 3 (Ask on a folder) and 4 (Make a card) were ticked on the box campaign alone, that the campaign is not in CI, and that its last recorded pass (2026-11-14, at `f9e64421`) is older than the code it tests. This is the run it asked for. Result: **ok, 20 of 20 checks, 153 s.**

## Why the old passes were not enough

Four commits on `main` changed the code this campaign tests after its last recorded pass:

| Commit | Date | What it changed under `app/src/boxes` and in the campaign |
| --- | --- | --- |
| `2a48d53b` | 2026-11-14 | Parser concurrency: `inspect.rs`, `routes.rs` |
| `3db613ce` | 2026-11-14 | The per-member AI allowance: `ask.rs`, `brief.rs`, `routes.rs`, `tests.rs` |
| `2fcca114` | 2026-11-15 | Typed model-call callers: `ask.rs`, `brief.rs`, `intent.rs`, `routes.rs`, `tests.rs` |
| `18961326` | 2026-11-15 | Organization roles: `ask.rs`, `routes.rs`, and one line of `app/src/storage/box_campaign.rs` |

`git log f9e64421..HEAD -- app/src/boxes app/src/storage/box_campaign.rs` lists exactly these four. The earlier note ([APP-123 and APP-124 record](../APP-123/acceptance-evidence-2026-12-02.md), Limits) said the ticks rested on "the checks being unchanged in the code read today". It did not say that the routes had changed, and the campaign file itself had changed by one line.

## The tree

- Branch `board/truth-2-2026-12-02` at `89d94421`, started and finished on that commit, with no change under `app/`, `parser/`, `contracts/` or `fixtures/` in the working tree.
- Its application code is `origin/main` at `94369e2f` plus three files of this pull request: comments in `app/runtime/tenant_seed.py` and `app/runtime/admission_operator.py`, and the matching `seed_program_sha256` pin in `app/src/storage/managed_qualification.rs` (`git diff --stat origin/main 89d94421 -- app parser contracts fixtures Cargo.lock Cargo.toml scripts`: 3 files, 6 insertions, 1 deletion). No file under `app/src/boxes` differs from `main`.

## What ran

macOS 26.1 on arm64, rustc 1.93.1, Docker 29.8.2, Python 3.11.14 with DuckDB 2.0.0. Times are UTC on 2026-12-03 (the evening of 2026-12-02 local).

| Step | Command | Result |
| --- | --- | --- |
| Runtime venv | `uv venv` and `uv pip sync --require-hashes --only-binary :all: app/runtime/requirements.lock contracts/requirements.lock` into `app/runtime/.venv` (the runtime step of `just setup`, alone, to save disk) | exit 0 |
| Sealed parser | `just parser` | exit 0, 04:08:43Z. `release/parser-host` `51f28b2e01141e927d5b7660573d539fbe48c320d26f6846c2499d60dbfb969a`; `wasm32-unknown-unknown/release/parser_guest.wasm` `1c01fa791b0bd97bc220136377d0acb891fdf150ef7e64c3280936c7f0f39ca9` |
| Admin bundle | `npm ci` in `app/admin`, then `npm --prefix app/admin run build` (RustEmbed needs `app/admin/dist/`) | exit 0, 04:11:03Z |
| Seed pin | `cargo test --locked -p forma-app-platform --lib storage::managed_qualification::tests::seed_catalog_and_migration_pins_match_repository_files -- --exact` | `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 575 filtered out` |
| **Box campaign** | `just campaign box`, which ran `cargo test --locked -p forma-app-platform --lib storage::box_campaign::native_box_campaign -- --ignored --exact --nocapture` | exit 0, 04:12:53Z to 04:15:27Z |

`CARGO_INCREMENTAL=0` was set for both cargo commands to save disk; it does not change what is compiled or tested.

A first attempt at 04:09Z did not compile (exit 101): `app/admin/dist/` did not exist yet, and the campaigns embed it. Nothing ran in that attempt. The table above is the second attempt, the only one in which the campaign ran; it ran once.

The campaign's last lines:

```text
test storage::box_campaign::native_box_campaign ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 575 filtered out; finished in 153.20s
```

Its report, all 20 checks `"passed": true`, is saved as [`box-campaign-2026-12-02.json`](box-campaign-2026-12-02.json).

## The two checks APP-124's boxes rest on

Each is quoted from the report, in full.

**Box 3.** `"passed": true`:

> Ask on a folder (APP-124): POST /v1/boxes/{box}/ask reads the folder's tables in a READ ONLY snapshot under the folder's own authorization and answers exactly {text, references}, each reference the file (id, name, SHA-256 of its bytes) and the row the answer used; the model sees the rows by reference (the PDF is not a table) and a reply citing a row it was not shown, or carrying a chart, is refused (422 could_not_answer); an open body is 422; the teammate the folder was not shared with, a foreign member, no session, a malformed and an unknown id get the uniform 404 with no model call; no audit row is written

**Box 4.** `"passed": true`:

> Make a card (APP-124): POST /v1/boxes/{box}/apps {"one_card": true} makes, with no model call, a minimal app named after the folder with exactly one card (the most useful view of its confirmed table), admitted, published on Maya's authoring app, "Built from folder: Q3 board pack" with its one source file in the lineage, and saved under a free /name (q3-board-pack-card, since the folder holds /q3-board-pack; the next one q3-board-pack-2) that /v1/commands lists; a non-boolean, a false or an open body is 422; the teammate and the outsider get the uniform 404

The check from APP-124's own review also passed:

> APP-124 review: Make a card on an untitled folder walks past a newest table the sealed parser cannot read (a header, no rows) to the older readable one, Ventas ano.csv, and is named after it; its /name is judged whole before anything is published: /ventas-ano is the folder Ventas año as the canvas addresses it (NFKD, marks dropped), /ventas-ano-card and /ventas-ano-2 are held by organization labels of an app Maya never opened, so the card is /ventas-ano-3 with exactly one new publication (no orphan); an Idempotency-Key makes Make a card (here) and folder formation (the demo's rehearsed build, below) answer their first result (201, Idempotent-Replayed, nothing new published), the same key with another body is 422 idempotency_key_reused and a malformed key 400; Ask on a folder whose only table cannot be read answers its text (200, no references, no model call), not 503; APP-135: Ask on the untitled folder shows the model only its readable table and the answer closes with "(This answer reads 1 of the 2 tables in this folder: 1 could not be read.)"

## The clauses the review called most exposed

- **"uniform 404 with no model call".** The box 3 check asserts it for the teammate the folder was not shared with, a foreign member, no session, a malformed id and an unknown id. The box 4 check asserts the uniform 404 for the teammate and the outsider.
- **"nothing is written".** The box 3 check asserts "no audit row is written".

Both hold on a tree that contains the per-member allowance, the typed callers and the organization roles.

## Limits

- This is one local run on a loaded, shared macOS host, not a CI run. The box campaign is still not in CI (`scripts/dev/campaigns.tsv`, CI column `-`): it needs the sealed parser. The next change to `app/src/boxes` will again be unproved until someone runs it. A follow-up line is in APP-124's Log.
- The parser bytes are a local development build (`scripts/dev/parser.sh`), not the image's sealed parser.
- The model is the campaign's loopback stub. No live model call was made.
- No browser ran anything here. The canvas half of boxes 3 and 4 is the admin suite (353 of 353 on 2026-12-02, in the APP-123 record).
- Docker fixtures were the campaign's own disposable containers; none was left running by this run. The build output (`target/`, `.cache/parser-target/`, `app/runtime/.venv`, `app/admin/node_modules`, `app/admin/dist`) was removed afterwards.
