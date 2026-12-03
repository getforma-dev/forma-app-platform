#!/usr/bin/env bash
# APP-113 boxes 1 and 2: each regression test fails with its fix reverted and
# passes with it restored. For every patch in reverts/: apply it (the fix taken out,
# or a planted fault), run the test, expect a failure; reverse it, run the
# test again, expect a pass. Outputs go to logs/; a summary goes to stdout.
#
# Run from anywhere: evidence/APP-113/run-failing-before-fix.sh
# It refuses to start when a file a patch touches has local changes, and it
# always reverses the applied patch on exit. The local checkout path in the
# logs is written as <checkout>, so a rerun differs only in timings.
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(git -C "$here" rev-parse --show-toplevel)"
logs="$here/logs"
mkdir -p "$logs"
cd "$root"

applied=""
cleanup() { if [ -n "$applied" ]; then git apply -R "$applied"; applied=""; fi; }
trap cleanup EXIT INT TERM

cargo_lib_test() { cargo test --locked -p forma-app-platform --lib "$1" -- --exact; }
# $1: the test file under app/admin/test; $2: the test name pattern (one argument).
admin_test() { (cd app/admin && npx tsx --test --test-name-pattern "$2" "test/$1"); }

# patch | label | function | its arguments (each field one argument)
cases=(
  "1-filer-rule.patch|filer cannot decide|cargo_lib_test|storage::commands::tests::the_filer_cannot_decide_their_own_record"
  "2a-non-ascii-amount.patch|non-ASCII amount|cargo_lib_test|actions::tests::the_rehearsed_parser_answers_the_four_scenario_utterances_and_nothing_else"
  "2b-non-ascii-phrase-after.patch|non-ASCII phrase_after|cargo_lib_test|actions::workflows::tests::phrases_after_a_marker_survive_non_ascii_text"
  "3a-modal-shortcut-handler.patch|modal shortcut (handler)|admin_test|canvas-review.test.ts|at the handler"
  "3b-modal-shortcut-guard.patch|modal shortcut (guard)|admin_test|canvas-review.test.ts|another modal owns the keyboard"
  "4-view-superseded-in-slot.patch|canvas 4: superseded run|admin_test|canvas-cards.test.ts|superseded while it waits for a slot"
  "7-decision-in-flight.patch|canvas 7: one decision|admin_test|canvas-cards.test.ts|APP-113 canvas finding 7"
  "10a-records-network-error.patch|canvas 10: records offline|admin_test|canvas-cards.test.ts|APP-113 canvas finding 10"
  "10b-ledger-network-error.patch|canvas 10: ledger offline|admin_test|canvas-cards.test.ts|APP-113 canvas finding 10"
)

# Runs the case's function with its arguments into a log, the checkout path
# shortened; answers the function's own exit status.
run_case() {
  local log="$1"; shift
  "$@" 2>&1 | sed "s#$root#<checkout>#g" >>"$log"
  return "${PIPESTATUS[0]}"
}

status=0
for entry in "${cases[@]}"; do
  IFS='|' read -r patch label fn arg1 arg2 <<<"$entry"
  args=("$arg1"); [ -n "$arg2" ] && args+=("$arg2")
  shown="$fn"; for arg in "${args[@]}"; do shown+=" '$arg'"; done
  file="$here/reverts/$patch"
  name="${patch%.patch}"
  if ! git apply --check "$file" 2>/dev/null; then
    echo "REFUSED $label: $patch does not apply to a clean tree" >&2
    exit 2
  fi
  git apply "$file"; applied="$file"
  {
    echo "\$ git apply evidence/APP-113/reverts/$patch"
    echo "\$ $shown"
  } >"$logs/$name.reverted.txt"
  run_case "$logs/$name.reverted.txt" "$fn" "${args[@]}"
  reverted=$?
  echo "exit $reverted" >>"$logs/$name.reverted.txt"
  cleanup
  {
    echo "\$ git apply -R evidence/APP-113/reverts/$patch"
    echo "\$ $shown"
  } >"$logs/$name.restored.txt"
  run_case "$logs/$name.restored.txt" "$fn" "${args[@]}"
  restored=$?
  echo "exit $restored" >>"$logs/$name.restored.txt"
  if [ "$reverted" -ne 0 ] && [ "$restored" -eq 0 ]; then verdict=OK; else verdict=UNEXPECTED; status=1; fi
  printf '%-11s %-27s reverted: exit %s (expect non-zero)  restored: exit %s (expect 0)\n' "$verdict" "$label" "$reverted" "$restored"
done
git diff --quiet -- app || { echo "tree not clean after the run" >&2; status=1; }
exit $status
