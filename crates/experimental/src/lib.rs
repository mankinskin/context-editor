// Parked opt-in experimental ECS prototypes.
// None of the core crates (`ui-shell`, `voxel-svo`, `voxel-render`,
// `editor-tools`) or apps depend on this crate by default.

pub mod multiplayer;
pub mod render;
pub mod simulation;
pub mod splat;
pub mod svo;
pub mod ui;

pub use editor_tools;
pub use editor_tools as editor;
pub use ui_shell;
pub use voxel_render;
pub use voxel_render::gpu;
pub use voxel_svo;
pub use voxel_svo::{
    physics,
    world,
};

pub use world::{
    svo_lod,
    theme,
    world_gen,
};
pub use render::runtime_params;
pub use splat::particle_splat;
pub use multiplayer::{
    backend as multiplayer_backend,
    chars as multiplayer_chars,
    combat,
    latency_comp,
    net as multiplayer_net,
};
pub use editor::{
    advanced_tools,
    debug_overlay,
    sdf_cutting,
    ux as editor_ux,
};
pub use ui::{
    code_viewer,
    doc_editor,
    interaction,
    inventory,
    panel_interaction,
    skill,
    ticket_editor,
    world_panel,
};
pub use simulation::{
    character,
    context_graph,
    llm_integration,
};
