# 3.1 — Context Graph Model & 3D Spatial Layout

> Parent: [Phase 3 Index](./README.md) · [Plan 02 Index](../README.md)

---

## 1. Data Model Reality (`context-stack`)

- **Current 1D Containment DAG:**
  - Atoms have `TokenWidth == 1`; composite vertices hold ordered child pattern sequences whose widths sum additively (`Wide for [Token]`).
  - Positioned children are `[atom_offset, child]`, sorted by offset then width (`ngrams` oracle).
  - **DAG Sharing (SVDAG-like):** A smaller vertex can be contained inside multiple distinct parents at different offsets — it is *not* a strict tree.
- **Future N-Dimensional (dD) Extension:**
  - Per `context-stack/research/20261127_HASSE_RESEARCH/`, dD grids/boxes are not implemented yet, and arbitrary overlapping dD boxes require partitioning/encoding to compile into an SVDAG/SVO.
  - Designing our viewer's layout engine around a dimension-agnostic `ContainmentSpan` abstraction (`Span1D { offset, width }` today, `SpanND { min, max }` tomorrow) ensures we won't have to rewrite the renderer when `context-stack` generalizes to 2D/3D.

---

## 2. 3D Visualization Modes

The current `apps/graph-editor` uses a generic 3D force-directed layout with toy presets. Replace and extend it with domain-authentic views powered by `diagram-render` + `ui-shell`:

1. **Layered Containment Pyramid (Default 1D View):**
   - **Y-axis = TokenWidth / Abstraction Level** (atoms at `y = 0`, larger composites rising upward).
   - **X-axis = Canonical Atom Offset / Sequence Position** so children visually sit underneath the exact span of their parents.
   - **Z-axis = Pattern Sharing / Subgraph Depth / Disambiguation** (separating alternative patterns or overlapping parents cleanly in 3D space).
   - Translucent containment brackets/hulls show strict parent-contains-child boundaries; directed arrows show pattern occurrence edges with offset badges.
2. **Focus Subgraph / Neighborhood Cone:**
   - Selecting any vertex isolates its **Ancestor Cone** (all parents/contexts containing it) and **Descendant Cone** (its recursive expansion down to atoms), dimming or culling unrelated nodes for large graphs (10k+ vertices).
3. **Force-Directed / Hybrid Topological View:**
   - Retains the existing force-directed layout as an alternate view mode for inspecting global clustering and hub reuse.
4. **Volumetric / SVDAG Preview Mode (Future):**
   - Renders 3D containment hierarchies directly through `voxel-svo` / `voxel-render` (`CompressedSvo`) as navigable volumetric voxel clusters — reusing the kernel's Block-DAG ray-marcher and LOD heatmaps.

---

## 3. High-Scale Rendering & Interaction

- **Instanced Geometry + `diagram-render`:** Render thousands of nodes/edges in single instanced draw calls rather than spawning one Bevy `Mesh3d` entity per edge.
- **LOD Labels (`ui-shell::ProjectedOverlayLayer`):** Show atom characters / pattern strings only for focused, hovered, or near-camera vertices to avoid label clutter.
- **Inspector Integration (`kernel-introspect`):** Clicking a vertex displays its vertex index, `TokenWidth`, rendered string expansion, parent occurrences, child patterns, and incoming/outgoing trace events.
