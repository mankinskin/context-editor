//! Zero-float deterministic lockstep commands and command log.

use serde::{
    Deserialize,
    Serialize,
};
use world_geo::{
    Bam16,
    TerrainEditOp,
    WorldPos,
};

use crate::entity::{
    AvatarStance,
    ControlMode,
    EntityFlags,
    SimEntityId,
};

/// Faction identifier (`0` = neutral/environment, `1+` = player/AI factions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FactionId(pub u16);

/// Data-driven entity archetype identifier (covers both mobile units and stationary structures).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ArchetypeId(pub u32);

/// Built-in R0/P0 placeholder archetype IDs (replaced by declarative RON/JSON theme packs in P1+).
impl ArchetypeId {
    pub const WORKER_UNIT: Self = Self(1);
    pub const COMMAND_UNIT: Self = Self(2);
    pub const STRUCTURE_STOCKPILE: Self = Self(100);
    pub const STRUCTURE_HOUSE: Self = Self(101);
}

/// Player, AI, or editor command submitted to [`crate::SimWorld`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimCommand {
    /// Order one or more mobile units to move freely to a continuous fixed-point world target.
    MoveUnits {
        entity_ids: Vec<SimEntityId>,
        target: WorldPos,
    },
    /// Place a stationary structure freely or snapped to an optional fixed-point grid size (`1/1024 m`).
    PlaceStructure {
        archetype_id: ArchetypeId,
        pos: WorldPos,
        yaw: Bam16,
        snap_grid_fp: Option<i64>,
    },
    /// Spawn a mobile unit, flora, fauna, ground pile, or stationary structure directly.
    SpawnEntity {
        archetype_id: ArchetypeId,
        pos: WorldPos,
        yaw: Bam16,
        flags: EntityFlags,
        max_speed_units_s: i32,
        radius_units: i32,
    },
    /// Jump the calendar clock (editor scrubber / debug command) using [`Bam16`] time of day.
    SetClock {
        time_of_day_bam: Option<Bam16>,
        day_of_year: Option<u32>,
    },
    /// Direct fixed-point protagonist control input (`ControlMode::Possessed`).
    DirectInput {
        entity_id: SimEntityId,
        move_dir_q15: [i16; 2],
        aim_yaw: Bam16,
        primary_act: bool,
        secondary_act: bool,
    },
    /// Switch an entity's control mode (`Autonomous | DirectSquad | Possessed`).
    SetControlMode {
        entity_id: SimEntityId,
        mode: ControlMode,
    },
    /// Set an entity's autonomous handoff stance when leaving `Possessed` mode.
    SetAvatarStance {
        entity_id: SimEntityId,
        stance: AvatarStance,
    },
    /// Apply a deterministic parametric terrain edit (logged & hashed into `SimWorld::state_hash()`).
    ApplyTerrainEdit(TerrainEditOp),
}

/// Command stamped with its deterministic execution tick, issuing faction, and tie-break sequence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StampedCommand {
    pub exec_tick: u64,
    pub faction: FactionId,
    pub sequence: u32,
    pub command: SimCommand,
}

/// Ordered log of stamped commands for deterministic lockstep execution and replay.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CommandLog {
    pending: Vec<StampedCommand>,
    next_sequence: u32,
}

impl CommandLog {
    pub fn push(
        &mut self,
        exec_tick: u64,
        faction: FactionId,
        command: SimCommand,
    ) {
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.wrapping_add(1);
        self.pending.push(StampedCommand {
            exec_tick,
            faction,
            sequence,
            command,
        });
    }

    /// Drain all commands scheduled at or before `tick`, sorted deterministically by
    /// `(exec_tick, faction, sequence)`.
    pub fn drain_due(
        &mut self,
        tick: u64,
    ) -> Vec<StampedCommand> {
        let mut due = Vec::new();
        let mut remaining = Vec::with_capacity(self.pending.len());
        for cmd in self.pending.drain(..) {
            if cmd.exec_tick <= tick {
                due.push(cmd);
            } else {
                remaining.push(cmd);
            }
        }
        self.pending = remaining;
        due.sort_by_key(|c| (c.exec_tick, c.faction, c.sequence));
        due
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}
