//! Movement cheat flags mirrored onto the motion body. The game syncs them
//! from `settings.addons.saturn_client` each tick onto the client body, the
//! server's prediction replay and its guest copies, so all three simulate the
//! same movement. Speed and reach live in attribute modifiers instead (the
//! game applies those); parkour maps onto the auto-jump option.
use crate::addon_config::SaturnClientModules;

#[derive(Clone, Copy, Debug)]
pub struct MotionCheats {
    pub flight: bool,
    /// Multiplier over the vanilla 0.05 flying speed.
    pub flight_speed: f32,
    /// Multiplier over the vertical flying speed (jump/shift).
    pub flight_vertical: f32,
    pub speed: bool,
    /// Multiplier over the movement speed attribute.
    pub speed_multiplier: f32,
    /// Only scale the speed while a block is underfoot.
    pub speed_ground_only: bool,
    pub auto_sprint: bool,
    pub no_fall: bool,
    pub jesus: bool,
    pub step: bool,
    pub step_height: f32,
    pub safe_walk: bool,
    pub fast_climb: bool,
    pub air_jump: bool,
    pub no_slow: bool,
    pub auto_walk: bool,
    pub spider: bool,
}

impl Default for MotionCheats {
    fn default() -> Self {
        Self {
            flight: false,
            flight_speed: 1.0,
            flight_vertical: 1.0,
            speed: false,
            speed_multiplier: 1.0,
            speed_ground_only: false,
            auto_sprint: false,
            no_fall: false,
            jesus: false,
            step: false,
            step_height: 1.0,
            safe_walk: false,
            fast_climb: false,
            air_jump: false,
            no_slow: false,
            auto_walk: false,
            spider: false,
        }
    }
}

impl MotionCheats {
    pub fn from_modules(modules: &SaturnClientModules) -> Self {
        if !modules.enabled {
            return Self::default();
        }
        Self {
            flight: modules.flight,
            flight_speed: modules.flight_speed,
            flight_vertical: modules.flight_vertical,
            speed: modules.speed,
            speed_multiplier: modules.speed_multiplier,
            speed_ground_only: modules.speed_ground_only,
            auto_sprint: modules.auto_sprint,
            no_fall: modules.no_fall,
            jesus: modules.jesus,
            step: modules.step,
            step_height: modules.step_height,
            safe_walk: modules.safe_walk,
            fast_climb: modules.fast_climb,
            air_jump: modules.air_jump,
            no_slow: modules.no_slow,
            auto_walk: modules.auto_walk,
            spider: modules.spider,
        }
    }
    pub fn any(self) -> bool {
        self.flight
            || self.speed
            || self.auto_sprint
            || self.no_fall
            || self.jesus
            || self.step
            || self.safe_walk
            || self.fast_climb
            || self.air_jump
            || self.no_slow
            || self.auto_walk
            || self.spider
    }
}