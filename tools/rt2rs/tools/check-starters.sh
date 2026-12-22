#!/usr/bin/env bash
# Build identical inputs with two Rattle compiler executables, then compare
# their library interfaces, serialized bodies and linked binaries.
set -euo pipefail
if (( $# != 4 )); then
    echo "usage: $0 RATTLE_ROOT NEW_OUTPUT FIRST_COMPILER SECOND_COMPILER" >&2
    exit 2
fi
project=$(cd "$(dirname "$0")/.." && pwd -P)
src=$(realpath "$1")
out=$(realpath -m "$2")
case "$out/" in
    "$src/"*) echo "choose an output outside the source directory" >&2; exit 2 ;;
esac
mkdir "$out"
export RUST_MIN_STACK=${RUST_MIN_STACK:-33554432}
(
    cd "$project"
    python3 -B - "$src" <<'PY'
import json
import sys
from pathlib import Path

from workspace import load_profile, read_targets

root = Path(sys.argv[1])
settings = load_profile(Path("configs/examples.toml"))["workspace"]
crates = {}
for build in sorted((root / "tests/first_programs").glob("*/BUILD.bazel")):
    crates.update(read_targets(root, str(build.parent.relative_to(root)), settings))
if not crates:
    raise SystemExit("missing starter programs")
print(json.dumps(crates, default=str))
PY
) > "$out/targets.json"
which_build=first
for compiler in "$3" "$4"; do
    python3 -B "$project/tools/build_originals.py" "$src" "$out/targets.json" \
        "$compiler" "$out/$which_build" --jobs 3 --threads 2
    which_build=second
done
diff --brief --recursive "$out/first" "$out/second"
echo "All library outputs and $(find "$out/first/bin" -type f | wc -l) executables match."
