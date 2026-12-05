# Ammqr OS 1.0 — Official Launch Film (`heygen-com/hyperframes`)

60 FPS, `1920×1080` 56-second launch film engineered deterministically with [HyperFrames](https://github.com/heygen-com/hyperframes) (`v0.10.14`), embedding all 8 real bare-metal QEMU `1920×1080` UEFI GOP OS captures (`tools/capture-showcase/output/`) and a synchronized `48 kHz` stereo crystalline soundtrack (`assets/soundtrack.wav`).

## Scenes
1. `compositions/scene-01.html` (`00:00–00:08`) — **Light From Obsidian** (Volumetric sapphire ribbons, frosted acrylic plates, floating 2.5D Fluent icons)
2. `compositions/scene-02.html` (`00:08–00:17`) — **Crafted Around You** (Real QEMU 7-Step OOBE Setup Studio + Visual Dual-Boot Installer)
3. `compositions/scene-03.html` (`00:17–00:28`) — **Uncompromising Power** (Real QEMU 3-pane Split Terminal `aqsh`, SSH, CMake, `btop++` + `68 MiB` & `0.7s` glass capsules)
4. `compositions/scene-04.html` (`00:28–00:39`) — **Universal Without Bloat** (Z-layered Miller Files + `SFTP Connected`, Atlas Web Browser & Universal DevStack)
5. `compositions/scene-05.html` (`00:39–00:48`) — **Radical Sovereignty** (3D fanned immutable AQFS snapshots, `0 Bytes Default Telemetry`, real QEMU SettingsKit & Ammqr ID Seals)
6. `compositions/scene-06.html` (`00:48–00:56`) — **Hero Finale** (Dark titanium laptop over glowing sapphire halo displaying real Ammqr OS 1.0 desktop)

## Commands
```bash
python scripts/gen_soundtrack.py
npx hyperframes check --json
npm run render
npm run render:webm
```
