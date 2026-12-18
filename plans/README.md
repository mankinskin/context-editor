# Plan Tracks

Plans are grouped into parallel tracks. Track directories are named by scope,
not numbered. Plan numbering is local to each track and does not imply an
order between tracks.

- [Kernel](./kernel/README.md): the existing shared-kernel and target-application roadmap.
- [Interaction Testing](./interaction-testing/README.md): *(Gate A Scope Approved 2026-12-18 — Unimplemented; `IT-1a` & optional parallel `IT-0` ready to start)* parallel verification track for deterministic in-process, browser, and live-agent E2E interaction testing—built on a shared Rust testing API with a thin custom MCP adapter (`tools/context-test-mcp`) across kernel apps.
