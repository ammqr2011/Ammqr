// SPDX-License-Identifier: GPL-3.0-only

#![forbid(unsafe_code)]

//! Kernel diagnostics subsystem: structured lock-free logging, controlled
//! panic/crash dump, hardware-seeded ChaCha20 CSPRNG, and KASAN-lite assertions.

pub mod assert;
pub mod entropy;
pub mod kdebug;
pub mod logger;
pub mod oops;
pub mod panic;
pub mod trace;
