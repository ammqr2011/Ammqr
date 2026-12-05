## Summary

<!-- Briefly describe what this PR adds, fixes, or improves. -->

## Affected Subsystems

- [ ] `hal/` (Audited OSTD Hardware Abstraction Layer)
- [ ] `kernel/` (`#![forbid(unsafe_code)]` Safe Framekernel Core)
- [ ] `libs/ammqr-core/` / `libs/ammqr-abi/` / `libs/atlas-web/` / `libs/ammqr-wasm/`
- [ ] `sdk/` / `packages/` / `xtask/`
- [ ] `web-ammqr-org/` (`ammqr.org` Web Platform & Release Notes)
- [ ] Documentation / CI / Git LFS

## Verification Checklist

- [ ] `cargo run -p xtask -- clippy` passes (`0 unsafe` in `kernel/src/`, `0` warnings across host, `x86_64`, `AArch64`)
- [ ] `cargo test --workspace` passes
- [ ] Dual-Arch QEMU (`x86_64` & `AArch64`) passes all 72/72 gates (if kernel/HAL touched)
- [ ] `web-ammqr-org`: `npx tsc --noEmit`, `npm run build`, and `node --check server/*.mjs` pass (if web touched)
- [ ] New files include `// SPDX-License-Identifier: GPL-3.0-only`
- [ ] Binary assets (> 250 KiB) are tracked via Git LFS (`.gitattributes`)
