# IT-4c — RTS behavioral coverage and migration evidence

Source lines refer to `apps/econ-rts/e2e/verify-behavioral.mjs` at `d912409`. Each range includes its setup, waits and failure guards. The table maps all 111 assertion sites. Rust tests use `apps/econ-rts/tests/valley_pointer_suite.rs` and its stress module. The browser entry point is `apps/econ-rts/e2e/verify-boot.mjs`.

| Former node | Source lines | Contract | Replacement |
|---|---|---|---|
| Shared | 34–102, 2137–2376 | Timeout validation, routing, sandbox readiness, fingerprint, frame advancement, JS errors, panics, GPU validation and failure screenshots | W1–W4 and xtask check readiness and failures. Runner watchdogs replace the retired JS stress deadline. Windows hardware exercised live, local command routing covered by runner tests. |
| W2 | 103–178 | Cached or generated native hashes, successful exit, three fixtures, pinned P0 hash and ticks 180/1000/4000 | T2 validates ticks and the pinned P0 hash, writes schema 2 and rejects stale or malformed evidence. W2 consumes the file without spawning Cargo. |
| W2 | 179–216, 302–322 | Browser ticks and matching hashes, P0 with and without camera input, bootstrap and depletion scenarios | W2 `parity.mjs` checks the three tick/hash pairs, running P0 twice with real camera input on the second pass. |
| W2 | 217–279 | Possession, zoom handoff to SelfCare, selection card and build drawer | `zoom_out_releases_protagonist` plus W3 selection card and W4 drawer. The legacy WASD setup is retired. W3 still delivers camera keys. |
| W2 | 280–301 | Crater changes state hash | `sandbox_hud_and_crater` checks the edit count as well as the hash. Failure screenshots replace the unconditional workflow capture. |
| W2 | 323–390 | Local stocks, theme labels, drawer updates and restoration, conservation badge | `sandbox_hud_and_crater` and W4 `checkHud` cover conservation, stock stability and DOM labels. |
| W3–W7 | 391–1207 | Identity, pause, independent rays, occlusion, terrain, target and boundary search, pointer positioning, camera framing and selection | Valley CPU oracle and shared kernel-test-support geometry determine expectations. W3 uses Rust centers, canvas scaling and browser hit testing for input delivery. |
| W3 | 1208–1273 | Worker, stationary and scatter-adjacent picks, boundary selects expected ID or nothing | Valley step 3 and `seeded_valley_picking` include the ridge, overlap and adjacent edge pixels. W3 clicks a real worker. |
| W7 | 1274–1527 | Structure setup, camera framing, class quotas, deadline, exact IDs and overlap accuracy | `seeded_valley_picking` runs under T3. The matrix below replaces the Playwright stress loop. |
| W5 | 1528–1677 | Worker and resource setup, visible projected badges during pan, orbit and zoom | Valley step 6 projects the snapped pending badge independently. W3 `checkBadges` samples 36 animation frames and retains the original ≥20 samples, ≥10 advances, 2 CSS pixel limit and frame tolerance (two behind or one ahead). |
| W6 | 1678–1759 | Build drawer, valid archetype, valid strategic terrain and snapped site | `running_strategic_placement`, valley step 6 and W4 `checkPlacement`. |
| W6 | 1760–1791 | Invalid status and reason, unchanged hash, entity count, IDs and site count | Valley step 6 rejects water, checks generation-safe IDs and verifies no queued blueprint. W4 requires a nonempty invalid preview reason. |
| W6 | 1792–1849 | Possessed terrain hover kind and snapped site | Valley step 6 checks the terrain hover, new site ID, archetype and position after F1. |
| W6 | 1850–1897 | Pending badge, no early spawn, pending clears, exactly one site within 0.05 render units | Valley step 6 checks the queue, count and position. W4 observes the pending badge appear and clear. |
| W4 | 1898–1989 | Six projected friendly mobiles, marquee encloses and selects exact IDs | Valley step 4 and W3 `checkMarquee` verify exact six-unit membership with physical drag input. |
| W4 | 1990–2011 | Valid bare terrain, MoveUnits within one tick, five direct and one autonomous | Valley step 4 checks the press tick, command and 5/1 split. No repeated DOM capacity matrix. |
| W4 | 2012–2129 | Reselect moved worker, find resource, contextual order within one tick, release to autonomous, progress within 40 ticks | Valley step 5 checks the command and release within one tick and progress within 40 ticks. W3 delivers a real resource right-click. |

## W7 reference

The Rust fixture retains the wrapping 32-bit sequence (seed `0x17c0ffee`, multiplier `1664525`, increment `1013904223`) and cycles through worker, timber, stone, iron, stockpile and adjacent loose stone in that order. It samples offsets around known fixture entities instead of choosing from a changing DOM-visible candidate pool. The traces therefore differ. Every fifth case sends wheel input. Each DPR requires 100 exact selections (previous minimum 99), a nonempty overlap sample with only nearest winners, and two extra clicks one pixel apart at a scatter edge. The browser no longer provides 100 real clicks, per-case camera pans or DOM obstruction stress. The separate P1.7 and human gates remain open.

## First live baseline and Rust checkpoint

Ran `cargo xtask test --filter W1,W2,W3,W4,W5,W6,W7 --force-rerun --report-dir target/it4c/browser` on WSL2 with Windows Playwright 1.62.1 and hardware NVIDIA Blackwell. All seven passed in 73.379 s total including prerequisites. B1, T2 and B2 were warm, with zero Trunk builds, native hash invocations or reused browser receipts. This sample measures live browser runs against cached builds. Cold build and repeated warm comparisons remain open.

| W1 | W2 | W3 | W4 | W5 | W6 | W7 |
|---|---|---|---|---|---|---|
| 7.730 s | 13.078 s | 6.934 s | 7.984 s | 7.803 s | 7.955 s | 21.660 s |

The first W6 migration extends `step6_blueprint_placement_and_possessed` in `apps/econ-rts/tests/valley_pointer_suite.rs`. It now compares generation-safe IDs on rejection, checks the pending count after resume and measures the newly spawned possessed site. All four tests passed in 3.75 s in-binary via `cargo test -p econ-rts --test valley_pointer_suite`, including both DPR settings and isolation checks.

## Current commands and compatibility

| Command | Scope |
|---|---|
| `cargo xtask test --filter T3` | All eight valley tests, including the seeded matrix, without a browser |
| `cargo xtask test --filter W2 --force-rerun` | W1 boot, T2 native evidence and W2 WASM parity |
| `cargo xtask test --filter W3,W4 --force-rerun` | W1 boot, W3 six-unit marquee, selection, orders and badges, W4 placement and HUD |
| `cargo xtask test --browser --browser-backend windows --force-rerun` | Entire routine hardware suite, including editor behavior |
| `cargo xtask test --all` | Also run the separate opt-in editor visual comparison L4 |

W5 resolves to W3, W6 to W4 and W7 to T3. The old W4 name `econ_rts_orders_cap5` follows the capacity assertion to T3. Use W3 for real order delivery. Numeric W4 now runs the HUD checks. The browser runner hashes all E2E scripts for receipt invalidation. The Rust build cache excludes those scripts. W2 retains a 600-second watchdog. T3 uses the ordinary Rust timeout. The retired JS stress timeout is no longer forwarded.

## Before and after measurements

Both revisions used WSL2, native Windows Playwright and hardware NVIDIA WebGPU. The comparison selected B1, T1–T7 and all RTS browser nodes including original W7. All browser nodes ran live with `--force-rerun`, with zero reused receipts. Each source tree started with empty xtask and Trunk output caches. Cargo dependencies were shared, so the cold totals include different amounts of recompilation. Warm runs reused the builds. Headless and browser columns show the first start through the last finish within each group. The total includes B2 and parallel scheduling, so the columns need not sum to it.

| Revision | Cache | Headless | B2 | Browser | Total | Outcome |
|---|---|---:|---:|---:|---:|---|
| d912409 | Cold | 22.430 s | 37.707 s | 74.570 s | 112.489 s | Passed |
| d912409 | Warm | 5.285 s | 0.013 s | 74.304 s | 74.337 s | W4 failed |
| d912409 | Warm repeat | 5.133 s | 0.014 s | 72.605 s | 72.638 s | W4 failed |
| IT-4c | Cold | 7.541 s | 11.107 s | 35.210 s | 46.513 s | Passed |
| IT-4c | Warm | 6.202 s | 0.013 s | 36.456 s | 36.493 s | Passed |

Both original warm runs selected zero of six units after the drag. The original cold run and first cached-build baseline passed. W3 now waits for Bevy frames after moving the cursor, pressing, dragging and releasing, then checks all six generation-safe IDs. The migrated warm browser timings were W1 7.969 s, W2 12.382 s, W3 7.934 s and W4 8.165 s. The browser workload changed and the old warm runs failed, so these observations do not establish an equal-scope performance threshold.

## Verification after deleting the legacy script

- Focused Rust tests passed for the eight valley cases and worker harvest proof. `cargo test -p xtask` passed two unit and 24 integration tests. The Node GPU policy and Windows bridge suites passed all 18 tests.
- `cargo xtask test --headless-only` passed 8/8 in 5.956 s. `cargo xtask test --check-isolation` recorded 0/21 failures in 39.823 s.
- `cargo xtask test --browser --browser-backend windows --force-rerun` passed all 17 selected nodes in 103.632 s with zero receipt reuse, blocked or unavailable nodes. P0 matched at tick 180 both times. The bootstrap and depletion fixtures matched at 1000 and 4000 ticks. W3 recorded 36 samples, 35 frame advances, a maximum error of 0.626 CSS pixels and zero lag violations. No JS, WASM or WebGPU runtime errors were reported.
- All 111 legacy assertion sites were checked against the source ranges above. Spec health reported zero issues across 16 specs. Reference validation passed for 74 RTS and 73 xtask references.

### Separate editor findings

The initial `--all` run exposed races in editor T4, T8 and T10. Movement depends on elapsed time and the DOM can update after the engine snapshot. The editor tests now wait for the original movement thresholds and button states. All ten editor behavioral tests passed in the live rerun.

The additional opt-in **L4 editor visual comparison remains failing**. All seven Windows captures differed from the committed baselines by 4.51–5.17% against the 1% limit. Running the original `d912409` visual harness against the same editor build reproduced all seven percentages, with five byte-identical actual images. Text rendering and layout differences were visible in the LOD comparison. No baseline or tolerance changed. IT-4c verification covers the full routine hardware path (`--browser`). It does not sign off L4 or P1.7.
