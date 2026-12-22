# rt2rs · Rattle to Rust

This fork extends the [original rt2rs eraser](https://github.com/mingyang91/rcore-rattle/tree/fca6f0ae1e8da1be8d9a1dda4a8ce482e8ea8ee7/tools/rt2rs) with a configurable translator, a Rust compatibility crate and a Cargo workspace generator. The implementation is in [tools/rt2rs](tools/rt2rs). The kernel below continues to use the original `erase` and `check` commands.

The translated Rattle compiler rebuilt the optimized native compiler **byte for byte** on x86-64 Linux. All 837 outputs matched across the last two native bootstrap stages and the direct build with the full Rust CLI. These runs used `--unproved`.

[Build and use rt2rs](tools/rt2rs/README.md) · [Write a profile](tools/rt2rs/configs/README.md) · [Results and limitations](tools/rt2rs/RESULTS.md)

---

# rcore-rattle

Personal experiment: formal verification of rCore ch4, and then ch5, with Rattle (`anthropics/rattle@3237c1496`,
community build). `.rt` files are the only source; `tools/rt2rs` erases contracts and ghost code to
produce the Rust that is deployed, and the kernel boots on `qemu-system-riscv64 -machine virt`.

- `AGENTS.md`: working rules, toolchain setup, verification and the budget.
- `TRUST.md`: the trust boundary, the glue register, the transcription list and every axiom.
- `kernel/`: the ch5 kernel as a Rattle crate with `src/`, `specs/` and `proofs/`.
- `os/src/`: the hand-written platform glue (assembly, linker script, SBI, HAL, trap path).
- `mutants/`: changes that must fail verification (`scripts/mutants.sh`).
- `.github/workflows/`: on every PR and on main, CI checks the proofs, erases and compiles the kernel,
  boots it on QEMU, compares its trampoline with the proved tables and counts the budget; on main it also runs every mutant.
- `tools/trampoline-asm`, `scripts/check-trampoline.py`: print the trampoline's assembly from the proved tables, and
  compare the kernel image with them.
- `docs/trampoline-report.md`: the proof of the trampoline on a CPU model.
- `docs/m0-report.md` to `docs/m4-report.md`: milestone reports; M4's ends with a summary of ch4 and the known gaps.
- `docs/ch5-report.md`: processes, waitpid and stride scheduling.
