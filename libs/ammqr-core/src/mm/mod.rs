// SPDX-License-Identifier: GPL-3.0-only

//! Pure `#![no_std]` `#![forbid(unsafe_code)]` Aegis Memory Architecture (AMA)
//! algorithms shared between host unit tests and the bare-metal kernel.

pub mod buddy;
pub mod lz4;
pub mod mglru;
pub mod pressure;
pub mod vm;
