#![forbid(unsafe_code)]
#![allow(clippy::all)]
// SPDX-License-Identifier: GPL-3.0-only

//! Pure `#![no_std]` `#![deny(unsafe_code)]` Anti-Aliased Proportional Vector
//! Sans-Serif Font Rasterizer for Ammqr Prism.
//!
//! Renders Swiss/neo-grotesque geometric glyphs (inspired by Inter Tight &
//! Braun/Dieter Rams typography) using analytic signed-distance evaluation over
//! line segments, quadratic Bézier curves, and circular/elliptical arcs in
//! fixed-point integer math (zero FPU, zero heap allocation per glyph).
//!
//! Each glyph has an exact proportional advance width on a `0..=100` design
//! coordinate grid (vertical: `0` = top of ascender, `100` = bottom of
//! descender, baseline at `76`, x-height at `34`, cap-height at `16`),
//! rasterized smoothly with 256-level grayscale coverage at any pixel height.

use crate::gfx_canvas::{Canvas, isqrt};

/// Normalized glyph design height (em box) in design units.
const DESIGN_H: i32 = 100;

/// One geometric vector primitive in `0..=100` design space.
#[derive(Clone, Copy)]
enum Prim {
    /// Straight stroke segment from `(x0, y0)` to `(x1, y1)`.
    Seg(i16, i16, i16, i16),
    /// Quadratic Bézier stroke `(x0,y0) -> control (cx,cy) -> (x1,y1)`.
    Quad(i16, i16, i16, i16, i16, i16),
    /// Filled dot (for `i`, `j`, `.`, `:`, `;`, `!`, `?`) at `(cx, cy)` with radius `r`.
    Dot(i16, i16, i16),
    /// Full elliptical ring centered at `(cx, cy)` with semi-axes `(rx, ry)`.
    Oval(i16, i16, i16, i16),
}

struct GlyphSpec {
    /// Proportional horizontal advance in design units (`0..=100`).
    advance: u8,
    /// Vector primitives forming the glyph.
    prims: &'static [Prim],
}

use Prim::{Dot, Oval, Quad, Seg};

/// Returns the proportional vector definition for any printable ASCII character.
fn glyph_spec(ch: char) -> GlyphSpec {
    match ch {
        ' ' => GlyphSpec { advance: 34, prims: &[] },
        '!' => GlyphSpec {
            advance: 32,
            prims: &[Seg(16, 16, 16, 58), Dot(16, 74, 5)],
        },
        '"' => GlyphSpec {
            advance: 44,
            prims: &[Seg(15, 16, 15, 32), Seg(29, 16, 29, 32)],
        },
        '#' => GlyphSpec {
            advance: 64,
            prims: &[
                Seg(24, 18, 18, 76),
                Seg(46, 18, 40, 76),
                Seg(10, 38, 54, 38),
                Seg(8, 58, 52, 58),
            ],
        },
        '$' => GlyphSpec {
            advance: 60,
            prims: &[
                Seg(30, 10, 30, 82),
                Quad(46, 28, 30, 14, 14, 28),
                Quad(14, 28, 14, 44, 30, 46),
                Quad(30, 46, 48, 48, 48, 62),
                Quad(48, 62, 30, 78, 12, 64),
            ],
        },
        '%' => GlyphSpec {
            advance: 74,
            prims: &[
                Seg(16, 74, 58, 18),
                Oval(20, 28, 10, 10),
                Oval(54, 64, 10, 10),
            ],
        },
        '&' => GlyphSpec {
            advance: 66,
            prims: &[
                Oval(28, 28, 11, 11),
                Quad(20, 38, 8, 52, 14, 66),
                Quad(14, 66, 28, 80, 46, 62),
                Seg(24, 40, 56, 75),
                Seg(46, 62, 54, 48),
            ],
        },
        '\'' => GlyphSpec {
            advance: 26,
            prims: &[Seg(13, 16, 13, 32)],
        },
        '(' => GlyphSpec {
            advance: 36,
            prims: &[Quad(26, 14, 8, 46, 26, 82)],
        },
        ')' => GlyphSpec {
            advance: 36,
            prims: &[Quad(10, 14, 28, 46, 10, 82)],
        },
        '*' => GlyphSpec {
            advance: 48,
            prims: &[
                Seg(24, 20, 24, 48),
                Seg(12, 27, 36, 41),
                Seg(36, 27, 12, 41),
            ],
        },
        '+' => GlyphSpec {
            advance: 58,
            prims: &[Seg(29, 28, 29, 68), Seg(10, 48, 48, 48)],
        },
        ',' => GlyphSpec {
            advance: 30,
            prims: &[Dot(15, 73, 4), Quad(16, 74, 16, 84, 10, 88)],
        },
        '-' => GlyphSpec {
            advance: 42,
            prims: &[Seg(10, 48, 32, 48)],
        },
        '.' => GlyphSpec {
            advance: 30,
            prims: &[Dot(15, 73, 5)],
        },
        '/' => GlyphSpec {
            advance: 44,
            prims: &[Seg(34, 16, 10, 78)],
        },
        '0' => GlyphSpec {
            advance: 60,
            prims: &[Oval(30, 46, 19, 30), Seg(22, 56, 38, 36)],
        },
        '1' => GlyphSpec {
            advance: 48,
            prims: &[Seg(14, 28, 27, 16), Seg(27, 16, 27, 76), Seg(14, 76, 38, 76)],
        },
        '2' => GlyphSpec {
            advance: 58,
            prims: &[
                Quad(12, 28, 28, 12, 44, 24),
                Quad(44, 24, 52, 36, 36, 52),
                Seg(36, 52, 12, 76),
                Seg(12, 76, 48, 76),
            ],
        },
        '3' => GlyphSpec {
            advance: 58,
            prims: &[
                Quad(12, 24, 28, 12, 44, 22),
                Quad(44, 22, 50, 38, 26, 44),
                Quad(26, 44, 52, 48, 46, 66),
                Quad(46, 66, 28, 80, 12, 68),
            ],
        },
        '4' => GlyphSpec {
            advance: 60,
            prims: &[Seg(40, 76, 40, 16), Seg(40, 16, 10, 56), Seg(10, 56, 50, 56)],
        },
        '5' => GlyphSpec {
            advance: 58,
            prims: &[
                Seg(46, 16, 16, 16),
                Seg(16, 16, 14, 44),
                Quad(14, 44, 34, 34, 46, 46),
                Quad(46, 46, 52, 66, 32, 76),
                Quad(32, 76, 18, 78, 12, 68),
            ],
        },
        '6' => GlyphSpec {
            advance: 60,
            prims: &[
                Quad(44, 20, 16, 12, 12, 48),
                Oval(30, 58, 18, 18),
            ],
        },
        '7' => GlyphSpec {
            advance: 56,
            prims: &[Seg(10, 16, 46, 16), Seg(46, 16, 22, 76)],
        },
        '8' => GlyphSpec {
            advance: 60,
            prims: &[Oval(30, 30, 16, 14), Oval(30, 60, 19, 16)],
        },
        '9' => GlyphSpec {
            advance: 60,
            prims: &[
                Oval(30, 34, 18, 18),
                Quad(48, 36, 48, 74, 18, 76),
            ],
        },
        ':' => GlyphSpec {
            advance: 30,
            prims: &[Dot(15, 42, 5), Dot(15, 72, 5)],
        },
        ';' => GlyphSpec {
            advance: 30,
            prims: &[Dot(15, 42, 5), Dot(15, 72, 4), Quad(16, 74, 16, 84, 10, 88)],
        },
        '<' => GlyphSpec {
            advance: 56,
            prims: &[Seg(44, 28, 12, 48), Seg(12, 48, 44, 68)],
        },
        '=' => GlyphSpec {
            advance: 58,
            prims: &[Seg(10, 40, 48, 40), Seg(10, 56, 48, 56)],
        },
        '>' => GlyphSpec {
            advance: 56,
            prims: &[Seg(12, 28, 44, 48), Seg(44, 48, 12, 68)],
        },
        '?' => GlyphSpec {
            advance: 54,
            prims: &[
                Quad(12, 26, 26, 12, 42, 22),
                Quad(42, 22, 48, 38, 28, 48),
                Seg(28, 48, 28, 58),
                Dot(28, 74, 5),
            ],
        },
        '@' => GlyphSpec {
            advance: 80,
            prims: &[
                Oval(40, 48, 14, 14),
                Seg(54, 34, 54, 62),
                Quad(54, 62, 66, 66, 68, 46),
                Quad(68, 46, 66, 18, 40, 18),
                Quad(40, 18, 12, 20, 12, 48),
                Quad(12, 48, 12, 78, 44, 78),
                Seg(44, 78, 58, 74),
            ],
        },
        'A' => GlyphSpec {
            advance: 66,
            prims: &[Seg(10, 76, 33, 16), Seg(33, 16, 56, 76), Seg(18, 56, 48, 56)],
        },
        'B' => GlyphSpec {
            advance: 64,
            prims: &[
                Seg(14, 16, 14, 76),
                Seg(14, 16, 36, 16),
                Quad(36, 16, 54, 18, 52, 31),
                Quad(52, 31, 52, 44, 36, 45),
                Seg(14, 45, 38, 45),
                Quad(38, 45, 56, 47, 54, 61),
                Quad(54, 61, 54, 76, 36, 76),
                Seg(14, 76, 36, 76),
            ],
        },
        'C' => GlyphSpec {
            advance: 66,
            prims: &[
                Quad(54, 26, 36, 12, 20, 22),
                Quad(20, 22, 8, 46, 20, 70),
                Quad(20, 70, 36, 80, 54, 66),
            ],
        },
        'D' => GlyphSpec {
            advance: 68,
            prims: &[
                Seg(14, 16, 14, 76),
                Seg(14, 16, 34, 16),
                Quad(34, 16, 58, 20, 58, 46),
                Quad(58, 46, 58, 72, 34, 76),
                Seg(14, 76, 34, 76),
            ],
        },
        'E' => GlyphSpec {
            advance: 58,
            prims: &[
                Seg(14, 16, 14, 76),
                Seg(14, 16, 48, 16),
                Seg(14, 45, 44, 45),
                Seg(14, 76, 48, 76),
            ],
        },
        'F' => GlyphSpec {
            advance: 56,
            prims: &[Seg(14, 16, 14, 76), Seg(14, 16, 48, 16), Seg(14, 46, 42, 46)],
        },
        'G' => GlyphSpec {
            advance: 70,
            prims: &[
                Quad(56, 26, 38, 12, 20, 22),
                Quad(20, 22, 8, 46, 20, 70),
                Quad(20, 70, 40, 80, 56, 68),
                Seg(56, 68, 56, 48),
                Seg(38, 48, 56, 48),
            ],
        },
        'H' => GlyphSpec {
            advance: 68,
            prims: &[Seg(14, 16, 14, 76), Seg(54, 16, 54, 76), Seg(14, 45, 54, 45)],
        },
        'I' => GlyphSpec {
            advance: 32,
            prims: &[Seg(16, 16, 16, 76)],
        },
        'J' => GlyphSpec {
            advance: 52,
            prims: &[
                Seg(38, 16, 38, 58),
                Quad(38, 58, 36, 78, 22, 76),
                Quad(22, 76, 12, 75, 10, 66),
            ],
        },
        'K' => GlyphSpec {
            advance: 64,
            prims: &[Seg(14, 16, 14, 76), Seg(52, 16, 16, 48), Seg(26, 40, 54, 76)],
        },
        'L' => GlyphSpec {
            advance: 54,
            prims: &[Seg(14, 16, 14, 76), Seg(14, 76, 46, 76)],
        },
        'M' => GlyphSpec {
            advance: 82,
            prims: &[
                Seg(12, 76, 12, 16),
                Seg(12, 16, 41, 62),
                Seg(41, 62, 70, 16),
                Seg(70, 16, 70, 76),
            ],
        },
        'N' => GlyphSpec {
            advance: 68,
            prims: &[Seg(14, 76, 14, 16), Seg(14, 16, 54, 76), Seg(54, 76, 54, 16)],
        },
        'O' => GlyphSpec {
            advance: 72,
            prims: &[Oval(36, 46, 24, 30)],
        },
        'P' => GlyphSpec {
            advance: 62,
            prims: &[
                Seg(14, 16, 14, 76),
                Seg(14, 16, 36, 16),
                Quad(36, 16, 54, 18, 54, 33),
                Quad(54, 33, 54, 48, 36, 49),
                Seg(14, 49, 36, 49),
            ],
        },
        'Q' => GlyphSpec {
            advance: 74,
            prims: &[Oval(36, 46, 24, 30), Seg(44, 60, 62, 80)],
        },
        'R' => GlyphSpec {
            advance: 64,
            prims: &[
                Seg(14, 16, 14, 76),
                Seg(14, 16, 36, 16),
                Quad(36, 16, 54, 18, 54, 32),
                Quad(54, 32, 54, 47, 36, 48),
                Seg(14, 48, 36, 48),
                Seg(34, 48, 54, 76),
            ],
        },
        'S' => GlyphSpec {
            advance: 62,
            prims: &[
                Quad(50, 24, 34, 12, 16, 22),
                Quad(16, 22, 10, 38, 32, 45),
                Quad(32, 45, 56, 52, 50, 68),
                Quad(50, 68, 32, 80, 12, 68),
            ],
        },
        'T' => GlyphSpec {
            advance: 60,
            prims: &[Seg(8, 16, 52, 16), Seg(30, 16, 30, 76)],
        },
        'U' => GlyphSpec {
            advance: 68,
            prims: &[
                Seg(14, 16, 14, 54),
                Quad(14, 54, 16, 76, 34, 76),
                Quad(34, 76, 52, 76, 54, 54),
                Seg(54, 54, 54, 16),
            ],
        },
        'V' => GlyphSpec {
            advance: 64,
            prims: &[Seg(10, 16, 32, 76), Seg(32, 76, 54, 16)],
        },
        'W' => GlyphSpec {
            advance: 88,
            prims: &[
                Seg(10, 16, 25, 76),
                Seg(25, 76, 44, 32),
                Seg(44, 32, 63, 76),
                Seg(63, 76, 78, 16),
            ],
        },
        'X' => GlyphSpec {
            advance: 64,
            prims: &[Seg(12, 16, 52, 76), Seg(52, 16, 12, 76)],
        },
        'Y' => GlyphSpec {
            advance: 62,
            prims: &[Seg(10, 16, 31, 48), Seg(52, 16, 31, 48), Seg(31, 48, 31, 76)],
        },
        'Z' => GlyphSpec {
            advance: 60,
            prims: &[Seg(12, 16, 48, 16), Seg(48, 16, 12, 76), Seg(12, 76, 48, 76)],
        },
        '[' => GlyphSpec {
            advance: 36,
            prims: &[Seg(26, 14, 14, 14), Seg(14, 14, 14, 82), Seg(14, 82, 26, 82)],
        },
        '\\' => GlyphSpec {
            advance: 44,
            prims: &[Seg(10, 16, 34, 78)],
        },
        ']' => GlyphSpec {
            advance: 36,
            prims: &[Seg(10, 14, 22, 14), Seg(22, 14, 22, 82), Seg(22, 82, 10, 82)],
        },
        '^' => GlyphSpec {
            advance: 52,
            prims: &[Seg(12, 36, 26, 18), Seg(26, 18, 40, 36)],
        },
        '_' => GlyphSpec {
            advance: 56,
            prims: &[Seg(8, 84, 48, 84)],
        },
        '`' => GlyphSpec {
            advance: 34,
            prims: &[Seg(12, 16, 22, 26)],
        },
        'a' => GlyphSpec {
            advance: 56,
            prims: &[
                Quad(14, 40, 28, 30, 42, 40),
                Seg(44, 42, 44, 76),
                Quad(44, 54, 14, 50, 12, 65),
                Quad(12, 65, 14, 78, 32, 76),
                Quad(32, 76, 40, 74, 44, 66),
            ],
        },
        'b' => GlyphSpec {
            advance: 58,
            prims: &[Seg(14, 14, 14, 76), Oval(31, 56, 17, 20)],
        },
        'c' => GlyphSpec {
            advance: 54,
            prims: &[
                Quad(44, 44, 30, 32, 16, 42),
                Quad(16, 42, 8, 56, 16, 70),
                Quad(16, 70, 30, 80, 44, 68),
            ],
        },
        'd' => GlyphSpec {
            advance: 58,
            prims: &[Seg(44, 14, 44, 76), Oval(27, 56, 17, 20)],
        },
        'e' => GlyphSpec {
            advance: 56,
            prims: &[
                Seg(12, 55, 46, 55),
                Quad(46, 55, 46, 36, 28, 36),
                Quad(28, 36, 10, 38, 12, 58),
                Quad(12, 58, 14, 78, 32, 76),
                Quad(32, 76, 40, 75, 44, 70),
            ],
        },
        'f' => GlyphSpec {
            advance: 38,
            prims: &[
                Quad(32, 16, 20, 14, 20, 30),
                Seg(20, 30, 20, 76),
                Seg(10, 38, 32, 38),
            ],
        },
        'g' => GlyphSpec {
            advance: 58,
            prims: &[
                Oval(28, 55, 16, 19),
                Seg(44, 36, 44, 80),
                Quad(44, 80, 42, 94, 24, 94),
                Quad(24, 94, 16, 93, 12, 88),
            ],
        },
        'h' => GlyphSpec {
            advance: 56,
            prims: &[
                Seg(14, 14, 14, 76),
                Quad(14, 48, 22, 34, 34, 36),
                Quad(34, 36, 44, 38, 44, 52),
                Seg(44, 52, 44, 76),
            ],
        },
        'i' => GlyphSpec {
            advance: 28,
            prims: &[Dot(14, 20, 5), Seg(14, 36, 14, 76)],
        },
        'j' => GlyphSpec {
            advance: 30,
            prims: &[
                Dot(17, 20, 5),
                Seg(17, 36, 17, 82),
                Quad(17, 82, 16, 94, 6, 92),
            ],
        },
        'k' => GlyphSpec {
            advance: 52,
            prims: &[Seg(14, 14, 14, 76), Seg(44, 36, 16, 56), Seg(24, 51, 46, 76)],
        },
        'l' => GlyphSpec {
            advance: 28,
            prims: &[Seg(14, 14, 14, 76)],
        },
        'm' => GlyphSpec {
            advance: 82,
            prims: &[
                Seg(12, 36, 12, 76),
                Quad(12, 46, 20, 34, 32, 36),
                Quad(32, 36, 41, 38, 41, 50),
                Seg(41, 50, 41, 76),
                Quad(41, 46, 49, 34, 61, 36),
                Quad(61, 36, 70, 38, 70, 50),
                Seg(70, 50, 70, 76),
            ],
        },
        'n' => GlyphSpec {
            advance: 56,
            prims: &[
                Seg(14, 36, 14, 76),
                Quad(14, 48, 22, 34, 34, 36),
                Quad(34, 36, 44, 38, 44, 52),
                Seg(44, 52, 44, 76),
            ],
        },
        'o' => GlyphSpec {
            advance: 58,
            prims: &[Oval(29, 56, 18, 20)],
        },
        'p' => GlyphSpec {
            advance: 58,
            prims: &[Seg(14, 36, 14, 94), Oval(31, 56, 17, 20)],
        },
        'q' => GlyphSpec {
            advance: 58,
            prims: &[Seg(44, 36, 44, 94), Oval(27, 56, 17, 20)],
        },
        'r' => GlyphSpec {
            advance: 38,
            prims: &[Seg(14, 36, 14, 76), Quad(14, 48, 20, 35, 32, 36)],
        },
        's' => GlyphSpec {
            advance: 52,
            prims: &[
                Quad(42, 42, 28, 32, 14, 40),
                Quad(14, 40, 10, 52, 26, 56),
                Quad(26, 56, 44, 60, 40, 70),
                Quad(40, 70, 26, 80, 12, 70),
            ],
        },
        't' => GlyphSpec {
            advance: 38,
            prims: &[
                Seg(19, 20, 19, 68),
                Quad(19, 68, 20, 76, 30, 76),
                Seg(9, 38, 30, 38),
            ],
        },
        'u' => GlyphSpec {
            advance: 56,
            prims: &[
                Seg(14, 36, 14, 62),
                Quad(14, 62, 16, 76, 29, 76),
                Quad(29, 76, 40, 76, 44, 64),
                Seg(44, 36, 44, 76),
            ],
        },
        'v' => GlyphSpec {
            advance: 52,
            prims: &[Seg(10, 36, 26, 76), Seg(26, 76, 42, 36)],
        },
        'w' => GlyphSpec {
            advance: 74,
            prims: &[
                Seg(8, 36, 21, 76),
                Seg(21, 76, 37, 44),
                Seg(37, 44, 53, 76),
                Seg(53, 76, 66, 36),
            ],
        },
        'x' => GlyphSpec {
            advance: 52,
            prims: &[Seg(12, 36, 40, 76), Seg(40, 36, 12, 76)],
        },
        'y' => GlyphSpec {
            advance: 54,
            prims: &[Seg(10, 36, 27, 76), Seg(44, 36, 20, 94)],
        },
        'z' => GlyphSpec {
            advance: 50,
            prims: &[Seg(11, 36, 40, 36), Seg(40, 36, 11, 76), Seg(11, 76, 40, 76)],
        },
        '{' => GlyphSpec {
            advance: 40,
            prims: &[
                Quad(30, 14, 18, 16, 18, 34),
                Quad(18, 34, 18, 46, 10, 48),
                Quad(10, 48, 18, 50, 18, 62),
                Quad(18, 62, 18, 80, 30, 82),
            ],
        },
        '|' => GlyphSpec {
            advance: 28,
            prims: &[Seg(14, 12, 14, 84)],
        },
        '}' => GlyphSpec {
            advance: 40,
            prims: &[
                Quad(10, 14, 22, 16, 22, 34),
                Quad(22, 34, 22, 46, 30, 48),
                Quad(30, 48, 22, 50, 22, 62),
                Quad(22, 62, 22, 80, 10, 82),
            ],
        },
        '~' => GlyphSpec {
            advance: 56,
            prims: &[
                Quad(10, 50, 20, 38, 28, 48),
                Quad(28, 48, 36, 58, 46, 46),
            ],
        },
        // Middle dot '·' (U+00B7) & bullet '•' (U+2022) & arrow '↓'/'→' used in UI strings!
        '\u{00B7}' | '\u{2022}' => GlyphSpec {
            advance: 32,
            prims: &[Dot(16, 50, 6)],
        },
        '\u{2014}' | '\u{2013}' => GlyphSpec {
            advance: 56,
            prims: &[Seg(8, 48, 48, 48)],
        },
        '\u{2192}' => GlyphSpec {
            advance: 64,
            prims: &[Seg(10, 48, 52, 48), Seg(38, 34, 52, 48), Seg(38, 62, 52, 48)],
        },
        '\u{2193}' => GlyphSpec {
            advance: 52,
            prims: &[Seg(26, 20, 26, 72), Seg(14, 58, 26, 72), Seg(38, 58, 26, 72)],
        },
        // Turkish & European Unicode glyphs (ğ Ğ ü Ü ş Ş ı İ ö Ö ç Ç é É ñ Ñ € °)
        'ğ' => GlyphSpec {
            advance: 58,
            prims: &[
                Quad(18, 22, 29, 30, 40, 22),
                Oval(28, 55, 16, 19),
                Seg(44, 36, 44, 80),
                Quad(44, 80, 42, 94, 24, 94),
                Quad(24, 94, 16, 93, 12, 88),
            ],
        },
        'Ğ' => GlyphSpec {
            advance: 70,
            prims: &[
                Quad(24, 6, 36, 13, 48, 6),
                Quad(56, 26, 38, 12, 20, 22),
                Quad(20, 22, 8, 46, 20, 70),
                Quad(20, 70, 40, 80, 56, 68),
                Seg(56, 68, 56, 48),
                Seg(38, 48, 56, 48),
            ],
        },
        'ü' => GlyphSpec {
            advance: 56,
            prims: &[
                Dot(20, 22, 4),
                Dot(36, 22, 4),
                Seg(14, 36, 14, 62),
                Quad(14, 62, 16, 76, 29, 76),
                Quad(29, 76, 40, 76, 44, 64),
                Seg(44, 36, 44, 76),
            ],
        },
        'Ü' => GlyphSpec {
            advance: 68,
            prims: &[
                Dot(24, 6, 4),
                Dot(44, 6, 4),
                Seg(14, 16, 14, 54),
                Quad(14, 54, 16, 76, 34, 76),
                Quad(34, 76, 52, 76, 54, 54),
                Seg(54, 54, 54, 16),
            ],
        },
        'ş' => GlyphSpec {
            advance: 52,
            prims: &[
                Quad(42, 42, 28, 32, 14, 40),
                Quad(14, 40, 10, 52, 26, 56),
                Quad(26, 56, 44, 60, 40, 70),
                Quad(40, 70, 26, 80, 12, 70),
                Quad(26, 80, 32, 88, 22, 92),
            ],
        },
        'Ş' => GlyphSpec {
            advance: 62,
            prims: &[
                Quad(50, 24, 34, 12, 16, 22),
                Quad(16, 22, 10, 38, 32, 45),
                Quad(32, 45, 56, 52, 50, 68),
                Quad(50, 68, 32, 80, 12, 68),
                Quad(30, 80, 36, 88, 26, 92),
            ],
        },
        'ı' => GlyphSpec {
            advance: 28,
            prims: &[Seg(14, 36, 14, 76)],
        },
        'İ' => GlyphSpec {
            advance: 32,
            prims: &[Dot(16, 6, 4), Seg(16, 16, 16, 76)],
        },
        'ö' => GlyphSpec {
            advance: 58,
            prims: &[Dot(21, 22, 4), Dot(37, 22, 4), Oval(29, 56, 18, 20)],
        },
        'Ö' => GlyphSpec {
            advance: 72,
            prims: &[Dot(26, 6, 4), Dot(46, 6, 4), Oval(36, 46, 24, 30)],
        },
        'ç' => GlyphSpec {
            advance: 54,
            prims: &[
                Quad(44, 44, 30, 32, 16, 42),
                Quad(16, 42, 8, 56, 16, 70),
                Quad(16, 70, 30, 80, 44, 68),
                Quad(28, 78, 34, 88, 24, 92),
            ],
        },
        'Ç' => GlyphSpec {
            advance: 66,
            prims: &[
                Quad(54, 26, 36, 12, 20, 22),
                Quad(20, 22, 8, 46, 20, 70),
                Quad(20, 70, 36, 80, 54, 66),
                Quad(34, 78, 40, 88, 30, 92),
            ],
        },
        'é' => GlyphSpec {
            advance: 56,
            prims: &[
                Seg(34, 18, 24, 28),
                Seg(12, 55, 46, 55),
                Quad(46, 55, 46, 36, 28, 36),
                Quad(28, 36, 10, 38, 12, 58),
                Quad(12, 58, 14, 78, 32, 76),
                Quad(32, 76, 40, 75, 44, 70),
            ],
        },
        'É' => GlyphSpec {
            advance: 58,
            prims: &[
                Seg(36, 4, 26, 12),
                Seg(14, 16, 14, 76),
                Seg(14, 16, 48, 16),
                Seg(14, 45, 44, 45),
                Seg(14, 76, 48, 76),
            ],
        },
        'ñ' => GlyphSpec {
            advance: 56,
            prims: &[
                Quad(16, 24, 24, 18, 28, 24),
                Quad(28, 24, 34, 29, 42, 22),
                Seg(14, 36, 14, 76),
                Quad(14, 48, 22, 34, 34, 36),
                Quad(34, 36, 44, 38, 44, 52),
                Seg(44, 52, 44, 76),
            ],
        },
        'Ñ' => GlyphSpec {
            advance: 68,
            prims: &[
                Quad(20, 8, 28, 2, 34, 8),
                Quad(34, 8, 40, 13, 48, 6),
                Seg(14, 76, 14, 16),
                Seg(14, 16, 54, 76),
                Seg(54, 76, 54, 16),
            ],
        },
        '€' => GlyphSpec {
            advance: 66,
            prims: &[
                Quad(54, 26, 36, 12, 20, 22),
                Quad(20, 22, 10, 46, 20, 70),
                Quad(20, 70, 36, 80, 54, 66),
                Seg(8, 40, 44, 40),
                Seg(8, 54, 42, 54),
            ],
        },
        '°' => GlyphSpec {
            advance: 38,
            prims: &[Oval(19, 26, 9, 9)],
        },
        _ => GlyphSpec {
            advance: 52,
            prims: &[
                Seg(12, 20, 40, 20),
                Seg(40, 20, 40, 74),
                Seg(40, 74, 12, 74),
                Seg(12, 74, 12, 20),
            ],
        },
    }
}

/// Computes the proportional advance width in pixels of a single character at `px_h`.
#[inline]
pub fn char_advance(ch: char, px_h: i32, bold: bool) -> i32 {
    let h = px_h.max(8);
    let spec = glyph_spec(ch);
    let extra = if bold && spec.advance > 30 { 4 } else { 0 };
    (((spec.advance as i32 + extra) * h + 50) / DESIGN_H).max(3)
}

/// Computes exact proportional pixel width of `text` at pixel height `px_h`.
pub fn measure_text(text: &str, px_h: i32, bold: bool) -> i32 {
    let mut w = 0i32;
    for ch in text.chars() {
        w += char_advance(ch, px_h, bold);
    }
    w
}

/// Squared distance from point `(px, py)` to segment `(x0, y0)-(x1, y1)` in fixed-point `x16` coords.
#[inline]
fn seg_dist2(px: i32, py: i32, x0: i32, y0: i32, x1: i32, y1: i32) -> i64 {
    let vx = (x1 - x0) as i64;
    let vy = (y1 - y0) as i64;
    let wx = (px - x0) as i64;
    let wy = (py - y0) as i64;
    let len2 = vx * vx + vy * vy;
    if len2 == 0 {
        return wx * wx + wy * wy;
    }
    let dot = wx * vx + wy * vy;
    if dot <= 0 {
        wx * wx + wy * wy
    } else if dot >= len2 {
        let dx = (px - x1) as i64;
        let dy = (py - y1) as i64;
        dx * dx + dy * dy
    } else {
        // Project onto segment with 8-bit sub-precision to avoid drift.
        let t = (dot * 256) / len2;
        let cx = x0 as i64 + (vx * t) / 256;
        let cy = y0 as i64 + (vy * t) / 256;
        let dx = px as i64 - cx;
        let dy = py as i64 - cy;
        dx * dx + dy * dy
    }
}

/// Evaluates minimum squared distance from `(px, py)` to a quadratic Bézier
/// subdivided cleanly into 4 line segments (in `x16` design units).
#[inline]
fn quad_dist2(px: i32, py: i32, x0: i32, y0: i32, cx: i32, cy: i32, x1: i32, y1: i32) -> i64 {
    // 4-step De Casteljau at t = 0, 1/4, 2/4, 3/4, 1 (denominators are powers of 2 -> shifts!).
    let eval = |num: i32| -> (i32, i32) {
        let u = 4 - num;
        let a = u * u;
        let b = 2 * u * num;
        let c = num * num;
        (
            (a * x0 + b * cx + c * x1) >> 4,
            (a * y0 + b * cy + c * y1) >> 4,
        )
    };
    let p0 = (x0, y0);
    let p1 = eval(1);
    let p2 = eval(2);
    let p3 = eval(3);
    let p4 = (x1, y1);
    seg_dist2(px, py, p0.0, p0.1, p1.0, p1.1)
        .min(seg_dist2(px, py, p1.0, p1.1, p2.0, p2.1))
        .min(seg_dist2(px, py, p2.0, p2.1, p3.0, p3.1))
        .min(seg_dist2(px, py, p3.0, p3.1, p4.0, p4.1))
}

/// Evaluates approximate squared distance to an elliptical ring `(cx, cy, rx, ry)`
/// using 8-segment polygon approximation (fast, smooth, exact aspect ratio).
#[inline]
fn oval_dist2(px: i32, py: i32, cx: i32, cy: i32, rx: i32, ry: i32) -> i64 {
    // 12-gon vertices around ellipse (cos/sin * 256):
    // 0: (256, 0), 30: (222, 128), 60: (128, 222), 90: (0, 256), ...
    const RING: [(i32, i32); 12] = [
        (256, 0),
        (222, 128),
        (128, 222),
        (0, 256),
        (-128, 222),
        (-222, 128),
        (-256, 0),
        (-222, -128),
        (-128, -222),
        (0, -256),
        (128, -222),
        (222, -128),
    ];
    let mut best = i64::MAX;
    for i in 0..12 {
        let (c0, s0) = RING[i];
        let (c1, s1) = RING[(i + 1) % 12];
        let x0 = cx + ((rx * c0) >> 8);
        let y0 = cy + ((ry * s0) >> 8);
        let x1 = cx + ((rx * c1) >> 8);
        let y1 = cy + ((ry * s1) >> 8);
        let d2 = seg_dist2(px, py, x0, y0, x1, y1);
        if d2 < best {
            best = d2;
        }
    }
    best
}

/// Draws proportional anti-aliased vector text into `canvas` at top-left `(x, y)`
/// with pixel height `px_h` and weight `bold`. Returns total pixel width drawn.
pub fn draw_text(
    canvas: &mut Canvas,
    x: i32,
    y: i32,
    text: &str,
    color: u32,
    px_h: i32,
    bold: bool,
) -> i32 {
    let h = px_h.max(8);
    let clip = canvas.clip();
    if y >= clip.bottom() || y + h <= clip.y {
        return measure_text(text, h, bold);
    }

    // Work in `x16` design space (so 1 design unit = 16 fixed-point units).
    // 1 pixel in design space is `px_step = (100 * 16) / h`.
    let px_step = (DESIGN_H * 16) / h;
    // Stroke half-width in `x16` design units (crisp ~1.15px regular, ~1.55px bold at 16px).
    let half_w = if bold {
        (px_step * 78 / 100).max(66)
    } else {
        (px_step * 56 / 100).max(52)
    };
    // Smooth 1.0-pixel anti-aliasing transition ramp around the stroke edge.
    let aa_band = (px_step * 58 / 100).max(40);
    let inner_r = (half_w - aa_band).max(0);
    let outer_r = half_w + aa_band;
    let inner_r2 = (inner_r as i64) * (inner_r as i64);
    let outer_r2 = (outer_r as i64) * (outer_r as i64);
    let span = (outer_r - inner_r).max(1);

    let mut cx = x;
    for ch in text.chars() {
        let adv = char_advance(ch, h, bold);
        if cx >= clip.right() {
            cx += adv;
            continue;
        }
        if cx + adv <= clip.x {
            cx += adv;
            continue;
        }
        let spec = glyph_spec(ch);
        if spec.prims.is_empty() {
            cx += adv;
            continue;
        }

        let gx0 = (cx - 1).max(clip.x);
        let gx1 = (cx + adv + 1).min(clip.right());
        let gy0 = y.max(clip.y);
        let gy1 = (y + h).min(clip.bottom());

        for py_scr in gy0..gy1 {
            // Pixel center in `x16` design units.
            let dy_fp = ((py_scr - y) * 2 + 1) * (DESIGN_H * 8) / h;
            for px_scr in gx0..gx1 {
                let dx_fp = ((px_scr - cx) * 2 + 1) * (DESIGN_H * 8) / h;
                let mut best_d2 = i64::MAX;
                let mut dot_cov = 0u32;

                for &prim in spec.prims {
                    match prim {
                        Seg(x0, y0, x1, y1) => {
                            let d2 = seg_dist2(
                                dx_fp,
                                dy_fp,
                                (x0 as i32) << 4,
                                (y0 as i32) << 4,
                                (x1 as i32) << 4,
                                (y1 as i32) << 4,
                            );
                            if d2 < best_d2 {
                                best_d2 = d2;
                            }
                        }
                        Quad(x0, y0, qx, qy, x1, y1) => {
                            let d2 = quad_dist2(
                                dx_fp,
                                dy_fp,
                                (x0 as i32) << 4,
                                (y0 as i32) << 4,
                                (qx as i32) << 4,
                                (qy as i32) << 4,
                                (x1 as i32) << 4,
                                (y1 as i32) << 4,
                            );
                            if d2 < best_d2 {
                                best_d2 = d2;
                            }
                        }
                        Oval(ox, oy, rx, ry) => {
                            let d2 = oval_dist2(
                                dx_fp,
                                dy_fp,
                                (ox as i32) << 4,
                                (oy as i32) << 4,
                                (rx as i32) << 4,
                                (ry as i32) << 4,
                            );
                            if d2 < best_d2 {
                                best_d2 = d2;
                            }
                        }
                        Dot(ox, oy, r) => {
                            let ddx = (dx_fp - ((ox as i32) << 4)) as i64;
                            let ddy = (dy_fp - ((oy as i32) << 4)) as i64;
                            let d2 = ddx * ddx + ddy * ddy;
                            let dr = ((r as i32) << 4) + (half_w / 3);
                            let d_in = (dr - aa_band).max(0) as i64;
                            let d_out = (dr + aa_band) as i64;
                            if d2 <= d_in * d_in {
                                dot_cov = 255;
                            } else if d2 < d_out * d_out {
                                let d = isqrt(d2.min(u32::MAX as i64) as u32) as i32;
                                let c = (((d_out as i32 - d) * 255) / (d_out as i32 - d_in as i32).max(1))
                                    .clamp(0, 255) as u32;
                                if c > dot_cov {
                                    dot_cov = c;
                                }
                            }
                        }
                    }
                }

                let stroke_cov = if best_d2 <= inner_r2 {
                    255u32
                } else if best_d2 < outer_r2 {
                    let dist = isqrt(best_d2.min(u32::MAX as i64) as u32) as i32;
                    (((outer_r - dist) * 255) / span).clamp(0, 255) as u32
                } else {
                    0u32
                };

                let cov = stroke_cov.max(dot_cov);
                if cov > 0 {
                    canvas.blend(px_scr, py_scr, color, cov);
                }
            }
        }
        cx += adv;
    }
    cx - x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_font_measure_matches_draw_and_clamps_sub_8px() {
        let mut canvas = Canvas::new(256, 64);
        for &h in &[2, 6, 8, 14, 22] {
            for bold in [false, true] {
                let sample = "Ammqr OS 1.0";
                let measured = measure_text(sample, h, bold);
                let drawn = draw_text(&mut canvas, 4, 4, sample, 0xFFFFFF, h, bold);
                assert_eq!(drawn, measured);
                if h < 8 {
                    assert_eq!(measured, measure_text(sample, 8, bold));
                }
            }
        }
    }

    #[test]
    fn vector_font_renders_turkish_and_european_unicode_glyphs() {
        let glyphs = "ğĞüÜşŞıİöÖçÇéÉñÑ€°•—→";
        let mut canvas = Canvas::new(400, 48);
        let w = draw_text(&mut canvas, 4, 8, glyphs, 0x38BDF8, 18, false);
        assert!(w > 120);
        let lit = canvas.px.iter().filter(|&&p| p != 0).count();
        assert!(lit > 100, "Turkish & European glyphs must rasterize non-zero pixels");
    }
}
