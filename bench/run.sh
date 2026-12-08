#!/bin/bash
# Times every program in bench/ interpreted (`kzrunb run`) and compiled (`kzrunb build`),
# and checks that both print the same. Usage: bench/run.sh [path to kzrunb]
set -eu
cd "$(dirname "$0")"
kzrunb=${1:-kzrunb}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
TIMEFORMAT=%R
printf '%-12s %12s %12s %8s\n' program "kzrunb run" ".exe" faster
for file in *.kza; do
    name=${file%.kza}
    "$kzrunb" build "$file" -o "$work/$name" > /dev/null
    # The first run of a new program can be slow for reasons outside it (on macOS the
    # system checks it once); time the second.
    "$work/$name" > /dev/null
    interpreted=$( { time "$kzrunb" run "$file" > "$work/$name.run"; } 2>&1 )
    native=$( { time "$work/$name" > "$work/$name.native"; } 2>&1 )
    cmp -s "$work/$name.run" "$work/$name.native" || { echo "$name: outputs differ"; exit 1; }
    ratio=$(awk -v a="$interpreted" -v b="$native" 'BEGIN { printf "%.0fx", (b > 0 ? a / b : 0) }')
    printf '%-12s %11ss %11ss %8s\n' "$name" "$interpreted" "$native" "$ratio"
done
