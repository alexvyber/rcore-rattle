# Source after Rattle's bootstrap/steps.sh. The optimizer reads bodies and
# interfaces, never another optimizer's object. Preserve the order of its
# inputs while allowing independent object commands to start in any order.
optimize_balanced() (
    set -eo pipefail
    local compiler=$1 dir=$2 limit=${bootstrap_jobs:-$(nproc)}
    local crate key file
    local -A inputs=() labels=()
    local -a bodies=()
    compile "$compiler" "$dir" compiler/cli/rattle bodies || return $?

    local graph
    graph=$(crates compiler/cli/rattle) || return $?
    for crate in $graph; do
        plan_inputs inputs "$crate" || return $?
        key=${crate##*[/:]}
        labels[$key]=$crate
        bodies+=("$dir/$key.bodies")
    done

    # Schedule large inputs first. GNU xargs fills a vacancy as soon as
    # any worker exits. The subshell keeps function exports local.
    export -f optimize_crate step
    export RUN_UNDER
    # shellcheck disable=SC2016  # positional arguments belong to the worker
    stat -c '%s %n' -- "${bodies[@]}" |
        LC_ALL=C sort -rn |
        while read -r _ file; do
            key=${file##*/}
            crate=${labels[${key%.bodies}]}
            printf '%s\0%s\0' "$crate" "${inputs[$crate]}"
        done |
        xargs -0 -r -n 2 -P "$limit" bash -euo pipefail -c '
            # xargs appends the crate and its space-separated dependencies.
            optimize_crate "$1" "$2" "${@: -2}" "${@:3:$#-4}"
        ' rt2rs-worker "$@"
)
