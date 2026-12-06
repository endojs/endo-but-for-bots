#!/usr/bin/env bash
# Build the isolated native trial and exercise both stores from independent processes.
set -euo pipefail
trial_files=$(cd "$(dirname "$0")" && pwd)
checkout=${1:?usage: run.sh SIBLING_CHECKOUT NEW_OUTPUT_DIRECTORY}
revision=017ebfbe424fdb575b5e151d6496b8ef79774171
mkdir "${2:?usage: run.sh SIBLING_CHECKOUT NEW_OUTPUT_DIRECTORY}"
work=$(cd "$2" && pwd)

git -C "$checkout" archive "$revision" rust/engine rust/endo/ironhorse-store-sqlite |
    tar -x -C "$work"
(
    cd "$work"
    git apply --check "$trial_files/engine.patch"
    git apply "$trial_files/engine.patch"
)
adapter="$work/rust/endo/ironhorse-store-sqlite"
cp "$trial_files/Cargo.lock" "$adapter/Cargo.lock"
mkdir -p "$adapter/examples"
cp "$trial_files/map_trial.rs" "$adapter/examples/"
(
    cd "$adapter"
    CARGO_TARGET_DIR="$work/target" cargo +1.88.0 build --locked --offline --release -j 2 --example map_trial
)
cd "$work"
runner=("$trial_files/process.py" 180 "$work/target/release/examples/map_trial")
run() { python3 "${runner[@]}" "$@"; }
clone() {
    if [[ "$(uname -s)" == Darwin ]]; then
        cp -c "$1" "$2"
    else
        cp "$1" "$2"
    fi
}

unset IRONHORSE_MAP_TRIAL_PHASES IRONHORSE_MAP_TRIAL_ORDER_BLOCK
fixtures=(number:1024:0 object:1024:0 number:1000000:0 object:1000000:0 object:1024:1000000)
mkdir stock indexed
for fixture in "${fixtures[@]}"; do
    IFS=: read -r key size ballast <<< "$fixture"
    file="$key-$size-$ballast.sqlite"
    run seed "stock/$file" "$size" "$key" "$ballast"
    clone "stock/$file" "indexed/$file"
    run convert "indexed/$file" "$size" "$key"
done > seed.log

for fixture in "${fixtures[@]}"; do
    IFS=: read -r key size ballast <<< "$fixture"
    file="$key-$size-$ballast.sqlite"
    echo "fixture=$fixture"
    for repeat in 1 2 3 4 5; do
        modes=(stock indexed)
        if (( repeat % 2 == 0 )); then modes=(indexed stock); fi
        for op in get miss warm prefix replace insert plain; do
            for mode in "${modes[@]}"; do
                invoked="$op"
                if [[ "$mode" == indexed ]]; then invoked="indexed-$op"; fi
                clone "$mode/$file" sample.sqlite
                echo "sample mode=$mode repetition=$repeat"
                run "$invoked" sample.sqlite "$size" "$key"
                rm sample.sqlite
            done
        done
    done
done > samples.log
python3 "$trial_files/summarize.py" samples.log > medians.txt

(
    for fixture in "${fixtures[@]}"; do
        IFS=: read -r key size ballast <<< "$fixture"
        file="$key-$size-$ballast.sqlite"
        for mode in stock indexed; do
            prefix=
            if [[ "$mode" == indexed ]]; then prefix=indexed-; fi
            clone "$mode/$file" update.sqlite
            for op in replace verify-replace insert verify-insert; do
                run "$prefix$op" update.sqlite "$size" "$key"
            done
            rm update.sqlite
        done
    done
    for mode in stock indexed; do
        prefix=
        if [[ "$mode" == indexed ]]; then prefix=indexed-; fi
        for op in get replace; do
            clone "$mode/object-1000000-0.sqlite" phases.sqlite
            IRONHORSE_MAP_TRIAL_PHASES=1 run "$prefix$op" phases.sqlite 1000000 object
            rm phases.sqlite
        done
    done
    for mode in stock indexed block; do
        for op in prefix order; do
            case "$mode" in
                stock) source=stock; prefix= ;;
                *) source=indexed; prefix=indexed- ;;
            esac
            echo "order_mode=$mode"
            clone "$source/object-1000000-0.sqlite" order.sqlite
            if [[ "$mode" == block ]]; then
                IRONHORSE_MAP_TRIAL_ORDER_BLOCK=1 run "$prefix$op" order.sqlite 1000000 object
            else
                run "$prefix$op" order.sqlite 1000000 object
            fi
            rm order.sqlite
        done
    done
    for size in 1024 1000000; do
        clone "indexed/object-$size-0.sqlite" gc.sqlite
        for op in prepare-gc gc verify-gc; do
            run "indexed-$op" gc.sqlite "$size" object
        done
        rm gc.sqlite
    done
    clone indexed/object-1024-0.sqlite gc-drop.sqlite
    for op in drop-map gc-drop plain; do
        run "indexed-$op" gc-drop.sqlite 1024 object
    done
    clone indexed/object-1024-0.sqlite iterator.sqlite
    for op in start-iterator replace-pending verify-replace; do
        run "indexed-$op" iterator.sqlite 1024 object
    done
    clone indexed/object-1024-0.sqlite fault.sqlite
    for op in fail-publish get fail-retry verify-replace; do
        run "indexed-$op" fault.sqlite 1024 object
    done
) > witnesses.log 2>&1
python3 "$trial_files/layout.py" > layout.log
printf '%s\n' "$work/medians.txt" "$work/witnesses.log" "$work/layout.log"
