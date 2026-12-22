# Configuring rt2rs

Use the same TOML file for individual translations, byte checks and whole workspaces. The [examples](examples.toml) and [compiler](rattle-compiler.toml) profiles are independent. Changing a profile needs no translator rebuild. The [standard mappings](../src/imports.toml) are compiled into the binary.

## Start with one file

For example, save this as `demo.toml` to replace a library path and a method name.

```toml
[imports]
"vendor::add" = "math::sum"

[methods]
read_value = "read"
```

```sh
tool=./target/release/rt2rs
"$tool" translate demo.rt demo.rs --config demo.toml
"$tool" verify-translation demo.rt demo.rs --config demo.toml
```

The output must be new for translation. Verification regenerates the expected text in memory and requires a byte match. Include the same flags in both commands. The separate `erase` and `check` commands only handle the original erasure subset.

## Translation settings

Every field here is optional. Define top-level lists before the first TOML table. Read the generated Rust before relying on a new profile. Token matching has no knowledge of the receiver's type, imported aliases or scopes.

| Setting | Meaning |
|---|---|
| `strip_attributes = ["memo"]` | Remove the named outer attributes, including their arguments. |
| `widen_f32 = ["sin"]` | Evaluate selected elementary calls using `f64` and narrow the result in simple unary `f32` functions. |
| `[imports]` | Map a path to another path. A table value such as `{ path = "driver::open", when = ".listen" }` requires that token sequence somewhere in the file. A project entry overrides the same standard key. |
| `[rewrites]` | Replace a token sequence with Rust text. Whitespace between tokens is immaterial. The longest matching import or rewrite wins. Rules do not recurse into their own replacement text. |
| `[methods]` | Rename a method called with `.name(...)`. A field access alone is unchanged. |
| `[extensions]` | Map an identifier to a trait path. Its presence in the module adds `use path as _` once. |
| `[traits]` | Attach supertraits such as `"Sized + Send"` to a bare trait declaration. |
| `[bounds]` | Substitute a trait name following a single colon or a plus sign. |
| `[derives]` | Map a derive name to a declarative macro path. Keep other derives and append a call containing the declaration. |
| `[extern]` | Map the name in a leading `#[rust_path = "name"]` to a Rust provider. Supports opaque types and simple `pub safe fn` signatures, including `#[rust_name]`. |
| `[levels]` | List `variables` to erase, types in `single` with one level argument, and types in `leading` where a level precedes ordinary type arguments. |

The tokenizer treats strings as whole tokens and skips comments. Avoid patterns that straddle unrelated constructs. Review new profiles as source code because rewrites supply Rust text and project paths may point to other crates.

### Optional inlining change

```toml
[optimization]
relax_inline_always = ["demo::wire::emit"]
methods = ["encode", "decode"]
```

```sh
"$tool" translate wire.rt wire.rs --config demo.toml --module demo::wire --relax-inlining
```

The option changes `#[inline(always)]` to `#[inline]` only on selected functions inside the named `macro_rules!` definition. Omit `methods` to select all matching functions in that macro. Without `--module`, direct translation infers the module from a conventional path such as `demo/src/wire.rt`. The workspace driver supplies module names and rejects missing targets. Without `--relax-inlining`, the original hints remain.

## Build a project

Add a workspace table to the profile. For a program in `demo/src/main.rt` and a library in `deps/math/src/lib.rt`, this example uses Bazel rules named `executable` and `component`. The program depends on `:backend`.

```toml
[workspace]
layout = "crate"
roots = ["//demo:demo"]
rules = { executable = "bin", component = "lib" }
verify_translation = true

[workspace.choices]
backend = ["math", "other"]

[workspace.aliases]
"demo:backend" = "deps/{backend}"
```

```sh
python3 -B workspace.py /path/to/project /path/to/new-output \
    --config demo.toml --select backend=math
cargo build --manifest-path /path/to/new-output/Cargo.toml --offline
```

The [integration test](../tools/test-profile.py) builds a self-contained version of this project and checks its exit code. The generator reads literal attributes from `BUILD.bazel` with Python's AST parser. It does not evaluate arbitrary Starlark, macros or `select()` expressions. Use a new directory outside the source and translator trees. Existing Rust modules can be symlinks, so avoid editing through the generated tree.

| Workspace setting | Meaning |
|---|---|
| `layout` | `crate` takes the full `src/` directory for each package. `shared` keeps relative paths and supports multiple targets sharing files with explicit `root` and `srcs`. |
| `rules` | Map recognized Bazel declarations to `lib` or `bin`. |
| `roots`, `scan` | Follow dependencies from labels or scan directories for all recognized targets. A scan rejects unaccounted `.rt` inputs. |
| `ignore`, `dependency_prefixes` | Omit listed labels or restrict traversal to selected label prefixes. Use paths without the initial `//`. |
| `generated_root` | Look under this path for generated crates that lack a source directory. Run the project's source generators first. |
| `verify_translation` | Run `verify-translation` after converting each module. |
| `[workspace.choices]`, `[workspace.aliases]` | Define allowed values and substitute them into dependency destinations. Each list's first value is the default. Repeat `--select NAME=VALUE` for separate choices. |
| `[workspace.groups.NAME]` | Enable with `--group NAME`. Append roots or scans, override profile settings or supply a lockfile. Groups can be combined. |
| `[workspace.dev]`, `[workspace.release]`, `lock` | Set Cargo profile fields or a starting lockfile path. Overflow checks default to enabled. |
| `[[workspace.extra]]` | Add a package with `name`, consuming crate names in `users`, optional `group` and local path `dependencies`. Use `source` for a Rust source directory or `files` for a map from destination names to Rust or Rattle inputs. Prefix a file path with `@` to resolve it beside the TOML file. Other input paths are relative to the source root. |

The generator creates Cargo manifests, a label index in `targets.json` and a package index in `crates.json`. The compiler bootstrap, runtime smoke tests and reference comparisons are separate project workflows in `tools/`.
