//! Deterministic lockstep commands and command log.

use glam::Vec3;
use serde::{
    Deserialize,
    Serialize,
};

use crate::entity::SimEntityId;

/// Faction identifier (`0` = neutral/environment, `1+` = player/AI factions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FactionId(pub u16);

/// Data-driven entity archetype identifier (covers both mobile units and stationary structures).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ArchetypeId(pub u32);

/// Built-in R0 placeholder archetype IDs (replaced by declarative RON/JSON theme packs in R4).
impl ArchetypeId {
    pub const WORKER_UNIT: Self = Self(1);
    pub const COMMAND_UNIT: Self = Self(2);
    pub const STRUCTURE_STOCKPILE: Self = Self(100);
    pub const STRUCTURE_HOUSE: Self = Self(101);
}

/// Player, AI, or editor command submitted to [`crate::SimWorld`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SimCommand {
    /// Order one or more mobile units to move freely to a continuous world-space target.
    MoveUnits {
        entity_ids: Vec<SimEntityId>,
        target: Vec3,
    },
    /// Place a stationary structure freely or snapped to an optional grid size (in meters).
    PlaceStructure {
        archetype_id: ArchetypeId,
        pos: Vec3,
        yaw: f32,
        snap_grid: Option<f32>,
    },
    /// Spawn a mobile unit or stationary structure directly (scenario setup / editor debug).
    SpawnEntity {
        archetype_id: ArchetypeId,
        pos: Vec3,
        yaw: f32,
        is_stationary: bool,
        max_speed: f32,
        radius: f32,
    },
    /// Jump the calendar clock (editor scrubber / debug command).
    SetClock {
        time_of_day: Option<f32>,
        day_of_year: Option<u32>,
    },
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
