# IT-4c.1 — RTS browser assertion inventory

Source lines refer to `apps/econ-rts/e2e/verify-behavioral.mjs` at `d912409`. Each range includes the setup, waits and failure guards for the indicated behavior. Targets describe migration work. Keep W2–W7 live until the replacement evidence is recorded. W1 already uses `verify-boot.mjs`.

| Node | Source lines | Contract | Destination and outstanding work |
|---|---|---|---|
| Shared | 34–102, 2137–2376 | Timeout validation, routing, sandbox readiness, fingerprint, frame advancement, JS errors, panics, GPU validation and failure screenshots | Retain in browser harness and xtask integration tests. Exercise both local and Windows launches. |
| W2 | 103–178 | Cached or generated native hashes, successful exit, three fixtures, pinned P0 hash and ticks 180/1000/4000 | Move fixture validation to Rust lockstep tests and xtask. |
| W2 | 179–216, 302–322 | Browser ticks and matching hashes, P0 with and without camera input, bootstrap and depletion scenarios | Keep browser parity against Rust fixtures. |
| W2 | 217–279 | Possession, zoom handoff to SelfCare, selection card and build drawer | Add Rust camera handoff test. Retain DOM controls in smoke. |
| W2 | 280–301 | Crater changes state hash | Add Rust terrain mutation test. |
| W2 | 323–390 | Local stocks, theme labels, drawer updates and restoration, conservation badge | Verify stocks and conservation in Rust HUD probes. Check label changes and restoration in DOM smoke. |
| W3–W7 | 391–1207 | Identity, pause, independent rays, occlusion, terrain, target and boundary search, pointer positioning, camera framing and selection | Compare Rust oracle against fixture cases. Keep canvas bounds, DOM obstruction and real input in smoke. Retire JS search and geometry after comparison. |
| W3 | 1208–1273 | Worker, stationary and scatter-adjacent picks, boundary selects expected ID or nothing | Extend valley step 3 with stationary and scatter boundary cases. Keep a real worker click. |
| W7 | 1274–1527 | Structure setup, camera framing, class quotas, deadline, exact IDs and overlap accuracy | Add Rust seeded stress test using the contract below. Record loss of repeated DOM sampling. |
| W5 | 1528–1677 | Worker and resource setup, visible projected badges during pan, orbit and zoom | Add Rust anchor projection cases. Keep browser measurements across 36 animation frames with ≥20 valid samples, ≥10 advances, ≤2 CSS px error and no frame lag. |
| W6 | 1678–1759 | Build drawer, valid archetype, valid strategic terrain and snapped site | Keep drawer sanity. Add running strategic placement to valley step 6 alongside paused placement. |
| W6 | 1760–1791 | Invalid status and reason, unchanged hash, entity count, IDs and site count | Valley step 6 checks water rejection and identities. Retain invalid DOM feedback in smoke. |
| W6 | 1792–1849 | Possessed terrain hover kind and snapped site | Valley step 6 checks new site. Add independent hover expectation. |
| W6 | 1850–1897 | Pending badge, no early spawn, pending clears, exactly one site within 0.05 render units | Valley step 6 and pending badge DOM sanity. |
| W4 | 1898–1989 | Six projected friendly mobiles, marquee encloses and selects exact IDs | Valley step 4. Retain representative canvas drag in browser smoke. |
| W4 | 1990–2011 | Valid bare terrain, MoveUnits within one tick, five direct and one autonomous | Compare valley step 4 command timing and exact control modes. |
| W4 | 2012–2129 | Reselect moved worker, find resource, contextual order within one tick, release to autonomous, progress within 40 ticks | Compare valley step 5 timing and progress predicates. Retain real right-click delivery. |

## W7 reference

Preserve the 32-bit wrapping sequence starting at `0x17c0ffee` with multiplier `1664525` and increment `1013904223`. Reproduce category and candidate ordering before comparing traces. Cover workers, timber trees, stone and iron outcrops, structures and scatter-adjacent entities. Require 100 completed cases, at least 99 exact selections, no recorded failures and perfect nearest-occluder accuracy on a nonempty overlap sample. Run at both DPR settings. A Rust trace cannot establish browser pointer delivery.

## First live baseline and Rust checkpoint

Ran `cargo xtask test --filter W1,W2,W3,W4,W5,W6,W7 --force-rerun --report-dir target/it4c/browser` on WSL2 with Windows Playwright 1.62.1 and hardware NVIDIA Blackwell. All seven passed in 73.379 s total including prerequisites. B1, T2 and B2 were warm, with zero Trunk builds, native hash invocations or reused browser receipts. This sample measures live browser runs against cached builds. Cold build and repeated warm comparisons remain open.

| W1 | W2 | W3 | W4 | W5 | W6 | W7 |
|---|---|---|---|---|---|---|
| 7.730 s | 13.078 s | 6.934 s | 7.984 s | 7.803 s | 7.955 s | 21.660 s |

The first W6 migration extends `step6_blueprint_placement_and_possessed` in `apps/econ-rts/tests/valley_pointer_suite.rs`. It now compares generation-safe IDs on rejection, checks the pending count after resume and measures the newly spawned possessed site. All four tests passed in 3.75 s in-binary via `cargo test -p econ-rts --test valley_pointer_suite`, including both DPR settings and isolation checks.
