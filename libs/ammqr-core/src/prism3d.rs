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
        // Shift up by 16 bits in i128 so even tiny vectors (e.g. length 1..100 LSBs) keep <0.01% precision!
        let x = (self.x as i128) << 16;
        let y = (self.y as i128) << 16;
        let z = (self.z as i128) << 16;
        let len2 = (x * x + y * y + z * z) as u128;
        if len2 == 0 {
            return Self::new(0, ONE, 0);
        }
        let len = isqrt128(len2) as i128;
        if len == 0 {
            return Self::new(0, ONE, 0);
        }
        Self::new(
            ((x << 16) / len) as i32,
            ((y << 16) / len) as i32,
            ((z << 16) / len) as i32,
        )
    }
}

fn isqrt128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = 1u128 << ((128 - n.leading_zeros()).div_ceil(2));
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

    pub fn scale(sx: i32, sy: i32, sz: i32) -> Self {
        let mut r = Self::identity();
        r.m[0][0] = sx;
        r.m[1][1] = sy;
        r.m[2][2] = sz;
        r
    }

    /// Builds a left-handed camera view matrix looking from `eye` toward `target` (+Z forward).
    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let fwd = target.sub(eye).normalize();
        let right = up.cross(fwd).normalize();
        let true_up = fwd.cross(right).normalize();
        Self {
            m: [
                [right.x, right.y, right.z, -right.dot(eye)],
                [true_up.x, true_up.y, true_up.z, -true_up.dot(eye)],
                [fwd.x, fwd.y, fwd.z, -fwd.dot(eye)],
                [0, 0, 0, ONE],
            ],
        }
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

/// Camera-space near clipping plane (`z >= 0.25`).
const NEAR_Z: i32 = ONE / 4;

/// 3D rendering context owning a perspective-correct `1/z` Z-buffer and camera/lighting parameters.
pub struct Renderer3D {
    pub width: i32,
    pub height: i32,
    pub fov: i32,
    pub light_dir: Vec3,
    pub ambient: i32, // 0..=255
    pub backface_cull: bool,
    /// Reciprocal depth (`iz = (1 << 30) / z`); larger value = closer to camera (`0` = empty/far).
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
            backface_cull: false,
            zbuf: vec![0; (w * h) as usize],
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
            self.zbuf.resize((w * h) as usize, 0);
        }
    }

    pub fn clear_depth(&mut self) {
        self.zbuf.fill(0);
        self.triangles_drawn = 0;
    }

    /// Projects a camera-space point `(x, y, z)` (`z >= NEAR_Z`) into viewport coordinates `(sx, sy, z)`.
    fn project(&self, p: Vec3) -> Option<(i32, i32, i32)> {
        if p.z < NEAR_Z {
            return None;
        }
        let sx = (self.width as i64) / 2 + ((p.x as i64) * (self.fov as i64)) / (p.z as i64);
        let sy = (self.height as i64) / 2 - ((p.y as i64) * (self.fov as i64)) / (p.z as i64);
        Some((
            sx.clamp(-1_000_000, 1_000_000) as i32,
            sy.clamp(-1_000_000, 1_000_000) as i32,
            p.z,
        ))
    }

    /// Draws a textured, perspective-correct Z-buffered, near-plane-clipped, directional-lit triangle.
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
        let tv0 = Vertex { pos: mvp.transform(v0.pos), ..v0 };
        let tv1 = Vertex { pos: mvp.transform(v1.pos), ..v1 };
        let tv2 = Vertex { pos: mvp.transform(v2.pos), ..v2 };

        // Sutherland-Hodgman near-plane clipping (`z >= NEAR_Z`) so straddling triangles never vanish!
        let mut clipped = [tv0; 4];
        let count = clip_triangle_near_plane(tv0, tv1, tv2, NEAR_Z, &mut clipped);
        if count < 3 {
            return;
        }
        // Compute face normal & directional shading from original camera-space triangle
        let n = tv1.pos.sub(tv0.pos).cross(tv2.pos.sub(tv0.pos)).normalize();
        let ndotl = n.dot(self.light_dir).abs();
        let shade = (self.ambient + ((ndotl as i64 * (255 - self.ambient) as i64) >> 16) as i32)
            .clamp(40, 255) as u32;

        self.rasterize_clipped_tri(canvas, viewport, clipped[0], clipped[1], clipped[2], shade, tex, wireframe);
        if count == 4 {
            self.rasterize_clipped_tri(canvas, viewport, clipped[0], clipped[2], clipped[3], shade, tex, wireframe);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rasterize_clipped_tri(
        &mut self,
        canvas: &mut Canvas,
        viewport: Rect,
        v0: Vertex,
        v1: Vertex,
        v2: Vertex,
        shade: u32,
        tex: Texture,
        wireframe: bool,
    ) {
        let (Some((x0, y0, z0)), Some((x1, y1, z1)), Some((x2, y2, z2))) =
            (self.project(v0.pos), self.project(v1.pos), self.project(v2.pos))
        else {
            return;
        };

        let area = edge(x0, y0, x1, y1, x2, y2);
        if area == 0 || (self.backface_cull && area < 0) {
            return;
        }

        if wireframe {
            let col = scale_color(v0.color, shade);
            for (ax, ay, bx, by) in [(x0, y0, x1, y1), (x1, y1, x2, y2), (x2, y2, x0, y0)] {
                if let Some((cx0, cy0, cx1, cy1)) = clip_line_to_rect(ax, ay, bx, by, self.width - 1, self.height - 1) {
                    canvas.line(viewport.x + cx0, viewport.y + cy0, viewport.x + cx1, viewport.y + cy1, col, 1);
                }
            }
            self.triangles_drawn += 1;
            return;
        }

        let min_x = x0.min(x1).min(x2).max(0);
        let max_x = x0.max(x1).max(x2).min(self.width - 1);
        let min_y = y0.min(y1).min(y2).max(0);
        let max_y = y0.max(y1).max(y2).min(self.height - 1);
        if min_x > max_x || min_y > max_y {
            return;
        }

        // Perspective-correct reciprocals in i128 (overflow-free even for huge near-plane screen coords!)
        let iz0 = (1i128 << 30) / (z0.max(1) as i128);
        let iz1 = (1i128 << 30) / (z1.max(1) as i128);
        let iz2 = (1i128 << 30) / (z2.max(1) as i128);
        let uz0 = ((v0.u as i128) * iz0) >> 16;
        let uz1 = ((v1.u as i128) * iz1) >> 16;
        let uz2 = ((v2.u as i128) * iz2) >> 16;
        let vz0 = ((v0.v as i128) * iz0) >> 16;
        let vz1 = ((v1.v as i128) * iz1) >> 16;
        let vz2 = ((v2.v as i128) * iz2) >> 16;

        let sign: i128 = if area > 0 { 1 } else { -1 };
        let abs_area = (area as i128).abs();
        let base_col = v0.color;

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let w0 = (edge(x1, y1, x2, y2, x, y) as i128) * sign;
                let w1 = (edge(x2, y2, x0, y0, x, y) as i128) * sign;
                let w2 = (edge(x0, y0, x1, y1, x, y) as i128) * sign;
                if w0 < 0 || w1 < 0 || w2 < 0 {
                    continue;
                }
                // Perspective-correct 1/z depth test (larger iz = closer to camera!)
                let iz = (w0 * iz0 + w1 * iz1 + w2 * iz2) / abs_area;
                let iz_key = iz.clamp(1, i32::MAX as i128) as i32;
                let zi = (y * self.width + x) as usize;
                if iz_key <= self.zbuf[zi] {
                    continue;
                }
                self.zbuf[zi] = iz_key;

                let col = match tex {
                    Texture::Solid => scale_color(base_col, shade),
                    Texture::HeightPlasma => {
                        let c = blend_tri_color(v0.color, v1.color, v2.color, w0, w1, w2, abs_area);
                        scale_color(c, shade)
                    }
                    Texture::NeonGrid | Texture::Checker => {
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

    /// Draws a UV-mapped procedural sphere centered at origin (`stacks` latitude × `slices` longitude).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_sphere(
        &mut self,
        canvas: &mut Canvas,
        viewport: Rect,
        mvp: Mat4,
        radius: i32,
        stacks: usize,
        slices: usize,
        color: u32,
        tex: Texture,
        wireframe: bool,
    ) {
        let st = stacks.clamp(3, 24);
        let sl = slices.clamp(4, 32);
        let pt = |i: usize, j: usize| -> Vertex {
            // phi in [0..128] (0..pi), theta in [0..256] (0..2pi)
            let phi = ((i * 128) / st) as i32;
            let theta = ((j * 256) / sl) as i32;
            let sp = sin_fp(phi);
            let cp = cos_fp(phi);
            let stheta = sin_fp(theta);
            let ctheta = cos_fp(theta);
            let x = fmul(radius, fmul(sp, ctheta));
            let y = fmul(radius, cp);
            let z = fmul(radius, fmul(sp, stheta));
            Vertex {
                pos: Vec3::new(x, y, z),
                u: ((j as i32) * ONE) / (sl as i32),
                v: ((i as i32) * ONE) / (st as i32),
                color,
            }
        };
        for i in 0..st {
            for j in 0..sl {
                let v00 = pt(i, j);
                let v10 = pt(i + 1, j);
                let v11 = pt(i + 1, j + 1);
                let v01 = pt(i, j + 1);
                if i > 0 {
                    self.draw_triangle(canvas, viewport, mvp, v00, v10, v11, tex, wireframe);
                }
                if i + 1 < st {
                    self.draw_triangle(canvas, viewport, mvp, v00, v11, v01, tex, wireframe);
                }
            }
        }
    }

    /// Draws an `N × N` height-mapped terrain surface mesh with per-vertex height color shading.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_terrain_grid<F: Fn(i32, i32) -> (i32, u32)>(
        &mut self,
        canvas: &mut Canvas,
        viewport: Rect,
        mvp: Mat4,
        grid_n: usize,
        cell_size: i32,
        height_fn: F,
        tex: Texture,
        wireframe: bool,
    ) {
        let n = grid_n.clamp(1, 32);
        let half = (n as i32 * cell_size) / 2;
        let vtx = |gx: usize, gz: usize| -> Vertex {
            let wx = (gx as i32) * cell_size - half;
            let wz = (gz as i32) * cell_size - half;
            let (wy, color) = height_fn(gx as i32, gz as i32);
            Vertex {
                pos: Vec3::new(wx, wy, wz),
                u: ((gx as i32) * ONE) / (n as i32),
                v: ((gz as i32) * ONE) / (n as i32),
                color,
            }
        };
        for gz in 0..n {
            for gx in 0..n {
                let v00 = vtx(gx, gz);
                let v10 = vtx(gx + 1, gz);
                let v11 = vtx(gx + 1, gz + 1);
                let v01 = vtx(gx, gz + 1);
                self.draw_triangle(canvas, viewport, mvp, v00, v10, v11, tex, wireframe);
                self.draw_triangle(canvas, viewport, mvp, v00, v11, v01, tex, wireframe);
            }
        }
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

fn lerp_vertex_near(a: Vertex, b: Vertex, near_z: i32) -> Vertex {
    let dz = (b.pos.z - a.pos.z) as i128;
    if dz == 0 {
        return a;
    }
    // t in 16.16 fixed-point: ((near_z - a.z) << 16) / (b.z - a.z)
    let t = (((near_z - a.pos.z) as i128) << 16) / dz;
    let lerp = |va: i32, vb: i32| -> i32 {
        (va as i128 + (((vb as i128 - va as i128) * t) >> 16)) as i32
    };
    let lerp_ch = |sh: u32| -> u32 {
        let ca = ((a.color >> sh) & 0xFF) as i128;
        let cb = ((b.color >> sh) & 0xFF) as i128;
        (ca + (((cb - ca) * t) >> 16)).clamp(0, 255) as u32
    };
    Vertex {
        pos: Vec3::new(lerp(a.pos.x, b.pos.x), lerp(a.pos.y, b.pos.y), near_z),
        u: lerp(a.u, b.u),
        v: lerp(a.v, b.v),
        color: (lerp_ch(16) << 16) | (lerp_ch(8) << 8) | lerp_ch(0),
    }
}

/// Sutherland-Hodgman clips triangle `(v0, v1, v2)` against camera-space plane `z >= near_z`.
/// Writes 0, 3, or 4 vertices into `out` and returns the vertex count.
fn clip_triangle_near_plane(v0: Vertex, v1: Vertex, v2: Vertex, near_z: i32, out: &mut [Vertex; 4]) -> usize {
    let input = [v0, v1, v2];
    let mut n = 0usize;
    for i in 0..3 {
        let cur = input[i];
        let next = input[(i + 1) % 3];
        let cur_in = cur.pos.z >= near_z;
        let next_in = next.pos.z >= near_z;
        if cur_in && next_in {
            if n < 4 {
                out[n] = next;
                n += 1;
            }
        } else if cur_in && !next_in {
            if n < 4 {
                out[n] = lerp_vertex_near(cur, next, near_z);
                n += 1;
            }
        } else if !cur_in && next_in {
            if n < 4 {
                out[n] = lerp_vertex_near(cur, next, near_z);
                n += 1;
            }
            if n < 4 {
                out[n] = next;
                n += 1;
            }
        }
    }
    n
}

/// Cohen-Sutherland 2D line clipper to `[0..=max_x, 0..=max_y]`.
fn clip_line_to_rect(mut x0: i32, mut y0: i32, mut x1: i32, mut y1: i32, max_x: i32, max_y: i32) -> Option<(i32, i32, i32, i32)> {
    const INSIDE: u8 = 0;
    const LEFT: u8 = 1;
    const RIGHT: u8 = 2;
    const BOTTOM: u8 = 4;
    const TOP: u8 = 8;
    let code = |x: i32, y: i32| -> u8 {
        let mut c = INSIDE;
        if x < 0 { c |= LEFT; } else if x > max_x { c |= RIGHT; }
        if y < 0 { c |= TOP; } else if y > max_y { c |= BOTTOM; }
        c
    };
    let mut c0 = code(x0, y0);
    let mut c1 = code(x1, y1);
    for _ in 0..8 {
        if (c0 | c1) == 0 {
            return Some((x0, y0, x1, y1));
        }
        if (c0 & c1) != 0 {
            return None;
        }
        let out_c = if c0 != 0 { c0 } else { c1 };
        let dx = (x1 as i64) - (x0 as i64);
        let dy = (y1 as i64) - (y0 as i64);
        let (nx, ny) = if (out_c & TOP) != 0 {
            let x = if dy != 0 { x0 as i64 + (dx * (0 - y0 as i64)) / dy } else { x0 as i64 };
            (x as i32, 0)
        } else if (out_c & BOTTOM) != 0 {
            let x = if dy != 0 { x0 as i64 + (dx * (max_y as i64 - y0 as i64)) / dy } else { x0 as i64 };
            (x as i32, max_y)
        } else if (out_c & RIGHT) != 0 {
            let y = if dx != 0 { y0 as i64 + (dy * (max_x as i64 - x0 as i64)) / dx } else { y0 as i64 };
            (max_x, y as i32)
        } else {
            let y = if dx != 0 { y0 as i64 + (dy * (0 - x0 as i64)) / dx } else { y0 as i64 };
            (0, y as i32)
        };
        if out_c == c0 {
            x0 = nx;
            y0 = ny;
            c0 = code(x0, y0);
        } else {
            x1 = nx;
            y1 = ny;
            c1 = code(x1, y1);
        }
    }
    None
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

fn blend_tri_color(c0: u32, c1: u32, c2: u32, w0: i128, w1: i128, w2: i128, area: i128) -> u32 {
    let ch = |sh: u32| -> u32 {
        let v = (w0 * ((c0 >> sh) & 0xFF) as i128
            + w1 * ((c1 >> sh) & 0xFF) as i128
            + w2 * ((c2 >> sh) & 0xFF) as i128)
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
        for tex in [Texture::Solid, Texture::NeonGrid, Texture::Checker, Texture::HeightPlasma] {
            r.clear_depth();
            r.draw_triangle(&mut canvas, vp, Mat4::identity(), v0, v1, v2, tex, false);
            assert_eq!(r.triangles_drawn, 1);
        }
    }

    #[test]
    fn prism3d_vec3_normalize_near_plane_clip_wireframe_clip_and_primitives() {
        // 1. Tiny Vec3::normalize keeps full 16.16 unit length (~65536), never collapses!
        let tiny = Vec3::new(64, 0, 0).normalize();
        assert!((tiny.x - ONE).abs() <= 2);
        assert_eq!(tiny.y, 0);
        let diag = Vec3::new(100, 100, 0).normalize();
        let len2 = ((diag.x as i64) * (diag.x as i64) + (diag.y as i64) * (diag.y as i64)) >> 16;
        assert!((len2 - ONE as i64).abs() < 64);

        // 2. Near-plane clipping splits straddling triangle instead of dropping it!
        let mut r = Renderer3D::new(64, 64);
        let mut canvas = Canvas::new(96, 96);
        let vp = Rect::new(16, 16, 64, 64);
        let straddle = [
            Vertex { pos: Vec3::new(-ONE, -ONE, -ONE), u: 0, v: 0, color: 0xFF4040 },
            Vertex { pos: Vec3::new(ONE, -ONE, 2 * ONE), u: ONE, v: 0, color: 0x40FF40 },
            Vertex { pos: Vec3::new(0, ONE, 2 * ONE), u: ONE / 2, v: ONE, color: 0x4040FF },
        ];
        r.draw_triangle(&mut canvas, vp, Mat4::identity(), straddle[0], straddle[1], straddle[2], Texture::HeightPlasma, false);
        assert!(r.triangles_drawn >= 1, "near-plane straddling triangle must clip & render");

        // 3. Wireframe clipping must NEVER draw pixels outside `viewport`!
        let mut wf_canvas = Canvas::new(96, 96);
        let big_tri = [
            Vertex { pos: Vec3::new(-10 * ONE, -10 * ONE, ONE), u: 0, v: 0, color: 0xFFFFFF },
            Vertex { pos: Vec3::new(10 * ONE, 0, ONE), u: ONE, v: 0, color: 0xFFFFFF },
            Vertex { pos: Vec3::new(0, 10 * ONE, ONE), u: 0, v: ONE, color: 0xFFFFFF },
        ];
        r.draw_triangle(&mut wf_canvas, vp, Mat4::identity(), big_tri[0], big_tri[1], big_tri[2], Texture::Solid, true);
        // Border outside viewport (x=0..16) must stay completely untouched (0)!
        for y in 0..96 {
            for x in 0..16 {
                assert_eq!(wf_canvas.px[(y * 96 + x) as usize], 0);
            }
        }

        // 4. Mat4::look_at, Mat4::scale, draw_sphere & draw_terrain_grid
        r.clear_depth();
        let view = Mat4::look_at(Vec3::from_ints(0, 1, -4), Vec3::from_ints(0, 0, 0), Vec3::from_ints(0, 1, 0));
        let model = Mat4::scale(ONE, ONE, ONE);
        r.draw_sphere(&mut canvas, vp, view.mul(model), ONE, 6, 8, 0x38BDF8, Texture::NeonGrid, false);
        assert!(r.triangles_drawn > 20);
        r.clear_depth();
        let terrain_view = Mat4::look_at(Vec3::from_ints(0, 3, -5), Vec3::from_ints(0, 0, 0), Vec3::from_ints(0, 1, 0));
        r.draw_terrain_grid(
            &mut canvas,
            vp,
            terrain_view,
            4,
            ONE / 2,
            |gx, gz| (sin_fp((gx + gz) * 24) / 4, 0x22D3EE),
            Texture::Checker,
            false,
        );
        assert!(r.triangles_drawn >= 24, "terrain grid must rasterize visible triangles");
    }
}
