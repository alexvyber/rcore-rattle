# rt2rs

Translate Rattle source into Rust 2024. The same executable handles single files, groups of examples and the compiler itself. Project-specific mappings and build choices live in [TOML profiles](configs/README.md).

## Try it on a single file

Start at the root of this fork. Use a recent Rust 2024 toolchain on macOS or Linux. The translator and tests have run with Rust 1.99.1 and with the nightly used by Rattle.

```sh
cd tools/rt2rs
cargo test --locked --workspace
cargo build --locked --release
tool=./target/release/rt2rs
work=$(mktemp -d)
printf '%s\n' 'fn main() -> u8 ensures { true } { 0 }' > "$work/demo.rt"
"$tool" translate "$work/demo.rt" "$work/demo.rs"
"$tool" verify-translation "$work/demo.rt" "$work/demo.rs"
rustc --edition 2024 "$work/demo.rs" -o "$work/demo"
"$work/demo"
```

`translate` creates a new file. `verify-translation` repeats the translation and compares the bytes. Both accept the same flags.

| Command or flag | Purpose |
|---|---|
| `erase [--root] IN.rt OUT.rs` | Remove the original subset of verification annotations. The kernel uses this path. |
| `check [--root] IN.rt OUT.rs` | Compare the remaining tokens in order. |
| `translate IN.rt OUT.rs` | Erase verification code, lower supported Rattle syntax and map standard library calls. |
| `verify-translation IN.rt OUT.rs` | Check reproducibility of the generated file. |
| `--config FILE.toml` | Supply project rules to either translation command. |
| `--module crate::module` | Set the module for scoped rules. |
| `--relax-inlining` | Relax only the forced inline hints named in the profile. |

Without a profile the translator uses the [standard mappings](src/imports.toml). Translated projects that call compatibility functions need the local [rt2rs-compat](compat) dependency. The workspace generator adds it automatically. For a self-contained two-package test, run `python3 -B tools/test-profile.py "$work"` after building the release executable.

## Translate the examples

Use Python 3.11+ or Python 3.9+ with `tomli`. Set `src` to the **inner** `rattle` directory in an [Anthropic Rattle checkout](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle). It contains `examples`, `library` and `compiler`. Run the following from `tools/rt2rs` after the Cargo commands above.

```sh
src="$HOME/rattle/rattle"
./verify "$src"
```

The script uses cached dependencies, runs the translator tests, generates the workspace, builds release executables and runs offline smoke tests. It prints the results directory. To cross-link x86-64 Linux binaries from macOS, install Zig and the corresponding Rust target, then set `RT2RS_CROSS_TARGET=x86_64-unknown-linux-gnu` for the same command.

For an individual build, use a fresh output directory outside both source trees.

```sh
work=$(mktemp -d)
python3 -B workspace.py "$src" "$work/examples" --config configs/examples.toml \
    --group starters --select width=avx2 --select codec=faster
python3 -B tools/check_build.py "$work/examples" --release
python3 -B tools/smoke.py "$work/examples/target/release"
```

The [examples profile](configs/examples.toml) also accepts `width=avx512` and either `codec=assembly` or `codec=lean_zip`. The generator reads literal Bazel target attributes and follows their dependencies. It checks generated Rust by translating each input a second time. Existing Rust modules may be symlinks to the original checkout. **Avoid formatting or editing through those links.**

## Bootstrap the Rattle compiler

Use an AVX2-capable x86-64 Linux host with Bash, GNU coreutils, Python, a C linker, rustup and the [Rattle build prerequisites](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md#building-from-source). Keep the adjacent AnTT and x86 model source directories in the checkout. The bootstrap compiles substantial Rust dependencies and the native compiler several times.

```sh
src="$HOME/rattle/rattle"
out=$(mktemp -d)/bootstrap
export RUSTUP_TOOLCHAIN=nightly-2026-08-15
cargo fetch --locked
./tools/bootstrap.sh --full --config configs/rattle-compiler.toml "$src" "$out"
```

The script generates the instruction tables and hashes, builds a Rust seed and uses Rattle's own bootstrap functions for stages 2 through 5. The final executable is `$out/rattle`. A third positional argument supplies a reference binary from the same revision for a final `cmp`.

- Omit `--full` for the Rust seed and native bootstrap alone. With `--full`, the full Rust CLI must also reproduce every stage 5 file.
- The [compiler profile](configs/rattle-compiler.toml) selects the macro and methods affected by `--relax-inlining`. The default retains the original attributes.
- `--balanced` requires a checkout whose bootstrap functions include `plan_inputs`. Leave it off for the pinned upstream revision.

To compare the two compilers on 26 starter programs after a full build, run the following.

```sh
./tools/check-starters.sh "$src" "$(mktemp -d)/comparison" \
    "$out/host/release/rattle" "$out/rattle"
```

## Scope

This is a token-based translator. It implements a subset of Rattle and performs no general type or name resolution. The portable body of an `asm fn` replaces its machine-specific implementation. The example profile also selects scalar math calls to widen before rounding. Performance and floating-point results can differ.

Translation removes contract checks and ghost code. Review erased preconditions and unsafe boundaries before calling generated functions from Rust. The bootstrap uses `--unproved`. See [measured results](RESULTS.md) for what was checked.

This work extends [mingyang91's eraser](https://github.com/mingyang91/rcore-rattle/tree/fca6f0ae1e8da1be8d9a1dda4a8ce482e8ea8ee7/tools/rt2rs). The upstream repository at that revision has no declared license. This fork adds no license for the upstream code.
