# APP-086 evidence

Local runs of 2026-12-03 UTC on branch `fix/app-086-residuals` (base `94369e2f`), an Apple-silicon laptop with Docker Desktop (10 CPUs, 8 GiB). Nothing here ran on AWS: no RDS, no Fargate, no stack update. The managed half of the ticket is still owed.

| Receipt | Command | Result |
| --- | --- | --- |
| [native-campaign.json](native-campaign.json) | `just campaign postgres` | 1 passed, 37 checks, 61.0 s. `schema_version` 2 with the `run` member: nonce `7e66cc7f-6a72-4ec2-8302-30a6f16cacc1`, start `2026-12-03T05:12:41Z`, end `2026-12-03T05:13:42Z`, the source bundle hash and three file hashes. The guessed and foreign id cases ran inside the check "revocation, epoch, missing grants and registry/DB binding mismatches deny". |
| [query-campaign.json](query-campaign.json) | `just campaign query` | 1 passed, 26 checks, 87.6 s. With an operator transaction holding the member's row `FOR UPDATE`, `GET /workspace`, the JSON query route, the work page and the run form each answered 409 `busy` with `Retry-After: 2`, no `Set-Cookie` and no dispatch; released, the same cookie was live again. |
| [race-campaign.json](race-campaign.json) | `just campaign race` | 1 passed, 26 checks, 31.6 s. With a revocation holding the member's row, the command `POST` and the outcome lookup by key each answered 409 `busy` with `Retry-After: 2`; nothing written, no claim taken (`session_wait_observation`: 409 `busy`). |
| [readiness-cold-start.json](readiness-cold-start.json) | `just campaign readiness-cold-start` | 1 passed, 48.3 s. See the table below. |
| [local-harness.json](local-harness.json) | `docker build --platform linux/arm64 -f app/qualification/Dockerfile -t genui-qualification:app086-local .` then `app/runtime/.venv/bin/python app/qualification/local_harness.py --image genui-qualification:app086-local --output evidence/APP-086/local-harness.json` | 20 of 20 expectations met, cleanup complete. Image `sha256:832b8181…1565`, executable `a04408b1…5e4a`. The two task-volume runs (`task-volume`, `supervised_task_volume`) passed with six checks on the image's own anonymous `/run/genui` volume, read-only root, no `/tmp`; each container's only mount was that volume, and it was removed afterwards. Both positives ran the guessed and foreign id cases in the Linux entry. |

## The readiness flake, reproduced

The probe opens fresh stores against the campaign's database container and lowers the container's CPU share with `docker update --cpus`. A lower share stands in for a Docker host busy with the campaign before it. `ACQUIRE`, the aggregate readiness deadline, is 5,000 ms.

| Database CPUs | First readiness (cold) | Second readiness (same stores) | Pools at the deadline | Setup allowance |
| --- | --- | --- | --- | --- |
| 1 | ok, 595 ms | ok, 292 ms | all four done (552 to 666 ms) | ready on attempt 1, 655 ms |
| 0.5 | ok, 1,209 ms | ok, 506 ms | all four done (1,152 to 1,262 ms) | ready on attempt 1, 1,180 ms |
| 0.25 | ok, 2,841 ms | ok, 1,003 ms | all four done (2,462 to 2,671 ms) | ready on attempt 1, 2,754 ms |
| 0.12 | `Deadline`, 5,015 ms | `Deadline`, 5,007 ms | data done at 4,236 ms; workspace, control and worker still in `catalog_verify` | ready on attempt 2, 9,907 ms |

What it shows: readiness time is inversely proportional to the CPU the database gets, cold and warm alike, so the time is spent in the database, in the four concurrent catalog comparisons. It is not container start-up (the container had been serving for many seconds) and not TLS (every pool had finished `acquire`). With a starved database the aggregate 5 s deadline arrives while pools are still in `catalog_verify`, and `Stores::readiness()` answers `Deadline`, as the two recorded flakes did.

The bound: a campaign's setup now asks through `storage::qualification::cold_start`, which asks again only on `Deadline`, at most three times in all, and prints each extra pass. Every other error stops the campaign at once. The readiness checks themselves, the deadline assertions of the `postgres` campaign and the product's 5 s deadline are unchanged.

## Not run here

- The qualification task on RDS and the stack update: operator work in the next reserved window.
- `Fn.conditionIf` in `infra/src/stack.ts` (APP-075 review m10): not in this change. `infra/src/` is part of the deployment contract that beta promotion pins (`ops/promotion/candidate.py`), so that edit has to travel with the separately reviewed stack update, not with an application merge.
- The other campaigns of `just ci`: left to CI on the pull request.
