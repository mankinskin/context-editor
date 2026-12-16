# Plans

Each plan lives in its own subdirectory under `plans/`.

| Plan | Status | Summary |
|---|---|---|
| [01-modular-platform-refactoring](./01-modular-platform-refactoring/README.md) | Completed & Closed | Split monolith into `ui-shell`, `voxel-svo`, `voxel-render`, `editor-tools`, `experimental`; overhauled SVO ray tracer (DDA, Block-DAG, SDF meshlets, split-screen debug); built 4 vertical-slice apps on Native + Web |
| [02-platform-evolution-and-apps](./02-platform-evolution-and-apps/README.md) | Active Planning | Consolidate repository & migrate `.workflow-tools` backlog; shared platform kernel; co-evolve Level/Asset Editor & Live Simulation Debugger (`apps/level-editor`) with the Open-World Economic RTS (`apps/econ-rts`, R0–R5); rebrand `apps/strategy-rpg` → `apps/turnbased-rpg` (paused); defer Context Graph Viewer (`apps/graph-editor`) Phase 3 until RTS core loop is proven |
