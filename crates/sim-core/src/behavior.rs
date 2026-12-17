//! Staggered O(N) autonomous worker job AI and task state (`WorkerJobState`) (`P1.2`).

use std::collections::BTreeMap;

use serde::{
    Deserialize,
    Serialize,
};
use world_geo::fixed_math::FIXED_SCALE;
use world_geo::WorldPos;

use crate::archetype::ItemKind;
use crate::contracts::ContractId;
use crate::entity::SimEntityId;

/// Interaction & work reach in fixed-point units (`2.8 m`).
pub const INTERACT_RANGE_FP: i64 = (28 * FIXED_SCALE) / 10;

/// Squared interaction reach (`2.8 m`).
pub const INTERACT_RANGE_SQ: u128 = (INTERACT_RANGE_FP as u128) * (INTERACT_RANGE_FP as u128);

/// Nearby ground-pile search radius for hand-crafting (`2.5 m`).
pub const HAND_CRAFT_PILE_RANGE_FP: i64 = (25 * FIXED_SCALE) / 10;

/// Squared hand-craft pile range (`2.5 m`).
pub const HAND_CRAFT_PILE_RANGE_SQ: u128 =
    (HAND_CRAFT_PILE_RANGE_FP as u128) * (HAND_CRAFT_PILE_RANGE_FP as u128);

/// Handcart trailing distance behind hitched worker (`1.2 m`).
pub const CART_TRAIL_DIST_FP: i64 = (12 * FIXED_SCALE) / 10;

/// Current task phase for an autonomous or order-assigned worker unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkerTask {
    #[default]
    Idle,
    MovingToPickup {
        source: SimEntityId,
        item: ItemKind,
        qty: u32,
        dest: Option<SimEntityId>,
        contract_id: Option<ContractId>,
    },
    MovingToDeliver {
        dest: SimEntityId,
        item: ItemKind,
        qty: u32,
        contract_id: Option<ContractId>,
    },
    WorkingSite {
        site_id: SimEntityId,
        contract_id: Option<ContractId>,
    },
    HarvestingNode {
        node_id: SimEntityId,
        progress_ticks: u32,
        auto_haul: bool,
        contract_id: Option<ContractId>,
    },
    OperatingBuilding {
        building_id: SimEntityId,
        contract_id: Option<ContractId>,
    },
    HitchingCart {
        cart_id: SimEntityId,
    },
    RepairingAtWorkbench {
        workbench_id: SimEntityId,
    },
}

/// Per-worker job tracking state stored on `SimWorld`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerJobState {
    pub task: WorkerTask,
    pub last_assigned_tick: u64,
}

pub type WorkerJobTable = BTreeMap<SimEntityId, WorkerJobState>;

/// Integer horizontal `(X, Z)` squared distance between two [`WorldPos`] values.
#[inline]
pub fn dist_sq_xz(a: WorldPos, b: WorldPos) -> u128 {
    let dx = (a.x - b.x).unsigned_abs() as u128;
    let dz = (a.z - b.z).unsigned_abs() as u128;
    dx * dx + dz * dz
}

/// Deterministic FNV-1a mix over [`WorkerJobTable`] in sorted [`SimEntityId`] order.
pub fn hash_worker_jobs(jobs: &WorkerJobTable, mut mix: impl FnMut(&[u8])) {
    let mix_eid = |mix: &mut dyn FnMut(&[u8]), id: SimEntityId| {
        mix(&id.index.to_le_bytes());
        mix(&id.generation.to_le_bytes());
    };
    let mix_opt_eid = |mix: &mut dyn FnMut(&[u8]), opt: Option<SimEntityId>| match opt {
        None => mix(&[0]),
        Some(id) => {
            mix(&[1]);
            mix(&id.index.to_le_bytes());
            mix(&id.generation.to_le_bytes());
        }
    };
    let mix_opt_cid = |mix: &mut dyn FnMut(&[u8]), opt: Option<ContractId>| match opt {
        None => mix(&[0]),
        Some(cid) => {
            mix(&[1]);
            mix(&cid.0.to_le_bytes());
        }
    };

    mix(&(jobs.len() as u32).to_le_bytes());
    for (&wid, state) in jobs {
        mix_eid(&mut mix, wid);
        mix(&state.last_assigned_tick.to_le_bytes());
        match state.task {
            WorkerTask::Idle => mix(&[0]),
            WorkerTask::MovingToPickup {
                source,
                item,
                qty,
                dest,
                contract_id,
            } => {
                mix(&[1]);
                mix_eid(&mut mix, source);
                mix(&item.as_u16().to_le_bytes());
                mix(&qty.to_le_bytes());
                mix_opt_eid(&mut mix, dest);
                mix_opt_cid(&mut mix, contract_id);
            }
            WorkerTask::MovingToDeliver {
                dest,
                item,
                qty,
                contract_id,
            } => {
                mix(&[2]);
                mix_eid(&mut mix, dest);
                mix(&item.as_u16().to_le_bytes());
                mix(&qty.to_le_bytes());
                mix_opt_cid(&mut mix, contract_id);
            }
            WorkerTask::WorkingSite {
                site_id,
                contract_id,
            } => {
                mix(&[3]);
                mix_eid(&mut mix, site_id);
                mix_opt_cid(&mut mix, contract_id);
            }
            WorkerTask::HarvestingNode {
                node_id,
                progress_ticks,
                auto_haul,
                contract_id,
            } => {
                mix(&[4]);
                mix_eid(&mut mix, node_id);
                mix(&progress_ticks.to_le_bytes());
                mix(&[auto_haul as u8]);
                mix_opt_cid(&mut mix, contract_id);
            }
            WorkerTask::OperatingBuilding {
                building_id,
                contract_id,
            } => {
                mix(&[5]);
                mix_eid(&mut mix, building_id);
                mix_opt_cid(&mut mix, contract_id);
            }
            WorkerTask::HitchingCart { cart_id } => {
                mix(&[6]);
                mix_eid(&mut mix, cart_id);
            }
            WorkerTask::RepairingAtWorkbench { workbench_id } => {
                mix(&[7]);
                mix_eid(&mut mix, workbench_id);
            }
        }
    }
}
