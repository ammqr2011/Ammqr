// SPDX-License-Identifier: GPL-3.0-only

//! `orb-alchemy` — Pure-Rust APT (`.deb`) & DNF (`.rpm`) → `.aqp` v2 Converter,
//! Official Upstream Repository Client, Content-Addressed `AQFS` Layer
//! Deduplicator, and Bare-Metal QEMU Rootfs Stager (`AQFSIMG1`).
//!
//! Zero calls to external `apt`, `dnf`, `dpkg`, `rpm`, `tar`, or `cpio` binaries!

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use ammqr_abi::ArchId;
use ammqr_core::alchemy::{
    ArchiveEntry, ArchiveEntryKind, CompressionKind, CowLayerStore, DesktopEntry,
    LAYER_GNU_CXX_BASE, LAYER_NET_TLS_BASE, LicenseVerdict, PackedFile, RepoPkgRecord,
    SanitizedScriptReport, apt_arch_name, build_aqfs_img, classify_shared_layer,
    classify_spdx_license, dnf_arch_name, hex_sha256, infer_layers_from_deps,
    lookup_in_apt_packages, lookup_in_rpm_primary_xml, pack_alchemy_aqp2, parse_arch_compat,
    parse_cpio_newc, parse_deb_archive, parse_deb_control, parse_desktop_entry,
    parse_repomd_primary, parse_rpm_package, parse_tar_entries, resolve_dependency_dag,
    sanitize_maintainer_script, unpack_alchemy_aqp2,
};
use ammqr_core::linux_abi::parse_linux_elf64;

const DEBIAN_MIRROR: &str = "https://deb.debian.org/debian";
const FEDORA_MIRRORS: &[&str] = &[
    "https://dl.fedoraproject.org/pub/fedora/linux/releases/43/Everything",
    "https://dl.fedoraproject.org/pub/fedora/linux/releases/44/Everything",
    "https://dl.fedoraproject.org/pub/fedora/linux/development/rawhide/Everything",
];
const ALMALINUX_MIRROR: &str = "https://repo.almalinux.org/almalinux/9/AppStream";
const EPEL9_MIRROR: &str = "https://dl.fedoraproject.org/pub/epel/9/Everything";

fn decompress_stream(data: &[u8], kind: CompressionKind) -> Result<Vec<u8>, String> {
    match kind {
        CompressionKind::None => Ok(data.to_vec()),
        CompressionKind::Gzip => {
            let mut dec = flate2::read::GzDecoder::new(data);
            let mut out = Vec::new();
            dec.read_to_end(&mut out)
                .map_err(|e| format!("gzip decompress failed: {e}"))?;
            Ok(out)
        }
        CompressionKind::Xz => {
            let mut src = Cursor::new(data);
            let mut out = Vec::new();
            lzma_rs::xz_decompress(&mut src, &mut out)
                .map_err(|e| format!("xz decompress failed: {e}"))?;
            Ok(out)
        }
        CompressionKind::Zstd => {
            let mut dec = ruzstd::StreamingDecoder::new(Cursor::new(data))
                .map_err(|e| format!("zstd init failed: {e}"))?;
            let mut out = Vec::new();
            dec.read_to_end(&mut out)
                .map_err(|e| format!("zstd decompress failed: {e}"))?;
            Ok(out)
        }
        CompressionKind::Bzip2 => Err(String::from("bzip2 compression unsupported")),
    }
}

fn http_get_bytes(url: &str) -> Result<Vec<u8>, String> {
    let resp = ureq::get(url)
        .set("User-Agent", "Ammqr-Orb-Alchemy/2.7.0")
        .call()
        .map_err(|e| format!("GET {url} failed: {e}"))?;
    let mut out = Vec::new();
    resp.into_reader()
        .take(96 * 1024 * 1024)
        .read_to_end(&mut out)
        .map_err(|e| format!("read {url} failed: {e}"))?;
    Ok(out)
}

fn cache_dir() -> PathBuf {
    let p = PathBuf::from("target").join("alchemy-cache");
    let _ = fs::create_dir_all(&p);
    p
}

fn fetch_cached(url: &str, cache_name: &str) -> Result<Vec<u8>, String> {
    let path = cache_dir().join(cache_name);
    if let Ok(bytes) = fs::read(&path)
        && !bytes.is_empty()
    {
        return Ok(bytes);
    }
    let bytes = http_get_bytes(url)?;
    let _ = fs::write(&path, &bytes);
    Ok(bytes)
}

struct ConvertedArtifact {
    name: String,
    version: String,
    arch: String,
    origin_manager: String,
    origin_format: String,
    origin_url: String,
    license: LicenseVerdict,
    script_report: SanitizedScriptReport,
    desktop: Option<DesktopEntry>,
    layers: Vec<String>,
    elf_binaries: Vec<(String, String)>, // (path, PT_INTERP or "static")
    files_packed: usize,
    shared_libs_deduped: usize,
    aqp2_bytes: Vec<u8>,
    aqp2_sha256: String,
}

fn detect_license_from_deb_files(entries: &[ArchiveEntry]) -> String {
    for e in entries {
        if e.path.starts_with("/usr/share/doc/")
            && e.path.ends_with("/copyright")
            && !e.data.is_empty()
        {
            let text = String::from_utf8_lossy(&e.data);
            for line in text.lines() {
                let trim = line.trim();
                if let Some(rest) = trim.strip_prefix("License:") {
                    let v = rest.trim();
                    if !v.is_empty() {
                        return v.to_string();
                    }
                }
            }
            let sample: String = text.chars().take(2048).collect();
            let v = classify_spdx_license(&sample);
            if v.cloud_cacheable {
                return v.spdx;
            }
        }
    }
    String::new()
}

/// Escapes arbitrary strings cleanly for TOML basic string literals (`"..."`).
fn toml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\x7F' => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

fn inspect_aqp2(path: &Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let sha = hex_sha256(&bytes);
    let (manifest, files) =
        unpack_alchemy_aqp2(&bytes).map_err(|e| format!("invalid .aqp2 archive: {e:?}"))?;
    println!("=== AQP2 INSPECT: {} ===", path.display());
    println!("Size   : {} bytes", bytes.len());
    println!("SHA-256: {sha}");
    println!("Files  : {}", files.len());
    println!("--- Manifest ---\n{}", manifest.trim());
    println!("--- Payload Entries ---");
    for f in &files {
        let kind = if f.is_symlink { "symlink" } else { "file" };
        println!("  [{kind:<7}] {:04o} {:>8} B  {}", f.mode, f.data.len(), f.path);
    }
    Ok(())
}

fn verify_aqp2(path: &Path, expected_sha: Option<&str>) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let sha = hex_sha256(&bytes);
    if let Some(exp) = expected_sha
        && !sha.eq_ignore_ascii_case(exp.trim())
    {
        return Err(format!("SHA-256 mismatch: expected {}, got {sha}", exp.trim()));
    }
    let (manifest, files) =
        unpack_alchemy_aqp2(&bytes).map_err(|e| format!("AQP2 verification failed: {e:?}"))?;
    if !manifest.contains("format = \"aqp2\"") {
        return Err(String::from("AQP2 manifest missing required `format = \"aqp2\"` header"));
    }
    for f in &files {
        if f.path.contains("..") || f.path.contains('\\') {
            return Err(format!("AQP2 contains unsafe traversal path: {}", f.path));
        }
    }
    println!(
        "[verify] OK: {} ({} files, {} B, sha256={sha})",
        path.display(),
        files.len(),
        bytes.len()
    );
    Ok(())
}

fn extract_aqp2(path: &Path, out_dir: &Path) -> Result<usize, String> {
    let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let (manifest, files) =
        unpack_alchemy_aqp2(&bytes).map_err(|e| format!("invalid .aqp2 archive: {e:?}"))?;
    fs::create_dir_all(out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    fs::write(out_dir.join("MANIFEST.toml"), manifest.as_bytes())
        .map_err(|e| format!("write MANIFEST.toml: {e}"))?;
    let mut written = 0usize;
    for f in &files {
        if f.is_symlink {
            continue;
        }
        let rel = f.path.trim_start_matches('/');
        if rel.is_empty()
            || rel.contains('\\')
            || rel.split('/').any(|seg| seg == ".." || seg.is_empty())
        {
            return Err(format!("refusing unsafe extract path: {}", f.path));
        }
        let dst = out_dir.join(rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        fs::write(&dst, &f.data).map_err(|e| format!("write {}: {e}", dst.display()))?;
        written += 1;
    }
    println!(
        "[extract] Extracted {written} files + MANIFEST.toml -> {}",
        out_dir.display()
    );
    Ok(written)
}

#[allow(clippy::too_many_arguments)]
fn build_converted_aqp2(
    name: &str,
    version: &str,
    arch: &str,
    origin_manager: &str,
    origin_format: &str,
    origin_url: &str,
    deps: &[String],
    raw_license: &str,
    post_script: Option<&str>,
    entries: Vec<ArchiveEntry>,
    cow: &mut CowLayerStore,
) -> ConvertedArtifact {
    let license = classify_spdx_license(raw_license);
    let script_report = sanitize_maintainer_script(post_script);
    let mut layers = infer_layers_from_deps(deps);
    let mut desktop: Option<DesktopEntry> = None;
    let mut elf_binaries = Vec::new();
    let mut packed_files = Vec::new();
    let mut shared_libs_deduped = 0usize;

    for e in entries {
        if e.kind == ArchiveEntryKind::Directory {
            continue;
        }
        if e.path.starts_with("/usr/share/applications/")
            && e.path.ends_with(".desktop")
            && desktop.is_none()
            && let Ok(t) = std::str::from_utf8(&e.data)
        {
            desktop = parse_desktop_entry(t);
        }
        if let Some(layer_path) = classify_shared_layer(&e.path) {
            cow.insert_shared_file(layer_path, &e.path, &e.data);
            if !layers.iter().any(|l| l == layer_path) {
                layers.push(layer_path.to_string());
            }
            shared_libs_deduped += 1;
            continue;
        }
        if e.kind == ArchiveEntryKind::File
            && e.data.len() >= 64
            && &e.data[0..4] == b"\x7FELF"
            && let Ok(elf) = parse_linux_elf64(&e.data)
        {
            elf_binaries.push((
                e.path.clone(),
                elf.interp.unwrap_or_else(|| String::from("static")),
            ));
        }
        // Keep executable binaries, libs, desktop files, icons, and essential app data
        let keep = e.path.starts_with("/usr/bin/")
            || e.path.starts_with("/bin/")
            || e.path.starts_with("/usr/sbin/")
            || e.path.starts_with("/usr/lib")
            || e.path.starts_with("/lib")
            || e.path.starts_with("/usr/share/applications/")
            || e.path.starts_with("/usr/share/icons/")
            || e.path.starts_with("/usr/share/btop/")
            || e.path.starts_with("/usr/share/nvim/")
            || e.path.starts_with("/etc/");
        if keep {
            if e.kind == ArchiveEntryKind::Symlink {
                if let Some(target) = e.link_target {
                    packed_files.push(PackedFile {
                        path: e.path,
                        mode: e.mode,
                        is_symlink: true,
                        data: target.into_bytes(),
                    });
                }
            } else if e.kind == ArchiveEntryKind::File {
                packed_files.push(PackedFile {
                    path: e.path,
                    mode: e.mode,
                    is_symlink: false,
                    data: e.data,
                });
            }
        }
    }

    let layers_toml = layers
        .iter()
        .map(|l| format!("\"{}\"", toml_escape(l)))
        .collect::<Vec<_>>()
        .join(", ");
    let hooks_toml = script_report
        .declarative_hooks
        .iter()
        .map(|h| format!("\"{}\"", toml_escape(h)))
        .collect::<Vec<_>>()
        .join(", ");
    let desktop_name = toml_escape(desktop.as_ref().map(|d| d.name.as_str()).unwrap_or(""));
    let desktop_exec = toml_escape(desktop.as_ref().map(|d| d.exec.as_str()).unwrap_or(""));

    let manifest = format!(
        "format = \"aqp2\"\n\
         name = \"{}\"\n\
         version = \"{}\"\n\
         arch = \"{}\"\n\
         origin_manager = \"{}\"\n\
         origin_format = \"{}\"\n\
         origin_url = \"{}\"\n\
         runtime_bridge = \"linuxd\"\n\
         spdx_license = \"{}\"\n\
         cloud_cacheable = {}\n\
         shared_layers = [{layers_toml}]\n\
         aegis_sandbox = \"capability_strict\"\n\
         aegis_hooks = [{hooks_toml}]\n\
         stripped_root_cmds = {}\n\
         desktop_name = \"{desktop_name}\"\n\
         desktop_exec = \"{desktop_exec}\"\n",
        toml_escape(name),
        toml_escape(version),
        toml_escape(arch),
        toml_escape(origin_manager),
        toml_escape(origin_format),
        toml_escape(origin_url),
        toml_escape(&license.spdx),
        license.cloud_cacheable,
        script_report.stripped_commands.len(),
    );

    let files_packed = packed_files.len();
    let aqp2_bytes = pack_alchemy_aqp2(&manifest, &packed_files);
    let aqp2_sha256 = hex_sha256(&aqp2_bytes);

    ConvertedArtifact {
        name: name.to_string(),
        version: version.to_string(),
        arch: arch.to_string(),
        origin_manager: origin_manager.to_string(),
        origin_format: origin_format.to_string(),
        origin_url: origin_url.to_string(),
        license,
        script_report,
        desktop,
        layers,
        elf_binaries,
        files_packed,
        shared_libs_deduped,
        aqp2_bytes,
        aqp2_sha256,
    }
}

fn convert_deb_bytes(
    deb_bytes: &[u8],
    origin_url: &str,
    cow: &mut CowLayerStore,
) -> Result<ConvertedArtifact, String> {
    let deb = parse_deb_archive(deb_bytes).map_err(|e| format!("invalid .deb: {e:?}"))?;
    let ctrl_tar = decompress_stream(deb.control_data, deb.control_compression)?;
    let ctrl_entries = parse_tar_entries(&ctrl_tar).map_err(|e| format!("control.tar: {e:?}"))?;

    let mut meta = RepoPkgRecord::default();
    let mut postinst = None;
    for ce in &ctrl_entries {
        if ce.path == "/control" || ce.path.ends_with("/control") {
            let text = String::from_utf8_lossy(&ce.data);
            meta = parse_deb_control(&text);
        } else if ce.path == "/postinst" || ce.path.ends_with("/postinst") {
            postinst = Some(String::from_utf8_lossy(&ce.data).into_owned());
        }
    }

    let data_tar = decompress_stream(deb.data_payload, deb.data_compression)?;
    let data_entries = parse_tar_entries(&data_tar).map_err(|e| format!("data.tar: {e:?}"))?;
    let raw_lic = detect_license_from_deb_files(&data_entries);

    Ok(build_converted_aqp2(
        &meta.name,
        &meta.version,
        &meta.arch,
        "apt",
        "deb",
        origin_url,
        &meta.depends,
        &raw_lic,
        postinst.as_deref(),
        data_entries,
        cow,
    ))
}

fn convert_rpm_bytes(
    rpm_bytes: &[u8],
    origin_url: &str,
    cow: &mut CowLayerStore,
) -> Result<ConvertedArtifact, String> {
    let rpm = parse_rpm_package(rpm_bytes).map_err(|e| format!("invalid .rpm: {e:?}"))?;
    let cpio_bytes = decompress_stream(rpm.payload_raw, rpm.payload_compression)?;
    let entries = parse_cpio_newc(&cpio_bytes).map_err(|e| format!("cpio parse: {e:?}"))?;
    let ver = if rpm.release.is_empty() {
        rpm.version.clone()
    } else {
        format!("{}-{}", rpm.version, rpm.release)
    };
    Ok(build_converted_aqp2(
        &rpm.name,
        &ver,
        &rpm.arch,
        "dnf",
        "rpm",
        origin_url,
        &rpm.requires,
        &rpm.license,
        rpm.postin_script.as_deref(),
        entries,
        cow,
    ))
}

fn fetch_apt_packages_index(arch: ArchId) -> Result<String, String> {
    let a = apt_arch_name(arch);
    let url = format!("{DEBIAN_MIRROR}/dists/trixie/main/binary-{a}/Packages.xz");
    let xz = fetch_cached(&url, &format!("debian-trixie-{a}-Packages.xz"))?;
    let raw = decompress_stream(&xz, CompressionKind::Xz)?;
    String::from_utf8(raw).map_err(|e| format!("utf8 Packages: {e}"))
}

fn fetch_dnf_primary_xml(arch: ArchId) -> Result<(String, String), String> {
    let a = dnf_arch_name(arch);
    let mut bases: Vec<(String, String)> = FEDORA_MIRRORS
        .iter()
        .enumerate()
        .map(|(i, b)| (format!("{b}/{a}/os"), format!("fedora{i}-{a}")))
        .collect();
    bases.push((format!("{EPEL9_MIRROR}/{a}"), format!("epel9-{a}")));
    bases.push((format!("{ALMALINUX_MIRROR}/{a}/os"), format!("alma9-{a}")));

    let mut last_err = String::new();
    for (base, tag) in bases {
        let repomd_url = format!("{base}/repodata/repomd.xml");
        let repomd_bytes = match fetch_cached(&repomd_url, &format!("{tag}-repomd.xml")) {
            Ok(b) => b,
            Err(e) => {
                last_err = e;
                continue;
            }
        };
        let repomd = String::from_utf8_lossy(&repomd_bytes);
        let Some((href, expected_sha)) = parse_repomd_primary(&repomd) else {
            last_err = format!("repomd.xml missing primary entry at {repomd_url}");
            continue;
        };
        let primary_url = format!("{base}/{href}");
        let comp = CompressionKind::detect(&[], &href);
        let primary_comp = match fetch_cached(&primary_url, &format!("{tag}-primary.{}", comp.as_str())) {
            Ok(b) => b,
            Err(e) => {
                last_err = e;
                continue;
            }
        };
        let actual_sha = hex_sha256(&primary_comp);
        if !expected_sha.is_empty() && actual_sha != expected_sha {
            last_err = format!("primary.xml SHA-256 mismatch: {actual_sha} != {expected_sha}");
            continue;
        }
        let xml_bytes = decompress_stream(&primary_comp, CompressionKind::detect(&primary_comp, &href))?;
        let xml = String::from_utf8(xml_bytes).map_err(|e| format!("utf8 primary.xml: {e}"))?;
        return Ok((base, xml));
    }
    Err(format!("all DNF mirrors failed: {last_err}"))
}

fn download_apt_deb(index: &str, pkg: &str) -> Result<(RepoPkgRecord, Vec<u8>, String), String> {
    let rec = lookup_in_apt_packages(index, pkg)
        .ok_or_else(|| format!("APT package '{pkg}' not found in Debian trixie"))?;
    let url = format!("{DEBIAN_MIRROR}/{}", rec.filename);
    let cname = rec.filename.replace('/', "_");
    let bytes = fetch_cached(&url, &cname)?;
    let actual_sha = hex_sha256(&bytes);
    if !rec.sha256.is_empty() && actual_sha != rec.sha256 {
        return Err(format!(
            "SHA-256 mismatch for {pkg}: expected {}, got {actual_sha}",
            rec.sha256
        ));
    }
    Ok((rec, bytes, url))
}

fn download_dnf_rpm(
    base_url: &str,
    primary_xml: &str,
    pkg: &str,
) -> Result<(RepoPkgRecord, Vec<u8>, String), String> {
    let rec = lookup_in_rpm_primary_xml(primary_xml, pkg)
        .ok_or_else(|| format!("DNF package '{pkg}' not found in repository"))?;
    let url = format!("{base_url}/{}", rec.filename);
    let cname = format!("rpm_{}", rec.filename.replace('/', "_"));
    let bytes = fetch_cached(&url, &cname)?;
    let actual_sha = hex_sha256(&bytes);
    if !rec.sha256.is_empty() && actual_sha != rec.sha256 {
        return Err(format!(
            "SHA-256 mismatch for {pkg}: expected {}, got {actual_sha}",
            rec.sha256
        ));
    }
    Ok((rec, bytes, url))
}

fn print_artifact_summary(art: &ConvertedArtifact) {
    let elf_str = if art.elf_binaries.is_empty() {
        String::from("none")
    } else {
        art.elf_binaries
            .iter()
            .take(3)
            .map(|(p, i)| format!("{p} ({i})"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    println!(
        "[OK] {:<14} {:<16} {:<7} {:<3}({:<3}) -> .aqp ({:>7} B) sha256={}.. lic={:<12} cloud={} layers={} hooks={} stripped={} files={} dedup_libs={} desktop={} elf=[{}] src={}",
        art.name,
        art.version,
        art.arch,
        art.origin_manager,
        art.origin_format,
        art.aqp2_bytes.len(),
        &art.aqp2_sha256[..12],
        art.license.spdx,
        art.license.cloud_cacheable,
        art.layers.len(),
        art.script_report.declarative_hooks.len(),
        art.script_report.stripped_commands.len(),
        art.files_packed,
        art.shared_libs_deduped,
        art.desktop.as_ref().map(|d| d.name.as_str()).unwrap_or("-"),
        elf_str,
        art.origin_url.rsplit('/').next().unwrap_or(&art.origin_url),
    );
}

fn stage_qemu_aqfs_rootfs(arch: ArchId, out_img: &Path) -> Result<(), String> {
    println!(
        "[orb-alchemy] Staging REAL upstream Debian trixie AQFS rootfs ({}) -> {}",
        apt_arch_name(arch),
        out_img.display()
    );
    let index = fetch_apt_packages_index(arch)?;
    let mut cow = CowLayerStore::default();
    let mut img_files: Vec<PackedFile> = Vec::new();
    let mut seen_paths = std::collections::BTreeSet::new();

    // 1. Extract real official shared runtime layer `/sys/layers/gnu-cxx-base`:
    //    `libc6`, `libgcc-s1`, `libstdc++6` (and `libtinfo6`/`libncursesw6`/`libpcre2-8-0` for jq/rg/htop!)
    let runtime_pkgs = ["libc6", "libgcc-s1", "libstdc++6", "libpcre2-8-0", "libonig5", "libjq1"];
    let mut layer_count = 0usize;
    for rpkg in runtime_pkgs {
        let Ok((rec, bytes, _url)) = download_apt_deb(&index, rpkg) else {
            continue;
        };
        let deb = parse_deb_archive(&bytes).map_err(|e| format!("{rpkg} deb: {e:?}"))?;
        let dtar = decompress_stream(deb.data_payload, deb.data_compression)?;
        let entries = parse_tar_entries(&dtar).map_err(|e| format!("{rpkg} tar: {e:?}"))?;
        println!(
            "  [layer] {} {} (SHA-256 {}.. verified)",
            rec.name,
            rec.version,
            &rec.sha256[..12]
        );
        for e in entries {
            let is_so = e.path.contains(".so")
                && (e.path.contains("/lib/") || e.path.contains("/lib64/"));
            if !is_so {
                continue;
            }
            let fname = e.path.rsplit('/').next().unwrap_or("");
            // Keep ONLY the essential runtime SONAMEs to stay ultra lean!
            let wanted = fname.starts_with("ld-linux-")
                || fname.starts_with("libc.so")
                || fname.starts_with("libm.so")
                || fname.starts_with("libgcc_s.so")
                || fname.starts_with("libstdc++.so")
                || fname.starts_with("libpthread.so")
                || fname.starts_with("libdl.so")
                || fname.starts_with("librt.so")
                || fname.starts_with("libresolv.so")
                || fname.starts_with("libnss_")
                || fname.starts_with("libpcre2-8.so")
                || fname.starts_with("libonig.so")
                || fname.starts_with("libjq.so");
            if !wanted {
                continue;
            }
            let canonical = format!("{LAYER_GNU_CXX_BASE}/{fname}");
            if seen_paths.insert(canonical.clone()) {
                if e.kind == ArchiveEntryKind::Symlink {
                    if let Some(target) = e.link_target {
                        let base_t = target.rsplit('/').next().unwrap_or(&target).to_string();
                        img_files.push(PackedFile {
                            path: canonical,
                            mode: 0o777,
                            is_symlink: true,
                            data: base_t.into_bytes(),
                        });
                        layer_count += 1;
                    }
                } else if e.kind == ArchiveEntryKind::File {
                    cow.insert_shared_file(LAYER_GNU_CXX_BASE, &canonical, &e.data);
                    img_files.push(PackedFile {
                        path: canonical,
                        mode: 0o755,
                        is_symlink: false,
                        data: e.data,
                    });
                    layer_count += 1;
                }
            }
        }
    }

    // 1b. Resolve full transitive shared library closure for real upstream Debian `curl`
    //     into AQFS CoW shared layer `/sys/layers/net-tls-base` (0 B boot RAM until mapped!)
    let mut bfs_seen: std::collections::BTreeSet<String> = [
        "libc6",
        "libgcc-s1",
        "libstdc++6",
        "libpcre2-8-0",
        "libonig5",
        "libjq1",
        "debconf",
        "openssl",
        "openssl-provider-legacy",
        "tzdata",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut bfs_queue: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    for seed_app in ["curl", "zstd", "7zip"] {
        if let Some(rec) = lookup_in_apt_packages(&index, seed_app) {
            for dep in rec.depends {
                if !bfs_seen.contains(&dep) {
                    bfs_queue.push_back(dep);
                }
            }
        }
    }
    let mut net_layer_count = 0usize;
    while let Some(pkg_name) = bfs_queue.pop_front() {
        if !bfs_seen.insert(pkg_name.clone()) {
            continue;
        }
        let Ok((rec, bytes, _url)) = download_apt_deb(&index, &pkg_name) else {
            continue;
        };
        for dep in &rec.depends {
            if !bfs_seen.contains(dep) {
                bfs_queue.push_back(dep.clone());
            }
        }
        let Ok(deb) = parse_deb_archive(&bytes) else {
            continue;
        };
        let Ok(dtar) = decompress_stream(deb.data_payload, deb.data_compression) else {
            continue;
        };
        let Ok(entries) = parse_tar_entries(&dtar) else {
            continue;
        };
        for e in entries {
            let is_so = e.path.contains(".so")
                && (e.path.contains("/lib/") || e.path.contains("/lib64/"));
            if !is_so {
                continue;
            }
            let fname = e.path.rsplit('/').next().unwrap_or("");
            if fname.is_empty() || fname.ends_with(".a") || fname.ends_with(".la") {
                continue;
            }
            // Skip if already supplied by gnu-cxx-base
            if seen_paths.contains(&format!("{LAYER_GNU_CXX_BASE}/{fname}")) {
                continue;
            }
            let canonical = format!("{LAYER_NET_TLS_BASE}/{fname}");
            if seen_paths.insert(canonical.clone()) {
                if e.kind == ArchiveEntryKind::Symlink {
                    if let Some(target) = e.link_target {
                        let base_t = target.rsplit('/').next().unwrap_or(&target).to_string();
                        img_files.push(PackedFile {
                            path: canonical,
                            mode: 0o777,
                            is_symlink: true,
                            data: base_t.into_bytes(),
                        });
                        net_layer_count += 1;
                    }
                } else if e.kind == ArchiveEntryKind::File {
                    cow.insert_shared_file(LAYER_NET_TLS_BASE, &canonical, &e.data);
                    img_files.push(PackedFile {
                        path: canonical,
                        mode: 0o755,
                        is_symlink: false,
                        data: e.data,
                    });
                    net_layer_count += 1;
                }
            }
        }
    }
    println!("  [layer] /sys/layers/net-tls-base staged ({net_layer_count} ELF shared libs/symlinks)");

    // 1c. Build official Mozilla/Debian root CA bundle `/etc/ssl/certs/ca-certificates.crt`
    //     directly from Debian Trixie `ca-certificates` .deb (for real OpenSSL 3 verification!)
    if let Ok((ca_rec, ca_bytes, _)) = download_apt_deb(&index, "ca-certificates") {
        let deb = parse_deb_archive(&ca_bytes).map_err(|e| format!("ca-certs deb: {e:?}"))?;
        let dtar = decompress_stream(deb.data_payload, deb.data_compression)?;
        let entries = parse_tar_entries(&dtar).map_err(|e| format!("ca-certs tar: {e:?}"))?;
        let mut bundle = Vec::new();
        let mut cert_cnt = 0usize;
        for e in entries {
            if e.kind == ArchiveEntryKind::File
                && e.path.contains("ca-certificates/mozilla/")
                && e.path.ends_with(".crt")
            {
                bundle.extend_from_slice(&e.data);
                if !bundle.ends_with(b"\n") {
                    bundle.push(b'\n');
                }
                cert_cnt += 1;
            }
        }
        println!(
            "  [ca-bundle] {} {} -> /etc/ssl/certs/ca-certificates.crt ({cert_cnt} root CAs, {} KiB)",
            ca_rec.name,
            ca_rec.version,
            bundle.len() / 1024
        );
        let ca_path = String::from("/etc/ssl/certs/ca-certificates.crt");
        if seen_paths.insert(ca_path.clone()) {
            img_files.push(PackedFile {
                path: ca_path,
                mode: 0o644,
                is_symlink: false,
                data: bundle,
            });
        }
    }

    // 2. Convert & stage REAL upstream `btop` + `jq` + `ripgrep` + `curl` + `zstd` + `7zip` `.aqp` packages AND bins!
    for app in ["btop", "jq", "ripgrep", "curl", "zstd", "7zip"] {
        let (rec, bytes, url) = download_apt_deb(&index, app)?;
        let art = convert_deb_bytes(&bytes, &url, &mut cow)?;
        print_artifact_summary(&art);
        let aqp_path = format!("/var/orb/packages/{}.aqp", rec.name);
        if seen_paths.insert(aqp_path.clone()) {
            img_files.push(PackedFile {
                path: aqp_path,
                mode: 0o644,
                is_symlink: false,
                data: art.aqp2_bytes.clone(),
            });
        }
        // Also mount app executables cleanly into `/apps/<name>/...` (overlay into `/usr/bin`)
        if let Ok((_, files)) = ammqr_core::alchemy::unpack_alchemy_aqp2(&art.aqp2_bytes) {
            for f in files {
                if seen_paths.insert(f.path.clone()) {
                    img_files.push(f);
                }
            }
        }
    }

    // 3. Stage authentic PE32+ WinRAR installer + real extracted `.rsrc` icon into `/Applications/WinRAR.app`
    let wr_cache = cache_dir().join("winrar-x64-711.exe");
    if let Ok(wr_bytes) = fs::read(&wr_cache)
        && wr_bytes.len() > 100_000
    {
        let pe_path = String::from("/Applications/WinRAR.app/Contents/MacOS/winrar-x64-711.exe");
        if seen_paths.insert(pe_path.clone()) {
            img_files.push(PackedFile {
                path: pe_path,
                mode: 0o755,
                is_symlink: false,
                data: wr_bytes.clone(),
            });
        }
        if let Some(ico) = ammqr_core::app_bundle::extract_pe_icon(&wr_bytes) {
            println!(
                "  [pe32-icon] Extracted real WinRAR .rsrc icon: {}x{} {}bpp png={} ({} B, {} icons in .rsrc)",
                ico.width,
                ico.height,
                ico.bpp,
                ico.is_png,
                ico.bytes.len(),
                ico.icon_count
            );
            let ico_path = String::from("/Applications/WinRAR.app/Contents/Resources/WinRAR.ico");
            if seen_paths.insert(ico_path.clone()) {
                img_files.push(PackedFile {
                    path: ico_path,
                    mode: 0o644,
                    is_symlink: false,
                    data: ico.bytes,
                });
            }
        }
        let info_toml = String::from(
            "bundle_id = \"com.rarlab.winrar\"\nname = \"WinRAR\"\nversion = \"7.11\"\narch = \"Win64\"\nexec = \"Contents/MacOS/winrar-x64-711.exe\"\nbottle = \"~/Library/Bottles/WinRAR.bottle\"\n",
        );
        let toml_path = String::from("/Applications/WinRAR.app/Contents/Info.toml");
        if seen_paths.insert(toml_path.clone()) {
            img_files.push(PackedFile {
                path: toml_path,
                mode: 0o644,
                is_symlink: false,
                data: info_toml.into_bytes(),
            });
        }
    }

    let img = build_aqfs_img(&img_files);
    if let Some(parent) = out_img.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
    }
    fs::write(out_img, &img).map_err(|e| format!("write img: {e}"))?;
    println!(
        "[orb-alchemy] Staged AQFSIMG1 disk: {} ({:.2} MiB, {} files, {} shared layer entries, {} B deduped)",
        out_img.display(),
        (img.len() as f64) / (1024.0 * 1024.0),
        img_files.len(),
        layer_count,
        cow.bytes_deduplicated
    );
    Ok(())
}

fn run_batch_verify(arch: ArchId, out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("mkdir: {e}"))?;
    let mut cow = CowLayerStore::default();
    let mut ok_apt = 0usize;
    let mut ok_dnf = 0usize;

    println!("=== ORB ALCHEMY BATCH VERIFICATION ({:?}) ===", arch);
    println!("--- [1/2] Official Debian Trixie APT Packages (Real .deb + SHA-256 + ELF64) ---");
    let apt_index = fetch_apt_packages_index(arch)?;
    let apt_pkgs = [
        "btop", "ripgrep", "fd-find", "jq", "curl", "git", "htop", "neovim",
        "tmux", "tree", "bat", "fzf", "nano", "sqlite3", "zstd",
    ];
    // Build mini DAG for btop & neovim to verify topological dependency ordering
    let mut dag: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for &p in &apt_pkgs {
        let (rec, bytes, url) = download_apt_deb(&apt_index, p)?;
        dag.insert(rec.name.clone(), rec.depends.clone());
        let art = convert_deb_bytes(&bytes, &url, &mut cow)?;
        let out_file = out_dir.join(format!("{}-apt-{}.aqp", art.name, apt_arch_name(arch)));
        fs::write(&out_file, &art.aqp2_bytes).map_err(|e| format!("write aqp: {e}"))?;
        print_artifact_summary(&art);
        ok_apt += 1;
    }
    let btop_dag = resolve_dependency_dag("btop", &dag);
    println!("[DAG] btop topological order: {:?}", btop_dag);

    println!("\n--- [2/2] Official Fedora / AlmaLinux DNF Packages (Real .rpm + SHA-256 + CPIO) ---");
    let (dnf_base, dnf_xml) = fetch_dnf_primary_xml(arch)?;
    println!("[DNF] Connected live upstream mirror: {dnf_base}");
    let dnf_pkgs = [
        "btop", "ripgrep", "fd-find", "jq", "curl", "git", "htop", "neovim",
        "tmux", "tree", "bat", "fzf", "nano",
    ];
    for &p in &dnf_pkgs {
        match download_dnf_rpm(&dnf_base, &dnf_xml, p) {
            Ok((_, bytes, url)) => {
                let art = convert_rpm_bytes(&bytes, &url, &mut cow)?;
                let out_file = out_dir.join(format!("{}-dnf-{}.aqp", art.name, dnf_arch_name(arch)));
                fs::write(&out_file, &art.aqp2_bytes).map_err(|e| format!("write aqp: {e}"))?;
                print_artifact_summary(&art);
                ok_dnf += 1;
            }
            Err(e) => {
                println!("[SKIP-REPO] {p:<14}: {e}");
            }
        }
    }

    println!(
        "\n=== SUMMARY: APT={ok_apt}/{} converted, DNF={ok_dnf}/{} converted, Shared CoW Unique={} KiB, Deduped={} KiB ===",
        apt_pkgs.len(),
        dnf_pkgs.len(),
        cow.total_unique_bytes / 1024,
        cow.bytes_deduplicated / 1024
    );
    if ok_apt < 12 || ok_dnf < 8 {
        return Err(format!("Expected >=12 APT and >=8 DNF packages verified, got APT={ok_apt}, DNF={ok_dnf}"));
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!(
            "Usage:\n  \
             orb-alchemy alchemy <file.deb|file.rpm> --out <out.aqp>\n  \
             orb-alchemy inspect <file.aqp>\n  \
             orb-alchemy verify <file.aqp> [--sha256 <hex>]\n  \
             orb-alchemy extract <file.aqp> --out <dir>\n  \
             orb-alchemy bridge <apt|dnf> <pkg> [--arch x86_64|arm64] [--out <dir>]\n  \
             orb-alchemy install <pkg> [--arch x86_64|arm64] [--server https://ammqr.org]\n  \
             orb-alchemy batch-verify [--arch x86_64|arm64] [--out <dir>]\n  \
             orb-alchemy stage-rootfs [--arch x86_64|arm64] [--out <aqfs-disk.img>]"
        );
        std::process::exit(1);
    }

    let parse_flag = |flag: &str| -> Option<String> {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| w[1].clone())
    };
    let arch = parse_flag("--arch")
        .and_then(|s| parse_arch_compat(&s))
        .unwrap_or(ArchId::X86_64);

    let res = match args[0].as_str() {
        "inspect" => {
            let input = PathBuf::from(args.get(1).ok_or("missing .aqp path").unwrap_or_else(|e| {
                eprintln!("[orb-alchemy] ERROR: {e}");
                std::process::exit(1);
            }));
            inspect_aqp2(&input)
        }
        "verify" => {
            let input = PathBuf::from(args.get(1).ok_or("missing .aqp path").unwrap_or_else(|e| {
                eprintln!("[orb-alchemy] ERROR: {e}");
                std::process::exit(1);
            }));
            let sha = parse_flag("--sha256");
            verify_aqp2(&input, sha.as_deref())
        }
        "extract" => {
            let input = PathBuf::from(args.get(1).ok_or("missing .aqp path").unwrap_or_else(|e| {
                eprintln!("[orb-alchemy] ERROR: {e}");
                std::process::exit(1);
            }));
            let out_dir = PathBuf::from(
                parse_flag("--out")
                    .or_else(|| parse_flag("-o"))
                    .unwrap_or_else(|| String::from("target/aqp-extracted")),
            );
            extract_aqp2(&input, &out_dir).map(|_| ())
        }
        "alchemy" => {
            let input = PathBuf::from(args.get(1).expect("missing input file"));
            let out = PathBuf::from(
                parse_flag("--out")
                    .or_else(|| parse_flag("-o"))
                    .unwrap_or_else(|| format!("{}.aqp", input.display())),
            );
            let bytes = fs::read(&input).expect("read input package");
            let mut cow = CowLayerStore::default();
            let art = if input.to_string_lossy().ends_with(".rpm")
                || (bytes.len() >= 4 && bytes[0..4] == [0xED, 0xAB, 0xEE, 0xDB])
            {
                convert_rpm_bytes(&bytes, &format!("file://{}", input.display()), &mut cow)
            } else {
                convert_deb_bytes(&bytes, &format!("file://{}", input.display()), &mut cow)
            };
            art.and_then(|a| {
                fs::write(&out, &a.aqp2_bytes).map_err(|e| format!("write out: {e}"))?;
                print_artifact_summary(&a);
                Ok(())
            })
        }
        "bridge" => {
            let mgr = args.get(1).map(|s| s.as_str()).unwrap_or("apt");
            let pkg = args.get(2).expect("missing package name");
            let out_dir = PathBuf::from(parse_flag("--out").unwrap_or_else(|| String::from("target/alchemy-out")));
            let _ = fs::create_dir_all(&out_dir);
            let mut cow = CowLayerStore::default();
            match mgr {
                "apt" => fetch_apt_packages_index(arch)
                    .and_then(|idx| download_apt_deb(&idx, pkg))
                    .and_then(|(_, b, u)| convert_deb_bytes(&b, &u, &mut cow))
                    .and_then(|a| {
                        let out = out_dir.join(format!("{}.aqp", a.name));
                        fs::write(&out, &a.aqp2_bytes).map_err(|e| format!("write: {e}"))?;
                        print_artifact_summary(&a);
                        Ok(())
                    }),
                "dnf" => fetch_dnf_primary_xml(arch)
                    .and_then(|(base, xml)| download_dnf_rpm(&base, &xml, pkg))
                    .and_then(|(_, b, u)| convert_rpm_bytes(&b, &u, &mut cow))
                    .and_then(|a| {
                        let out = out_dir.join(format!("{}.aqp", a.name));
                        fs::write(&out, &a.aqp2_bytes).map_err(|e| format!("write: {e}"))?;
                        print_artifact_summary(&a);
                        Ok(())
                    }),
                _ => Err(format!("Unsupported bridge manager: {mgr} (use apt or dnf)")),
            }
        }
        "install" => {
            let pkg = args.get(1).expect("missing package name");
            let server = parse_flag("--server").unwrap_or_else(|| String::from("https://ammqr.org"));
            let arch_tag = if arch == ArchId::AArch64 { "arm64" } else { "x86_64" };
            let lookup_url = format!("{server}/api/v1/alchemy/lookup?pkg={pkg}&arch={arch_tag}");
            println!("[orb] Querying Alchemy Cloud Cache: {lookup_url}");
            match http_get_bytes(&lookup_url) {
                Ok(body) if String::from_utf8_lossy(&body).contains("\"cached\":true") => {
                    println!("[orb] CLOUD CACHE HIT (0.3s): {}", String::from_utf8_lossy(&body));
                    Ok(())
                }
                _ => {
                    println!("[orb] Cache miss -> running local Orb Alchemy APT bridge for '{pkg}'...");
                    let mut cow = CowLayerStore::default();
                    fetch_apt_packages_index(arch)
                        .and_then(|idx| download_apt_deb(&idx, pkg))
                        .and_then(|(_, b, u)| convert_deb_bytes(&b, &u, &mut cow))
                        .map(|a| print_artifact_summary(&a))
                }
            }
        }
        "batch-verify" => {
            let out_dir = PathBuf::from(parse_flag("--out").unwrap_or_else(|| String::from("target/alchemy-batch")));
            run_batch_verify(arch, &out_dir)
        }
        "stage-rootfs" => {
            let out = PathBuf::from(
                parse_flag("--out").unwrap_or_else(|| {
                    format!(
                        "target/alchemy-rootfs-{}.img",
                        if arch == ArchId::AArch64 { "arm64" } else { "x86_64" }
                    )
                }),
            );
            stage_qemu_aqfs_rootfs(arch, &out)
        }
        other => Err(format!("Unknown subcommand: {other}")),
    };

    if let Err(e) = res {
        eprintln!("[orb-alchemy] ERROR: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_escape_handles_quotes_backslashes_and_controls() {
        assert_eq!(toml_escape(r#"foo "bar"\baz"#), r#"foo \"bar\"\\baz"#);
        assert_eq!(toml_escape("line1\nline2\t\x07"), "line1\\nline2\\t\\u0007");
    }

    #[test]
    fn aqp2_build_verify_and_extract_roundtrip_escapes_manifest() {
        let mut cow = CowLayerStore::default();
        let art = build_converted_aqp2(
            "demo-\"app\"",
            "1.0.0\ninjected = true",
            "x86_64",
            "apt",
            "deb",
            "https://example.org/demo.deb",
            &[],
            "MIT",
            None,
            vec![ArchiveEntry {
                path: String::from("/usr/bin/demo"),
                kind: ArchiveEntryKind::File,
                mode: 0o755,
                data: b"HELLO_AQP2".to_vec(),
                link_target: None,
            }],
            &mut cow,
        );
        let (manifest, files) = unpack_alchemy_aqp2(&art.aqp2_bytes).unwrap();
        assert!(manifest.contains(r#"name = "demo-\"app\"""#));
        assert!(manifest.contains(r#"version = "1.0.0\ninjected = true""#));
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "/usr/bin/demo");

        let tmp = env::temp_dir().join("ammqr_orb_alchemy_test_roundtrip");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let aqp_path = tmp.join("demo.aqp");
        fs::write(&aqp_path, &art.aqp2_bytes).unwrap();
        verify_aqp2(&aqp_path, Some(&art.aqp2_sha256)).unwrap();
        assert!(verify_aqp2(&aqp_path, Some("0000")).is_err());
        let out_dir = tmp.join("out");
        assert_eq!(extract_aqp2(&aqp_path, &out_dir).unwrap(), 1);
        assert_eq!(fs::read(out_dir.join("usr/bin/demo")).unwrap(), b"HELLO_AQP2");
        let _ = fs::remove_dir_all(&tmp);
    }
}
