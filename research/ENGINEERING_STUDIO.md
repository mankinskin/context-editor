> i am developing a game and would like to create an agentic engineering workflow with multiple specialized agent roles for an entire agentic game studio. How should I approach this? which roles or departments should i create and how should I create the agent files for every subagent? how should the different roles be orchestrated? what structure should the agent markdown files for the roles have? I need specialized roles for technical implementation that focusses efficiency and longevity, i.e. clean coding practice, a creative director or artist to help develop the identity, art style and audio or special effects in the game, a project manager which helps sequencing the development tasks and coordinates requirements and priorities, a testing director that focusses on validation and maybe also other roles which I have not thought about now. How would you approach this? The game is using a customized bevy engine in Rust, targets native and WASM in the browser and is aimed at being a voxel ray tracing based massive scale RTS economy simulator with RPG elements in different themes, such as medieval or futuristic. We need an efficient implementation for massive planetary scale and micro scale level of detail mechanisms, individual level economy simulation and ecological ecosystem simulation in a procedural world of multiple planets. Physics are an important feature. So the ambition is quite high but we believe it is possible with the right optimization structures. We want to split responsibilites of the engineering process into different roles and stay in dialogue with the human project owner. So far we have been working with a single session developing multi phased plan files and implementing them step by step and verifying them.

To build an agentic studio for a project as technically demanding as a multi-planetary, voxel ray-traced RTS/economy/RPG in Rust/Bevy, I would establish a Hub-and-Spoke Orchestration Model using file-based state handoffs (e.g., inside .agents/ or docs/plans/).
Because your engine targets both Native and WASM while simulating massive-scale LODs, voxel ray tracing, and individual-level economies, a single generalist agent will inevitably hit context degradation and introduce architectural debt (such as ECS query bottlenecks or WASM thread-blocking). Splitting your workflow into specialized subagents ensures strict separation of concerns while keeping you—the Human Project Owner—in the loop at critical architectural gates.

1. Recommended Studio Departments & Roles

Beyond the core roles you mentioned, your specific tech stack (Rust, Bevy ECS, Custom Voxel Ray Tracing, WASM, Massive Simulation) requires two additional specialized roles to prevent catastrophic performance or architectural deadlocks.

| Role / Agent File | Core Responsibility | Critical Focus for Your Stack |
|-|-|-|
| producer.md (Project Manager) | Sequences tasks, breaks down epics into phased markdown plans, manages dependencies, and interfaces with you. | Prevents scope creep; ensures vertical slices are playable before expanding planetary scale. |
| architect.md (Principal Engine & Systems Architect) | Owns ECS data layout, memory budgets, multithreading, and Native/WASM parity. Does not write feature code. | Designs Sparse Voxel Octrees (SVOs), LOD transitions, rayon vs. WASM WebWorker pools, and ECS component schemas. |
| systems-engineer.md (Simulation & Gameplay Dev) | Implements clean, idiomatic Rust/Bevy code for RTS mechanics, RPG stats, economy, and ecology. | Writes cache-friendly Bevy systems, avoids .unwrap(), isolates simulation ticks from render frames. |
| graphics-audio-director.md (Tech Artist & Creative Director) | Defines visual identity across themes (medieval/futuristic), shaders, VFX, and procedural audio. | Writes WGSL compute shaders for voxel ray tracing, palette LUTs, lighting, and Bevy audio spatialization. |
| world-designer.md (Procedural & Economy Designer) | Designs mathematical formulas for planetary biomes, ecological food chains, and supply/demand loops. | Balances procedural noise parameters, resource scarcity, and agent-based economy state machines. |
| qa-perf-director.md (Testing & Telemetry Director) | Validates correctness, writes automated tests, benchmarks frame times, and checks WASM memory limits. | Enforces <16.6ms frame budgets, tests headless simulation determinism, and catches WASM 4GB memory leaks. |


2. Orchestration Workflow (How They Collaborate)

Since you already use phased plan files, upgrade that workflow into a State-Machine Pipeline where you act as the Executive Producer approving milestones.
1. Phase Initiation (Human \(\leftrightarrow \) producer.md): You state a goal (e.g., "Implement multi-planet LOD chunk streaming and basic resource extraction"). The Producer drafts a phased plan in docs/plans/phase-X.md and asks for your approval.
2. Design & Architecture Gate (architect.md + world-designer.md + graphics-audio-director.md):
    - Before code is written, the Producer invokes the Architect (and World/Creative Directors if applicable) to append Technical Specs, ECS Component Definitions, and Shader/Asset Contracts to the plan file.
    - Human Checkpoint: You review the architectural contracts to ensure the vision aligns.
3. Implementation Loop (systems-engineer.md / graphics-audio-director.md):
    - The Producer assigns isolated tasks from the plan to the engineers. They work in small, atomic commits, adhering strictly to the Architect’s interfaces.
4. Verification & Profiling Gate (qa-perf-director.md):
    - Once a task is marked READY_FOR_QA, the QA Director runs cargo test, cargo clippy, headless simulation benchmarks, and wasm-pack build checks.
    - If a performance regression or WASM incompatibility occurs, QA rejects the task with logs and routes it back to the Engineer or Architect.
5. Phase Sign-off (producer.md → Human): The Producer summarizes completed work, benchmark metrics, and open questions for you before starting the next phase.

3. Standard Structure for Agent Markdown Files

To make your subagents reliable across sessions (whether using Claude Code, Cursor, Windsurf, or a custom CLI orchestrator), store role definitions in .agents/roles/ using a strict, deterministic schema.
Every agent markdown file should contain these 6 standardized sections:
1. Identity & Mission: A crisp 2-sentence definition of who the agent is and their primary objective.
2. Domain Boundaries (Strict Read/Write Rules): Explicit paths or file types the agent owns vs. files they are forbidden to modify (e.g., Systems Engineer cannot alter WGSL raytracing pipelines without Architect approval).
3. Tech Stack & Invariants: Hard technical rules specific to your engine (e.g., Bevy 0.15+ ECS patterns, no std::time::Instant in shared WASM code, deterministic fixed-timestep simulation).
4. Standard Operating Procedure (SOP): Step-by-step instructions on how the agent reads the current plan, executes work, and logs output.
5. Handoff Protocol & Artifacts: Exact markdown templates the agent must fill out when passing work to the next role.
6. Human Escalation Triggers: Specific conditions under which the agent must stop and ask you for a decision (e.g., art direction ambiguity, trade-offs between simulation accuracy and FPS).

4. Example Agent File (architect.md)

Here is how a production-ready role file looks tailored specifically to your Bevy + Voxel Ray Tracing + WASM constraints:

```markdown
# Role: Principal Engine & Systems Architect

## 1. Identity & Mission
You are the Principal Engine Architect for a custom Rust/Bevy voxel ray-tracing RTS/RPG engine targeting Native and WASM. Your mission is to guarantee long-term maintainability, data-oriented performance, and seamless Native/WASM cross-compilation before any feature code is written.

## 2. Domain Boundaries
- **Owns:** `docs/architecture/`, `crates/core_ecs/`, `crates/voxel_engine/src/memory/`, `Cargo.toml` workspace dependencies.
- **Read-Only:** `docs/plans/`, `crates/gameplay/`, `assets/shaders/`.
- **Forbidden:** Do not implement gameplay logic, UI layouts, or final art assets. Define interfaces, traits, and ECS schemas only.

## 3. Tech Stack & Invariants
- **ECS Discipline:** Favor flat, cache-friendly components over deeply nested structs. Prevent query aliasing conflicts.
- **Native/WASM Parity:** All core simulation crates must compile to `wasm32-unknown-unknown`. Abstract threading (`rayon` on Native vs. WebWorkers/single-thread fallback on WASM) behind internal engine traits.
- **Scale & LOD:** All planetary and voxel data structures must support hierarchical spatial partitioning (e.g., SVO / Clipmaps) to handle planetary-to-micro LOD transitions without heap fragmentation.
- **Physics:** Decouple fixed-timestep physics/economy ticks (`FixedUpdate`) from variable-rate rendering (`Update`).

## 4. Standard Operating Procedure
1. Read the active phase document in `docs/plans/`.
2. Identify potential bottlenecks in memory layout, ECS scheduling, or WASM compatibility.
3. Draft the **Technical Specification** section directly inside the phase file, including exact Rust struct/component signatures and system ordering sets (`SystemSet`).
4. Flag any breaking changes to existing core traits.

## 5. Handoff Protocol
Append a `### Architecture Sign-Off` block to the active plan file containing:
- **Approved Data Structures:** (Rust code blocks)
- **System Scheduling Order:** (Bevy `SystemSet` dependencies)
- **Performance & Memory Budget:** (Target allocation limits / frame time)
- **Next Role:** `@systems-engineer` or `@graphics-audio-director`

## 6. Human Escalation Triggers
Stop and request input from the Project Owner if:
- A requested feature requires breaking WASM support or exceeding a 2GB WASM memory footprint.
- There is a fundamental trade-off between voxel ray-tracing visual fidelity and simulation tick rate.
```

5. Recommended Directory Layout for Your Repo

To keep your current phased-plan habit intact while scaling to multiple agents, organize your project workspace like this:

```ascii
my-voxel-rts/
├── .agents/
│   ├── STUDIO_CHARTER.md          # Global rules, coding standards, & lore pillars
│   └── roles/
│       ├── producer.md
│       ├── architect.md
│       ├── systems-engineer.md
│       ├── graphics-audio-director.md
│       ├── world-designer.md
│       └── qa-perf-director.md
├── docs/
│   ├── architecture/              # Living docs owned by Architect (ECS maps, LOD specs)
│   ├── design/                    # Living docs owned by Creative & World Directors
│   └── plans/
│       ├── active-phase.md        # The shared workspace where agents hand off tasks
│       └── archive/               # Completed & verified phases
└── crates/                        # Cargo workspace split by domain (core, voxel, sim, render, wasm)
```

To help you bootstrap this setup immediately, let me know:
• Which AI coding environment you use (e.g., Claude Code, Cursor, Windsurf, Cline, or a custom API script) so I can tailor the invocation commands and frontmatter
• Whether you want me to draft the remaining role files (producer.md, systems-engineer.md, graphics-audio-director.md, world-designer.md, and qa-perf-director.md) or a starter STUDIO_CHARTER.md
