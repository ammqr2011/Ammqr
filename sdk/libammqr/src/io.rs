// SPDX-License-Identifier: GPL-3.0-only

//! Standard output, error and input.

use alloc::string::String;
use core::fmt::{self, Write};

use crate::sys;

struct Fd(u64);

impl Write for Fd {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if sys::write(self.0, s.as_bytes()) < 0 {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

#[doc(hidden)]
pub fn _print(fd: u64, args: fmt::Arguments) {
    let _ = Fd(fd).write_fmt(args);
}

#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => ($crate::io::_print(1, format_args!($($arg)*)));
}

#[macro_export]
macro_rules! println {
    () => ($crate::print!("\n"));
    ($($arg:tt)*) => ($crate::io::_print(1, format_args!("{}\n", format_args!($($arg)*))));
}

#[macro_export]
macro_rules! eprintln {
    ($($arg:tt)*) => ($crate::io::_print(2, format_args!("{}\n", format_args!($($arg)*))));
}

/// Reads one byte of keyboard input (blocks until a key arrives).
pub fn read_byte() -> u8 {
    let mut b = [0u8; 1];
    loop {
        if sys::read(0, &mut b) == 1 {
            return b[0];
        }
    }
}

/// Reads a line, echoing what is typed and handling Backspace.
pub fn read_line() -> String {
    let mut line = String::new();
    loop {
        match read_byte() {
            b'\n' | b'\r' => {
                print!("\n");
                return line;
            }
            0x08 | 0x7f => {
                if line.pop().is_some() {
                    print!("\x08 \x08");
                }
            }
            b @ 0x20..=0x7e => {
                line.push(b as char);
                print!("{}", b as char);
            }
            _ => {}
        }
    }
}
