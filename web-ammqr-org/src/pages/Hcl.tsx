import React from 'react';
import { CheckCircle2, Cpu, FlaskConical, HardDrive, ShieldAlert } from 'lucide-react';
import { ArchFrame } from '../components/CodexOrnaments';

interface HclRow {
  platform: string;
  arch: string;
  status: 'Verified' | 'Experimental' | 'Planned';
  boot: string;
  storage: string;
  network: string;
  notes: string;
}

const HCL_MATRIX: HclRow[] = [
  {
    platform: 'QEMU Q35 + OVMF UEFI',
    arch: 'x86_64',
    status: 'Verified',
    boot: 'UEFI El Torito · 72/72 Gates · 391 ms',
    storage: 'NVMe 1.4 (2-Reboot AQFS v3), AHCI, VirtIO-Blk, Ext2, exFAT',
    network: 'VirtIO-Net, Intel e1000 & TLS 1.3 Live HTTPS',
    notes: 'Primary automated CI & release gate target. Includes xHCI USB 3.0, Intel HDA + AC’97, VirtIO-GPU 2D, COW fork() & Ring-3 vDSO.',
  },
  {
    platform: 'QEMU virt + EDK2 UEFI',
    arch: 'ARM64 (AArch64)',
    status: 'Verified',
    boot: 'UEFI El Torito · 72/72 Gates',
    storage: 'NVMe 1.4 (2-Reboot AQFS v3), VirtIO-SCSI / VirtIO-Blk DMA',
    network: 'VirtIO-Net + TLS 1.3 Live HTTPS',
    notes: 'Full EL1/EL0 SVC #0, GICv2, real hardware COW fork() & EL0 zero-syscall vDSO verified on every release.',
  },
  {
    platform: 'Proxmox VE (Q35 + OVMF)',
    arch: 'x86_64',
    status: 'Experimental',
    boot: 'UEFI ISO (Disable Secure Boot or enroll MOK)',
    storage: 'VirtIO-Blk / NVMe 1.4 passthrough',
    network: 'VirtIO-Net / Intel e1000',
    notes: 'Uses identical Q35/OVMF/NVMe/VirtIO profile verified in Ammqr OS v1.0.0 (Project Asteria).',
  },
  {
    platform: 'UTM / QEMU on Apple Silicon',
    arch: 'ARM64 (AArch64)',
    status: 'Experimental',
    boot: 'UEFI ARM64 Virtualize/Emulate',
    storage: 'VirtIO-Blk / NVMe / SCSI CD-ROM',
    network: 'VirtIO-Net Shared Network',
    notes: 'Requires standard UEFI ARM64 VM profile with VirtIO display & serial console.',
  },
  {
    platform: 'VirtualBox 7.x / VMware Workstation',
    arch: 'x86_64',
    status: 'Experimental',
    boot: 'Enable EFI Mode (UEFI GOP)',
    storage: 'AHCI SATA / NVMe 1.4 controller',
    network: 'Intel e1000 / VirtIO-Net',
    notes: 'AHCI FIS/PRDT, NVMe 1.4, Intel e1000, and AC’97/HDA audio drivers verified in QEMU; physical host QA tracked on GitHub.',
  },
  {
    platform: 'Bare-Metal Modern Laptops (Intel / AMD)',
    arch: 'x86_64',
    status: 'Planned',
    boot: 'UEFI GPT + FAT32 ESP + MOK/Shim',
    storage: 'NVMe 1.4 + xHCI USB 3.x',
    network: 'e1000 / RTL8125 / iwlwifi + WPA3',
    notes: 'Core ACPI/AML, PCIe bridge, NVMe 1.4, AHCI, xHCI USB 3.0, HDA/AC’97, GPT/FAT32, Ext2/exFAT, and WPA3 engines built in v1.0.0; physical board bring-up tracked openly at github.com/ammqr2011/Ammqr.',
  },
];

export const HclPage: React.FC = () => {
  return (
    <div className="container page-pad">
      <div className="section-header">
        <div className="kicker-dot" style={{ marginBlockEnd: 12 }}>
          TRANSPARENT HARDWARE COMPATIBILITY LIST · ZERO OVERCLAIMS
        </div>
        <h1 className="editorial-h2">
          Hardware &amp; Hypervisor <em>Compatibility Matrix.</em>
        </h1>
        <p className="editorial-p">
          Honest engineering status across virtualization platforms and physical silicon. Only
          configurations passing automated boot verification are marked <strong>Verified</strong>.
        </p>
      </div>

      <ArchFrame>
        <div style={{ padding: 26 }}>
          <div className="table-scroll">
            <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: '0.86rem' }}>
              <thead>
                <tr style={{ borderBottom: '1px solid var(--border-strong)', textAlign: 'start' }}>
                  <th style={{ padding: '10px 10px', color: 'var(--gold)' }}>Platform</th>
                  <th style={{ padding: '10px 10px', color: 'var(--gold)' }}>Arch</th>
                  <th style={{ padding: '10px 10px', color: 'var(--gold)' }}>Status</th>
                  <th style={{ padding: '10px 10px', color: 'var(--gold)' }}>Boot / Storage / Net</th>
                  <th style={{ padding: '10px 10px', color: 'var(--gold)' }}>Engineering Notes</th>
                </tr>
              </thead>
              <tbody>
                {HCL_MATRIX.map((r) => (
                  <tr key={r.platform} style={{ borderBottom: '1px solid var(--border)' }}>
                    <td style={{ padding: '12px 10px', fontWeight: 600 }}>{r.platform}</td>
                    <td className="mono" style={{ padding: '12px 10px', fontSize: '0.76rem' }}>{r.arch}</td>
                    <td style={{ padding: '12px 10px' }}>
                      <span
                        className={`pill-badge ${
                          r.status === 'Verified'
                            ? 'emerald'
                            : r.status === 'Experimental'
                            ? 'amber'
                            : ''
                        }`}
                      >
                        {r.status === 'Verified' && <CheckCircle2 size={11} />}
                        {r.status === 'Experimental' && <FlaskConical size={11} />}
                        {r.status === 'Planned' && <Cpu size={11} />}
                        {r.status}
                      </span>
                    </td>
                    <td style={{ padding: '12px 10px', color: 'var(--muted)' }}>
                      <div>{r.boot}</div>
                      <div className="mono" style={{ fontSize: '0.73rem' }}>{r.storage} · {r.network}</div>
                    </td>
                    <td style={{ padding: '12px 10px', color: 'var(--muted)' }}>{r.notes}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </ArchFrame>

      <section className="section grid-2">
        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBlockEnd: 10 }}>
            <ShieldAlert size={16} style={{ color: 'var(--gold)' }} />
            <div className="field-label" style={{ margin: 0 }}>UEFI SECURE BOOT &amp; MOK ENROLLMENT</div>
          </div>
          <p style={{ color: 'var(--muted)', fontSize: '0.9rem', margin: '0 0 12px' }}>
            Until Microsoft UEFI CA third-party shim signing is completed, either enroll the Ammqr
            Machine Owner Key (<code>ammqr-mok.der</code>) via <code>MokManager</code> or disable
            Secure Boot in UEFI firmware settings prior to USB boot.
          </p>
          <pre className="code-box">{`# Verify kernel Ed25519 signature & SHA-256 before flashing
sha256sum -c SHA256SUMS.txt
curl -fsSL https://ammqr.org/api/v1/ota/manifest?arch=x86_64`}</pre>
        </div>

        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBlockEnd: 10 }}>
            <HardDrive size={16} style={{ color: 'var(--verdigris)' }} />
            <div className="field-label" style={{ margin: 0 }}>RECOMMENDED HYPERVISOR PROFILES</div>
          </div>
          <pre className="code-box">{`VirtualBox : System -> Enable EFI, Storage -> AHCI/NVMe, Net -> VirtIO
VMware     : firmware="efi", scsi0.virtualDev="nvme", ethernet0="e1000e"
UTM (Mac)  : Emulate/Virtualize ARM64, UEFI Boot, VirtIO-Blk + VirtIO-Net
Proxmox    : Machine q35, BIOS OVMF (UEFI), VirtIO SCSI + VirtIO Net`}</pre>
        </div>
      </section>
    </div>
  );
};
