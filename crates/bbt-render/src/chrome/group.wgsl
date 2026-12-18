// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// Layer pixels are premultiplied sRGB. CSS parameters:saturate runs in sRGB;
// opacity scales the completed layer, including its alpha, exactly once.
@group(0) @binding(0) var layer: texture_2d<f32>;
struct Parameters {
    effects: vec4f,
    line: vec4f,
    alpha: vec4f,
    coverage:vec4f,
    extent:vec4f,
    clip:vec4f,
    radii:vec4f,
}
@group(0) @binding(1) var<uniform> parameters: Parameters;
@group(0) @binding(2) var coverage:texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    let p = array<vec2f, 3>(vec2f(-1,-1), vec2f(3,-1), vec2f(-1,3));
    return vec4f(p[vertex], 0, 1);
}
@fragment fn fs(@builtin(position) position: vec4f) -> @location(0) vec4f {
    if parameters.alpha.z > 0. && rounded_sdf(position.xy, parameters.clip, parameters.radii) > 0. {discard;}
    let c = textureLoad(layer, vec2i(position.xy - parameters.extent.zw), 0);
    let rgb = c.rgb / max(c.a, 0.000001);
    let luma = dot(rgb, vec3f(0.213, 0.715, 0.072));
    let color = clamp(vec3f(luma) + (rgb - vec3f(luma)) * parameters.effects.y, vec3f(0), vec3f(1));
    var alpha = c.a * parameters.effects.x;
    if parameters.effects.z > 0. {
        let delta = parameters.line.zw - parameters.line.xy;
        let t = clamp(dot(position.xy - parameters.line.xy, delta) / dot(delta, delta), 0., 1.);
        alpha *= mix(parameters.alpha.x, parameters.alpha.y, t);
    }
    if parameters.effects.w>0. {
        let q=position.xy-parameters.coverage.xy;
        if any(q<vec2f(0))||any(q>=parameters.extent.xy) {discard;}
        alpha*=textureLoad(coverage,vec2i(floor(q)+parameters.coverage.zw),0).a;
    }
    return vec4f(color * alpha, alpha);
}
