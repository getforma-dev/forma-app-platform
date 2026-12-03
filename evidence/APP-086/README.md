# APP-086 evidence

Local runs of 2026-12-03 UTC on branch `fix/app-086-residuals` (base `94369e2f`), an Apple-silicon laptop with Docker Desktop (10 CPUs, 8 GiB). Nothing here ran on AWS: no RDS, no Fargate, no stack update. The managed half of the ticket is still owed.

The native, query and cold-start receipts are from the rerun after the review of PR #184 (same day, on the review-fix source). The race and local-harness receipts are from the first commit (`84d3303b`) and were not rerun: the review fixes change no code on the race campaign's path, and the harness image was not rebuilt, so its image does not carry the new transcript note line or the pause.

| Receipt | Command | Result |
| --- | --- | --- |
| [native-campaign.json](native-campaign.json) | `just campaign postgres` | 1 passed, 37 checks, 59.6 s. `schema_version` 2 with the `run` member: nonce `60fbbc7e-0faa-4a28-87da-c454e6399e6c`, start `2026-12-03T06:08:30Z`, end `2026-12-03T06:09:30Z`, the source bundle hash and three file hashes. The report is stamped, not signed: the nonce, times and hashes identify the run, and nothing stops an edit of the JSON. The guessed and foreign id cases ran inside the check "revocation, epoch, missing grants and registry/DB binding mismatches deny"; the transcript now shows them as `APP008 note: guessed and foreign ids denied (22 reads)`. This campaign's first readiness is the named check itself, on cold stores, with no allowance in front. |
| [query-campaign.json](query-campaign.json) | `just campaign query` | 1 passed, 26 checks, 78.9 s. With an operator transaction holding the member's row `FOR UPDATE`, eleven requests each answered 409 `busy` with `Retry-After: 2` after about 1,020 ms, with no `Set-Cookie` and no dispatch: `GET /workspace`, `POST /auth/signout-all`, `GET /v1/members` (`sharing::session`), `POST /v1/act`, `POST /v1/compose`, `POST /v1/ask`, `GET /v1/widgets/weather`, `GET /slack/link`, the JSON query route, the work page and the run form (`lock_wait.requests`). Released, the same cookie was live again (so sign-out-all had ended nothing), and the Slack link page and the member list answered 200. |
| [race-campaign.json](race-campaign.json) | `just campaign race` | 1 passed, 26 checks, 31.6 s. With a revocation holding the member's row, the command `POST` and the outcome lookup by key each answered 409 `busy` with `Retry-After: 2`; nothing written, no claim taken (`session_wait_observation`: 409 `busy`). |
| [readiness-cold-start.json](readiness-cold-start.json) | `just campaign readiness-cold-start` | 1 passed, 63.3 s. See the table below. |
| [local-harness.json](local-harness.json) | `docker build --platform linux/arm64 -f app/qualification/Dockerfile -t genui-qualification:app086-local .` then `app/runtime/.venv/bin/python app/qualification/local_harness.py --image genui-qualification:app086-local --output evidence/APP-086/local-harness.json` | 20 of 20 expectations met, cleanup complete. Image `sha256:832b8181…1565`, executable `a04408b1…5e4a`. The two task-volume runs (`task-volume`, `supervised_task_volume`) passed with six checks on the image's own anonymous `/run/genui` volume, read-only root, no `/tmp`; each container's only mount was that volume, and it was removed afterwards. Both positives ran the guessed and foreign id cases in the Linux entry. |

## The readiness flake: reproduced with a throttled database, then bounded

The probe opens fresh stores against the campaign's database container and lowers the container's CPU share with `docker update --cpus`. A lower share stands in for a Docker host busy with the campaign before it. This is a synthetic reproduction: the back-to-back sequence that showed the two recorded flakes was not rerun until it failed, so the cause is inferred, not observed. `ACQUIRE`, the aggregate readiness deadline, is 5,000 ms. The allowance is three passes with a 2,000 ms pause after each pass that met the deadline.

| Database CPUs | First readiness (cold) | Second readiness (same stores) | Pools at the deadline | Setup allowance |
| --- | --- | --- | --- | --- |
| 1 | ok, 622 ms | ok, 183 ms | all four done (567 to 584 ms) | ready on attempt 1, 561 ms |
| 0.5 | ok, 1,122 ms | ok, 380 ms | all four done (1,048 to 1,081 ms) | ready on attempt 1, 1,147 ms |
| 0.25 | ok, 2,587 ms | ok, 1,112 ms | all four done (2,564 to 2,665 ms) | ready on attempt 1, 2,267 ms |
| 0.12, steady | `Deadline`, 5,002 ms | `Unavailable`, 2,916 ms | all four still in `catalog_verify` | `Deadline` after three passes, 19,009 ms |
| 0.05 for 6 s, then 1 | not measured | not measured | not measured | ready on attempt 2, 7,603 ms |

What it shows: readiness time is inversely proportional to the CPU the database gets, cold and warm alike, so the time is spent in the database, in the four concurrent catalog comparisons. It is not container start-up (the container had been serving for many seconds) and not TLS (every pool had finished `acquire`). With a starved database the aggregate 5 s deadline arrives while pools are still in `catalog_verify`, and `Stores::readiness()` answers `Deadline`, as the two recorded flakes did.

What it does not show: that a later pass is cheap. A warm readiness runs the catalog comparison again on every pool, so at a steady 0.12 CPU a second pass does not succeed either, and the allowance failed after all three passes. Four runs at 0.12 CPU disagree in the detail, which is what a share at the edge of the deadline does. The first receipt (commit `84d3303b`, no pause) had the plain second pass at `Deadline` (5,007 ms) and the allowance ready on attempt 2 after 9,907 ms. The three reruns with the pause each had the allowance at `Deadline` after about 19,010 ms; their plain second pass answered `Unavailable` (2,409 ms), `Deadline` (5,003 ms) and `Unavailable` (2,916 ms, this receipt). The plain second pass follows the first with no pause; why it sometimes answers `Unavailable` was not investigated. The allowance asks again only on `Deadline`, so a pass that answers `Unavailable` stops the campaign at once.

The bound, stated as what was measured: a campaign's setup asks through `storage::qualification::cold_start`, which asks again only on `Deadline`, at most three times in all, waits 2 s before each extra pass and prints it. A database that is starved for a moment and then recovers is ready on a later pass (the last row: starved for 6 s, ready on attempt 2, in both runs of that case). A database that stays starved for longer than the passes and pauses, about 19 s, still fails, and that is then a real environment failure. So the flake is bounded, not fixed, and "CI cannot fail on it" holds only for a busy moment shorter than that.

The signal is kept: the `postgres` campaign's first readiness is its named check on cold stores with no allowance in front (as before this ticket), and the managed entry calls the same check cold. A real cold-start regression fails that check in CI. The other campaigns' readiness checks, the deadline assertions of the `postgres` campaign and the product's 5 s deadline are unchanged.

## Not run here

- The qualification task on RDS and the stack update: operator work in the next reserved window.
- `Fn.conditionIf` in `infra/src/stack.ts` (APP-075 review m10): not in this change. `infra/src/` is part of the deployment contract that beta promotion pins (`ops/promotion/candidate.py`), so that edit has to travel with the separately reviewed stack update, not with an application merge.
- The other campaigns of `just ci`: left to CI on the pull request.
