// svo_ray_march.wgsl — Direct SVO Ray March compute shader (Phase 1b – 4b)
//
// Per-pixel (workgroup 8×8) ray marching through the world-space SVO:
//   1. Generate a world-space ray from inv_view_proj
//   2. Transform into normalised [0,1]³ SVO space
//   3. Hierarchically traverse the SVO with a fixed-size explicit stack
//   4. At leaves: evaluate a box SDF for sub-voxel anti-aliasing
//   5. Apply PBR lighting (Phase 3a) with shadow + reflection rays (Phase 2b)
//   6. Write RGBA to color_buffer and world-t to depth_buffer
//
// Phase 4a — Paged SVO:
//   - GPU buffer holds compact-packed pages (only occupied children stored).
//   - page_table[page_id] → physical base offset; 0xFFFFFFFF = not resident.
//   - Address resolution uses popcount-based rank arithmetic (no fixed strides).
//   - StackEntry carries page_base + depth for per-page relative indexing.
//
// Phase 4b — LOD Cutoff:
//   - lod_blend_factor() computes a screen-space size / threshold ratio.
//   - Stochastic per-pixel descent using pcg_hash seeded by frame_index + pixel.
//   - Non-descending nodes render as solid voxels with their propagated color.
//
// Output format: color_buffer stores one vec4f per pixel (RGBA, linear [0,1])
// tightly packed as [pixel_idx * 4 + 0..3] f32 values.

// ---------------------------------------------------------------------------
// Uniforms
// ---------------------------------------------------------------------------

struct RayMarchUniforms {
    inv_view_proj:   mat4x4f,  // 64 bytes
    view_proj:       mat4x4f,  // 64 bytes — Phase 3a: for NDC depth output
    camera_pos:      vec3f,    // 12 bytes
    cot_half_fov:    f32,      //  4 bytes — 1/tan(fov_y/2), for AA footprint and LOD
    resolution:      vec2f,    //  8 bytes
    screen_width:    u32,      //  4 bytes — u32 form of resolution.x for indexing
    frame_index:     u32,      //  4 bytes — Phase 4b: temporal noise seed
    light_dir:       vec3f,    // 12 bytes — normalised world-space light direction
    split_screen_ratio: f32,   //  4 bytes — 0.0 = full debug, >0 = Lit left / Debug right
    light_color:     vec3f,    // 12 bytes
    max_bounces:     u32,      //  4 bytes — max secondary ray bounces (0 = primary only)
    max_shadow_dist: f32,      //  4 bytes — world-space max shadow ray distance
    feature_flags:   u32,      //  4 bytes — bit1=shadow bit2=reflect bit3=lod bit4=compact_svo bit5=ortho
    lod_threshold:   f32,      //  4 bytes — Phase 4b: pixel screen-size threshold for LOD stop
    lod_softness:    f32,      //  4 bytes — Phase 4b: soft-band half-width around threshold
    debug_view_mode:    u32,      //  4 bytes — 0=Lit, 1=Normals, 2=Depth, 3=Steps, 4=LOD
    instance_count:     u32,      //  4 bytes — active dynamic VoxelVolumeInstance count
    secondary_lod_bias: f32,      //  4 bytes — cone-widening multiplier for secondary rays
    _pad3c:             u32,      //  4 bytes (explicit alignment to 16-byte boundary)
    env_wind_time:      vec4f,    // 16 bytes — [wind_x, wind_z, time_secs, fog_density]
    env_weather:        vec4f,    // 16 bytes — [rain_intensity, water_caustics_strength, pad0, pad1]
}                              // Total: 256 bytes

// SVO coordinate transform (matches Rust `SvoTransformData`, Phase 4a: page_depth added)
struct SvoTransform {
    origin:         vec3f,
    world_size:     f32,
    inv_world_size: f32,
    max_depth:      u32,
    page_depth:     u32,  // Phase 4a: depth at which the tree splits into paged subtrees
    _pad:           u32,
}

// Per-instance dynamic VoxelVolumeInstance descriptor (matches Rust `GpuVoxelInstance`, 160 B)
struct GpuVoxelInstance {
    world_to_local_svo: mat4x4f,
    nrm_col0:           vec4f,
    nrm_col1:           vec4f,
    nrm_col2:           vec4f,
    tint:               vec4f,
    bend_params:        vec4f,
    node_base:          u32,
    max_depth:          u32,
    flags:              u32,
    voxel_world_size:   f32,
}

// Flat binary BVH TLAS node (matches Rust `TlasNode`, 32 B)
struct TlasNode {
    aabb_min:      vec3f,
    left_or_first: u32,
    aabb_max:      vec3f,
    count:         u32,
}

// ---------------------------------------------------------------------------
// Bindings (group 0) — 6 storage buffers (<= 8 WebGPU guaranteed minimum)
//
// | Binding | Type                    | Content                               |
// |---------|-------------------------|---------------------------------------|
// |    0    | storage<read>           | octree array<vec2u> (packed pages)    |
// |    1    | uniform                 | RayMarchUniforms                      |
// |    2    | uniform                 | SvoTransform                          |
// |    3    | storage<read_write>     | depth_buffer array<f32>               |
// |    4    | texture_storage_2d      | color_texture rgba16float             |
// |    5    | storage<read>           | page_table array<u32> (Phase 4a)      |
// |    6    | storage<read>           | instance_nodes array<vec2u> (2.7b.2)  |
// |    7    | storage<read>           | instances array<GpuVoxelInstance>     |
// |    8    | storage<read>           | tlas_nodes array<TlasNode>            |
// ---------------------------------------------------------------------------

@group(0) @binding(0) var<storage, read>       octree:         array<vec2u>;
@group(0) @binding(1) var<uniform>             uniforms:       RayMarchUniforms;
@group(0) @binding(2) var<uniform>             svo_tf:         SvoTransform;
// depth_buffer: one f32 per pixel — NDC depth at first hit
@group(0) @binding(3) var<storage, read_write> depth_buffer:   array<f32>;
// color_texture: rgba16float 2D storage texture written directly by compute
@group(0) @binding(4) var                      color_texture:  texture_storage_2d<rgba16float, write>;
// page_table: virtual page_id → physical base node index; 0xFFFFFFFF = not resident
@group(0) @binding(5) var<storage, read>       page_table:     array<u32>;
// Dynamic VoxelVolumeInstance node slab pool, instance descriptors, and flat BVH TLAS
@group(0) @binding(6) var<storage, read>       instance_nodes: array<vec2u>;
@group(0) @binding(7) var<storage, read>       instances:      array<GpuVoxelInstance>;
@group(0) @binding(8) var<storage, read>       tlas_nodes:     array<TlasNode>;

// ---------------------------------------------------------------------------
// Blit bindings (group 1, separate pipeline — compiled from same file)
//
// The blit render pass reads from the compute shader's color_texture via
// textureLoad and writes each pixel to the MSAA ViewTarget.
// ---------------------------------------------------------------------------

@group(1) @binding(0) var blit_color_tex: texture_2d<f32>;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

const MAX_STACK_DEPTH: u32  = 16u;
const INTERIOR_FLAG:   u32  = 0x80000000u;
const OPAQUE_THRESHOLD: f32 = 0.99;
const BACKGROUND_R: f32 = 0.12;
const BACKGROUND_G: f32 = 0.14;
const BACKGROUND_B: f32 = 0.18;

fn eval_sky_color(rd_world: vec3f) -> vec3f {
    if uniforms.env_weather.y <= 0.01 {
        return vec3f(BACKGROUND_R, BACKGROUND_G, BACKGROUND_B);
    }
    let up_t = clamp(rd_world.y * 0.85 + 0.15, 0.0, 1.0);
    let sun_scale = clamp(uniforms.light_color / 2.4, vec3f(0.15), vec3f(1.15));
    let horizon = vec3f(0.58, 0.75, 0.92) * sun_scale;
    let zenith  = vec3f(0.20, 0.46, 0.84) * sun_scale;
    var sky = mix(horizon, zenith, pow(up_t, 0.7));
    let sun_dot = max(dot(normalize(rd_world), normalize(uniforms.light_dir)), 0.0);
    sky += vec3f(1.0, 0.92, 0.76) * pow(sun_dot, 32.0) * 0.35 * sun_scale;
    return sky;
}

// Phase 2b/4 feature flag bit positions (must match `VoxelRenderSettings::feature_flags()`).
const FEAT_SHADOW_RAYS:    u32 = 2u;   // Phase 2b: shadow ray per primary hit
const FEAT_REFLECTION:     u32 = 4u;   // Phase 2b: reflection for metallic surfaces
const FEAT_LOD:            u32 = 8u;   // Phase 4b: hierarchical LOD cutoff
const FEAT_COMPACT_SVO:    u32 = 16u;  // Phase 4.3b: popcount-packed Block-DAG indexing
const FEAT_ORTHO:          u32 = 32u;  // Phase 1A.2: parallel orthographic camera rays

// ---------------------------------------------------------------------------
// PBR material helpers (Phase 3a — Cook-Torrance/GGX)
// ---------------------------------------------------------------------------

const PI: f32 = 3.14159265359;

struct Material {
    base_color: vec3f,
    roughness:  f32,
    metallic:   f32,
}

fn ggx_distribution(n_dot_h: f32, alpha2: f32) -> f32 {
    let denom = n_dot_h * n_dot_h * (alpha2 - 1.0) + 1.0;
    return alpha2 / (PI * denom * denom);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3f) -> vec3f {
    return f0 + (vec3f(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn geometry_schlick_ggx(n_dot: f32, k: f32) -> f32 {
    return n_dot / (n_dot * (1.0 - k) + k);
}

fn geometry_smith(n_dot_v: f32, n_dot_l: f32, alpha: f32) -> f32 {
    let k = (alpha + 1.0) * (alpha + 1.0) / 8.0;
    return geometry_schlick_ggx(n_dot_v, k) * geometry_schlick_ggx(n_dot_l, k);
}

fn evaluate_pbr(
    mat:         Material,
    normal:      vec3f,
    view_dir:    vec3f,
    light_dir:   vec3f,
    light_color: vec3f,
) -> vec3f {
    let h       = normalize(view_dir + light_dir);
    let n_dot_l = max(dot(normal, light_dir), 0.0);
    let n_dot_v = max(dot(normal, view_dir), 0.001);
    let n_dot_h = max(dot(normal, h), 0.0);
    let v_dot_h = max(dot(view_dir, h), 0.0);

    let f0     = mix(vec3f(0.04), mat.base_color, mat.metallic);
    let alpha  = mat.roughness * mat.roughness;
    let alpha2 = alpha * alpha;
    let d      = ggx_distribution(n_dot_h, alpha2);
    let f      = fresnel_schlick(v_dot_h, f0);
    let g      = geometry_smith(n_dot_v, n_dot_l, alpha);

    let specular = (d * f * g) / max(4.0 * n_dot_v * n_dot_l, 0.001);
    let k_s      = f;
    let k_d      = (vec3f(1.0) - k_s) * (1.0 - mat.metallic);
    let diffuse  = k_d * mat.base_color / PI;

    return (diffuse + specular) * light_color * n_dot_l;
}

// ---------------------------------------------------------------------------
// OctreeNode bit-decode helpers (inlined from svo_common.wgsl)
// ---------------------------------------------------------------------------

fn svo_child_mask(cp: u32) -> u32 {
    return cp & 0xFFu;
}

fn svo_first_child(cp: u32) -> u32 {
    // Mask bit 31 (INTERIOR_FLAG) before extracting the 23-bit child index.
    return (cp >> 8u) & 0x7FFFFFu;
}

fn svo_is_interior(cp: u32) -> bool {
    return (cp & INTERIOR_FLAG) != 0u;
}

fn unpack_base_color(cd: u32) -> vec3f {
    let r = f32(cd        & 0xFFu) / 255.0;
    let g = f32((cd >> 8u) & 0xFFu) / 255.0;
    let b = f32((cd >> 16u) & 0xFFu) / 255.0;
    return vec3f(r, g, b);
}

// ---------------------------------------------------------------------------
// Material bit-field unpacking (bits 24-31 of color_data)
// ---------------------------------------------------------------------------

fn unpack_roughness(cd: u32) -> f32 {
    return f32((cd >> 24u) & 0x1Fu) / 31.0;
}

fn unpack_metallic(cd: u32) -> f32 {
    return f32((cd >> 29u) & 1u);
}

fn unpack_sdf_type(cd: u32) -> u32 {
    return (cd >> 30u) & 3u;
}

// ---------------------------------------------------------------------------
// Extended SDF library (Phase 2a)
// ---------------------------------------------------------------------------

// Sphere SDF: signed distance from p to a sphere centred at origin with radius r.
fn sd_sphere(p: vec3f, r: f32) -> f32 {
    return length(p) - r;
}

// Torus SDF: torus in the xy-plane (vertical ring / wheel orientation),
// major radius R (ring centre radius), minor radius r (tube radius).
// Rotating from xz to xy makes it visible as a ring from the default
// forward-facing camera angle.
fn sd_torus(p: vec3f, major_r: f32, minor_r: f32) -> f32 {
    let q = vec2f(length(p.xy) - major_r, p.z);
    return length(q) - minor_r;
}

// Rounded-box SDF meshlet (bevelled cube with corner radius r).
fn sd_round_box(p: vec3f, b: vec3f, r: f32) -> f32 {
    let q = abs(p) - b + vec3f(r);
    return length(max(q, vec3f(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0) - r;
}

// Dispatch SDF evaluation by sdf_type embedded in color_data.
// sdf_type: 0=box, 1=sphere, 2=rounded-box meshlet, 3=torus
fn eval_voxel_sdf(p_local: vec3f, half: f32, sdf_type: u32) -> f32 {
    switch sdf_type {
        case 1u: { return sd_sphere(p_local, half); }
        case 2u: { return sd_round_box(p_local, vec3f(half), half * 0.25); }
        case 3u: { return sd_torus(p_local, half * 0.7, half * 0.3); }
        default: { return sd_box(p_local, vec3f(half)); }
    }
}

// Analytical surface normal for the chosen SDF type.
fn eval_voxel_normal(p_local: vec3f, half: f32, sdf_type: u32) -> vec3f {
    if sdf_type == 1u {
        // Sphere: gradient = p / |p|.  Guard against the exact-centre degenerate
        // case (length ≈ 0) where normalize() would produce NaN/zero.
        let len = length(p_local);
        if len < 1e-6 { return vec3f(0.0, 1.0, 0.0); }
        return p_local / len;
    }
    if sdf_type == 2u {
        // Rounded-box analytical gradient via central difference on smooth bevel.
        let r = half * 0.25;
        let q = abs(p_local) - vec3f(half - r);
        let outside = max(q, vec3f(0.0));
        if dot(outside, outside) > 1e-10 {
            return normalize(outside * sign(p_local));
        }
    }
    if sdf_type == 3u {
        // Torus in xy plane: analytical gradient (matches sd_torus above).
        let len_xy = max(length(p_local.xy), 1e-6);
        let q      = vec2f(len_xy - half * 0.7, p_local.z);
        let d      = max(length(q), 1e-6);
        let nxy    = (p_local.xy / len_xy) * (q.x / d);
        return normalize(vec3f(nxy.x, nxy.y, q.y / d));
    }
    // Default analytical box normal: largest abs component direction.
    let abs_p = abs(p_local) / half;
    if abs_p.x >= abs_p.y && abs_p.x >= abs_p.z {
        return vec3f(sign(p_local.x), 0.0, 0.0);
    } else if abs_p.y >= abs_p.z {
        return vec3f(0.0, sign(p_local.y), 0.0);
    }
    return vec3f(0.0, 0.0, sign(p_local.z));
}

// Returns the outward face normal for the AABB face that `ro + rd * t` entered.
//
// Computed from per-axis slab entry t-values so it is unambiguous even when
// the ray enters exactly at an edge or corner (two or three axis t-values are
// equal).  That case causes the position-based `eval_voxel_normal` to pick an
// arbitrary face, which is the root cause of visible grey gridlines between
// adjacent box voxels — the "winning" face is always the first branch (X),
// even when the ray is entering through the top (Y) face.
//
// `inv_rd` must be precomputed `1 / rd`.  `box_min / box_max` are the leaf
// AABB corners in the same space as `ro`.
fn box_entry_normal(ro: vec3f, inv_rd: vec3f, box_min: vec3f, box_max: vec3f) -> vec3f {
    // Per-axis slab entry t: how far along the ray until the ray is inside
    // each axis slab.  The LAST axis to be entered determines the face.
    let t1 = (box_min - ro) * inv_rd;
    let t2 = (box_max - ro) * inv_rd;
    let t_enter = min(t1, t2);   // entry t per axis
    // Outward normal on the entering face = -sign(rd) on that axis.
    // WGSL select(false_val, true_val, cond):
    //   inv_rd.x > 0 → rd.x > 0 → ray entered through min-X face → normal = -X
    if t_enter.x >= t_enter.y && t_enter.x >= t_enter.z {
        return vec3f(select(1.0, -1.0, inv_rd.x > 0.0), 0.0, 0.0);
    } else if t_enter.y >= t_enter.z {
        return vec3f(0.0, select(1.0, -1.0, inv_rd.y > 0.0), 0.0);
    }
    return vec3f(0.0, 0.0, select(1.0, -1.0, inv_rd.z > 0.0));
}

// Resolve child index for either 8-slot mutable SVO or popcount-packed Block-DAG.
fn svo_child_index(fc: u32, cmask: u32, real_ci: u32) -> u32 {
    if (uniforms.feature_flags & FEAT_COMPACT_SVO) != 0u {
        let rank = countOneBits(cmask & ((1u << real_ci) - 1u));
        return fc + rank;
    }
    return fc + real_ci;
}

// ---------------------------------------------------------------------------
// World ↔ SVO coordinate transforms
// ---------------------------------------------------------------------------

fn world_to_svo(p: vec3f) -> vec3f {
    return (p - svo_tf.origin) * svo_tf.inv_world_size;
}

// ---------------------------------------------------------------------------
// Ray–AABB slab intersection
//
// Returns vec2f(t_enter, t_exit).  A hit occurs when t_enter < t_exit AND
// t_exit > 0.  We use the safe version that handles infinite ray_inv_d.
// ---------------------------------------------------------------------------

fn ray_aabb_slab(ro: vec3f, inv_d: vec3f, box_min: vec3f, box_max: vec3f) -> vec2f {
    let t1 = (box_min - ro) * inv_d;
    let t2 = (box_max - ro) * inv_d;
    let t_min = max(max(min(t1.x, t2.x), min(t1.y, t2.y)), min(t1.z, t2.z));
    let t_max = min(min(max(t1.x, t2.x), max(t1.y, t2.y)), max(t1.z, t2.z));
    return vec2f(t_min, t_max);
}

// ---------------------------------------------------------------------------
// Box SDF: signed distance from p to an axis-aligned box centred at origin
// with half-extents `half`.  Negative inside, zero at surface, positive outside.
// ---------------------------------------------------------------------------

fn sd_box(p: vec3f, half: vec3f) -> f32 {
    let q = abs(p) - half;
    return length(max(q, vec3f(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0);
}

// ---------------------------------------------------------------------------
// Stack entry & helpers for parametric 3D octree DDA traversal
// ---------------------------------------------------------------------------

struct StackEntry {
    node_idx:  u32,
    depth:     u32,    // current octree depth (0 = root)
    aabb_min:  vec3f,
    aabb_size: f32,
    t0:        vec3f,  // mirrored-space entry planes for this node
    t1:        vec3f,  // mirrored-space exit planes for this node
    next_oct:  u32,    // next mirrored child octant (0..7, or 8 = done)
}

struct DdaRoot {
    mirror_mask: u32,
    t0:          vec3f,
    t1:          vec3f,
}

fn dda_setup_mirrored(ro_svo: vec3f, rd_svo: vec3f) -> DdaRoot {
    var mirror_mask = 0u;
    var ro_m = ro_svo;
    var rd_m = rd_svo;
    if rd_m.x < 0.0 {
        mirror_mask |= 1u;
        ro_m.x = 1.0 - ro_m.x;
        rd_m.x = -rd_m.x;
    }
    if rd_m.y < 0.0 {
        mirror_mask |= 2u;
        ro_m.y = 1.0 - ro_m.y;
        rd_m.y = -rd_m.y;
    }
    if rd_m.z < 0.0 {
        mirror_mask |= 4u;
        ro_m.z = 1.0 - ro_m.z;
        rd_m.z = -rd_m.z;
    }
    let inv_d = vec3f(
        1.0 / max(rd_m.x, 1e-12),
        1.0 / max(rd_m.y, 1e-12),
        1.0 / max(rd_m.z, 1e-12),
    );
    return DdaRoot(mirror_mask, -ro_m * inv_d, (vec3f(1.0) - ro_m) * inv_d);
}

fn dda_first_octant(t0: vec3f, tm: vec3f) -> u32 {
    let t_enter = max(max(max(t0.x, t0.y), t0.z), 0.0);
    var oct = 0u;
    if t_enter >= tm.x { oct |= 1u; }
    if t_enter >= tm.y { oct |= 2u; }
    if t_enter >= tm.z { oct |= 4u; }
    return oct;
}

fn dda_advance_octant(oct: u32, tm: vec3f, t1: vec3f) -> u32 {
    let cx = select(tm.x, t1.x, (oct & 1u) != 0u);
    let cy = select(tm.y, t1.y, (oct & 2u) != 0u);
    let cz = select(tm.z, t1.z, (oct & 4u) != 0u);
    if cx <= cy && cx <= cz {
        return select(oct | 1u, 8u, (oct & 1u) != 0u);
    } else if cy <= cz {
        return select(oct | 2u, 8u, (oct & 2u) != 0u);
    }
    return select(oct | 4u, 8u, (oct & 4u) != 0u);
}

// ---------------------------------------------------------------------------
// Phase 4b — static screen-space LOD cutoff helpers
// ---------------------------------------------------------------------------

/// Static screen-space Interleaved Gradient Noise (IGN) in [0, 1).
///
/// Deterministic per `(pixel_xy, node_depth)` with no per-frame jitter so
/// soft LOD transition bands stay completely stable when the camera is still
/// while producing a clean high-frequency gradient across pixels.
fn static_lod_dither(pixel_xy: vec2u, node_depth: u32) -> f32 {
    let ign = fract(52.9829189 * fract(dot(vec2f(pixel_xy), vec2f(0.06711056, 0.00583715))));
    return fract(ign + f32(node_depth) * 0.61803399);
}

/// LOD stop probability in [0, 1]: 0.0 = always descend, 1.0 = always stop
/// (render the node as a solid leaf using its propagated colour).
///
/// Handles both perspective (`fw = fw_coeff * t_world`) and orthographic
/// (`fw = fw_coeff`, constant world-units-per-pixel independent of ray distance).
fn lod_blend_factor(
    node_size_world: f32,
    t_world:         f32,
    fw_coeff:        f32,
    threshold:       f32,
    softness:        f32,
) -> f32 {
    let is_ortho = (uniforms.feature_flags & FEAT_ORTHO) != 0u;
    let fw       = select(fw_coeff * max(t_world, 1e-4), fw_coeff, is_ortho);
    let pixels   = node_size_world / max(fw, 1e-6);
    if softness <= 1e-4 {
        return select(0.0, 1.0, pixels < threshold);
    }
    let lo = max(threshold - softness, 0.0);
    let hi = max(threshold + softness, lo + 1e-4);
    return 1.0 - smoothstep(lo, hi, pixels);
}

// ---------------------------------------------------------------------------
// SVO traversal
//
// Returns (hit, base_color, alpha, t_world, world_normal).
// t_world is the world-space ray parameter at the first opaque hit.
// ---------------------------------------------------------------------------

struct TraversalResult {
    hit:           bool,
    color:         vec3f,
    alpha:         f32,
    t_hit:         f32,
    normal:        vec3f,
    roughness:     f32,   // perceptual roughness [0,1]
    metallic:      f32,   // metallic flag [0,1] from bit 29
    transparent:   bool,  // Phase 2b: refraction flag (always false until atom system adds transparent materials)
    ior:           f32,   // index of refraction (e.g. 1.5 for glass; unused when !transparent)
    steps:         u32,   // DDA traversal iterations executed
    hit_depth:     u32,   // octree depth where the primary hit terminated
    hit_max_depth: u32,   // max_depth of the hit volume (world SVO or TLAS instance)
}

fn heatmap_color(t_raw: f32) -> vec3f {
    let t = clamp(t_raw, 0.0, 1.0);
    if t < 0.5 {
        return mix(vec3f(0.05, 0.35, 0.9), vec3f(0.15, 0.9, 0.35), t * 2.0);
    }
    return mix(vec3f(0.95, 0.85, 0.15), vec3f(0.95, 0.15, 0.1), (t - 0.5) * 2.0);
}

struct SdfHit {
    hit:     bool,
    t_entry: f32,
}

// Exact sub-voxel SDF intersection shared by primary, reflection, and shadow
// rays so spheres, rounded boxes, and toruses render and cast shadows using
// their true geometry rather than their bounding boxes.
fn intersect_sdf_leaf(
    ro_svo:   vec3f,
    rd_svo:   vec3f,
    t_enter:  f32,
    t_exit:   f32,
    center:   vec3f,
    half:     f32,
    sdf_type: u32,
) -> SdfHit {
    if sdf_type == 1u {
        // Shift ray origin to the voxel AABB entry so |oc| <= sqrt(3) * half.
        // Without this shift, distant ray origins (e.g. orthographic near=-1000
        // where |ro - center| >> half) suffer catastrophic f32 cancellation in
        // b*b - c because b^2 dwarfs half^2 by ~1e6.
        let rd_len  = length(rd_svo);
        let rd_u    = rd_svo / rd_len;
        let p_enter = ro_svo + rd_svo * t_enter;
        let oc      = p_enter - center;
        let b       = dot(oc, rd_u);
        let perp    = oc - rd_u * b;
        let disc    = half * half - dot(perp, perp);
        if disc >= 0.0 {
            let sqrt_d  = sqrt(disc);
            let dt_near = (-b - sqrt_d) / rd_len;
            let dt_far  = (-b + sqrt_d) / rd_len;
            let t_near  = t_enter + dt_near;
            if dt_far > 0.0 && t_near < t_exit {
                return SdfHit(true, t_enter + max(dt_near, 0.0));
            }
        }
        return SdfHit(false, t_exit);
    }

    // Sphere-trace rounded boxes and toruses within [t_enter, t_exit].
    // 32 steps ensures grazing/tangent rays on toruses converge cleanly
    // without dropping out at sharp viewing angles.
    let rd_inv_len = 1.0 / length(rd_svo);
    let hit_eps    = half * 1e-3;
    var t_st       = t_enter;
    for (var _i = 0; _i < 32; _i++) {
        let p_st = ro_svo + rd_svo * t_st;
        let d_st = eval_voxel_sdf(p_st - center, half, sdf_type);
        if d_st <= hit_eps {
            return SdfHit(true, t_st);
        }
        t_st += d_st * rd_inv_len;
        if t_st > t_exit {
            break;
        }
    }
    return SdfHit(false, t_exit);
}

fn traverse_svo(
    ro_svo:     vec3f,  // ray origin in normalised [0,1]³ SVO space
    rd_svo:     vec3f,  // ray direction in SVO space (NOT renormalised — keeps scale)
    inv_rd:     vec3f,  // element-wise 1 / rd_svo
    t_scale:    f32,    // svo_t * t_scale = world-space t
    fw_coeff:   f32,    // pixel footprint coefficient: fw = fw_coeff * t_world
    pixel_xy:   vec2u,  // Phase 4b: pixel coordinates for LOD noise seed
) -> TraversalResult {
    // Parametric mirrored-space DDA setup for root AABB [0,1]³.
    let root       = dda_setup_mirrored(ro_svo, rd_svo);
    let root_enter = max(max(root.t0.x, root.t0.y), root.t0.z);
    let root_exit  = min(min(root.t1.x, root.t1.y), root.t1.z);
    if root_enter >= root_exit || root_exit <= 0.0 {
        return TraversalResult(false, vec3f(0.0), 0.0, 1e30, vec3f(0.0, 1.0, 0.0), 1.0, 0.0, false, 1.0, 0u, 0u, 1u);
    }

    // 1 stack slot per octree level (depth 0..15) — never overflows.
    var stack: array<StackEntry, 16>;
    let root_tm = (root.t0 + root.t1) * 0.5;
    stack[0] = StackEntry(
        0u,
        0u,
        vec3f(0.0),
        1.0,
        root.t0,
        root.t1,
        dda_first_octant(root.t0, root_tm),
    );
    var sp: u32 = 1u;

    var accum_color = vec3f(0.0);
    var accum_alpha = 0.0;
    var best_t         = 1e30;
    var best_normal    = vec3f(0.0, 1.0, 0.0);
    var best_roughness = 1.0;
    var best_metallic  = 0.0;
    var steps: u32     = 0u;
    var hit_depth: u32 = 0u;

    let lod_en         = (uniforms.feature_flags & FEAT_LOD) != 0u;
    let mirror_mask    = root.mirror_mask;

    while sp > 0u && accum_alpha < OPAQUE_THRESHOLD {
        steps += 1u;
        let top        = sp - 1u;
        let entry      = stack[top];
        let node_idx   = entry.node_idx;
        let node_depth = entry.depth;
        let n_min      = entry.aabb_min;
        let n_size     = entry.aabb_size;
        let n_max      = n_min + vec3f(n_size);
        let t0         = entry.t0;
        let t1         = entry.t1;
        let t_enter    = max(max(max(t0.x, t0.y), t0.z), 0.0);
        let t_exit     = min(min(t1.x, t1.y), t1.z);

        // Prune: already have a closer opaque hit
        if t_enter >= best_t / t_scale {
            sp -= 1u;
            continue;
        }

        let node    = octree[node_idx];
        let cp      = node.x;
        let cd      = node.y;
        let cmask   = svo_child_mask(cp);
        let is_leaf = cmask == 0u;

        if is_leaf {
            sp -= 1u;
            if cd == 0u || svo_is_interior(cp) {
                continue;
            }

            let sdf_type = unpack_sdf_type(cd);
            let half     = n_size * 0.5;
            let center   = n_min + vec3f(half);

            var t_entry  = t_enter;
            var normal   = vec3f(0.0, 1.0, 0.0);
            var leaf_hit = false;

            if sdf_type == 0u {
                // Plain box voxel fills its entire AABB [n_min, n_max].
                // Parametric DDA already proved an exact ray-AABB intersection,
                // so return an opaque hit without seam-fading against adjacent
                // voxels or the grey background.
                leaf_hit = true;
                normal   = box_entry_normal(ro_svo, inv_rd, n_min, n_max);
            } else {
                let sdf_res = intersect_sdf_leaf(
                    ro_svo, rd_svo, t_enter, t_exit, center, half, sdf_type
                );
                if sdf_res.hit {
                    t_entry  = sdf_res.t_entry;
                    leaf_hit = true;
                    let p_hit = ro_svo + rd_svo * t_entry;
                    normal = eval_voxel_normal(p_hit - center, half, sdf_type);
                }
            }

            if leaf_hit {
                let t_world      = t_entry * t_scale;
                let contribution = 1.0 - accum_alpha;
                accum_color     += unpack_base_color(cd) * contribution;
                accum_alpha      = 1.0;

                if t_world < best_t {
                    best_t         = t_world;
                    best_normal    = normal;
                    best_roughness = unpack_roughness(cd);
                    best_metallic  = unpack_metallic(cd);
                    hit_depth      = node_depth;
                }
            }
            continue;
        }

        // Phase 4b: static IGN LOD cutoff (only check once on first visit to internal node).
        // `t_enter` is already in world-space units because `rd_svo = rd_world * inv_world_size`.
        let tm = (t0 + t1) * 0.5;
        if lod_en && cd != 0u && !svo_is_interior(cp) && entry.next_oct == dda_first_octant(t0, tm) {
            let size_world = n_size * svo_tf.world_size;
            let blend      = lod_blend_factor(
                size_world, t_enter, fw_coeff, uniforms.lod_threshold, uniforms.lod_softness
            );
            if blend > 0.0 && (blend >= 1.0 || static_lod_dither(pixel_xy, node_depth) < blend) {
                sp -= 1u;
                let t_svo_norm   = t_enter * t_scale;
                let contribution = 1.0 * (1.0 - accum_alpha);
                accum_color += unpack_base_color(cd) * contribution;
                accum_alpha += contribution;
                if t_svo_norm < best_t {
                    best_t         = t_svo_norm;
                    best_normal    = box_entry_normal(ro_svo, inv_rd, n_min, n_max);
                    best_roughness = unpack_roughness(cd);
                    best_metallic  = unpack_metallic(cd);
                    hit_depth      = node_depth;
                }
                continue;
            }
        }

        // Advance front-to-back through occupied children using parametric DDA.
        let child_size = n_size * 0.5;
        let fc         = svo_first_child(cp);
        var oct        = entry.next_oct;
        var descended  = false;

        while oct < 8u {
            let next    = dda_advance_octant(oct, tm, t1);
            let real_ci = oct ^ mirror_mask;
            if (cmask & (1u << real_ci)) != 0u {
                let ct0 = vec3f(
                    select(t0.x, tm.x, (oct & 1u) != 0u),
                    select(t0.y, tm.y, (oct & 2u) != 0u),
                    select(t0.z, tm.z, (oct & 4u) != 0u),
                );
                let ct1 = vec3f(
                    select(tm.x, t1.x, (oct & 1u) != 0u),
                    select(tm.y, t1.y, (oct & 2u) != 0u),
                    select(tm.z, t1.z, (oct & 4u) != 0u),
                );
                let c_enter = max(max(ct0.x, ct0.y), ct0.z);
                let c_exit  = min(min(ct1.x, ct1.y), ct1.z);
                if c_enter < c_exit && c_exit > 0.0 && max(c_enter, 0.0) < best_t / t_scale {
                    stack[top].next_oct = next;
                    if sp < MAX_STACK_DEPTH {
                        let ox    = f32(real_ci & 1u);
                        let oy    = f32((real_ci >> 1u) & 1u);
                        let oz    = f32((real_ci >> 2u) & 1u);
                        let c_min = n_min + vec3f(ox, oy, oz) * child_size;
                        let ctm   = (ct0 + ct1) * 0.5;
                        stack[sp] = StackEntry(
                            svo_child_index(fc, cmask, real_ci),
                            node_depth + 1u,
                            c_min,
                            child_size,
                            ct0,
                            ct1,
                            dda_first_octant(ct0, ctm),
                        );
                        sp += 1u;
                    }
                    descended = true;
                    break;
                }
            }
            oct = next;
        }

        if !descended {
            sp -= 1u;
        }
    }

    if accum_alpha < 0.001 {
        return TraversalResult(false, vec3f(0.0), 0.0, 1e30, vec3f(0.0, 1.0, 0.0), 1.0, 0.0, false, 1.0, steps, 0u, max(svo_tf.max_depth, 1u));
    }
    return TraversalResult(true, accum_color, accum_alpha, best_t, best_normal, best_roughness, best_metallic, false, 1.0, steps, hit_depth, max(svo_tf.max_depth, 1u));
}

// ---------------------------------------------------------------------------
// Shadow occlusion traversal (Phase 2b — parametric 3D octree DDA)
//
// Simplified SVO traversal — only detects the first occupied leaf hit.
// No SDF evaluation, no alpha compositing.  Returns true if any leaf blocks
// the ray before max_t_raw (SVO-space ray parameter == world-space distance).
// ---------------------------------------------------------------------------

fn svo_trace_occlusion(
    ro_svo:    vec3f,  // ray origin in SVO space
    rd_svo:    vec3f,  // ray direction in SVO space
    inv_rd:    vec3f,  // unused by parametric DDA (kept for signature stability)
    max_t_raw: f32,    // max SVO-space t to search (= world-space distance for this parameterisation)
) -> bool {
    let _unused_inv = inv_rd;
    let root       = dda_setup_mirrored(ro_svo, rd_svo);
    let root_enter = max(max(root.t0.x, root.t0.y), root.t0.z);
    let root_exit  = min(min(root.t1.x, root.t1.y), root.t1.z);
    if root_enter >= root_exit || root_exit <= 0.0 || root_enter > max_t_raw {
        return false;
    }

    let shadow_lod_en = (uniforms.feature_flags & FEAT_LOD) != 0u;
    var stack: array<StackEntry, 16>;
    let root_tm = (root.t0 + root.t1) * 0.5;
    stack[0] = StackEntry(
        0u,
        0u,
        vec3f(0.0),
        1.0,
        root.t0,
        root.t1,
        dda_first_octant(root.t0, root_tm),
    );
    var sp: u32 = 1u;
    let mirror_mask = root.mirror_mask;

    while sp > 0u {
        let top   = sp - 1u;
        let entry = stack[top];
        let t0    = entry.t0;
        let t1    = entry.t1;
        let t_enter = max(max(max(t0.x, t0.y), t0.z), 0.0);
        if t_enter > max_t_raw {
            sp -= 1u;
            continue;
        }

        let node  = octree[entry.node_idx];
        let cp    = node.x;
        let cd    = node.y;
        let cmask = svo_child_mask(cp);

        if cmask == 0u {
            sp -= 1u;
            if cd != 0u && !svo_is_interior(cp) {
                let sdf_type = unpack_sdf_type(cd);
                if sdf_type == 0u {
                    return true;
                }
                let t_exit = min(min(min(t1.x, t1.y), t1.z), max_t_raw);
                if t_enter < t_exit {
                    let half   = entry.aabb_size * 0.5;
                    let center = entry.aabb_min + vec3f(half);
                    let sdf_res = intersect_sdf_leaf(
                        ro_svo, rd_svo, t_enter, t_exit, center, half, sdf_type
                    );
                    if sdf_res.hit {
                        return true;
                    }
                }
            }
            continue;
        }

        // Cone-widened shadow LOD: distant internal nodes smaller than the
        // shadow cone footprint occlude immediately without descending to leaves.
        let shadow_cone = 0.015 * max(uniforms.secondary_lod_bias, 1.0);
        if shadow_lod_en && cd != 0u && entry.aabb_size * svo_tf.world_size < t_enter * shadow_cone {
            return true;
        }

        let tm        = (t0 + t1) * 0.5;
        let fc        = svo_first_child(cp);
        let c_size    = entry.aabb_size * 0.5;
        let n_min     = entry.aabb_min;
        var oct       = entry.next_oct;
        var descended = false;

        while oct < 8u {
            let next    = dda_advance_octant(oct, tm, t1);
            let real_ci = oct ^ mirror_mask;
            if (cmask & (1u << real_ci)) != 0u {
                let ct0 = vec3f(
                    select(t0.x, tm.x, (oct & 1u) != 0u),
                    select(t0.y, tm.y, (oct & 2u) != 0u),
                    select(t0.z, tm.z, (oct & 4u) != 0u),
                );
                let ct1 = vec3f(
                    select(tm.x, t1.x, (oct & 1u) != 0u),
                    select(tm.y, t1.y, (oct & 2u) != 0u),
                    select(tm.z, t1.z, (oct & 4u) != 0u),
                );
                let c_enter = max(max(ct0.x, ct0.y), ct0.z);
                let c_exit  = min(min(ct1.x, ct1.y), ct1.z);
                if c_enter < c_exit && c_exit > 0.0 && c_enter <= max_t_raw {
                    stack[top].next_oct = next;
                    if sp < MAX_STACK_DEPTH {
                        let ox    = f32(real_ci & 1u);
                        let oy    = f32((real_ci >> 1u) & 1u);
                        let oz    = f32((real_ci >> 2u) & 1u);
                        let c_min = n_min + vec3f(ox, oy, oz) * c_size;
                        let ctm   = (ct0 + ct1) * 0.5;
                        stack[sp] = StackEntry(
                            svo_child_index(fc, cmask, real_ci),
                            0u,
                            c_min,
                            c_size,
                            ct0,
                            ct1,
                            dda_first_octant(ct0, ctm),
                        );
                        sp += 1u;
                    }
                    descended = true;
                    break;
                }
            }
            oct = next;
        }

        if !descended {
            sp -= 1u;
        }
    }
    return false;
}

// ---------------------------------------------------------------------------
// Dynamic VoxelVolumeInstance TLAS & Local SVO Traversal (Task 2.7b.2)
// ---------------------------------------------------------------------------

const INST_FLAG_CAST_SHADOWS: u32 = 1u;
const INST_FLAG_GHOST:        u32 = 8u;
const INST_FLAG_HIGHLIGHT:    u32 = 16u;

fn shade_instance_flags(
    base_col:   vec3f,
    p_svo:      vec3f,
    local_nrm:  vec3f,
    rd_svo_u:   vec3f,
    inst:       GpuVoxelInstance,
) -> vec3f {
    var col = base_col;
    if (inst.flags & INST_FLAG_GHOST) != 0u {
        let p_vox = p_svo * f32(1u << min(inst.max_depth, 10u));
        let grid  = abs(fract(p_vox) - vec3f(0.5));
        let edge  = select(0.0, 1.0, max(max(grid.x, grid.y), grid.z) > 0.43);
        col = mix(col * vec3f(0.35, 0.78, 1.0), vec3f(0.55, 0.95, 1.0), 0.35 + edge * 0.45);
    }
    if (inst.flags & INST_FLAG_HIGHLIGHT) != 0u {
        let rim = pow(1.0 - max(dot(local_nrm, -rd_svo_u), 0.0), 2.0);
        col = mix(col, vec3f(1.0, 0.85, 0.25), 0.18 + rim * 0.55);
    }
    return col;
}

fn tlas_ray_aabb(
    ro:     vec3f,
    inv_rd: vec3f,
    bmin:   vec3f,
    bmax:   vec3f,
    t_max:  f32,
) -> f32 {
    let t1    = (bmin - ro) * inv_rd;
    let t2    = (bmax - ro) * inv_rd;
    let tmin  = min(t1, t2);
    let tmax  = max(t1, t2);
    let enter = max(max(tmin.x, tmin.y), tmin.z);
    let exit  = min(min(tmax.x, tmax.y), tmax.z);
    if enter <= exit && exit > 0.0 && enter < t_max {
        return max(enter, 0.0);
    }
    return 1e30;
}

// Popcount-packed local SVO traversal for a single GpuVoxelInstance.
// `ro_svo` and unit `rd_svo_u` are in [0, 1]^3 local SVO space.
// Returns hit with `t_hit` in world meters and world-space unit normal.
fn traverse_svo_local(
    inst:                GpuVoxelInstance,
    ro_svo:              vec3f,
    rd_svo_u:            vec3f,
    max_t_svo:           f32,
    inv_rd_len:          f32,
    lod_pixel_threshold: f32,
    lod_softness:        f32,
    fw_coeff:            f32,
    pixel_xy:            vec2u,
) -> TraversalResult {
    let root       = dda_setup_mirrored(ro_svo, rd_svo_u);
    let root_enter = max(max(root.t0.x, root.t0.y), root.t0.z);
    let root_exit  = min(min(root.t1.x, root.t1.y), root.t1.z);
    if root_enter >= root_exit || root_exit <= 0.0 || root_enter >= max_t_svo {
        return TraversalResult(false, vec3f(0.0), 0.0, 1e30, vec3f(0.0, 1.0, 0.0), 1.0, 0.0, false, 1.0, 0u, 0u, 1u);
    }

    var inv_rd = 1.0 / rd_svo_u;
    if abs(inv_rd.x) > 1e15 { inv_rd.x = 1e15 * sign(inv_rd.x + 1e-30); }
    if abs(inv_rd.y) > 1e15 { inv_rd.y = 1e15 * sign(inv_rd.y + 1e-30); }
    if abs(inv_rd.z) > 1e15 { inv_rd.z = 1e15 * sign(inv_rd.z + 1e-30); }

    var stack: array<StackEntry, 12>;
    let root_tm = (root.t0 + root.t1) * 0.5;
    stack[0] = StackEntry(
        0u,
        0u,
        vec3f(0.0),
        1.0,
        root.t0,
        root.t1,
        dda_first_octant(root.t0, root_tm),
    );
    var sp: u32        = 1u;
    var steps: u32     = 0u;
    let mirror_mask    = root.mirror_mask;
    let base           = inst.node_base;

    while sp > 0u {
        steps += 1u;
        let top        = sp - 1u;
        let entry      = stack[top];
        let t0         = entry.t0;
        let t1         = entry.t1;
        let t_enter    = max(max(max(t0.x, t0.y), t0.z), 0.0);
        let t_exit     = min(min(t1.x, t1.y), t1.z);
        if t_enter >= max_t_svo {
            sp -= 1u;
            continue;
        }

        let node  = instance_nodes[base + entry.node_idx];
        let cp    = node.x;
        let cd    = node.y;
        let cmask = svo_child_mask(cp);

        if cmask == 0u {
            sp -= 1u;
            if cd == 0u {
                continue;
            }
            let n_min    = entry.aabb_min;
            let n_size   = entry.aabb_size;
            let n_max    = n_min + vec3f(n_size);
            let sdf_type = unpack_sdf_type(cd);
            let half     = n_size * 0.5;
            let center   = n_min + vec3f(half);

            var t_entry    = t_enter;
            var local_nrm  = vec3f(0.0, 1.0, 0.0);
            var leaf_hit   = false;

            if sdf_type == 0u {
                leaf_hit  = true;
                local_nrm = box_entry_normal(ro_svo, inv_rd, n_min, n_max);
            } else {
                let sdf_res = intersect_sdf_leaf(
                    ro_svo, rd_svo_u, t_enter, t_exit, center, half, sdf_type
                );
                if sdf_res.hit && sdf_res.t_entry < max_t_svo {
                    t_entry   = sdf_res.t_entry;
                    leaf_hit  = true;
                    let p_hit = ro_svo + rd_svo_u * t_entry;
                    local_nrm = eval_voxel_normal(p_hit - center, half, sdf_type);
                }
            }

            if leaf_hit {
                let nrm_mat = mat3x3f(inst.nrm_col0.xyz, inst.nrm_col1.xyz, inst.nrm_col2.xyz);
                let w_nrm   = normalize(nrm_mat * local_nrm);
                let p_hit   = ro_svo + rd_svo_u * t_entry;
                let col     = shade_instance_flags(
                    unpack_base_color(cd) * inst.tint.rgb,
                    p_hit,
                    local_nrm,
                    rd_svo_u,
                    inst,
                );
                return TraversalResult(
                    true,
                    col,
                    1.0,
                    t_entry * inv_rd_len,
                    w_nrm,
                    unpack_roughness(cd),
                    unpack_metallic(cd),
                    false,
                    1.0,
                    steps,
                    entry.depth,
                    max(inst.max_depth, 1u),
                );
            }
            continue;
        }

        let tm = (t0 + t1) * 0.5;

        // Hierarchical LOD cutoff for primary and secondary rays on TLAS instances.
        // Only check on first visit to an internal node at depth >= 2 so non-cubic
        // assets (e.g. 24×48×24 inside a 64³ octree) never collapse empty outer
        // octants into a solid cube.
        // Uses the shared `lod_blend_factor` + static IGN dither so orthographic
        // projection and soft LOD transitions match the world SVO identically.
        if lod_pixel_threshold > 0.0
            && cd != 0u
            && entry.depth >= 2u
            && entry.next_oct == dda_first_octant(t0, tm)
        {
            let node_size_world = entry.aabb_size * inv_rd_len;
            let t_world         = t_enter * inv_rd_len;
            let blend           = lod_blend_factor(
                node_size_world, t_world, fw_coeff, lod_pixel_threshold, lod_softness
            );
            if blend > 0.0 && (blend >= 1.0 || static_lod_dither(pixel_xy, entry.depth) < blend) {
                sp -= 1u;
                let nrm_mat = mat3x3f(inst.nrm_col0.xyz, inst.nrm_col1.xyz, inst.nrm_col2.xyz);
                let local_n = box_entry_normal(ro_svo, inv_rd, entry.aabb_min, entry.aabb_min + vec3f(entry.aabb_size));
                let w_nrm   = normalize(nrm_mat * local_n);
                let p_hit   = ro_svo + rd_svo_u * t_enter;
                let col     = shade_instance_flags(
                    unpack_base_color(cd) * inst.tint.rgb,
                    p_hit,
                    local_n,
                    rd_svo_u,
                    inst,
                );
                return TraversalResult(
                    true,
                    col,
                    1.0,
                    t_world,
                    w_nrm,
                    unpack_roughness(cd),
                    unpack_metallic(cd),
                    false,
                    1.0,
                    steps,
                    entry.depth,
                    max(inst.max_depth, 1u),
                );
            }
        }

        let child_size = entry.aabb_size * 0.5;
        let fc         = svo_first_child(cp);
        var oct        = entry.next_oct;
        var descended  = false;

        while oct < 8u {
            let next    = dda_advance_octant(oct, tm, t1);
            let real_ci = oct ^ mirror_mask;
            if (cmask & (1u << real_ci)) != 0u {
                let ct0 = vec3f(
                    select(t0.x, tm.x, (oct & 1u) != 0u),
                    select(t0.y, tm.y, (oct & 2u) != 0u),
                    select(t0.z, tm.z, (oct & 4u) != 0u),
                );
                let ct1 = vec3f(
                    select(tm.x, t1.x, (oct & 1u) != 0u),
                    select(tm.y, t1.y, (oct & 2u) != 0u),
                    select(tm.z, t1.z, (oct & 4u) != 0u),
                );
                let c_enter = max(max(ct0.x, ct0.y), ct0.z);
                let c_exit  = min(min(ct1.x, ct1.y), ct1.z);
                if c_enter < c_exit && c_exit > 0.0 && max(c_enter, 0.0) < max_t_svo {
                    stack[top].next_oct = next;
                    if sp < 12u {
                        let ox    = f32(real_ci & 1u);
                        let oy    = f32((real_ci >> 1u) & 1u);
                        let oz    = f32((real_ci >> 2u) & 1u);
                        let c_min = entry.aabb_min + vec3f(ox, oy, oz) * child_size;
                        let ctm   = (ct0 + ct1) * 0.5;
                        let rank  = countOneBits(cmask & ((1u << real_ci) - 1u));
                        stack[sp] = StackEntry(
                            fc + rank,
                            entry.depth + 1u,
                            c_min,
                            child_size,
                            ct0,
                            ct1,
                            dda_first_octant(ct0, ctm),
                        );
                        sp += 1u;
                    }
                    descended = true;
                    break;
                }
            }
            oct = next;
        }

        if !descended {
            sp -= 1u;
        }
    }

    return TraversalResult(false, vec3f(0.0), 0.0, 1e30, vec3f(0.0, 1.0, 0.0), 1.0, 0.0, false, 1.0, steps, 0u, 1u);
}

// Traverse flat binary BVH TLAS in world space, returning closest instance hit
// with `t_hit` in world meters.
fn traverse_tlas(
    ro_world:            vec3f,
    rd_world:            vec3f,
    t_max_world:         f32,
    lod_pixel_threshold: f32,
    lod_softness:        f32,
    fw_coeff:            f32,
    pixel_xy:            vec2u,
) -> TraversalResult {
    var best = TraversalResult(false, vec3f(0.0), 0.0, t_max_world, vec3f(0.0, 1.0, 0.0), 1.0, 0.0, false, 1.0, 0u, 0u, 1u);
    if uniforms.instance_count == 0u {
        return best;
    }

    var inv_rd = 1.0 / rd_world;
    if abs(inv_rd.x) > 1e15 { inv_rd.x = 1e15 * sign(inv_rd.x + 1e-30); }
    if abs(inv_rd.y) > 1e15 { inv_rd.y = 1e15 * sign(inv_rd.y + 1e-30); }
    if abs(inv_rd.z) > 1e15 { inv_rd.z = 1e15 * sign(inv_rd.z + 1e-30); }

    let root_node = tlas_nodes[0u];
    if tlas_ray_aabb(ro_world, inv_rd, root_node.aabb_min, root_node.aabb_max, best.t_hit) >= best.t_hit {
        return best;
    }

    var stack: array<u32, 32>;
    stack[0] = 0u;
    var sp: u32 = 1u;
    var total_steps: u32 = 0u;

    while sp > 0u {
        sp -= 1u;
        let node = tlas_nodes[stack[sp]];
        total_steps += 1u;
        if tlas_ray_aabb(ro_world, inv_rd, node.aabb_min, node.aabb_max, best.t_hit) >= best.t_hit {
            continue;
        }

        if node.count > 0u {
            let start = node.left_or_first;
            let end   = start + node.count;
            for (var i = start; i < end; i++) {
                let inst     = instances[i];
                let ro_svo   = (inst.world_to_local_svo * vec4f(ro_world, 1.0)).xyz;
                let rd_raw   = (inst.world_to_local_svo * vec4f(rd_world, 0.0)).xyz;
                let rd_len   = length(rd_raw);
                if rd_len < 1e-12 {
                    continue;
                }
                let inv_len  = 1.0 / rd_len;
                let rd_u     = rd_raw * inv_len;
                let max_t_l  = best.t_hit * rd_len;
                let res      = traverse_svo_local(
                    inst, ro_svo, rd_u, max_t_l, inv_len, lod_pixel_threshold, lod_softness, fw_coeff, pixel_xy
                );
                total_steps += res.steps;
                if res.hit && res.t_hit < best.t_hit {
                    best = res;
                }
            }
        } else {
            let left_idx  = node.left_or_first;
            let right_idx = left_idx + 1u;
            let ln        = tlas_nodes[left_idx];
            let rn        = tlas_nodes[right_idx];
            let tl        = tlas_ray_aabb(ro_world, inv_rd, ln.aabb_min, ln.aabb_max, best.t_hit);
            let tr        = tlas_ray_aabb(ro_world, inv_rd, rn.aabb_min, rn.aabb_max, best.t_hit);
            // Push farther child first so nearer child pops first.
            if tl < tr {
                if tr < best.t_hit && sp < 32u { stack[sp] = right_idx; sp += 1u; }
                if tl < best.t_hit && sp < 32u { stack[sp] = left_idx;  sp += 1u; }
            } else {
                if tl < best.t_hit && sp < 32u { stack[sp] = left_idx;  sp += 1u; }
                if tr < best.t_hit && sp < 32u { stack[sp] = right_idx; sp += 1u; }
            }
        }
    }

    best.steps = total_steps;
    return best;
}

// Fast shadow occlusion query against all shadow-casting TLAS instances.
fn tlas_trace_occlusion(
    ro_world:    vec3f,
    rd_world:    vec3f,
    max_t_world: f32,
) -> bool {
    if uniforms.instance_count == 0u {
        return false;
    }

    var inv_rd = 1.0 / rd_world;
    if abs(inv_rd.x) > 1e15 { inv_rd.x = 1e15 * sign(inv_rd.x + 1e-30); }
    if abs(inv_rd.y) > 1e15 { inv_rd.y = 1e15 * sign(inv_rd.y + 1e-30); }
    if abs(inv_rd.z) > 1e15 { inv_rd.z = 1e15 * sign(inv_rd.z + 1e-30); }

    let root_node = tlas_nodes[0u];
    if tlas_ray_aabb(ro_world, inv_rd, root_node.aabb_min, root_node.aabb_max, max_t_world) >= max_t_world {
        return false;
    }

    var stack: array<u32, 32>;
    stack[0] = 0u;
    var sp: u32 = 1u;

    while sp > 0u {
        sp -= 1u;
        let node = tlas_nodes[stack[sp]];
        if tlas_ray_aabb(ro_world, inv_rd, node.aabb_min, node.aabb_max, max_t_world) >= max_t_world {
            continue;
        }
        if node.count > 0u {
            let start = node.left_or_first;
            let end   = start + node.count;
            for (var i = start; i < end; i++) {
                let inst = instances[i];
                if (inst.flags & INST_FLAG_CAST_SHADOWS) == 0u {
                    continue;
                }
                let ro_svo  = (inst.world_to_local_svo * vec4f(ro_world, 1.0)).xyz;
                let rd_raw  = (inst.world_to_local_svo * vec4f(rd_world, 0.0)).xyz;
                let rd_len  = length(rd_raw);
                if rd_len < 1e-12 {
                    continue;
                }
                let inv_len = 1.0 / rd_len;
                let rd_u    = rd_raw * inv_len;
                let max_t_l = max_t_world * rd_len;
                let shadow_lod_en = (uniforms.feature_flags & FEAT_LOD) != 0u;
                let sec_lod = select(
                    0.0,
                    max(uniforms.lod_threshold, 1.0) * max(uniforms.secondary_lod_bias, 1.0),
                    shadow_lod_en,
                );
                let res     = traverse_svo_local(inst, ro_svo, rd_u, max_t_l, inv_len, sec_lod, 0.0, 0.002, vec2u(0u, 0u));
                if res.hit {
                    return true;
                }
            }
        } else {
            let left_idx  = node.left_or_first;
            let right_idx = left_idx + 1u;
            let ln        = tlas_nodes[left_idx];
            let rn        = tlas_nodes[right_idx];
            if tlas_ray_aabb(ro_world, inv_rd, ln.aabb_min, ln.aabb_max, max_t_world) < max_t_world && sp < 32u {
                stack[sp] = left_idx;
                sp += 1u;
            }
            if tlas_ray_aabb(ro_world, inv_rd, rn.aabb_min, rn.aabb_max, max_t_world) < max_t_world && sp < 32u {
                stack[sp] = right_idx;
                sp += 1u;
            }
        }
    }
    return false;
}

// ---------------------------------------------------------------------------
// Compute entry point — ray march
// ---------------------------------------------------------------------------

@compute @workgroup_size(8, 8)
fn ray_march_main(@builtin(global_invocation_id) gid: vec3u) {
    let res_u = vec2u(u32(uniforms.resolution.x), u32(uniforms.resolution.y));
    if gid.x >= res_u.x || gid.y >= res_u.y {
        return;
    }

    let pixel_idx   = gid.y * res_u.x + gid.x;
    let pixel_coord = vec2i(gid.xy);

    // Reconstruct world-space ray from NDC.
    // NDC: x in [-1,1] left-to-right, y in [-1,1] bottom-to-top (flip screen y).
    let ndc_x = (f32(gid.x) + 0.5) / uniforms.resolution.x * 2.0 - 1.0;
    let ndc_y = 1.0 - (f32(gid.y) + 0.5) / uniforms.resolution.y * 2.0;

    var ro_world: vec3f;
    var rd_world: vec3f;
    if (uniforms.feature_flags & FEAT_ORTHO) != 0u {
        let near_h = uniforms.inv_view_proj * vec4f(ndc_x, ndc_y, 1.0, 1.0);
        let near_p = near_h.xyz / near_h.w;
        let far_h  = uniforms.inv_view_proj * vec4f(ndc_x, ndc_y, 0.0, 1.0);
        let far_p  = far_h.xyz / far_h.w;
        ro_world = near_p;
        rd_world = normalize(far_p - near_p);
    } else {
        // In infinite reverse-Z, unprojecting at z_ndc = 0.0 yields a pure
        // direction vector (w == 0) with zero camera_pos translation/subtraction,
        // giving full f32 precision at any world coordinate. Fall back cleanly
        // for finite perspective projections where w != 0.
        let world_h = uniforms.inv_view_proj * vec4f(ndc_x, ndc_y, 0.0, 1.0);
        ro_world = uniforms.camera_pos;
        if abs(world_h.w) < 1e-6 {
            rd_world = normalize(world_h.xyz);
        } else {
            let world_p = world_h.xyz / world_h.w;
            rd_world = normalize(world_p - ro_world);
        }
    }

    // Transform ray to SVO space.  Direction is scaled uniformly by
    // inv_world_size (no translation for direction vectors).
    let ro_svo = world_to_svo(ro_world);
    let rd_svo = rd_world * svo_tf.inv_world_size;
    var inv_rd = 1.0 / rd_svo;
    // Guard against exact-zero components to avoid NaN in slab test.
    if abs(inv_rd.x) > 1e15 { inv_rd.x = 1e15 * sign(inv_rd.x + 1e-30); }
    if abs(inv_rd.y) > 1e15 { inv_rd.y = 1e15 * sign(inv_rd.y + 1e-30); }
    if abs(inv_rd.z) > 1e15 { inv_rd.z = 1e15 * sign(inv_rd.z + 1e-30); }

    // t_scale: AABB t values equal world-space distances (t_svo == t_world when
    // rd_svo = rd_world * inv_world_size).  Multiply by inv_world_size to get
    // SVO-normalised distances, keeping fw (pixel footprint) in the same units
    // as d (sd_box output) — both in [0,1] SVO space.
    let t_scale  = svo_tf.inv_world_size;
    // Pixel footprint coefficient: fw = 2 * t_world / (cot_half_fov * height)
    let fw_coeff = 2.0 / (uniforms.cot_half_fov * uniforms.resolution.y);

    var result = traverse_svo(ro_svo, rd_svo, inv_rd, t_scale, fw_coeff, gid.xy);
    if uniforms.instance_count > 0u {
        let world_t_max      = select(1e30, result.t_hit * svo_tf.world_size, result.hit);
        let primary_tlas_lod = select(0.0, uniforms.lod_threshold, (uniforms.feature_flags & FEAT_LOD) != 0u);
        let tlas_res         = traverse_tlas(ro_world, rd_world, world_t_max, primary_tlas_lod, uniforms.lod_softness, fw_coeff, gid.xy);
        let total_steps      = result.steps + tlas_res.steps;
        if tlas_res.hit {
            result       = tlas_res;
            result.t_hit = tlas_res.t_hit * svo_tf.inv_world_size;
        }
        result.steps = total_steps;
    }

    let uv_x = (f32(gid.x) + 0.5) / uniforms.resolution.x;
    if uniforms.debug_view_mode != 0u
        && uniforms.split_screen_ratio > 0.001
        && uniforms.split_screen_ratio < 0.999
        && abs(uv_x - uniforms.split_screen_ratio) < (1.5 / uniforms.resolution.x)
    {
        textureStore(color_texture, pixel_coord, vec4f(0.35, 0.92, 1.0, 1.0));
        depth_buffer[pixel_idx] = 1.0;
        return;
    }
    let active_debug_mode = select(
        uniforms.debug_view_mode,
        0u,
        uniforms.split_screen_ratio > 0.0 && uv_x < uniforms.split_screen_ratio,
    );

    // Graphics debugger visualization modes (1=Normals, 2=Depth, 3=Steps, 4=LOD).
    if active_debug_mode == 3u {
        let col = heatmap_color(f32(result.steps) / 48.0);
        textureStore(color_texture, pixel_coord, vec4f(col, 1.0));
        depth_buffer[pixel_idx] = select(0.0, 1.0, result.hit);
        return;
    }

    if !result.hit {
        let sky_col = eval_sky_color(rd_world);
        textureStore(color_texture, pixel_coord, vec4f(sky_col, 1.0));
        depth_buffer[pixel_idx] = 0.0;  // far plane in infinite reverse-Z
        return;
    }

    if active_debug_mode != 0u {
        var dbg = vec3f(0.0);
        if active_debug_mode == 1u {
            dbg = result.normal * 0.5 + vec3f(0.5);
        } else if active_debug_mode == 2u {
            let world_dist = result.t_hit * svo_tf.world_size;
            let d = 1.0 - clamp(world_dist / 256.0, 0.0, 1.0);
            dbg = vec3f(d);
        } else if active_debug_mode == 4u {
            let ratio = f32(result.hit_depth) / f32(max(result.hit_max_depth, 1u));
            dbg = heatmap_color(ratio);
        }
        let world_hit_p = ro_world + rd_world * (result.t_hit * svo_tf.world_size);
        let clip_hit    = uniforms.view_proj * vec4f(world_hit_p, 1.0);
        textureStore(color_texture, pixel_coord, vec4f(dbg, 1.0));
        depth_buffer[pixel_idx] = clamp(clip_hit.z / clip_hit.w, 0.0, 1.0);
        return;
    }

    // Phase 2b: feature flag decoding.
    let flags       = uniforms.feature_flags;
    let shadow_en   = (flags & FEAT_SHADOW_RAYS) != 0u;
    let reflect_en  = (flags & FEAT_REFLECTION)  != 0u;

    // Surface offset bias: push shadow/reflection origins off the hit surface.
    // Uses a fraction of the leaf voxel's half-size in world units (the leaf
    // size is world_size / 2^max_depth).  0.05 voxel-half-widths is enough to
    // clear self-intersection for all SDF types (spheres, tori) and is scale-
    // invariant regardless of world_size.
    // bias_svo = 0.05 * (world_size / 2^max_depth) / world_size
    //          = 0.05 / 2^max_depth  (in normalised SVO space)
    let leaf_half_svo = 0.5 / f32(1u << svo_tf.max_depth);
    let origin_bias   = 0.05 * leaf_half_svo;

    // Light direction transformed to SVO-space ray parameterisation.
    let light_dir_svo = uniforms.light_dir * svo_tf.inv_world_size;

    // Iterative bounce loop (Phase 2b).  WGSL has no function recursion, so
    // reflections use an explicit loop capped at max_bounces.
    var final_color     = vec3f(0.0);
    var throughput      = vec3f(1.0);
    var bounce_ro       = ro_svo;
    var bounce_rd       = rd_svo;
    var bounce_ro_world = ro_world;
    var bounce_rd_world = rd_world;
    var bounce_result   = result;
    var first_t         = result.t_hit;
    let light_dir_unit  = normalize(uniforms.light_dir);
    let world_bias      = max(origin_bias * svo_tf.world_size, 0.01);

    for (var bounce = 0u; bounce <= uniforms.max_bounces; bounce++) {
        let normal   = bounce_result.normal;
        // Un-premultiply the accumulated colour to get the bare surface colour.
        let base_col = bounce_result.color / max(bounce_result.alpha, 0.001);

        // ---- Shadow ray (Phase 2b + Task 2.7b.2 TLAS) ----
        var shadow = 1.0;
        if shadow_en && dot(normal, uniforms.light_dir) > 0.0 {
            // Hit point in SVO space: t_raw = t_hit_svo_normalised * world_size
            let t_raw       = bounce_result.t_hit * svo_tf.world_size;
            let hit_p       = bounce_ro + bounce_rd * t_raw;
            let shadow_orig = hit_p + normal * origin_bias;

            var shad_inv = 1.0 / light_dir_svo;
            if abs(shad_inv.x) > 1e15 { shad_inv.x = 1e15 * sign(shad_inv.x + 1e-30); }
            if abs(shad_inv.y) > 1e15 { shad_inv.y = 1e15 * sign(shad_inv.y + 1e-30); }
            if abs(shad_inv.z) > 1e15 { shad_inv.z = 1e15 * sign(shad_inv.z + 1e-30); }

            // Shadow max_t: world-space distance = SVO-space t parameter.
            var occluded = svo_trace_occlusion(
                shadow_orig, light_dir_svo, shad_inv, uniforms.max_shadow_dist
            );
            if !occluded && uniforms.instance_count > 0u {
                let shadow_orig_world = bounce_ro_world + bounce_rd_world * t_raw + normal * world_bias;
                occluded = tlas_trace_occlusion(
                    shadow_orig_world, light_dir_unit, uniforms.max_shadow_dist
                );
            }
            shadow = select(1.0, 0.0, occluded);
        }

        // ---- PBR shading (Phase 3a — Cook-Torrance/GGX) ----
        // Analytical wind-rippled groundcover & water shimmer (only active when RTS env is active).
        var shaded_col = base_col;
        let wind_vec   = uniforms.env_wind_time.xy;
        if (abs(wind_vec.x) + abs(wind_vec.y)) > 0.001
            && normal.y > 0.85
            && base_col.g > base_col.r
            && base_col.g > base_col.b
        {
            let t_raw_w = bounce_result.t_hit * svo_tf.world_size;
            let hit_w   = bounce_ro_world + bounce_rd_world * t_raw_w;
            let wave    = sin(dot(hit_w.xz, wind_vec) * 0.45 - uniforms.env_wind_time.z * 2.5);
            shaded_col  = clamp(base_col * (1.0 + wave * 0.06), vec3f(0.0), vec3f(1.0));
        } else if uniforms.env_weather.y > 0.01
            && normal.y > 0.85
            && base_col.b > base_col.r * 1.4
            && base_col.b > base_col.g * 1.1
        {
            let t_raw_w = bounce_result.t_hit * svo_tf.world_size;
            let hit_w   = bounce_ro_world + bounce_rd_world * t_raw_w;
            let t_anim  = uniforms.env_wind_time.z * 2.2;
            let ripple  = sin(hit_w.x * 1.3 + t_anim) * cos(hit_w.z * 1.1 - t_anim * 0.8);
            let caustic = max(ripple, 0.0) * 0.14 * uniforms.env_weather.y;
            shaded_col  = clamp(base_col + vec3f(0.08, 0.18, 0.24) * caustic, vec3f(0.0), vec3f(1.0));
        }

        let pbr_mat  = Material(shaded_col, bounce_result.roughness, bounce_result.metallic);
        let view_dir = -normalize(bounce_rd);  // surface → ray origin direction
        let pbr_lit  = evaluate_pbr(
            pbr_mat,
            normal,
            view_dir,
            normalize(uniforms.light_dir),
            uniforms.light_color,
        ) * shadow;
        // Ambient term: hemisphere sky/ground bounce when RTS lighting is active, 3% fill otherwise.
        var ambient = shaded_col * 0.03 * (1.0 - bounce_result.metallic);
        if uniforms.env_weather.y > 0.01 {
            let sun_scale = clamp(uniforms.light_color / 2.4, vec3f(0.18), vec3f(1.15));
            let sky_fill  = mix(vec3f(0.24, 0.22, 0.19), vec3f(0.48, 0.62, 0.84), normal.y * 0.5 + 0.5);
            ambient       = shaded_col * sky_fill * 0.34 * sun_scale * (1.0 - bounce_result.metallic);
        }
        let lit = pbr_lit + ambient;

        // Blend with background for semi-transparent SDF fringe pixels.
        let inv_a   = 1.0 - bounce_result.alpha;
        let bg_col  = eval_sky_color(bounce_rd_world);
        let blended = lit * bounce_result.alpha + bg_col * inv_a;

        // ---- Check for reflection / refraction (Phase 2b) ----
        let can_reflect = reflect_en
                       && bounce_result.metallic > 0.5
                       && bounce < uniforms.max_bounces;
        let can_refract = bounce_result.transparent
                       && bounce < uniforms.max_bounces;

        if can_reflect {
            // Schlick Fresnel for metallic reflectance.
            // Metals have F0 ≈ 0.9 (not 0.04 like dielectrics), so reflections
            // are strong even at normal incidence — metallic surfaces are mirrors.
            let cos_theta = max(-dot(normalize(bounce_rd), normal), 0.0);
            let fresnel   = 0.9 + 0.1 * pow(1.0 - cos_theta, 5.0);

            // Diffuse contribution is minimal for metals (metals have no diffuse).
            final_color += throughput * blended * (1.0 - fresnel);
            throughput  *= fresnel;

            // Compute reflected ray from the hit point.
            let t_raw           = bounce_result.t_hit * svo_tf.world_size;
            let hit_p           = bounce_ro + bounce_rd * t_raw;
            let refl_orig       = hit_p + normal * origin_bias;
            let refl_rd         = reflect(bounce_rd, normal);
            let refl_orig_world = bounce_ro_world + bounce_rd_world * t_raw + normal * world_bias;
            let refl_rd_world   = normalize(reflect(bounce_rd_world, normal));

            var refl_inv = 1.0 / refl_rd;
            if abs(refl_inv.x) > 1e15 { refl_inv.x = 1e15 * sign(refl_inv.x + 1e-30); }
            if abs(refl_inv.y) > 1e15 { refl_inv.y = 1e15 * sign(refl_inv.y + 1e-30); }
            if abs(refl_inv.z) > 1e15 { refl_inv.z = 1e15 * sign(refl_inv.z + 1e-30); }

            // Cone-widened secondary reflection ray (configurable secondary_lod_bias).
            let sec_bias = max(uniforms.secondary_lod_bias, 1.0);
            var next = traverse_svo(refl_orig, refl_rd, refl_inv, t_scale, fw_coeff * sec_bias, gid.xy);
            if uniforms.instance_count > 0u {
                let next_t_max    = select(1e30, next.t_hit * svo_tf.world_size, next.hit);
                let refl_tlas_lod = select(0.0, uniforms.lod_threshold * sec_bias, (uniforms.feature_flags & FEAT_LOD) != 0u);
                let tlas_next     = traverse_tlas(refl_orig_world, refl_rd_world, next_t_max, refl_tlas_lod, 0.0, fw_coeff, gid.xy);
                if tlas_next.hit {
                    next       = tlas_next;
                    next.t_hit = tlas_next.t_hit * svo_tf.inv_world_size;
                }
            }
            if !next.hit {
                final_color += throughput * eval_sky_color(refl_rd_world);
                break;
            }
            bounce_ro       = refl_orig;
            bounce_rd       = refl_rd;
            bounce_ro_world = refl_orig_world;
            bounce_rd_world = refl_rd_world;
            bounce_result   = next;
        } else if can_refract {
            // Refraction ray (Phase 2b infrastructure).
            // bounce_result.transparent is always false until the atom system
            // adds transparent materials; this branch handles TIR correctly
            // so AC 2b-7 is satisfied structurally.
            let inc_unit  = normalize(bounce_rd);
            let refr_unit = refract(inc_unit, normal, 1.0 / bounce_result.ior);
            if dot(refr_unit, refr_unit) < 0.001 {
                // Total internal reflection — fall back to opaque diffuse.
                final_color += throughput * blended;
                break;
            }
            // Scale refracted unit direction to SVO-space parameterisation.
            let refr_rd   = refr_unit * svo_tf.inv_world_size;
            let t_raw     = bounce_result.t_hit * svo_tf.world_size;
            let hit_p     = bounce_ro + bounce_rd * t_raw;
            // Bias origin into the surface (opposite direction to normal).
            let refr_orig = hit_p - normal * origin_bias;
            var refr_inv  = 1.0 / refr_rd;
            if abs(refr_inv.x) > 1e15 { refr_inv.x = 1e15 * sign(refr_inv.x + 1e-30); }
            if abs(refr_inv.y) > 1e15 { refr_inv.y = 1e15 * sign(refr_inv.y + 1e-30); }
            if abs(refr_inv.z) > 1e15 { refr_inv.z = 1e15 * sign(refr_inv.z + 1e-30); }
            let next = traverse_svo(refr_orig, refr_rd, refr_inv, t_scale, fw_coeff, gid.xy);
            if !next.hit {
                final_color += throughput * eval_sky_color(bounce_rd_world);
                break;
            }
            bounce_ro     = refr_orig;
            bounce_rd     = refr_rd;
            bounce_result = next;
        } else {
            // Diffuse surface or all secondary rays disabled — accumulate and stop.
            final_color += throughput * blended;
            break;
        }
    }

    let fog_density = max(uniforms.env_wind_time.w, 0.0);
    if fog_density > 0.0 {
        let t_world_fog = first_t * svo_tf.world_size;
        let fog_amount  = clamp(1.0 - exp(-t_world_fog * fog_density), 0.0, 0.92);
        let fog_color   = eval_sky_color(rd_world);
        final_color     = mix(final_color, fog_color, fog_amount);
    }

    textureStore(color_texture, pixel_coord, vec4f(final_color, 1.0));

    // Phase 3a: Write NDC depth for the hardware depth bridge.
    // `first_t` is SVO-normalised; multiply by world_size to get the
    // world-space ray parameter, then project to Bevy's infinite reverse-Z.
    let t_world_actual = first_t * svo_tf.world_size;
    let hit_world      = ro_world + rd_world * t_world_actual;
    let clip_pos       = uniforms.view_proj * vec4f(hit_world, 1.0);
    depth_buffer[pixel_idx] = clip_pos.z / clip_pos.w;
}

// ---------------------------------------------------------------------------
// Blit vertex shader — fullscreen triangle (group 1 bindings only used in fs)
// ---------------------------------------------------------------------------

struct BlitVertexOut {
    @builtin(position) clip_pos: vec4f,
    @location(0)       uv:       vec2f,
}

@vertex
fn blit_vs(@builtin(vertex_index) vid: u32) -> BlitVertexOut {
    // Single triangle covering the entire clip-space [-1,1]×[-1,1]
    let positions = array<vec2f, 3>(
        vec2f(-1.0, -1.0),
        vec2f( 3.0, -1.0),
        vec2f(-1.0,  3.0),
    );
    let pos = positions[vid];
    var out: BlitVertexOut;
    out.clip_pos = vec4f(pos, 0.0, 1.0);
    out.uv = vec2f((pos.x + 1.0) * 0.5, (1.0 - pos.y) * 0.5);
    return out;
}

// ---------------------------------------------------------------------------
// Blit fragment shader — copy/upscale color_texture pixel to view target
// ---------------------------------------------------------------------------

@fragment
fn blit_fs(in: BlitVertexOut) -> @location(0) vec4f {
    let dims = vec2i(textureDimensions(blit_color_tex));
    let coord = clamp(
        vec2i(in.uv * vec2f(dims)),
        vec2i(0, 0),
        max(dims - vec2i(1, 1), vec2i(0, 0)),
    );
    return textureLoad(blit_color_tex, coord, 0);
}
