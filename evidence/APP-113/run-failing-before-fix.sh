#!/usr/bin/env bash
# APP-113 box 1: each regression test fails with its fix reverted and passes
# with it restored. For every patch in reverts/: apply it (the fix taken out,
# or a planted fault), run the test, expect a failure; reverse it, run the
# test again, expect a pass. Outputs go to logs/; a summary goes to stdout.
#
# Run from anywhere: evidence/APP-113/run-failing-before-fix.sh
# It refuses to start when a file a patch touches has local changes, and it
# always reverses the applied patch on exit.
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
modal_test() { (cd app/admin && npx tsx --test --test-name-pattern "$1" test/canvas-review.test.ts); }

# patch | label | command (a function above and its argument)
cases=(
  "1-filer-rule.patch|filer cannot decide|cargo_lib_test storage::commands::tests::the_filer_cannot_decide_their_own_record"
  "2a-non-ascii-amount.patch|non-ASCII amount|cargo_lib_test actions::tests::the_rehearsed_parser_answers_the_four_scenario_utterances_and_nothing_else"
  "2b-non-ascii-phrase-after.patch|non-ASCII phrase_after|cargo_lib_test actions::workflows::tests::phrases_after_a_marker_survive_non_ascii_text"
  "3a-modal-shortcut-handler.patch|modal shortcut (handler)|modal_test at the handler"
  "3b-modal-shortcut-guard.patch|modal shortcut (guard)|modal_test another modal owns the keyboard"
)

status=0
for entry in "${cases[@]}"; do
  IFS='|' read -r patch label command <<<"$entry"
  file="$here/reverts/$patch"
  name="${patch%.patch}"
  if ! git apply --check "$file" 2>/dev/null; then
    echo "REFUSED $label: $patch does not apply to a clean tree" >&2
    exit 2
  fi
  git apply "$file"; applied="$file"
  {
    echo "\$ git apply evidence/APP-113/reverts/$patch"
    echo "\$ ${command}"
  } >"$logs/$name.reverted.txt"
  $command >>"$logs/$name.reverted.txt" 2>&1
  reverted=$?
  echo "exit $reverted" >>"$logs/$name.reverted.txt"
  cleanup
  {
    echo "\$ git apply -R evidence/APP-113/reverts/$patch"
    echo "\$ ${command}"
  } >"$logs/$name.restored.txt"
  $command >>"$logs/$name.restored.txt" 2>&1
  restored=$?
  echo "exit $restored" >>"$logs/$name.restored.txt"
  if [ "$reverted" -ne 0 ] && [ "$restored" -eq 0 ]; then verdict=OK; else verdict=UNEXPECTED; status=1; fi
  printf '%-11s %-26s reverted: exit %s (expect non-zero)  restored: exit %s (expect 0)\n' "$verdict" "$label" "$reverted" "$restored"
done
git diff --quiet -- app || { echo "tree not clean after the run" >&2; status=1; }
exit $status
