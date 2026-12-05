// SPDX-License-Identifier: GPL-3.0-only

//! Architecture dispatch for `x86_64` and `aarch64`.

#[cfg(target_arch = "x86_64")]
pub mod x86_64;
#[cfg(target_arch = "x86_64")]
pub use x86_64::X86_64 as Current;

#[cfg(target_arch = "aarch64")]
pub mod aarch64;
#[cfg(target_arch = "aarch64")]
pub use aarch64::AArch64 as Current;
