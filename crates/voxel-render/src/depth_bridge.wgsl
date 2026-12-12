// depth_bridge.wgsl — Phase 3a: bridge the r32float NDC depth buffer into a
// hardware Depth32Float attachment so downstream passes (wireframe overlay,
// particles, UI) can perform hardware depth testing against ray-marched voxel
// surfaces.
//
// Vertex:   fullscreen triangle (no VBO)
// Fragment: reads per-pixel NDC depth from the ray march storage buffer and
//           writes it to the hardware depth attachment via @builtin(frag_depth).
//           The SvoDepthTexture is then available for downstream depth testing.

struct DepthBridgeUniforms {
    screen_width:  u32,
    screen_height: u32,
    _pad0:         vec2u,
    _pad1:         vec4u,
}

@group(0) @binding(0) var<storage, read> depth_buf:   array<f32>;
@group(0) @binding(1) var<uniform>       db_uniforms: DepthBridgeUniforms;

struct VtxOut {
    @builtin(position) clip: vec4f,
    @location(0)       uv:   vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VtxOut {
    // Fullscreen triangle covering clip space [-1,1]×[-1,1]
    let positions = array<vec2f, 3>(
        vec2f(-1.0, -1.0),
        vec2f( 3.0, -1.0),
        vec2f(-1.0,  3.0),
    );
    let pos = positions[vid];
    let uv = vec2f((pos.x + 1.0) * 0.5, (1.0 - pos.y) * 0.5);
    return VtxOut(vec4f(pos, 0.0, 1.0), uv);
}

@fragment
fn fs_main(in: VtxOut) -> @builtin(frag_depth) f32 {
    let w = max(db_uniforms.screen_width, 1u);
    let h = max(db_uniforms.screen_height, 1u);
    let px = clamp(u32(in.uv.x * f32(w)), 0u, w - 1u);
    let py = clamp(u32(in.uv.y * f32(h)), 0u, h - 1u);
    let idx = py * w + px;
    return depth_buf[idx];
}
