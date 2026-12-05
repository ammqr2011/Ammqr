# Contributing to Ammqr OS

Thank you for your interest in **Ammqr OS** (maintained by [**`ammqr2011`**](https://github.com/ammqr2011) at [`https://github.com/ammqr2011/Ammqr`](https://github.com/ammqr2011/Ammqr)). Please read [README.md](README.md) and [docs/adr/0001-kernel-architecture.md](docs/adr/0001-kernel-architecture.md) first: they explain the OSTD Framekernel architecture and invariants every change must uphold.

## Git LFS Setup

Binary media, self-hosted fonts, and the WebAssembly live runtime are stored using **Git LFS**. Run this once after cloning:

```bash
git lfs install
git lfs pull
```

## Contributor License Agreement

Ammqr OS is licensed under **GPL-3.0-only**. Before an external pull request can be merged, its author must agree to the Ammqr Contributor License Agreement (CLA) so the project owner (`ammqr2011`) can maintain consistent licensing across the repository while contributors keep copyright on their work. Issues, bug reports, hardware compatibility reports, and design discussions are always welcome.

## Rules for Every Change

- **English only** for code, comments, documentation, and commit messages.
- **`unsafe` only inside `hal/`**, with an explicit `// SAFETY:` invariant explaining why the block is sound. Every file under `kernel/src/` must keep `#![forbid(unsafe_code)]` (see [ADR 0001](docs/adr/0001-kernel-architecture.md)).
- **Both architectures:** kernel and HAL changes must compile and pass on both **`x86_64`** and **`ARM64 (AArch64)`**.
- **Always bootable & zero warnings:** before opening a Pull Request, verify:

  ```bash
  cargo run -p xtask -- clippy
  cargo run -p xtask -- test
  ```

- New source files must start with an SPDX license header:

  ```rust
  // SPDX-License-Identifier: GPL-3.0-only
  ```

## Pull Request & Commit Style

Use concise imperative commit titles (under 72 characters), e.g., `feat(vfs): add Ext2 indirect block write support`, and fill out `.github/PULL_REQUEST_TEMPLATE.md` when opening PRs against `main`.
