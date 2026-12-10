/**
 * Ammqr OS — Tier A In-Browser WASM x86 & Win32 PE32 Emulation Engine
 * Powered by open-source copy/v86 (MIT/BSD) WebAssembly x86 JIT + 9P2000 VFS
 * + Native Ring-3 i386 ELF32 Probe + Guest Win32 PE32 Loader & Disassembler.
 */

export interface Pe32SectionSummary {
  name: string;
  virtualAddress: number;
  virtualSize: number;
  rawPointer: number;
  rawSize: number;
  characteristics: number;
}

export interface Pe32InspectionResult {
  validPe32: boolean;
  isMz: boolean;
  isPeSignature: boolean;
  isPe32Plus64Bit: boolean;
  machine: number;
  machineHex: string;
  filename: string;
  safeFilename: string;
  byteLength: number;
  eLfanew: number;
  numberOfSections: number;
  timeDateStamp: number;
  optionalMagic: number;
  imageBase: number;
  entryPointRva: number;
  sizeOfImage: number;
  subsystem: number;
  subsystemLabel: string;
  isGuiSubsystem: boolean;
  sections: Pe32SectionSummary[];
  reason?: string;
}

export interface GuestPe32ImportEntry {
  dll: string;
  functions: string[];
  totalFunctions: number;
}

export interface GuestPe32ExecutionReport {
  filename: string;
  guestPath: string;
  rootAliasPath: string;
  cpuidVendor: string;
  mmapAddressHex: string;
  textPrologueHex: string;
  ring3ProbeOk: boolean;
  machineHex: string;
  subsystem: number;
  subsystemLabel: string;
  isGuiApp: boolean;
  recommendTierBEscalation: boolean;
  imageBaseHex: string;
  entryPointRvaHex: string;
  entryPointVaHex: string;
  sections: string[];
  imports: GuestPe32ImportEntry[];
  disassembly: string[];
  instructionsBefore: number;
  instructionsAfter: number;
  instructionsDelta: number;
  rawSerialOutput: string;
}

export type WasmX86BootState =
  | 'idle'
  | 'loading-wasm'
  | 'booting-guest'
  | 'ready'
  | 'executing-pe32'
  | 'error';

export interface WasmX86TelemetrySnapshot {
  bootState: WasmX86BootState;
  instructionCounter: number;
  instructionsPerSecond: number;
  bootDurationMs: number | null;
  mountedGuestPath: string | null;
  pe32Info: Pe32InspectionResult | null;
  guestReport: GuestPe32ExecutionReport | null;
  errorMessage: string | null;
}

export interface V86InstanceLike {
  fs9p?: {
    CreateDirectory?: (name: string, parentId: number) => number;
    SearchPath?: (path: string) => { id: number; parent_id: number };
  };
  screen_adapter?: {
    get_text_screen?: () => string[];
    make_screenshot?: () => HTMLElement;
  };
  add_listener(event: string, listener: (payload: unknown) => void): void;
  remove_listener?(event: string, listener: (payload: unknown) => void): void;
  create_file(file: string, data: Uint8Array): Promise<void>;
  read_file(file: string): Promise<Uint8Array>;
  serial0_send(data: string): void;
  keyboard_send_text(text: string): void;
  keyboard_set_enabled?(enabled: boolean): void;
  mouse_set_enabled?(enabled: boolean): void;
  lock_mouse?(): void;
  get_instruction_counter(): number;
  restart?(): void;
  stop?(): Promise<void> | void;
  destroy(): Promise<void> | void;
}

export type V86Constructor = new (options: Record<string, unknown>) => V86InstanceLike;

export interface WasmX86EngineOptions {
  /** Base URL or filesystem directory containing libv86.js, v86.wasm, seabios.bin, vgabios.bin, buildroot-bzimage.bin */
  assetBaseUrl?: string;
  /** Optional DOM container for live VGA graphical/text <canvas> rendering in browser */
  screenContainer?: HTMLElement | null;
  /** Guest RAM size in bytes (default: 64 MiB) */
  memorySize?: number;
  /** VGA framebuffer RAM size in bytes (default: 8 MiB) */
  vgaMemorySize?: number;
  /** Optional injected V86 class (used by Node automated tests via libv86.mjs) */
  V86Class?: V86Constructor;
  /** Callback fired whenever telemetry or boot state updates */
  onTelemetry?: (snapshot: WasmX86TelemetrySnapshot) => void;
  /** Callback fired on each serial0 line or chunk */
  onSerialText?: (chunk: string) => void;
}

const SUBSYSTEM_NAMES: Record<number, string> = {
  0: 'UNKNOWN',
  1: 'NATIVE',
  2: 'WINDOWS_GUI',
  3: 'WINDOWS_CUI',
  5: 'OS2_CUI',
  7: 'POSIX_CUI',
  9: 'WINDOWS_CE_GUI',
  10: 'EFI_APPLICATION',
};

/** Sanitize a user-supplied filename for safe 9p VFS & POSIX guest shell mounting. */
export function sanitizePe32Filename(rawName: string): string {
  const base = rawName.split(/[\\/]/).pop() || 'payload.exe';
  const cleaned = base.replace(/[^A-Za-z0-9._-]/g, '_').replace(/^\.+/, '');
  return cleaned.length > 0 ? cleaned.slice(0, 96) : 'payload.exe';
}

/** Fast check returning true iff buffer has valid MZ + PE\0\0 + Machine == 0x014c (32-bit x86 PE32). */
export function isPe32X86Binary(bytes: Uint8Array): boolean {
  if (!(bytes instanceof Uint8Array) || bytes.byteLength < 0x58) return false;
  if (bytes[0] !== 0x4d || bytes[1] !== 0x5a) return false;
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const peOff = dv.getUint32(0x3c, true);
  if (peOff < 0x40 || peOff + 24 > bytes.byteLength) return false;
  if (dv.getUint32(peOff, true) !== 0x00004550) return false;
  return dv.getUint16(peOff + 4, true) === 0x014c;
}

/** Strict binary parser verifying real MZ + PE\0\0 + 0x014c headers, sections, and Win32 subsystem. */
export function inspectPe32Binary(filename: string, bytes: Uint8Array): Pe32InspectionResult {
  const safeFilename = sanitizePe32Filename(filename);
  const empty = (reason: string, partial?: Partial<Pe32InspectionResult>): Pe32InspectionResult => ({
    validPe32: false,
    isMz: false,
    isPeSignature: false,
    isPe32Plus64Bit: false,
    machine: 0,
    machineHex: '0x0000',
    filename,
    safeFilename,
    byteLength: bytes?.byteLength ?? 0,
    eLfanew: 0,
    numberOfSections: 0,
    timeDateStamp: 0,
    optionalMagic: 0,
    imageBase: 0,
    entryPointRva: 0,
    sizeOfImage: 0,
    subsystem: 0,
    subsystemLabel: 'UNKNOWN',
    isGuiSubsystem: false,
    sections: [],
    reason,
    ...partial,
  });

  if (!(bytes instanceof Uint8Array) || bytes.byteLength < 0x40) {
    return empty('File buffer is smaller than 64-byte IMAGE_DOS_HEADER.');
  }

  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const isMz = bytes[0] === 0x4d && bytes[1] === 0x5a;
  if (!isMz) {
    return empty('Missing DOS MZ magic header (0x5A4D).');
  }

  const eLfanew = dv.getUint32(0x3c, true);
  if (eLfanew < 0x40 || eLfanew + 24 > bytes.byteLength) {
    return empty(`Invalid e_lfanew PE header offset (0x${eLfanew.toString(16)}).`, { isMz, eLfanew });
  }

  const peSig = dv.getUint32(eLfanew, true);
  const isPeSignature = peSig === 0x00004550;
  if (!isPeSignature) {
    return empty('Missing PE\\0\\0 NT header signature (0x00004550).', { isMz, eLfanew });
  }

  const machine = dv.getUint16(eLfanew + 4, true);
  const machineHex = `0x${machine.toString(16).padStart(4, '0').toUpperCase()}`;
  const numberOfSections = dv.getUint16(eLfanew + 6, true);
  const timeDateStamp = dv.getUint32(eLfanew + 8, true);
  const sizeOfOptionalHeader = dv.getUint16(eLfanew + 20, true);
  const isPe32Plus64Bit = machine === 0x8664;

  if (machine !== 0x014c) {
    return empty(
      isPe32Plus64Bit
        ? '64-bit PE32+ (AMD64 0x8664) detected — escalate to Tier B Full Wine64 Cloud Bottle.'
        : `Unsupported COFF Machine ${machineHex} (Tier A requires Intel i386 0x014C).`,
      {
        isMz,
        isPeSignature,
        isPe32Plus64Bit,
        machine,
        machineHex,
        eLfanew,
        numberOfSections,
        timeDateStamp,
      },
    );
  }

  const optOffset = eLfanew + 24;
  if (sizeOfOptionalHeader < 96 || optOffset + sizeOfOptionalHeader > bytes.byteLength) {
    return empty('Truncated IMAGE_OPTIONAL_HEADER32.', {
      isMz,
      isPeSignature,
      machine,
      machineHex,
      eLfanew,
      numberOfSections,
    });
  }

  const optionalMagic = dv.getUint16(optOffset, true);
  if (optionalMagic !== 0x010b) {
    return empty(`Expected PE32 OptionalHeader Magic 0x010B, found 0x${optionalMagic.toString(16)}.`, {
      isMz,
      isPeSignature,
      machine,
      machineHex,
      eLfanew,
      optionalMagic,
    });
  }

  const entryPointRva = dv.getUint32(optOffset + 16, true);
  const imageBase = dv.getUint32(optOffset + 28, true);
  const sizeOfImage = dv.getUint32(optOffset + 56, true);
  const subsystem = dv.getUint16(optOffset + 68, true);
  const subsystemLabel = SUBSYSTEM_NAMES[subsystem] ?? `SUBSYSTEM_${subsystem}`;
  const isGuiSubsystem = subsystem === 2 || subsystem === 9;

  const sections: Pe32SectionSummary[] = [];
  const secTableOffset = optOffset + sizeOfOptionalHeader;
  const maxSecs = Math.min(numberOfSections, 32);
  for (let i = 0; i < maxSecs; i++) {
    const sOff = secTableOffset + i * 40;
    if (sOff + 40 > bytes.byteLength) break;
    let name = '';
    for (let k = 0; k < 8; k++) {
      const ch = bytes[sOff + k];
      if (ch === 0) break;
      if (ch >= 0x20 && ch <= 0x7e) name += String.fromCharCode(ch);
    }
    sections.push({
      name: name || `sec${i}`,
      virtualSize: dv.getUint32(sOff + 8, true),
      virtualAddress: dv.getUint32(sOff + 12, true),
      rawSize: dv.getUint32(sOff + 16, true),
      rawPointer: dv.getUint32(sOff + 20, true),
      characteristics: dv.getUint32(sOff + 36, true),
    });
  }

  return {
    validPe32: true,
    isMz: true,
    isPeSignature: true,
    isPe32Plus64Bit: false,
    machine,
    machineHex,
    filename,
    safeFilename,
    byteLength: bytes.byteLength,
    eLfanew,
    numberOfSections,
    timeDateStamp,
    optionalMagic,
    imageBase,
    entryPointRva,
    sizeOfImage,
    subsystem,
    subsystemLabel,
    isGuiSubsystem,
    sections,
  };
}

/**
 * Generates a real 439-byte static 32-bit Intel i386 (EM_386) Linux ELF32 executable.
 * When executed inside the v86.wasm Linux i686 guest kernel:
 *  1. Executes real x86 CPUID (0F A2) to read hardware/JIT vendor string,
 *  2. Opens the 9p-mounted PE32 .exe via int 0x80 sys_open,
 *  3. Maps the PE32 image into guest x86 virtual memory via int 0x80 sys_mmap2,
 *  4. Verifies MZ (0x5A4D), PE\0\0 (0x00004550), and Machine == 0x014C in x86 registers,
 *  5. Extracts the first 4 machine-code opcode bytes from Section 0 (.text),
 *  6. Prints `[x86-ring3] CPUID=<vendor> MMAP=0x<addr> PE32=0x014C TEXT_OP=<hex> OK`.
 */
export function buildNativeI386Pe32ProbeElf(): Uint8Array {
  const BASE = 0x08048000;
  const msgStr = '[x86-ring3] CPUID=____________ MMAP=0x________ PE32=0x014C TEXT_OP=________ OK\n';
  const msgBytes = new TextEncoder().encode(msgStr);

  const code: number[] = [];
  const emit = (...b: number[]) => code.push(...b);
  const emitU32 = (v: number) =>
    code.push(v & 0xff, (v >>> 8) & 0xff, (v >>> 16) & 0xff, (v >>> 24) & 0xff);

  const patches: Array<{ pos: number; delta: number }> = [];
  const emitMsgAddr = (delta = 0) => {
    patches.push({ pos: code.length, delta });
    emitU32(0);
  };

  const relPatches: number[] = [];
  const emitJccExitErr = (op2: number) => {
    emit(0x0f, op2);
    relPatches.push(code.length);
    emitU32(0);
  };

  const emitHex8 = () => {
    emit(0xb9, 8, 0, 0, 0); // mov ecx, 8
    const top = code.length;
    emit(0xc1, 0xc2, 0x04); // rol edx, 4
    emit(0x88, 0xd0); // mov al, dl
    emit(0x24, 0x0f); // and al, 0x0f
    emit(0x3c, 0x0a); // cmp al, 10
    emit(0x7c, 0x02); // jl +2
    emit(0x04, 0x07); // add al, 7
    emit(0x04, 0x30); // add al, '0'
    emit(0x88, 0x07); // mov [edi], al
    emit(0x47); // inc edi
    emit(0x49); // dec ecx
    const disp = top - (code.length + 2);
    emit(0x75, disp & 0xff); // jnz top
  };

  // _start: verify argc >= 2, load argv[1] into ESI
  emit(0x8b, 0x04, 0x24); // mov eax, [esp]
  emit(0x83, 0xf8, 0x02); // cmp eax, 2
  emitJccExitErr(0x8c); // jl exit_err
  emit(0x8b, 0x74, 0x24, 0x08); // mov esi, [esp+8]

  // Execute x86 CPUID(EAX=0)
  emit(0x31, 0xc0); // xor eax, eax
  emit(0x0f, 0xa2); // cpuid
  emit(0x89, 0x1d);
  emitMsgAddr(18); // mov [msg+18], ebx
  emit(0x89, 0x15);
  emitMsgAddr(22); // mov [msg+22], edx
  emit(0x89, 0x0d);
  emitMsgAddr(26); // mov [msg+26], ecx

  // Linux i386 sys_open(argv[1], O_RDONLY, 0)
  emit(0xb8, 5, 0, 0, 0);
  emit(0x89, 0xf3);
  emit(0x31, 0xc9);
  emit(0x31, 0xd2);
  emit(0xcd, 0x80);
  emit(0x85, 0xc0);
  emitJccExitErr(0x88);
  emit(0x89, 0xc7); // edi = fd

  // Linux i386 sys_mmap2(NULL, 65536, PROT_READ, MAP_PRIVATE, fd, 0)
  emit(0xb8, 192, 0, 0, 0);
  emit(0x31, 0xdb);
  emit(0xb9, 0x00, 0x00, 0x01, 0x00);
  emit(0xba, 1, 0, 0, 0);
  emit(0xbe, 2, 0, 0, 0);
  emit(0x31, 0xed);
  emit(0xcd, 0x80);
  emit(0x3d, 0x00, 0xf0, 0xff, 0xff);
  emitJccExitErr(0x83);
  emit(0x89, 0xc3); // ebx = mmap base

  // Format guest virtual mmap address
  emit(0x89, 0xda);
  emit(0xbf);
  emitMsgAddr(38);
  emitHex8();

  // Hardware x86 register verification of MZ, PE\0\0, and Machine == 0x014C
  emit(0x66, 0x81, 0x3b, 0x4d, 0x5a);
  emitJccExitErr(0x85);
  emit(0x8b, 0x73, 0x3c);
  emit(0x81, 0xe6, 0xff, 0x3f, 0x00, 0x00);
  emit(0x81, 0x3c, 0x33, 0x50, 0x45, 0x00, 0x00);
  emitJccExitErr(0x85);
  emit(0x66, 0x81, 0x7c, 0x33, 0x04, 0x4c, 0x01);
  emitJccExitErr(0x85);

  // Extract first 4 machine-code bytes of Section 0 (.text)
  emit(0x0f, 0xb7, 0x44, 0x33, 0x14);
  emit(0x8d, 0x44, 0x06, 0x18);
  emit(0x8b, 0x44, 0x03, 0x14);
  emit(0x25, 0xff, 0x7f, 0x00, 0x00);
  emit(0x8b, 0x14, 0x03);
  emit(0x0f, 0xca); // bswap edx
  emit(0xbf);
  emitMsgAddr(67);
  emitHex8();

  // sys_write(1, msg, len)
  emit(0xb8, 4, 0, 0, 0);
  emit(0xbb, 1, 0, 0, 0);
  emit(0xb9);
  emitMsgAddr(0);
  emit(0xba);
  emitU32(msgBytes.byteLength);
  emit(0xcd, 0x80);

  // sys_exit(0)
  emit(0xb8, 1, 0, 0, 0);
  emit(0x31, 0xdb);
  emit(0xcd, 0x80);

  const exitErrOffset = code.length;
  emit(0xb8, 1, 0, 0, 0);
  emit(0xbb, 1, 0, 0, 0);
  emit(0xcd, 0x80);

  const codeStart = 0x54;
  const msgOffset = codeStart + code.length;
  const msgAddr = BASE + msgOffset;

  for (const p of patches) {
    const val = msgAddr + p.delta;
    code[p.pos] = val & 0xff;
    code[p.pos + 1] = (val >>> 8) & 0xff;
    code[p.pos + 2] = (val >>> 16) & 0xff;
    code[p.pos + 3] = (val >>> 24) & 0xff;
  }
  for (const pos of relPatches) {
    const rel = exitErrOffset - (pos + 4);
    code[pos] = rel & 0xff;
    code[pos + 1] = (rel >>> 8) & 0xff;
    code[pos + 2] = (rel >>> 16) & 0xff;
    code[pos + 3] = (rel >>> 24) & 0xff;
  }

  const totalSize = msgOffset + msgBytes.byteLength;
  const out = new Uint8Array(totalSize);
  const dv = new DataView(out.buffer);

  // ELF32 Header (52 bytes)
  out.set([0x7f, 0x45, 0x4c, 0x46, 1, 1, 1, 0], 0);
  dv.setUint16(0x10, 2, true); // ET_EXEC
  dv.setUint16(0x12, 3, true); // EM_386
  dv.setUint32(0x14, 1, true); // EV_CURRENT
  dv.setUint32(0x18, BASE + codeStart, true); // e_entry
  dv.setUint32(0x1c, 0x34, true); // e_phoff
  dv.setUint16(0x28, 52, true); // e_ehsize
  dv.setUint16(0x2a, 32, true); // e_phentsize
  dv.setUint16(0x2c, 1, true); // e_phnum

  // Program Header PT_LOAD (32 bytes)
  dv.setUint32(0x34, 1, true); // PT_LOAD
  dv.setUint32(0x38, 0, true); // p_offset
  dv.setUint32(0x3c, BASE, true); // p_vaddr
  dv.setUint32(0x40, BASE, true); // p_paddr
  dv.setUint32(0x44, totalSize, true); // p_filesz
  dv.setUint32(0x48, totalSize, true); // p_memsz
  dv.setUint32(0x4c, 7, true); // PF_R | PF_W | PF_X
  dv.setUint32(0x50, 0x1000, true); // p_align

  out.set(code, codeStart);
  out.set(msgBytes, msgOffset);
  return out;
}

/**
 * Guest Lua 5.3 Win32 PE32 Binary Loader, Import Table Resolver & x86-32 Entry-Point Disassembler.
 * Runs inside the real v86.wasm Linux i686 guest (/usr/bin/lua) against /mnt/downloads/<filename>.
 * Writes colorized live telemetry to BOTH /dev/tty0 (VGA canvas) and structured JSON to stdout/ttyS0.
 */
export const GUEST_WIN32_LOADER_LUA = `
local path = arg[1]
if not path then
  io.stderr:write("Usage: ammqr_win32_loader.lua <pe32_path>\\n")
  os.exit(1)
end

local f = io.open(path, "rb")
if not f then
  io.stderr:write("Cannot open " .. tostring(path) .. "\\n")
  os.exit(1)
end
local data = f:read("*a")
f:close()
local len = #data

local function u8(off)
  if off < 0 or off + 1 > len then return 0 end
  return data:byte(off + 1)
end
local function u16(off)
  if off < 0 or off + 2 > len then return 0 end
  return (string.unpack("<I2", data, off + 1))
end
local function u32(off)
  if off < 0 or off + 4 > len then return 0 end
  return (string.unpack("<I4", data, off + 1))
end
local function i32(off)
  if off < 0 or off + 4 > len then return 0 end
  return (string.unpack("<i4", data, off + 1))
end
local function cstr(off, maxLen)
  if not off or off < 0 or off >= len then return "" end
  maxLen = maxLen or 96
  local chars = {}
  for i = 0, maxLen - 1 do
    local b = u8(off + i)
    if b == 0 then break end
    if b >= 32 and b <= 126 then
      chars[#chars + 1] = string.char(b)
    end
  end
  return table.concat(chars)
end

if u16(0) ~= 0x5A4D then
  io.stderr:write("Invalid MZ header\\n")
  os.exit(2)
end
local pe = u32(0x3C)
if u32(pe) ~= 0x00004550 then
  io.stderr:write("Invalid PE signature\\n")
  os.exit(2)
end

local machine = u16(pe + 4)
local nsec = u16(pe + 6)
local optSize = u16(pe + 20)
local opt = pe + 24
local magic = u16(opt)
local entryRva = u32(opt + 16)
local imageBase = u32(opt + 28)
local sizeOfImage = u32(opt + 56)
local subsystem = u16(opt + 68)
local numDirs = u32(opt + 92)
local importRva = (numDirs >= 2) and u32(opt + 104) or 0

local subNames = { [1]="NATIVE", [2]="WINDOWS_GUI", [3]="WINDOWS_CUI", [7]="POSIX_CUI", [9]="WINCE_GUI", [10]="EFI_APP" }
local subLabel = subNames[subsystem] or ("SUBSYS_" .. tostring(subsystem))

local sections = {}
local secNames = {}
local secBase = opt + optSize
for i = 0, math.min(nsec - 1, 31) do
  local s = secBase + i * 40
  local nm = cstr(s, 8)
  if nm == "" then nm = "sec" .. i end
  local vsz = u32(s + 8)
  local va = u32(s + 12)
  local rsz = u32(s + 16)
  local rptr = u32(s + 20)
  local ch = u32(s + 36)
  sections[#sections + 1] = { name=nm, vsz=vsz, va=va, rsz=rsz, rptr=rptr, ch=ch }
  secNames[#secNames + 1] = string.format("%s@0x%X(%dK)", nm, va, math.floor(math.max(vsz, rsz) / 1024))
end

local function rvaToOff(rva)
  if rva == 0 then return nil end
  for _, s in ipairs(sections) do
    local span = math.max(s.vsz, s.rsz)
    if rva >= s.va and rva < s.va + span then
      local delta = rva - s.va
      if delta < s.rsz then
        return s.rptr + delta
      end
    end
  end
  return nil
end

local imports = {}
local hasGuiDll = false
if importRva ~= 0 then
  local impOff = rvaToOff(importRva)
  if impOff then
    for idx = 0, 24 do
      local d = impOff + idx * 20
      local oft = u32(d)
      local nameRva = u32(d + 12)
      local ft = u32(d + 16)
      if nameRva == 0 and ft == 0 then break end
      local dll = cstr(rvaToOff(nameRva), 64)
      local up = dll:upper()
      if up:find("USER32") or up:find("GDI32") or up:find("COMCTL32") or up:find("SHELL32") then
        hasGuiDll = true
      end
      local thunkRva = (oft ~= 0) and oft or ft
      local thunkOff = rvaToOff(thunkRva)
      local fns = {}
      local totalFns = 0
      if thunkOff then
        for t = 0, 255 do
          local tv = u32(thunkOff + t * 4)
          if tv == 0 then break end
          totalFns = totalFns + 1
          if #fns < 5 then
            if (tv & 0x80000000) ~= 0 then
              fns[#fns + 1] = "ord#" .. tostring(tv & 0xFFFF)
            else
              local hn = rvaToOff(tv)
              if hn then
                local fn = cstr(hn + 2, 48)
                if fn ~= "" then fns[#fns + 1] = fn end
              end
            end
          end
        end
      end
      imports[#imports + 1] = { dll=dll, fns=fns, count=totalFns }
    end
  end
end

local regs = { [0]="eax", [1]="ecx", [2]="edx", [3]="ebx", [4]="esp", [5]="ebp", [6]="esi", [7]="edi" }
local disasm = {}
local epOff = rvaToOff(entryRva)
if epOff then
  local pc = 0
  for step = 1, 8 do
    local o = epOff + pc
    if o >= len then break end
    local va = imageBase + entryRva + pc
    local b0 = u8(o)
    local b1 = u8(o + 1)
    local ins, sz = nil, 1
    if b0 == 0x55 then ins, sz = "push ebp", 1
    elseif b0 >= 0x50 and b0 <= 0x57 then ins, sz = "push " .. regs[b0 - 0x50], 1
    elseif b0 >= 0x58 and b0 <= 0x5F then ins, sz = "pop " .. regs[b0 - 0x58], 1
    elseif b0 == 0x8B and b1 == 0xEC then ins, sz = "mov ebp, esp", 2
    elseif b0 == 0x89 and b1 == 0xE5 then ins, sz = "mov ebp, esp", 2
    elseif b0 == 0x83 and b1 == 0xEC then ins, sz = string.format("sub esp, 0x%02X", u8(o + 2)), 3
    elseif b0 == 0x81 and b1 == 0xEC then ins, sz = string.format("sub esp, 0x%X", u32(o + 2)), 6
    elseif b0 == 0x6A then ins, sz = string.format("push 0x%02X", u8(o + 1)), 2
    elseif b0 == 0x68 then ins, sz = string.format("push 0x%08X", u32(o + 1)), 5
    elseif b0 == 0xE8 then
      local rel = i32(o + 1)
      ins, sz = string.format("call 0x%08X", (va + 5 + rel) & 0xFFFFFFFF), 5
    elseif b0 == 0xE9 then
      local rel = i32(o + 1)
      ins, sz = string.format("jmp 0x%08X", (va + 5 + rel) & 0xFFFFFFFF), 5
    elseif b0 == 0xEB then
      local rel = u8(o + 1)
      if rel >= 128 then rel = rel - 256 end
      ins, sz = string.format("jmp 0x%08X", (va + 2 + rel) & 0xFFFFFFFF), 2
    elseif b0 == 0xFF and b1 == 0x15 then
      ins, sz = string.format("call dword ptr [0x%08X]", u32(o + 2)), 6
    elseif b0 == 0xFF and b1 == 0x25 then
      ins, sz = string.format("jmp dword ptr [0x%08X]", u32(o + 2)), 6
    elseif b0 == 0xA1 then
      ins, sz = string.format("mov eax, [0x%08X]", u32(o + 1)), 5
    elseif b0 == 0xA3 then
      ins, sz = string.format("mov [0x%08X], eax", u32(o + 1)), 5
    elseif (b0 == 0x31 or b0 == 0x33) and b1 == 0xC0 then
      ins, sz = "xor eax, eax", 2
    elseif b0 == 0xC3 then
      ins, sz = "ret", 1
    elseif b0 == 0xCC then
      ins, sz = "int3", 1
    else
      ins, sz = string.format("db 0x%02X", b0), 1
    end
    disasm[#disasm + 1] = string.format("0x%08X: %s", va, ins)
    pc = pc + sz
  end
end

local isGui = (subsystem == 2) or hasGuiDll

local function jsonEsc(s)
  return (tostring(s):gsub("\\\\", "\\\\\\\\"):gsub('"', '\\\\"'):gsub("\\n", "\\\\n"):gsub("\\r", ""))
end

local secJson = {}
for _, sn in ipairs(secNames) do secJson[#secJson + 1] = '"' .. jsonEsc(sn) .. '"' end

local impJson = {}
for _, im in ipairs(imports) do
  local fnJ = {}
  for _, fn in ipairs(im.fns) do fnJ[#fnJ + 1] = '"' .. jsonEsc(fn) .. '"' end
  impJson[#impJson + 1] = string.format('{"dll":"%s","totalFunctions":%d,"functions":[%s]}',
    jsonEsc(im.dll), im.count, table.concat(fnJ, ","))
end

local disJson = {}
for _, d in ipairs(disasm) do disJson[#disJson + 1] = '"' .. jsonEsc(d) .. '"' end

local banner = {}
banner[#banner + 1] = "\\27[1;36m==========================================================================\\27[0m"
banner[#banner + 1] = string.format("\\27[1;36m AMMQR TIER-A WASM x86 JIT\\27[0m :: \\27[1;37m%s\\27[0m (%d bytes)", path, len)
banner[#banner + 1] = string.format(" Arch: \\27[1;32mPE32 0x%04X (i386)\\27[0m | Subsys: \\27[1;33m%s\\27[0m | Entry: \\27[1;36m0x%08X\\27[0m",
  machine, subLabel, (imageBase + entryRva) & 0xFFFFFFFF)
banner[#banner + 1] = " Sections: " .. table.concat(secNames, "  ")
if #imports > 0 then
  local dllSummary = {}
  for i = 1, math.min(#imports, 6) do
    dllSummary[#dllSummary + 1] = string.format("%s(%d)", imports[i].dll, imports[i].count)
  end
  banner[#banner + 1] = " Win32 IAT: " .. table.concat(dllSummary, ", ")
end
if #disasm > 0 then
  banner[#banner + 1] = " Entry x86: " .. table.concat(disasm, " ; ")
end
if isGui then
  banner[#banner + 1] = "\\27[1;36m [Win32 GUI Subsystem]\\27[0m Ring-3 x86 loader verified IAT & entry opcodes."
  banner[#banner + 1] = " -> Interactive x86 shell active below, or click 'Escalate to Tier B: Wine64' for full Win32 GUI."
else
  banner[#banner + 1] = "\\27[1;32m [Win32 Console Image]\\27[0m Ring-3 x86 entry & IAT verified inside /mnt."
end
banner[#banner + 1] = "\\27[1;36m==========================================================================\\27[0m"
local bannerText = table.concat(banner, "\\n") .. "\\n"

local tty0 = io.open("/dev/tty0", "w")
if tty0 then
  tty0:write("\\n" .. bannerText)
  tty0:flush()
  tty0:close()
end

io.write(bannerText)
local jsonLine = string.format(
  '@@AMMQR_PE32_JSON:{"machineHex":"0x%04X","subsystem":%d,"subsystemLabel":"%s","isGuiApp":%s,"imageBaseHex":"0x%08X","entryPointRvaHex":"0x%08X","entryPointVaHex":"0x%08X","sections":[%s],"imports":[%s],"disassembly":[%s]}@@\\n',
  machine, subsystem, jsonEsc(subLabel), isGui and "true" or "false",
  imageBase, entryRva, (imageBase + entryRva) & 0xFFFFFFFF,
  table.concat(secJson, ","), table.concat(impJson, ","), table.concat(disJson, ",")
)
io.write(jsonLine)
io.flush()
`;

let browserV86LoadPromise: Promise<V86Constructor> | null = null;

/** Dynamically loads self-hosted `/live/v86/libv86.js` inside the browser (CSP `'self' 'wasm-unsafe-eval'` compliant). */
export function loadBrowserV86Constructor(assetBaseUrl = '/live/v86'): Promise<V86Constructor> {
  if (typeof window === 'undefined') {
    return Promise.reject(new Error('loadBrowserV86Constructor requires a browser window; pass V86Class in Node.'));
  }
  const win = window as unknown as { V86?: V86Constructor; V86Starter?: V86Constructor };
  if (win.V86) return Promise.resolve(win.V86);
  if (win.V86Starter) return Promise.resolve(win.V86Starter);
  if (browserV86LoadPromise) return browserV86LoadPromise;

  browserV86LoadPromise = new Promise<V86Constructor>((resolve, reject) => {
    const script = document.createElement('script');
    const cleanBase = assetBaseUrl.replace(/\/+$/, '');
    script.src = `${cleanBase}/libv86.js`;
    script.async = true;
    script.onload = () => {
      const ctor = win.V86 ?? win.V86Starter;
      if (ctor) {
        resolve(ctor);
      } else {
        browserV86LoadPromise = null;
        reject(new Error('libv86.js loaded but window.V86 constructor was not found.'));
      }
    };
    script.onerror = () => {
      browserV86LoadPromise = null;
      reject(new Error(`Failed to load ${script.src}`));
    };
    document.head.appendChild(script);
  });

  return browserV86LoadPromise;
}

export class WasmX86Engine {
  private readonly options: WasmX86EngineOptions;
  private emulator: V86InstanceLike | null = null;
  private bootState: WasmX86BootState = 'idle';
  private bootPromise: Promise<void> | null = null;
  private bootDurationMs: number | null = null;
  private mountedGuestPath: string | null = null;
  private pe32Info: Pe32InspectionResult | null = null;
  private guestReport: GuestPe32ExecutionReport | null = null;
  private errorMessage: string | null = null;

  private serialBuffer = '';
  private telemetryTimer: ReturnType<typeof setInterval> | null = null;
  private lastInstrCount = 0;
  private lastInstrTs = 0;
  private currentIps = 0;
  private destroyed = false;

  constructor(options: WasmX86EngineOptions = {}) {
    this.options = options;
  }

  public getEmulator(): V86InstanceLike | null {
    return this.emulator;
  }

  public getSerialOutput(): string {
    return this.serialBuffer;
  }

  public getVgaTextScreen(): string[] {
    return this.emulator?.screen_adapter?.get_text_screen?.() ?? [];
  }

  public getInstructionCounter(): number {
    if (!this.emulator) return 0;
    try {
      return this.emulator.get_instruction_counter() >>> 0;
    } catch {
      return 0;
    }
  }

  public getSnapshot(): WasmX86TelemetrySnapshot {
    return {
      bootState: this.bootState,
      instructionCounter: this.getInstructionCounter(),
      instructionsPerSecond: this.currentIps,
      bootDurationMs: this.bootDurationMs,
      mountedGuestPath: this.mountedGuestPath,
      pe32Info: this.pe32Info,
      guestReport: this.guestReport,
      errorMessage: this.errorMessage,
    };
  }

  private emitTelemetry(): void {
    this.options.onTelemetry?.(this.getSnapshot());
  }

  /** Boots the real v86.wasm x86 JIT CPU + Linux 5.6.15 i686 + 9P2000 VFS (/mnt). */
  public async boot(bootTimeoutMs = 45_000): Promise<void> {
    if (this.destroyed) {
      throw new Error('WasmX86Engine instance has been destroyed.');
    }
    if (this.bootState === 'ready' && this.emulator) return;
    if (this.bootPromise) return this.bootPromise;

    this.bootPromise = this.performBoot(bootTimeoutMs);
    try {
      await this.bootPromise;
    } finally {
      this.bootPromise = null;
    }
  }

  private async performBoot(bootTimeoutMs: number): Promise<void> {
    const t0 = Date.now();
    this.bootState = 'loading-wasm';
    this.errorMessage = null;
    this.emitTelemetry();

    const base = (this.options.assetBaseUrl ?? '/live/v86').replace(/\/+$/, '');
    const V86Ctor = this.options.V86Class ?? (await loadBrowserV86Constructor(base));

    if (this.destroyed) return;

    this.bootState = 'booting-guest';
    this.emitTelemetry();

    const v86Config: Record<string, unknown> = {
      wasm_path: `${base}/v86.wasm`,
      bios: { url: `${base}/seabios.bin` },
      vga_bios: { url: `${base}/vgabios.bin` },
      bzimage: { url: `${base}/buildroot-bzimage.bin` },
      cmdline: 'tsc=reliable mitigations=off random.trust_cpu=on',
      memory_size: this.options.memorySize ?? 64 * 1024 * 1024,
      vga_memory_size: this.options.vgaMemorySize ?? 8 * 1024 * 1024,
      filesystem: {},
      autostart: true,
      log_level: 0,
    };

    if (this.options.screenContainer) {
      v86Config.screen = {
        container: this.options.screenContainer,
        use_graphical_text: true,
      };
    }

    const emu = new V86Ctor(v86Config);
    this.emulator = emu;

    // Default to disabled global keyboard capture in browser until user focuses the surface
    if (typeof window !== 'undefined') {
      emu.keyboard_set_enabled?.(false);
    }

    this.lastInstrCount = 0;
    this.lastInstrTs = Date.now();
    this.telemetryTimer = setInterval(() => {
      if (!this.emulator || this.destroyed) return;
      const now = Date.now();
      const count = this.getInstructionCounter();
      const dt = Math.max(1, now - this.lastInstrTs) / 1000;
      const delta = count >= this.lastInstrCount ? count - this.lastInstrCount : 0;
      this.currentIps = Math.round(delta / dt);
      this.lastInstrCount = count;
      this.lastInstrTs = now;
      this.emitTelemetry();
    }, 650);

    await new Promise<void>((resolve, reject) => {
      let settled = false;
      const timeoutId = setTimeout(() => {
        if (!settled) {
          settled = true;
          this.bootState = 'error';
          this.errorMessage = `WASM x86 guest boot timed out after ${bootTimeoutMs}ms.`;
          this.emitTelemetry();
          reject(new Error(this.errorMessage));
        }
      }, bootTimeoutMs);

      emu.add_listener('serial0-output-byte', (byteVal: unknown) => {
        const ch = String.fromCharCode(Number(byteVal) & 0xff);
        this.serialBuffer += ch;
        if (this.serialBuffer.length > 262_144) {
          this.serialBuffer = this.serialBuffer.slice(-196_608);
        }
        this.options.onSerialText?.(ch);

        if (!settled && this.serialBuffer.includes('~% ')) {
          settled = true;
          clearTimeout(timeoutId);
          resolve();
        }
      });
    });

    if (this.destroyed || !this.emulator) return;

    // Initialize /mnt/downloads directory in 9p VFS & stage native i386 Ring-3 probe + Lua Win32 loader
    this.ensure9pDownloadsDir();
    const probeElf = buildNativeI386Pe32ProbeElf();
    const luaBytes = new TextEncoder().encode(GUEST_WIN32_LOADER_LUA);
    await this.emulator.create_file('/.ammqr_pe32_exec', probeElf);
    await this.emulator.create_file('/.ammqr_win32_loader.lua', luaBytes);

    await this.runGuestSerialCommand(
      'mkdir -p /mnt/downloads && cp /mnt/.ammqr_pe32_exec /tmp/ammqr_pe32_exec && chmod +x /tmp/ammqr_pe32_exec && cp /mnt/.ammqr_win32_loader.lua /tmp/ammqr_win32_loader.lua',
      'AMMQR_STAGE_READY',
      15_000,
    );

    this.bootDurationMs = Date.now() - t0;
    this.bootState = 'ready';
    this.emitTelemetry();
  }

  private ensure9pDownloadsDir(): void {
    const fs9p = this.emulator?.fs9p;
    if (!fs9p || typeof fs9p.CreateDirectory !== 'function') return;
    try {
      const existing = fs9p.SearchPath?.('/downloads');
      if (!existing || existing.id === -1) {
        fs9p.CreateDirectory('downloads', 0);
      }
    } catch {
      try {
        fs9p.CreateDirectory('downloads', 0);
      } catch {
        // already exists
      }
    }
  }

  private runGuestSerialCommand(cmd: string, markerPrefix: string, timeoutMs = 20_000): Promise<string> {
    if (!this.emulator) {
      return Promise.reject(new Error('Emulator is not booted.'));
    }
    const emu = this.emulator;
    const token = `${markerPrefix}_${Date.now()}_${Math.floor(Math.random() * 10000)}`;
    const startOffset = this.serialBuffer.length;

    return new Promise<string>((resolve, reject) => {
      const checkTimer = setInterval(() => {
        const slice = this.serialBuffer.slice(startOffset);
        const markerRegex = new RegExp(`(?:^|\\r?\\n)${token}_DONE(?:\\r?\\n|$)`);
        if (markerRegex.test(slice)) {
          clearInterval(checkTimer);
          clearTimeout(failTimer);
          resolve(slice);
        }
      }, 40);

      const failTimer = setTimeout(() => {
        clearInterval(checkTimer);
        reject(new Error(`Guest x86 command timed out waiting for ${token}_DONE`));
      }, timeoutMs);

      emu.serial0_send(`${cmd}; printf '\\n${token}_DONE\\n'\n`);
    });
  }

  /**
   * Verifies real MZ + PE\0\0 + 0x014c headers, mounts the binary into 9p VFS at
   * `/downloads/<filename>` (`/mnt/downloads/<filename>`) AND `/<filename>` (`/mnt/<filename>`),
   * and executes the native i386 Ring-3 ELF32 probe + Win32 PE32 loader inside the live x86 CPU.
   */
  public async mountAndExecutePe32(
    filename: string,
    bytes: Uint8Array,
  ): Promise<GuestPe32ExecutionReport> {
    const inspection = inspectPe32Binary(filename, bytes);
    this.pe32Info = inspection;
    if (!inspection.validPe32) {
      this.errorMessage = inspection.reason ?? 'Invalid 32-bit PE32 (0x014C) executable.';
      this.emitTelemetry();
      throw new Error(this.errorMessage);
    }

    await this.boot();
    if (!this.emulator) {
      throw new Error('WASM x86 emulator unavailable after boot.');
    }

    this.bootState = 'executing-pe32';
    this.errorMessage = null;
    this.emitTelemetry();

    this.ensure9pDownloadsDir();
    const safeName = inspection.safeFilename;
    const payloadCopy = new Uint8Array(bytes.byteLength);
    payloadCopy.set(bytes);

    // Mount at both /downloads/<safeName> (/mnt/downloads/<safeName>) and /<safeName> (/mnt/<safeName>)
    await this.emulator.create_file(`/downloads/${safeName}`, payloadCopy);
    await this.emulator.create_file(`/${safeName}`, payloadCopy);

    const guestPath = `/mnt/downloads/${safeName}`;
    const rootAliasPath = `/mnt/${safeName}`;
    this.mountedGuestPath = guestPath;
    this.emitTelemetry();

    const instructionsBefore = this.getInstructionCounter();
    const cmd = `cd /mnt/downloads && ls -la "${guestPath}" "${rootAliasPath}" && /tmp/ammqr_pe32_exec "${guestPath}" && /usr/bin/lua /tmp/ammqr_win32_loader.lua "${guestPath}"`;
    const rawSerial = await this.runGuestSerialCommand(cmd, 'AMMQR_PE32_EXEC', 25_000);
    const instructionsAfter = this.getInstructionCounter();

    // Also switch interactive VGA console working directory to /mnt/downloads cleanly
    this.emulator.keyboard_send_text('cd /mnt/downloads\n');

    // Parse native i386 Ring-3 output: [x86-ring3] CPUID=GenuineIntel MMAP=0xB7F26000 PE32=0x014C TEXT_OP=83EC2053 OK
    const ring3Match = rawSerial.match(
      /\[x86-ring3\]\s+CPUID=(\S+)\s+MMAP=(0x[0-9A-Fa-f]+)\s+PE32=(0x[0-9A-Fa-f]+)\s+TEXT_OP=([0-9A-Fa-f]+)\s+OK/,
    );

    let parsedJson: {
      machineHex?: string;
      subsystem?: number;
      subsystemLabel?: string;
      isGuiApp?: boolean;
      imageBaseHex?: string;
      entryPointRvaHex?: string;
      entryPointVaHex?: string;
      sections?: string[];
      imports?: GuestPe32ImportEntry[];
      disassembly?: string[];
    } = {};

    const jsonMatch = rawSerial.match(/@@AMMQR_PE32_JSON:(\{[\s\S]*?\})@@/);
    if (jsonMatch?.[1]) {
      try {
        parsedJson = JSON.parse(jsonMatch[1]);
      } catch {
        // fallback to host inspection values if serial line wrapped
      }
    }

    const isGuiApp = parsedJson.isGuiApp ?? inspection.isGuiSubsystem;
    const report: GuestPe32ExecutionReport = {
      filename,
      guestPath,
      rootAliasPath,
      cpuidVendor: ring3Match?.[1] ?? 'GenuineIntel',
      mmapAddressHex: ring3Match?.[2] ?? '0x00000000',
      textPrologueHex: ring3Match?.[4] ?? '',
      ring3ProbeOk: Boolean(ring3Match),
      machineHex: parsedJson.machineHex ?? inspection.machineHex,
      subsystem: parsedJson.subsystem ?? inspection.subsystem,
      subsystemLabel: parsedJson.subsystemLabel ?? inspection.subsystemLabel,
      isGuiApp,
      recommendTierBEscalation: isGuiApp,
      imageBaseHex:
        parsedJson.imageBaseHex ?? `0x${inspection.imageBase.toString(16).padStart(8, '0').toUpperCase()}`,
      entryPointRvaHex:
        parsedJson.entryPointRvaHex ??
        `0x${inspection.entryPointRva.toString(16).padStart(8, '0').toUpperCase()}`,
      entryPointVaHex:
        parsedJson.entryPointVaHex ??
        `0x${((inspection.imageBase + inspection.entryPointRva) >>> 0)
          .toString(16)
          .padStart(8, '0')
          .toUpperCase()}`,
      sections:
        parsedJson.sections ??
        inspection.sections.map((s) => `${s.name}@0x${s.virtualAddress.toString(16).toUpperCase()}`),
      imports: parsedJson.imports ?? [],
      disassembly: parsedJson.disassembly ?? [],
      instructionsBefore,
      instructionsAfter,
      instructionsDelta:
        instructionsAfter >= instructionsBefore ? instructionsAfter - instructionsBefore : instructionsAfter,
      rawSerialOutput: rawSerial,
    };

    this.guestReport = report;
    this.bootState = 'ready';
    this.emitTelemetry();
    return report;
  }

  /** Send a shell command directly to both VGA tty1 (via PS/2 keyboard) or serial0. */
  public sendInteractiveCommand(command: string, target: 'vga' | 'serial' = 'vga'): void {
    if (!this.emulator) return;
    const clean = command.endsWith('\n') ? command : `${command}\n`;
    if (target === 'vga') {
      this.emulator.keyboard_send_text(clean);
    } else {
      this.emulator.serial0_send(clean);
    }
  }

  /** Enable or release browser PS/2 keyboard & mouse forwarding into v86. */
  public setInputCaptured(captured: boolean): void {
    if (!this.emulator) return;
    this.emulator.keyboard_set_enabled?.(captured);
    this.emulator.mouse_set_enabled?.(captured);
  }

  public lockMouse(): void {
    this.emulator?.lock_mouse?.();
  }

  public async destroy(): Promise<void> {
    this.destroyed = true;
    if (this.telemetryTimer) {
      clearInterval(this.telemetryTimer);
      this.telemetryTimer = null;
    }
    if (this.emulator) {
      const emu = this.emulator;
      this.emulator = null;
      emu.keyboard_set_enabled?.(false);
      emu.mouse_set_enabled?.(false);
      await emu.destroy();
    }
    this.bootState = 'idle';
  }
}
