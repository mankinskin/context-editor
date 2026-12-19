> For current decisions see the [interaction testing plan](../plans/interaction-testing/README.md) and [kernel coverage and transport evaluation](../plans/interaction-testing/05-kernel-inspection-and-transport.md). The material below is background research.

> how do agents end to end test unreal engine games

AI agents end-to-end test Unreal Engine games by combining a control bridge (to compile, launch, drive inputs, and read state) with Unreal’s native testing and profiling stack (to verify logic, UI, and packaged builds). In practice, most teams split the loop into fast editor-side playtests and slower packaged/device runs. [1] (https://ai-game.dev/blog/automated-game-testing), [2] (https://www.strayspark.studio/blog/ai-game-qa-playtesting-agents-mcp), [3] (https://mcpmarket.com/tools/skills/unreal-engine-automation-1)

1. Editor & PIE Control Loops (Fast Iteration)

• MCP servers and CLI bridges: Agents connect to Unreal Editor via an MCP server or CLI wrapper (such as the workflows covered in the AI Game Dev automated testing guide and StraySpark's AI game QA guide) to trigger builds, run headless automation suites, parse JSON/JUnit reports, and inspect actors.
• Deterministic stepping & input injection: Rather than relying on brittle real-time screen scraping alone, agents can start Play-In-Editor (PIE), advance simulation time with held inputs (for example, sprinting for a fixed duration), and assert telemetry like pawn position, speed, or movement mode.
• Agentic IDE workflows: Coding agents integrated into editors or IDEs (such as Aura or custom skill packs) can edit C++/gameplay code, recompile, run verification passes, and recover from editor crashes in a tight loop. [1] (https://www.youtube.com/watch?v=VffTr-7STqA&vl=de&t=14), [2] (https://www.tryaura.dev/), [3] (https://www.strayspark.studio/blog/ai-game-qa-playtesting-agents-mcp), [4] (https://ai-game.dev/blog/automated-game-testing), [5] (https://mcpmarket.com/tools/skills/unreal-engine-automation-1)

2. UI, Gameplay & Runtime Hooks (End-to-End Verification)

• Native Automation & Functional Tests: Agents invoke Unreal’s Automation/Functional tests from the terminal or CI (including headless runs and -ExecCmds test runners) to catch regressions in maps, spawning, and core mechanics.
• Remote / Driver layers for packaged builds: Because editor-only MCP bridges cannot substitute for shipping binaries, E2E setups pair remote control APIs, automation drivers, or test frameworks to interact with actors and UMG widgets on both editor and packaged builds. [1] (https://www.youtube.com/watch?v=8RNSkWLGROs), [2] (https://www.youtube.com/watch?v=erNW3r9uRH0&t=1222), [3] (https://ai-game.dev/blog/automated-game-testing), [4] (https://www.strayspark.studio/blog/ai-game-qa-playtesting-agents-mcp), [5] (https://mcpmarket.com/tools/skills/unreal-engine-automation-1)

3. Performance, Soak & Telemetry Gates

• Gauntlet, BuildGraph & Automated Perf Testing: For full-build E2E checks across PC, consoles, or mobile, pipelines orchestrate builds and test controllers (static cameras, sequences, replay runs, material tests) and collect CSV profiles, Unreal Insights traces, memory reports, and HTML summaries.
• Multi-agent generation + runtime checks: Research pipelines (like AutoUE) also pair asset/code-generation agents with automated runtime test command execution to smoke-test newly wired interactions. [1] (https://arxiv.org/abs/2603.07106), [2] (https://www.alphaxiv.org/abs/2603.07106), [3] (https://www.youtube.com/watch?v=aqNL8tdfIHI&t=1220), [4] (https://www.youtube.com/watch?v=IamXWkYibZk&t=1306), [5] (https://dev.epicgames.com/community/learning/talks-and-demos/0zx9/unreal-engine-a-tech-artist-s-guide-to-automated-performance-testing-unreal-fest-bali-2025)

Common Bottlenecks to Plan Around

• Editor vs. shipping parity: Passing a PIE agent check does not guarantee packaged build stability, shader/cook behavior, or platform input quirks.
• State drift: Replays and level-specific hooks go stale quickly when maps or UI selectors change, so agents need structured state readouts and retry/triage rules. [1] (https://ai-game.dev/blog/automated-game-testing), [2] (https://www.youtube.com/watch?v=IamXWkYibZk&t=1306), [3] (https://www.strayspark.studio/blog/ai-game-qa-playtesting-agents-mcp), [4] (https://mcpmarket.com/tools/skills/unreal-engine-automation-1)
For a practical look at wiring AI agents into Unreal C++ compilation and editor feedback loops, see this walkthrough:
To map out a concrete test harness, share your:
• Target scope (PIE logic checks, UMG/UI flows, or packaged/console E2E)
• Unreal version & language (C++, Blueprints, or both)
• CI/hardware setup (local workstation, headless runners, or build farm)
I can then suggest the specific bridge pattern, assertion signals, and pipeline stages to run on each commit.

> how would I test a real time strategy game where selecting and moving units with the mouse on screen and moving the a camera is important? How do I prevent slow screen scraping with a live agent? Can I automate these tests more robustly?

To test an RTS reliably without slow screen scraping, you should stop relying on pixel vision for gameplay state and instead combine World-to-Screen projection with Unreal's native input injection (IAutomationDriver or Enhanced Input injection) and direct state queries. [1] (https://dev.epicgames.com/documentation/unreal-engine/automation-driver-in-unreal-engine), [2] (https://forums.unrealengine.com/t/rts-select-and-move-actors-with-bps/441185)
In an RTS, vision-based agents fail because camera angle, zoom, resolution, and frame timing shift where units appear on screen. A deterministic harness avoids this completely.

1. Eliminating Slow Screen Scraping (Semantic State Bridge)

Instead of capturing screenshots and asking a vision model "where is the tank?", expose a lightweight test-only query interface (via C++ console commands, an MCP server, or a UBlueprintFunctionLibrary wrapped in #if !UE_BUILD_SHIPPING):
• Query world state directly: Return structured JSON with unit IDs, world coordinates, health, current selection status, and camera transform.
• Project World-to-Screen mathematically: When your test needs to click or box-select a unit, ask the APlayerController to run ProjectWorldLocationToScreen() on the unit's bounding box or pivot. That gives you the exact viewport (X, Y) coordinate in microseconds—zero image encoding or LLM vision latency required.
• Reserve screenshots for visual regressions only: Only capture frames at fixed checkpoints (e.g., verifying selection decals or HUD bars) and compare them with Functional Testing Ground Truth Data (UGroundTruthData) rather than a live VLM. [1] (https://dev.epicgames.com/documentation/unreal-engine/functional-testing-in-unreal-engine), [2] (https://forums.unrealengine.com/t/rts-select-and-move-actors-with-bps/441185)

2. Robustly Automating Mouse Selection, Drag & Camera Control

To make mouse clicks, marquee box-selects, and camera edge-panning/dragging deterministic across machines and resolutions, structure your tests around Unreal's Automation Driver and Functional Testing framework: [1] (https://dev.epicgames.com/documentation/unreal-engine/functional-testing-in-unreal-engine), [2] (https://dev.epicgames.com/documentation/unreal-engine/automation-driver-in-unreal-engine)
• Lock viewport resolution & frame pacing: Launch tests with fixed flags (e.g., -ResX=1280 -ResY=720 -Windowed -FixedSeed -UseFixedTimeStep) so edge-scrolling distances, marquee rectangles, and pathfinding behave identically on every run.
• Use IAutomationDriver for real OS/Slate mouse events: Unlike calling SelectUnit() directly in code, IAutomationDriver injects real cursor moves, left-click down, drag, and release sequences through Unreal's Slate layer—testing your actual PlayerController, HUD marquee math, and UMG hit-testing end-to-end:
	1. Camera pan/zoom test: Move cursor to viewport edge (1, 360) or send middle-mouse drag / MouseWheel events via FDriverSequence, wait N simulation ticks, and assert that the camera pawn's GetActorLocation() moved within an expected tolerance.
	2. Box-select & move test: Project two spawned units to screen space, calculate a bounding rectangle with a ~20px margin, execute MoveTo(TopLeft) -> Press(Left) -> MoveTo(BottomRight) -> Release(Left), assert both units appear in SelectedUnits, then project a target ground point and send Click(Right). [1] (https://www.youtube.com/watch?v=cwDVpd6dtIw&t=1735), [2] (https://dev.epicgames.com/documentation/unreal-engine/automation-driver-in-unreal-engine), [3] (https://forums.unrealengine.com/t/rts-select-and-move-actors-with-bps/441185)
• Avoid Sleep()—wait on game conditions: Replace wall-clock delays with tick-based predicates (e.g., Until::Condition checking FVector::Dist(Unit->GetActorLocation(), Target) < AcceptanceRadius with a simulation-time timeout). [1] (https://dev.epicgames.com/documentation/unreal-engine/automation-driver-in-unreal-engine)

3. Where an AI Agent Fits Best in This Stack

With a fast, deterministic test layer underneath, your AI agent shifts from being a slow "mouse clicker" to a high-level test orchestrator and strategist:
• Scenario & edge-case generation: The agent generates test cases (e.g., "select 20 units while camera is zoomed out and edge-panning diagonally, then issue a move order across a navmesh bottleneck") as parameterized JSON or Spec test configs.
• High-level command loop (for gameplay/balance playtesting): If you want an LLM agent to actually play the RTS end-to-end, give it semantic tools like move_camera_to(world_xy), box_select_screen_rect(x1, y1, x2, y2), and right_click_world(world_xy) that translate into IAutomationDriver mouse actions under the hood. You still exercise the real mouse/camera pipeline, but at ~100x the speed and reliability of screen scraping.
If you'd like concrete code snippets to wire this up, let me know:
• Your input setup (Enhanced Input Actions, standard PlayerController mouse events, or CommonUI/UMG)
• How your selection works (HUD GetActorsInSelectionRectangle, world-space box trace, or screen projection)
• Preferred test language (C++ Automation Specs or Blueprint Functional Tests)

> how is this implemented for the bevy game engine?

In Bevy, this architecture maps directly onto Bevy’s ECS World, Bevy Remote Protocol (BRP), and headless App integration tests. Because Bevy separates simulation data (Components and Resources) from rendering, it is actually much cleaner to test without screen scraping than Unreal.

1. Live Agent Control via Bevy Remote Protocol (BRP) & MCP

Instead of screen scraping a running window, attach Bevy’s built-in RemotePlugin alongside community MCP tooling like bevy_brp (bevy_brp_mcp + BrpExtrasPlugin): [1] (https://github.com/natepiano/bevy_brp), [2] (https://mcpservers.org/servers/natepiano/bevy_brp_mcp), [3] (https://lobehub.com/nl/mcp/natepiano-bevy_brp_mcp)
• Zero-latency ECS queries: Because components derive Reflect, an agent can query every unit's Transform, Health, Selected marker component, and the camera's Transform/Projection over JSON-RPC in milliseconds—no screenshot encoding needed. [1] (https://mcpservers.org/servers/natepiano/bevy_brp_mcp)
• Custom RPC methods for World-to-Screen: Register a custom BRP method (e.g., rts/world_to_viewport) that calls Camera::world_to_viewport(&GlobalTransform, world_pos) inside Bevy and returns exact logical window coordinates (x, y) to the agent. [1] (https://docs.rs/bevy_brp_extras)
• Input injection over BRP: Use BrpExtrasPlugin (or custom BRP methods that emit Bevy input messages) to send scroll wheel events (brp_extras/scroll_mouse), key presses, and cursor/mouse button events directly into the running app, reserving screenshot capture only for occasional visual checks. [1] (https://lib.rs/crates/bevy_brp_mcp), [2] (https://mcpservers.org/servers/natepiano/bevy_brp_mcp)

2. Deterministic Rust Integration Tests (app.update())

For CI and fast regression tests—especially for RTS marquee box-selection, unit pathing, and camera edge-panning—write headless ECS integration tests in Rust (following patterns from Bevy's how_to_test_apps.rs and tools like Bevy-integration-testing-toolkit): [1] (https://github.com/bevyengine/bevy/blob/main/tests/how_to_test_apps.rs), [2] (https://github.com/haihala/Bevy-integration-testing-toolkit)
• Drive the loop manually with app.update(): Instead of calling .run(), instantiate App::new() with MinimalPlugins (plus InputPlugin, WindowPlugin, TransformPlugin, and your RTS plugins). Calling app.update() advances the ECS schedule one deterministic tick at a time. [1] (https://taintedcoders.com/bevy/how-to/headless-mode), [2] (https://chadnauseam.com/coding/gamedev/automated-testing-in-bevy/), [3] (https://github.com/bevyengine/bevy/blob/main/tests/how_to_test_apps.rs)
• Keep Window & Camera math working headless: Even without a GPU render pipeline, spawn a dummy Window entity with a fixed resolution (e.g., 1280.0 x 720.0) and a Camera3d / Camera2d with Projection. Bevy's Camera::world_to_viewport and Camera::viewport_to_world work purely off GlobalTransform, Projection, and viewport size—no GPU required.
• Inject mouse & camera inputs cleanly:
	• Cursor position: Set the dummy Window's physical/logical cursor position (window.set_cursor_position(...)) and write CursorMoved events so edge-panning systems see the cursor at (1.0, 360.0).
	• Mouse buttons & wheel: Write MouseButtonInput (ButtonState::Pressed / Released) or mutate ResMut<ButtonInput<MouseButton>> directly, and write MouseWheel events to test zoom.
	• Picking (bevy_picking): If your RTS uses Bevy's built-in PointerInput / bevy_picking pipeline, write PointerInput events (Move, Press, Release) directly at the projected viewport coordinates to exercise your exact click and drag-box observers end-to-end. [1] (https://bevy-cheatbook.github.io/input/mouse.html)

3. Example RTS Test Flow in Bevy

1. Setup: Spawn a Window (1280x720), an RTS Camera3d at a known Transform, and two Unit entities at known world positions; call app.update() once so GlobalTransform and ComputedCameraValues propagate.
2. Camera pan check: Move cursor to the left edge (2.0, 360.0), step app.update() for 30 fixed-timestep ticks (TimeUpdateStrategy::ManualDuration), and assert camera_transform.translation.x < initial_x.
3. Marquee box-select & move: Query camera.world_to_viewport() for both units, construct a screen rectangle around those coordinates, write CursorMoved + MouseButtonInput::Pressed(Left) -> drag CursorMoved -> MouseButtonInput::Released(Left), step app.update(), and assert both entities now carry your Selected component. Finally, project a ground destination to screen space, send a right-click, step N ticks, and assert the units' Transform reached the target radius.
If you'd like a tailored Rust test harness or BRP setup, let me know:
• Your Bevy version (e.g., 0.15, 0.16, or 0.17+)
• How you handle RTS input & selection (ButtonInput<MouseButton> + raycasts, bevy_picking observers, or a third-party crate like leafwing-input-manager)
• Your primary goal (fast cargo test CI suites, or connecting an external LLM agent via BRP/MCP)

> how would this actually validate mouse pointer selections in a complex scene without screen scraping?

Without screen scraping, you validate mouse selection in a complex scene by letting your actual gameplay picking/projection code run against the real scene geometry, and then inspecting the resulting ECS/engine state (rather than pixels).
The key insight is that in both Unreal and Bevy, mouse selection isn't magic performed on the final rendered RGB image—it is math run against colliders, transforms, and camera matrices. You can execute and validate that exact math deterministically.

1. How Complex Scene Selection Works Under the Hood (And How to Validate It)

In a messy 3D RTS scene—with overlapping units, uneven terrain, hills occluding units, and HUD panels blocking clicks—validation breaks down into four concrete checks:

A. Occlusion & Line-of-Sight Validation (Hills, Buildings, Overlapping Units)

If a tank is behind a cliff or overlapping a friendly soldier, projecting its center to (X, Y) tells you where to aim the virtual cursor, not whether the click should succeed.
• Run the real raycast / picking pipeline: Inject a real mouse click at the projected (X, Y) coordinate so your actual Camera::viewport_to_world raycast (or bevy_picking / Unreal GetHitResultUnderCursor) fires into the physics/collision world.
• Assert the winner:
	• Positive test: Aim at the visible turret of Tank A (partially behind a wall) -> assert Selected is added to Tank A, not the wall.
	• Negative/occlusion test: Aim at Tank B completely hidden behind a mountain -> assert Tank B does not get Selected (the raycast hits terrain first).
	• Overlap priority test: Spawn two units along the same camera ray -> click the shared screen point -> assert the closer unit (or higher-priority unit class) wins selection.

B. UI Blocking (Click-Through Prevention)

In an RTS, clicking a unit underneath the minimap or command card must trigger the UI button, not select the unit behind it.
• Spawn the real HUD/UI layout in your test world (even headless, UI layout nodes compute their ComputedNode / Slate FGeometry rectangles).
• Inject a click at a unit's projected screen coordinate that happens to fall behind a HUD panel, and assert:
	1. The UI interaction fired (or PointerHits / Slate consumed the event).
	2. The unit behind the HUD did not gain the Selected component.

C. Multi-Unit Marquee Box-Selection on Uneven Terrain

Box-selecting on a sloped hill often breaks naive implementations because ground projection vs. screen-space projection disagree.
• Project all unit bounding volumes (or origins) to viewport coordinates using the active camera.
• Simulate a real drag gesture (Press at (x1, y1) -> Move -> Release at (x2, y2)).
• Assert set equality on ECS state: Query all entities with With<Selected> and verify the exact set of entity IDs matches the expected units inside the frustum/rectangle—catching bugs where elevated units or edge-straddling units are dropped.

D. Mesh / Collider Alignment Sanity Check (The One Place Geometry Can Drift)

The only bug pure raycast/ECS validation can miss is if an artist offset a visual mesh 5 meters away from its physics collider or Transform.
• Automated AABB vs. Collider check (no rendering needed): Run a fast automated audit across all unit prefabs/scenes comparing the Aabb (visual mesh bounds) against the Collider bounds. If their centers or extents diverge beyond a threshold, fail the test immediately.

2. Concrete Example: Validating an Occluded & Overlapping Scene in Bevy

Here is how a single headless Rust test validates complex selection without rendering a single frame:
1. Build the complex scene in World:
	• Spawn a terrain heightmap/mesh collider (e.g., via avian3d or bevy_rapier3d) with a hill in the middle.
	• Spawn UnitA in front of the hill, UnitB behind the hill (occluded from the camera's angle), and UnitC underneath the bottom-left HUD panel.
2. Step app.update() once so transforms, spatial acceleration structures (BVH), and UI layout rectangles update.
3. Ask the camera where each unit projects:
	• pos_a = camera.world_to_viewport(cam_gt, unit_a_pos)
	• pos_b = camera.world_to_viewport(cam_gt, unit_b_pos)
	• pos_c = camera.world_to_viewport(cam_gt, unit_c_pos)
4. Fire real pointer clicks at all three coordinates (PointerInput / MouseButtonInput) and step app.update():
	• Click pos_a -> assert!(world.get::<Selected>(unit_a).is_some())
	• Click pos_b -> assert!(world.get::<Selected>(unit_b).is_none()) (proves hill occlusion works)
	• Click pos_c -> assert!(world.get::<Selected>(unit_c).is_none()) (proves HUD blocks click-through)

3. When You Do Need Pixels (Tiny, Targeted GPU Smoke Tests)

If you use GPU-based color-ID picking (rendering entity IDs into an offscreen texture) or custom vertex shaders that displace units visually on the GPU, CPU colliders won't see that displacement.
• Even then, you don't use an LLM to scrape the screen. Instead, run a headless Vulkan/Metal/DX12 test (ScheduleRunnerPlugin with RenderPlugin) that reads back a 1x1 pixel from the picking buffer or compares a deterministic framebuffer hash.
Which picking mechanism does your game use (or plan to use)?
Physics/collider raycasts (avian3d, bevy_rapier3d, or Unreal collision channels)Mesh/bounds picking (bevy_picking mesh backend or Unreal GetActorsInSelectionRectangle)Screen-space / GPU picking (projected 2D circles/boxes or color-ID render pass)
I can show the exact headless setup to make that specific backend run cleanly in tests.
