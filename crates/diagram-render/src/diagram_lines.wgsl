// diagram_lines.wgsl — Shared 3D line/arrow/AABB/circle & X-ray gizmo shader.

struct DiagramUniforms {
    view_proj: mat4x4f,
}

@group(0) @binding(0) var<uniform> u: DiagramUniforms;

struct VertexIn {
    @location(0) position: vec3f,
    @location(1) color:    vec4f,
}

struct VertexOut {
    @builtin(position) clip_pos: vec4f,
    @location(0)       color:    vec4f,
}

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = u.view_proj * vec4f(in.position, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4f {
    return in.color;
}
