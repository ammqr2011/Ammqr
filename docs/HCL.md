# Hardware & Hypervisor Compatibility List (HCL) — Ammqr OS v1.0.0

Only configurations verified in automated headless boot runs are labeled **Verified**.

| Platform | Arch | Status | Boot & Firmware | Storage & Network | Notes |
|---|---|---|---|---|---|
| **QEMU Q35 + OVMF** | `x86_64` | **Verified** | UEFI El Torito (**72/72 gates**, 391 ms fast desktop) | NVMe 1.4 (2-Reboot AQFS v3), AHCI SATA, VirtIO-Blk/Net, e1000, TLS 1.3 | Primary CI gate; 5 MiB essential kernel RAM; hardware COW `fork()` & Ring-3 `vDSO` |
| **QEMU virt + EDK2** | `AArch64` | **Verified** | UEFI El Torito (**72/72 gates**) | NVMe 1.4 (2-Reboot AQFS v3), VirtIO-SCSI/Blk/Net, TLS 1.3 | Full EL1/EL0 `SVC #0`, GICv2/v3, DTB discovery, hardware COW `fork()` & EL0 `vDSO` |
| **Proxmox VE (Q35 + OVMF)** | `x86_64` | **Experimental** | UEFI (Secure Boot off or MOK) | VirtIO-Blk / NVMe 1.4 passthrough | Uses identical Q35/OVMF/NVMe/VirtIO profile verified in CI |
| **UTM / Apple Silicon** | `AArch64` | **Experimental** | UEFI ARM64 | VirtIO-Blk / NVMe + VirtIO-Net | Standard ARM64 UEFI VM profile with VirtIO display & serial |
| **VirtualBox 7.x / VMware** | `x86_64` | **Experimental** | Enable EFI Mode (UEFI GOP) | AHCI SATA / NVMe 1.4 + Intel e1000 / HDA / AC'97 | Real AHCI/NVMe/e1000/HDA/AC'97 drivers verified in QEMU |
| **Physical x86_64 / ARM64 Boards** | Both | **Planned** | UEFI GPT + FAT32 ESP + MOK | NVMe 1.4 + xHCI USB 3.0 + ACPI S5 / PSCI | Bare-metal drivers built; physical hardware QA tracked on GitHub |

## UEFI Secure Boot & MOK Enrollment
Until third-party Microsoft UEFI CA shim signing is finalized:
1. Disable Secure Boot in UEFI setup, **or**
2. Enroll the Ammqr Machine Owner Key (`ammqr-mok.der`) via `MokManager` and verify `SHA256SUMS.txt` + detached Ed25519 `.sig` (or use the local WebCrypto verifier on `ammqr.org/download`) before flashing.
