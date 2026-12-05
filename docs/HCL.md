# Hardware & Hypervisor Compatibility List (HCL) — Ammqr OS v3.5

Only configurations verified in automated headless boot runs are labeled **Verified**.

| Platform | Arch | Status | Boot & Firmware | Storage & Network | Notes |
|---|---|---|---|---|---|
| **QEMU Q35 + OVMF** | `x86_64` | **Verified** | UEFI El Torito (32/32 gates) | VirtIO-Blk DMA + VirtIO-Net TLS 1.3 | Primary CI gate; Essential RAM 4–5 MiB |
| **QEMU virt + EDK2** | `AArch64` | **Verified** | UEFI El Torito (32/32 gates) | VirtIO-SCSI/Blk + VirtIO-Net TLS 1.3 | Full EL1/EL0 SVC #0 + GICv2 verified |
| **Proxmox VE (Q35 + OVMF)** | `x86_64` | **Experimental** | UEFI (Secure Boot off or MOK) | VirtIO-Blk / NVMe | Uses Q35/OVMF profile; host QA pending |
| **UTM / Apple Silicon** | `AArch64` | **Experimental** | UEFI ARM64 | VirtIO-Blk + VirtIO-Net | Standard ARM64 UEFI profile |
| **VirtualBox 7.x / VMware** | `x86_64` | **Experimental** | Enable EFI Mode (GOP) | AHCI / NVMe + e1000e / VirtIO | Core AHCI/NVMe/e1000e engines staged in v3.5 |
| **Physical x86_64 Laptops** | `x86_64` | **Planned** | UEFI GPT + FAT32 ESP + MOK | NVMe 1.4 + xHCI + iwlwifi/WPA3 | Bare-metal engines built; physical board bring-up & raw hardware video tracked separately |

## UEFI Secure Boot & MOK Enrollment
Until third-party Microsoft UEFI CA shim signing is finalized:
1. Disable Secure Boot in UEFI setup, **or**
2. Enroll the Ammqr Machine Owner Key (`ammqr-mok.der`) via `MokManager` and verify `SHA256SUMS.txt` + `.sig` before flashing.
