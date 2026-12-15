use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

thread_local! {
    static PROGRESS: Cell<f32> = const { Cell::new(0.0) };
    static SIZE: RefCell<(u32, u32)> = const { RefCell::new((960, 640)) };
}

#[wasm_bindgen]
pub fn set_progress(value: f32) {
    PROGRESS.with(|p| p.set(value.clamp(0.0, 1.0)));
}

#[wasm_bindgen]
pub fn set_size(width: u32, height: u32) {
    SIZE.with(|s| *s.borrow_mut() = (width.max(320), height.max(420)));
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    camera: [f32; 4],
    fog: [f32; 4],
}

type V3 = [f32; 3];

fn add(a: V3, b: V3) -> V3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn sub(a: V3, b: V3) -> V3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn scale(a: V3, s: f32) -> V3 { [a[0] * s, a[1] * s, a[2] * s] }
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: V3, b: V3) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(0.0001);
    scale(a, 1.0 / l)
}
fn rotate(p: V3, r: V3) -> V3 {
    let (sx, cx) = r[0].sin_cos();
    let p = [p[0], p[1] * cx - p[2] * sx, p[1] * sx + p[2] * cx];
    let (sy, cy) = r[1].sin_cos();
    let p = [p[0] * cy + p[2] * sy, p[1], -p[0] * sy + p[2] * cy];
    let (sz, cz) = r[2].sin_cos();
    [p[0] * cz - p[1] * sz, p[0] * sz + p[1] * cz, p[2]]
}
fn col(hex: u32) -> [f32; 3] {
    let f = |v: u32| ((v as f32) / 255.0).powf(2.2);
    [f((hex >> 16) & 255), f((hex >> 8) & 255), f(hex & 255)]
}

struct Builder {
    verts: Vec<Vertex>,
}

impl Builder {
    fn new() -> Self { Self { verts: Vec::with_capacity(90_000) } }
    fn tri(&mut self, a: V3, b: V3, c: V3, color: u32) {
        let n = norm(cross(sub(b, a), sub(c, a)));
        let cc = col(color);
        for p in [a, b, c] {
            self.verts.push(Vertex { pos: p, normal: n, color: cc });
        }
    }
    fn quad(&mut self, a: V3, b: V3, c: V3, d: V3, color: u32) {
        self.tri(a, b, c, color);
        self.tri(a, c, d, color);
    }
    fn box_at(&mut self, center: V3, size: V3, color: u32, rot: V3) {
        let h = [size[0] / 2.0, size[1] / 2.0, size[2] / 2.0];
        let corners: [V3; 8] = [
            [-h[0], -h[1], -h[2]], [h[0], -h[1], -h[2]], [h[0], h[1], -h[2]], [-h[0], h[1], -h[2]],
            [-h[0], -h[1], h[2]], [h[0], -h[1], h[2]], [h[0], h[1], h[2]], [-h[0], h[1], h[2]],
        ];
        let p: Vec<V3> = corners.iter().map(|c| add(center, rotate(*c, rot))).collect();
        let faces = [
            [4, 5, 6, 7], [1, 0, 3, 2], [5, 1, 2, 6],
            [0, 4, 7, 3], [7, 6, 2, 3], [0, 1, 5, 4],
        ];
        for f in faces {
            self.quad(p[f[0]], p[f[1]], p[f[2]], p[f[3]], color);
        }
    }
    fn bx(&mut self, x: f32, y: f32, z: f32, w: f32, h: f32, d: f32, color: u32) {
        self.box_at([x, y, z], [w, h, d], color, [0.0, 0.0, 0.0]);
    }
    fn sphere(&mut self, center: V3, radii: V3, color: u32) {
        let lat = 9;
        let lon = 12;
        let point = |i: usize, j: usize| -> V3 {
            let theta = (i as f32 / lat as f32) * std::f32::consts::PI;
            let phi = (j as f32 / lon as f32) * std::f32::consts::TAU;
            [
                center[0] + radii[0] * theta.sin() * phi.cos(),
                center[1] + radii[1] * theta.cos(),
                center[2] + radii[2] * theta.sin() * phi.sin(),
            ]
        };
        for i in 0..lat {
            for j in 0..lon {
                self.quad(point(i, j), point(i, j + 1), point(i + 1, j + 1), point(i + 1, j), color);
            }
        }
    }
    fn ball(&mut self, x: f32, y: f32, z: f32, r: f32, color: u32) {
        self.sphere([x, y, z], [r, r, r], color);
    }
    fn cylinder(&mut self, center: V3, radius: f32, height: f32, color: u32, rot: V3) {
        let seg = 16;
        let local = |angle: f32, y: f32, r: f32| -> V3 {
            add(center, rotate([r * angle.cos(), y, r * angle.sin()], rot))
        };
        for i in 0..seg {
            let a0 = i as f32 / seg as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / seg as f32 * std::f32::consts::TAU;
            self.quad(
                local(a0, -height / 2.0, radius), local(a1, -height / 2.0, radius),
                local(a1, height / 2.0, radius), local(a0, height / 2.0, radius), color,
            );
            let top = add(center, rotate([0.0, height / 2.0, 0.0], rot));
            let bottom = add(center, rotate([0.0, -height / 2.0, 0.0], rot));
            self.tri(top, local(a0, height / 2.0, radius), local(a1, height / 2.0, radius), color);
            self.tri(bottom, local(a1, -height / 2.0, radius), local(a0, -height / 2.0, radius), color);
        }
    }
    fn cyl(&mut self, x: f32, y: f32, z: f32, r: f32, h: f32, color: u32) {
        self.cylinder([x, y, z], r, h, color, [0.0, 0.0, 0.0]);
    }
    fn cone(&mut self, center: V3, radius: f32, height: f32, color: u32, rot: V3) {
        let seg = 16;
        let tip = add(center, rotate([0.0, height / 2.0, 0.0], rot));
        let base = add(center, rotate([0.0, -height / 2.0, 0.0], rot));
        for i in 0..seg {
            let a0 = i as f32 / seg as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / seg as f32 * std::f32::consts::TAU;
            let p0 = add(center, rotate([radius * a0.cos(), -height / 2.0, radius * a0.sin()], rot));
            let p1 = add(center, rotate([radius * a1.cos(), -height / 2.0, radius * a1.sin()], rot));
            self.tri(p0, p1, tip, color);
            self.tri(base, p1, p0, color);
        }
    }
}

// Palette
const INK: u32 = 0x10233b;
const BLUE: u32 = 0x1463ff;
const CYAN: u32 = 0x19c2d8;
const GREEN: u32 = 0x16b364;
const MOSS: u32 = 0x2e9e57;
const AMBER: u32 = 0xffb020;
const CORAL: u32 = 0xff6b57;
const CREAM: u32 = 0xfff3d6;
const WOOD: u32 = 0x8a5a34;
const WHITE: u32 = 0xffffff;

fn tree(b: &mut Builder, x: f32, z: f32, s: f32) {
    b.cyl(x, 0.75 * s, z, 0.22 * s, 1.5 * s, 0x7a4a2b);
    b.ball(x, 2.2 * s, z, 1.08 * s, MOSS);
    b.ball(x - 0.68 * s, 1.78 * s, z, 0.78 * s, 0x35c978);
    b.ball(x + 0.68 * s, 1.85 * s, z, 0.78 * s, 0x35c978);
    b.ball(x - 0.35 * s, 2.55 * s, z + 0.55 * s, 0.16 * s, 0xff8fab);
    b.ball(x + 0.45 * s, 2.3 * s, z + 0.62 * s, 0.14 * s, 0xffd34d);
}

fn shop(b: &mut Builder, x: f32, z: f32, w: f32, h: f32, wall: u32, roof: u32, sign: u32) {
    b.bx(x, h / 2.0, z, w, h, 5.0, wall);
    b.box_at([x, h + 0.38, z], [w + 1.1, 0.45, 6.1], roof, [0.0, 0.0, 0.045]);
    b.box_at([x - w * 0.26, h + 0.75, z], [w * 0.58, 0.32, 6.2], roof, [0.0, 0.0, 0.5]);
    b.box_at([x + w * 0.26, h + 0.75, z], [w * 0.58, 0.32, 6.2], roof, [0.0, 0.0, -0.5]);
    b.bx(x, h - 0.85, z + 2.58, w * 0.74, 1.08, 0.16, sign);
    for i in 0..5 {
        b.ball(x - w * 0.28 + i as f32 * w * 0.14, h - 0.85, z + 2.72, 0.13, WHITE);
    }
    b.bx(x - w * 0.25, h * 0.34, z + 2.58, w * 0.3, h * 0.4, 0.14, 0x9edcff);
    b.bx(x + w * 0.25, h * 0.27, z + 2.58, w * 0.24, h * 0.54, 0.16, 0x6f4525);
    b.ball(x + w * 0.17, h * 0.3, z + 2.72, 0.09, AMBER);
    for i in 0..6 {
        b.bx(x - w * 0.37 + i as f32 * w * 0.148, h * 0.62, z + 3.1, w * 0.14, 0.16, 1.3,
             if i % 2 == 0 { roof } else { WHITE });
    }
    // Window boxes with flowers
    b.bx(x - w * 0.25, h * 0.12, z + 2.8, w * 0.34, 0.32, 0.5, WOOD);
    for i in 0..5 {
        b.ball(x - w * 0.38 + i as f32 * w * 0.07, h * 0.12 + 0.3, z + 2.85, 0.13,
               [0xff8fab, 0xffd34d, CORAL][i % 3]);
    }
}

fn crate_fruit(b: &mut Builder, x: f32, z: f32, fruit: u32) {
    b.bx(x, 0.38, z, 1.5, 0.72, 1.05, 0xa96f3f);
    b.bx(x, 0.78, z, 1.58, 0.12, 1.12, WOOD);
    for i in 0..6 {
        b.ball(x - 0.48 + (i % 3) as f32 * 0.48, 0.95, z - 0.24 + (i / 3) as f32 * 0.48, 0.21, fruit);
    }
}

fn shelf(b: &mut Builder, x: f32, z: f32) {
    b.bx(x, 1.7, z - 0.28, 3.6, 3.4, 0.35, WOOD);
    let colors = [CORAL, AMBER, GREEN, CYAN, 0x7c5cff, 0xff8fab];
    for row in 0..3 {
        let y = 0.75 + row as f32 * 1.02;
        b.bx(x, y, z + 0.1, 3.5, 0.16, 0.9, 0xa96f3f);
        for i in 0..6 {
            let jx = x - 1.42 + i as f32 * 0.57;
            b.cyl(jx, y + 0.4, z + 0.12, 0.21, 0.64, colors[(row * 2 + i) % colors.len()]);
            b.cyl(jx, y + 0.77, z + 0.12, 0.22, 0.1, CREAM);
        }
    }
}

fn toolbox(b: &mut Builder, x: f32, z: f32, color: u32) {
    b.bx(x, 0.3, z, 1.25, 0.55, 0.65, color);
    b.bx(x, 0.68, z, 0.75, 0.14, 0.16, 0x40536b);
}

fn wrench(b: &mut Builder, x: f32, y: f32, z: f32) {
    b.box_at([x, y, z], [0.13, 0.9, 0.13], 0xb9c7d6, [0.0, 0.0, 0.55]);
    b.cylinder([x + 0.3, y + 0.45, z], 0.26, 0.12, 0xd7e3ef, [std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
    b.cylinder([x + 0.3, y + 0.45, z + 0.02], 0.15, 0.14, 0x8fa3b8, [std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
}

struct Person {
    x: f32, z: f32, y: f32, shirt: u32, skin: u32, wave: bool, phase: f32, face_yaw: f32,
}

fn person(b: &mut Builder, p: &Person, t: f32) {
    let bob = (t * 2.2 + p.phase).sin().abs() * 0.07;
    let y = p.y + bob;
    let (x, z) = (p.x, p.z);
    let fwd = [p.face_yaw.sin(), 0.0, p.face_yaw.cos()];
    let side = [p.face_yaw.cos(), 0.0, -p.face_yaw.sin()];
    let at = |sx: f32, sy: f32, fz: f32| -> V3 {
        [x + side[0] * sx + fwd[0] * fz, y + sy, z + side[2] * sx + fwd[2] * fz]
    };
    // Legs and shoes
    for s in [-1.0f32, 1.0] {
        let c = at(s * 0.24, 0.55, 0.0);
        b.cylinder(c, 0.18, 1.05, 0x24344d, [0.0, 0.0, 0.0]);
        let shoe = at(s * 0.24, 0.09, 0.13);
        b.box_at(shoe, [0.34, 0.17, 0.58], 0x24344d, [0.0, p.face_yaw, 0.0]);
    }
    // Torso with a soft belly and collar
    b.sphere(at(0.0, 1.68, 0.0), [0.52, 0.68, 0.4], p.shirt);
    b.cylinder(at(0.0, 2.28, 0.02), 0.3, 0.22, WHITE, [0.0, 0.0, 0.0]);
    // Arms: one may wave
    for s in [-1.0f32, 1.0] {
        let waving = p.wave && s > 0.0;
        let ang = if waving { -2.55 + (t * 5.0 + p.phase).sin() * 0.38 } else { s * 0.2 };
        let shoulder = at(s * 0.55, 2.18, 0.0);
        let dir_local = [ang.sin() * -s, -ang.cos(), 0.0];
        // Rotate arm direction by yaw around Y
        let dir = [
            dir_local[0] * p.face_yaw.cos() + dir_local[2] * p.face_yaw.sin(),
            dir_local[1],
            -dir_local[0] * p.face_yaw.sin() + dir_local[2] * p.face_yaw.cos(),
        ];
        let mid = add(shoulder, scale(dir, 0.5));
        let hand = add(shoulder, scale(dir, 1.05));
        // Arm as a stretched sphere along its direction approximation
        b.sphere(mid, [0.17, 0.55, 0.17], p.shirt);
        if waving {
            b.sphere(add(shoulder, scale(dir, 0.55)), [0.16, 0.5, 0.16], p.shirt);
        }
        b.ball(hand[0], hand[1], hand[2], 0.17, p.skin);
    }
    // Head and beautiful Ghibli inspired face
    let head = at(0.0, 2.74, 0.0);
    b.sphere(head, [0.45, 0.48, 0.43], p.skin);
    // Hair cap and fringe
    b.sphere(at(0.0, 2.94, -0.07), [0.47, 0.34, 0.45], 0x2b211c);
    b.sphere(at(-0.22, 3.02, 0.28), [0.24, 0.18, 0.2], 0x2b211c);
    b.sphere(at(0.2, 3.04, 0.28), [0.26, 0.18, 0.2], 0x2b211c);
    for s in [-1.0f32, 1.0] {
        // Ears
        b.sphere(at(s * 0.44, 2.72, 0.0), [0.1, 0.15, 0.12], p.skin);
        // Big kind eyes with highlights
        b.sphere(at(s * 0.16, 2.78, 0.4), [0.09, 0.13, 0.05], WHITE);
        b.sphere(at(s * 0.16, 2.77, 0.45), [0.055, 0.085, 0.04], 0x2b211c);
        b.ball(at(s * 0.14, 2.82, 0.49)[0], at(s * 0.14, 2.82, 0.49)[1], at(s * 0.14, 2.82, 0.49)[2], 0.025, WHITE);
        // Eyebrows and blush
        let brow = at(s * 0.16, 2.97, 0.42);
        b.box_at(brow, [0.2, 0.04, 0.04], 0x3a2a22, [0.0, p.face_yaw, s * -0.14]);
        b.sphere(at(s * 0.29, 2.6, 0.36), [0.12, 0.07, 0.05], 0xffa7a0);
    }
    // Nose and smile made from small spheres along an arc
    b.ball(at(0.0, 2.66, 0.45)[0], at(0.0, 2.66, 0.45)[1], at(0.0, 2.66, 0.45)[2], 0.065, 0xe8a37c);
    for i in 0..7 {
        let a = std::f32::consts::PI * (0.15 + 0.7 * i as f32 / 6.0);
        let m = at(a.cos() * 0.15, 2.58 - a.sin() * 0.09, 0.43);
        b.ball(m[0], m[1], m[2], 0.032, 0x8a4b3a);
    }
}

fn van(b: &mut Builder, x: f32, z: f32, color: u32, t: f32, phase: f32) {
    let x = x + (t * 0.7 + phase).sin() * 0.22;
    b.bx(x - 0.7, 1.55, z, 4.8, 2.35, 2.25, WHITE);
    b.bx(x + 2.45, 1.25, z, 1.7, 1.75, 2.15, color);
    b.bx(x + 2.75, 1.72, z + 1.12, 1.15, 0.8, 0.1, 0x9edcff);
    b.bx(x - 0.7, 1.95, z + 1.16, 3.3, 0.85, 0.1, BLUE);
    for i in 0..6 {
        b.ball(x - 1.95 + i as f32 * 0.5, 1.95, z + 1.24, 0.12, WHITE);
    }
    for (wx, wz) in [(-2.15, 1.12), (2.25, 1.12), (-2.15, -1.12), (2.25, -1.12)] {
        b.cylinder([x + wx, 0.52, z + wz], 0.52, 0.32, 0x17202c, [std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
        b.cylinder([x + wx, 0.52, z + wz], 0.22, 0.36, WHITE, [std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
    }
}

fn door_frame(b: &mut Builder, z: f32, color: u32) {
    b.bx(-4.6, 4.0, z, 0.45, 8.0, 0.45, color);
    b.bx(4.6, 4.0, z, 0.45, 8.0, 0.45, color);
    b.bx(0.0, 8.0, z, 9.65, 0.45, 0.45, color);
    b.bx(0.0, 7.62, z + 0.28, 9.2, 0.16, 0.16, WHITE);
    b.ball(-4.6, 8.25, z, 0.34, AMBER);
    b.ball(4.6, 8.25, z, 0.34, AMBER);
}

fn card3d(b: &mut Builder, x: f32, y: f32, z: f32, color: u32, t: f32, phase: f32) {
    let y = y + (t * 1.5 + phase).sin() * 0.22;
    b.bx(x, y, z, 4.6, 1.55, 0.22, WHITE);
    b.ball(x - 1.75, y, z + 0.2, 0.42, color);
    b.ball(x - 1.75, y + 0.08, z + 0.58, 0.14, WHITE);
    for row in 0..2 {
        for i in 0..5 {
            b.bx(x - 0.75 + i as f32 * 0.42, y + 0.28 - row as f32 * 0.52, z + 0.14,
                 0.3, 0.13, 0.06, if row == 0 { INK } else { 0x8fa3b8 });
        }
    }
}

fn build_scene(t: f32) -> Vec<Vertex> {
    let mut b = Builder::new();
    // Ground, road, sidewalks
    b.bx(0.0, -0.06, -45.0, 95.0, 0.1, 195.0, 0x9fd8a8);
    b.bx(0.0, 0.02, -45.0, 11.0, 0.09, 195.0, 0x40536b);
    b.bx(-7.0, 0.05, -45.0, 3.0, 0.12, 195.0, 0xe8eef5);
    b.bx(7.0, 0.05, -45.0, 3.0, 0.12, 195.0, 0xe8eef5);
    let mut rz = 24.0;
    while rz > -112.0 {
        b.bx(0.0, 0.09, rz, 0.35, 0.04, 2.6, WHITE);
        rz -= 6.0;
    }
    // Flowers along the street, deterministic
    let flower_colors = [0xff8fab, 0xffd34d, WHITE, CORAL];
    for i in 0..70 {
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let fx = side * (6.1 + ((i * 37 % 10) as f32) * 0.32);
        let fz = 10.0 - (i as f32) * 1.5;
        b.cyl(fx, 0.17, fz, 0.03, 0.34, MOSS);
        b.ball(fx, 0.42, fz, 0.11, flower_colors[i % 4]);
    }
    // Clouds
    for i in 0..8 {
        let cx = -22.0 + i as f32 * 6.0 + (t * 0.25 + i as f32).sin() * 0.6;
        let cy = 14.0 + (i % 3) as f32 * 2.0;
        let cz = 14.0 - i as f32 * 15.0;
        b.sphere([cx, cy, cz], [2.3, 1.25, 1.5], WHITE);
        b.sphere([cx - 1.9, cy - 0.3, cz], [1.6, 1.0, 1.25], WHITE);
        b.sphere([cx + 1.9, cy - 0.22, cz], [1.7, 1.05, 1.3], WHITE);
    }
    // Sun
    b.ball(24.0, 19.0, 18.0, 2.6, 0xffd34d);
    b.ball(24.0, 19.0, 18.0, 3.4, 0xffe9a8);

    let people = [
        Person { x: -5.2, z: 2.0, y: 0.0, shirt: GREEN, skin: 0xf2b183, wave: true, phase: 0.4, face_yaw: 0.25 },
        Person { x: 5.4, z: 1.0, y: 0.0, shirt: BLUE, skin: 0xc97b4a, wave: false, phase: 1.4, face_yaw: -0.25 },
        Person { x: -4.8, z: -31.5, y: 0.0, shirt: CORAL, skin: 0xf2b183, wave: false, phase: 2.2, face_yaw: 0.0 },
        Person { x: -4.6, z: -43.0, y: 0.0, shirt: GREEN, skin: 0xf2b183, wave: true, phase: 0.9, face_yaw: 0.3 },
        Person { x: 4.7, z: -44.0, y: 0.0, shirt: 0x7c5cff, skin: 0xc97b4a, wave: true, phase: 2.8, face_yaw: -0.3 },
        Person { x: -1.65, z: -40.2, y: 0.0, shirt: 0xff8c42, skin: 0xf2b183, wave: false, phase: 1.1, face_yaw: 0.85 },
        Person { x: 1.65, z: -40.2, y: 0.0, shirt: INK, skin: 0xc97b4a, wave: false, phase: 2.0, face_yaw: -0.85 },
        Person { x: -4.8, z: -64.0, y: 0.0, shirt: BLUE, skin: 0xf2b183, wave: true, phase: 0.2, face_yaw: 0.25 },
        Person { x: 4.9, z: -62.0, y: 0.0, shirt: CYAN, skin: 0xc97b4a, wave: false, phase: 1.8, face_yaw: -0.2 },
        Person { x: 6.4, z: -62.5, y: 0.0, shirt: AMBER, skin: 0x8a5a3b, wave: true, phase: 3.1, face_yaw: -0.35 },
        Person { x: -3.9, z: -62.5, y: 0.0, shirt: 0xff8fab, skin: 0xf2b183, wave: true, phase: 2.5, face_yaw: 0.2 },
        Person { x: -4.6, z: -91.0, y: 0.0, shirt: GREEN, skin: 0xf2b183, wave: true, phase: 0.7, face_yaw: 0.2 },
        Person { x: 4.6, z: -91.0, y: 0.0, shirt: BLUE, skin: 0xc97b4a, wave: true, phase: 1.6, face_yaw: -0.2 },
    ];

    // Scene 1: street
    shop(&mut b, -10.5, -2.0, 8.0, 6.2, CREAM, CORAL, GREEN);
    shop(&mut b, 10.5, -2.0, 8.0, 6.2, 0xeaf2ff, BLUE, BLUE);
    shop(&mut b, -10.5, -15.0, 8.0, 6.2, 0xe9fff4, CYAN, 0x0e9db3);
    shop(&mut b, 10.5, -15.0, 8.0, 6.2, 0xfff0f0, AMBER, CORAL);
    shelf(&mut b, -6.4, 1.8);
    crate_fruit(&mut b, -5.7, -0.6, CORAL);
    crate_fruit(&mut b, -7.1, -0.7, AMBER);
    crate_fruit(&mut b, -6.4, -2.1, 0x7ed957);
    b.cyl(-8.2, 0.58, 1.6, 0.62, 1.15, 0xe8dcc3);
    b.cyl(-8.9, 0.5, 0.4, 0.56, 1.0, 0xdcc7a3);
    // Plumber fixing a pipe
    b.cyl(7.6, 1.7, -4.5, 0.34, 3.4, CYAN);
    b.cylinder([6.15, 4.05, -4.5], 0.3, 1.9, CYAN, [0.0, 0.0, std::f32::consts::FRAC_PI_2]);
    b.ball(7.05, 3.9, -4.5, 0.42, CYAN);
    let plumber = Person { x: 6.1, z: -3.2, y: 0.0, shirt: BLUE, skin: 0xc97b4a, wave: false, phase: 0.5, face_yaw: 0.45 };
    person(&mut b, &plumber, t);
    wrench(&mut b, 6.75, 1.85, -3.7);
    toolbox(&mut b, 5.1, -2.2, CORAL);
    for i in 0..5 {
        b.ball(7.55, 0.4 + i as f32 * 0.3, -3.9, 0.09, 0x54c8ff);
    }
    // AC mechanic on a ladder
    b.bx(-7.7, 4.7, -12.2, 2.5, 1.55, 0.75, WHITE);
    for i in 0..4 {
        b.bx(-7.7, 4.25 + i as f32 * 0.32, -11.78, 2.05, 0.13, 0.08, CYAN);
    }
    b.cylinder([-7.7, 4.72, -11.74], 0.48, 0.1, 0xbfe0ff, [std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
    b.box_at([-6.15, 2.1, -11.3], [0.14, 4.4, 0.14], 0xb9c7d6, [0.0, 0.0, 0.16]);
    b.box_at([-5.25, 2.1, -11.3], [0.14, 4.4, 0.14], 0xb9c7d6, [0.0, 0.0, 0.16]);
    for i in 0..5 {
        b.bx(-5.7, 0.65 + i as f32 * 0.82, -11.3, 1.0, 0.11, 0.14, 0xd7e3ef);
    }
    let mechanic = Person { x: -5.7, z: -10.9, y: 1.55, shirt: 0x0e9db3, skin: 0x8a5a3b, wave: false, phase: 1.2, face_yaw: -0.5 };
    person(&mut b, &mechanic, t);
    wrench(&mut b, -6.35, 4.35, -11.1);
    toolbox(&mut b, -4.6, -10.2, CYAN);
    for i in 0..6 {
        b.ball(-6.9 + i as f32 * 0.3, 3.6 - (i as f32).sin() * 0.12, -10.85, 0.13, 0xbfefff);
    }
    tree(&mut b, -7.5, 6.0, 1.0);
    tree(&mut b, 7.5, 6.0, 1.1);
    tree(&mut b, -7.5, -20.0, 0.95);
    tree(&mut b, 7.5, -20.0, 1.0);
    door_frame(&mut b, -8.0, AMBER);

    // Scene 2: quiet emotional low point
    b.bx(-8.5, 4.0, -27.0, 0.5, 8.0, 16.0, 0xffe1a8);
    b.bx(8.5, 4.0, -27.0, 0.5, 8.0, 16.0, 0xffe1a8);
    b.bx(-4.8, 0.75, -29.0, 9.0, 1.15, 2.2, WOOD);
    b.bx(-4.8, 1.42, -29.0, 9.4, 0.25, 2.5, 0xa96f3f);
    // Empty calendar board
    b.bx(-8.15, 4.7, -27.0, 0.18, 3.4, 5.8, WHITE);
    b.bx(-8.0, 6.05, -27.0, 0.2, 0.7, 5.8, CORAL);
    for row in 0..3 {
        b.bx(-8.0, 5.15 - row as f32 * 0.85, -27.0, 0.2, 0.55, 4.9, 0xeef2f7);
    }
    // Clock with moving hand
    b.cylinder([5.8, 5.2, -31.0], 1.55, 0.22, WHITE, [std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
    b.cylinder([5.8, 5.2, -30.86], 1.62, 0.1, INK, [std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
    b.cylinder([5.8, 5.2, -30.8], 1.45, 0.12, WHITE, [std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
    let hand_a = -t * 0.7;
    b.box_at([5.8 + hand_a.sin() * 0.5, 5.2 + hand_a.cos() * 0.5, -30.68],
             [0.13, 1.15, 0.08], CORAL, [0.0, 0.0, -hand_a]);
    // Missed call phone
    b.box_at([5.2, 2.7, -25.0], [2.25, 4.4, 0.28], INK, [0.0, -0.35, 0.0]);
    b.box_at([5.32, 2.7, -24.82], [1.95, 3.9, 0.1], WHITE, [0.0, -0.35, 0.0]);
    b.ball(5.32, 3.55, -24.72, 0.42, 0xffe1dc);
    b.ball(5.32, 3.55, -24.55, 0.24, CORAL);
    for i in 0..4 {
        b.bx(4.75 + i as f32 * 0.38, 2.55, -24.68, 0.26, 0.14, 0.06, INK);
    }
    b.bx(5.32, 1.75, -24.68, 1.15, 0.42, 0.08, CORAL);
    for i in 0..3 {
        let cx = 3.8 + i as f32 * 1.7;
        b.bx(cx, 0.75, -20.5, 1.1, 0.18, 1.1, 0xcbd8e6);
        b.bx(cx, 1.35, -21.0, 1.1, 1.25, 0.18, 0xcbd8e6);
    }
    // Grey cloud and rain
    b.sphere([0.0, 9.2, -27.0], [2.4, 1.25, 1.6], 0x93a9bd);
    b.sphere([-1.9, 8.95, -27.0], [1.7, 1.0, 1.3], 0xa8bacb);
    b.sphere([1.9, 9.0, -27.0], [1.8, 1.05, 1.35], 0x7e94aa);
    for i in 0..14 {
        let rx = -3.4 + i as f32 * 0.52;
        let ry = 7.3 - ((t * 2.0 + i as f32 * 0.37) % 1.6);
        b.box_at([rx, ry, -26.4], [0.05, 0.75, 0.05], 0x7fc8f8, [0.0, 0.0, 0.18]);
    }
    door_frame(&mut b, -34.0, CORAL);

    // Scene 3: handshake spark and orders
    // Handshake arms and golden spark
    b.cylinder([-0.55, 2.05, -39.72], 0.15, 1.55, 0xff8c42, [0.0, 0.0, 1.25]);
    b.cylinder([0.55, 2.05, -39.72], 0.15, 1.55, INK, [0.0, 0.0, -1.25]);
    b.ball(0.0, 1.95, -39.7, 0.23, 0xf2b183);
    let pulse = 1.0 + (t * 3.0).sin() * 0.14;
    b.ball(0.0, 3.7, -40.1, 0.36 * pulse, 0xffd34d);
    for i in 0..16 {
        let a = i as f32 / 16.0 * std::f32::consts::TAU + t * 0.6;
        b.box_at([a.cos() * 0.9 * pulse, 3.7 + a.sin() * 0.9 * pulse, -40.1],
                 [0.09, 0.72, 0.09], if i % 2 == 0 { AMBER } else { WHITE },
                 [0.0, 0.0, a + std::f32::consts::FRAC_PI_2]);
        b.ball(a.cos() * 1.45 * pulse, 3.7 + a.sin() * 1.45 * pulse, -40.1, 0.09, WHITE);
    }
    b.bx(0.0, 5.9, -41.6, 4.4, 1.0, 0.18, INK);
    for i in 0..7 {
        b.ball(-1.65 + i as f32 * 0.55, 5.9, -41.45, 0.13, WHITE);
    }
    // Big phone
    b.box_at([5.4, 3.1, -49.0], [2.7, 5.3, 0.32], INK, [0.0, -0.3, 0.0]);
    b.box_at([5.55, 3.1, -48.8], [2.35, 4.7, 0.1], 0xf7fbff, [0.0, -0.3, 0.0]);
    b.ball(5.55, 4.45, -48.68, 0.48, BLUE);
    b.ball(5.55, 4.45, -48.45, 0.2, WHITE);
    b.bx(5.55, 3.35, -48.68, 1.5, 0.5, 0.08, GREEN);
    for i in 0..5 {
        b.ball(5.05 + i as f32 * 0.25, 3.35, -48.6, 0.07, WHITE);
    }
    card3d(&mut b, -5.4, 5.4, -46.0, AMBER, t, 0.4);
    card3d(&mut b, -5.8, 3.2, -50.0, BLUE, t, 1.7);
    card3d(&mut b, 5.2, 6.3, -54.0, CYAN, t, 2.9);
    for i in 0..5 {
        b.bx(-6.5 + i as f32 * 1.35, 0.58, -40.5, 1.15, 1.15, 1.15,
             if i % 2 == 0 { AMBER } else { 0xffd34d });
    }
    door_frame(&mut b, -58.0, GREEN);

    // Scene 4: growth
    shop(&mut b, -11.0, -70.0, 11.0, 8.5, CREAM, GREEN, GREEN);
    shop(&mut b, 11.5, -76.0, 9.0, 7.5, 0xeaf2ff, BLUE, BLUE);
    shelf(&mut b, -6.2, -66.5);
    crate_fruit(&mut b, -5.4, -64.2, CORAL);
    crate_fruit(&mut b, -7.0, -64.3, 0xffd34d);
    van(&mut b, 6.8, -66.0, CYAN, t, 0.5);
    van(&mut b, -6.9, -79.0, BLUE, t, 2.4);
    tree(&mut b, -7.5, -58.0, 1.0);
    tree(&mut b, 7.5, -84.0, 1.1);
    door_frame(&mut b, -84.0, BLUE);

    // Scene 5: bigger building
    b.bx(0.0, 12.0, -104.0, 15.0, 24.0, 8.0, 0xeaf2ff);
    b.bx(0.0, 24.6, -104.0, 16.0, 2.2, 9.0, BLUE);
    b.cone([0.0, 27.2, -104.0], 8.5, 3.4, GREEN, [0.0, std::f32::consts::FRAC_PI_4, 0.0]);
    b.bx(0.0, 21.5, -99.9, 10.0, 2.4, 0.18, BLUE);
    for i in 0..7 {
        b.ball(-3.3 + i as f32 * 1.1, 21.5, -99.75, 0.3, WHITE);
    }
    for fy in 0..5 {
        for fx in 0..4 {
            let warm = (fx + fy) % 3 == 0;
            b.bx(-5.1 + fx as f32 * 3.4, 5.0 + fy as f32 * 3.4, -99.92, 2.15, 2.15, 0.14,
                 if warm { 0xffd34d } else { 0xbfe0ff });
        }
    }
    b.bx(0.0, 2.6, -99.9, 3.4, 5.2, 0.2, INK);
    b.bx(-11.0, 6.5, -101.0, 7.0, 13.0, 6.0, 0x315b8f);
    b.bx(11.0, 5.5, -101.0, 7.0, 11.0, 6.0, 0x315b8f);
    for i in 0..6 {
        b.bx(-12.5 + (i % 2) as f32 * 3.0, 4.0 + (i / 2) as f32 * 3.2, -97.9, 1.5, 1.5, 0.12, 0xffe1a8);
        b.bx(9.5 + (i % 2) as f32 * 3.0, 3.6 + (i / 2) as f32 * 3.0, -97.9, 1.5, 1.5, 0.12, 0xffe1a8);
    }
    tree(&mut b, -7.5, -92.0, 1.15);
    tree(&mut b, 7.5, -92.0, 1.15);

    for p in &people {
        person(&mut b, p, t);
    }
    b.verts
}

fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let f = 1.0 / (fov_y / 2.0).tan();
    let mut m = [[0.0; 4]; 4];
    m[0][0] = f / aspect;
    m[1][1] = f;
    m[2][2] = far / (near - far);
    m[2][3] = -1.0;
    m[3][2] = (far * near) / (near - far);
    m
}

fn look_at(eye: V3, target: V3, up: V3) -> [[f32; 4]; 4] {
    let f = norm(sub(target, eye));
    let s = norm(cross(f, up));
    let u = cross(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.0],
    ]
}

fn mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = a[0][r] * b[c][0] + a[1][r] * b[c][1] + a[2][r] * b[c][2] + a[3][r] * b[c][3];
        }
    }
    out
}

const SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    fog: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: Uniforms;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) world: vec3<f32>,
}

@vertex
fn vs_main(
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
) -> VsOut {
    var out: VsOut;
    out.clip = u.view_proj * vec4<f32>(pos, 1.0);
    out.normal = normal;
    out.color = color;
    out.world = pos;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let sun_dir = normalize(vec3<f32>(0.45, 0.85, 0.55));
    let diffuse = max(dot(n, sun_dir), 0.0);
    let sky_ambient = 0.42 + 0.22 * max(n.y, 0.0);
    let view_dir = normalize(u.camera.xyz - in.world);
    let half_dir = normalize(sun_dir + view_dir);
    let spec = pow(max(dot(n, half_dir), 0.0), 42.0) * 0.16;
    var lit = in.color * (sky_ambient + diffuse * 0.78) + vec3<f32>(spec);
    // Warm Ghibli grade
    lit = mix(lit, lit * vec3<f32>(1.05, 1.0, 0.92), 0.55);
    let dist = length(u.camera.xyz - in.world);
    let fog_amount = smoothstep(42.0, 118.0, dist);
    lit = mix(lit, u.fog.rgb, fog_amount * 0.82);
    return vec4<f32>(lit, 1.0);
}
"#;

struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    vertex_buffer: wgpu::Buffer,
    depth_view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl Renderer {
    async fn new(canvas: web_sys::HtmlCanvasElement) -> Result<Self, JsValue> {
        let (width, height) = SIZE.with(|s| *s.borrow());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::GL,
            ..Default::default()
        });
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| JsValue::from_str(&format!("surface: {e}")))?;
        let mut adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await;
        if adapter.is_none() {
            adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: true,
                })
                .await;
        }
        let adapter = adapter.ok_or_else(|| JsValue::from_str("adapter not found"))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("boostx rust device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                memory_hints: Default::default(),
            }, None)
            .await
            .map_err(|e| JsValue::from_str(&format!("device: {e}")))?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("boostx shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &bind_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&bind_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("boostx pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
                        wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x3 },
                        wgpu::VertexAttribute { offset: 24, shader_location: 2, format: wgpu::VertexFormat::Float32x3 },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        // 32 MB dynamic vertex buffer, rebuilt each frame for animation
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vertices"),
            size: 32 * 1024 * 1024,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let depth_view = Self::make_depth(&device, width, height);
        Ok(Self {
            surface, device, queue, config, pipeline, uniform_buffer, bind_group,
            vertex_buffer, depth_view, width, height,
        })
    }

    fn make_depth(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24Plus,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        }).create_view(&Default::default())
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == self.width && height == self.height {
            return;
        }
        self.width = width;
        self.height = height;
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.depth_view = Self::make_depth(&self.device, width, height);
    }

    fn frame(&mut self, progress: f32, time: f32) {
        let (w, h) = SIZE.with(|s| *s.borrow());
        self.resize(w, h);
        let verts = build_scene(time);
        let bytes = bytemuck::cast_slice(&verts);
        if bytes.len() as u64 <= self.vertex_buffer.size() {
            self.queue.write_buffer(&self.vertex_buffer, 0, bytes);
        }
        let z = 27.0 - progress * 112.0;
        let eye = [
            (progress * std::f32::consts::TAU).sin() * 1.15,
            4.35 + (progress * std::f32::consts::PI * 3.0).sin() * 0.35,
            z,
        ];
        let aspect = self.width as f32 / self.height as f32;
        let view_proj = mul(
            perspective(58.0f32.to_radians(), aspect, 0.1, 220.0),
            look_at(eye, [0.0, 3.35, z - 18.0], [0.0, 1.0, 0.0]),
        );
        let fog = col(0xe4f2df);
        let uniforms = Uniforms {
            view_proj,
            camera: [eye[0], eye[1], eye[2], time],
            fog: [fog[0], fog[1], fog[2], 1.0],
        };
        self.queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(_) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("boostx pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.62, g: 0.84, b: 0.94, a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            let max_verts=(self.vertex_buffer.size() as usize)/std::mem::size_of::<Vertex>();
            pass.draw(0..verts.len().min(max_verts) as u32, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
    }
}

#[wasm_bindgen]
pub fn start(canvas: web_sys::HtmlCanvasElement) {
    wasm_bindgen_futures::spawn_local(async move {
        let renderer = match Renderer::new(canvas).await {
            Ok(r) => Rc::new(RefCell::new(r)),
            Err(e) => {
                let _ = &e;
                if let Some(window) = web_sys::window() {
                    if let Some(doc) = window.document() {
                        if let Some(el) = doc.get_element_by_id("fallback") {
                            let _ = el.set_attribute("style", "display:block");
                            if let Some(msg) = doc.get_element_by_id("fallbackMsg") {
                                msg.set_text_content(Some(&format!("Rust 3D error: {:?}", e)));
                            }
                        }
                    }
                }
                return;
            }
        };
        let window = web_sys::window().expect("window");
        let start_ms = window.performance().map(|p| p.now()).unwrap_or(0.0);
        let shown = Rc::new(Cell::new(PROGRESS.with(|p| p.get())));
        let callback: Rc<RefCell<Option<Closure<dyn FnMut()>>>> = Rc::new(RefCell::new(None));
        let callback_clone = callback.clone();
        *callback.borrow_mut() = Some(Closure::wrap(Box::new(move || {
            let now = web_sys::window()
                .and_then(|w| w.performance())
                .map(|p| p.now())
                .unwrap_or(start_ms);
            let time = ((now - start_ms) / 1000.0) as f32;
            let target = PROGRESS.with(|p| p.get());
            let mut cur = shown.get();
            cur += (target - cur) * 0.075;
            if (target - cur).abs() < 0.0004 {
                cur = target;
            }
            shown.set(cur);
            renderer.borrow_mut().frame(cur, time);
            if let Some(w) = web_sys::window() {
                if let Some(cb) = callback_clone.borrow().as_ref() {
                    let _ = w.request_animation_frame(cb.as_ref().unchecked_ref());
                }
            }
        }) as Box<dyn FnMut()>));
        if let Some(cb) = callback.borrow().as_ref() {
            let _ = window.request_animation_frame(cb.as_ref().unchecked_ref());
        }
        // Keep the closure alive for the life of the page
        std::mem::forget(callback);
    });
}
