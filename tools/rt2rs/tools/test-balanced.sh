#!/usr/bin/env bash
# Exercise argument order, input order and error propagation without a compiler.
set -euo pipefail
cd "$(dirname "$0")"
source ./optimize-balanced.sh
out=$(mktemp -d)
trap 'rm -rf -- "$out"' EXIT
bootstrap_jobs=1

# Give the last crate the largest serialized body.
crates() { printf '%s\n' library/core compiler/front compiler/cli:app; }
compile() {
    printf '1' > "$2/core.bodies"
    printf '22' > "$2/front.bodies"
    printf '333' > "$2/app.bodies"
}
# shellcheck disable=SC2034  # the nameref writes the scheduler’s input table
plan_inputs() {
    local -n table=$1
    case "$2" in
        library/core) table[$2]="" ;;
        compiler/front) table[$2]=library/core ;;
        compiler/cli:app) table[$2]="library/core compiler/front" ;;
    esac
}
step() { return 0; }
optimize_crate() {
    [[ $1 != fail || $3 != compiler/front ]] || return 42
    printf '%s|%s|%s|%s|%s|%s\n' "$1" "$3" "$4" "${5:-}" "${6:-}" "${7:-}" >> "$2/events"
}
optimize_balanced cc "$out" -O3 --profile "path with spaces"
diff -u - "$out/events" <<'EXPECTED'
cc|compiler/cli:app|library/core compiler/front|-O3|--profile|path with spaces
cc|compiler/front|library/core|-O3|--profile|path with spaces
cc|library/core||-O3|--profile|path with spaces
EXPECTED

bootstrap_jobs=3
: > "$out/events"
optimize_balanced cc "$out"
[[ $(wc -l < "$out/events") == 3 ]]
if optimize_balanced fail "$out"; then
    echo "missed a failing worker" >&2
    exit 1
fi
echo "balanced scheduling tests passed"
