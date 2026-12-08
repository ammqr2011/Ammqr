// SPDX-License-Identifier: GPL-3.0-only

//! Files on the Ammqr VFS (AQFS on disk, RAM /tmp, /proc).

use alloc::string::String;
use alloc::vec::Vec;

use crate::sys;

/// A system call error code (negative errno-style value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error(pub i64);

fn check(r: i64) -> Result<u64, Error> {
    if r < 0 { Err(Error(r)) } else { Ok(r as u64) }
}

pub struct File {
    fd: u64,
}

impl File {
    pub fn open(path: &str) -> Result<File, Error> {
        check(sys::syscall3(
            sys::OPEN,
            path.as_ptr() as u64,
            path.len() as u64,
            0,
        ))
        .map(|fd| File { fd })
    }

    /// Creates or truncates a file for writing.
    pub fn create(path: &str) -> Result<File, Error> {
        check(sys::syscall3(
            sys::OPEN,
            path.as_ptr() as u64,
            path.len() as u64,
            1,
        ))
        .map(|fd| File { fd })
    }

    /// Opens a file for appending.
    pub fn append(path: &str) -> Result<File, Error> {
        check(sys::syscall3(
            sys::OPEN,
            path.as_ptr() as u64,
            path.len() as u64,
            2,
        ))
        .map(|fd| File { fd })
    }

    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        check(sys::read(self.fd, buf)).map(|n| n as usize)
    }

    pub fn write(&mut self, data: &[u8]) -> Result<usize, Error> {
        check(sys::write(self.fd, data)).map(|n| n as usize)
    }

    /// Writes the entire slice, retrying on partial writes until complete.
    pub fn write_all(&mut self, mut data: &[u8]) -> Result<(), Error> {
        while !data.is_empty() {
            let n = self.write(data)?;
            if n == 0 {
                return Err(Error(-5)); // -EIO on zero-progress write
            }
            data = &data[n.min(data.len())..];
        }
        Ok(())
    }

    pub fn read_to_end(&mut self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = self.read(&mut buf)?;
            if n == 0 {
                return Ok(out);
            }
            out.extend_from_slice(&buf[..n]);
        }
    }
}

impl Drop for File {
    fn drop(&mut self) {
        sys::syscall1(sys::CLOSE, self.fd);
    }
}

pub fn read(path: &str) -> Result<Vec<u8>, Error> {
    File::open(path)?.read_to_end()
}

pub fn read_to_string(path: &str) -> Result<String, Error> {
    read(path).map(|d| String::from_utf8_lossy(&d).into_owned())
}

pub fn write(path: &str, data: &[u8]) -> Result<(), Error> {
    File::create(path)?.write_all(data)
}

/// Names in a directory; directories end with `/`.
pub fn list(path: &str) -> Result<Vec<String>, Error> {
    let mut buf = alloc::vec![0u8; 16 * 1024];
    let n = check(sys::syscall4(
        sys::LIST_DIR,
        path.as_ptr() as u64,
        path.len() as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ))? as usize;
    buf.truncate(n);
    Ok(String::from_utf8_lossy(&buf)
        .lines()
        .map(String::from)
        .collect())
}
