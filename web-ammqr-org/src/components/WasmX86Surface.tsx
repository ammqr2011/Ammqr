import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowUpRight,
  CheckCircle2,
  Cpu,
  HardDrive,
  Layers,
  Maximize2,
  Minimize2,
  MousePointer2,
  Play,
  Terminal,
  X,
} from 'lucide-react';
import { AmmqrSealMark } from './CodexOrnaments';
import {
  WasmX86Engine,
  inspectPe32Binary,
  type GuestPe32ExecutionReport,
  type Pe32InspectionResult,
  type WasmX86TelemetrySnapshot,
} from '../lib/wasmX86Engine';

export interface WasmX86EscalationPayload {
  filename: string;
  binary: Uint8Array;
  pe32Info: Pe32InspectionResult;
  guestReport: GuestPe32ExecutionReport | null;
}

export interface WasmX86SurfaceProps {
  /** Original filename from ~/Downloads or host import (e.g., "putty.exe", "7z2409.exe") */
  filename: string;
  /** Raw executable byte buffer */
  binary: Uint8Array;
  /** Self-hosted v86 WASM/BIOS/bzImage directory (default: "/live/v86") */
  assetBaseUrl?: string;
  /** Display mode: floating Prism window inside .wasm-stage ('window') or inline panel ('embedded') */
  mode?: 'window' | 'embedded';
  /** Invoked when user closes the Prism WASM x86 window */
  onClose?: () => void;
  /** Invoked when user clicks "Escalate to Tier B: Full Wine64 Cloud Bottle" */
  onEscalateToTierB?: (payload: WasmX86EscalationPayload) => void;
  /** Optional callback fired once the real x86 guest finishes probing/executing the mounted PE32 */
  onExecutionComplete?: (report: GuestPe32ExecutionReport) => void;
}

function formatCompactCount(n: number): string {
  if (n >= 1_000_000_000) return `${(n / 1_000_000_000).toFixed(2)}B`;
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return `${n}`;
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${bytes} B`;
}

export const WasmX86Surface: React.FC<WasmX86SurfaceProps> = ({
  filename,
  binary,
  assetBaseUrl = '/live/v86',
  mode = 'window',
  onClose,
  onEscalateToTierB,
  onExecutionComplete,
}) => {
  const screenContainerRef = useRef<HTMLDivElement | null>(null);
  const engineRef = useRef<WasmX86Engine | null>(null);
  const onExecCompleteRef = useRef(onExecutionComplete);
  onExecCompleteRef.current = onExecutionComplete;

  const hostInspection = useMemo(() => inspectPe32Binary(filename, binary), [filename, binary]);

  const [telemetry, setTelemetry] = useState<WasmX86TelemetrySnapshot>({
    bootState: 'idle',
    instructionCounter: 0,
    instructionsPerSecond: 0,
    bootDurationMs: null,
    mountedGuestPath: null,
    pe32Info: hostInspection,
    guestReport: null,
    errorMessage: hostInspection.validPe32 ? null : (hostInspection.reason ?? null),
  });
  const [inputCaptured, setInputCaptured] = useState(false);
  const [maximized, setMaximized] = useState(false);
  const [showAbiInspector, setShowAbiInspector] = useState(true);
  const [shellInput, setShellInput] = useState('');

  // Boot real v86.wasm once when valid 32-bit PE32 is mounted, and destroy cleanly on unmount
  useEffect(() => {
    if (!hostInspection.validPe32) {
      setTelemetry((prev) => ({
        ...prev,
        bootState: 'error',
        pe32Info: hostInspection,
        errorMessage: hostInspection.reason ?? 'Invalid 32-bit PE32 (0x014C) binary.',
      }));
      return undefined;
    }

    const container = screenContainerRef.current;
    if (!container) return undefined;

    // Ensure clean v86 ScreenAdapter DOM children (<div> for text fallback + <canvas> for graphical/VGA bitmap text)
    container.innerHTML = '';
    const textDiv = document.createElement('div');
    textDiv.style.whiteSpace = 'pre';
    textDiv.style.fontFamily = "'JetBrains Mono', monospace";
    textDiv.style.fontSize = '13px';
    textDiv.style.lineHeight = '15px';
    textDiv.style.color = '#e2e8f0';
    const vgaCanvas = document.createElement('canvas');
    vgaCanvas.style.display = 'block';
    vgaCanvas.style.width = '100%';
    vgaCanvas.style.height = 'auto';
    vgaCanvas.style.maxHeight = '100%';
    vgaCanvas.style.objectFit = 'contain';
    vgaCanvas.style.imageRendering = 'pixelated';
    container.appendChild(textDiv);
    container.appendChild(vgaCanvas);

    let cancelled = false;
    const engine = new WasmX86Engine({
      assetBaseUrl,
      screenContainer: container,
      memorySize: 64 * 1024 * 1024,
      vgaMemorySize: 8 * 1024 * 1024,
      onTelemetry: (snap) => {
        if (!cancelled) {
          setTelemetry(snap);
        }
      },
    });
    engineRef.current = engine;

    void engine
      .mountAndExecutePe32(filename, binary)
      .then((report) => {
        if (!cancelled) {
          onExecCompleteRef.current?.(report);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setTelemetry((prev) => ({
            ...prev,
            bootState: 'error',
            errorMessage: err instanceof Error ? err.message : String(err),
          }));
        }
      });

    return () => {
      cancelled = true;
      engineRef.current = null;
      void engine.destroy();
    };
    // Re-initialize only if assetBaseUrl changes; payload swaps re-mount into existing VM below
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [assetBaseUrl]);

  // Hot-swap newly selected PE32 files straight into the running 9p /mnt/downloads filesystem
  const initialMountRef = useRef(true);
  useEffect(() => {
    if (initialMountRef.current) {
      initialMountRef.current = false;
      return;
    }
    if (!hostInspection.validPe32 || !engineRef.current) return;
    void engineRef.current
      .mountAndExecutePe32(filename, binary)
      .then((report) => onExecCompleteRef.current?.(report))
      .catch(() => {
        // Error surfaced through telemetry state
      });
  }, [filename, binary, hostInspection.validPe32]);

  const setCapture = (captured: boolean) => {
    setInputCaptured(captured);
    engineRef.current?.setInputCaptured(captured);
  };

  const handleEscalate = () => {
    setCapture(false);
    onEscalateToTierB?.({
      filename,
      binary,
      pe32Info: telemetry.pe32Info ?? hostInspection,
      guestReport: telemetry.guestReport,
    });
  };

  const handleRunShellCommand = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = shellInput.trim();
    if (!trimmed || !engineRef.current) return;
    engineRef.current.sendInteractiveCommand(trimmed, 'vga');
    setShellInput('');
  };

  const peInfo = telemetry.pe32Info ?? hostInspection;
  const report = telemetry.guestReport;
  const mountedPath = telemetry.mountedGuestPath ?? `/mnt/downloads/${peInfo.safeFilename}`;

  const windowContainerStyle: React.CSSProperties =
    mode === 'window'
      ? {
          position: 'absolute',
          inset: maximized ? '8px' : '22px auto auto 50%',
          transform: maximized ? 'none' : 'translateX(-50%)',
          width: maximized ? 'auto' : 'min(94%, 980px)',
          maxHeight: maximized ? 'calc(100% - 16px)' : 'calc(100% - 44px)',
          zIndex: 30,
          display: 'flex',
          flexDirection: 'column',
          background: 'var(--glass-strong, rgba(8, 16, 32, 0.96))',
          backdropFilter: 'blur(20px)',
          border: '1px solid var(--gold-border-strong, rgba(56, 189, 248, 0.5))',
          borderRadius: 14,
          boxShadow: '0 28px 72px rgba(1, 5, 16, 0.85), inset 0 1px 0 rgba(255, 255, 255, 0.1)',
          overflow: 'hidden',
          color: 'var(--ink, #f8fafc)',
        }
      : {
          position: 'relative',
          width: '100%',
          display: 'flex',
          flexDirection: 'column',
          background: 'var(--surface-solid, #0b1426)',
          border: '1px solid var(--gold-border, rgba(56, 189, 248, 0.22))',
          borderRadius: 14,
          overflow: 'hidden',
          color: 'var(--ink, #f8fafc)',
        };

  return (
    <div
      className="prism-wasm-x86-surface"
      role="dialog"
      aria-label={`Prism WASM x86 Sandbox — ${filename}`}
      style={windowContainerStyle}
      onPointerDown={(e) => e.stopPropagation()}
    >
      {/* Prism Window Titlebar */}
      <div
        style={{
          display: 'flex',
          flexWrap: 'wrap',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 10,
          paddingBlock: 10,
          paddingInline: 14,
          background: 'var(--pedestal, #081020)',
          borderBlockEnd: '1px solid var(--gold-border, rgba(56, 189, 248, 0.22))',
        }}
      >
        <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 9 }}>
          <AmmqrSealMark size={18} />
          <span
            style={{
              fontFamily: 'var(--font-display)',
              fontWeight: 600,
              fontSize: '0.88rem',
              letterSpacing: '-0.01em',
            }}
          >
            Prism · Win32 x86 Sandbox
          </span>
          <span className="pill-badge emerald" title="Running local copy/v86 WebAssembly x86 JIT CPU">
            <Cpu size={11} /> Tier A: WASM x86 JIT
          </span>
          <span className="pill-badge cyan">
            {peInfo.validPe32
              ? `PE32 · ${peInfo.machineHex} · ${peInfo.subsystemLabel}`
              : peInfo.isPe32Plus64Bit
                ? 'PE32+ · 0x8664 (64-BIT)'
                : peInfo.machineHex}
          </span>
        </div>

        <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 8 }}>
          {onEscalateToTierB && (
            <button
              type="button"
              className="btn btn-primary"
              onClick={handleEscalate}
              style={{
                minHeight: 30,
                paddingBlock: 5,
                paddingInline: 12,
                fontSize: '0.76rem',
                display: 'inline-flex',
                alignItems: 'center',
                gap: 6,
              }}
              title="Launch inside full 64-bit / WoW64 Wine GUI Cloud Bottle with full Win32 windowing"
            >
              <ArrowUpRight size={13} /> Escalate to Tier B: Full Wine64 Cloud Bottle
            </button>
          )}
          {mode === 'window' && (
            <button
              type="button"
              className="btn btn-ghost"
              onClick={() => setMaximized((m) => !m)}
              aria-label={maximized ? 'Restore Prism window' : 'Maximize Prism window'}
              style={{ minHeight: 30, paddingBlock: 4, paddingInline: 8 }}
            >
              {maximized ? <Minimize2 size={13} /> : <Maximize2 size={13} />}
            </button>
          )}
          {onClose && (
            <button
              type="button"
              className="btn btn-ghost"
              onClick={() => {
                setCapture(false);
                onClose();
              }}
              aria-label="Close Prism WASM x86 window"
              style={{ minHeight: 30, paddingBlock: 4, paddingInline: 8 }}
            >
              <X size={14} />
            </button>
          )}
        </div>
      </div>

      {/* Live x86 Telemetry Strip */}
      <div
        style={{
          display: 'flex',
          flexWrap: 'wrap',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 12,
          paddingBlock: 7,
          paddingInline: 14,
          background: 'rgba(4, 8, 20, 0.72)',
          borderBlockEnd: '1px solid var(--border, rgba(148, 197, 255, 0.14))',
          fontFamily: "'JetBrains Mono', monospace",
          fontSize: '0.72rem',
          color: 'var(--muted, #94a3b8)',
        }}
      >
        <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 14 }}>
          <span>
            STATE{' '}
            <strong
              style={{
                color:
                  telemetry.bootState === 'ready'
                    ? 'var(--verdigris, #2dd4bf)'
                    : telemetry.bootState === 'error'
                      ? 'var(--crimson, #fb7185)'
                      : 'var(--glacier, #38bdf8)',
              }}
            >
              {telemetry.bootState.toUpperCase()}
            </strong>
          </span>
          <span>
            x86 INSTR{' '}
            <strong style={{ color: 'var(--ink, #f8fafc)' }}>
              {formatCompactCount(telemetry.instructionCounter)}
            </strong>
          </span>
          <span>
            JIT IPS{' '}
            <strong style={{ color: 'var(--glacier, #38bdf8)' }}>
              {formatCompactCount(telemetry.instructionsPerSecond)}/s
            </strong>
          </span>
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
            <HardDrive size={11} />
            9P{' '}
            <strong style={{ color: 'var(--verdigris, #2dd4bf)' }}>{mountedPath}</strong>{' '}
            <span>({formatBytes(peInfo.byteLength)})</span>
          </span>
          {report?.ring3ProbeOk && (
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
              <CheckCircle2 size={11} style={{ color: 'var(--verdigris, #2dd4bf)' }} />
              <strong style={{ color: 'var(--ink, #f8fafc)' }}>
                {report.cpuidVendor} · mmap {report.mmapAddressHex}
              </strong>
            </span>
          )}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <span
            style={{
              color: inputCaptured ? 'var(--verdigris, #2dd4bf)' : 'var(--muted, #94a3b8)',
            }}
          >
            {inputCaptured ? 'PS/2 INPUT CAPTURED (ALT+ESC RELEASE)' : 'CLICK VGA SCREEN FOR INPUT'}
          </span>
        </div>
      </div>

      {/* Win32 GUI Escalation Recommendation Banner when USER32/GDI32/WINDOWS_GUI detected */}
      {report?.recommendTierBEscalation && onEscalateToTierB && (
        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 10,
            paddingBlock: 7,
            paddingInline: 14,
            background: 'rgba(14, 165, 233, 0.11)',
            borderBlockEnd: '1px solid var(--gold-border, rgba(56, 189, 248, 0.24))',
            fontSize: '0.78rem',
          }}
        >
          <span style={{ color: 'var(--ink, #f8fafc)' }}>
            <strong style={{ color: 'var(--glacier, #38bdf8)' }}>Win32 GUI Subsystem Detected:</strong>{' '}
            <code>{peInfo.safeFilename}</code> imports Win32 desktop windowing DLLs. Local Ring-3 x86
            inspection &amp; interactive guest shell are live below, or escalate to Tier B for full
            Wine64/WoW64 GUI rendering.
          </span>
          <button
            type="button"
            className="btn btn-ghost"
            onClick={handleEscalate}
            style={{ minHeight: 26, paddingBlock: 3, paddingInline: 10, fontSize: '0.74rem' }}
          >
            <ArrowUpRight size={12} /> Open in Wine64 Cloud Bottle
          </button>
        </div>
      )}

      {/* Main Stage: Either Invalid/PE32+ Notice or Live v86 Hardware VGA <canvas> */}
      {!peInfo.validPe32 ? (
        <div
          style={{
            padding: '32px 24px',
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            textAlign: 'center',
            gap: 14,
            minHeight: 280,
            background: '#030712',
          }}
        >
          <span className="pill-badge cyan">
            <AlertTriangle size={13} />{' '}
            {peInfo.isPe32Plus64Bit ? '64-BIT PE32+ (0x8664) BINARY' : 'PE32 HEADER VALIDATION'}
          </span>
          <h3 style={{ margin: 0, fontFamily: 'var(--font-display)', fontSize: '1.15rem' }}>
            {peInfo.isPe32Plus64Bit
              ? `${filename} targets 64-bit x86_64 Windows (PE32+)`
              : `Cannot mount ${filename} in 32-bit x86 Tier A`}
          </h3>
          <p style={{ margin: 0, maxWidth: 520, color: 'var(--muted)', fontSize: '0.88rem' }}>
            {peInfo.reason}
          </p>
          {onEscalateToTierB && (
            <button type="button" className="btn btn-primary" onClick={handleEscalate}>
              <ArrowUpRight size={14} /> Escalate to Tier B: Full Wine64 Cloud Bottle
            </button>
          )}
        </div>
      ) : (
        <div
          style={{
            position: 'relative',
            background: '#02050d',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            minHeight: 340,
            maxHeight: maximized ? 'calc(100vh - 230px)' : 430,
            overflow: 'hidden',
            outline: inputCaptured ? '2px solid rgba(45, 212, 191, 0.55)' : 'none',
          }}
          tabIndex={0}
          onFocus={() => setCapture(true)}
          onBlur={() => setCapture(false)}
          onClick={(e) => {
            (e.currentTarget as HTMLDivElement).focus({ preventScroll: true });
            setCapture(true);
          }}
          onKeyDown={(e) => {
            if (e.altKey && e.key === 'Escape') {
              e.preventDefault();
              setCapture(false);
              (e.currentTarget as HTMLDivElement).blur();
            }
          }}
        >
          {/* Real copy/v86 ScreenAdapter mount container (renders hardware VGA 720x400 bitmap & graphical framebuffer <canvas>) */}
          <div
            ref={screenContainerRef}
            data-testid="v86-screen-container"
            style={{
              width: '100%',
              height: '100%',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
            }}
          />

          {(telemetry.bootState === 'loading-wasm' || telemetry.bootState === 'booting-guest') && (
            <div
              style={{
                position: 'absolute',
                insetInlineEnd: 12,
                insetBlockStart: 12,
                padding: '6px 12px',
                borderRadius: 999,
                background: 'rgba(4, 8, 20, 0.85)',
                border: '1px solid var(--gold-border)',
                fontFamily: "'JetBrains Mono', monospace",
                fontSize: '0.72rem',
                color: 'var(--glacier)',
                pointerEvents: 'none',
              }}
            >
              {telemetry.bootState === 'loading-wasm'
                ? 'Instantiating v86.wasm JIT…'
                : 'Booting Linux 5.6 i686 + 9P2000 (/mnt/downloads)…'}
            </div>
          )}
        </div>
      )}

      {/* Interactive Guest Shell Bar & Quick Probes */}
      {peInfo.validPe32 && (
        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            gap: 8,
            paddingBlock: 8,
            paddingInline: 14,
            background: 'var(--pedestal, #081020)',
            borderBlockStart: '1px solid var(--border, rgba(148, 197, 255, 0.14))',
          }}
        >
          <form
            onSubmit={handleRunShellCommand}
            style={{ display: 'flex', flex: '1 1 260px', alignItems: 'center', gap: 6 }}
          >
            <Terminal size={13} style={{ color: 'var(--glacier)' }} />
            <input
              type="text"
              value={shellInput}
              onChange={(e) => setShellInput(e.target.value)}
              onFocus={() => setCapture(false)}
              placeholder={`Run x86 command on ${mountedPath}…`}
              aria-label="Send command to WASM x86 guest shell"
              style={{
                flex: 1,
                minHeight: 30,
                paddingInline: 10,
                borderRadius: 8,
                border: '1px solid var(--border)',
                background: 'rgba(4, 8, 20, 0.8)',
                color: 'var(--ink)',
                fontFamily: "'JetBrains Mono', monospace",
                fontSize: '0.76rem',
              }}
            />
            <button
              type="submit"
              className="btn btn-ghost"
              style={{ minHeight: 30, paddingBlock: 4, paddingInline: 10, fontSize: '0.75rem' }}
            >
              <Play size={11} /> Run
            </button>
          </form>

          <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 6 }}>
            <button
              type="button"
              className="btn btn-ghost"
              style={{ minHeight: 28, paddingBlock: 3, paddingInline: 9, fontSize: '0.73rem' }}
              onClick={() =>
                engineRef.current?.sendInteractiveCommand(
                  `/tmp/ammqr_pe32_exec "${mountedPath}" && /usr/bin/lua /tmp/ammqr_win32_loader.lua "${mountedPath}"`,
                  'vga',
                )
              }
            >
              <Cpu size={11} /> Probe PE32
            </button>
            <button
              type="button"
              className="btn btn-ghost"
              style={{ minHeight: 28, paddingBlock: 3, paddingInline: 9, fontSize: '0.73rem' }}
              onClick={() =>
                engineRef.current?.sendInteractiveCommand(`xxd -l 128 "${mountedPath}"`, 'vga')
              }
            >
              Hexdump
            </button>
            <button
              type="button"
              className="btn btn-ghost"
              style={{ minHeight: 28, paddingBlock: 3, paddingInline: 9, fontSize: '0.73rem' }}
              onClick={() => engineRef.current?.lockMouse()}
              title="Lock mouse pointer to x86 PS/2 adapter"
            >
              <MousePointer2 size={11} /> Pointer
            </button>
            <button
              type="button"
              className="btn btn-ghost"
              style={{ minHeight: 28, paddingBlock: 3, paddingInline: 9, fontSize: '0.73rem' }}
              onClick={() => setShowAbiInspector((v) => !v)}
            >
              <Layers size={11} /> {showAbiInspector ? 'Hide ABI' : 'Win32 ABI'}
            </button>
          </div>
        </div>
      )}

      {/* Live Guest-Extracted Win32 IAT & x86 Entry Disassembly Drawer */}
      {peInfo.validPe32 && showAbiInspector && report && (
        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fit, minmax(260px, 1fr))',
            gap: 12,
            paddingBlock: 10,
            paddingInline: 14,
            background: 'rgba(3, 7, 18, 0.92)',
            borderBlockStart: '1px solid var(--border, rgba(148, 197, 255, 0.14))',
            fontFamily: "'JetBrains Mono', monospace",
            fontSize: '0.72rem',
            maxHeight: 138,
            overflowY: 'auto',
          }}
        >
          <div>
            <div style={{ color: 'var(--glacier)', marginBlockEnd: 4, fontWeight: 600 }}>
              WIN32 IMPORT DIRECTORY ({report.imports.length} DLLs · ImageBase {report.imageBaseHex})
            </div>
            {report.imports.length === 0 ? (
              <div style={{ color: 'var(--muted)' }}>No static IAT imports (packed or standalone x86 image)</div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
                {report.imports.slice(0, 5).map((imp) => (
                  <div key={imp.dll} style={{ color: 'var(--ink)' }}>
                    <strong style={{ color: 'var(--verdigris)' }}>{imp.dll}</strong>{' '}
                    <span style={{ color: 'var(--muted)' }}>
                      ({imp.totalFunctions}): {imp.functions.slice(0, 3).join(', ')}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>

          <div>
            <div style={{ color: 'var(--glacier)', marginBlockEnd: 4, fontWeight: 600 }}>
              ENTRY-POINT x86-32 STREAM ({report.entryPointVaHex} · +{formatCompactCount(report.instructionsDelta)} instr)
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 2, color: 'var(--ink)' }}>
              {report.disassembly.slice(0, 5).map((line, idx) => (
                <div key={`${idx}-${line}`}>{line}</div>
              ))}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};

export default WasmX86Surface;
