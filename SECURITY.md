# Security Policy — Ammqr OS

## Reporting a Vulnerability

Please **do not** disclose kernel, sandbox, cryptography, or `ammqr.org` security vulnerabilities in public issues.

- **Security Contact:** `security@ammqr.org` (Project Owner: [`ammqr2011`](https://github.com/ammqr2011))
- **GitHub Security Advisories:** [`https://github.com/ammqr2011/Ammqr/security`](https://github.com/ammqr2011/Ammqr/security)
- **Advisory / Verification Key (Ed25519 Pinned Root Fingerprint):**
  `d0cce75375f283a2a7ae66274f8af7fa92af5dab9621a3951786dce8c50dc972`
- **Response SLA:** Acknowledgement within **48 hours**, triage & severity assessment within **5 business days**, and coordinated disclosure after atomic A/B OTA patch availability.

## Supported Security Boundaries

| Component | Isolation Boundary |
|---|---|
| `kernel/src/**` | `#![forbid(unsafe_code)]` across all **29** safe kernel files (ADR-0001) |
| `hal/src/**` | Audited hardware boundary: W^X, SMEP/SMAP/UMIP, PAN/PXN, IOMMU DMA domains |
| `amwin` / `WineBridge` | Strict Ring-0 `.sys` driver rejection; isolated AQFS CoW Bottles |
| `ammqr.org` Web & Registry | Zero third-party font/analytics beacons, PBKDF2/scrypt auth, zip-bomb & traversal upload rejection |

## Air-Gapped Root Key Architecture (Supply-Chain Protection)

To prevent a compromised online build host or web server from signing malicious OTA kernels or `.aqp` packages:

1. **Offline Root Key (Tier 0):** Generated on an air-gapped machine (e.g., YubiKey/HSM or offline Tails/Ammqr live USB). Never stored on `ammqr.org` or in Git. Signs only short-lived delegated release subkeys (`release-subkey-YYYY.cert`) and key revocation lists (CRLs).
2. **Delegated Online Subkeys (Tier 1):** Scoped strictly to either `ota-manifest` or `orb-alchemy-cache`, rotated every 90 days, with monotonic anti-rollback `security_version` enforcement in the bootloader and kernel OTA verifier.
3. **Emergency Revocation:** Compromised subkeys are revoked by publishing a root-signed CRL bumped to `security_version + 1` and rotating the subkey seed immediately.
