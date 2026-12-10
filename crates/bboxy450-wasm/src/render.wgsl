// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

// Two things get drawn: boxes in the world (lit, fogged, some glowing) and rectangles on the screen.

struct U { vp: mat4x4<f32>, eye: vec4<f32>, fog: vec4<f32>, range: vec4<f32>, screen: vec4<f32> };
@group(0) @binding(0) var<uniform> u: U;

struct BoxIn {
  @location(0) corner: vec3<f32>, @location(1) normal: vec3<f32>,
  @location(2) pos: vec3<f32>, @location(3) size: vec3<f32>, @location(4) color: vec4<f32>, // color.a is glow
};
struct BoxOut { @builtin(position) p: vec4<f32>, @location(0) c: vec3<f32>, @location(1) n: vec3<f32>, @location(2) w: vec3<f32>, @location(3) glow: f32 };

// A box is centred on x and z, with its bottom at y.
@vertex fn vs_box(i: BoxIn) -> BoxOut {
  var o: BoxOut;
  let w = i.pos + vec3(i.corner.x - 0.5, i.corner.y, i.corner.z - 0.5) * i.size;
  o.p = u.vp * vec4(w, 1.0); o.c = i.color.rgb; o.n = i.normal; o.w = w; o.glow = i.color.a;
  return o;
}
@fragment fn fs_box(o: BoxOut) -> @location(0) vec4<f32> {
  let sun = normalize(vec3(0.45, 1.0, 0.3));
  let lit = 0.38 + 0.72 * max(dot(o.n, sun), 0.0) + 0.08 * o.n.z;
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
