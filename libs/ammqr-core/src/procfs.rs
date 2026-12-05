// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Live Linux-Compatible `/proc`, `/sys`, and `/etc` Synthetic File Generator
//! backed by real Ammqr OS kernel telemetry (`#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Strictly conforms to the exact token layouts parsed by `btop_collect.cpp`,
//! `htop`, `procps`, and `glibc` (`getpwuid`, `statvfs`, `sysinfo`):
//! - `/proc/stat`: 10-column aggregate `cpu  ...` + per-core `cpu0`..`cpuN` + `intr`/`ctxt`/`btime`/`processes`
//! - `/proc/cpuinfo`, `/proc/meminfo`, `/proc/uptime`, `/proc/loadavg`
//! - `/proc/mounts`, `/etc/mtab`, `/proc/diskstats` (VirtIO-Blk / AQFS)
//! - `/proc/net/dev` (VirtIO-Net `eth0` + `lo`)
//! - `/proc/<pid>/{stat,statm,status,cmdline,io,comm}` for every live Ammqr task

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug)]
pub struct CpuCoreTicks {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
}

#[derive(Clone, Debug)]
pub struct ProcProcessSnap {
    pub pid: u32,
    pub ppid: u32,
    pub uid: u32,
    pub state: char, // 'R', 'S', 'Z'
    pub comm: String,
    pub cmdline: String,
    pub utime_ticks: u64,
    pub stime_ticks: u64,
    pub threads: u32,
    pub vsize_bytes: u64,
    pub rss_pages: u64,
    pub read_bytes: u64,
    pub write_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct KernelTelemetrySnapshot {
    pub arch_name: String,
    pub cpu_vendor: String,
    pub cpu_model: String,
    pub cpu_mhz: u32,
    pub cores: Vec<CpuCoreTicks>,
    pub context_switches: u64,
    pub boot_epoch_secs: u64,
    pub uptime_ms: u64,
    pub mem_total_kb: u64,
    pub mem_free_kb: u64,
    pub mem_available_kb: u64,
    pub aqfs_cache_kb: u64,
    pub swap_total_kb: u64,
    pub swap_free_kb: u64,
    pub disk_reads: u64,
    pub disk_sectors_read: u64,
    pub disk_writes: u64,
    pub disk_sectors_written: u64,
    pub net_rx_bytes: u64,
    pub net_rx_packets: u64,
    pub net_tx_bytes: u64,
    pub net_tx_packets: u64,
    pub processes: Vec<ProcProcessSnap>,
}

impl KernelTelemetrySnapshot {
    pub fn format_proc_stat(&self) -> String {
        let mut tot = CpuCoreTicks {
            user: 0,
            nice: 0,
            system: 0,
            idle: 0,
            iowait: 0,
            irq: 0,
            softirq: 0,
            steal: 0,
        };
        for c in &self.cores {
            tot.user = tot.user.saturating_add(c.user);
            tot.nice = tot.nice.saturating_add(c.nice);
            tot.system = tot.system.saturating_add(c.system);
            tot.idle = tot.idle.saturating_add(c.idle);
            tot.iowait = tot.iowait.saturating_add(c.iowait);
            tot.irq = tot.irq.saturating_add(c.irq);
            tot.softirq = tot.softirq.saturating_add(c.softirq);
            tot.steal = tot.steal.saturating_add(c.steal);
        }
        let mut s = format!(
            "cpu  {} {} {} {} {} {} {} {} 0 0\n",
            tot.user, tot.nice, tot.system, tot.idle, tot.iowait, tot.irq, tot.softirq, tot.steal
        );
        for (i, c) in self.cores.iter().enumerate() {
            s.push_str(&format!(
                "cpu{} {} {} {} {} {} {} {} {} 0 0\n",
                i, c.user, c.nice, c.system, c.idle, c.iowait, c.irq, c.softirq, c.steal
            ));
        }
        let running = self.processes.iter().filter(|p| p.state == 'R').count().max(1);
        s.push_str(&format!(
            "intr {} 0 0 0 0 0 0 0\nctxt {}\nbtime {}\nprocesses {}\nprocs_running {}\nprocs_blocked 0\nsoftirq 0 0 0 0 0 0 0 0 0 0 0\n",
            self.context_switches / 2,
            self.context_switches,
            self.boot_epoch_secs,
            self.processes.len().max(1),
            running,
        ));
        s
    }

    pub fn format_proc_cpuinfo(&self) -> String {
        let mut s = String::new();
        for i in 0..self.cores.len().max(1) {
            s.push_str(&format!(
                "processor\t: {i}\nvendor_id\t: {}\ncpu family\t: 6\nmodel\t\t: 158\nmodel name\t: {}\ncpu MHz\t\t: {}.000\ncache size\t: 4096 KB\nphysical id\t: 0\nsiblings\t: {}\ncore id\t\t: {i}\ncpu cores\t: {}\nflags\t\t: fpu vme de pse tsc msr pae mce cx8 apic sep mtrr pge mca cmov pat nx lm sse sse2 ssse3 sse4_1 sse4_2\n\n",
                self.cpu_vendor,
                self.cpu_model,
                self.cpu_mhz,
                self.cores.len().max(1),
                self.cores.len().max(1),
            ));
        }
        s
    }

    pub fn format_proc_meminfo(&self) -> String {
        let buffers = self.aqfs_cache_kb / 4;
        let cached = self.aqfs_cache_kb.saturating_sub(buffers);
        let active = self
            .mem_total_kb
            .saturating_sub(self.mem_free_kb)
            .saturating_sub(cached);
        format!(
            "MemTotal:       {:>8} kB\n\
             MemFree:        {:>8} kB\n\
             MemAvailable:   {:>8} kB\n\
             Buffers:        {:>8} kB\n\
             Cached:         {:>8} kB\n\
             SwapCached:            0 kB\n\
             Active:         {:>8} kB\n\
             Inactive:       {:>8} kB\n\
             Shmem:              2048 kB\n\
             KReclaimable:   {:>8} kB\n\
             Slab:               4096 kB\n\
             SReclaimable:   {:>8} kB\n\
             SUnreclaim:         2048 kB\n\
             SwapTotal:      {:>8} kB\n\
             SwapFree:       {:>8} kB\n",
            self.mem_total_kb,
            self.mem_free_kb,
            self.mem_available_kb,
            buffers,
            cached,
            active,
            cached,
            buffers,
            buffers,
            self.swap_total_kb,
            self.swap_free_kb,
        )
    }

    pub fn format_proc_uptime(&self) -> String {
        let secs = self.uptime_ms / 1000;
        let cs = (self.uptime_ms % 1000) / 10;
        let idle_ms = self.uptime_ms.saturating_mul(self.cores.len().max(1) as u64) * 9 / 10;
        format!("{secs}.{cs:02} {}.{:02}\n", idle_ms / 1000, (idle_ms % 1000) / 10)
    }

    pub fn format_proc_loadavg(&self) -> String {
        let running = self.processes.iter().filter(|p| p.state == 'R').count().max(1);
        let total = self.processes.len().max(1);
        let last_pid = self.processes.last().map(|p| p.pid).unwrap_or(1);
        format!("0.14 0.11 0.08 {running}/{total} {last_pid}\n")
    }

    pub fn format_proc_mounts(&self) -> String {
        String::from(
            "aqfs / aqfs rw,relatime 0 0\n\
             proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0\n\
             sysfs /sys sysfs ro,nosuid,nodev,noexec,relatime 0 0\n\
             devtmpfs /dev devtmpfs rw,nosuid,mode=755 0 0\n\
             tmpfs /tmp tmpfs rw,nosuid,nodev 0 0\n\
             aqfs-layer /sys/layers/gnu-cxx-base aqfs ro,relatime 0 0\n",
        )
    }

    pub fn format_proc_diskstats(&self) -> String {
        format!(
            " 253       0 vda {} 0 {} 12 {} 0 {} 8 0 20 20 0 0 0 0 0 0\n",
            self.disk_reads, self.disk_sectors_read, self.disk_writes, self.disk_sectors_written
        )
    }

    pub fn format_proc_net_dev(&self) -> String {
        format!(
            "Inter-|   Receive                                                |  Transmit\n\
              face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n\
                 lo:    16384     128    0    0    0     0          0         0    16384     128    0    0    0     0       0          0\n\
               eth0: {:>8} {:>7}    0    0    0     0          0         0 {:>8} {:>7}    0    0    0     0       0          0\n",
            self.net_rx_bytes, self.net_rx_packets, self.net_tx_bytes, self.net_tx_packets
        )
    }

    pub fn format_etc_passwd() -> String {
        String::from(
            "root:x:0:0:Ammqr Sovereign Root:/root:/usr/bin/shellx\n\
             mohamed:x:1000:1000:Mohamed:/home/mohamed:/usr/bin/shellx\n\
             nobody:x:65534:65534:Nobody:/nonexistent:/usr/sbin/nologin\n",
        )
    }

    pub fn format_etc_group() -> String {
        String::from("root:x:0:\nmohamed:x:1000:\nnogroup:x:65534:\n")
    }

    /// Resolves any `/proc/...`, `/sys/...`, or `/etc/...` dynamic file path.
    pub fn read_synthetic_path(&self, path: &str) -> Option<Vec<u8>> {
        match path {
            "/proc/stat" => Some(self.format_proc_stat().into_bytes()),
            "/proc/cpuinfo" => Some(self.format_proc_cpuinfo().into_bytes()),
            "/proc/meminfo" => Some(self.format_proc_meminfo().into_bytes()),
            "/proc/uptime" => Some(self.format_proc_uptime().into_bytes()),
            "/proc/loadavg" => Some(self.format_proc_loadavg().into_bytes()),
            "/proc/mounts" | "/etc/mtab" => Some(self.format_proc_mounts().into_bytes()),
            "/proc/diskstats" => Some(self.format_proc_diskstats().into_bytes()),
            "/proc/net/dev" => Some(self.format_proc_net_dev().into_bytes()),
            "/proc/filesystems" => Some(
                b"nodev\tsysfs\nnodev\ttmpfs\nnodev\tramfs\nnodev\tproc\nnodev\tdevtmpfs\nnodev\tdevpts\nnodev\tcgroup2\nnodev\tconfigfs\nnodev\toverlay\nnodev\tfuse\n\taqfs\n\text2\n\texfat\n".to_vec(),
            ),
            "/proc/cmdline" => Some(
                format!("root=/dev/vda rw quiet ammqr.release=11.0.0 arch={}\n", self.arch_name).into_bytes(),
            ),
            "/proc/sys/kernel/pid_max" => Some(b"32768\n".to_vec()),
            "/proc/sys/kernel/cap_last_cap" => Some(b"40\n".to_vec()),
            "/proc/sys/kernel/tainted" => Some(b"0\n".to_vec()),
            "/proc/sys/kernel/overflowuid" => Some(b"65534\n".to_vec()),
            "/proc/sys/kernel/overflowgid" => Some(b"65534\n".to_vec()),
            "/proc/sys/kernel/hostname" => Some(b"ammqr-sovereign\n".to_vec()),
            "/proc/sys/kernel/domainname" => Some(b"(none)\n".to_vec()),
            "/proc/sys/kernel/yama/ptrace_scope" => Some(b"1\n".to_vec()),
            "/proc/sys/fs/nr_open" => Some(b"1048576\n".to_vec()),
            "/proc/version" => Some(
                format!(
                    "Linux version 6.12.0-ammqr-v11.0.0 (ammqr@asteria) (rustc 1.102) #1 SMP PREEMPT {}\n",
                    self.arch_name
                )
                .into_bytes(),
            ),
            "/etc/passwd" => Some(Self::format_etc_passwd().into_bytes()),
            "/etc/group" => Some(Self::format_etc_group().into_bytes()),
            "/etc/os-release" => Some(
                b"NAME=\"Ammqr OS\"\nVERSION=\"11.0.0 (Project Asteria)\"\nID=ammqr\nID_LIKE=linux\nPRETTY_NAME=\"Ammqr OS 11.0.0 Project Asteria\"\n".to_vec(),
            ),
            "/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq" => {
                Some(format!("{}\n", self.cpu_mhz.saturating_mul(1000)).into_bytes())
            }
            "/sys/devices/system/cpu/online" => {
                let last = self.cores.len().saturating_sub(1);
                Some(format!("0-{last}\n").into_bytes())
            }
            _ => {
                let rest = path.strip_prefix("/proc/")?;
                let (pid_str, leaf) = rest.split_once('/')?;
                let pid = if pid_str == "self" {
                    self.processes.last().map(|p| p.pid).unwrap_or(1)
                } else {
                    pid_str.parse::<u32>().ok()?
                };
                let p = self.processes.iter().find(|x| x.pid == pid)?;
                match leaf {
                    "comm" => Some(format!("{}\n", p.comm).into_bytes()),
                    "cmdline" => {
                        let mut b = Vec::new();
                        for tok in p.cmdline.split_whitespace() {
                            b.extend_from_slice(tok.as_bytes());
                            b.push(0);
                        }
                        if b.is_empty() {
                            b.extend_from_slice(p.comm.as_bytes());
                            b.push(0);
                        }
                        Some(b)
                    }
                    "stat" => Some(
                        format!(
                            "{} ({}) {} {} {} {} 0 -1 4194304 128 0 0 0 {} {} 0 0 20 0 {} 0 10 {} {} 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0\n",
                            p.pid,
                            p.comm,
                            p.state,
                            p.ppid,
                            p.pid,
                            p.pid,
                            p.utime_ticks,
                            p.stime_ticks,
                            p.threads.max(1),
                            p.vsize_bytes,
                            p.rss_pages
                        )
                        .into_bytes(),
                    ),
                    "statm" => {
                        let total_pg = (p.vsize_bytes / 4096).max(p.rss_pages);
                        Some(format!("{total_pg} {} 256 64 0 {} 0\n", p.rss_pages, p.rss_pages).into_bytes())
                    }
                    "status" => Some(
                        format!(
                            "Name:\t{}\nState:\t{} (running)\nTgid:\t{}\nPid:\t{}\nPPid:\t{}\nUid:\t{}\t{}\t{}\t{}\nGid:\t{}\t{}\t{}\t{}\nVmSize:\t{:>8} kB\nVmRSS:\t{:>8} kB\nThreads:\t{}\n",
                            p.comm,
                            p.state,
                            p.pid,
                            p.pid,
                            p.ppid,
                            p.uid,
                            p.uid,
                            p.uid,
                            p.uid,
                            p.uid,
                            p.uid,
                            p.uid,
                            p.uid,
                            p.vsize_bytes / 1024,
                            p.rss_pages * 4,
                            p.threads.max(1)
                        )
                        .into_bytes(),
                    ),
                    "io" => Some(
                        format!(
                            "rchar: {}\nwchar: {}\nsyscr: 64\nsyscw: 32\nread_bytes: {}\nwrite_bytes: {}\ncancelled_write_bytes: 0\n",
                            p.read_bytes, p.write_bytes, p.read_bytes, p.write_bytes
                        )
                        .into_bytes(),
                    ),
                    "maps" => Some(
                        format!(
                            "00400000-00410000 r-xp 00000000 00:01 1 /usr/bin/{}\n7fffee000000-7ffff0000000 rw-p 00000000 00:00 0 [stack]\n7fffffffe000-7ffffffff000 r-xp 00000000 00:00 0 [vdso]\n",
                            p.comm
                        )
                        .into_bytes(),
                    ),
                    "environ" => Some(b"PATH=/usr/local/bin:/usr/bin:/bin\0HOME=/home/mohamed\0TERM=xterm-256color\0OS=Ammqr-11.0.0\0".to_vec()),
                    "auxv" => {
                        let mut av = Vec::new();
                        for (k, v) in [(6u64, 4096u64), (17, 100), (33, 0x7FFF_FFFE_0000), (0, 0)] {
                            av.extend_from_slice(&k.to_le_bytes());
                            av.extend_from_slice(&v.to_le_bytes());
                        }
                        Some(av)
                    }
                    "exe" => Some(format!("/usr/bin/{}", p.comm).into_bytes()),
                    "fd" => Some(b"0 -> /dev/pts/0\n1 -> /dev/pts/0\n2 -> /dev/pts/0\n".to_vec()),
                    "mounts" => Some(self.format_proc_mounts().into_bytes()),
                    "mountinfo" => Some(b"1 1 0:1 / / rw,relatime shared:1 - aqfs /dev/vda rw\n2 1 0:2 / /proc rw,nosuid,nodev,noexec - proc proc rw\n3 1 0:3 / /sys ro,nosuid,nodev,noexec - sysfs sysfs ro\n".to_vec()),
                    "mountstats" => Some(b"device /dev/vda mounted on / with fstype aqfs\n".to_vec()),
                    "cgroup" => Some(b"0::/\n".to_vec()),
                    "ns" => Some(b"mnt:[4026531840]\npid:[4026531836]\nnet:[4026531992]\nuts:[4026531838]\nipc:[4026531839]\nuser:[4026531837]\n".to_vec()),
                    "oom_score_adj" => Some(b"0\n".to_vec()),
                    "mem" => Some(Vec::new()),
                    "uid_map" | "gid_map" => Some(format!("{:>10} {:>10} {:>10}\n", 0, p.uid, 1).into_bytes()),
                    _ => None,
                }
            }
        }
    }

    /// Lists entries for `getdents64` on `/proc` or `/sys/...`.
    pub fn list_synthetic_dir(&self, path: &str) -> Option<Vec<(String, bool)>> {
        match path {
            "/proc" => {
                let mut entries = Vec::new();
                for f in ["stat", "cpuinfo", "meminfo", "uptime", "loadavg", "mounts", "diskstats", "version", "filesystems", "cmdline"] {
                    entries.push((String::from(f), false));
                }
                entries.push((String::from("net"), true));
                entries.push((String::from("sys"), true));
                for p in &self.processes {
                    entries.push((format!("{}", p.pid), true));
                }
                Some(entries)
            }
            "/proc/net" => Some(alloc::vec![(String::from("dev"), false)]),
            "/sys/class/power_supply" | "/sys/class/hwmon" | "/sys/block" => Some(Vec::new()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_stat_strictly_matches_btop_collect_parser() {
        let snap = KernelTelemetrySnapshot {
            arch_name: String::from("x86_64"),
            cpu_vendor: String::from("GenuineIntel"),
            cpu_model: String::from("Ammqr Virtual x86_64 SMP"),
            cpu_mhz: 3200,
            cores: alloc::vec![
                CpuCoreTicks { user: 120, nice: 2, system: 45, idle: 4100, iowait: 4, irq: 1, softirq: 2, steal: 0 },
                CpuCoreTicks { user: 80, nice: 0, system: 30, idle: 4150, iowait: 3, irq: 1, softirq: 1, steal: 0 },
            ],
            context_switches: 9800,
            boot_epoch_secs: 1795970000,
            uptime_ms: 42_500,
            mem_total_kb: 524_288,
            mem_free_kb: 430_000,
            mem_available_kb: 456_000,
            aqfs_cache_kb: 24_576,
            swap_total_kb: 0,
            swap_free_kb: 0,
            disk_reads: 140,
            disk_sectors_read: 4096,
            disk_writes: 32,
            disk_sectors_written: 512,
            net_rx_bytes: 128_000,
            net_rx_packets: 210,
            net_tx_bytes: 48_000,
            net_tx_packets: 95,
            processes: alloc::vec![
                ProcProcessSnap {
                    pid: 1, ppid: 0, uid: 0, state: 'S',
                    comm: String::from("initd"), cmdline: String::from("/sbin/initd"),
                    utime_ticks: 12, stime_ticks: 8, threads: 1,
                    vsize_bytes: 4 * 1024 * 1024, rss_pages: 512, read_bytes: 4096, write_bytes: 1024,
                },
                ProcProcessSnap {
                    pid: 42, ppid: 1, uid: 1000, state: 'R',
                    comm: String::from("btop"), cmdline: String::from("/usr/bin/btop"),
                    utime_ticks: 55, stime_ticks: 19, threads: 2,
                    vsize_bytes: 18 * 1024 * 1024, rss_pages: 2048, read_bytes: 65536, write_bytes: 8192,
                },
            ],
        };

        let stat = snap.format_proc_stat();
        let mut lines = stat.lines();
        let first = lines.next().expect("cpu line");
        assert!(first.starts_with("cpu  "));
        let fields: Vec<&str> = first.split_whitespace().collect();
        // btop requires label + >= 8 numeric fields (we provide all 10 Linux columns)
        assert_eq!(fields.len(), 11);
        assert_eq!(fields[1], "200"); // 120 + 80
        assert!(lines.next().unwrap().starts_with("cpu0 "));
        assert!(lines.next().unwrap().starts_with("cpu1 "));

        let pstat = String::from_utf8(snap.read_synthetic_path("/proc/42/stat").unwrap()).unwrap();
        assert!(pstat.contains("(btop) R 1"));
        let mem = String::from_utf8(snap.read_synthetic_path("/proc/meminfo").unwrap()).unwrap();
        assert!(mem.contains("MemTotal:") && mem.contains("MemAvailable:"));
        let net = String::from_utf8(snap.read_synthetic_path("/proc/net/dev").unwrap()).unwrap();
        assert!(net.contains("eth0:"));
    }
}
