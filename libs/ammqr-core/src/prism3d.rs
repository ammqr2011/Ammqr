#![forbid(unsafe_code)]
#![allow(clippy::all)]
// SPDX-License-Identifier: GPL-3.0-only

//! Prism3D: Ammqr's built-in `#![no_std]` fixed-point 3D software graphics and
//! game engine.
//!
//! Features:
//! - Pure 16.16 fixed-point integer math (zero FPU state required in kernel!)
//! - Full Z-buffer depth testing
//! - Camera / View / Perspective projection matrices (`Mat4`)
//! - Flat & directional diffuse + ambient lighting with surface normals
//! - Perspective-correct procedural texture mapping (Checker, Grid, Neon, Plasma)
//! - Wireframe & solid lit triangle rasterizer + 3D surface plot & cube primitives

use alloc::vec;
use alloc::vec::Vec;

use crate::gfx_canvas::{Canvas, Rect};

/// Fixed-point 16.16 scale (65536 = 1.0).
pub const ONE: i32 = 1 << 16;

/// Fast fixed-point multiply `(a * b) >> 16`.
#[inline]
pub fn fmul(a: i32, b: i32) -> i32 {
    (((a as i64) * (b as i64)) >> 16) as i32
}

/// Fast fixed-point divide `(a << 16) / b`.
#[inline]
pub fn fdiv(a: i32, b: i32) -> i32 {
    if b == 0 {
        0
    } else {
        (((a as i64) << 16) / (b as i64)) as i32
    }
}

/// 256-entry quarter-wave sine lookup table (0..256 = 0..2*pi, output in 16.16).
pub fn sin_fp(angle_256: i32) -> i32 {
    // Bhaskara-style smooth integer sine approximation accurate to <0.2%.
    let a = angle_256.rem_euclid(256);
    let (neg, x) = if a < 128 { (false, a) } else { (true, a - 128) };
    // x in 0..128 representing 0..pi
    let num = 4 * x * (128 - x);
    let den = 40960 - num; // 5 * 128^2 / 2 - ... -> Bhaskara I scaled: 5*128^2 = 81920? Wait:
    // Exact Bhaskara I for x in [0, 128]: sin(pi*x/128) ≈ 16*x*(128-x) / (5*128^2 - 4*x*(128-x))
    let p = (x as i64) * ((128 - x) as i64);
    let _ = (num, den);
    let numer = 16 * p * (ONE as i64);
    let denom = 5 * 128 * 128 - 4 * p;
    let val = (numer / denom.max(1)) as i32;
    if neg { -val } else { val }
}

pub fn cos_fp(angle_256: i32) -> i32 {
    sin_fp(angle_256 + 64)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Vec3 {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Vec3 {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    pub const fn from_ints(x: i32, y: i32, z: i32) -> Self {
        Self {
            x: x * ONE,
            y: y * ONE,
            z: z * ONE,
        }
    }

    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    pub fn dot(self, o: Self) -> i32 {
        fmul(self.x, o.x) + fmul(self.y, o.y) + fmul(self.z, o.z)
    }

    pub fn cross(self, o: Self) -> Self {
        Self::new(
            fmul(self.y, o.z) - fmul(self.z, o.y),
            fmul(self.z, o.x) - fmul(self.x, o.z),
            fmul(self.x, o.y) - fmul(self.y, o.x),
        )
    }

    pub fn normalize(self) -> Self {
        let len2 = ((self.x as i64) * (self.x as i64)
            + (self.y as i64) * (self.y as i64)
            + (self.z as i64) * (self.z as i64))
            >> 16;
        let len = isqrt64(len2.max(1) as u64) as i32;
        if len == 0 {
            return Self::new(0, ONE, 0);
        }
        Self::new(
            (((self.x as i64) << 8) / (len as i64)) as i32,
            (((self.y as i64) << 8) / (len as i64)) as i32,
            (((self.z as i64) << 8) / (len as i64)) as i32,
        )
    }
}

fn isqrt64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = 1u64 << ((64 - n.leading_zeros()).div_ceil(2));
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// 4x4 fixed-point (16.16) transformation & camera matrix.
#[derive(Clone, Copy, Debug)]
pub struct Mat4 {
    pub m: [[i32; 4]; 4],
}

impl Mat4 {
    pub const fn identity() -> Self {
        Self {
            m: [
                [ONE, 0, 0, 0],
                [0, ONE, 0, 0],
                [0, 0, ONE, 0],
                [0, 0, 0, ONE],
            ],
        }
    }

    pub fn translate(tx: i32, ty: i32, tz: i32) -> Self {
        let mut r = Self::identity();
        r.m[0][3] = tx;
        r.m[1][3] = ty;
        r.m[2][3] = tz;
        r
    }

    pub fn rot_y(a: i32) -> Self {
        let (s, c) = (sin_fp(a), cos_fp(a));
        let mut r = Self::identity();
        r.m[0][0] = c;
        r.m[0][2] = s;
        r.m[2][0] = -s;
        r.m[2][2] = c;
        r
    }

    pub fn rot_x(a: i32) -> Self {
        let (s, c) = (sin_fp(a), cos_fp(a));
        let mut r = Self::identity();
        r.m[1][1] = c;
        r.m[1][2] = -s;
        r.m[2][1] = s;
        r.m[2][2] = c;
        r
    }

    pub fn rot_z(a: i32) -> Self {
        let (s, c) = (sin_fp(a), cos_fp(a));
        let mut r = Self::identity();
        r.m[0][0] = c;
        r.m[0][1] = -s;
        r.m[1][0] = s;
        r.m[1][1] = c;
        r
    }

    pub fn mul(self, rhs: Self) -> Self {
        let mut out = [[0i32; 4]; 4];
        for (i, row) in out.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                let mut acc = 0i64;
                for k in 0..4 {
                    acc += (self.m[i][k] as i64) * (rhs.m[k][j] as i64);
                }
                *cell = (acc >> 16) as i32;
            }
        }
        Self { m: out }
    }

    pub fn transform(self, v: Vec3) -> Vec3 {
        Vec3::new(
            fmul(self.m[0][0], v.x) + fmul(self.m[0][1], v.y) + fmul(self.m[0][2], v.z) + self.m[0][3],
            fmul(self.m[1][0], v.x) + fmul(self.m[1][1], v.y) + fmul(self.m[1][2], v.z) + self.m[1][3],
            fmul(self.m[2][0], v.x) + fmul(self.m[2][1], v.y) + fmul(self.m[2][2], v.z) + self.m[2][3],
        )
    }
}

/// Built-in procedural textures sampled with perspective-correct `(u, v)`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Texture {
    Solid,
    NeonGrid,
    Checker,
    HeightPlasma,
}

#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub pos: Vec3,
    pub u: i32,
    pub v: i32,
    pub color: u32,
}

/// 3D rendering context owning a Z-buffer and camera/lighting parameters.
pub struct Renderer3D {
    pub width: i32,
    pub height: i32,
    pub fov: i32,
    pub light_dir: Vec3,
    pub ambient: i32, // 0..=255
    zbuf: Vec<i32>,
    pub triangles_drawn: u32,
}

impl Renderer3D {
    pub fn new(width: i32, height: i32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        Self {
            width: w,
            height: h,
            fov: (w.min(h) * 85) / 100,
            light_dir: Vec3::new(ONE / 2, ONE, -ONE / 2).normalize(),
            ambient: 72,
            zbuf: vec![i32::MAX; (w * h) as usize],
            triangles_drawn: 0,
        }
    }

    pub fn resize(&mut self, width: i32, height: i32) {
        let w = width.max(1);
        let h = height.max(1);
        if (w, h) != (self.width, self.height) {
            self.width = w;
            self.height = h;
            self.fov = (w.min(h) * 85) / 100;
            self.zbuf.resize((w * h) as usize, i32::MAX);
        }
    }

    pub fn clear_depth(&mut self) {
        self.zbuf.fill(i32::MAX);
        self.triangles_drawn = 0;
    }

    /// Projects a camera-space point `(x, y, z)` into viewport coordinates `(sx, sy, z)`.
    fn project(&self, p: Vec3) -> Option<(i32, i32, i32)> {
        if p.z <= ONE / 4 {
            return None;
        }
        let sx = self.width / 2 + (((p.x as i64) * (self.fov as i64)) / (p.z as i64)) as i32;
        let sy = self.height / 2 - (((p.y as i64) * (self.fov as i64)) / (p.z as i64)) as i32;
        Some((sx, sy, p.z))
    }

    /// Draws a textured, Z-buffered, directional-lit triangle onto `canvas` inside `viewport`.
    pub fn draw_triangle(
        &mut self,
        canvas: &mut Canvas,
        viewport: Rect,
        mvp: Mat4,
        v0: Vertex,
        v1: Vertex,
        v2: Vertex,
        tex: Texture,
        wireframe: bool,
    ) {
        let p0 = mvp.transform(v0.pos);
        let p1 = mvp.transform(v1.pos);
        let p2 = mvp.transform(v2.pos);
        let (Some((x0, y0, z0)), Some((x1, y1, z1)), Some((x2, y2, z2))) =
            (self.project(p0), self.project(p1), self.project(p2))
        else {
            return;
        };

        // Compute directional + ambient light intensity from face normal.
        let n = p1.sub(p0).cross(p2.sub(p0)).normalize();
        let ndotl = n.dot(self.light_dir).abs(); // two-sided lighting for surfaces
        let shade = (self.ambient + ((ndotl as i64 * (255 - self.ambient) as i64) >> 16) as i32)
            .clamp(40, 255) as u32;

        if wireframe {
            let col = scale_color(v0.color, shade);
            canvas.line(viewport.x + x0, viewport.y + y0, viewport.x + x1, viewport.y + y1, col, 1);
            canvas.line(viewport.x + x1, viewport.y + y1, viewport.x + x2, viewport.y + y2, col, 1);
            canvas.line(viewport.x + x2, viewport.y + y2, viewport.x + x0, viewport.y + y0, col, 1);
            self.triangles_drawn += 1;
            return;
        }

        let area = edge(x0, y0, x1, y1, x2, y2);
        if area == 0 {
            return;
        }
        let min_x = x0.min(x1).min(x2).max(0);
        let max_x = x0.max(x1).max(x2).min(self.width - 1);
        let min_y = y0.min(y1).min(y2).max(0);
        let max_y = y0.max(y1).max(y2).min(self.height - 1);
        if min_x > max_x || min_y > max_y {
            return;
        }

        // Perspective-correct reciprocals: 1/z, u/z, v/z scaled by 2^24.
        let iz0 = (1i64 << 30) / (z0.max(1) as i64);
        let iz1 = (1i64 << 30) / (z1.max(1) as i64);
        let iz2 = (1i64 << 30) / (z2.max(1) as i64);
        let uz0 = ((v0.u as i64) * iz0) >> 16;
        let uz1 = ((v1.u as i64) * iz1) >> 16;
        let uz2 = ((v2.u as i64) * iz2) >> 16;
        let vz0 = ((v0.v as i64) * iz0) >> 16;
        let vz1 = ((v1.v as i64) * iz1) >> 16;
        let vz2 = ((v2.v as i64) * iz2) >> 16;

        let sign: i64 = if area > 0 { 1 } else { -1 };
        let abs_area = area.abs();
        let base_col = v0.color;

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let w0 = edge(x1, y1, x2, y2, x, y).saturating_mul(sign);
                let w1 = edge(x2, y2, x0, y0, x, y).saturating_mul(sign);
                let w2 = edge(x0, y0, x1, y1, x, y).saturating_mul(sign);
                if w0 < 0 || w1 < 0 || w2 < 0 {
                    continue;
                }
                let z = ((w0.saturating_mul(z0 as i64)
                    .saturating_add(w1.saturating_mul(z1 as i64))
                    .saturating_add(w2.saturating_mul(z2 as i64)))
                    / abs_area) as i32;
                let zi = (y * self.width + x) as usize;
                if z >= self.zbuf[zi] {
                    continue;
                }
                self.zbuf[zi] = z;

                let col = match tex {
                    Texture::Solid => scale_color(base_col, shade),
                    Texture::HeightPlasma => {
                        let c = blend_tri_color(v0.color, v1.color, v2.color, w0, w1, w2, abs_area);
                        scale_color(c, shade)
                    }
                    Texture::NeonGrid | Texture::Checker => {
                        let iz = (w0 * iz0 + w1 * iz1 + w2 * iz2) / abs_area;
                        let u = if iz > 0 {
                            (((w0 * uz0 + w1 * uz1 + w2 * uz2) / abs_area) << 16) / iz
                        } else {
                            0
                        };
                        let v = if iz > 0 {
                            (((w0 * vz0 + w1 * vz1 + w2 * vz2) / abs_area) << 16) / iz
                        } else {
                            0
                        };
                        let tx = sample_texture(tex, u as i32, v as i32, base_col);
                        scale_color(tx, shade)
                    }
                };
                canvas.put(viewport.x + x, viewport.y + y, col);
            }
        }
        self.triangles_drawn += 1;
    }

    /// Draws a unit cube centered at origin with model-view matrix `mvp`.
    pub fn draw_cube(
        &mut self,
        canvas: &mut Canvas,
        viewport: Rect,
        mvp: Mat4,
        half: i32,
        color: u32,
        tex: Texture,
        wireframe: bool,
    ) {
        let p = [
            Vec3::new(-half, -half, -half),
            Vec3::new(half, -half, -half),
            Vec3::new(half, half, -half),
            Vec3::new(-half, half, -half),
            Vec3::new(-half, -half, half),
            Vec3::new(half, -half, half),
            Vec3::new(half, half, half),
            Vec3::new(-half, half, half),
        ];
        let faces: [([usize; 4], u32); 6] = [
            ([0, 1, 2, 3], color),
            ([5, 4, 7, 6], color),
            ([4, 0, 3, 7], 0x8b5cf6),
            ([1, 5, 6, 2], 0x22d3ee),
            ([3, 2, 6, 7], 0x2f6bff),
            ([4, 5, 1, 0], 0xec4899),
        ];
        for (f, col) in faces {
            let v0 = Vertex { pos: p[f[0]], u: 0, v: 0, color: col };
            let v1 = Vertex { pos: p[f[1]], u: ONE, v: 0, color: col };
            let v2 = Vertex { pos: p[f[2]], u: ONE, v: ONE, color: col };
            let v3 = Vertex { pos: p[f[3]], u: 0, v: ONE, color: col };
            self.draw_triangle(canvas, viewport, mvp, v0, v1, v2, tex, wireframe);
            self.draw_triangle(canvas, viewport, mvp, v0, v2, v3, tex, wireframe);
        }
    }
}

#[inline]
fn edge(ax: i32, ay: i32, bx: i32, by: i32, cx: i32, cy: i32) -> i64 {
    (cx as i64 - ax as i64) * (by as i64 - ay as i64)
        - (cy as i64 - ay as i64) * (bx as i64 - ax as i64)
}

#[inline]
fn scale_color(c: u32, s: u32) -> u32 {
    let r = (((c >> 16) & 0xFF) * s / 255).min(255);
    let g = (((c >> 8) & 0xFF) * s / 255).min(255);
    let b = ((c & 0xFF) * s / 255).min(255);
    (r << 16) | (g << 8) | b
}

fn blend_tri_color(c0: u32, c1: u32, c2: u32, w0: i64, w1: i64, w2: i64, area: i64) -> u32 {
    let ch = |sh: u32| -> u32 {
        let v = (w0 * ((c0 >> sh) & 0xFF) as i64
            + w1 * ((c1 >> sh) & 0xFF) as i64
            + w2 * ((c2 >> sh) & 0xFF) as i64)
            / area;
        v.clamp(0, 255) as u32
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

fn sample_texture(tex: Texture, u: i32, v: i32, base: u32) -> u32 {
    let uf = (u.rem_euclid(ONE) >> 8) & 0xFF; // 0..255
    let vf = (v.rem_euclid(ONE) >> 8) & 0xFF;
    match tex {
        Texture::Checker => {
            if ((uf >> 5) ^ (vf >> 5)) & 1 == 0 {
                base
            } else {
                scale_color(base, 110)
            }
        }
        Texture::NeonGrid => {
            if uf < 16 || vf < 16 || uf > 240 || vf > 240 {
                0x22d3ee
            } else {
                scale_color(base, 140)
            }
        }
        _ => base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prism3d_regression_near_plane_huge_screen_coords_never_overflow() {
        let mut r = Renderer3D::new(64, 64);
        let mut canvas = Canvas::new(64, 64);
        let vp = Rect::new(0, 0, 64, 64);
        let v0 = Vertex { pos: Vec3::new(0, 0, ONE / 2), u: 0, v: 0, color: 0x38BDF8 };
        let v1 = Vertex { pos: Vec3::new(50 * ONE, 0, ONE / 4 + 1), u: ONE, v: 0, color: 0x22D3EE };
        let v2 = Vertex { pos: Vec3::new(0, 50 * ONE, ONE / 4 + 1), u: 0, v: ONE, color: 0x8B5CF6 };
        r.draw_triangle(&mut canvas, vp, Mat4::identity(), v0, v1, v2, Texture::Solid, false);
        assert_eq!(r.triangles_drawn, 1);
    }
}
