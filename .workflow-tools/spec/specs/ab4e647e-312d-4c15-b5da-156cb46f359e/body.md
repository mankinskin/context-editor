# crates/kernel-introspect — Derive Inspectable & Registry

## Behavioral Contract
- Provides `#[derive(Inspectable)]` and `#[derive(InspectEnum)]` (via `crates/kernel-introspect-macros`) requiring doc-comment tooltips on exposed fields.
- `InspectableRegistry` drives `ui-shell::PropertyGrid` and `HintBar` descriptions across apps without hand-coded snapshot structs.

## Verification
- `cargo test -p kernel-introspect`
