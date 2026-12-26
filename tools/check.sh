#!/usr/bin/env sh
# Run every check of the repository, one after another (never in parallel):
#
#   cargo test --workspace                                  (rust/)
#   cargo clippy --workspace --all-targets -- -D warnings   (rust/)
#   npm test, npm run lint, npx tsc --noEmit -p .           (web/)
#   python3 tools/api_doc.py --check                        (docs/api.md is current)
#
#   tools/check.sh              everything
#   tools/check.sh rust web     only these parts: rust, web, api
#
# Ends with a summary to paste into the pull request, and exits 1 when a check
# failed. On Windows (Git Bash) it runs tools/check.ps1, which also finds the
# rc.exe the desktop shell's build needs.
set -u
root=$(cd "$(dirname "$0")/.." && pwd)

case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*)
  if command -v pwsh >/dev/null 2>&1; then ps=pwsh; else ps=powershell.exe; fi
  exec "$ps" -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$root/tools/check.ps1")" "$@"
  ;;
esac

parts=${*:-rust web api}
for part in $parts; do
  case $part in
  rust | web | api) ;;
  *)
    echo "unknown part: $part (the parts are rust, web and api)" >&2
    exit 2
    ;;
  esac
done
want() {
  case " $parts " in *" $1 "*) return 0 ;; esac
  return 1
}

tmp=$(mktemp -d) || exit 2
trap 'rm -rf "$tmp"' EXIT
esc=$(printf '\033')
begin=$(date +%s)
table=''
summary=''
failures=0
checks=0

# check LABEL DIR COMMAND...: run COMMAND in DIR (below the repository), show its
# output and keep it, colour codes removed, in $tmp/out; $status is its exit status.
check() {
  label=$1 dir=$2
  shift 2
  printf '\n==> %s\n' "$label"
  started=$(date +%s)
  { (cd "$root/$dir" && "$@") 2>&1; echo $? >"$tmp/status"; } | tee "$tmp/raw"
  status=$(cat "$tmp/status")
  seconds=$(($(date +%s) - started))
  sed "s/$esc\[[0-9;?]*[A-Za-z]//g" "$tmp/raw" >"$tmp/out"
}

# errors N: "1 error", "N errors".
errors() {
  if [ "$1" -eq 1 ]; then echo "1 error"; else echo "$1 errors"; fi
}

# record DETAIL: the last check's line in the summary.
record() {
  checks=$((checks + 1))
  if [ "$status" -eq 0 ]; then
    table="$table$(printf 'ok      %4ss  %s: %s' "$seconds" "$label" "$1")
"
    summary="$summary
- \`$label\`: $1"
  else
    failures=$((failures + 1))
    table="$table$(printf 'FAILED  %4ss  %s: %s' "$seconds" "$label" "$1")
"
    summary="$summary
- \`$label\`: **failed** ($1)"
  fi
}

if want rust; then
  check "cargo test --workspace" rust cargo test --workspace
  record "$(awk '/^test result:/ {
      for (i = 1; i < NF; i++) {
        if ($(i + 1) ~ /^passed/) passed += $i
        if ($(i + 1) ~ /^failed/) failed += $i
      }
      runs++
    }
    END {
      if (!runs) print "no tests ran"
      else if (failed) printf "%d failed, %d passed\n", failed, passed
      else printf "%d passed\n", passed
    }' "$tmp/out")"

  check "cargo clippy --workspace --all-targets -- -D warnings" rust cargo clippy --workspace --all-targets -- -D warnings
  if [ "$status" -eq 0 ]; then
    record clean
  else
    record "$(errors "$(grep -E '^error(\[[A-Za-z0-9]+\])?: ' "$tmp/out" | grep -Evc 'could not compile|aborting due to')")"
  fi
fi

if want web; then
  check "npm test" web npm test
  tests=$(sed -n 's/^[[:space:]]*Tests[[:space:]]\{1,\}\(.*[^[:space:]]\)[[:space:]]\{1,\}([0-9]*)[[:space:]]*$/\1/p' "$tmp/out" | tail -n 1)
  files=$(sed -n 's/^[[:space:]]*Test Files[[:space:]].*(\([0-9]*\))[[:space:]]*$/\1/p' "$tmp/out" | tail -n 1)
  record "${tests:-no summary}${files:+, $files files}"

  check "npm run lint" web npm run lint
  if [ "$status" -eq 0 ]; then
    record clean
  else
    problems=$(sed -n 's/.*[^0-9]\([0-9][0-9]* problems\{0,1\}\) (.*/\1/p' "$tmp/out" | tail -n 1)
    record "${problems:-see the output}"
  fi

  check "npx tsc --noEmit -p ." web npx tsc --noEmit -p .
  if [ "$status" -eq 0 ]; then
    record clean
  else
    record "$(errors "$(grep -c 'error TS[0-9]' "$tmp/out")")"
  fi
fi

if want api; then
  # A Python 3 that runs (not Python 2, nor a stand-in that offers to install one).
  python=''
  for candidate in python3 python; do
    if command -v "$candidate" >/dev/null 2>&1 &&
      "$candidate" -c 'import sys; sys.exit(sys.version_info[0] != 3)' >/dev/null 2>&1; then
      python=$candidate
      break
    fi
  done
  if [ -n "$python" ]; then
    check "python tools/api_doc.py --check" . "$python" tools/api_doc.py --check
    # Its last line says whether docs/api.md is current, or what went wrong.
    record "$(grep -v '^[[:space:]]*$' "$tmp/out" | tail -n 1)"
  else
    label="python tools/api_doc.py --check" status=1 seconds=0
    printf '\n==> %s\nPython 3 was not found\n' "$label"
    record "Python 3 not found"
  fi
fi

elapsed=$(($(date +%s) - begin))
time=$(printf '%dm %02ds' $((elapsed / 60)) $((elapsed % 60)))
printf '\n========================================================================\n%s' "$table"
if [ "$failures" -gt 0 ]; then
  echo "$failures of $checks checks failed ($time)"
else
  echo "All checks passed ($time)"
fi

# For the pull request.
printf '\n## How it was checked\n%s\n' "$summary"
skipped=''
for part in rust web api; do
  want "$part" || skipped="$skipped${skipped:+, }$part"
done
[ -z "$skipped" ] || echo "- Not run: $skipped"

[ "$failures" -eq 0 ]
