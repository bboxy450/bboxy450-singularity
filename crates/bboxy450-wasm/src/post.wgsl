// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// Copied from https://github.com/bboxy450/bboxy450-wasm/blob/641fdadfc52e69be8355a1bd021d3b2b7d6cba17/src/post.wgsl
// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-wasm — https://github.com/bboxy450/bboxy450-wasm
// License: https://github.com/bboxy450/bboxy450-wasm/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-wasm/blob/main/ATTRIBUTION.md
// Translated from Lanterndelve's gfx.js (https://github.com/bboxy450/lanterndelve), whose look was inspired by
// Cinderwatch by Kevin Ngo (https://github.com/kevintngo/cinderwatch, MIT): tilt-shift, bloom, tone, dither, pixels.

// The finishing passes of a Look, each a full-screen triangle reading the one before.
struct P {
  px: vec2<f32>, dir: vec2<f32>,
  dof: vec4<f32>,  // focus depth, sharp half-band, blur-in band, the widest blur in pixels
  look: vec4<f32>, // exposure, saturation, vignette, levels
  tex: vec2<f32>, out: vec2<f32>,
  misc: vec4<f32>, // seed, film grain, bloom, 1 when the output is sRGB-encoded by the hardware
};
@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var ta: texture_2d<f32>;
@group(0) @binding(2) var tb: texture_2d<f32>;
@group(0) @binding(3) var tc: texture_2d<f32>;
@group(0) @binding(4) var smooth_: sampler;
@group(0) @binding(5) var hard: sampler;

struct V { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
  let x = f32(i == 1u) * 4.0 - 1.0; let y = f32(i == 2u) * 4.0 - 1.0;
  var o: V; o.pos = vec4(x, y, 0.0, 1.0); o.uv = vec2(x * 0.5 + 0.5, 0.5 - y * 0.5); return o;
}
fn bayer2(a: vec2<f32>) -> f32 { let b = floor(a); return fract(b.x / 2.0 + b.y * b.y * 0.75); }
fn bayer4(a: vec2<f32>) -> f32 { return bayer2(0.5 * a) * 0.25 + bayer2(a); }
fn bayer8(a: vec2<f32>) -> f32 { return bayer4(0.5 * a) * 0.25 + bayer2(a); }
fn hash12(q: vec2<f32>) -> f32 { var r = fract(vec3(q.x, q.y, q.x) * 0.1031); r += dot(r, r.yzx + 33.33); return fract((r.x + r.y) * r.z); }
fn coc(d: f32) -> f32 { return clamp((abs(d - p.dof.x) - p.dof.y) / p.dof.z, 0.0, 1.0) * p.dof.w; }

// Tilt-shift: what is far (in depth) from the focus blurs, by a golden-angle disc of 20 taps.
@fragment fn dof(v: V) -> @location(0) vec4<f32> {
  let s0 = textureSampleLevel(ta, hard, v.uv, 0.0);
  let c0 = coc(s0.a);
  var sum = s0.rgb; var tot = 1.0;
  if (c0 > 0.4) {
    var a = bayer4(v.pos.xy) * 6.2831853;
    for (var i = 0; i < 20; i++) {
      a += 2.39996323; let r = sqrt((f32(i) + 0.5) / 20.0) * c0;
      let s = textureSampleLevel(ta, hard, v.uv + vec2(cos(a), sin(a)) * r * p.px, 0.0);
      let w = 0.25 + coc(s.a);
      sum += min(s.rgb, vec3(6.0)) * w; tot += w;
    }
  }
  return vec4(sum / tot, 1.0);
}
@fragment fn bright(v: V) -> @location(0) vec4<f32> {
  let c = (textureSampleLevel(ta, smooth_, v.uv - p.px * 0.5, 0.0).rgb + textureSampleLevel(ta, smooth_, v.uv + p.px * vec2(0.5, -0.5), 0.0).rgb
         + textureSampleLevel(ta, smooth_, v.uv + p.px * vec2(-0.5, 0.5), 0.0).rgb + textureSampleLevel(ta, smooth_, v.uv + p.px * 0.5, 0.0).rgb) * 0.25;
  let l = max(c.r, max(c.g, c.b));
  return vec4(min(c * smoothstep(0.85, 2.2, l), vec3(16.0)), 1.0);
}
@fragment fn blur(v: V) -> @location(0) vec4<f32> {
  var c = textureSampleLevel(ta, smooth_, v.uv, 0.0).rgb * 0.227027;
  c += (textureSampleLevel(ta, smooth_, v.uv + p.dir * 1.3846, 0.0).rgb + textureSampleLevel(ta, smooth_, v.uv - p.dir * 1.3846, 0.0).rgb) * 0.316216;
  c += (textureSampleLevel(ta, smooth_, v.uv + p.dir * 3.2308, 0.0).rgb + textureSampleLevel(ta, smooth_, v.uv - p.dir * 3.2308, 0.0).rgb) * 0.070270;
  return vec4(c, 1.0);
}
fn tone(x0: vec3<f32>) -> vec3<f32> { let x = max(x0, vec3(0.0)); return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(0.0), vec3(1.0)); }
// Grade and quantise: bloom in, exposure, vignette, tone, saturation, a lift in the shadows, gamma, dither.
@fragment fn comp(v: V) -> @location(0) vec4<f32> {
  var c = textureSampleLevel(ta, smooth_, v.uv, 0.0).rgb
    + (textureSampleLevel(tb, smooth_, v.uv, 0.0).rgb * 0.30 + textureSampleLevel(tc, smooth_, v.uv, 0.0).rgb * 0.55) * p.misc.z;
  c *= p.look.x;
  let vig = smoothstep(1.05, 0.25, length((v.uv - 0.5) * vec2(1.15, 1.0)) * 1.3);
  c *= mix(1.0 - p.look.z, 1.0, vig);
  c = tone(c);
  let l = dot(c, vec3(0.2126, 0.7152, 0.0722));
  c = mix(vec3(l), c, p.look.y);
  c += vec3(0.008, 0.012, 0.026) * (1.0 - smoothstep(0.0, 0.25, l));
  c = pow(max(c, vec3(0.0)), vec3(1.0 / 2.2));
  // the original's dither runs on GL's bottom-up rows
  let fc = vec2(v.pos.x, p.tex.y - v.pos.y);
  c = floor(c * p.look.w + bayer8(fc)) / p.look.w;
  return vec4(c, 1.0);
}
// Scale up with crisp pixel edges at any size, plus a little film grain.
@fragment fn up(v: V) -> @location(0) vec4<f32> {
  let px = v.uv * p.tex; let scale = max(p.out / p.tex, vec2(1.0));
  let f = clamp((fract(px) - 0.5) * scale, vec2(-0.5), vec2(0.5)) + 0.5;
  var c = textureSampleLevel(ta, smooth_, (floor(px) + f) / p.tex, 0.0).rgb;
  c += (hash12(v.pos.xy + p.misc.x) - 0.5) * p.misc.y * (1.0 - dot(c, vec3(0.333)) * 0.6);
  c = clamp(c, vec3(0.0), vec3(1.0));
  if (p.misc.w > 0.5) { c = select(pow((c + 0.055) / 1.055, vec3(2.4)), c / 12.92, c <= vec3(0.04045)); }
  return vec4(c, 1.0);
}
