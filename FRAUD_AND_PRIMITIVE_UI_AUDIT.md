# FRAUD_AND_PRIMITIVE_UI_AUDIT.md

Produced by the read-only `forensic-fraud-hunter` subagent. Repo-relative paths. Items marked UNVERIFIED were not read by the auditor.

## 0. Headline verdict
- **Real:** PE/MSI header parser, Atlas HTML/CSS pipeline, server fetch proxy, calculator expression parser, VFS terminal commands.
- **Fake:** execution of Windows programs, "WinRAR" and "Chrome" as products, installs, `curl`/`ssh`/`ping`/`ota` terminal output, live-stats header, Preview app.
- **No x86/x64 instruction is ever fetched, decoded or run.** An uploaded `.exe` yields a metadata card plus a canned demo window. The bytes are then discarded; every later launch runs a synthetic 5 KB `ret`-only PE named after the file.

## 1. FRAUD (behaviour decided by file NAME/URL, or scripted as real)
| ID | Location | Finding |
|---|---|---|
| F1 | `libs/ammqr-wasm/src/apps/wine_ui.rs:250-268` | `open_named_exe_or_sample`: `low.contains("winrar")`, `low.contains("chrome")`, `is_inst = low.contains("setup") \|\| low.contains("install")`, then `build_real_pe32_i386_sample(product, ...)` (`libs/ammqr-core/src/pe_loader.rs:993`, `.text` = single `ret` at `:1056`, publisher "Ammqr Compat Lab" / "2.4.0.1" at `:1127-1128`). |
| F2 | `lib.rs:1597-1641`, `1672-1695`, `2343-2352`, `3246-3263`, `3483-3490`; `wine_ui.rs:1662`; `desktop_fs.rs:164-171, 216-218`; `lib.rs:3405-3407` | Every launch path (Desktop, AqpApp, Dock pin, Files `launch_winrar`/`launch_chrome`, terminal `amwin run`/`wine`, Bottles Studio) matches names or calls F1. `launch_dock_pinned` discards the error and still toasts "Launched ... via WineBridge v2". Terminal `pkg install X` prints "Installed" and installs nothing. `InstalledWinApp` (`libs/ammqr-core/src/win_installer.rs:154-168`) has no byte field. |
| F3 | `libs/ammqr-core/src/wine_wayland.rs:885-967`, `wine_ui.rs:1219,1253,1264,1393` | "Google Chrome" is a canned-HTML renderer: hand-written pages for ammqr.org/docs.ammqr.org, fake Google page, placeholder card for every other URL, no network, fake process lines (`wine_wayland.rs:832,846`), always-green lock, decorative "Skia SIMD" pill, `BoxShadow`/`DrawImage` paint ops dropped. |
| F4 | `wine_wayland.rs:90-106, 257` | Fake "system" files: `kernel32.dll`/`ntdll.dll` = synthetic PE, `wine64`/`wineserver` = 21-byte strings, fake CA bundle, `crypt32_ca_count: 142`. |
| F5 | `wine_wayland.rs:504-518, 745-804`; `wine_ui.rs:1025,1085` | WinRAR is a toy over one baked-in in-memory archive; fake Add/Test/View/Delete; "WinRAR 7.10" has no binary. Extract-To is the only real part. |
| F6 | `wine_ui.rs:82-96, 668`; `wine_wayland.rs:1224, 1252-1253` | Every exe shows an unrelated fake "Live Win32 EDIT" demo and prints "CreateWindowExW -> wl_surface#40 committed" with no code run. |
| F7 | `wine_ui.rs:1555-1561` | "Test PE32 WoW64 .exe" button always shows fake Notepad++ installer and reports success. |
| F8 | `lib.rs:3414-3478, 2736-2803, 2680-2711, 3188-3398, 3408-3413, 2887-2923, 2872-2881, 11087-11096` | Terminal fakes: `curl` literal JSON, `tls-inspect`, `ota check`, `dig`/`ping` fixed IP/latency, `sys update`, `aqfs`, `sysdiag`, `ama`, `neofetch`, `kbench` on synthetic counter, `amwin run` with fake NVIDIA GSP/EAC lines, `ssh` to any host with password `ammqr2026`, constant passphrases. |
| F9 | `lib.rs:13210-13225, 12736-12751, 13056-13067, 12941-12998`; `lib.rs:4450-4485` | Scripted malware/crash alerts and fake signed-in state; the real import/launch paths never run a malware check. |
| F10 | `lib.rs:106-151, 2123-2133, 11372-11375, 6915-6918, 1302-1510` | Store "installs" nothing; fake OTA update; hardcoded sizes/dates. |
| F11 | `web-ammqr-org/src/pages/TryLive.tsx:1200,1203,1232,1482,708-712`; `lib.rs:12315,12342,12283` | Fake `CPU 1%` / `RAM 64 MiB`; static "0 B telemetry" while POSTing telemetry; **public lock credentials `PIN 2026 / Obsidian#2026!`** shown on the page. |
| F12 | `libs/ammqr-wasm/src/apps/productivity.rs:743, 768-773` | Fake World Clock offsets (assumes Istanbul) and calendar "today" fixed to 30 Dec. |
| F13 | `productivity.rs:832-886` | Preview shows 4 hardcoded documents, reads no file. |
| F14 | `web-ammqr-org/server/index.mjs:1550-1558, 1600-1602, 1595, 1690` | Server special-cases Google: forces `gbv=1` basic-HTML page, injects forged CONSENT/SOCS cookies, spoofs Chrome UA. |
| F15 | `lib.rs:15814-15865, 16006-16008, 16217-16219` | "Verify" screenshots render local fixtures, not the live pipeline; tests have almost no assertions. |

## 2. MOCK
- `lib.rs:12481-12490` + `TryLive.tsx:71-82`: 10 locales offered, only Turkish implemented.
- `lib.rs:10783` hardcoded Wi-Fi name `Ammqr-6E`; Music app = 3 WebAudio oscillators; `TryLive.tsx:531-549` drops `bodyBase64` so Atlas cannot receive binaries.

## 3. DEAD / MISMATCH
D1 WinRAR menu flag never drawn (`wine_wayland.rs:721-725`); D2 "Extract To" hit rect overlaps menu strip (`:700-704`); D3 `chrome_pointer_click` geometry differs from drawn UI (`:1056-1085`); D4 Chrome pill/lock no handler; D5 "Scientific" tab has no scientific functions (`productivity.rs:1156-1173`); D6 Graph tab fixed 3 functions, no input (`:578, 594-598`); D7 keypad lacks `%`/`±`/`√`/memory, `{v:.6}` precision loss, 36-char cap (`:608-614, 145-155, 1141`); D8 seeded fake history (`:212-219`); D9 Notes hit zones unverified; D10 Notes delete without confirm; D11 Atlas downloads `.take(2)` (`atlas_ui.rs:1903`); D12 Bottles Studio hard-coded hit y values (`wine_ui.rs:1576-1657`).

## 4. PRIMITIVE UI
- Calculator/Notes/Clock/Preview/Reminders draw functions take no locale; all strings hardcoded English (`productivity.rs:287-300, 314-1020`).
- Atlas toasts English-only (`atlas_ui.rs:1850-2139`); Store `lib.rs:11271-11480`; Terminal help `lib.rs:2671-2675`; TryLive.tsx app grid/presets/tooltips (`:1077-1283`).
- No keyboard focus ring anywhere (`TryLive.tsx:1399-1414`).

## 5. What `/try` really does with an uploaded `.exe`
1. `TryLive.tsx:1037-1048`: files > 31 MiB silently truncated (corrupt PE), copied into wasm memory.
2. `lib.rs:4450 import_host_file` -> `wine_ui.rs:237 open_any_exe_bytes` -> `wine_wayland.rs:1170 launch_any_pe_bytes`.
3. **Real:** `parse_any_pe_or_msi` parses headers, imports, resources (icon, version), SHA-256, flavor sniff (`pe_loader.rs:860-988`). Verdict `allowed: true` unconditionally (`:979`).
4. `spawn_universal_pe_process` only pushes a `WineProcessEntry` (RAM literal `18_400` KiB). Nothing is loaded or executed.
5. Console mixes real parse results with fabricated "committed" lines. Bytes are not stored in the VFS.
6. 7-Zip installer: flavor `NsisInstaller` -> "Install into Bottle & Pin" writes metadata/shortcut only (`wine_wayland.rs:1259-1271`). The shortcut later launches the F1 sample titled "7zip / Ammqr Compat Lab v2.4.0.1".
7. Atlas download: `AtlasDownload` has no byte buffer (`atlas_engine.rs:62-68`); proxy MIME allow-list excludes `application/octet-stream` (`index.mjs:1717`); Open passes only the filename (`atlas_ui.rs:1898-1913`).
8. `.dll` accepted by the input but opened as lossy UTF-8 text in Code (`lib.rs:4475-4478`).

**One sentence:** `/try` parses the PE header for real, shows a card, and executes nothing.

## 6. Genuinely real
PE/MSI parser (+tests on synthetic builders), RAR5 store create/extract, Win32 EDIT undo/redo widget, Atlas web engine (`libs/atlas-web`), server fetch proxy with SSRF guards, TryLive host bridges (clipboard, localStorage, clock, measured FPS), calculator parser, VFS terminal commands, window manager/theming.

## 7. Replacement plan (priority order)
1. Store real exe bytes in VFS Downloads; launch by node id; delete `open_named_exe_or_sample`, name branches, bytes-less `InstalledWinApp`.
2. Real execution only via a server-side Wine bridge; in-browser show an honest "analysis only" card (remove F6/F7 claims).
3. Relabel/replace "Chrome" (F3).
4. Remove fake terminal outputs (F8); stop publishing credentials and fake CPU/RAM (F11).
5. Fix D1-D3, D12 with shared layout; localize productivity apps; real Calculator modes; real Preview; real malware check on real import path.
