//! Profile-scoped native Saturn controls. This serde-only module is also compiled
//! by the desktop launcher, so UI settings and game behavior share one contract.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::{Read, Write}, path::Path};

pub const FILE: &str = "saturn-addons.json";
pub const SCHEMA: u32 = 1;
const MAX_BYTES: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SprintMode { #[default] Hold, Toggle, Always }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputDisplay { #[default] Both, Keyboard, Mouse }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrosshairStyle { #[default] Vanilla, Cross, Dot, Ring, Image }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReachMode { #[default] Crosshair, Nearby }
/// Who Killaura picks as its target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KillauraTargets { #[default] All, Players, Mobs }
/// How Killaura's aim reaches the server: a rotation carried only by the
/// attack packet (silent), or the player's own view turned in bounded steps
/// (smooth, what stricter servers expect to see).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AimMode { #[default] Silent, Smooth }
/// Which candidate Killaura swings at first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetSort { #[default] Distance, Health, Angle }
/// Where Tracers start: under the camera, or at the crosshair.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TracerStart { #[default] Camera, Crosshair }
/// How Xray shows ores: the world stripped to them, or the world with
/// boxes around them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XrayMode { #[default] Classic, Highlight }
/// How Flight moves: vanilla creative flight (the server has to allow it), or
/// a velocity override that lifts the body anywhere. A prediction anticheat
/// catches the override, so it is off in the strict preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlightMode { #[default] Vanilla, Velocity }
/// How NoFall removes fall damage: only in the client's own world (never sent
/// to a server), or a ground claim in the movement packets (works remotely,
/// the classic no-fall a ground check flags).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoFallMode { #[default] Client, Packet }
/// What Nuker breaks: every block in its box, or only ores.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NukerFilter { #[default] All, Ores }
/// Where Scaffold places: under the feet while walking over air, or a bridge
/// in front of the player while moving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaffoldMode { #[default] Under, Bridge }

/// Fractions of the space remaining after an overlay's size is subtracted.
/// Unlike fixed pixels, a bottom-right panel stays on-screen after a resize.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Position { pub x: f32, pub y: f32 }
impl Default for Position { fn default() -> Self { Self { x: 0.02, y: 0.04 } } }
impl Position {
    pub fn pixels(self, screen: [f32; 2], size: [f32; 2]) -> [f32; 2] {
        [finite(self.x, 0.0, 1.0, 0.02) * (screen[0] - size[0]).max(0.0),
         finite(self.y, 0.0, 1.0, 0.04) * (screen[1] - size[1]).max(0.0)]
    }
    fn normalize(&mut self) {
        self.x = finite(self.x, 0.0, 1.0, 0.02);
        self.y = finite(self.y, 0.0, 1.0, 0.04);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudConfig {
    pub fps: bool,
    pub cps: bool,
    pub coordinates: bool,
    pub ping: bool,
    pub armor: bool,
    pub effects: bool,
    pub totems: bool,
    pub keystrokes: bool,
    pub input_display: InputDisplay,
    pub stats_position: Position,
    pub keys_position: Position,
    pub armor_position: Position,
    pub effects_position: Position,
    pub scale: f32,
    pub opacity: f32,
}
impl Default for HudConfig {
    fn default() -> Self { Self {
        fps: false, cps: false, coordinates: false, ping: false, armor: false,
        effects: false, totems: false, keystrokes: false, input_display: InputDisplay::Both,
        stats_position: Position::default(), keys_position: Position { x: 0.02, y: 0.25 },
        armor_position: Position { x: 0.98, y: 0.75 },
        effects_position: Position { x: 0.98, y: 0.3 }, scale: 1.0, opacity: 0.65,
    } }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MinimapConfig {
    pub enabled: bool, pub size: u16, pub blocks_per_pixel: f32,
    pub rotate: bool, pub round: bool, pub position: Position,
}
impl Default for MinimapConfig {
    fn default() -> Self { Self { enabled: false, size: 96, blocks_per_pixel: 1.0,
        rotate: false, round: true, position: Position { x: 0.98, y: 0.04 } } }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crosshair {
    pub style: CrosshairStyle, pub size: f32, pub gap: f32, pub thickness: f32,
    pub color: [u8; 4], pub outline: bool, pub image: String,
}
impl Default for Crosshair {
    fn default() -> Self { Self { style: CrosshairStyle::Vanilla, size: 5.0, gap: 2.0,
        thickness: 1.0, color: [229, 232, 234, 255], outline: true, image: String::new() } }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReachConfig { pub enabled: bool, pub mode: ReachMode }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatConfig {
    pub timestamps: bool, pub auto_gg: bool, pub gg_message: String,
    /// Explicit server completion phrases; empty means no automatic chat.
    pub completion_phrases: Vec<String>,
    /// Saturn's chat treatment: compact lines, copyable messages, history.
    pub enhanced: bool,
}
impl Default for ChatConfig {
    fn default() -> Self { Self { timestamps: false, auto_gg: false,
        gg_message: "gg".into(), completion_phrases: Vec::new(), enhanced: true } }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KillSound {
    pub enabled: bool, pub event: String, pub volume: f32,
    /// Optional local Ogg/Vorbis file, decoded only when explicitly configured.
    pub file: String,
    /// A short client-side flourish on a kill, alongside the sound.
    pub effects: bool,
}
impl Default for KillSound {
    fn default() -> Self { Self { enabled: false, event: "entity.firework_rocket.blast".into(),
        volume: 0.5, file: String::new(), effects: true } }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Waypoint {
    pub name: String, pub world: String, pub dimension: String, pub position: [f64; 3],
    pub color: [u8; 3], pub enabled: bool,
}
impl Default for Waypoint {
    fn default() -> Self { Self { name: "Waypoint".into(), world: String::new(),
        dimension: "minecraft:overworld".into(), position: [0.0; 3],
        color: [157, 184, 195], enabled: true } }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaturnClientModules {
    pub enabled: bool,

    // Combat
    pub killaura: bool,
    pub triggerbot: bool,
    pub criticals: bool,
    pub auto_armor: bool,
    pub auto_totem: bool,
    pub fast_bow: bool,
    pub bow_aimbot: bool,
    pub reach_distance: f32,
    pub hitbox_display: bool,
    pub hitbox_mode: ReachMode,
    pub auto_weapon: bool,

    // Movement
    pub flight: bool,
    pub flight_speed: f32,
    pub flight_vertical: f32,
    pub flight_mode: FlightMode,
    pub speed: bool,
    pub speed_multiplier: f32,
    pub speed_ground_only: bool,
    pub auto_sprint: bool,
    pub no_fall: bool,
    pub nofall_mode: NoFallMode,
    pub jesus: bool,
    pub step: bool,
    pub step_height: f32,
    pub safe_walk: bool,
    pub fast_climb: bool,
    pub air_jump: bool,
    pub no_slow: bool,
    pub parkour: bool,
    pub auto_walk: bool,
    pub spider: bool,

    // Render
    pub fullbright: bool,
    pub xray: bool,
    pub freecam: bool,
    pub freecam_speed: f32,
    pub entity_esp: bool,
    pub chest_esp: bool,
    pub tracers: bool,
    pub item_esp: bool,
    pub no_weather: bool,
    pub breadcrumbs: bool,
    pub storage_esp: bool,

    // Player
    pub fast_break: bool,
    pub fast_break_multiplier: f32,
    pub fast_place: bool,
    pub auto_eat: bool,
    /// Auto Eat starts while the food bar is at or below this value.
    pub auto_eat_threshold: f32,
    pub auto_fish: bool,
    pub anti_hunger: bool,
    pub auto_tool: bool,
    pub auto_respawn: bool,
    /// Auto Drop throws the listed items away (or a sensible junk list when
    /// the list is empty), one click every `auto_drop_interval` seconds.
    pub auto_drop: bool,
    pub auto_drop_items: Vec<String>,
    pub auto_drop_interval: f32,

    // World & Utility
    pub scaffold: bool,
    pub scaffold_mode: ScaffoldMode,
    pub scaffold_delay: f32,
    pub scaffold_auto_select: bool,
    pub timer: bool,
    pub timer_speed: f32,
    pub nuker: bool,
    pub nuker_radius: f32,
    /// How many layers above and below the feet Nuker reaches.
    pub nuker_layers: f32,
    pub nuker_filter: NukerFilter,
    pub speed_mine: bool,

    // Customisation: module binds and the ESP colours.
    /// Toggle keys by module id (`killaura`, `flight`, …, the menu's ids): a
    /// key name as the key binds screen writes them (`key.keyboard.g`).
    pub keybinds: BTreeMap<String, String>,
    /// Entity ESP and tracer colour (`0xRRGGBB`).
    pub esp_color: u32,
    /// Player ESP and tracer colour (`0xRRGGBB`), distinct from mobs.
    pub player_color: u32,
    /// Storage/chest ESP colour (`0xRRGGBB`).
    pub storage_color: u32,
    /// Dropped-item ESP colour (`0xRRGGBB`).
    pub item_color: u32,
    /// Killaura's target choice, reach and attack rate.
    pub killaura_targets: KillauraTargets,
    pub killaura_range: f32,
    pub killaura_cps: f32,
    /// Silent rotations or a visibly turned camera, and how many degrees the
    /// smooth aim moves per tick.
    pub killaura_aim: AimMode,
    pub killaura_smooth: f32,
    /// Only hit what a ray can actually see, and vary the interval between
    /// swings instead of clicking on a fixed tick cycle.
    pub killaura_line_of_sight: bool,
    pub killaura_jitter: bool,
    /// Wait for the attack cooldown to be full before swinging: full damage
    /// and the cadence a person's clicks have.
    pub killaura_ready_only: bool,
    /// Distance, health or view angle decides who is hit first.
    pub killaura_sort: TargetSort,
    /// Triggerbot's target choice and attack rate.
    pub triggerbot_targets: KillauraTargets,
    pub triggerbot_cps: f32,
    /// Ticks Triggerbot waits after the crosshair covers a target.
    pub triggerbot_delay: f32,
    /// Vary Triggerbot's interval between clicks.
    pub triggerbot_jitter: bool,
    /// Tracers' width and how far the ESPs see.
    pub tracer_width: f32,
    pub esp_distance: f32,
    /// Where tracers start.
    pub tracer_start: TracerStart,
    /// Xray: the stripped world or the highlighted one, and the blocks it
    /// shows (empty: every ore).
    pub xray_mode: XrayMode,
    pub xray_ores: Vec<String>,
    /// Hitbox Expander: how much bigger the picked hitboxes get, in blocks.
    pub hitbox_expander: bool,
    pub hitbox_expand: f32,
    /// Auto Login: the last `/login <password>` per server address, sent on
    /// join (`login_passwords[address] = password`).
    pub auto_login: bool,
    pub login_passwords: BTreeMap<String, String>,
    /// Strict preset: switches the blatant movement modules off and clamps
    /// the rest to values a vanilla client could plausibly produce (reach 3,
    /// slow rotations, human click rates, no hitbox expansion). Saving the
    /// config re-applies it, so the UI cannot drift above it.
    pub legit_mode: bool,
}

pub type MeteorModules = SaturnClientModules;

impl Default for SaturnClientModules {
    fn default() -> Self {
        Self {
            enabled: false,
            killaura: false,
            triggerbot: false,
            criticals: false,
            auto_armor: false,
            auto_totem: false,
            fast_bow: false,
            bow_aimbot: false,
            reach_distance: 3.0,
            hitbox_display: false,
            hitbox_mode: ReachMode::Crosshair,
            auto_weapon: false,

            flight: false,
            flight_speed: 1.0,
            flight_vertical: 1.0,
            flight_mode: FlightMode::Vanilla,
            speed: false,
            speed_multiplier: 1.5,
            speed_ground_only: true,
            auto_sprint: true,
            no_fall: false,
            nofall_mode: NoFallMode::Client,
            jesus: false,
            step: false,
            step_height: 1.0,
            safe_walk: false,
            fast_climb: false,
            air_jump: false,
            no_slow: false,
            parkour: false,
            auto_walk: false,
            spider: false,

            fullbright: false,
            xray: false,
            freecam: false,
            freecam_speed: 1.0,
            entity_esp: false,
            chest_esp: false,
            tracers: false,
            item_esp: false,
            no_weather: false,
            breadcrumbs: false,
            storage_esp: false,

            fast_break: false,
            fast_break_multiplier: 2.0,
            fast_place: false,
            auto_eat: false,
            auto_eat_threshold: 18.0,
            auto_fish: false,
            anti_hunger: false,
            auto_tool: false,
            auto_respawn: false,
            auto_drop: false,
            auto_drop_items: Vec::new(),
            auto_drop_interval: 1.0,

            scaffold: false,
            scaffold_mode: ScaffoldMode::Under,
            scaffold_delay: 1.0,
            scaffold_auto_select: true,
            timer: false,
            timer_speed: 1.0,
            nuker: false,
            nuker_radius: 3.0,
            nuker_layers: 1.0,
            nuker_filter: NukerFilter::All,
            speed_mine: false,
            keybinds: BTreeMap::new(),
            esp_color: 0x00D2FF,
            player_color: 0xFF6B6B,
            storage_color: 0xB46DFF,
            item_color: 0x66FF66,
            killaura_targets: KillauraTargets::All,
            killaura_range: 3.0,
            killaura_cps: 10.0,
            killaura_aim: AimMode::Silent,
            killaura_smooth: 28.0,
            killaura_line_of_sight: true,
            killaura_jitter: true,
            killaura_ready_only: true,
            killaura_sort: TargetSort::Distance,
            triggerbot_targets: KillauraTargets::All,
            triggerbot_cps: 10.0,
            triggerbot_delay: 2.0,
            triggerbot_jitter: true,
            tracer_width: 1.5,
            esp_distance: 128.0,
            tracer_start: TracerStart::Camera,
            xray_mode: XrayMode::Classic,
            xray_ores: Vec::new(),
            hitbox_expander: false,
            hitbox_expand: 0.4,
            auto_login: false,
            login_passwords: BTreeMap::new(),
            legit_mode: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AddonConfig {
    pub schema: u32,
    pub ui_theme: bool, pub ui_motion: bool, pub ui_opacity: f32,
    pub fullbright: bool, pub xray: bool,
    pub freecam: bool, pub freecam_speed: f32,
    /// 0 is off; 1 is a full frame blend.
    pub motion_blur: f32,
    pub item_physics: bool,
    pub zoom: bool, pub zoom_key: String, pub zoom_factor: f32,
    pub zoom_smooth: bool, pub zoom_scroll: bool,
    pub sprint: SprintMode,
    pub hud: HudConfig, pub minimap: MinimapConfig, pub crosshair: Crosshair,
    pub reach: ReachConfig,
    /// Hitboxes outside reach are red; in reach and under the crosshair, green.
    pub hitbox_far: [u8; 4], pub hitbox_reach: [u8; 4],
    pub mouse_tweaks: bool, pub sort: bool, pub food_info: bool,
    pub short_fire: bool, pub short_shield: bool, pub shulker_preview: bool,
    pub chat: ChatConfig, pub kill_sound: KillSound,
    pub waypoints: Vec<Waypoint>,
    #[serde(alias = "meteor")]
    pub saturn_client: SaturnClientModules,
    /// Preserve newer/third-party root settings when the launcher saves.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}
impl Default for AddonConfig {
    fn default() -> Self { Self {
        schema: SCHEMA, ui_theme: true, ui_motion: true, ui_opacity: 0.65,
        fullbright: false, xray: false, freecam: false, freecam_speed: 1.0,
        motion_blur: 0.0, item_physics: false,
        zoom: false, zoom_key: "key.keyboard.c".into(), zoom_factor: 4.0,
        zoom_smooth: true, zoom_scroll: true, sprint: SprintMode::Hold,
        hud: HudConfig::default(), minimap: MinimapConfig::default(), crosshair: Crosshair::default(),
        reach: ReachConfig::default(), hitbox_far: [222, 74, 74, 190],
        hitbox_reach: [104, 214, 132, 190],
        mouse_tweaks: false, sort: false, food_info: false,
        short_fire: false, short_shield: false, shulker_preview: false,
        chat: ChatConfig::default(), kill_sound: KillSound::default(), waypoints: Vec::new(),
        saturn_client: SaturnClientModules::default(),
        extra: BTreeMap::new(),
    } }
}

fn finite(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() { value.clamp(min, max) } else { fallback }
}
fn text(value: &mut String, limit: usize) {
    *value = value.chars().filter(|c| !c.is_control()).take(limit).collect();
}
impl AddonConfig {
    pub fn normalize(&mut self) {
        self.ui_opacity = finite(self.ui_opacity, 0.15, 0.95, 0.65);
        self.freecam_speed = finite(self.freecam_speed, 0.25, 8.0, 1.0);
        self.motion_blur = finite(self.motion_blur, 0.0, 1.0, 0.0);
        self.zoom_factor = finite(self.zoom_factor, 2.0, 10.0, 4.0);
        if !self.zoom_key.starts_with("key.keyboard.") && !self.zoom_key.starts_with("key.mouse.") {
            self.zoom_key = "key.keyboard.c".into();
        }
        text(&mut self.zoom_key, 64);
        self.hud.scale = finite(self.hud.scale, 0.5, 2.0, 1.0);
        self.hud.opacity = finite(self.hud.opacity, 0.0, 1.0, 0.65);
        self.hud.stats_position.normalize(); self.hud.keys_position.normalize();
        self.hud.armor_position.normalize(); self.hud.effects_position.normalize();
        self.minimap.position.normalize(); self.minimap.size = self.minimap.size.clamp(64, 160);
        self.minimap.blocks_per_pixel = finite(self.minimap.blocks_per_pixel, 0.5, 4.0, 1.0);
        self.crosshair.size = finite(self.crosshair.size, 1.0, 16.0, 5.0);
        self.crosshair.gap = finite(self.crosshair.gap, 0.0, 12.0, 2.0);
        self.crosshair.thickness = finite(self.crosshair.thickness, 0.5, 4.0, 1.0);
        text(&mut self.crosshair.image, 1024);
        self.kill_sound.volume = finite(self.kill_sound.volume, 0.0, 1.0, 0.5);
        text(&mut self.kill_sound.event, 128); text(&mut self.kill_sound.file, 1024);
        text(&mut self.chat.gg_message, 100);
        if self.chat.gg_message.starts_with('/') || self.chat.gg_message.trim().is_empty() {
            self.chat.gg_message = "gg".into();
        }
        self.chat.completion_phrases.truncate(12);
        for phrase in &mut self.chat.completion_phrases { text(phrase, 120); }
        self.chat.completion_phrases.retain(|p| !p.trim().is_empty());
        self.waypoints.truncate(128);
        self.waypoints.retain(|w| w.position.iter().all(|v| v.is_finite() && v.abs() <= 30_000_000.0));
        for w in &mut self.waypoints {
            text(&mut w.name, 48); text(&mut w.world, 512); text(&mut w.dimension, 96);
        }
        self.saturn_client.reach_distance = finite(self.saturn_client.reach_distance, 3.0, 6.0, 3.0);
        self.saturn_client.killaura_range = finite(self.saturn_client.killaura_range, 2.0, 3.0, 3.0);
        self.saturn_client.killaura_cps = finite(self.saturn_client.killaura_cps, 1.0, 20.0, 10.0);
        self.saturn_client.killaura_smooth = finite(self.saturn_client.killaura_smooth, 5.0, 90.0, 28.0);
        self.saturn_client.triggerbot_delay = finite(self.saturn_client.triggerbot_delay, 0.0, 10.0, 2.0);
        self.saturn_client.hitbox_expand = finite(self.saturn_client.hitbox_expand, 0.0, 2.0, 0.4);
        self.saturn_client.triggerbot_cps = finite(self.saturn_client.triggerbot_cps, 1.0, 20.0, 10.0);
        self.saturn_client.tracer_width = finite(self.saturn_client.tracer_width, 0.5, 4.0, 1.5);
        self.saturn_client.esp_distance = finite(self.saturn_client.esp_distance, 16.0, 256.0, 128.0);
        self.saturn_client.flight_speed = finite(self.saturn_client.flight_speed, 0.5, 5.0, 1.0);
        self.saturn_client.flight_vertical = finite(self.saturn_client.flight_vertical, 0.25, 3.0, 1.0);
        self.saturn_client.speed_multiplier = finite(self.saturn_client.speed_multiplier, 1.0, 4.0, 1.5);
        self.saturn_client.freecam_speed = finite(self.saturn_client.freecam_speed, 0.25, 8.0, 1.0);
        self.saturn_client.step_height = finite(self.saturn_client.step_height, 1.0, 3.0, 1.0);
        self.saturn_client.timer_speed = finite(self.saturn_client.timer_speed, 0.2, 5.0, 1.0);
        self.saturn_client.nuker_radius = finite(self.saturn_client.nuker_radius, 1.0, 6.0, 3.0);
        self.saturn_client.nuker_layers = finite(self.saturn_client.nuker_layers, 0.0, 4.0, 1.0);
        self.saturn_client.auto_eat_threshold =
            finite(self.saturn_client.auto_eat_threshold, 0.0, 19.0, 18.0);
        self.saturn_client.fast_break_multiplier =
            finite(self.saturn_client.fast_break_multiplier, 1.0, 10.0, 2.0);
        self.saturn_client.scaffold_delay = finite(self.saturn_client.scaffold_delay, 0.0, 10.0, 1.0);
        self.saturn_client.auto_drop_interval =
            finite(self.saturn_client.auto_drop_interval, 0.25, 10.0, 1.0);
        self.saturn_client.auto_drop_items.truncate(64);
        for item in &mut self.saturn_client.auto_drop_items {
            text(item, 64);
        }
        self.saturn_client
            .auto_drop_items
            .retain(|item| !item.trim().is_empty());
        // The strict preset is a contract, not a suggestion: every save (the
        // game writes the file on each toggle) re-applies the clamps, so a
        // hand-edited config cannot smuggle a blatant value past it. The
        // blatant movement modules are switched off rather than tuned: any
        // server with a prediction check sees through them at any value.
        if self.saturn_client.legit_mode {
            let c = &mut self.saturn_client;
            c.reach_distance = 3.0;
            c.killaura_range = c.killaura_range.min(3.0);
            c.killaura_cps = c.killaura_cps.min(12.0);
            c.killaura_aim = AimMode::Smooth;
            c.killaura_line_of_sight = true;
            c.killaura_jitter = true;
            c.killaura_ready_only = true;
            c.triggerbot_cps = c.triggerbot_cps.min(12.0);
            c.triggerbot_delay = c.triggerbot_delay.max(2.0);
            c.triggerbot_jitter = true;
            c.hitbox_expander = false;
            c.flight = false;
            c.speed = false;
            c.speed_multiplier = 1.0;
            c.jesus = false;
            c.step = false;
            c.step_height = 1.0;
            c.spider = false;
            c.timer = false;
            c.timer_speed = 1.0;
            c.nuker = false;
            c.fast_place = false;
            c.fast_break_multiplier = 1.0;
            c.flight_mode = FlightMode::Vanilla;
            c.nofall_mode = NoFallMode::Client;
        }
        if self.saturn_client.enabled {
            self.fullbright = self.saturn_client.fullbright;
            self.xray = self.saturn_client.xray;
            self.freecam = self.saturn_client.freecam;
            self.freecam_speed = self.saturn_client.freecam_speed;
            self.reach.enabled = self.saturn_client.hitbox_display;
            self.reach.mode = self.saturn_client.hitbox_mode;
        }
    }
    pub fn sync_client(&mut self) {
        if self.saturn_client.enabled {
            self.fullbright = self.saturn_client.fullbright;
            self.xray = self.saturn_client.xray;
            self.freecam = self.saturn_client.freecam;
            self.freecam_speed = self.saturn_client.freecam_speed;
            self.reach.enabled = self.saturn_client.hitbox_display;
            self.reach.mode = self.saturn_client.hitbox_mode;
        }
    }
    #[inline]
    pub fn sync_meteor(&mut self) {
        self.sync_client();
    }
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_BYTES { return Err("Saturn add-on settings exceed 256 KiB".into()); }
        let mut cfg: Self = serde_json::from_slice(bytes).map_err(|e| format!("Invalid Saturn add-on settings: {e}"))?;
        if cfg.schema != SCHEMA { return Err(format!("Unsupported Saturn add-on settings version {}", cfg.schema)); }
        cfg.normalize();
        Ok(cfg)
    }
    pub fn load(dir: &Path) -> Result<Self, String> {
        let path = dir.join(FILE);
        reject_links(&path)?;
        let file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        Self::parse(&bytes)
    }
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        reject_links(dir)?;
        let path = dir.join(FILE);
        reject_links(&path)?;
        // A malformed/newer file must never be replaced by fallback defaults.
        if path.exists() { Self::load(dir)?; }
        let mut cfg = self.clone(); cfg.normalize();
        if cfg.schema != SCHEMA { return Err("Cannot write an unsupported add-on schema".into()); }
        let bytes = serde_json::to_vec_pretty(&cfg).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_BYTES { return Err("Saturn add-on settings exceed 256 KiB".into()); }
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let pending = dir.join(format!(".{FILE}.{}.{serial}.pending", std::process::id()));
        let result = (|| {
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&pending)?;
            file.write_all(&bytes)?; file.sync_all()?; drop(file);
            fs::rename(&pending, &path)
        })();
        if result.is_err() { let _ = fs::remove_file(&pending); }
        result.map_err(|e| format!("Cannot save {}: {e}", path.display()))
    }
}

pub fn reject_links(path: &Path) -> Result<(), String> {
    for part in path.ancestors() {
        let metadata = match fs::symlink_metadata(part) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("Cannot inspect {}: {e}", part.display())),
        };
        let mut linked = metadata.file_type().is_symlink();
        #[cfg(windows)] {
            use std::os::windows::fs::MetadataExt;
            linked |= metadata.file_attributes() & 0x400 != 0;
        }
        if linked { return Err(format!("Refusing a linked add-on path: {}", part.display())); }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_settings_keep_defaults_and_unknown_root_fields() {
        let cfg = AddonConfig::parse(br#"{"zoom":true,"vendor":{"x":4}}"#).unwrap();
        assert!(cfg.zoom && cfg.ui_theme); assert!(!cfg.fullbright);
        assert_eq!(cfg.zoom_factor, 4.0); assert_eq!(cfg.extra["vendor"]["x"], 4);
        assert_eq!(AddonConfig::parse(&serde_json::to_vec(&cfg).unwrap()).unwrap(), cfg);
    }
    #[test]
    fn out_of_range_values_and_chat_commands_are_normalized() {
        let cfg = AddonConfig::parse(br#"{"zoom_factor":100,"freecam_speed":99,"motion_blur":-4,"hud":{"scale":50},"chat":{"gg_message":"/op me"},"minimap":{"size":1}}"#).unwrap();
        assert_eq!(cfg.zoom_factor, 10.0); assert_eq!(cfg.freecam_speed, 8.0);
        assert_eq!(cfg.motion_blur, 0.0); assert_eq!(cfg.hud.scale, 2.0);
        assert_eq!(cfg.chat.gg_message, "gg"); assert_eq!(cfg.minimap.size, 64);
        assert!(AddonConfig::parse(br#"{"schema":99}"#).is_err());
    }
    #[test]
    fn oversized_malformed_settings_are_not_accepted() {
        assert!(AddonConfig::parse(&vec![b' '; MAX_BYTES as usize + 1]).is_err());
        assert!(AddonConfig::parse(b"not JSON").is_err());
    }
    #[test]
    fn overlay_positions_remain_within_small_screens() {
        assert_eq!(Position { x: 1.0, y: 1.0 }.pixels([100.0, 80.0], [30.0, 10.0]), [70.0, 70.0]);
        assert_eq!(Position { x: 1.0, y: 1.0 }.pixels([10.0, 10.0], [30.0, 20.0]), [0.0, 0.0]);
    }
    #[test]
    fn saves_are_profile_scoped_and_never_clobber_invalid_json() {
        let root = std::env::temp_dir().join(format!("saturn-addon-config-{}", std::process::id()));
        let a = root.join("a"); let b = root.join("b");
        let cfg = AddonConfig { zoom: true, ..Default::default() };
        cfg.save(&a).unwrap(); assert!(AddonConfig::load(&a).unwrap().zoom);
        assert!(!AddonConfig::load(&b).unwrap().zoom);
        fs::write(a.join(FILE), b"broken").unwrap();
        assert!(cfg.save(&a).is_err()); assert_eq!(fs::read(a.join(FILE)).unwrap(), b"broken");
        let _ = fs::remove_file(a.join(FILE)); let _ = fs::remove_dir(a); let _ = fs::remove_dir(root);
    }

    #[test]
    fn new_module_settings_are_normalized() {
        let cfg = AddonConfig::parse(
            br#"{"saturn_client":{"auto_eat_threshold":99,"fast_break_multiplier":-3,
            "nuker_layers":9,"scaffold_delay":-1,"auto_drop_interval":0,
            "auto_drop_items":["rotten_flesh","  ","minecraft:bone"],
            "flight_vertical":0,"flight_mode":"velocity","nofall_mode":"packet"}}"#,
        )
        .unwrap();
        let c = &cfg.saturn_client;
        assert_eq!(c.auto_eat_threshold, 19.0);
        assert_eq!(c.fast_break_multiplier, 1.0);
        assert_eq!(c.nuker_layers, 4.0);
        assert_eq!(c.scaffold_delay, 0.0);
        assert_eq!(c.auto_drop_interval, 0.25);
        assert_eq!(c.auto_drop_items, vec!["rotten_flesh", "minecraft:bone"]);
        assert_eq!(c.flight_vertical, 0.25);
        assert_eq!(c.flight_mode, FlightMode::Velocity);
        assert_eq!(c.nofall_mode, NoFallMode::Packet);
    }

    #[test]
    fn strict_preset_clamps_blatant_values_on_save() {
        let cfg = AddonConfig::parse(
            br#"{"saturn_client":{"legit_mode":true,"reach_distance":6.0,
            "killaura_cps":20.0,"killaura_range":3.0,"timer_speed":4.0,
            "speed_multiplier":4.0,"hitbox_expander":true,
            "flight_mode":"velocity","nofall_mode":"packet"}}"#,
        )
        .unwrap();
        let c = &cfg.saturn_client;
        assert_eq!(c.reach_distance, 3.0);
        assert_eq!(c.killaura_cps, 12.0);
        assert!(!c.timer && c.timer_speed == 1.0);
        assert!(!c.speed && c.speed_multiplier == 1.0);
        assert!(!c.flight && !c.jesus && !c.step && !c.spider && !c.nuker);
        assert!(!c.hitbox_expander);
        assert_eq!(c.flight_mode, FlightMode::Vanilla);
        assert_eq!(c.nofall_mode, NoFallMode::Client);
        assert_eq!(c.killaura_aim, AimMode::Smooth);
        assert!(c.killaura_line_of_sight && c.killaura_jitter);
    }
}
