// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// Adapted from bboxy450-wasm: https://github.com/bboxy450/bboxy450-wasm/blob/641fdadfc52e69be8355a1bd021d3b2b7d6cba17/src/render.wgsl

// Two things get drawn: boxes in the world (lit, fogged, some glowing) and rectangles on the screen.
// Under a Look (u.fwd.w = 1) boxes are lit as Lanterndelve's gfx.js lit them (three.js r170 Lambert: a
// hemisphere, a sun and point lights, all over pi), get a blocky grain and voxel face shading, write high
// dynamic range colour and their depth (for the tilt-shift) and are finished in post.wgsl.

struct U {
  vp: mat4x4<f32>, eye: vec4<f32>, fog: vec4<f32>, range: vec4<f32>, screen: vec4<f32>,
  fwd: vec4<f32>, sky: vec4<f32>, ground: vec4<f32>, sun: vec4<f32>, sun_dir: vec4<f32>,
  grain: vec4<f32>, // amount, cells per unit, face shading, lights
  lpos: array<vec4<f32>, 16>, // xyz, range
  lcol: array<vec4<f32>, 16>, // colour times power, decay
  light_vp: mat4x4<f32>, // the sun's view, for shadows
  shadow: vec4<f32>, // on, a texel of the shadow map, depth bias, normal offset
};
@group(0) @binding(0) var<uniform> u: U;
@group(1) @binding(0) var shadow_map: texture_depth_2d;
@group(1) @binding(1) var shadow_cmp: sampler_comparison;

struct BoxIn {
  @location(0) corner: vec3<f32>, @location(1) normal: vec3<f32>,
  @location(2) pos: vec3<f32>, @location(3) size: vec3<f32>, @location(4) color: vec4<f32>, // color.a is glow
  @location(5) yaw: f32,
};
struct BoxOut {
  @builtin(position) p: vec4<f32>, @location(0) c: vec3<f32>, @location(1) n: vec3<f32>, @location(2) w: vec3<f32>,
  @location(3) glow: f32, @location(4) local: vec3<f32>, @location(5) face: vec3<f32>,
};

// A box is centred on x and z, with its bottom at y, turned by yaw about y (as three.js turns rotation.y).
@vertex fn vs_box(i: BoxIn) -> BoxOut {
  var o: BoxOut;
  let l = vec3(i.corner.x - 0.5, i.corner.y, i.corner.z - 0.5) * i.size;
  let cs = cos(i.yaw); let sn = sin(i.yaw);
  let w = i.pos + vec3(l.x * cs + l.z * sn, l.y, -l.x * sn + l.z * cs);
  o.p = u.vp * vec4(w, 1.0); o.c = i.color.rgb; o.w = w; o.glow = i.color.a;
  o.n = vec3(i.normal.x * cs + i.normal.z * sn, i.normal.y, -i.normal.x * sn + i.normal.z * cs);
  o.face = i.normal;
  o.local = l + i.size * 7.31;
  return o;
}
// The depth of the world from the sun. Glowing boxes cast no shadow (as three.js's unlit meshes).
@vertex fn vs_shadow(i: BoxIn) -> @builtin(position) vec4<f32> {
  if (i.color.a > 0.0) { return vec4(0.0, 0.0, 2.0, 1.0); }
  let l = vec3(i.corner.x - 0.5, i.corner.y, i.corner.z - 0.5) * i.size;
  let cs = cos(i.yaw); let sn = sin(i.yaw);
  return u.light_vp * vec4(i.pos + vec3(l.x * cs + l.z * sn, l.y, -l.x * sn + l.z * cs), 1.0);
}
// How much of the sun reaches `w` (facing `n`): nine filtered looks around it in the shadow map (PCF).
fn sunlit(w: vec3<f32>, n: vec3<f32>) -> f32 {
  if (u.shadow.x < 0.5) { return 1.0; }
  let p = u.light_vp * vec4(w + n * u.shadow.w, 1.0);
  let uv = vec2(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
  if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0 || p.z > 1.0) { return 1.0; }
  var s = 0.0;
  for (var y = -1; y <= 1; y++) {
    for (var x = -1; x <= 1; x++) { s += textureSampleCompareLevel(shadow_map, shadow_cmp, uv + vec2(f32(x), f32(y)) * u.shadow.y, p.z - u.shadow.z); }
  }
  return s / 9.0;
}
fn hash13(q: vec3<f32>) -> f32 { var p = fract(q * 0.1031); p += dot(p, p.zyx + 31.32); return fract((p.x + p.y) * p.z); }
// Voxel art shading by face: +x, -x, +y, -y, +z, -z.
fn face_shade(n: vec3<f32>) -> f32 {
  if (n.y > 0.5) { return 1.1; } if (n.y < -0.5) { return 0.6; }
  if (n.x > 0.5) { return 0.92; } if (n.x < -0.5) { return 0.86; }
  if (n.z > 0.5) { return 1.0; } return 0.8;
}
@fragment fn fs_box(o: BoxOut) -> @location(0) vec4<f32> {
  if (u.fwd.w > 0.5) {
    let depth = dot(o.w - u.eye.xyz, u.fwd.xyz);
    if (o.glow > 0.0) { return vec4(o.c * o.glow, depth); }
    // glow < 0 is ground: a column of land lit as its top on every side, its grain laid in world space
    let ground = o.glow < 0.0;
    let face = select(o.face, vec3(0.0, 1.0, 0.0), ground);
    var albedo = o.c;
    if (u.grain.z > 0.5) { albedo *= face_shade(face); }
    let gp = select(o.local, o.w, ground) - face * 0.01;
    let g = hash13(floor(gp * u.grain.y)) * 0.65 + hash13(floor(gp * u.grain.y * 0.25) + 7.0) * 0.35;
    albedo *= 1.0 + (g - 0.5) * u.grain.x * 2.0;
    let n = select(normalize(o.n), face, ground);
    var irr = mix(u.ground.rgb, u.sky.rgb, 0.5 * n.y + 0.5) + u.sun.rgb * max(dot(n, u.sun_dir.xyz), 0.0) * sunlit(o.w, n);
    for (var k = 0; k < i32(u.grain.w); k++) {
      let d = u.lpos[k].xyz - o.w; let dist = length(d);
      let cut = clamp(1.0 - pow(dist / u.lpos[k].w, 4.0), 0.0, 1.0);
      let att = cut * cut / max(pow(dist, u.lcol[k].w), 0.01);
      irr += u.lcol[k].rgb * att * max(dot(n, d / max(dist, 1e-4)), 0.0);
    }
    return vec4(albedo * irr * 0.3183099, depth);
  }
  let sun = normalize(vec3(0.45, 1.0, 0.3));
  let n = select(normalize(o.n), vec3(0.0, 1.0, 0.0), o.glow < 0.0);
  let lit = 0.38 + 0.72 * max(dot(n, sun), 0.0) + 0.08 * n.z;
  var c = o.c * lit;
  if (o.glow > 0.0) { c = o.c * (1.0 + o.glow); }
  let f = clamp((distance(o.w, u.eye.xyz) - u.range.x) / max(u.range.y - u.range.x, 0.001), 0.0, 1.0);
  return vec4(mix(c, u.fog.rgb, f * f), 1.0);
}

struct RectIn { @location(0) corner: vec2<f32>, @location(1) rect: vec4<f32>, @location(2) color: vec4<f32> };
struct RectOut { @builtin(position) p: vec4<f32>, @location(0) c: vec4<f32> };

// Rectangles are in screen pixels, from the top left.
@vertex fn vs_rect(i: RectIn) -> RectOut {
  var o: RectOut;
  let px = i.rect.xy + i.corner * i.rect.zw;
  o.p = vec4(px.x / u.screen.x * 2.0 - 1.0, 1.0 - px.y / u.screen.y * 2.0, 0.0, 1.0);
  o.c = i.color;
  return o;
}
@fragment fn fs_rect(o: RectOut) -> @location(0) vec4<f32> { return o.c; }
