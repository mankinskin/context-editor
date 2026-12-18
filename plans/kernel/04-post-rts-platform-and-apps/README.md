# Plan 04 — Post-RTS Platform & Deferred Target Apps

> **Status: Deferred / Queued (Starts after [Plan 03 — Planetary Economic RTS](../03-planetary-economic-rts/README.md) core prototype is proven)**
>
> Consolidates all open platform capabilities, secondary applications, and optional post-prototype game extensions that were intentionally separated from Plan 03 so the Economic RTS wave stays focused and uncluttered.

---

## Deferred Tracks

| Document | Track | Original Plan 02 Source | Resumption Gate |
|---|---|---|---|
| [01-context-graph-viewer-and-replay.md](./01-context-graph-viewer-and-replay.md) | **Context Graph Viewer & Editor (`apps/graph-editor`) + `crates/kernel-replay`** | Plan 02 Phase 3 (`03-context-graph-viewer-editor/`) & Phase 1B (`TimelineScrubber`, `VirtualTree`, `kernel-replay`, instanced diagram hulls) | Resume after Plan 03 `P1`–`P4` core Economic RTS loop is verified; run `context-stack` `wasm32` transport decision gate before deepening |
| [02-turnbased-rpg-track.md](./02-turnbased-rpg-track.md) | **Turn-Based Tactical RPG (`apps/turnbased-rpg`)** | Rebranded from `apps/strategy-rpg` during Plan 02 R0 (`379c0bf`) | Optional secondary track; currently maintained only as a multi-app kernel compile/smoke test |
| [03-rts-post-prototype-extensions.md](./03-rts-post-prototype-extensions.md) | **Optional Post-Prototype RTS Extensions & Polish** | Plan 02 Phase 1B optional items & `04-strategy-rpg-game/01-inspirations-and-vision.md` | Consider after Plan 03 `P5`–`P7` is complete (embedded scripting, view-shadow fog-of-war, multi-planet space travel, skinned SDF bosses, Rapier fracture debris, audio/VFX facade, multiplayer transport) |

---

*Back to [Kernel Track](../README.md)*
