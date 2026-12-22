#!/usr/bin/env bash
# Bootstrap via a Rust translation of compiler/cli/bootstrap.
# A new shadow tree keeps writes out of the Rattle checkout.
set -euo pipefail

usage() {
    echo "usage: $0 [--full] [--balanced] [--relax-inlining] [--config FILE] RATTLE_ROOT NEW_OUTPUT [REFERENCE_BINARY]" >&2
    exit 2
}

project=$(cd "$(dirname "$0")/.." && pwd -P)
config=$project/configs/rattle-compiler.toml
full=()
translation_flags=()
packages=(-p bootstrap)
optimizer=optimize
while (( $# )); do
    case "$1" in
        --full) full=(--group full); packages=(-p bootstrap -p rattle) ;;
        --balanced) optimizer=optimize_balanced ;;
        --relax-inlining|--relax-pack-inlining) translation_flags=(--relax-inlining) ;;
        --config) (( $# > 1 )) || usage; config=$(realpath "$2"); shift ;;
        --*) usage ;;
        *) break ;;
    esac
    shift
done
(( $# == 2 || $# == 3 )) || usage
src=$(realpath "$1")
out=$(realpath -m "$2")
reference=
if (( $# == 3 )); then
    reference=$(realpath "$3")
    [[ -f $reference ]] || usage
fi
[[ $(uname -sm) == 'Linux x86_64' ]] || { echo "requires x86-64 Linux" >&2; exit 2; }
[[ -f $src/bootstrap/steps.sh && -f $src/../antt/Cargo.lock ]] || usage
case "$out/" in
    "${src%/*}/"* | "$project/"*) echo "choose an output outside both checkouts" >&2; exit 2 ;;
esac
if [[ $optimizer == optimize_balanced ]]; then
    if ! grep -q '^plan_inputs()' "$src/bootstrap/steps.sh"; then
        echo "--balanced needs the bootstrap scheduling helpers in the local Rattle fork" >&2
        exit 2
    fi
fi
mkdir "$out"
mkdir -p "$out/tree/rattle/build"/stage{1..5}
cd "$out/tree/rattle"
for folder in antt bazel bootstrap compiler library logic third_party; do
    ln -s "$src/$folder" "$folder"
done
for folder in antt x86-model; do
    ln -s "$src/../$folder" "../$folder"
done
export ANTT_CACHE_DIR="$PWD/build/stage1/antt-cache"
export RUST_MIN_STACK=${RUST_MIN_STACK:-33554432}
# The generated Cargo workspace targets the host. Keep Rattle's musl
# settings in subshells that only build the native compiler and AnTT.
(
    source bootstrap/steps.sh
    build_antt --config profile.release.lto=false --config profile.release.codegen-units=16
    generate_sources
)

export CARGO_TARGET_DIR="$out/converter"
cargo build -q --locked --offline --release --manifest-path "$project/Cargo.toml"
python3 -B "$project/workspace.py" "$PWD" "$out/rust" --config "$config" "${full[@]}" "${translation_flags[@]}" \
    --tool "$CARGO_TARGET_DIR/release/rt2rs"
export CARGO_TARGET_DIR="$out/host"
cargo build --release --offline --manifest-path "$out/rust/Cargo.toml" "${packages[@]}"
check_full=no
if (( ${#full[@]} )); then check_full=yes; fi
exec bash "$project/tools/bootstrap-stages.sh" "$out" "$optimizer" "$check_full" "$reference"
