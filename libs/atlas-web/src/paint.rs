// SPDX-License-Identifier: GPL-3.0-only

//! Ladybird `LibWeb/Painting` + `LibGfx` modeled Display List (`PaintOp`).

use alloc::string::String;
use alloc::vec::Vec;

use crate::css::{Rgba, TextAlign};

#[derive(Clone, Debug)]
pub enum PaintOp {
    FillRect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: Rgba,
    },
    FillRoundedRect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        color: Rgba,
    },
    FillLinearGradient {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        from: Rgba,
        to: Rgba,
        horizontal: bool,
    },
    BoxShadow {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        level: u8,
    },
    StrokeRoundedBorder {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        width: i32,
        color: Rgba,
    },
    BorderSide {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: Rgba,
    },
    DrawText {
        x: i32,
        y: i32,
        max_w: i32,
        text: String,
        color: Rgba,
        font_size: u16,
        bold: bool,
        monospace: bool,
        underline: bool,
        align: TextAlign,
    },
    DrawImage {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        resolved_url: String,
        alt: String,
        object_cover: bool,
    },
    DrawLucideIcon {
        x: i32,
        y: i32,
        size: i32,
        name: String,
        color: Rgba,
    },
    DrawInput {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        field_key: String,
        placeholder: String,
        bg: Rgba,
        border: Rgba,
        color: Rgba,
    },
    /// Pushes an `overflow: hidden` clipping rectangle onto the compositor clip stack.
    PushClip {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
    /// Pops the most recent clipping rectangle.
    PopClip,
    /// Renders an inline `<svg>` vector primitive (`kind: 0=rect, 1=circle, 2=line`).
    DrawSvgShape {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        kind: u8,
        color: Rgba,
    },
}

/// Real-time render diagnostic item surfaced in Atlas DevTools ("Render Doctor").
#[derive(Clone, Debug)]
pub struct RenderDiagnostic {
    pub kind: String,
    pub severity: u8, // 0=info/healed, 1=warn, 2=error
    pub element: String,
    pub detail: String,
    pub auto_healed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PaintList {
    pub ops: Vec<PaintOp>,
}

impl PaintList {
    pub fn new() -> Self {
        Self { ops: Vec::new() }
    }

    pub fn push(&mut self, op: PaintOp) {
        self.ops.push(op);
    }
}
