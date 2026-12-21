#!/usr/bin/env bash
set -euo pipefail
binary=$1
scratch=$(mktemp -d)
export ELSEWHERE_DATA="$scratch/profile" ELSEWHERE_ROOT="$scratch/files"
export ELSEWHERE_ADDRESS=127.0.0.1:43127
mkdir "$ELSEWHERE_ROOT"
pid=
cleanup() {
  if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; fi
  rm -rf -- "$scratch"
}
trap cleanup EXIT
for attempt in 1 2; do
  "$binary" serve > "$scratch/log" &
  pid=$!
  for _ in {1..100}; do
    kill -0 "$pid"
    if "$binary" health >/dev/null 2>&1; then break; fi
    sleep 0.1
  done
  test "$("$binary" health)" = ready
  test "$(stat -c %a "$ELSEWHERE_DATA/control.sock")" = 600
  "$binary" status | grep -q 'elsewhere link'
  if "$binary" join missing 2>/dev/null; then exit 1; fi
  "$binary" status --json | python3 -c 'import json,sys; s=json.load(sys.stdin); assert s["device"]["os"]=="server" and not s["devices"]'
  "$binary" link | grep -q '^elsewhere1\.'
  if grep -q 'elsewhere1\.' "$scratch/log"; then exit 1; fi
  if [[ $attempt == 1 ]]; then cp "$ELSEWHERE_DATA/device.key" "$scratch/identity"; fi
  cmp "$scratch/identity" "$ELSEWHERE_DATA/device.key"
  kill -TERM "$pid"
  wait "$pid"
  pid=
  test ! -e "$ELSEWHERE_DATA/control.sock"
done
