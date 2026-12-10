/**
 * Ammqr OS — Tier A WASM x86 Controller & Session Bridge (`wasmX86Worker.ts`)
 * Provides a clean controller API & binary classifier for `TryLive.tsx` to route
 * 32-bit PE32 (0x014c) downloads into Tier A (`WasmX86Surface`) or 64-bit PE32+ (0x8664)
 * / escalated Win32 GUI apps into Tier B (Full Wine64 Cloud Bottle).
 */

import {
  WasmX86Engine,
  inspectPe32Binary,
  isPe32X86Binary,
  sanitizePe32Filename,
  buildNativeI386Pe32ProbeElf,
  GUEST_WIN32_LOADER_LUA,
  loadBrowserV86Constructor,
  type WasmX86EngineOptions,
  type WasmX86TelemetrySnapshot,
  type WasmX86BootState,
  type Pe32InspectionResult,
  type Pe32SectionSummary,
  type GuestPe32ExecutionReport,
  type GuestPe32ImportEntry,
  type V86InstanceLike,
  type V86Constructor,
} from './wasmX86Engine.ts';

export {
  WasmX86Engine,
  inspectPe32Binary,
  isPe32X86Binary,
  sanitizePe32Filename,
  buildNativeI386Pe32ProbeElf,
  GUEST_WIN32_LOADER_LUA,
  loadBrowserV86Constructor,
  type WasmX86EngineOptions,
  type WasmX86TelemetrySnapshot,
  type WasmX86BootState,
  type Pe32InspectionResult,
  type Pe32SectionSummary,
  type GuestPe32ExecutionReport,
  type GuestPe32ImportEntry,
  type V86InstanceLike,
  type V86Constructor,
};

export type ExeExecutionTierRoute =
  | {
      tier: 'tier-a-wasm-x86';
      inspection: Pe32InspectionResult;
      canEscalateToTierB: true;
    }
  | {
      tier: 'tier-b-wine64-cloud';
      inspection: Pe32InspectionResult;
      reason: string;
    }
  | {
      tier: 'unsupported';
      inspection: Pe32InspectionResult;
      reason: string;
    };

/**
 * Classifies a downloaded or imported `.exe` buffer for Ammqr OS's Dual-Tier Execution Architecture:
 *  - `Machine == 0x014c` (32-bit Intel i386 PE32) -> `tier-a-wasm-x86` (with optional 1-click escalation to Tier B)
 *  - `Machine == 0x8664` (64-bit AMD64 PE32+) -> `tier-b-wine64-cloud`
 */
export function classifyExeExecutionTier(
  filename: string,
  bytes: Uint8Array,
): ExeExecutionTierRoute {
  const inspection = inspectPe32Binary(filename, bytes);
  if (inspection.validPe32) {
    return {
      tier: 'tier-a-wasm-x86',
      inspection,
      canEscalateToTierB: true,
    };
  }
  if (inspection.isPe32Plus64Bit) {
    return {
      tier: 'tier-b-wine64-cloud',
      inspection,
      reason: '64-bit PE32+ (0x8664) binary requires Tier B Full Wine64 Cloud Bottle.',
    };
  }
  return {
    tier: 'unsupported',
    inspection,
    reason: inspection.reason ?? 'Not a valid PE32/PE32+ Windows executable.',
  };
}

/** Factory helper creating a managed WasmX86Engine controller instance. */
export function createWasmX86Controller(options: WasmX86EngineOptions = {}): WasmX86Engine {
  return new WasmX86Engine(options);
}
