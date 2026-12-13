To make entities editable and destructible mid-animation, store each entity's voxels in a mutable local rest-pose volume (a dense 3D brick atlas or tiny local SVO) and never bake animation or physics into that storage. Instead, apply edits directly to the rest-pose volume, and let animation and physics deform how rays and forces map into it.

1. Editable Rest-Pose Storage (Per Entity Instance)

• Instance copy-on-write: Share one read-only template volume across identical characters until an entity takes damage or gets edited, then clone only the modified bricks (e.g., 8³ or 16³ chunks) into a pooled GPU brick buffer.
• Local edits stay cheap: Carving a crater or slicing an arm only updates the touched bricks and their local occupancy/SDF neighborhood (a fast 1–2 voxel radius SDF update or local jump-flood pass) instead of touching the world SVO.
• SDF support: Store a quantized signed distance plus material ID per voxel so carved wounds stay smooth and keep crisp normals during ray marching.

2. Combining Edits, Animation, and Physics

Choose the deformation model that matches how continuous you need the body to look:

| Approach	| How edits work | How animation works | Best fit |
|-|-|-|-|
|Segmented bone volumes | Each limb owns a mutable local grid; carving deletes voxels in that limb's rest space | Transform incoming rays by each bone's inverse world matrix | Crisp voxels, fast tracing, easy limb severing|
|Rest-space ray warping (skinned SDF) | Single mutable rest-pose grid per entity; store bone weights per brick or coarse cage | Deform the ray path into rest pose using inverse Linear Blend Skinning (LBS) or Dual Quaternion Skinning | Seamless joints, cloth/flesh bending, zero voxel swimming|
|Particle / MPM voxels | Delete, split, or spawn active voxel particles directly | Blend spring targets toward animated bone poses | Full mushy/soft-body deformation and crumbling|

• Why inverse ray warping works well: Because the voxel grid itself stays in T-pose/rest-pose, a hole blasted into a shoulder stays locked to that exact shoulder while the arm swings.
• Caveat with ray warping: Large bends stretch the distance field, so clamp your ray-march step size by the local deformation Jacobian (typically a conservative factor like 0.5x–0.7x) to avoid skipping thin limbs.

3. Destructible Physics & Disconnection

• Connectivity checks: After an edit carves through a limb or torso, run a small GPU/CPU flood-fill on the entity's low-res occupancy mask (for example, 16³–32³ macro-cells) rather than every micro-voxel.
• Detaching chunks: When a cluster loses connection to its parent bone or root cell, extract those bricks into a new rigid-body entity (a severed limb or flying chunk) with its own local grid and velocity.
• Dynamic colliders: Approximate each bone's collision shape from its occupied macro-cells (compound boxes, spheres, or capsules) and rebuild only the bone whose occupancy changed.
• Voxel-level impact: When a projectile or explosion hits, transform the hit point and radius into the struck bone's rest space to carve the exact voxels under the impact and apply impulse at the world hit point.

4. Swaying Trees with Editing

• Same rest-pose rule: Keep each tree in its own mutable local grid (or bricked chunk) so chopping a trunk removes real voxels in rest space.
• Bend by remaining structure: Scale the wind-sway offset by height and local trunk thickness, and trigger the same connectivity check so chopping through the base converts the upper tree into a falling rigid-body voxel entity.
If you share these details, I can map out the exact brick layout and shader step loop:
• Joint style (rigid segmented limbs vs. smooth bent joints)
• Max entity voxel resolution (e.g., 32³, 64³, or 128³)
• Where edits run (GPU compute only vs. CPU-mirrored for physics)

> which method is most efficient and which looks best? what are the tradeoffs? which would be fit best for smaller simpler meshes and high performance with maximum dynamics?

Segmented bone volumes are the most efficient method and the best fit for smaller, simpler meshes with high performance and maximum dynamics, while rest-space ray warping (skinned SDFs) looks best for smooth, organic characters.

Side-by-Side Tradeoffs


| Metric | Segmented bone volumes | Rest-space ray warping | Particle / MPM voxels |
|-|-|-|-|
|GPU ray cost | Lowest (one matrix inverse per bone) | Medium-high (per-step skinning + smaller steps) | High (spatial hashing or particle splatting)|
|Memory per entity | Lowest (tiny per-bone brick pools) | Medium (rest grid + bone weights/cage) | Highest (position, velocity, stress per voxel)|
|Visual look | Crisp, readable voxel silhouette; visible seams at joints | Seamless bending joints and smooth SDF curvature | Fluid squishing, tearing, and crumbling|
|Edit & sever speed | Fastest (tiny isolated grids; trivial limb detachment) | Moderate (edits need weight updates and SDF repairs) | Fast to spawn/delete, costly to keep coherent|
|Physics coupling | Direct 1:1 mapping to rigid bodies and joints | Needs a proxy skeleton or cage synced to edits | Physics is native, but hard to keep animated poses crisp|
|Main failure mode | Gaps or clipping at elbows, knees, and shoulders | Distance distortion causing over-stepping or artifacts | Jitter, volume loss, and high CPU/GPU simulation cost|


Why Each Wins Its Category

• Most efficient — Segmented bone volumes: Tracing a ray only needs one inverse bone transform upon entering a limb's bounding box, then marches an undistorted SDF grid at full step length. Edits only touch the struck bone's tiny grid, and severing an arm just disables its joint constraint and hands the existing grid straight to a free rigid body.
• Best looking — Rest-space ray warping: Deforming the ray with inverse Dual Quaternion Skinning keeps shoulders, spines, cloth, and SDF normals continuous without hard seams between parts. The catch is that bending stretches the SDF metric, forcing conservative step clamping (0.5x–0.7x) and extra bone-weight lookups inside the inner march loop.
• Best for smaller, simpler meshes + high performance + maximum dynamics — Segmented bone volumes (with a particle burst layer): Small, low-res meshes already hide joint seams well if you overlap rounded SDF caps (spheres or capsules) at each joint. Keeping every body part as a rigid mutable grid lets you run many ragdolls, dismemberments, chain reactions, and voxel edits at high frame rates, while spawning detached voxel particles only at the moment an impact shatters a brick.

Practical Pick for Your Game

I'd build around segmented bone volumes as the core entity representation, overlap rounded joint ends so poses never open hollow gaps, and use analytical ray bending only on swaying trees (where a single height-based curve gives smooth wind motion without full skeletal skinning). Save rest-space ray warping only for rare hero creatures or bosses where seamless bending actually shows up on screen.

If you tell me your target entity count on screen and typical bone count per entity, I can suggest concrete brick sizes and BVH rebuild budgets.

> how much memory do voxel volumes at a very high detail take? how easily can we implement level of detail to show only a maximum amount of total voxels at one time in a frustum? think a voxel volume of a small city with full detail up to table top items (say 1cm voxels)

A small 500 m × 500 m × 50 m city at 1 cm voxel resolution requires 22.74 TiB (25.00 TB) as a dense grid at 2 bytes per voxel, drops to ~56–140 GiB when stored sparsely around surfaces, and fits inside a 1–2 GiB GPU VRAM budget using screen-space SVO/brick level of detail (LOD) plus instancing.

1. Memory Math for a 1 cm City

At 1 cm resolution, one cubic meter holds 1,000,000 voxels (100³), and one square meter of surface holds 10,000 surface voxels (100²). Assuming a compact 2-byte voxel (for example, 8-bit quantized SDF + 8-bit material ID, or 4 bytes with extra shading/state data):

| Storage layout | Voxel count | 2 bytes / voxel | 4 bytes / voxel |
| --- | --- | --- | --- |
| Dense 500 × 500 × 50 m box | 12.5 trillion | 22.74 TiB | 45.47 TiB |
| Sparse surface band (1,000,000 m² surface, 3 voxels thick) | 30 billion | 55.88 GiB | 111.76 GiB |
| Sparse 8³ SDF bricks (at ~40% brick fill) | 75 billion allocated | 139.70 GiB | 279.40 GiB |
| Instanced + streamed active working set | 250M–500M resident | 0.47–0.93 GiB | 0.93–1.86 GiB |

• Tabletop props add up fast. A single 30 cm × 30 cm × 20 cm coffee mug or toaster at 1 cm resolution is only 30 × 30 × 20 = 18,000 voxels (36 KiB dense), so repeating shared assets via copy-on-write templates (only cloning bricks after an edit) eliminates almost all duplicate memory for unedited props, bricks, chairs, and wall panels.
• SVO pointer overhead. Internal SVO/BVH nodes add roughly 20–40% overhead on top of brick payloads unless leaf nodes point to 8³ bricks rather than individual 1 cm voxels. Storing 8³ bricks cuts node count by up to 512×.

2. Capping Active Voxels in the Frustum (LOD)

Implementing basic distance-based LOD inside an SVO ray tracer is very easy; enforcing a strict maximum voxel budget in the view frustum is moderately easy once your tree already stores filtered parent nodes.

How the Ray Tracer Stops at a Fixed Detail Budget

• Projected-size termination. At each SVO node or brick during traversal, compute its projected screen size: pixelSize = (nodeWorldSize / distanceToCamera) * focalLengthPixels. Stop descending and shade the node's prefiltered SDF/material brick as soon as pixelSize <= threshold (for example, 1.0–1.5 pixels).
• Natural frustum cap. Because rays stop once a voxel shrinks to roughly one pixel, a 1920 × 1080 frame has ~2.07 million primary pixels—meaning primary visibility naturally touches on the order of a few million leaf cells regardless of how big the city is.
• Hard budget dial (PID / adaptive threshold). Count leaf visits or resident bricks via a single GPU atomic counter each frame. If the count exceeds your target cap (say, 4 million visited cells or 200,000 resident bricks), nudge threshold upward smoothly on the next frame (for example, 1.0 px -> 1.35 px) so distant blocks coalesce cleanly into coarser SVO levels without popping.

Streaming Under a Hard VRAM Cap

1. Keep a fixed GPU brick pool. Pre-allocate a fixed pool (e.g., 1 GiB) with an LRU (least-recently-used) eviction list and mark each brick with the last frame index it was hit.
2. Emit missing-brick requests during traversal. When a ray wants a finer brick that is not yet resident, render the parent LOD brick immediately and append the child's ID to a small GPU request buffer (capped at, say, 256–1,024 requests per frame).
3. Stream or synthesize asynchronously. Load unedited static bricks from disk (or a DAG/template store) on background threads, and keep modified bricks in a delta overlay map so edited walls and tabletop items never lose their cuts when evicted and paged back in.

3. Caveats at 1 cm Scale

• SDF filtering across LODs. Naive downsampling rounds off thin tabletop items (cutlery, glass rims, table legs) or makes them vanish at mid-range. Store conservative min/max SDF bounds (or occupancy coverage alongside average albedo/roughness) in parent bricks so thin props fade out smoothly instead of blinking.
• Secondary rays. Shadow, GI, and reflection rays do not need 1 cm precision past a couple of meters. Pass a wider threshold (for example, 3–6 pixels or an increasing cone angle per step) to keep ray-tracing cost flat.

If you share your target VRAM budget and whether your city uses mostly unique geometry or repeated modular pieces, I can sketch the exact brick header bit layout and LRU streaming queue.

```python
# 500m x 500m x 50m city at 1 cm (0.01 m) voxel resolution
wx, wy, wz = 50000, 50000, 5000
total_dense_voxels = wx * wy * wz
bytes_2 = total_dense_voxels * 2
bytes_4 = total_dense_voxels * 4
tb_2 = bytes_2 / (1024**4)
tb_4 = bytes_4 / (1024**4)
print(f"Dense voxels: {total_dense_voxels:,}")
print(f"2 bytes/voxel: {tb_2:.2f} TiB ({bytes_2 / 1e12:.2f} TB)")
print(f"4 bytes/voxel: {tb_4:.2f} TiB ({bytes_4 / 1e12:.2f} TB)")

# Sparse surface estimate: e.g. 2% of 500x500m footprint * 20m avg height? Better: surface area
# Suppose ground (250,000 m^2) + buildings/interiors/props ~ 4x ground = 1,000,000 m^2 surface area
# At 1 cm voxels, 1 m^2 = 10,000 surface voxels; narrow band of 3 voxels thick = 30,000 voxels / m^2
surface_m2 = 1_000_000
band_voxels = surface_m2 * 10_000 * 3
print(f"Narrow band (1M m^2, 3 vox thick): {band_voxels:,} voxels")
print(f"At 2 B/vox: {band_voxels * 2 / (1024**3):.2f} GiB")
print(f"At 4 B/vox: {band_voxels * 4 / (1024**3):.2f} GiB")
# Brick overhead: 8^3 = 512 voxels per brick
bricks = band_voxels / (512 * 0.4) # ~40% fill in narrow-band 8^3 bricks
print(f"Bricks (40% fill): {bricks:,.0f}, allocated voxels: {bricks*512:,.0f}, at 2 B: {bricks*512*2/(1024**3):.2f} GiB")
```

> what if we use SVDAGs to avoid repeating any volume geometry?

Sparse Voxel Directed Acyclic Graphs (SVDAGs) drastically compress repeating geometry—often shrinking static city geometry by 10× to 100×—but they come with three major catches for an editable, SDF-based game world. While they eliminate duplicate subtrees automatically, they struggle with per-voxel materials, misaligned copies, and continuous SDF gradients unless you pair them with a hybrid architecture.

1. Where SVDAGs Shine

• Automatic deduplication: Any two octants with the exact same voxel pattern share a single node in memory. Across a 1 cm city, identical wall segments, window frames, street tiles, and unedited tabletop items collapse into one shared subtree automatically—even without explicit object instancing. [1] (https://onlinelibrary.wiley.com/doi/10.1111/cgf.70292)
• Symmetry-aware extensions (SSVDAGs): By storing 3 mirror/rotation bits inside each child pointer, subtrees that are reflections or 90° rotations of one another also merge into a single node. [1] (https://jcgt.org/published/0006/02/01/), [2] (http://acta.uni-obuda.hu/Mados_Adam_115.pdf)
• Fast read-only traversal: Ray traversal stays nearly identical to an SVO, with better GPU cache hit rates because shared subtrees stay hot in L1/L2 cache. [1] (https://jcgt.org/published/0006/02/01/)

2. Three Big Catches for Your Engine


| Challenge | Why it happens in an SVDAG | How engines work around it |
| --- | --- | --- |
| Attributes & SDFs break deduplication | Two bricks with identical shapes but different paint colors or slightly different SDF distances will not hash to the same node. | Store geometry occupancy in the SVDAG and keep materials/colors in a separate decoupled attribute array indexed by leaf traversal offset. |
| Grid alignment sensitivity | An identical mug shifted by 3 mm (not a power-of-two octree boundary) produces completely different subtrees and will not deduplicate. | Keep tabletop props and dynamic entities in their own local SVDAGs/grids placed via world transforms, reserving the world SVDAG for aligned architecture. |
| Editing requires HashDAG copy-on-write | Modifying one shared node would accidentally edit every building sharing that node across the city. | Use a HashDAG (hash-table-backed SVDAG): clone the path from root to edited leaf (~12–16 nodes), hash the modified nodes to deduplicate if they match an existing pattern, and garbage-collect unreferenced nodes. |


3. The SDF Catch at 1 cm Resolution

• Continuous SDF values rarely match across boundaries: Because an SDF stores distance to the nearest surface (which might sit in a neighboring octant), two identical windows next to different walls will have slightly different SDF values and fail to merge.
• Best fix: Store binary occupancy (or 1-bit per voxel inside 4³–8³ leaf masks) inside the SVDAG for ultra-compact geometry and fast empty-space skipping, and reconstruct smooth surface normals either from a local 3×3×3 neighborhood filter at hit time or only store quantized SDF values inside editable local entity grids. [1] (https://onlinelibrary.wiley.com/doi/10.1111/cgf.70292)

Recommended Hybrid Architecture

1. Static City Architecture (World HashDAG): Store the base city terrain, roads, and buildings in a symmetry-aware HashDAG with decoupled color/material palettes. Edits copy-on-write only the touched root-to-leaf path, keeping memory tiny even after heavy destruction.
2. Tabletop Props & Entities (Instanced Local Grids / Mini-SVDAGs): Give props and segmented character limbs their own local volumes placed in the entity TLAS. They stay transform-invariant (so rotating or nudging a cup on a table never breaks deduplication or causes voxel swimming) and use copy-on-write bricks the moment a player shoots or slices them. [1] (https://onlinelibrary.wiley.com/doi/10.1111/cgf.14757), [2] (https://jcgt.org/published/0006/02/01/), [3] (https://www.researchgate.net/publication/370995296_Editing_Compressed_High-resolution_Voxel_Scenes_with_Attributes)

If you'd like to dive deeper into the implementation, let me know:
• Whether your colors and materials are mostly flat/palette-based or high-frequency textured
• If terrain destruction needs to persist across save files (which affects how the HashDAG serializes deltas)

> will this be efficient enough for a real time game with dynamic physics and editable terrain at 60+ FPS?

Yes—this hybrid architecture can run at 60+ FPS (16.6 ms per frame) on a mid-to-high-end desktop GPU, provided you keep edits, physics colliders, and secondary rays under strict per-frame budgets. Both HashDAG editing (interactive editing of high-resolution scenes in real time) and dynamic ray-traced voxel destruction (such as Teardown) prove the core pieces are fast enough when decoupled cleanly.

Typical 16.6 ms Frame Budget Breakdown (1080p–1440p)


| Stage | Budget | How it stays fast |
| --- | --- | --- |
| TLAS refit + entity transforms | 0.2–0.5 ms | Rebuild or refit only moved entity/limb AABBs on the GPU |
| Batched HashDAG + brick edits | 0.5–1.5 ms | Queue impacts into a fixed per-frame cap and defer excess craters to the next frame |
| Primary ray traversal | 3.0–5.0 ms | Stop descent at ~1 px projected node size and trace local limb grids with one inverse matrix |
| Lighting, shadows & GI | 4.0–6.0 ms | Trace coarser LOD cones/thresholds (3–6 px) with temporal denoising |
| Physics & connectivity | 1.5–3.0 ms | Run on a separate CPU thread using coarse macro-cell boxes/capsules, not 1 cm voxels |
| Headroom / post-processing | 1.5–3.0 ms | Absorbs spikes during heavy explosions or chain-reaction collapses |


Where 60+ FPS Usually Breaks (and How to Prevent It)

• HashDAG garbage collection stalls: Cloning root-to-leaf paths is cheap, but sweeping dead nodes synchronously causes frame spikes. Defer reclamation with a small ring buffer (free nodes only after 3–4 frames so in-flight GPU reads finish) and reclaim a fixed node count per frame.
• Massive explosion bursts: A single grenade touching tens of thousands of 1 cm voxels across a wall and 20 tabletop mugs can blow past 16.6 ms if processed synchronously. Stamp edits using coarse SDF brushes (skipping full octants completely inside the blast sphere so interior subtrees collapse to empty pointers in one step) and spread debris spawning across 2–4 frames.
• Physics collider rebuilds: Never generate triangle meshes or 1 cm collision shapes from edited volumes. Maintain a low-resolution occupancy grid (for example, 8–16 cm macro-cells) per dynamic entity and dirty terrain chunk, merging occupied cells into greedy boxes for your physics engine.
• Over-detailed secondary rays: Reflections, ambient occlusion, and soft shadows dominate frame time far more than primary rays. Bias secondary rays toward higher HashDAG LOD levels and rely on temporal accumulation so one or two samples per pixel look clean.

Practical Scope Rule for 60+ FPS

• Keep 1 cm voxels for hero props, destructible furniture, and close-up architectural trim, while letting roads, foundations, and distant facades terminate at coarser LOD nodes as soon as they drop below a pixel wide.
• Cap simultaneous active rigid-body debris pieces (for example, 200–500 simulated voxel chunks), converting tiny splinters into short-lived GPU particles that collide only against a coarse depth buffer or height/occupancy field.
If you share your target GPU tier and target display resolution (e.g., 1080p vs. 1440p/4K with upscaling), I can help size the exact ray-march step caps and per-frame edit budgets.
