# rt2rs verification results

## Compiler bootstrap

The reference is the [community binary](https://github.com/CS21B043/rattle-bench/releases/tag/rattle-3237c1496) for [Rattle revision 3237c1496](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56). Tests ran on x86-64 Linux with `nightly-2026-08-15`, the upstream Rust facade, read-only Rattle sources and the default inlining attributes. The generated source hash was `178810e5606b0129`.

| Check | Result |
|---|---|
| Rust seed | 69 Rattle crates, 1,367 translated inputs including the hash helper |
| Full Rust compiler | 203 Rattle crates, 3,445 translated inputs including the hash helper |
| Generated Rust compared with the earlier project-specific translator | 3,445 of 3,445 modules identical |
| Native stage 4 compared with stage 5 | 837 of 837 files identical |
| Full Rust CLI compiling Rattle directly at O3 compared with stage 5 | 837 of 837 files identical |
| Stage 5 compared with the independent reference | `cmp` passed, 111,869,920 bytes |
| Rust CLI compared with the reference compiler on the starter suite | 26 identical executables and 21 identical library files |

The optimized native compiler had SHA-256 `f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0`. The comparison concerns the native output of each compiler. The Rust host executable has a different format and its own digest.

The Rust seed built stage 2. Each native stage built the next, with the checked-in O3 profile for stages 4 and 5. The run used Rattle's own bootstrap functions and a local scheduling extension for independent object jobs. The full Rust CLI also built the optimized compiler independently. All native builds used `--unproved`.

## Example builds and behavior

| Input | Check | Result |
|---|---|---|
| Five projects at the pinned upstream revision | Native release build on Apple Silicon using the same sources from an extended checkout | 31 libraries and 13 executables built |
| Extended suite with four additional D-Bus programs | Debug and release on x86-64 Linux | 31 libraries and 17 executables built in both modes |
| Two vector widths and three compression implementations | Six Linux release configurations | All 48 example targets built in each |
| Starter suite | Debug and release on x86-64 Linux | All 26 programs built |
| Example smoke tests | Synthetic inputs without live services | 13 upstream executables and one extra offline D-Bus check passed |
| Original rCore kernel | Erasure, token checks and RISC-V library build with warnings denied | All 16 source files passed |
| Unit and integration tests | Translator, compatibility runtime and a custom two-package profile | 30 unit tests passed and the custom program returned 42 |

The extended suite also built in native release mode on Apple Silicon and cross-linked in debug mode for x86-64 Linux. Generated example code still emits warnings.

In an earlier native Linux comparison, all 55 example cases agreed on success or failure. **53 of 55 produced identical output bytes.** Two ray tracer images differed. At 16 × 9 pixels, 46 pixels differed in the desk scene and two in the hall scene. All 26 additional starter programs printed the expected text. These results cover specific inputs and do not establish equivalence for arbitrary Rattle programs.

## Self-build performance

An earlier run compared the full Rust CLI with the self-hosted native compiler on the same O3 self-build. Both used the same shared AnTT image. The figures are medians of three builds per compiler on a Ryzen 7 5700G with 8 physical cores, 16 logical CPUs and a 16-job limit. Each build started in an empty output directory. Timings exclude source generation, building the compilers under test, building the image and checking outputs.

| Metric | Self-hosted | Rust-built |
|---|---:|---:|
| Elapsed time | 74.54 s | 97.95 s |
| CPU time | 247.01 s | 314.46 s |
| Peak memory across the build cgroup | 1,582 MiB | 1,359 MiB |
| Time in optimization and object generation | 66.47 s | 87.49 s |

The Rust build took 31.4% longer in that run. Most of the difference arose during optimization and object generation. In a separate eight-job experiment with balanced scheduling on both sides and relaxed macro inlining on the Rust side, the medians were 37.23 s and 46.44 s respectively. Changing job scheduling affects both compilers. The experiment used a checkout with the extra scheduling helpers described in the [bootstrap instructions](README.md#bootstrap-the-rattle-compiler).
