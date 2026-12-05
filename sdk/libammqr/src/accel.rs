// SPDX-License-Identifier: GPL-3.0-only

//! Ring-3 TensorHAL (`/dev/accel`) zero-copy DMA tensor acceleration API.
//!
//! Allocates physically contiguous shared pages via `SYS_ACCEL`, allowing Ring-3
//! programs to write tensors directly into pinned DMA memory and invoke kernel
//! NPU / AVX2 / SSE4.2 / ARM64 NEON execution with zero buffer copies.

use alloc::string::String;
use alloc::vec;

use crate::sys;

/// Supported TensorHAL element types.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DType {
    Int8 = 0,
    Fp16 = 1,
    Bf16 = 2,
    Fp32 = 3,
}

/// Operations supported on zero-copy DMA tensors.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Gemm = 1,
    Relu = 2,
    Gelu = 3,
    Softmax = 4,
    ReduceSum = 5,
    ReduceMax = 6,
}

/// Zero-copy pinned DMA buffer shared directly between Ring-3 and `/dev/accel`.
pub struct DmaBuffer {
    handle: u64,
    ptr: *mut u8,
    phys: u64,
    bytes: usize,
}

impl DmaBuffer {
    /// Allocates `pages` contiguous 4 KiB DMA frames mapped directly into this process.
    pub fn alloc(pages: usize) -> Option<Self> {
        let mut meta = [0u64; 3];
        let ret = sys::syscall3(sys::ACCEL, 1, pages as u64, meta.as_mut_ptr() as u64);
        if ret <= 0 || meta[1] == 0 {
            return None;
        }
        Some(Self {
            handle: meta[0],
            ptr: meta[1] as *mut u8,
            phys: meta[2],
            bytes: pages * 4096,
        })
    }

    pub fn handle(&self) -> u64 {
        self.handle
    }

    pub fn phys_addr(&self) -> u64 {
        self.phys
    }

    pub fn len(&self) -> usize {
        self.bytes
    }

    pub fn is_empty(&self) -> bool {
        self.bytes == 0
    }

    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: the kernel mapped `self.bytes` readable/writable bytes at `self.ptr`.
        unsafe { core::slice::from_raw_parts(self.ptr, self.bytes) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: `&mut self` grants exclusive access to the mapped DMA buffer.
        unsafe { core::slice::from_raw_parts_mut(self.ptr, self.bytes) }
    }

    pub fn as_f32_mut(&mut self) -> &mut [f32] {
        // SAFETY: `self.ptr` is 4096-byte page aligned (strictly > 4-byte f32 align).
        unsafe { core::slice::from_raw_parts_mut(self.ptr as *mut f32, self.bytes / 4) }
    }

    /// Submits a zero-copy TensorHAL job on this DMA buffer.
    /// Returns execution latency in microseconds on success.
    pub fn submit(&mut self, op: Op, dtype: DType, m: u32, n: u32, k: u32) -> Result<u64, i64> {
        let op_dtype = ((op as u64) << 8) | (dtype as u64);
        let dims = (((m as u64) & 0x3FF) << 20) | (((n as u64) & 0x3FF) << 10) | ((k as u64) & 0x3FF);
        let us = sys::syscall4(sys::ACCEL, 3, self.handle, op_dtype, dims);
        if us < 0 { Err(us) } else { Ok(us as u64) }
    }
}

impl Drop for DmaBuffer {
    fn drop(&mut self) {
        let _ = sys::syscall2(sys::ACCEL, 2, self.handle);
    }
}

/// Returns live `/dev/accel` backend and queue status as key=value text.
pub fn info() -> String {
    let mut buf = vec![0u8; 1024];
    let n = sys::syscall4(
        sys::ACCEL,
        0,
        0,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    );
    if n <= 0 {
        return String::from("backend=unavailable\n");
    }
    buf.truncate(n as usize);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Runs a zero-copy FP32 GEMM (`m x n x k`) via `/dev/accel` and returns latency in µs.
pub fn gemm_f32(m: usize, n: usize, k: usize, a: &[f32], b: &[f32], c: &mut [f32]) -> Result<u64, i64> {
    let total_elems = m * k + k * n + m * n;
    let pages = (total_elems * 4).div_ceil(4096).max(1);
    let mut buf = DmaBuffer::alloc(pages).ok_or(-12)?;
    {
        let f = buf.as_f32_mut();
        f[..m * k].copy_from_slice(&a[..m * k]);
        f[m * k..m * k + k * n].copy_from_slice(&b[..k * n]);
    }
    let us = buf.submit(Op::Gemm, DType::Fp32, m as u32, n as u32, k as u32)?;
    let f = buf.as_f32_mut();
    c[..m * n].copy_from_slice(&f[m * k + k * n..total_elems]);
    Ok(us)
}

/// Runs an in-place zero-copy FP32 activation (`ReLU` / `GELU` / `Softmax`).
pub fn vec_op_f32(op: Op, data: &mut [f32], cols: usize) -> Result<u64, i64> {
    let pages = (data.len() * 4).div_ceil(4096).max(1);
    let mut buf = DmaBuffer::alloc(pages).ok_or(-12)?;
    buf.as_f32_mut()[..data.len()].copy_from_slice(data);
    let us = buf.submit(op, DType::Fp32, data.len() as u32, cols as u32, 1)?;
    data.copy_from_slice(&buf.as_f32_mut()[..data.len()]);
    Ok(us)
}

/// Executes the built-in TensorHAL benchmark and returns peak MFLOPS.
pub fn bench() -> u64 {
    let r = sys::syscall1(sys::ACCEL, 5);
    if r < 0 { 0 } else { r as u64 }
}
