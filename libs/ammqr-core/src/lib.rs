// SPDX-License-Identifier: GPL-3.0-only

//! Pure `#![no_std]` `#![forbid(unsafe_code)]` kernel algorithms for Ammqr OS v2.
//!
//! Because this crate has zero hardware dependencies, every core algorithm
//! (Lockdep, Lock-Free SPSC Ring, Hierarchical Timer Wheel, Timer Coalescer,
//! Trace Histogram, and later AMA Buddy/Slab/MGLRU/LZ4/HandleTable) is
//! exhaustively verified on host + Miri AND compiled straight into `ammqr-kernel`
//! for both `x86_64` and `AArch64`.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub extern crate atlas_web;

pub mod accounts;
pub mod alchemy;
pub mod ammqr_mesh;
pub mod amwin;
pub mod app_bundle;
pub mod apps_core;
pub mod aqc;
pub mod aqfs_disk;
pub mod aqring_zram;
pub mod archive_studio;
pub mod atlas_browser_state;
pub mod atlas_engine;
pub mod atlas_js;
pub mod atlas_media;
pub mod atlas_net;
pub mod baremetal_io;
pub mod cgroup_ns;
pub mod commpage;
pub mod compat;
pub mod converter;
pub mod cortex;
pub mod crisis_display_hw;
pub mod crisis_net_ux;
pub mod crypto;
pub mod crypto_ec;
pub mod desktop_ux;
pub mod dev_tty_drm;
pub mod display_laptop;
pub mod dock_physics;
pub mod eac_attest;
pub mod ecosystem;
pub mod files_engine;
pub mod framekernel_sched;
pub mod fs_exfat;
pub mod fs_ext2;
pub mod fs_fuse_cpio;
pub mod fs_overlay;
pub mod fs_sys_config;
pub mod gfx_canvas;
pub mod ssh_netfs;
pub mod gpu_nvidia;
pub mod http;
pub mod hw_platform;
pub mod hw_security;
pub mod installer;
pub mod io_services;
pub mod ioregistry;
pub mod ipc;
pub mod kdebug_corpse;
pub mod kqueue;
pub mod ledger_jetsam;
pub mod linux_abi;
pub mod linux_compat_v2;
pub mod lockdep;
pub mod macf_amfi;
pub mod mach_ipc;
pub mod media_hv;
pub mod mm;
pub mod msi_cfb;
pub mod net_ipv6_skywalk;
pub mod net_unix_nl;
pub mod net_vsock;
pub mod netstack;
pub mod nex;
pub mod objects;
pub mod oracle_ai;
pub mod ostd_sync;
pub mod packages;
pub mod pe_loader;
pub mod periph_net;
pub mod phoenix_aqprobe;
pub mod praetorium_hw;
pub mod prism3d;
pub mod prism_daily;
pub mod proc_job_ipc;
pub mod procfs;
pub mod resilience;
pub mod ring;
pub mod sched;
pub mod sched_classes;
pub mod sched_clutch;
pub mod scheme;
pub mod sec_lsm;
pub mod security_shield;
pub mod services;
pub mod shell_tools;
pub mod storage;
pub mod storage_comfort;
pub mod terminal_aqsh;
pub mod timer_wheel;
pub mod tls13;
pub mod trace;
pub mod turnstile;
pub mod ubc_fsevents;
pub mod ui_i18n;
pub mod vdso;
pub mod vector_font;
pub mod vfs;
pub mod vfs_asteria;
pub mod vm_compressor;
pub mod vm_hypervisor;
pub mod vm_vmar;
pub mod vt100;
pub mod wayland;
pub mod win32_subsystem;
pub mod win_installer;
pub mod wine_wayland;
pub mod x509_verify;
pub mod xarray;
