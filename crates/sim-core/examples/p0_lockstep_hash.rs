//! Prints canonical lockstep parity fixture hashes as single-line JSON.

use sim_core::{
    run_canonical_scenario_headless,
    run_p0_lockstep_headless,
    CanonicalScenario,
    P0_LOCKSTEP_TARGET_TICK,
};

fn print_scenario(scenario: CanonicalScenario) {
    let res = run_canonical_scenario_headless(scenario);
    println!(
        "{{\"scenario\":\"{}\",\"ticks\":{},\"state_hash\":\"0x{:016x}\"}}",
        res.scenario.name(),
        res.ticks,
        res.state_hash
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut mode = "p0";
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--scenario" {
            if let Some(val) = args.get(i + 1) {
                mode = val.as_str();
                i += 2;
                continue;
            }
        }
        i += 1;
    }

    match mode {
        "p0" => {
            let hash = run_p0_lockstep_headless();
            println!(
                "{{\"scenario\":\"p0_canonical_lockstep\",\"ticks\":{},\"state_hash\":\"0x{:016x}\"}}",
                P0_LOCKSTEP_TARGET_TICK, hash
            );
        }
        "01_bootstrap_loop" => print_scenario(CanonicalScenario::S01BootstrapLoop),
        "02_depletion_and_farming" => print_scenario(CanonicalScenario::S02DepletionAndFarming),
        "all" => {
            print_scenario(CanonicalScenario::P0CanonicalLockstep);
            print_scenario(CanonicalScenario::S01BootstrapLoop);
            print_scenario(CanonicalScenario::S02DepletionAndFarming);
        }
        other => {
            eprintln!("unknown --scenario '{other}' (expected p0 | 01_bootstrap_loop | 02_depletion_and_farming | all)");
            std::process::exit(2);
        }
    }
}
