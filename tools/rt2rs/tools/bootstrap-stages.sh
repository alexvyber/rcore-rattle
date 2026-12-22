#!/usr/bin/env bash
# Run in a freshly generated bootstrap tree after building the host compiler.
set -euo pipefail
out=$1 optimizer=$2 check_full=$3 reference=${4:-}
project=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$out/tree/rattle"
[[ $optimizer == optimize || $optimizer == optimize_balanced ]]
[[ $check_full == yes || $check_full == no ]]
seed=$out/host/release/bootstrap
if [[ $optimizer == optimize_balanced ]]; then
    source "$project/tools/optimize-balanced.sh"
fi
sha256sum "$seed"
source bootstrap/steps.sh
echo "Stage 2"
compile_with_prover "$seed" build/stage2
build_image
link "$seed" build/stage2 rattle --image "$image"
for stage in 3 4 5; do
    echo "Stage $stage"
    previous=build/stage$((stage - 1))/rattle
    dir=build/stage$stage
    flags=()
    if (( stage >= 4 )); then flags=(-O3 --profile compiler/cli/rattle/profile.txt); fi
    "$optimizer" "$previous" "$dir" "${flags[@]}"
    link "$previous" "$dir" rattle --image "$image"
    sha256sum "$dir/rattle"
done
diff --recursive --brief build/stage4 build/stage5
echo "Stages 4 and 5 match. This build has no proof."
if [[ $check_full == yes ]]; then
    echo "Checking the full Rust compiler against stage 5"
    host=$out/host/release/rattle
    mkdir build/translated
    "$optimizer" "$host" build/translated -O3 --profile compiler/cli/rattle/profile.txt
    link "$host" build/translated rattle --image "$image"
    diff --recursive --brief build/stage5 build/translated
    echo "The Rust compiler produced the same optimized artifacts."
fi
install -m 755 build/stage5/rattle "$out/rattle"
sha256sum "$out/rattle"
if [[ -n $reference ]]; then
    sha256sum "$reference"
    cmp "$out/rattle" "$reference"
    echo "The reference binary matches byte for byte."
fi
