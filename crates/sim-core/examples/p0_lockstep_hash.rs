//! Prints the canonical `P0` lockstep parity fixture hash as single-line JSON.

use sim_core::{
    run_p0_lockstep_headless,
    P0_LOCKSTEP_TARGET_TICK,
};

fn main() {
    let hash = run_p0_lockstep_headless();
    println!(
        "{{\"scenario\":\"p0_canonical_lockstep\",\"ticks\":{},\"state_hash\":\"0x{:016x}\"}}",
        P0_LOCKSTEP_TARGET_TICK, hash
    );
}
