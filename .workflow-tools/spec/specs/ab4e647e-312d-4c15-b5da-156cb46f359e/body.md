# crates/kernel-introspect — Derive Inspectable & Registry

## Behavioral Contract
- Provides `#[derive(Inspectable)]` and `#[derive(InspectEnum)]` (via `crates/kernel-introspect-derive`) requiring doc-comment tooltips on exposed fields.
- `InspectValue` (`crates/kernel-introspect/src/inspector.rs`) supports primitives including `i64` and `u64` (used for fixed-point `WorldPos`, ticks, and hashes).
- `InspectableRegistry` drives `ui-shell::PropertyGrid` and `HintBar` descriptions across apps without hand-coded snapshot structs.
- `register_standard_bevy_inspectors` (`crates/kernel-introspect/src/bevy_inspectors.rs`) provides shared `selected_transform` (default, zero render deps) and `selected_directional_light` (behind `feature = "bevy_light"`) adapters for all apps.

## Verification
- `cargo test -p kernel-introspect --all-features`
