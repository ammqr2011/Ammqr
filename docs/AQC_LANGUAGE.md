# `aqc` Language & Dual-Arch ELF64 Compiler Reference (Ammqr OS v1.0.0)

**Implementation:** [`libs/ammqr-core/src/aqc.rs`](../libs/ammqr-core/src/aqc.rs) (`#![no_std]`, `#![forbid(unsafe_code)]`)  
**Interactive Invocations:** Bare-metal `aqsh` (`aqc <file.aq>`), WebAssembly `ShellX` (`aqc <expr|file>`), and `ammqr_core::aqc::compile(...)`.

---

## 1. Overview
`aqc` is Ammqr OS 1.0's built-in, zero-dependency, memory-safe compiler that compiles `.aq` source programs directly into:
1. Standalone static **ELF64** executables for **`x86_64`** (`EM_X86_64`) and **`ARM64 / AArch64`** (`EM_AARCH64`), and
2. Signed-ready **`.aqp` v2** application packages with metadata parsed from `// @key value` annotations.

---

## 2. Lexical Elements & Annotations
- **Comments:** Line comments `// ...` and nested-safe block comments `/* ... */`.
- **Package Annotations:** Top-of-file metadata comments:
  - `// @name <pkg>` · `// @version <semver>` · `// @description <text>` · `// @author <handle>` · `// @color <hex>`
- **Integer Literals:**
  - Decimal (`0`, `42`), hexadecimal (`0xFF`, `0xFFFF_FFFF_FFFF_FFFF` full `u64` bit patterns cast cleanly to `i64`), binary (`0b1010`), and character/string literals with UTF-8 escape handling (`\n`, `\t`, `\r`, `\\`, `\"`, `\0`).

---

## 3. Types, Scoping & Memory
- **Scalars:** 64-bit signed integers (`i64`) and string literals (emitted in `.rodata` with exact length tracking).
- **Fixed Stack Arrays:** `let buf[N];` allocates `N * 8` bytes in the current function stack frame (`buf[i]` read and `buf[i] = expr;` write with scalar/array misuse rejected at compile time).
- **Lexical Scoping:** Block-scoped local variables with explicit scope-stack tracking — referencing a variable before declaration, referencing an out-of-scope local, or declaring duplicate function parameters or `main` parameters produces a compile-time error.

---

## 4. Operators & Precedence (Lowest → Highest)
1. **Logical OR (short-circuit):** `||`
2. **Logical AND (short-circuit):** `&&`
3. **Bitwise OR / XOR / AND:** `|`, `^`, `&`
4. **Equality & Relational:** `==`, `!=`, `<`, `<=`, `>`, `>=`
5. **Bitwise Shifts:** `<<`, `>>`
6. **Additive:** `+`, `-`
7. **Multiplicative:** `*`, `/`, `%` (x86_64 emits explicit `i64::MIN / -1` overflow guard before `idiv` to prevent `#DE` faults!)
8. **Unary:** `-`, `!`, `~`
9. **Primary:** literals, identifiers, `arr[idx]`, function calls `foo(a, b)`, `(expr)`

### Compound Assignment
- `x += expr;`, `x -= expr;`, `arr[i] += expr;`, `arr[i] -= expr;`

---

## 5. Control Flow & Built-ins
- **Conditionals:** `if (cond) { ... } else { ... }` (and `else if` chains).
- **Loops:**
  - `while (cond) { ... }`
  - `for (init; cond; step) { ... }`
  - `break;` and `continue;` (rejected outside loop context at compile time).
- **Functions & Return:** `fn add(a, b) { return a + b; }` and `fn main() { ... return 0; }`.
- **Built-in I/O:** `print(x)` and `println(x)` (supports both string literals and decimal integer formatting via kernel `SYS_WRITE`).

---

## 6. Code Generation Targets & Safety Invariants
- **`x86_64` Backend:** System V AMD64 ABI, 16-byte stack alignment, relative `rel32` branch patching with signed 32-bit range validation, `syscall` exit/write stubs, explicit `i64::MIN / -1` trap guard.
- **`AArch64` Backend:** AAPCS64 calling convention, 16-byte `sp` alignment, large stack-frame immediate materialization (`> 4095` byte frames), `B`/`B.cond` ±128 MiB / ±1 MiB range checking, pre-indexed `strb` UTF-8 safe byte stores, `svc #0` syscall stubs.
- **Verification:** Covered by 11 dual-arch unit tests in `cargo test -p ammqr-core -- aqc` and bare-metal Phase 71 QEMU execution on both architectures.
