//! The Visualizer's GPU effects: WGSL programs that draw the stage from
//! the sound ([`super::visuals`]) at the display's frame rate. Each one
//! shares [`PRELUDE`]: the uniforms (the spectrum, a waveform, the theme's
//! brand gradient and the sound's energies) and the helpers they draw with
//! (noise, the brand's colors, tone mapping).
//!
//! - **Aurora**: curtains of light over mountains and a lake that mirrors
//!   them, rising with the spectrum, the stars twinkling with the highs.
//! - **Warp**: a tunnel of lit panels the music drives through, faster with
//!   the bass, its rings flashing on the beat.
//! - **Ribbons**: the waveform as twisting neon ribbons over a mirror.
//! - **Horizon**: a neon grid to the far horizon, between wireframe
//!   mountains the spectrum lifts, toward a striped sun.

use std::{cell::RefCell, collections::HashMap};

use nsh_core::{prelude::*, shader::Shader, shader::UniformValue};

use super::video::Effect;

/// What every effect reads and draws with. `struct Uniforms` is the same
/// for each, so the stage sets them all one way ([`super::video`]).
const PRELUDE: &str = r#"
struct Uniforms {
    // The 64 bands of the spectrum, 0..1, low to high.
    levels: array<vec4f, 16>,
    // 128 samples of the waveform, -1..1.
    wave: array<vec4f, 32>,
    // The brand gradient: from, via, to (sRGB).
    palette: array<vec4f, 3>,
    bass: f32,
    mid: f32,
    high: f32,
    // 1 on a beat, fading to 0.
    beat: f32,
    // How far the music has carried the stage: grows faster when loud.
    travel: f32,
}

const PI: f32 = 3.14159265;
const TAU: f32 = 6.28318531;

fn band(i: i32) -> f32 {
    let k = clamp(i, 0, 63);
    return uniforms.levels[k / 4][k % 4];
}

// The spectrum at `x` (0 low, 1 high), between bands.
fn spectrum(x: f32) -> f32 {
    let f = clamp(x, 0.0, 1.0) * 63.0;
    let i = i32(floor(f));
    return mix(band(i), band(i + 1), f - floor(f));
}

fn wave_sample(i: i32) -> f32 {
    let k = clamp(i, 0, 127);
    return uniforms.wave[k / 4][k % 4];
}

// The waveform at `x` (0..1), smoothly between samples.
fn wave(x: f32) -> f32 {
    let f = clamp(x, 0.0, 1.0) * 127.0;
    let i = i32(floor(f));
    let a = f - floor(f);
    return mix(wave_sample(i), wave_sample(i + 1), a * a * (3.0 - 2.0 * a));
}

fn to_linear(c: vec3f) -> vec3f {
    return pow(max(c, vec3f(0.0)), vec3f(2.2));
}

// The brand gradient (linear light): `t` runs from, via, to and back, so a
// `t` that grows sweeps it to and fro.
fn brand(t: f32) -> vec3f {
    let u = abs(fract(t * 0.5) * 2.0 - 1.0);
    let a = uniforms.palette[0].rgb;
    let b = uniforms.palette[1].rgb;
    let c = uniforms.palette[2].rgb;
    return to_linear(select(mix(b, c, u * 2.0 - 1.0), mix(a, b, u * 2.0), u < 0.5));
}

// The brand's color at its brightest: its hue and saturation, full light.
fn neon(t: f32) -> vec3f {
    let c = brand(t);
    return c / max(max(c.r, max(c.g, c.b)), 0.001);
}

// `c` turned around the gray axis by `a` radians.
fn hue_rotate(c: vec3f, a: f32) -> vec3f {
    let k = vec3f(0.57735027);
    let ca = cos(a);
    return c * ca + cross(k, c) * sin(a) + k * dot(k, c) * (1.0 - ca);
}

fn hash12(p: vec2f) -> f32 {
    var q = fract(vec3f(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn hash13(p: vec3f) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn noise2(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash12(i);
    let b = hash12(i + vec2f(1.0, 0.0));
    let c = hash12(i + vec2f(0.0, 1.0));
    let d = hash12(i + vec2f(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn noise3(p: vec3f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash13(i), hash13(i + vec3f(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash13(i + vec3f(0.0, 1.0, 0.0)), hash13(i + vec3f(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash13(i + vec3f(0.0, 0.0, 1.0)), hash13(i + vec3f(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash13(i + vec3f(0.0, 1.0, 1.0)), hash13(i + vec3f(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

fn fbm2(p_in: vec2f, octaves: i32) -> f32 {
    var p = p_in;
    var amp = 0.5;
    var sum = 0.0;
    let m = mat2x2f(0.8, -0.6, 0.6, 0.8);
    for (var i = 0; i < octaves; i++) {
        sum += amp * noise2(p);
        p = m * p * 2.03 + vec2f(1.7, 9.2);
        amp *= 0.5;
    }
    return sum;
}

fn rot_x(v: vec3f, a: f32) -> vec3f {
    let c = cos(a);
    let s = sin(a);
    return vec3f(v.x, c * v.y - s * v.z, s * v.y + c * v.z);
}

fn rot_y(v: vec3f, a: f32) -> vec3f {
    let c = cos(a);
    let s = sin(a);
    return vec3f(c * v.x + s * v.z, v.y, -s * v.x + c * v.z);
}

// The point `uv` of the box centered, its short side -0.5..0.5, y up.
fn centered(uv: vec2f) -> vec2f {
    let s = max(min(nsh.size.x, nsh.size.y), 1.0);
    return (uv - 0.5) * nsh.size / s * vec2f(1.0, -1.0);
}

// Half the box's width in `centered` units.
fn half_width() -> f32 {
    return 0.5 * nsh.size.x / max(min(nsh.size.x, nsh.size.y), 1.0);
}

fn aces(x: vec3f) -> vec3f {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
}

// Linear light to the screen: a vignette, ACES's curve, sRGB and a little
// dither so the dark gradients do not band.
fn finish(c: vec3f, uv: vec2f) -> vec4f {
    let v = uv * (1.0 - uv);
    let vignette = pow(clamp(v.x * v.y * 16.0, 0.0, 1.0), 0.2);
    var col = pow(aces(c * vignette), vec3f(1.0 / 2.2));
    col += (hash12(uv * nsh.size * nsh.scale + fract(nsh.time) * 91.0) - 0.5) / 255.0;
    return vec4f(col, 1.0);
}
"#;

const AURORA: &str = r#"
// The ridge of the mountains at `x`, above the horizon.
fn ridge(x: f32) -> f32 {
    return -0.335 + fbm2(vec2f(x * 1.6 + 4.0, 1.3), 5) * 0.16 + fbm2(vec2f(x * 0.5, 7.0), 3) * 0.08;
}

fn sky(p: vec2f, t: f32) -> vec3f {
    // Night: the brand's dark glow at the horizon, black above.
    var col = mix(brand(0.85) * 0.06 + vec3f(0.004, 0.006, 0.014), vec3f(0.001, 0.0015, 0.005), smoothstep(-0.25, 0.55, p.y));
    // Stars, twinkling with the highs.
    let sp = p * 95.0;
    let cell = floor(sp);
    let h = hash12(cell);
    if (h > 0.94) {
        let o = vec2f(hash12(cell + 7.1), hash12(cell + 3.7)) * 0.6 + 0.2;
        let d = length(fract(sp) - o);
        let twinkle = 0.55 + 0.45 * sin(t * (1.5 + h * 4.0) + h * 60.0);
        col += vec3f(0.9, 0.95, 1.0) * smoothstep(0.09, 0.0, d) * twinkle * (0.3 + uniforms.high * 1.8);
    }
    // The curtains, far (faint, high) to near.
    let edge_x = clamp(abs(p.x) / half_width(), 0.0, 1.0);
    for (var i = 0; i < 5; i++) {
        let fi = f32(i);
        let depth = 1.0 + fi * 0.45;
        let x = p.x * (1.5 - fi * 0.14) + fi * 3.1;
        let e = spectrum(0.02 + edge_x * 0.5 + fi * 0.05);
        let fold = fbm2(vec2f(x * 0.8 + t * (0.05 + fi * 0.012), fi * 4.0 + t * 0.03), 4);
        let base = -0.1 + fi * 0.065 + (fold - 0.5) * 0.55 + sin(x * 1.7 + t * 0.21 + fi) * 0.05;
        let d = p.y - base;
        let height = 0.12 + 0.34 * e + 0.12 * uniforms.bass + fi * 0.03;
        // Rays: thin streaks that slide along the curtain.
        let streak = noise2(vec2f(x * 34.0 + fold * 9.0, t * 0.35 + fi * 7.0));
        let rays = 0.3 + 0.7 * streak * streak;
        let rise = exp(-max(d, 0.0) / height * 2.2) * smoothstep(-0.02, 0.012, d);
        let edge = exp(-abs(d) * 70.0);
        let strength = (0.3 + 1.7 * e + 0.8 * uniforms.beat) / depth;
        let along = clamp(max(d, 0.0) / height, 0.0, 1.0);
        let c = mix(neon(fi * 0.21 + t * 0.015), hue_rotate(neon(fi * 0.21 + 0.5 + t * 0.015), 0.7), along);
        col += c * (rise * rays * 0.55 + edge * 0.45) * strength * 0.5;
    }
    // The mountains in front, their rims lit by the curtains.
    let r = ridge(p.x);
    if (p.y < r) {
        let rim = exp(-(r - p.y) * 90.0);
        col = vec3f(0.002, 0.002, 0.004) + neon(0.3 + t * 0.015) * rim * (0.05 + uniforms.mid * 0.25);
    }
    return col;
}

fn shade(uv: vec2f) -> vec4f {
    let t = nsh.time;
    let p = centered(uv);
    let shore = -0.36;
    var col: vec3f;
    if (p.y < shore) {
        // The lake: the sky mirrored, rippling more on the bass.
        let depth = shore - p.y;
        let ripple = (noise2(vec2f(p.x * 6.0, 1.5 / (depth + 0.03) + t * 0.8)) - 0.5) * 0.03 * (1.0 + depth * 6.0) * (1.0 + uniforms.bass * 2.0);
        col = sky(vec2f(p.x + ripple, shore + depth * 1.3 + ripple * 0.4), t) * (0.7 - smoothstep(0.0, 0.3, depth) * 0.35);
    } else {
        col = sky(p, t);
    }
    return finish(col, uv);
}
"#;

const WARP: &str = r#"
fn tunnel(p: vec2f, t: f32) -> vec3f {
    let r = length(p);
    let z = 0.32 / max(r, 0.001) + uniforms.travel * 1.6;
    let a = atan2(p.y, p.x) + z * 0.12 * sin(t * 0.13) + t * 0.04;
    let u = a / TAU;
    let seg = 36.0;
    let cell = vec2f(floor(u * seg), floor(z * 2.0));
    let f = vec2f(fract(u * seg), fract(z * 2.0));
    let h = hash12(cell + 0.5);
    // The spectrum runs around the walls, mirrored left and right.
    let e = spectrum(abs(fract(u + 0.25) - 0.5) * 1.8);
    // Thinner lines up close, where the panels are large.
    let lw = 0.02 + 0.05 * smoothstep(0.9, 0.2, r);
    let gx = smoothstep(lw, 0.0, min(f.x, 1.0 - f.x));
    let gz = smoothstep(lw * 1.4, 0.0, min(f.y, 1.0 - f.y));
    var col = neon(z * 0.04 + abs(u)) * max(gx, gz) * (0.12 + e * 1.3) * 0.6;
    // Panels light up with the highs.
    let lit = step(0.84 - e * 0.4, h) * (0.55 + 0.45 * sin(t * 3.0 + h * 50.0));
    col += neon(h + z * 0.02) * lit * (0.06 + uniforms.high * 0.7) * smoothstep(0.0, 0.25, min(f.x, 1.0 - f.x) * min(f.y, 1.0 - f.y) * 8.0);
    // A ring every few panels flashes on the beat.
    // A ring every few panels flashes on the beat, a few pixels wide at
    // any depth (`z` changes by 0.32 / r² per point).
    let ring = abs(fract(z * 0.25) - 0.5) * 4.0 / (0.32 / max(r * r, 0.0001));
    col += mix(neon(0.8), vec3f(1.0), 0.5) * smoothstep(0.006, 0.0, ring) * (0.05 + uniforms.beat * 1.1);
    // The panels' own faint glow.
    col += neon(u + z * 0.03) * 0.035 * (0.3 + e * 1.5);
    // Streaks of light rushing past.
    let lane = floor(u * 160.0);
    let s = hash12(vec2f(lane, 3.0));
    let streak = step(0.88, s) * pow(fract(z * 0.35 + s * 10.0), 10.0) * smoothstep(0.5, 0.1, abs(fract(u * 160.0) - 0.5));
    col += neon(s + 0.3) * streak * (0.4 + uniforms.bass * 2.5);
    // The far end fades into the core.
    // The far end fades into the core; up close, the walls dim a little.
    return col * smoothstep(0.0, 0.55, r) * smoothstep(0.0, 0.55, r) * mix(1.0, 0.55, smoothstep(0.5, 1.0, r));
}

fn shade(uv: vec2f) -> vec4f {
    let t = nsh.time;
    let p = centered(uv) + vec2f(sin(t * 0.37), cos(t * 0.29)) * 0.06;
    // Each channel a little apart, more on the beat.
    let split = 0.008 + uniforms.beat * 0.03 + uniforms.bass * 0.01;
    var col = vec3f(tunnel(p * (1.0 + split), t).r, tunnel(p, t).g, tunnel(p * (1.0 - split), t).b);
    let r = length(p);
    col += mix(neon(t * 0.02), vec3f(1.0), 0.4) * (0.012 / (r + 0.03)) * (0.35 + uniforms.bass * 1.5 + uniforms.beat * 1.2);
    return finish(col, uv);
}
"#;

const RIBBONS: &str = r#"
fn ribbons(p: vec2f, x: f32, t: f32) -> vec3f {
    var col = vec3f(0.0);
    let scale = 1.0 / (0.008 * 2.0 * half_width());
    let taper = pow(sin(clamp(x, 0.0, 1.0) * PI), 0.8);
    for (var k = 0; k < 7; k++) {
        let fk = f32(k);
        let phase = fk * 0.9 + t * (0.32 + fk * 0.035);
        // The ribbons twist: their amplitude swings through zero, as a
        // ribbon turned in depth.
        let amp = (0.2 + uniforms.bass * 0.22) * cos(phase);
        let at = x + fk * 0.011;
        let w0 = wave(at);
        let slope = (wave(at + 0.004) - wave(at - 0.004)) * amp * taper * scale;
        let y = (w0 * amp + sin(x * 5.0 + phase) * 0.07) * taper + (fk - 3.0) * 0.014;
        let d = abs(p.y - y) / sqrt(1.0 + slope * slope);
        let width = 0.0018 + abs(sin(phase)) * 0.0022 + uniforms.beat * 0.002;
        let core = smoothstep(width, 0.0, d);
        let glow = 0.0008 / (d * d + 0.0008) * 0.22 + exp(-d * 16.0) * 0.06;
        let near = 0.4 + 0.6 * (0.5 + 0.5 * sin(phase));
        let c = neon(fk * 0.13 + t * 0.03 + x * 0.4);
        col += mix(c, vec3f(1.0), core * 0.5) * (core * 1.6 + glow) * near * (0.45 + uniforms.mid * 1.3);
    }
    return col;
}

fn shade(uv: vec2f) -> vec4f {
    let t = nsh.time;
    let p = centered(uv);
    let floor_y = -0.34;
    // The spectrum, a soft haze behind.
    var col = neon(0.6 + uv.x * 0.3) * spectrum(abs(uv.x * 2.0 - 1.0) * 0.8) * 0.025 * exp(-abs(p.y) * 3.0);
    if (p.y > floor_y) {
        col += ribbons(p, uv.x, t);
    } else {
        // The mirror: the ribbons upside down, rippled and dim.
        let depth = floor_y - p.y;
        let ripple = (noise2(vec2f(uv.x * 30.0, depth * 80.0 - t * 2.0)) - 0.5) * 0.012 * (1.0 + uniforms.bass * 2.0);
        col += ribbons(vec2f(p.x, floor_y + depth) + vec2f(0.0, ripple), uv.x + ripple, t) * 0.28 * exp(-depth * 4.0);
        // A grid on the floor.
        let z = 0.1 / (depth + 0.02);
        let gx = abs(fract(p.x * z * 2.0) - 0.5);
        let gz = abs(fract(z - uniforms.travel * 0.8) - 0.5);
        let line = smoothstep(0.47, 0.5, max(gx, gz));
        col += neon(0.9) * line * 0.07 * smoothstep(0.0, 0.2, depth) * (0.5 + uniforms.beat);
    }
    // Sparks rising with the highs.
    let sp = vec2f(p.x * 26.0, p.y * 26.0 - t * 1.4);
    let cell = floor(sp);
    let h = hash12(cell);
    if (h > 0.96) {
        let d = length(fract(sp) - vec2f(hash12(cell + 1.3), hash12(cell + 7.7)) * 0.6 - 0.2);
        col += neon(h * 3.0) * smoothstep(0.08, 0.0, d) * uniforms.high * 2.0;
    }
    return finish(col, uv);
}
"#;

const HORIZON: &str = r#"
// How far from the road the mountains start, and the camera's lens.
const ROAD: f32 = 4.0;
const FOCAL: f32 = 1.6;
// The grid's cell, in the land's units.
const CELL: f32 = 1.5;

// A mountain vertex's height: none on the road, rising beside it into
// jagged peaks the spectrum lifts (the lows close to the road).
fn peak(c: vec2f) -> f32 {
    let side = abs(c.x) - ROAD;
    if (side <= 0.0) {
        return 0.0;
    }
    let ramp = smoothstep(0.0, 2.0, side);
    let q = c * vec2f(0.18, 0.12);
    let ridge = 1.0 - abs(noise2(q) * 2.0 - 1.0);
    let n = ridge * ridge * 0.7 + noise2(q * 2.3 + 5.3) * 0.3 + hash12(c) * 0.06;
    let e = spectrum(clamp(side / 13.0, 0.0, 1.0));
    return ramp * n * (1.4 + side * 0.9) * (0.7 + e * 1.0 + uniforms.bass * 0.25);
}

// The land: triangles between the vertices of a unit grid, so the
// mountains are faceted and the grid's lines are their edges. Its height
// and its slope along x and z (each triangle is flat, so the slope is
// exact and the shading needs no more samples).
fn land(x: f32, z: f32) -> vec3f {
    // Every vertex of the road's cells is flat: nothing to sample there.
    if (abs(x) < ROAD * CELL) {
        return vec3f(0.0);
    }
    let g = vec2f(x, z) / CELL;
    let c = floor(g);
    let f = g - c;
    let h00 = peak(c);
    let h11 = peak(c + vec2f(1.0, 1.0));
    if (f.x > f.y) {
        let h10 = peak(c + vec2f(1.0, 0.0));
        return vec3f(h00 + (h10 - h00) * f.x + (h11 - h10) * f.y, (h10 - h00) / CELL, (h11 - h10) / CELL);
    }
    let h01 = peak(c + vec2f(0.0, 1.0));
    return vec3f(h00 + (h11 - h01) * f.x + (h01 - h00) * f.y, (h11 - h01) / CELL, (h01 - h00) / CELL);
}

fn terrain(x: f32, z: f32) -> f32 {
    return land(x, z).x;
}

// How much of a pixel `fp` wide a line `d` away, `w` pixels thick, covers.
// Once the cells are about a pixel, it fades to their mean so far lines
// do not shimmer.
fn grid_line(d: f32, fp: f32, w: f32) -> f32 {
    let near = clamp((w * 0.5 * fp + fp * 0.5 - d) / fp, 0.0, 1.0);
    return mix(near, min(w * fp, 0.35), smoothstep(0.08, 0.3, fp));
}

fn shade(uv: vec2f) -> vec4f {
    let t = nsh.time;
    let p = centered(uv);
    // A pixel, in `centered` units.
    let px = 1.0 / max(min(nsh.size.x, nsh.size.y) * nsh.scale, 1.0);
    let horizon = -0.1;
    let ro = vec3f(0.0, 0.85 + uniforms.bass * 0.05, uniforms.travel * 4.0);
    let rd = normalize(vec3f(p.x, p.y - horizon, FOCAL));

    // The sky: night above, the brand's dusk low, a haze of clouds.
    let above = p.y - horizon;
    let dusk = brand(0.5) * 0.32;
    var col = mix(dusk, vec3f(0.006, 0.002, 0.02), smoothstep(0.0, 0.45, above));
    col += brand(0.0) * 0.05 * smoothstep(0.6, 0.1, above);
    // (The haze and the stars only where they show.)
    if (above > 0.0 && above < 0.5) {
        let cq = vec2f(p.x * 1.6 + t * 0.01, above * 5.0);
        let cloud = smoothstep(0.45, 0.85, fbm2(cq * vec2f(1.5, 2.5), 5)) * smoothstep(0.0, 0.08, above) * smoothstep(0.5, 0.15, above);
        col += neon(0.5) * cloud * 0.35;
    }
    let sp = p * 90.0;
    let cell = floor(sp);
    if (above > 0.05 && hash12(cell) > 0.965) {
        let twinkle = 0.4 + 0.6 * sin(t * (1.0 + hash12(cell + 7.0) * 3.0) + hash12(cell + 3.0) * TAU);
        col += vec3f(0.9, 0.85, 1.0) * smoothstep(0.12, 0.0, length(fract(sp) - 0.5)) * (0.2 + uniforms.high * 0.8) * twinkle * smoothstep(0.05, 0.3, above);
    }
    // The sun on the horizon: gold to the brand's pink, cut into stripes
    // that thicken toward its foot.
    let radius = 0.24 + uniforms.bass * 0.012 + uniforms.beat * 0.006;
    let sun = vec2f(p.x, above - radius * 0.55);
    let sd = length(sun);
    let up = clamp((sun.y + radius) / (2.0 * radius), 0.0, 1.0);
    let stripes = fract(up * 9.0 + t * 0.25);
    let gap = smoothstep(0.7, 0.05, up) * 0.75;
    let cut = smoothstep(gap - px * 40.0, gap, stripes);
    let disc = clamp((radius - sd) / px, 0.0, 1.0) * select(1.0, cut, up < 0.7);
    let gold = vec3f(1.0, 0.5, 0.03);
    col = mix(col, mix(neon(0.5) * 0.75, gold * 0.85, smoothstep(0.2, 0.95, up)), disc);
    col += neon(0.5) * exp(-max(sd - radius, 0.0) * 7.0) * (0.14 + uniforms.bass * 0.3);

    // The land, marched as a height field all the way to the horizon.
    // Over the road (flat, the mountains beyond its edge) no land is
    // nearer than the point's height or the road's edge, so the march
    // strides that far there at once.
    var dist = 0.1;
    var hit = false;
    if (rd.y < 0.45) {
        for (var i = 0; i < 120; i++) {
            let pos = ro + rd * dist;
            let d = pos.y - terrain(pos.x, pos.z);
            if (d < 0.0015 * dist) {
                hit = true;
                break;
            }
            let clear = min(pos.y, ROAD * CELL - abs(pos.x));
            dist += max(max(d * 0.5, clear), 0.004 * dist + 0.01);
            if (dist > 420.0 || (rd.y > 0.0 && pos.y > 40.0)) {
                break;
            }
        }
        // Grazing rays the march gives up on meet the plain, which goes
        // on to the horizon.
        if (!hit && rd.y < 0.0) {
            dist = -ro.y / rd.y;
            hit = true;
        }
    }
    if (hit) {
        let pos = ro + rd * dist;
        let l = land(pos.x, pos.z);
        let h = l.x;
        let n = normalize(vec3f(-l.y, 1.0, -l.z));
        // How far one pixel across and one down move the point on the
        // land's face (its plane), in cells: the footprint of each family
        // of lines, exact however the face leans, so lines stay as thin
        // as asked.
        let mountain = smoothstep(0.02, 0.25, h);
        let step_ = px / FOCAL;
        let facing = select(min(dot(n, rd), -0.02), max(dot(n, rd), 0.02), dot(n, rd) > 0.0);
        let across = dist * (vec3f(step_, 0.0, 0.0) - rd * (n.x * step_) / facing) / CELL;
        let down = dist * (vec3f(0.0, step_, 0.0) - rd * (n.y * step_) / facing) / CELL;
        let fpx = min(length(vec2f(across.x, down.x)), 2.0);
        let fpz = min(length(vec2f(across.z, down.z)), 2.0);
        let slope = min(length(vec2f(across.x - across.z, down.x - down.z)) * 0.7071, 2.0);
        let f = fract(pos.xz / CELL);
        let dx = 0.5 - abs(f.x - 0.5);
        let dz = 0.5 - abs(f.y - 0.5);
        let dd = abs(f.x - f.y) * 0.7071;
        // Thin wire on the peaks, a little bolder on the road.
        let width = mix(1.3, 0.8, mountain);
        var line = max(grid_line(dx, fpx, width), grid_line(dz, fpz, width));
        line = max(line, grid_line(dd, slope, 0.8) * mountain);
        // A soft bloom a few pixels wide, fading with the distance.
        let near_ = 1.0 - smoothstep(20.0, 160.0, dist);
        // (Where the cells shrink to pixels, it would cover them whole.)
        var bloom = max(exp(-dx / (min(fpx, 0.05) * 3.0)), exp(-dz / (min(fpz, 0.05) * 3.0)));
        bloom = max(bloom, exp(-dd / (min(slope, 0.05) * 3.0)) * mountain);
        let glow = bloom * mix(0.22, 0.04, mountain) * near_;
        // The road's grid in the brand's middle, the peaks' wire in its end.
        let e = spectrum(clamp((abs(pos.x) / CELL - ROAD) / 13.0, 0.0, 1.0));
        let wire = mix(neon(0.5), neon(1.0), mountain);
        // A pulse rolls toward the viewer on the beat.
        let pulse = exp(-abs(fract((pos.z - ro.z) * 0.06 - t * 0.6) - 0.5) * 24.0) * uniforms.beat;
        let lit = max(dot(n, normalize(vec3f(0.4, 0.5, -1.0))), 0.0);
        let land = vec3f(0.006, 0.002, 0.016) + brand(0.5) * 0.05 * (1.0 - mountain) + brand(1.0) * 0.06 * lit * mountain;
        col = land + wire * (line * 2.0 + glow) * (0.75 + e * 0.9 * mountain + uniforms.beat * 0.4 + pulse * 1.5);
        // A glowing haze softens the far land, the lines showing through
        // it to the horizon.
        let fog = smoothstep(60.0, 1200.0, dist) * 0.75;
        col = mix(col, dusk + neon(0.5) * 0.25, fog);
    }
    return finish(col, uv);
}
"#;

/// The fraction of the screen's pixels an effect is drawn at
/// (`render_scale`), stretched over the stage: the soft ones (the aurora's
/// curtains, the tunnel's glow) look the same at half the pixels, a quarter
/// of the GPU's work; the ones drawn with thin lines keep more of them.
/// `nsh.scale` reports the pixels drawn, so lines stay as thin as asked.
pub fn render_scale(effect: Effect) -> f32 {
    match effect {
        Effect::Aurora | Effect::Warp => 0.5,
        Effect::Ribbons | Effect::Horizon => 0.75,
        _ => 1.0,
    }
}

fn source(effect: Effect) -> Option<&'static str> {
    Some(match effect {
        Effect::Aurora => AURORA,
        Effect::Warp => WARP,
        Effect::Ribbons => RIBBONS,
        Effect::Horizon => HORIZON,
        _ => return None,
    })
}

thread_local! {
    static PROGRAMS: RefCell<HashMap<Effect, Option<Shader>>> = RefCell::new(HashMap::new());
}

/// The compiled program of a GPU effect, once; `None` for the canvas's
/// effects and where it does not compile (the stage then draws on the
/// canvas).
pub fn program(effect: Effect) -> Option<Shader> {
    let body = source(effect)?;
    PROGRAMS.with(|p| {
        p.borrow_mut()
            .entry(effect)
            .or_insert_with(|| match Shader::compile(&format!("{PRELUDE}{body}")) {
                Ok(shader) => Some(shader),
                Err(e) => {
                    log::warn!("visualizer {effect:?}: {e}");
                    None
                }
            })
            .clone()
    })
}

/// The 64 bands as `array<vec4f, 16>`.
pub fn levels(levels: &[f32]) -> UniformValue {
    vec4s(levels, 16)
}

/// The waveform, averaged to 128 samples, as `array<vec4f, 32>`.
pub fn wave(wave: &[f32]) -> UniformValue {
    let step = (wave.len() / 128).max(1);
    let samples: Vec<f32> = wave.chunks(step).take(128).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    vec4s(&samples, 32)
}

fn vec4s(values: &[f32], count: usize) -> UniformValue {
    UniformValue::List(
        (0..count)
            .map(|i| UniformValue::List((0..4).map(|j| UniformValue::Number(values.get(i * 4 + j).copied().unwrap_or(0.0))).collect()))
            .collect(),
    )
}

/// The brand gradient as `array<vec4f, 3>`.
pub fn palette() -> UniformValue {
    UniformValue::List(
        [crate::ui::tokens::brand_from(), crate::ui::tokens::brand_via(), crate::ui::tokens::brand_to()]
            .into_iter()
            .map(|c| UniformValue::from(color(c)))
            .collect(),
    )
}

#[cfg(test)]
mod compile {
    use std::sync::Arc;

    use nsh_core::shader::{ShaderLayer, UniformValue};

    use super::*;

    const ALL: [Effect; 4] = [Effect::Aurora, Effect::Warp, Effect::Ribbons, Effect::Horizon];

    /// Every effect compiles, takes the uniforms the stage sets, and reads
    /// no picture.
    #[test]
    fn effects_compile_and_take_the_uniforms() {
        for effect in ALL {
            let body = source(effect).unwrap();
            let shader = match Shader::compile(&format!("{PRELUDE}{body}")) {
                Ok(s) => s,
                Err(e) => panic!("{effect:?} does not compile: {e}"),
            };
            assert!(shader.animated(), "{effect:?} reads nsh.time");
            let n = |v: f32| UniformValue::Number(v);
            let values: Vec<(Arc<str>, UniformValue)> = vec![
                ("levels".into(), vec4s(&[0.5; 64], 16)),
                ("wave".into(), wave(&[0.1; 512])),
                ("palette".into(), UniformValue::List(vec![UniformValue::List(vec![n(1.0), n(0.2), n(0.4), n(1.0)]); 3])),
                ("bass".into(), n(0.3)),
                ("mid".into(), n(0.3)),
                ("high".into(), n(0.3)),
                ("beat".into(), n(1.0)),
                ("travel".into(), n(12.0)),
            ];
            let mut warnings = Vec::new();
            let _ = ShaderLayer::new(shader.clone(), &values, &mut warnings);
            assert!(warnings.is_empty(), "{effect:?}: {warnings:?}");
            assert!(shader.inputs().is_empty(), "{effect:?} reads a picture");
        }
    }
}
