// SPDX-License-Identifier: GPL-3.0-only

//! hello: a console program that exercises the Ammqr system calls from ring 3.

#![no_std]
#![no_main]

use libammqr::prelude::*;
use libammqr::{fs, time};

libammqr::main!(main);

fn main(args: &str) -> i32 {
    let info = libammqr::sysinfo();
    println!("Hello from ring 3! I am hello, pid {}.", libammqr::pid());
    if !args.is_empty() {
        println!("Arguments: {args}");
    }
    println!(
        "System: up {} ms, {} tasks, {} MiB of {} MiB RAM free",
        info.uptime_ms,
        info.tasks,
        info.memory_free >> 20,
        info.memory_total >> 20
    );

    // Memory from the kernel through the global allocator.
    let numbers: Vec<u64> = (1..=10_000).collect();
    let sum: u64 = numbers.iter().sum();
    println!("Heap works: the sum of 1..=10000 is {sum}");

    // Files.
    match fs::read_to_string("/etc/os-release") {
        Ok(text) => println!("os-release: {}", text.lines().next().unwrap_or("")),
        Err(e) => println!("could not read /etc/os-release: {e:?}"),
    }
    match fs::list("/apps") {
        Ok(names) => println!("Installed apps: {}", names.join(" ")),
        Err(e) => println!("could not list /apps: {e:?}"),
    }
    let note = format!(
        "written by a ring 3 program (pid {}) at {} ms\n",
        libammqr::pid(),
        time::uptime_ms()
    );
    match fs::write("/home/user/ring3.txt", note.as_bytes()) {
        Ok(()) => println!("Wrote /home/user/ring3.txt"),
        Err(e) => println!("could not write: {e:?}"),
    }

    // Kernel memory is not reachable: reading /proc goes through the kernel instead.
    if let Ok(v) = fs::read_to_string("/proc/version") {
        print!("Kernel says: {v}");
    }

    if args == "ask" {
        print!("What is your name? ");
        let name = libammqr::io::read_line();
        println!("Nice to meet you, {name}!");
    }
    println!("Goodbye.");
    0
}
