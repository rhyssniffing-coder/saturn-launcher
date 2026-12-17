//! The Saturn Client menu, wearing the desktop launcher's own look: cool
//! neutrals, Geist, the eclipse mark, the launcher's switches and cards, and
//! its motion tokens — over a drifting starfield. Only modules the engine
//! actually implements are listed; each flag maps straight to
//! `SaturnClientModules` and saves through `options.txt` like the old menu.
use super::{Game, Screen};
use saturn_client::addon_config::{SaturnClientModules, ReachMode, Waypoint};
use saturn_client::hud::HudBatch;
use saturn_client::ui_theme::{self, Face, Ui, color::with_alpha};
use saturn_client::items::ItemStack;
use saturn_client::Result;
use std::time::Instant;

// The launcher's palette (`saturn-launcher/src/ui/visuals.rs`), in HUD encoding.
const BACKGROUND: u32 = ui_theme::color::hex(0x131416, 255);
const RAIL: u32 = ui_theme::color::hex(0x0F1012, 255);
const SURFACE: u32 = ui_theme::color::hex(0x191B1E, 255);
const RAISED: u32 = ui_theme::color::hex(0x212327, 255);
const BORDER: u32 = ui_theme::color::hex(0x2D3034, 255);
const SELECTED: u32 = ui_theme::color::hex(0x292D33, 255);
const SILVER: u32 = ui_theme::color::hex(0xE5E8EA, 255);
const MUTED: u32 = ui_theme::color::hex(0x969CA3, 255);
const FAINT: u32 = ui_theme::color::hex(0x6C737C, 255);
const ACCENT: u32 = ui_theme::color::hex(0x9DB8C3, 255);
const SWITCH_ON: u32 = ui_theme::color::hex(0x2E7D4F, 255);
const SWITCH_ON_EDGE: u32 = ui_theme::color::hex(0x40A068, 255);
const SWITCH_OFF: u32 = ui_theme::color::hex(0x1F2125, 255);
const SWITCH_OFF_HOVER: u32 = ui_theme::color::hex(0x30343A, 255);
const DANGER: u32 = ui_theme::color::hex(0xE06C75, 255);
const WAYPOINT_CARD_H: f32 = 58.0;
const WAYPOINT_ROW: f32 = 66.0;
const WAYPOINT_BTN_W: f32 = 24.0;
const WAYPOINT_BTN_H: f32 = 20.0;
/// Left edges of the -X +X -Y +Y -Z +Z buttons, inside the card.
const WAYPOINT_STEP_X: [f32; 6] = [0.0, 28.0, 62.0, 90.0, 124.0, 152.0];
fn waypoint_tint(color: [u8; 3]) -> u32 {
    ui_theme::color::hex(
        u32::from(color[0]) << 16 | u32::from(color[1]) << 8 | u32::from(color[2]),
        255,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ClientCategory {
    #[default]
    Combat,
    Movement,
    Render,
    Player,
    WorldUtility,
    Waypoints,
}

impl ClientCategory {
    pub const ALL: [Self; 6] = [
        Self::Combat,
        Self::Movement,
        Self::Render,
        Self::Player,
        Self::WorldUtility,
        Self::Waypoints,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Combat => "Combat",
            Self::Movement => "Movement",
            Self::Render => "Render",
            Self::Player => "Player",
            Self::WorldUtility => "World & Utility",
            Self::Waypoints => "Waypoints",
        }
    }

    fn nav_label(self) -> &'static str {
        match self {
            Self::WorldUtility => "World",
            _ => self.title(),
        }
    }
}

/// Every module the engine implements, with a stable id for animations.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Mod {
    Killaura,
    Triggerbot,
    Criticals,
    AutoWeapon,
    AutoArmor,
    AutoTotem,
    FastBow,
    Reach,
    Hitboxes,
    HitboxExpander,
    Flight,
    Speed,
    AutoSprint,
    NoFall,
    Jesus,
    Step,
    SafeWalk,
    FastClimb,
    AirJump,
    NoSlow,
    Parkour,
    AutoWalk,
    Spider,
    Fullbright,
    Xray,
    Freecam,
    EntityEsp,
    ChestEsp,
    StorageEsp,
    ItemEsp,
    Tracers,
    NoWeather,
    FastBreak,
    SpeedMine,
    FastPlace,
    AutoEat,
    AutoFish,
    AntiHunger,
    AutoTool,
    AutoRespawn,
    Scaffold,
    Nuker,
    Breadcrumbs,
    AutoLogin,
    AutoDrop,
    Timer,
}

fn mods_for(cat: ClientCategory) -> &'static [Mod] {
    use Mod::*;
    match cat {
        ClientCategory::Combat => &[
            Killaura, Triggerbot, Criticals, AutoWeapon, AutoArmor, AutoTotem, FastBow, Reach,
            Hitboxes, HitboxExpander,
        ],
        ClientCategory::Movement => &[
            Flight, Speed, AutoSprint, NoFall, Jesus, Step, SafeWalk, FastClimb, AirJump, NoSlow,
            Parkour, AutoWalk, Spider,
        ],
        ClientCategory::Render => &[
            Fullbright, Xray, Freecam, EntityEsp, ChestEsp, StorageEsp, ItemEsp, Tracers, NoWeather,
        ],
        ClientCategory::Player => &[
            FastBreak, SpeedMine, FastPlace, AutoEat, AutoFish, AntiHunger, AutoTool, AutoRespawn,
            AutoLogin, AutoDrop,
        ],
        ClientCategory::WorldUtility => &[Scaffold, Nuker, Breadcrumbs, Timer],
        ClientCategory::Waypoints => &[],
    }
}

/// Every module, for the bind list: the categories' own order.
fn all_mods() -> Vec<Mod> {
    ClientCategory::ALL
        .iter()
        .flat_map(|c| mods_for(*c).iter().copied())
        .collect()
}

/// The colour choices the Client page offers for the ESPs.
const COLOR_PRESETS: [u32; 8] = [
    0x00D2FF, 0x58A6FF, 0x66FF66, 0xFFD166, 0xFF7B72, 0xB46DFF, 0xFF9E3D, 0xFFFFFF,
];
const COLOR_ROWS: [&str; 4] = [
    "Entities & Tracers",
    "Players",
    "Storage & Chests",
    "Dropped Items",
];

impl Mod {
    fn name(self) -> &'static str {
        match self {
            Self::Killaura => "Killaura",
            Self::Triggerbot => "Triggerbot",
            Self::Criticals => "Criticals",
            Self::AutoWeapon => "Auto Weapon",
            Self::AutoArmor => "Auto Armor",
            Self::AutoTotem => "Auto Totem",
            Self::FastBow => "Fast Bow",
            Self::Reach => "Reach",
            Self::Hitboxes => "Hitboxes",
            Self::HitboxExpander => "Hitbox Expander",
            Self::Flight => "Flight",
            Self::Speed => "Speed",
            Self::AutoSprint => "Auto Sprint",
            Self::NoFall => "No Fall",
            Self::Jesus => "Jesus",
            Self::Step => "Step",
            Self::SafeWalk => "Safe Walk",
            Self::FastClimb => "Fast Climb",
            Self::AirJump => "Air Jump",
            Self::NoSlow => "No Slow",
            Self::Parkour => "Parkour",
            Self::AutoWalk => "Auto Walk",
            Self::Spider => "Spider",
            Self::Fullbright => "Fullbright",
            Self::Xray => "Xray",
            Self::Freecam => "Freecam",
            Self::EntityEsp => "Entity ESP",
            Self::ChestEsp => "Chest ESP",
            Self::StorageEsp => "Storage ESP",
            Self::ItemEsp => "Item ESP",
            Self::Tracers => "Tracers",
            Self::NoWeather => "No Weather",
            Self::FastBreak => "Fast Break",
            Self::SpeedMine => "Speed Mine",
            Self::FastPlace => "Fast Place",
            Self::AutoEat => "Auto Eat",
            Self::AutoFish => "Auto Fish",
            Self::AntiHunger => "Anti Hunger",
            Self::AutoTool => "Auto Tool",
            Self::AutoRespawn => "Auto Respawn",
            Self::AutoLogin => "Auto Login",
            Self::Scaffold => "Scaffold",
            Self::Nuker => "Nuker",
            Self::Breadcrumbs => "Breadcrumbs",
            Self::AutoDrop => "Auto Drop",
            Self::Timer => "Timer",
        }
    }

    fn desc(self) -> &'static str {
        match self {
            Self::Killaura => "Strikes the nearest hostile in reach",
            Self::Triggerbot => "Swings when your crosshair is on a target",
            Self::Criticals => "Every hit lands as a critical",
            Self::AutoWeapon => "Holds the strongest weapon for the target",
            Self::AutoArmor => "Equips the best armor from your inventory",
            Self::AutoTotem => "Keeps a totem in your offhand",
            Self::FastBow => "Releases bows at full draw instantly",
            Self::Reach => "Extends your attack and build reach",
            Self::Hitboxes => "Draws entity hitboxes through walls",
            Self::HitboxExpander => "Makes clicked hitboxes bigger",
            Self::Flight => "Creative-style flight in survival",
            Self::Speed => "Moves you faster on the ground",
            Self::AutoSprint => "Sprints whenever you move forward",
            Self::NoFall => "Removes fall damage",
            Self::Jesus => "Walk across water and lava",
            Self::Step => "Walk up full blocks without jumping",
            Self::SafeWalk => "Stops at ledge edges like sneaking",
            Self::FastClimb => "Climb ladders and vines faster",
            Self::AirJump => "Jump again in mid-air",
            Self::NoSlow => "Items and blocks never slow you",
            Self::Parkour => "Auto-jumps at the edge of a block",
            Self::AutoWalk => "Walks forward on its own",
            Self::Spider => "Climb any wall like a spider",
            Self::Fullbright => "Lights the world to full brightness",
            Self::Xray => "See ores through stone",
            Self::Freecam => "Leave your body and look around",
            Self::EntityEsp => "Outlines entities through walls",
            Self::ChestEsp => "Highlights chests through walls",
            Self::StorageEsp => "Highlights all storage blocks",
            Self::ItemEsp => "Highlights dropped items",
            Self::Tracers => "Lines from your crosshair to entities",
            Self::NoWeather => "Clears rain and snow",
            Self::FastBreak => "Breaks blocks four times faster",
            Self::SpeedMine => "Breaks any block instantly",
            Self::FastPlace => "Places blocks without the cooldown",
            Self::AutoEat => "Eats when you are hungry",
            Self::AutoFish => "Reels in and recasts on a bite",
            Self::AntiHunger => "Keeps your food bar full",
            Self::AutoTool => "Holds the best tool for the block",
            Self::AutoRespawn => "Respawns immediately on death",
            Self::AutoLogin => "Sends your last /login password on join",
            Self::Scaffold => "Places blocks under you as you walk",
            Self::Nuker => "Breaks every block around you",
            Self::Breadcrumbs => "Leaves a trail line behind you",
            Self::AutoDrop => "Throws junk out of your inventory",
            Self::Timer => "Runs your ticks faster than the real clock",
        }
    }

    fn on(self, c: &SaturnClientModules) -> bool {
        match self {
            Self::Killaura => c.killaura,
            Self::Triggerbot => c.triggerbot,
            Self::Criticals => c.criticals,
            Self::AutoWeapon => c.auto_weapon,
            Self::AutoArmor => c.auto_armor,
            Self::AutoTotem => c.auto_totem,
            Self::FastBow => c.fast_bow,
            Self::Reach => c.reach_distance > 3.0,
            Self::Hitboxes => c.hitbox_display,
            Self::HitboxExpander => c.hitbox_expander,
            Self::Flight => c.flight,
            Self::Speed => c.speed,
            Self::AutoSprint => c.auto_sprint,
            Self::NoFall => c.no_fall,
            Self::Jesus => c.jesus,
            Self::Step => c.step,
            Self::SafeWalk => c.safe_walk,
            Self::FastClimb => c.fast_climb,
            Self::AirJump => c.air_jump,
            Self::NoSlow => c.no_slow,
            Self::Parkour => c.parkour,
            Self::AutoWalk => c.auto_walk,
            Self::Spider => c.spider,
            Self::Fullbright => c.fullbright,
            Self::Xray => c.xray,
            Self::Freecam => c.freecam,
            Self::EntityEsp => c.entity_esp,
            Self::ChestEsp => c.chest_esp,
            Self::StorageEsp => c.storage_esp,
            Self::ItemEsp => c.item_esp,
            Self::Tracers => c.tracers,
            Self::NoWeather => c.no_weather,
            Self::FastBreak => c.fast_break,
            Self::SpeedMine => c.speed_mine,
            Self::FastPlace => c.fast_place,
            Self::AutoEat => c.auto_eat,
            Self::AutoFish => c.auto_fish,
            Self::AntiHunger => c.anti_hunger,
            Self::AutoTool => c.auto_tool,
            Self::AutoRespawn => c.auto_respawn,
            Self::AutoLogin => c.auto_login,
            Self::Scaffold => c.scaffold,
            Self::Nuker => c.nuker,
            Self::Breadcrumbs => c.breadcrumbs,
            Self::AutoDrop => c.auto_drop,
            Self::Timer => c.timer,
        }
    }

    fn flip(self, c: &mut SaturnClientModules) {
        let on = self.on(c);
        match self {
            Self::Killaura => c.killaura = !on,
            Self::Triggerbot => c.triggerbot = !on,
            Self::Criticals => c.criticals = !on,
            Self::AutoWeapon => c.auto_weapon = !on,
            Self::AutoArmor => c.auto_armor = !on,
            Self::AutoTotem => c.auto_totem = !on,
            Self::FastBow => c.fast_bow = !on,
            Self::Reach => c.reach_distance = if on { 3.0 } else { 4.5 },
            Self::Hitboxes => c.hitbox_display = !on,
            Self::HitboxExpander => c.hitbox_expander = !on,
            Self::Flight => c.flight = !on,
            Self::Speed => c.speed = !on,
            Self::AutoSprint => c.auto_sprint = !on,
            Self::NoFall => c.no_fall = !on,
            Self::Jesus => c.jesus = !on,
            Self::Step => c.step = !on,
            Self::SafeWalk => c.safe_walk = !on,
            Self::FastClimb => c.fast_climb = !on,
            Self::AirJump => c.air_jump = !on,
            Self::NoSlow => c.no_slow = !on,
            Self::Parkour => c.parkour = !on,
            Self::AutoWalk => c.auto_walk = !on,
            Self::Spider => c.spider = !on,
            Self::Fullbright => c.fullbright = !on,
            Self::Xray => c.xray = !on,
            Self::Freecam => c.freecam = !on,
            Self::EntityEsp => c.entity_esp = !on,
            Self::ChestEsp => c.chest_esp = !on,
            Self::StorageEsp => c.storage_esp = !on,
            Self::ItemEsp => c.item_esp = !on,
            Self::Tracers => c.tracers = !on,
            Self::NoWeather => c.no_weather = !on,
            Self::FastBreak => c.fast_break = !on,
            Self::SpeedMine => c.speed_mine = !on,
            Self::FastPlace => c.fast_place = !on,
            Self::AutoEat => c.auto_eat = !on,
            Self::AutoFish => c.auto_fish = !on,
            Self::AntiHunger => c.anti_hunger = !on,
            Self::AutoTool => c.auto_tool = !on,
            Self::AutoRespawn => c.auto_respawn = !on,
            Self::AutoLogin => c.auto_login = !on,
            Self::Scaffold => c.scaffold = !on,
            Self::Nuker => c.nuker = !on,
            Self::Breadcrumbs => c.breadcrumbs = !on,
            Self::AutoDrop => c.auto_drop = !on,
            Self::Timer => c.timer = !on,
        }
    }

    fn slider(self) -> Option<SliderDef> {
        match self {
            Self::Reach => Some(SliderDef::new(3.0, 6.0, 0.1, "m", 1)),
            Self::Flight => Some(SliderDef::new(0.5, 5.0, 0.1, "x", 1)),
            Self::Speed => Some(SliderDef::new(1.0, 4.0, 0.1, "x", 1)),
            Self::Step => Some(SliderDef::new(1.0, 3.0, 0.5, "m", 1)),
            Self::Freecam => Some(SliderDef::new(0.25, 8.0, 0.25, "x", 2)),
            Self::Nuker => Some(SliderDef::new(1.0, 6.0, 1.0, "", 0)),
            Self::Timer => Some(SliderDef::new(0.2, 5.0, 0.1, "x", 1)),
            Self::AutoDrop => Some(SliderDef::new(0.25, 10.0, 0.25, "s", 2)),
            _ => None,
        }
    }

    fn slider_value(self, c: &SaturnClientModules) -> f32 {
        match self {
            Self::Reach => c.reach_distance,
            Self::Flight => c.flight_speed,
            Self::Speed => c.speed_multiplier,
            Self::Step => c.step_height,
            Self::Freecam => c.freecam_speed,
            Self::Nuker => c.nuker_radius,
            Self::Timer => c.timer_speed,
            Self::AutoDrop => c.auto_drop_interval,
            _ => 0.0,
        }
    }

    fn set_slider(self, c: &mut SaturnClientModules, v: f32) {
        let Some(def) = self.slider() else { return };
        let v = v.clamp(def.min, def.max);
        match self {
            Self::Reach => c.reach_distance = v,
            Self::Flight => c.flight_speed = v,
            Self::Speed => c.speed_multiplier = v,
            Self::Step => c.step_height = v,
            Self::Freecam => c.freecam_speed = v,
            Self::Nuker => c.nuker_radius = v,
            Self::Timer => c.timer_speed = v,
            Self::AutoDrop => c.auto_drop_interval = v,
            _ => {}
        }
    }

    /// The stable id the config's `keybinds` use.
    fn id(self) -> &'static str {
        match self {
            Self::Killaura => "killaura",
            Self::Triggerbot => "triggerbot",
            Self::Criticals => "criticals",
            Self::AutoWeapon => "auto_weapon",
            Self::AutoArmor => "auto_armor",
            Self::AutoTotem => "auto_totem",
            Self::FastBow => "fast_bow",
            Self::Reach => "reach",
            Self::Hitboxes => "hitboxes",
            Self::HitboxExpander => "hitbox_expander",
            Self::Flight => "flight",
            Self::Speed => "speed",
            Self::AutoSprint => "auto_sprint",
            Self::NoFall => "no_fall",
            Self::Jesus => "jesus",
            Self::Step => "step",
            Self::SafeWalk => "safe_walk",
            Self::FastClimb => "fast_climb",
            Self::AirJump => "air_jump",
            Self::NoSlow => "no_slow",
            Self::Parkour => "parkour",
            Self::AutoWalk => "auto_walk",
            Self::Spider => "spider",
            Self::Fullbright => "fullbright",
            Self::Xray => "xray",
            Self::Freecam => "freecam",
            Self::EntityEsp => "entity_esp",
            Self::ChestEsp => "chest_esp",
            Self::StorageEsp => "storage_esp",
            Self::ItemEsp => "item_esp",
            Self::Tracers => "tracers",
            Self::NoWeather => "no_weather",
            Self::FastBreak => "fast_break",
            Self::SpeedMine => "speed_mine",
            Self::FastPlace => "fast_place",
            Self::AutoEat => "auto_eat",
            Self::AutoFish => "auto_fish",
            Self::AntiHunger => "anti_hunger",
            Self::AutoTool => "auto_tool",
            Self::AutoRespawn => "auto_respawn",
            Self::AutoLogin => "auto_login",
            Self::Scaffold => "scaffold",
            Self::Nuker => "nuker",
            Self::Breadcrumbs => "breadcrumbs",
            Self::AutoDrop => "auto_drop",
            Self::Timer => "timer",
        }
    }
}

/// A module by its config id (`keybinds`' keys).
fn module_by_id(id: &str) -> Option<Mod> {
    all_mods().into_iter().find(|m| m.id() == id)
}

#[derive(Clone, Copy)]
struct SliderDef {
    min: f32,
    max: f32,
    step: f32,
    unit: &'static str,
    decimals: u32,
}

impl SliderDef {
    const fn new(min: f32, max: f32, step: f32, unit: &'static str, decimals: u32) -> Self {
        Self { min, max, step, unit, decimals }
    }

    fn snap(self, v: f32) -> f32 {
        ((v / self.step).round() * self.step).clamp(self.min, self.max)
    }

    fn label(self, v: f32) -> String {
        format!("{:.*}{}", self.decimals as usize, v, self.unit)
    }
}

#[derive(Clone, Debug, Default)]
pub struct SaturnClientUiState {
    pub category: ClientCategory,
    pub scroll: f32,
    pub previous_screen: Option<Screen>,
    scroll_target: f32,
    opened_at: Option<Instant>,
    page_at: Option<Instant>,
    last_draw: Option<Instant>,
    switch_anim: Option<(Mod, Instant)>,
    master_anim: Option<Instant>,
    /// The module whose toggle key is being bound: the next key press sets it.
    binding: Option<Mod>,
    /// The module whose settings are expanded under its card, and when it
    /// opened (the plate grows over QUICK).
    expanded: Option<Mod>,
    popup_at: Option<Instant>,
    /// Eased hover per card, so the list breathes under the cursor.
    card_hover: std::collections::HashMap<Mod, f32>,
    /// The slider under the mouse button: dragging follows the cursor.
    drag_slider: Option<DragSlider>,
    /// The module popup's scroll.
    module_scroll: f32,
    /// Xray's ore search box and the blocks it lists (resolved once, shared by
    /// reference so a draw never clones the catalogue).
    pub xray_search: String,
    pub xray_search_active: bool,
    xray_names: std::sync::Arc<Vec<String>>,
    /// The client settings sheet (binds and colours) is open.
    settings_open: bool,
    settings_scroll: f32,
    /// Closing started: the window fades out, then the screen returns.
    closing: Option<Instant>,
    /// The last module a bind key toggled and when, so key repeat does not
    /// flip it several times a second.
    bind_debounce: Option<(String, Instant)>,
}

/// The window's geometry in dp, shared by drawing and hit-testing so they
/// never disagree.
/// A slider being dragged: where its track is (dp) and the value range.
#[derive(Clone, Copy, Debug)]
struct DragSlider {
    kind: DragKind,
    track: [f32; 4],
    min: f32,
    max: f32,
    step: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum DragKind {
    Module(Mod),
    /// A card's own setting: (card module, row index).
    Extra(Mod, u8),
}

/// What a press on a slider row means: a stepped change or a value to drag
/// from (the track's own position).
enum SliderHit {
    None,
    Set(f32),
    Drag(f32),
}

struct Geom {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rail: f32,
}

impl Geom {
    fn new(sw: f32, sh: f32) -> Self {
        let w = (sw - 64.0).clamp(360.0, 700.0).min(sw - 8.0).max(280.0);
        let h = (sh - 64.0).clamp(280.0, 460.0).min(sh - 8.0).max(220.0);
        Self {
            x: ((sw - w) / 2.0).floor(),
            y: ((sh - h) / 2.0).floor(),
            w,
            h,
            rail: (w * 0.30).clamp(120.0, 172.0),
        }
    }

    fn list_top(&self) -> f32 {
        self.y + 74.0
    }

    fn list_bottom(&self) -> f32 {
        self.y + self.h - 12.0
    }

    fn master(&self) -> [f32; 4] {
        [self.x + 10.0, self.y + 52.0, self.rail - 20.0, 30.0]
    }

    fn nav(&self, i: usize) -> [f32; 4] {
        let row_h =
            ((self.h - 150.0) / ClientCategory::ALL.len() as f32).clamp(26.0, 36.0);
        [
            self.x + 10.0,
            self.y + 94.0 + i as f32 * row_h,
            self.rail - 20.0,
            row_h - 4.0,
        ]
    }

    fn card_x(&self) -> f32 {
        self.x + self.rail + 12.0
    }

    fn card_w(&self) -> f32 {
        self.w - self.rail - 28.0
    }
}

fn hit(cursor: (f32, f32), [x, y, w, h]: [f32; 4]) -> bool {
    cursor.0 >= x && cursor.0 <= x + w && cursor.1 >= y && cursor.1 <= y + h
}

/// A straight line in dp, as one quad in the batch's GUI pixels.
fn stroke(ui: &mut Ui, a: [f32; 2], b: [f32; 2], w: f32, color: u32) {
    let k = ui.density / ui.batch.scale;
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt().max(1e-4);
    let (nx, ny) = (-dy / len * w * 0.5, dx / len * w * 0.5);
    let atlas = ui.atlas;
    ui.batch.fill_quad(
        atlas,
        [
            [(a[0] + nx) * k, (a[1] + ny) * k],
            [(b[0] + nx) * k, (b[1] + ny) * k],
            [(b[0] - nx) * k, (b[1] - ny) * k],
            [(a[0] - nx) * k, (a[1] - ny) * k],
        ],
        color,
    );
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |shift: u32| {
        let x = (a >> shift & 255) as f32;
        let y = (b >> shift & 255) as f32;
        (x + (y - x) * t).round() as u32
    };
    ch(24) << 24 | ch(16) << 16 | ch(8) << 8 | ch(0)
}

/// The launcher's toggle switch: 40x22, the thumb gliding with `pos`.
fn draw_switch(ui: &mut Ui, x: f32, y: f32, pos: f32, hover: bool, alpha: f32) {
    let off = if hover { SWITCH_OFF_HOVER } else { SWITCH_OFF };
    let fill = mix(off, SWITCH_ON, pos);
    let edge = mix(BORDER, SWITCH_ON_EDGE, pos);
    ui.rounded(x, y, 40.0, 22.0, 11.0, with_alpha(fill, alpha));
    ui.border(x, y, 40.0, 22.0, 11.0, with_alpha(edge, alpha));
    let cx = x + 11.0 + pos * 18.0;
    let thumb = mix(MUTED, SILVER, pos);
    ui.rounded(cx - 7.5, y + 3.5, 15.0, 15.0, 7.5, with_alpha(thumb, alpha));
}

/// A tick, for the picked rows of the ore list.
fn check_icon(ui: &mut Ui, x: f32, y: f32, size: f32, color: u32) {
    stroke(ui, [x, y + size * 0.55], [x + size * 0.38, y + size * 0.9], 1.6, color);
    stroke(ui, [x + size * 0.38, y + size * 0.9], [x + size, y + size * 0.1], 1.6, color);
}

/// A gear: this module's, or the menu's own, settings.
fn gear_icon(ui: &mut Ui, x: f32, y: f32, size: f32, color: u32) {
    let (cx, cy) = (x + size / 2.0, y + size / 2.0);
    let r = size * 0.30;
    ui.border(cx - r, cy - r, r * 2.0, r * 2.0, r, color);
    ui.rounded(cx - 1.0, cy - 1.0, 2.0, 2.0, 1.0, color);
    for i in 0..6 {
        let a = std::f32::consts::TAU * i as f32 / 6.0;
        let (dx, dy) = (a.cos(), a.sin());
        stroke(
            ui,
            [cx + dx * r * 0.95, cy + dy * r * 0.95],
            [cx + dx * r * 1.55, cy + dy * r * 1.55],
            1.6,
            color,
        );
    }
}

/// A category's launcher-style line icon in an 18 dp box.
fn cat_icon(ui: &mut Ui, x: f32, y: f32, cat: ClientCategory, color: u32) {
    let at = |fx: f32, fy: f32| [x + fx * 18.0, y + fy * 18.0];
    match cat {
        ClientCategory::Combat => {
            stroke(ui, at(0.22, 0.78), at(0.78, 0.22), 1.4, color);
            stroke(ui, at(0.22, 0.22), at(0.78, 0.78), 1.4, color);
            stroke(ui, at(0.14, 0.62), at(0.38, 0.86), 1.4, color);
            stroke(ui, at(0.62, 0.14), at(0.86, 0.38), 1.4, color);
        }
        ClientCategory::Movement => {
            stroke(ui, at(0.22, 0.24), at(0.52, 0.5), 1.4, color);
            stroke(ui, at(0.52, 0.5), at(0.22, 0.76), 1.4, color);
            stroke(ui, at(0.56, 0.24), at(0.86, 0.5), 1.4, color);
            stroke(ui, at(0.86, 0.5), at(0.56, 0.76), 1.4, color);
        }
        ClientCategory::Render => {
            ui.border(x + 1.5, y + 5.0, 15.0, 8.0, 4.0, color);
            ui.rounded(x + 7.0, y + 7.0, 4.0, 4.0, 2.0, color);
        }
        ClientCategory::Player => {
            ui.border(x + 5.5, y + 1.5, 7.0, 7.0, 3.5, color);
            ui.border(x + 3.0, y + 10.5, 12.0, 6.0, 3.0, color);
        }
        ClientCategory::WorldUtility => {
            ui.border(x + 2.0, y + 2.0, 14.0, 14.0, 7.0, color);
            stroke(ui, at(0.5, 0.14), at(0.5, 0.86), 1.4, color);
            stroke(ui, at(0.14, 0.5), at(0.86, 0.5), 1.4, color);
        }
        ClientCategory::Waypoints => {
            ui.border(x + 4.5, y + 1.5, 9.0, 9.0, 4.5, color);
            ui.rounded(x + 7.7, y + 4.7, 2.6, 2.6, 1.3, color);
            stroke(ui, at(0.28, 0.55), at(0.5, 0.9), 1.6, color);
            stroke(ui, at(0.72, 0.55), at(0.5, 0.9), 1.6, color);
        }
    }
}

/// A stable pseudo-random in 0..1 for the starfield.
fn hash(i: u32, salt: u32) -> f32 {
    let mut x = i
        .wrapping_mul(2654435761)
        .wrapping_add(salt.wrapping_mul(2246822519));
    x ^= x >> 13;
    x = x.wrapping_mul(3266489917);
    x ^= x >> 16;
    (x & 0xFFFF) as f32 / 65535.0
}

/// The drifting, twinkling starfield behind the window.
fn starfield(ui: &mut Ui, t: f32, alpha: f32) {
    let (w, h) = (ui.w, ui.h);
    for i in 0..110u32 {
        let speed = 0.6 + hash(i, 3) * 1.4;
        let x = (hash(i, 1) * w + t * speed).rem_euclid(w);
        let y = hash(i, 2) * h;
        let size = 0.9 + hash(i, 4) * 1.5;
        let twinkle = 0.6 + 0.4 * (t * (0.8 + hash(i, 5) * 1.6) + hash(i, 6) * 6.283).sin();
        let a = (0.10 + hash(i, 7) * 0.22) * twinkle * alpha;
        let color = if i % 9 == 0 { ACCENT } else { SILVER };
        let color = with_alpha(color, a);
        ui.rounded(x, y, size, size, size * 0.5, color);
        if i % 17 == 0 {
            let g = size * 2.2;
            let glint = with_alpha(color, a * 0.5);
            stroke(ui, [x - g, y + size * 0.5], [x + size + g, y + size * 0.5], 0.7, glint);
            stroke(ui, [x + size * 0.5, y - g], [x + size * 0.5, y + size + g], 0.7, glint);
        }
    }
}

/// The ore names the search keeps, in list order.
fn xray_visible<'a>(names: &'a [String], search: &str) -> Vec<&'a String> {
    let needle = search.trim().to_ascii_lowercase();
    names
        .iter()
        .filter(|n| needle.is_empty() || n.to_ascii_lowercase().contains(&needle))
        .collect()
}

fn extra_label(ui: &mut Ui, x: f32, y: f32, text: &str, alpha: f32) {
    ui.text(Face::Mono, 9.0, x - 52.0, y + 6.0, with_alpha(FAINT, alpha), text);
}

/// A row of option chips in a card; drawing only, the clicks mirror it.
fn extra_chips(
    ui: &mut Ui,
    cursor: (f32, f32),
    x: f32,
    y: f32,
    labels: &[&str],
    widths: &[f32],
    selected: usize,
    alpha: f32,
) {
    let mut cx = x;
    for (i, label) in labels.iter().enumerate() {
        let w = widths.get(i).copied().unwrap_or(56.0);
        let sel = i == selected;
        let hov = hit(cursor, [cx, y, w, 22.0]);
        ui.rounded(cx, y, w, 22.0, 6.0, with_alpha(if sel || hov { RAISED } else { BACKGROUND }, alpha));
        ui.border(cx, y, w, 22.0, 6.0, with_alpha(if sel { ACCENT } else { BORDER }, alpha));
        ui.text_centered(
            Face::Regular,
            10.5,
            cx + w / 2.0,
            y + 3.0,
            with_alpha(if sel { SILVER } else { MUTED }, alpha),
            label,
        );
        cx += w + 6.0;
    }
}

fn inner_slider_at(ui: &mut Ui, cursor: (f32, f32), x: f32, y: f32, w: f32, value: f32, def: SliderDef, alpha: f32) {
    draw_slider_row(ui, cursor, x, y, w, value, def, alpha);
}

fn draw_slider_row(ui: &mut Ui, cursor: (f32, f32), x: f32, sy: f32, w: f32, value: f32, def: SliderDef, alpha: f32) {
    let frac = ((value - def.min) / (def.max - def.min)).clamp(0.0, 1.0);
    let track_w = w - 120.0;
    ui.rounded(x, sy + 6.0, track_w, 4.0, 2.0, with_alpha(RAISED, alpha));
    ui.rounded(x, sy + 6.0, track_w * frac, 4.0, 2.0, with_alpha(ACCENT, alpha));
    let knob_x = x + track_w * frac;
    ui.rounded(knob_x - 5.0, sy + 3.0, 10.0, 10.0, 5.0, with_alpha(SILVER, alpha));
    let label = def.label(value);
    let lw = ui.measure(Face::Mono, 10.0, &label);
    ui.text(Face::Mono, 10.0, x + w - 54.0 - lw, sy + 2.0, with_alpha(ACCENT, alpha), &label);
    let minus = [x + w - 46.0, sy + 2.0, 20.0, 16.0];
    let plus = [x + w - 22.0, sy + 2.0, 20.0, 16.0];
    for (rect, sign) in [(minus, "-"), (plus, "+")] {
        let hov = hit(cursor, rect);
        ui.rounded(rect[0], rect[1], rect[2], rect[3], 4.0, with_alpha(if hov { RAISED } else { BACKGROUND }, alpha));
        ui.border(rect[0], rect[1], rect[2], rect[3], 4.0, with_alpha(BORDER, alpha));
        ui.text_centered(Face::Mono, 11.0, rect[0] + 10.0, rect[1] + 1.0, with_alpha(SILVER, alpha), sign);
    }
}

/// A slider row's click: the minus/plus steps or a track jump. True when the
/// value changed (`set` receives it).
/// Where a press on a slider row lands: the minus/plus steps, a value to
/// start dragging from, or nothing.
fn slider_hit(
    cursor: (f32, f32),
    x: f32,
    sy: f32,
    w: f32,
    value: f32,
    def: SliderDef,
) -> SliderHit {
    let minus = [x + w - 46.0, sy + 2.0, 20.0, 16.0];
    let plus = [x + w - 22.0, sy + 2.0, 20.0, 16.0];
    let track = [x, sy, w - 120.0, 16.0];
    if hit(cursor, minus) {
        return SliderHit::Set(def.snap(value - def.step));
    }
    if hit(cursor, plus) {
        return SliderHit::Set(def.snap(value + def.step));
    }
    if hit(cursor, track) {
        let frac = ((cursor.0 - track[0]) / track[2]).clamp(0.0, 1.0);
        return SliderHit::Drag(def.snap(def.min + frac * (def.max - def.min)));
    }
    SliderHit::None
}

/// Modules whose gear opens a settings popup.
fn has_settings(m: Mod) -> bool {
    m.slider().is_some()
        || matches!(
            m,
            Mod::Killaura
                | Mod::Triggerbot
                | Mod::Tracers
                | Mod::HitboxExpander
                | Mod::Hitboxes
                | Mod::Xray
                | Mod::NoFall
                | Mod::AutoEat
                | Mod::FastBreak
                | Mod::Scaffold
        )
}

/// How tall a module popup's content is (its scroll range's other half).
fn popup_content(m: Mod, visible_rows: usize) -> f32 {
    match m {
        Mod::Xray => 30.0 + 30.0 + visible_rows as f32 * 26.0 + 6.0,
        Mod::Killaura => 280.0,
        Mod::Triggerbot => 130.0,
        Mod::Tracers => 90.0,
        Mod::HitboxExpander | Mod::Hitboxes => 30.0,
        Mod::Flight => 100.0,
        Mod::Speed => 66.0,
        Mod::Nuker => 96.0,
        Mod::Scaffold => 100.0,
        _ => 30.0,
    }
}

/// The module's settings popup: its own controls over a plate, scrollable.
#[allow(clippy::too_many_arguments)]
fn draw_module_popup(
    ui: &mut Ui,
    g: &Geom,
    state: &SaturnClientUiState,
    cfg: &SaturnClientModules,
    cursor: (f32, f32),
    page: f32,
    names: &[String],
    m: Mod,
    draw_icon: &dyn Fn(&mut HudBatch, &ItemStack, f32, f32),
) {
    use saturn_client::addon_config::{
        AimMode, FlightMode, KillauraTargets, NoFallMode, NukerFilter, ScaffoldMode, TargetSort,
        TracerStart, XrayMode,
    };
    // The plate grows and fades over QUICK instead of appearing fully formed.
    let pop = state.popup_at.map_or(1.0, |at| {
        (Instant::now().duration_since(at).as_secs_f32() / saturn_theme::QUICK.secs()).min(1.0)
    });
    let pop = saturn_theme::QUICK.ease(pop);
    let page = page * pop;
    let pc = |c: u32| with_alpha(c, page);
    let k = ui.density / ui.batch.scale;
    let grow = (1.0 - pop) * 10.0;
    let sheet = [
        g.card_x(),
        g.list_top() + grow,
        g.card_w(),
        g.list_bottom() - g.list_top() - grow * 2.0,
    ];
    // Dim the list behind the popup a touch.
    ui.rounded(sheet[0], sheet[1], sheet[2], sheet[3], 12.0, pc(SURFACE));
    ui.border(sheet[0], sheet[1], sheet[2], sheet[3], 12.0, pc(BORDER));
    ui.text(Face::SemiBold, 14.0, sheet[0] + 16.0, sheet[1] + 12.0, pc(SILVER), m.name());
    let subtitle = if m == Mod::Xray && cfg.xray_ores.is_empty() {
        "No picks: every vanilla ore shows"
    } else {
        "Settings"
    };
    ui.text(Face::Regular, 10.0, sheet[0] + 16.0, sheet[1] + 32.0, pc(MUTED), subtitle);
    // Killaura's one safe starting point for servers with stricter checks.
    let preset = [sheet[0] + sheet[2] - 116.0, sheet[1] + 11.0, 70.0, 22.0];
    if m == Mod::Killaura && sheet[2] >= 330.0 {
        let hov = hit(cursor, preset);
        ui.rounded(preset[0], preset[1], preset[2], preset[3], 6.0, pc(if hov { RAISED } else { BACKGROUND }));
        ui.border(preset[0], preset[1], preset[2], preset[3], 6.0, pc(if hov { ACCENT } else { BORDER }));
        ui.text_centered(Face::Regular, 10.0, preset[0] + preset[2] * 0.5, preset[1] + 4.0, pc(if hov { SILVER } else { MUTED }), "Legit preset");
    }
    let (w0, h0) = (sheet[0] + sheet[2] - 40.0, sheet[1] + 10.0);
    let close_hover = hit(cursor, [w0, h0, 24.0, 24.0]);
    ui.rounded(w0, h0, 24.0, 24.0, 6.0, pc(if close_hover { RAISED } else { BACKGROUND }));
    ui.border(w0, h0, 24.0, 24.0, 6.0, pc(BORDER));
    stroke(ui, [w0 + 8.0, h0 + 8.0], [w0 + 16.0, h0 + 16.0], 1.6, pc(if close_hover { SILVER } else { MUTED }));
    stroke(ui, [w0 + 16.0, h0 + 8.0], [w0 + 8.0, h0 + 16.0], 1.6, pc(if close_hover { SILVER } else { MUTED }));

    let top = sheet[1] + 52.0;
    let bottom = sheet[1] + sheet[3] - 10.0;
    // The left 70 dp is the label column; controls and sliders begin after it.
    let x = sheet[0] + 84.0;
    let w = sheet[2] - 98.0;
    let visible = xray_visible(names, &state.xray_search);
    let clip_at = ui.batch.vertices.len();
    let mut y = top - state.module_scroll + 4.0;
    let chips = |ui: &mut Ui, cursor: (f32, f32), y: f32, labels: &[&str], widths: &[f32], selected: usize| {
        extra_chips(ui, cursor, x, y, labels, widths, selected, page);
    };
    match m {
        Mod::Xray => {
            extra_label(ui, x - 12.0, y, "MODE", page);
            let selected = match cfg.xray_mode {
                XrayMode::Classic => 0,
                XrayMode::Highlight => 1,
            };
            chips(ui, cursor, y - 2.0, &["Classic", "Highlight"], &[68.0, 74.0], selected);
            y += 30.0;
            let search = [x, y - 2.0, w, 22.0];
            ui.rounded(search[0], search[1], search[2], search[3], 6.0, pc(BACKGROUND));
            ui.border(
                search[0],
                search[1],
                search[2],
                search[3],
                6.0,
                pc(if state.xray_search_active { ACCENT } else { BORDER }),
            );
            let shown = if state.xray_search.is_empty() {
                if state.xray_search_active {
                    "|".to_owned()
                } else {
                    "Search all blocks...".to_owned()
                }
            } else if state.xray_search_active {
                format!("{}|", state.xray_search)
            } else {
                state.xray_search.clone()
            };
            let ink = if state.xray_search.is_empty() && !state.xray_search_active {
                FAINT
            } else {
                SILVER
            };
            ui.text(Face::Regular, 11.0, search[0] + 8.0, search[1] + 4.0, pc(ink), &shown);
            y += 30.0;
            for name in visible.iter() {
                let row = [x, y, w, 24.0];
                if hit(cursor, row) {
                    ui.rounded(row[0], row[1], row[2], row[3], 5.0, pc(RAISED));
                }
                let selected = cfg.xray_ores.iter().any(|n| n == *name);
                // The block's own texture, drawn at 16 dp.
                let start = ui.batch.vertices.len();
                let (gx, gy) = ((x + 4.0) * k, (y + 4.0) * k);
                draw_icon(ui.batch, &ItemStack::new(name.as_str(), 1), gx, gy);
                ui.batch.scale_since(start, gx, gy, k, k);
                let short = name.strip_prefix("minecraft:").unwrap_or(name);
                ui.text(Face::Regular, 11.0, x + 28.0, y + 6.0, pc(if selected { SILVER } else { MUTED }), short);
                let bx = x + w - 22.0;
                ui.rounded(bx, y + 5.0, 14.0, 14.0, 4.0, pc(if selected { ACCENT } else { BACKGROUND }));
                ui.border(bx, y + 5.0, 14.0, 14.0, 4.0, pc(BORDER));
                if selected {
                    check_icon(ui, bx + 3.0, y + 8.0, 8.0, pc(BACKGROUND));
                }
                y += 26.0;
            }
        }
        Mod::Killaura => {
            extra_label(ui, x - 12.0, y, "TARGETS", page);
            let selected = match cfg.killaura_targets {
                KillauraTargets::All => 0,
                KillauraTargets::Players => 1,
                KillauraTargets::Mobs => 2,
            };
            chips(ui, cursor, y - 2.0, &["All", "Players", "Mobs"], &[44.0, 62.0, 52.0], selected);
            y += 30.0;
            extra_label(ui, x - 12.0, y, "AIM", page);
            let selected = match cfg.killaura_aim {
                AimMode::Silent => 0,
                AimMode::Smooth => 1,
            };
            chips(ui, cursor, y - 2.0, &["Silent", "Smooth"], &[58.0, 66.0], selected);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "SMOOTH", page);
            let def = SliderDef::new(5.0, 90.0, 1.0, "deg", 0);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.killaura_smooth, def, page);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "RANGE", page);
            // Killaura never claims more than vanilla's interaction reach;
            // the separate Reach module is what extends a manual click.
            let def = SliderDef::new(2.0, 3.0, 0.1, "m", 1);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.killaura_range, def, page);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "SPEED", page);
            let def = SliderDef::new(1.0, 20.0, 1.0, "/s", 0);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.killaura_cps, def, page);
            y += 30.0;
            extra_label(ui, x - 12.0, y, "SORT", page);
            let selected = match cfg.killaura_sort {
                TargetSort::Distance => 0,
                TargetSort::Health => 1,
                TargetSort::Angle => 2,
            };
            chips(ui, cursor, y - 2.0, &["Distance", "Health", "Angle"], &[70.0, 54.0, 50.0], selected);
            y += 30.0;
            extra_label(ui, x - 12.0, y, "WALL CHECK", page);
            chips(ui, cursor, y - 2.0, &["Off", "On"], &[44.0, 40.0], usize::from(cfg.killaura_line_of_sight));
            y += 30.0;
            extra_label(ui, x - 12.0, y, "CPS JITTER", page);
            chips(ui, cursor, y - 2.0, &["Off", "On"], &[44.0, 40.0], usize::from(cfg.killaura_jitter));
            y += 30.0;
            extra_label(ui, x - 12.0, y, "READY ONLY", page);
            chips(ui, cursor, y - 2.0, &["Off", "On"], &[44.0, 40.0], usize::from(cfg.killaura_ready_only));
        }
        Mod::Triggerbot => {
            extra_label(ui, x - 12.0, y, "TARGETS", page);
            let selected = match cfg.triggerbot_targets {
                KillauraTargets::All => 0,
                KillauraTargets::Players => 1,
                KillauraTargets::Mobs => 2,
            };
            chips(ui, cursor, y - 2.0, &["All", "Players", "Mobs"], &[44.0, 62.0, 52.0], selected);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "SPEED", page);
            let def = SliderDef::new(1.0, 20.0, 1.0, "/s", 0);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.triggerbot_cps, def, page);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "DELAY", page);
            let def = SliderDef::new(0.0, 10.0, 1.0, "t", 0);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.triggerbot_delay, def, page);
            y += 30.0;
            extra_label(ui, x - 12.0, y, "CPS JITTER", page);
            chips(ui, cursor, y - 2.0, &["Off", "On"], &[44.0, 40.0], usize::from(cfg.triggerbot_jitter));
        }
        Mod::Tracers => {
            extra_label(ui, x - 12.0, y, "START", page);
            let selected = match cfg.tracer_start {
                TracerStart::Camera => 0,
                TracerStart::Crosshair => 1,
            };
            chips(ui, cursor, y - 2.0, &["Camera", "Crosshair"], &[70.0, 82.0], selected);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "WIDTH", page);
            let def = SliderDef::new(0.5, 4.0, 0.1, "", 1);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.tracer_width, def, page);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "DISTANCE", page);
            let def = SliderDef::new(16.0, 256.0, 8.0, "m", 0);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.esp_distance, def, page);
        }
        Mod::HitboxExpander => {
            extra_label(ui, x - 12.0, y + 4.0, "SIZE", page);
            let def = SliderDef::new(0.1, 2.0, 0.1, "m", 1);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.hitbox_expand, def, page);
        }
        Mod::Hitboxes => {
            extra_label(ui, x - 12.0, y, "MODE", page);
            let selected = match cfg.hitbox_mode {
                ReachMode::Crosshair => 0,
                ReachMode::Nearby => 1,
            };
            chips(ui, cursor, y - 2.0, &["Crosshair", "Nearby"], &[74.0, 62.0], selected);
        }
        Mod::Flight => {
            extra_label(ui, x - 12.0, y, "MODE", page);
            let selected = match cfg.flight_mode {
                FlightMode::Vanilla => 0,
                FlightMode::Velocity => 1,
            };
            chips(ui, cursor, y - 2.0, &["Vanilla", "Velocity"], &[66.0, 74.0], selected);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "SPEED", page);
            let def = SliderDef::new(0.5, 5.0, 0.1, "x", 1);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.flight_speed, def, page);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "VERTICAL", page);
            let def = SliderDef::new(0.25, 3.0, 0.25, "x", 2);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.flight_vertical, def, page);
        }
        Mod::Speed => {
            extra_label(ui, x - 12.0, y + 4.0, "SPEED", page);
            let def = SliderDef::new(1.0, 4.0, 0.1, "x", 1);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.speed_multiplier, def, page);
            y += 30.0;
            extra_label(ui, x - 12.0, y, "GROUND ONLY", page);
            chips(
                ui,
                cursor,
                y - 2.0,
                &["Off", "On"],
                &[44.0, 40.0],
                usize::from(cfg.speed_ground_only),
            );
        }
        Mod::NoFall => {
            extra_label(ui, x - 12.0, y, "MODE", page);
            let selected = match cfg.nofall_mode {
                NoFallMode::Client => 0,
                NoFallMode::Packet => 1,
            };
            chips(ui, cursor, y - 2.0, &["Client", "Packet"], &[64.0, 70.0], selected);
        }
        Mod::AutoEat => {
            extra_label(ui, x - 12.0, y + 4.0, "EAT AT", page);
            let def = SliderDef::new(0.0, 19.0, 1.0, "", 0);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.auto_eat_threshold, def, page);
        }
        Mod::FastBreak => {
            extra_label(ui, x - 12.0, y + 4.0, "SPEED", page);
            let def = SliderDef::new(1.0, 10.0, 0.5, "x", 1);
            inner_slider_at(
                ui,
                cursor,
                x + 64.0,
                y,
                w - 64.0,
                cfg.fast_break_multiplier,
                def,
                page,
            );
        }
        Mod::Scaffold => {
            extra_label(ui, x - 12.0, y, "MODE", page);
            let selected = match cfg.scaffold_mode {
                ScaffoldMode::Under => 0,
                ScaffoldMode::Bridge => 1,
            };
            chips(ui, cursor, y - 2.0, &["Under", "Bridge"], &[58.0, 64.0], selected);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "DELAY", page);
            let def = SliderDef::new(0.0, 10.0, 1.0, "t", 0);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.scaffold_delay, def, page);
            y += 30.0;
            extra_label(ui, x - 12.0, y, "AUTO SELECT", page);
            chips(
                ui,
                cursor,
                y - 2.0,
                &["Off", "On"],
                &[44.0, 40.0],
                usize::from(cfg.scaffold_auto_select),
            );
        }
        Mod::Nuker => {
            extra_label(ui, x - 12.0, y, "FILTER", page);
            let selected = match cfg.nuker_filter {
                NukerFilter::All => 0,
                NukerFilter::Ores => 1,
            };
            chips(ui, cursor, y - 2.0, &["All", "Ores"], &[44.0, 52.0], selected);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "SIZE", page);
            let def = SliderDef::new(1.0, 6.0, 1.0, "", 0);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.nuker_radius, def, page);
            y += 30.0;
            extra_label(ui, x - 12.0, y + 4.0, "LAYERS", page);
            let def = SliderDef::new(0.0, 4.0, 1.0, "", 0);
            inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, cfg.nuker_layers, def, page);
        }
        _ => {
            if let Some(def) = m.slider() {
                extra_label(ui, x - 12.0, y + 4.0, m.name(), page);
                inner_slider_at(ui, cursor, x + 64.0, y, w - 64.0, m.slider_value(cfg), def, page);
            }
        }
    }
    ui.batch.clip_since(
        clip_at,
        (sheet[0] + 4.0) * k,
        top * k,
        (sheet[0] + sheet[2] - 4.0) * k,
        bottom * k,
    );
}

/// The settings sheet: ESP colours and every module's toggle key, over the
/// list behind a soft plate.
fn draw_settings_sheet(
    ui: &mut Ui,
    g: &Geom,
    state: &mut SaturnClientUiState,
    cfg: &SaturnClientModules,
    cursor: (f32, f32),
    page: f32,
    content_y: f32,
) {
    let pc = |c: u32| with_alpha(c, page);
    let k = ui.density / ui.batch.scale;
    let sheet = [
        g.card_x(),
        g.list_top() + content_y,
        g.card_w(),
        g.list_bottom() - g.list_top(),
    ];
    ui.rounded(sheet[0], sheet[1], sheet[2], sheet[3], 12.0, pc(SURFACE));
    ui.border(sheet[0], sheet[1], sheet[2], sheet[3], 12.0, pc(BORDER));
    ui.text(Face::SemiBold, 14.0, sheet[0] + 16.0, sheet[1] + 12.0, pc(SILVER), "Client Settings");
    ui.text(Face::Regular, 10.0, sheet[0] + 16.0, sheet[1] + 34.0, pc(MUTED), "Colours and toggle keys");
    let (w0, h0) = (sheet[0] + sheet[2] - 40.0, sheet[1] + 10.0);
    let close_hover = hit(cursor, [w0, h0, 24.0, 24.0]);
    ui.rounded(w0, h0, 24.0, 24.0, 6.0, pc(if close_hover { RAISED } else { BACKGROUND }));
    ui.border(w0, h0, 24.0, 24.0, 6.0, pc(BORDER));
    stroke(ui, [w0 + 8.0, h0 + 8.0], [w0 + 16.0, h0 + 16.0], 1.6, pc(if close_hover { SILVER } else { MUTED }));
    stroke(ui, [w0 + 16.0, h0 + 8.0], [w0 + 8.0, h0 + 16.0], 1.6, pc(if close_hover { SILVER } else { MUTED }));

    let top = sheet[1] + 56.0;
    let bottom = sheet[1] + sheet[3] - 10.0;
    let content = 332.0 + all_mods().len() as f32 * 40.0;
    state.settings_scroll = state
        .settings_scroll
        .clamp(0.0, (content - (bottom - top).max(80.0)).max(0.0));
    let clip_at = ui.batch.vertices.len();
    let card_x = sheet[0] + 12.0;
    let card_w = sheet[2] - 24.0;
    let mut y = top - state.settings_scroll;
    // The strict preset: one card that clamps every module.
    if y + 48.0 >= top && y <= bottom {
        ui.rounded(card_x, y, card_w, 48.0, 10.0, pc(RAISED));
        ui.border(card_x, y, card_w, 48.0, 10.0, pc(BORDER));
        ui.text(Face::Medium, 12.5, card_x + 12.0, y + 9.0, pc(SILVER), "Strict preset");
        ui.text(
            Face::Regular,
            10.5,
            card_x + 12.0,
            y + 27.0,
            pc(MUTED),
            "Disables blatant modules, clamps the rest",
        );
        let toggle = [card_x + card_w - 52.0, y + 13.0, 40.0, 22.0];
        draw_switch(
            ui,
            toggle[0],
            toggle[1],
            if cfg.legit_mode { 1.0 } else { 0.0 },
            hit(cursor, toggle),
            page,
        );
    }
    y += 56.0;
    ui.text(Face::Mono, 9.0, card_x, y, pc(FAINT), "COLOURS");
    y += 20.0;
    let swatches_w = COLOR_PRESETS.len() as f32 * 18.0 + (COLOR_PRESETS.len() as f32 - 1.0) * 6.0;
    for (i, label) in COLOR_ROWS.iter().enumerate() {
        if y + 48.0 >= top && y <= bottom {
            ui.rounded(card_x, y, card_w, 48.0, 10.0, pc(RAISED));
            ui.border(card_x, y, card_w, 48.0, 10.0, pc(BORDER));
            ui.text(Face::Medium, 12.5, card_x + 12.0, y + 9.0, pc(SILVER), label);
            let current = match i {
                0 => cfg.esp_color,
                1 => cfg.player_color,
                2 => cfg.storage_color,
                _ => cfg.item_color,
            };
            let mut sx = card_x + card_w - 12.0 - swatches_w;
            for preset in COLOR_PRESETS {
                let selected = preset == current;
                let hov = hit(cursor, [sx, y + 15.0, 18.0, 18.0]);
                ui.rounded(sx, y + 15.0, 18.0, 18.0, 9.0, with_alpha(ui_theme::color::hex(preset, 255), page));
                let edge = if selected { SILVER } else if hov { FAINT } else { BORDER };
                ui.border(sx - 1.0, y + 14.0, 20.0, 20.0, 10.0, pc(edge));
                sx += 24.0;
            }
        }
        y += 56.0;
    }
    y += 4.0;
    ui.text(Face::Mono, 9.0, card_x, y, pc(FAINT), "TOGGLE KEYS");
    y += 20.0;
    for m in all_mods() {
        if y + 34.0 >= top && y <= bottom {
            ui.rounded(card_x, y, card_w, 34.0, 7.0, pc(RAISED));
            ui.border(card_x, y, card_w, 34.0, 7.0, pc(BORDER));
            ui.text(Face::Regular, 12.0, card_x + 12.0, y + 8.0, pc(SILVER), m.name());
            let bound = cfg.keybinds.get(m.id()).map(String::as_str);
            let label = if state.binding == Some(m) {
                "Press a key...".to_owned()
            } else {
                bound
                    .map(|k| saturn_client::keybinds::display_name(k).plain())
                    .unwrap_or_else(|| "Bind".into())
            };
            let chip = [card_x + card_w - 128.0, y + 6.0, 116.0, 22.0];
            let hov = hit(cursor, chip);
            let edge = if state.binding == Some(m) { ACCENT } else { BORDER };
            ui.rounded(chip[0], chip[1], chip[2], chip[3], 6.0, pc(if hov { SURFACE } else { BACKGROUND }));
            ui.border(chip[0], chip[1], chip[2], chip[3], 6.0, pc(edge));
            let tw = ui.measure(Face::Regular, 11.0, &label);
            let ink = if bound.is_some() || state.binding == Some(m) { SILVER } else { MUTED };
            ui.text(Face::Regular, 11.0, chip[0] + chip[2] - tw - 8.0, chip[1] + 3.0, pc(ink), &label);
        }
        y += 40.0;
    }
    ui.batch.clip_since(
        clip_at,
        (sheet[0] + 4.0) * k,
        top * k,
        (sheet[0] + sheet[2] - 4.0) * k,
        bottom * k,
    );
}

impl Game<'_> {
    /// Right Shift's one global shortcut. Every input path (winit, the control
    /// socket, touch controls, the pad) ends here so a single press never
    /// double-toggles the client back to where it started.
    pub(super) fn toggle_saturn_client(&mut self) {
        if self.screen == Screen::SaturnClient {
            self.close_saturn_client();
        } else {
            let now = Instant::now();
            self.client_ui.previous_screen = Some(self.screen);
            self.client_ui.opened_at = Some(now);
            self.client_ui.page_at = Some(now);
            self.client_ui.last_draw = None;
            self.client_ui.scroll = 0.0;
            self.client_ui.scroll_target = 0.0;
            self.client_ui.settings_open = false;
            self.client_ui.expanded = None;
            self.client_ui.popup_at = None;
            self.client_ui.module_scroll = 0.0;
            self.client_ui.settings_scroll = 0.0;
            self.client_ui.xray_search_active = false;
            self.client_ui.drag_slider = None;
            self.client_ui.closing = None;
            self.screen = Screen::SaturnClient;
            self.capture(false);
        }
    }

    /// J opens the client straight on the Waypoints page.
    pub(super) fn open_waypoints(&mut self) {
        if self.screen != Screen::SaturnClient {
            self.toggle_saturn_client();
        }
        if self.screen == Screen::SaturnClient {
            let now = Instant::now();
            self.client_ui.category = ClientCategory::Waypoints;
            self.client_ui.page_at = Some(now);
            self.client_ui.scroll = 0.0;
            self.client_ui.scroll_target = 0.0;
            self.client_ui.expanded = None;
            self.client_ui.settings_open = false;
        }
    }

    /// Restore the screen the Saturn Client was opened from. The window fades
    /// out on the QUICK token first; a second call finishes it at once.
    pub(super) fn close_saturn_client(&mut self) {
        if self.screen == Screen::SaturnClient
            && self.client_ui.opened_at.is_some()
            && self.client_ui.closing.is_none()
        {
            self.client_ui.closing = Some(Instant::now());
            self.client_ui.binding = None;
            return;
        }
        self.finish_close();
    }

    fn finish_close(&mut self) {
        self.screen = self.client_ui.previous_screen.take().unwrap_or(Screen::Playing);
        self.client_ui.opened_at = None;
        self.client_ui.closing = None;
        self.client_ui.switch_anim = None;
        self.client_ui.master_anim = None;
        self.client_ui.settings_open = false;
        self.client_ui.expanded = None;
        self.client_ui.popup_at = None;
        self.client_ui.xray_search_active = false;
        self.client_ui.drag_slider = None;
        self.capture(self.screen == Screen::Playing && self.title.is_none());
    }

    pub(super) fn saturn_client_save(&mut self) {
        // Normalize the live config too: the strict preset's clamps must hold
        // for this session, not only in the file the next launch reads.
        self.settings.addons.normalize();
        self.settings.addons.sync_client();
        self.settings.save(&Self::options_path());
        // The open world follows the switches at once: xray remeshes and the
        // lightmap/fullbright apply now, no rejoin needed.
        self.apply_settings();
    }

    /// The switch's animated position: glides from the old state over QUICK.
    fn switch_pos(&self, m: Mod, on: bool, now: Instant) -> f32 {
        let target = if on { 1.0 } else { 0.0 };
        if let Some((anim, at)) = self.client_ui.switch_anim
            && anim == m
        {
            let t = now.duration_since(at).as_secs_f32() / saturn_theme::QUICK.secs();
            if t < 1.0 {
                let from = 1.0 - target;
                return from + (target - from) * saturn_theme::QUICK.ease(t);
            }
        }
        target
    }

    pub(super) fn draw_saturn_client(&mut self, batch: &mut HudBatch) {
        let now = Instant::now();
        // The catalogue is large; only the Xray popup needs it, and the cached
        // Arc makes sharing it with the draw free.
        let xray_names =
            (self.client_ui.expanded == Some(Mod::Xray)).then(|| self.xray_ore_names());
        let mut ui = Ui::new(&self.gui.atlas, batch, self.cursor);
        let cursor = ui.cursor;
        let (sw, sh) = (ui.w, ui.h);

        // Open: the veil fades in and the window rises, on the MOVE token.
        let opened = *self.client_ui.opened_at.get_or_insert(now);
        let open_t = now.duration_since(opened).as_secs_f32() / saturn_theme::MOVE.secs();
        // Closing fades the window out on the QUICK token, then hands the
        // screen back.
        let mut open = saturn_theme::MOVE.ease(open_t.min(1.0));
        if let Some(at) = self.client_ui.closing {
            let t = now.duration_since(at).as_secs_f32() / saturn_theme::QUICK.secs();
            if t >= 1.0 {
                self.finish_close();
                return;
            }
            open *= 1.0 - saturn_theme::QUICK.ease(t);
        }
        if open <= 0.001 {
            return;
        }
        let rise = (1.0 - open) * saturn_theme::RISE;

        // Smooth scroll towards the wheel's target.
        let dt = self
            .client_ui
            .last_draw
            .map_or(0.016, |t| now.duration_since(t).as_secs_f32())
            .min(0.1);
        self.client_ui.last_draw = Some(now);

        ui.rounded(0.0, 0.0, sw, sh, 0.0, with_alpha(BACKGROUND, 0.93 * open));
        starfield(&mut ui, now.duration_since(opened).as_secs_f32(), open);

        let mut g = Geom::new(sw, sh);
        g.y += rise;
        let cat = self.client_ui.category;
        let mods = mods_for(cat);
        let cfg = &self.settings.addons.saturn_client;
        let waypoints = (cat == ClientCategory::Waypoints).then(|| self.waypoints_here());
        let enabled_count = match &waypoints {
            Some(list) => list.iter().filter(|(_, w)| w.enabled).count(),
            None => mods.iter().filter(|m| m.on(cfg)).count(),
        };
        let total_h: f32 = match &waypoints {
            Some(list) => (list.len() + 1) as f32 * 66.0 - 8.0,
            None => mods.len() as f32 * 60.0 - 8.0,
        };
        let list_h = g.list_bottom() - g.list_top();
        let max_scroll = (total_h - list_h).max(0.0);
        self.client_ui.scroll_target = self.client_ui.scroll_target.clamp(0.0, max_scroll);
        let scroll = self.client_ui.scroll;
        let target = self.client_ui.scroll_target;
        let scroll = scroll + (target - scroll) * (1.0 - (-12.0 * dt).exp());
        self.client_ui.scroll = if (target - scroll).abs() < 0.1 { target } else { scroll };

        // Page change: the content fades and rises on the same token.
        let page_at = self.client_ui.page_at.unwrap_or(opened);
        let page_t = now.duration_since(page_at).as_secs_f32() / 0.2;
        let page = saturn_theme::MOVE.ease(page_t.min(1.0));
        let pc = |c: u32| with_alpha(c, page);
        let content_y = (1.0 - page) * 6.0;

        // The window: the launcher's page colour, a one-pixel edge, the rail.
        ui.rounded(g.x, g.y, g.w, g.h, 12.0, BACKGROUND);
        ui.border(g.x, g.y, g.w, g.h, 12.0, BORDER);
        ui.rounded(g.x, g.y, g.rail, g.h, 12.0, RAIL);
        ui.rounded(g.x + 12.0, g.y, g.rail - 12.0, g.h, 0.0, RAIL);
        stroke(
            &mut ui,
            [g.x + g.rail, g.y + 1.0],
            [g.x + g.rail, g.y + g.h - 1.0],
            1.0,
            BORDER,
        );

        // The rail's header: the launcher's own icon and wordmark.
        ui_theme::draw_icon(&mut ui, g.x + 22.0, g.y + 25.0, 22.0);
        ui.text(Face::SemiBold, 14.0, g.x + 42.0, g.y + 13.0, SILVER, "Saturn");
        ui.text(Face::Mono, 8.5, g.x + 42.0, g.y + 31.0, FAINT, "CLIENT");

        // The master switch.
        let master = g.master();
        let master_hover = hit(cursor, master);
        if master_hover {
            ui.rounded(master[0], master[1], master[2], master[3], 8.0, SURFACE);
        }
        ui.text(Face::Medium, 12.5, master[0] + 10.0, master[1] + 7.0, SILVER, "Enabled");
        let master_on = self.settings.addons.saturn_client.enabled;
        let master_target = if master_on { 1.0 } else { 0.0 };
        let master_pos = match self.client_ui.master_anim {
            Some(at) => {
                let t = now.duration_since(at).as_secs_f32() / saturn_theme::QUICK.secs();
                if t < 1.0 {
                    let from = 1.0 - master_target;
                    from + (master_target - from) * saturn_theme::QUICK.ease(t)
                } else {
                    master_target
                }
            }
            None => master_target,
        };
        draw_switch(&mut ui, master[0] + master[2] - 40.0, master[1] + 4.0, master_pos, master_hover, 1.0);

        // The category rows: the launcher's navigation.
        for (i, c) in ClientCategory::ALL.iter().enumerate() {
            let row = g.nav(i);
            let selected = *c == cat;
            let hovered = hit(cursor, row);
            if selected || hovered {
                let fill = if selected { RAISED } else { SURFACE };
                ui.rounded(row[0], row[1], row[2], row[3], 8.0, fill);
            }
            if selected {
                ui.rounded(row[0], row[1] + row[3] * 0.5 - 9.0, 2.0, 18.0, 1.0, ACCENT);
            }
            let ink = if selected || hovered { SILVER } else { MUTED };
            cat_icon(
                &mut ui,
                row[0] + 8.0,
                row[1] + row[3] * 0.5 - 9.0,
                *c,
                if selected { ACCENT } else { ink },
            );
            ui.text(Face::Regular, 13.0, row[0] + 34.0, row[1] + row[3] * 0.5 - 9.0, ink, c.nav_label());
            if *c == ClientCategory::Waypoints && row[2] >= 122.0 {
                ui.text_centered(
                    Face::Mono,
                    8.0,
                    row[0] + row[2] - 12.0,
                    row[1] + row[3] * 0.5 - 5.5,
                    if selected { pc(ACCENT) } else { pc(FAINT) },
                    "J",
                );
            }
        }
        ui.text_centered(
            Face::Mono,
            9.0,
            g.x + g.rail * 0.5,
            g.y + g.h - 22.0,
            FAINT,
            "RSHIFT / ESC",
        );

        // The content header.
        let cx = g.x + g.rail;
        ui.text(Face::SemiBold, 16.0, cx + 16.0, g.y + 14.0 + content_y, pc(SILVER), cat.title());
        let subtitle = match &waypoints {
            Some(list) => format!("{enabled_count} of {} visible", list.len()),
            None => format!("{enabled_count} of {} enabled", mods.len()),
        };
        ui.text(
            Face::Regular,
            10.5,
            cx + 16.0,
            g.y + 38.0 + content_y,
            pc(MUTED),
            &subtitle,
        );
        // The client's own settings (binds and colours), behind a gear where
        // the old badge sat.
        let gear = [g.x + g.w - 44.0, g.y + 16.0 + content_y, 28.0, 28.0];
        let gear_hover = hit(cursor, gear);
        let gear_fill = if self.client_ui.settings_open {
            RAISED
        } else if gear_hover {
            SURFACE
        } else {
            BACKGROUND
        };
        ui.rounded(gear[0], gear[1], gear[2], gear[3], 8.0, pc(gear_fill));
        ui.border(gear[0], gear[1], gear[2], gear[3], 8.0, pc(BORDER));
        gear_icon(&mut ui, gear[0] + 7.0, gear[1] + 7.0, 14.0, pc(if self.client_ui.settings_open || gear_hover { SILVER } else { MUTED }));
        ui.rounded(cx + 12.0, g.y + 62.0, g.w - g.rail - 24.0, 1.0, 0.0, BORDER);

        // The module cards, clipped to the list. Every one is the same
        // height; a gear opens its settings in a popup over the list.
        let k = ui.density / ui.batch.scale;
        let clip_at = ui.batch.vertices.len();
        let card_x = g.card_x();
        let card_w = g.card_w();
        let mut item_y = g.list_top() - self.client_ui.scroll + content_y;
        if let Some(list) = &waypoints {
            let ch = WAYPOINT_CARD_H;
            if item_y + ch >= g.list_top() && item_y <= g.list_bottom() {
                let hovered = hit(cursor, [card_x, item_y, card_w, ch]);
                ui.rounded(card_x, item_y, card_w, ch, 10.0, pc(if hovered { RAISED } else { SURFACE }));
                ui.border(card_x, item_y, card_w, ch, 10.0, pc(if hovered { mix(BORDER, ACCENT, 0.45) } else { BORDER }));
                let plus = [card_x + 12.0, item_y + 18.0, 20.0, 20.0];
                ui.rounded(plus[0], plus[1], plus[2], plus[3], 10.0, pc(SELECTED));
                stroke(&mut ui, [plus[0] + 6.0, plus[1] + 10.0], [plus[0] + 14.0, plus[1] + 10.0], 1.4, pc(ACCENT));
                stroke(&mut ui, [plus[0] + 10.0, plus[1] + 6.0], [plus[0] + 10.0, plus[1] + 14.0], 1.4, pc(ACCENT));
                ui.text(Face::Medium, 12.5, card_x + 42.0, item_y + 20.0, pc(if hovered { SILVER } else { MUTED }), "Add waypoint here");
            }
            item_y += WAYPOINT_ROW;
            for (_, w) in list {
                if item_y + ch >= g.list_top() && item_y <= g.list_bottom() {
                    let hovered = hit(cursor, [card_x, item_y, card_w, ch]);
                    ui.rounded(card_x, item_y, card_w, ch, 10.0, pc(if hovered { RAISED } else { SURFACE }));
                    ui.border(card_x, item_y, card_w, ch, 10.0, pc(if w.enabled { mix(BORDER, ACCENT, 0.35) } else { BORDER }));
                    ui.rounded(card_x + 12.0, item_y + 12.0, 6.0, 6.0, 3.0, pc(waypoint_tint(w.color)));
                    ui.text(Face::Medium, 12.5, card_x + 26.0, item_y + 7.0, pc(SILVER), &w.name);
                    let dim = w.dimension.rsplit(':').next().unwrap_or(&w.dimension);
                    let dim = match dim {
                        "overworld" => "Overworld",
                        "the_nether" => "Nether",
                        "the_end" => "End",
                        other => other,
                    };
                    ui.text(
                        Face::Mono,
                        10.0,
                        card_x + 26.0,
                        item_y + 24.0,
                        pc(MUTED),
                        &format!("X {:.0}  Y {:.0}  Z {:.0}   {dim}", w.position[0], w.position[1], w.position[2]),
                    );
                    let toggle = [card_x + card_w - 52.0, item_y + 8.0, 40.0, 22.0];
                    let toggle_hover = hit(cursor, toggle);
                    draw_switch(&mut ui, toggle[0], toggle[1], if w.enabled { 1.0 } else { 0.0 }, toggle_hover, page);
                    let del = [card_x + card_w - 86.0, item_y + 8.0, 26.0, 20.0];
                    let del_hover = hit(cursor, del);
                    ui.rounded(del[0], del[1], del[2], del[3], 5.0, pc(if del_hover { mix(SURFACE, DANGER, 0.22) } else { SURFACE }));
                    ui.border(del[0], del[1], del[2], del[3], 5.0, pc(if del_hover { DANGER } else { BORDER }));
                    ui.text_centered(Face::Mono, 8.5, del[0] + del[2] * 0.5, del[1] + 6.0, pc(DANGER), "DEL");
                    if card_w >= 400.0 {
                        let bx = card_x + 12.0;
                        let by = item_y + 34.0;
                        for (i, label) in ["-X", "+X", "-Y", "+Y", "-Z", "+Z"].iter().enumerate() {
                            let x = bx + WAYPOINT_STEP_X[i];
                            let hot = hit(cursor, [x, by, WAYPOINT_BTN_W, WAYPOINT_BTN_H]);
                            ui.rounded(x, by, WAYPOINT_BTN_W, WAYPOINT_BTN_H, 5.0, pc(if hot { SELECTED } else { SURFACE }));
                            ui.border(x, by, WAYPOINT_BTN_W, WAYPOINT_BTN_H, 5.0, pc(if hot { ACCENT } else { BORDER }));
                            ui.text_centered(Face::Mono, 9.0, x + WAYPOINT_BTN_W * 0.5, by + 4.0, pc(if hot { SILVER } else { MUTED }), label);
                        }
                        let here = [bx + 186.0, by, 64.0, WAYPOINT_BTN_H];
                        let hot = hit(cursor, here);
                        ui.rounded(here[0], here[1], here[2], here[3], 5.0, pc(if hot { SELECTED } else { SURFACE }));
                        ui.border(here[0], here[1], here[2], here[3], 5.0, pc(if hot { ACCENT } else { BORDER }));
                        ui.text_centered(Face::Mono, 8.5, here[0] + here[2] * 0.5, here[1] + 6.0, pc(if hot { SILVER } else { MUTED }), "MOVE HERE");
                    } else {
                        let here = [card_x + 12.0, item_y + 34.0, 64.0, WAYPOINT_BTN_H];
                        let hot = hit(cursor, here);
                        ui.rounded(here[0], here[1], here[2], here[3], 5.0, pc(if hot { SELECTED } else { SURFACE }));
                        ui.border(here[0], here[1], here[2], here[3], 5.0, pc(if hot { ACCENT } else { BORDER }));
                        ui.text_centered(Face::Mono, 8.5, here[0] + here[2] * 0.5, here[1] + 6.0, pc(if hot { SILVER } else { MUTED }), "MOVE HERE");
                    }
                }
                item_y += WAYPOINT_ROW;
            }
        } else {
        for m in mods {
            let m = *m;
            let ch = 52.0;
            if item_y + ch >= g.list_top() && item_y <= g.list_bottom() {
                let on = m.on(cfg);
                let hovered = hit(cursor, [card_x, item_y, card_w, ch]);
                let open = self.client_ui.expanded == Some(m);
                // Cards ease under the cursor rather than snapping.
                let heat = {
                    let h = self.client_ui.card_hover.entry(m).or_insert(0.0);
                    let target = if hovered || open { 1.0 } else { 0.0 };
                    *h += (target - *h) * (1.0 - (-16.0 * dt).exp());
                    if (*h - target).abs() < 0.01 {
                        *h = target;
                    }
                    *h
                };
                let fill = mix(mix(SURFACE, RAISED, heat), SELECTED, if open { 0.55 } else { 0.0 });
                ui.rounded(card_x, item_y, card_w, ch, 10.0, pc(fill));
                ui.border(card_x, item_y, card_w, ch, 10.0, pc(mix(BORDER, ACCENT, heat * 0.45)));
                if on {
                    ui.rounded(card_x, item_y + 8.0, 2.0, ch - 16.0, 1.0, pc(ACCENT));
                } else if heat > 0.01 {
                    ui.rounded(card_x, item_y + 15.0, 2.0, (ch - 30.0) * heat, 1.0, pc(FAINT));
                }
                ui.text(Face::Medium, 13.0, card_x + 12.0, item_y + 7.0, pc(SILVER), m.name());
                ui.text(Face::Regular, 10.5, card_x + 12.0, item_y + 27.0, pc(MUTED), m.desc());
                let pos = self.switch_pos(m, on, now);
                let sw_hover = hit(cursor, [card_x + card_w - 52.0, item_y + 15.0, 40.0, 22.0]);
                draw_switch(&mut ui, card_x + card_w - 52.0, item_y + 15.0, pos, sw_hover, page);
                if has_settings(m) {
                    let gb = [card_x + card_w - 78.0, item_y + 16.0, 20.0, 20.0];
                    let gb_hover = hit(cursor, gb);
                    ui.rounded(gb[0], gb[1], gb[2], gb[3], 5.0, pc(if open || gb_hover { BACKGROUND } else { SURFACE }));
                    ui.border(gb[0], gb[1], gb[2], gb[3], 5.0, pc(if open { ACCENT } else { BORDER }));
                    gear_icon(&mut ui, gb[0] + 4.0, gb[1] + 4.0, 12.0, pc(if open || gb_hover { SILVER } else { FAINT }));
                }
            }
            item_y += ch + 8.0;
        }
        }
        ui.batch.clip_since(
            clip_at,
            (cx + 8.0) * k,
            g.list_top() * k,
            (g.x + g.w - 8.0) * k,
            g.list_bottom() * k,
        );

        // A module's settings popup over the list.
        if let Some(m) = self.client_ui.expanded {
            // The popup's own list clamps before reading it.
            let names = xray_names.as_deref().map(Vec::as_slice).unwrap_or(&[]);
            let visible = xray_visible(names, &self.client_ui.xray_search);
            let content = popup_content(m, visible.len());
            let view = (g.list_bottom() - g.list_top() - 62.0).max(60.0);
            self.client_ui.module_scroll = self
                .client_ui
                .module_scroll
                .clamp(0.0, (content - view).max(0.0));
            let draw_icon = |batch: &mut HudBatch, stack: &ItemStack, x: f32, y: f32| {
                self.draw_item_model(batch, stack, x, y);
            };
            draw_module_popup(&mut ui, &g, &self.client_ui, cfg, cursor, page, names, m, &draw_icon);
        }

        // The client's own settings sheet: binds and colours.
        if self.client_ui.settings_open {
            draw_settings_sheet(&mut ui, &g, &mut self.client_ui, cfg, cursor, page, content_y);
        }

        // The scrollbar.
        if total_h > list_h {
            let sb_x = g.x + g.w - 10.0;
            ui.rounded(sb_x, g.list_top(), 3.0, list_h, 1.5, RAISED);
            let thumb_h = (list_h * list_h / total_h).max(24.0);
            let sb_y = g.list_top()
                + (self.client_ui.scroll / (total_h - list_h)) * (list_h - thumb_h);
            ui.rounded(sb_x, sb_y, 3.0, thumb_h, 1.5, FAINT);
        }
        ui.finish();
    }

    pub(super) fn saturn_client_click(&mut self) -> Result<()> {
        let size = self
            .renderer
            .as_ref()
            .map_or([1280, 720], |r| [r.config.width, r.config.height]);
        let mut batch = HudBatch::new(size);
        let (w, h, cursor) = {
            let ui = Ui::new(&self.gui.atlas, &mut batch, self.cursor);
            (ui.w, ui.h, ui.cursor)
        };
        let g = Geom::new(w, h);
        let now = Instant::now();
        let xray_names =
            (self.client_ui.expanded == Some(Mod::Xray)).then(|| self.xray_ore_names());

        if !hit(cursor, [g.x, g.y, g.w, g.h]) {
            self.close_saturn_client();
            return Ok(());
        }

        let master = g.master();
        if hit(cursor, master) {
            self.settings.addons.saturn_client.enabled = !self.settings.addons.saturn_client.enabled;
            self.client_ui.master_anim = Some(now);
            self.saturn_client_save();
            return Ok(());
        }

        for (i, c) in ClientCategory::ALL.iter().enumerate() {
            if hit(cursor, g.nav(i)) {
                if *c != self.client_ui.category {
                    self.client_ui.category = *c;
                    self.client_ui.page_at = Some(now);
                    self.client_ui.scroll = 0.0;
                    self.client_ui.scroll_target = 0.0;
                    self.client_ui.expanded = None;
                    self.client_ui.popup_at = None;
                    self.client_ui.settings_open = false;
                }
                return Ok(());
            }
        }

        let cat = self.client_ui.category;
        let card_x = g.card_x();
        let card_w = g.card_w();

        // The header gear: the client's own settings sheet.
        let gear = [g.x + g.w - 44.0, g.y + 16.0, 28.0, 28.0];
        if hit(cursor, gear) {
            self.client_ui.settings_open = !self.client_ui.settings_open;
            self.client_ui.binding = None;
            return Ok(());
        }

        // The sheet's own clicks: close, colours, binds.
        if self.client_ui.settings_open {
            let sheet = [card_x, g.list_top(), card_w, g.list_bottom() - g.list_top()];
            let (w0, h0) = (sheet[0] + sheet[2] - 40.0, sheet[1] + 10.0);
            if hit(cursor, [w0, h0, 24.0, 24.0]) || !hit(cursor, sheet) {
                self.client_ui.settings_open = false;
                return Ok(());
            }
            let top = sheet[1] + 56.0;
            let bottom = sheet[1] + sheet[3] - 10.0;
            let mut y = top - self.client_ui.settings_scroll;
            let strict = [sheet[0] + 12.0, y, sheet[2] - 24.0, 48.0];
            if y + 48.0 >= top && y <= bottom && hit(cursor, strict) {
                let cfg = &mut self.settings.addons.saturn_client;
                cfg.legit_mode = !cfg.legit_mode;
                // The save normalizes, which applies the clamps.
                self.saturn_client_save();
                return Ok(());
            }
            y += 56.0;
            y += 20.0;
            let swatches_w =
                COLOR_PRESETS.len() as f32 * 18.0 + (COLOR_PRESETS.len() as f32 - 1.0) * 6.0;
            for i in 0..COLOR_ROWS.len() {
                if y + 48.0 >= top && y <= bottom {
                    let mut sx = sheet[0] + sheet[2] - 12.0 - swatches_w;
                    for preset in COLOR_PRESETS {
                        if hit(cursor, [sx, y + 15.0, 18.0, 18.0]) {
                            let cfg = &mut self.settings.addons.saturn_client;
                            match i {
                                0 => cfg.esp_color = preset,
                                1 => cfg.player_color = preset,
                                2 => cfg.storage_color = preset,
                                _ => cfg.item_color = preset,
                            }
                            self.saturn_client_save();
                            return Ok(());
                        }
                        sx += 24.0;
                    }
                }
                y += 56.0;
            }
            y += 4.0 + 20.0;
            for m in all_mods() {
                if y + 34.0 >= top && y <= bottom {
                    let chip = [sheet[0] + sheet[2] - 128.0, y + 6.0, 116.0, 22.0];
                    if hit(cursor, chip) {
                        self.client_ui.binding = if self.client_ui.binding == Some(m) {
                            None
                        } else {
                            Some(m)
                        };
                        return Ok(());
                    }
                }
                y += 40.0;
            }
            return Ok(());
        }

        let mods = mods_for(cat);

        // A module's settings popup takes the press first.
        if let Some(m) = self.client_ui.expanded {
            let names = xray_names.as_deref().map(Vec::as_slice).unwrap_or(&[]);
            return self.module_popup_click(&g, cursor, names, m, now);
        }

        if cat == ClientCategory::Waypoints {
            return self.waypoints_click(&g, cursor);
        }

        let mut item_y = g.list_top() - self.client_ui.scroll;
        for m in mods {
            let m = *m;
            let ch = 52.0;
            if item_y + ch >= g.list_top() && item_y <= g.list_bottom() {
                if has_settings(m) {
                    let gb = [card_x + card_w - 78.0, item_y + 16.0, 20.0, 20.0];
                    if hit(cursor, gb) {
                        self.client_ui.expanded = Some(m);
                        self.client_ui.popup_at = Some(now);
                        self.client_ui.module_scroll = 0.0;
                        self.client_ui.xray_search_active = false;
                        self.client_ui.settings_open = false;
                        return Ok(());
                    }
                }
                let switch = [card_x + card_w - 52.0, item_y + 15.0, 40.0, 22.0];
                if hit(cursor, switch) || hit(cursor, [card_x, item_y, card_w, 44.0]) {
                    m.flip(&mut self.settings.addons.saturn_client);
                    self.client_ui.switch_anim = Some((m, now));
                    self.saturn_client_save();
                    return Ok(());
                }
            }
            item_y += ch + 8.0;
        }
        Ok(())
    }

    /// Every waypoint this save or server owns. Entries with no world tag
    /// predate per-world storage and stay visible everywhere.
    fn waypoints_here(&self) -> Vec<(usize, Waypoint)> {
        if self.title.is_some() {
            return Vec::new();
        }
        self.settings
            .addons
            .waypoints
            .iter()
            .cloned()
            .enumerate()
            .filter(|(_, w)| w.world.is_empty() || w.world == self.waypoint_world)
            .collect()
    }

    fn player_position(&self) -> Option<[f64; 3]> {
        self.player
            .as_ref()
            .map(|p| [p.position.x, p.position.y, p.position.z])
    }

    fn add_waypoint_here(&mut self) {
        let Some(position) = self.player_position() else {
            return;
        };
        const COLORS: [[u8; 3]; 6] = [
            [157, 184, 195],
            [88, 166, 255],
            [102, 214, 138],
            [255, 209, 102],
            [255, 123, 114],
            [180, 109, 255],
        ];
        let total = self.settings.addons.waypoints.len();
        self.settings.addons.waypoints.push(Waypoint {
            name: format!("Waypoint {}", self.waypoints_here().len() + 1),
            world: self.waypoint_world.clone(),
            dimension: self.dim.id().to_owned(),
            position,
            color: COLORS[total % COLORS.len()],
            enabled: true,
        });
        self.saturn_client_save();
    }

    /// Press handling for the Waypoints page: add, toggle, delete, nudge a
    /// coordinate, or pull a waypoint to the player.
    fn waypoints_click(&mut self, g: &Geom, cursor: (f32, f32)) -> Result<()> {
        let list = self.waypoints_here();
        let card_x = g.card_x();
        let card_w = g.card_w();
        let mut item_y = g.list_top() - self.client_ui.scroll;
        let visible =
            |y: f32| y + WAYPOINT_CARD_H >= g.list_top() && y <= g.list_bottom();
        if visible(item_y) && hit(cursor, [card_x, item_y, card_w, WAYPOINT_CARD_H]) {
            self.add_waypoint_here();
            return Ok(());
        }
        item_y += WAYPOINT_ROW;
        let mut changed = false;
        let mut removed = None;
        for (index, _) in &list {
            if visible(item_y) {
                if hit(cursor, [card_x + card_w - 86.0, item_y + 8.0, 26.0, 20.0]) {
                    removed = Some(*index);
                    break;
                }
                if hit(cursor, [card_x + card_w - 52.0, item_y + 8.0, 40.0, 22.0]) {
                    if let Some(slot) = self.settings.addons.waypoints.get_mut(*index) {
                        slot.enabled = !slot.enabled;
                    }
                    changed = true;
                    break;
                }
                let by = item_y + 34.0;
                let bx = card_x + 12.0;
                let mut step = None;
                if card_w >= 400.0 {
                    for (i, axis, delta) in [
                        (0usize, 0usize, -1.0f64),
                        (1, 0, 1.0),
                        (2, 1, -1.0),
                        (3, 1, 1.0),
                        (4, 2, -1.0),
                        (5, 2, 1.0),
                    ] {
                        if hit(
                            cursor,
                            [bx + WAYPOINT_STEP_X[i], by, WAYPOINT_BTN_W, WAYPOINT_BTN_H],
                        ) {
                            step = Some((axis, delta));
                            break;
                        }
                    }
                }
                let here = if card_w >= 400.0 {
                    [bx + 186.0, by, 64.0, WAYPOINT_BTN_H]
                } else {
                    [bx, by, 64.0, WAYPOINT_BTN_H]
                };
                if let Some((axis, delta)) = step {
                    if let Some(slot) = self.settings.addons.waypoints.get_mut(*index) {
                        slot.position[axis] += delta;
                    }
                    changed = true;
                    break;
                }
                if hit(cursor, here) {
                    if let Some(position) = self.player_position() {
                        if let Some(slot) = self.settings.addons.waypoints.get_mut(*index) {
                            slot.position = position;
                        }
                        changed = true;
                    }
                    break;
                }
            }
            item_y += WAYPOINT_ROW;
        }
        if let Some(index) = removed {
            if index < self.settings.addons.waypoints.len() {
                self.settings.addons.waypoints.remove(index);
            }
            changed = true;
        }
        if changed {
            self.saturn_client_save();
        }
        Ok(())
    }

    /// The module settings popup's press: close, chips, sliders and Xray's
    /// block list. True when the popup took it.
    /// One popup slider row: a press applies its value, and a drag keeps
    /// following the cursor. True when the press landed on the slider.
    #[allow(clippy::too_many_arguments)]
    fn popup_slider(
        &mut self,
        cursor: (f32, f32),
        x: f32,
        y: f32,
        w: f32,
        value: f32,
        def: SliderDef,
        m: Mod,
        row: u8,
        set: fn(&mut SaturnClientModules, f32),
    ) -> bool {
        match slider_hit(cursor, x, y, w, value, def) {
            SliderHit::None => false,
            SliderHit::Set(v) => {
                set(&mut self.settings.addons.saturn_client, v);
                self.saturn_client_save();
                true
            }
            SliderHit::Drag(v) => {
                set(&mut self.settings.addons.saturn_client, v);
                self.client_ui.drag_slider = Some(DragSlider {
                    kind: DragKind::Extra(m, row),
                    track: [x, y, w - 120.0, 16.0],
                    min: def.min,
                    max: def.max,
                    step: def.step,
                });
                true
            }
        }
    }

    fn module_popup_click(
        &mut self,
        g: &Geom,
        cursor: (f32, f32),
        names: &[String],
        m: Mod,
        now: Instant,
    ) -> Result<()> {
        use saturn_client::addon_config::{
            AimMode, FlightMode, KillauraTargets, NoFallMode, NukerFilter, ScaffoldMode, TargetSort,
            TracerStart, XrayMode,
        };
        let sheet = [
            g.card_x(),
            g.list_top(),
            g.card_w(),
            g.list_bottom() - g.list_top(),
        ];
        let (w0, h0) = (sheet[0] + sheet[2] - 40.0, sheet[1] + 10.0);
        if hit(cursor, [w0, h0, 24.0, 24.0]) || !hit(cursor, sheet) {
            self.client_ui.expanded = None;
            self.client_ui.popup_at = None;
            self.client_ui.xray_search_active = false;
            return Ok(());
        }
        if m == Mod::Killaura
            && sheet[2] >= 330.0
            && hit(
                cursor,
                [sheet[0] + sheet[2] - 116.0, sheet[1] + 11.0, 70.0, 22.0],
            )
        {
            let cfg = &mut self.settings.addons.saturn_client;
            cfg.killaura_aim = AimMode::Smooth;
            cfg.killaura_smooth = 20.0;
            cfg.killaura_line_of_sight = true;
            cfg.killaura_jitter = true;
            cfg.killaura_ready_only = true;
            cfg.killaura_sort = TargetSort::Angle;
            cfg.killaura_range = 3.0;
            cfg.killaura_cps = 8.0;
            cfg.triggerbot_delay = 3.0;
            cfg.triggerbot_cps = 8.0;
            cfg.triggerbot_jitter = true;
            cfg.criticals = false;
            cfg.reach_distance = 3.0;
            self.saturn_client_save();
            return Ok(());
        }
        let top = sheet[1] + 52.0;
        let x = sheet[0] + 84.0;
        let w = sheet[2] - 98.0;
        let visible = xray_visible(names, &self.client_ui.xray_search);
        let mut y = top - self.client_ui.module_scroll + 4.0;
        match m {
            Mod::Xray => {
                for (i, cw) in [(0usize, 68.0f32), (1, 74.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 74.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        let cfg = &mut self.settings.addons.saturn_client;
                        cfg.xray_mode = if i == 0 {
                            XrayMode::Classic
                        } else {
                            XrayMode::Highlight
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                if hit(cursor, [x, y - 2.0, w, 22.0]) {
                    self.client_ui.xray_search_active = true;
                    return Ok(());
                }
                y += 30.0;
                for name in visible {
                    if hit(cursor, [x, y, w, 24.0]) {
                        let cfg = &mut self.settings.addons.saturn_client;
                        // Picks replace the default ore set: checking one
                        // block shows only that block.
                        if let Some(pos) = cfg.xray_ores.iter().position(|n| n == name) {
                            cfg.xray_ores.remove(pos);
                        } else {
                            cfg.xray_ores.push(name.clone());
                            cfg.xray_ores.sort();
                        }
                        self.saturn_client_save();
                        return Ok(());
                    }
                    y += 26.0;
                }
            }
            Mod::Killaura => {
                for (i, cw) in [(0usize, 44.0f32), (1, 62.0), (2, 52.0)] {
                    let cx = x + [0.0, 50.0, 118.0][i];
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        let cfg = &mut self.settings.addons.saturn_client;
                        cfg.killaura_targets = match i {
                            0 => KillauraTargets::All,
                            1 => KillauraTargets::Players,
                            _ => KillauraTargets::Mobs,
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                for (i, cw) in [(0usize, 58.0f32), (1, 66.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 64.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.killaura_aim = if i == 0 {
                            AimMode::Silent
                        } else {
                            AimMode::Smooth
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                let smooth = self.settings.addons.saturn_client.killaura_smooth;
                let def = SliderDef::new(5.0, 90.0, 1.0, "deg", 0);
                match slider_hit(cursor, x + 64.0, y, w - 64.0, smooth, def) {
                    SliderHit::None => {}
                    SliderHit::Set(v) => {
                        self.settings.addons.saturn_client.killaura_smooth = v;
                        self.saturn_client_save();
                        return Ok(());
                    }
                    SliderHit::Drag(v) => {
                        self.settings.addons.saturn_client.killaura_smooth = v;
                        self.client_ui.drag_slider = Some(DragSlider {
                            kind: DragKind::Extra(Mod::Killaura, 2),
                            track: [x + 64.0, y, (w - 64.0) - 120.0, 16.0],
                            min: def.min,
                            max: def.max,
                            step: def.step,
                        });
                        return Ok(());
                    }
                }
                y += 30.0;
                let (range, cps) = (self.settings.addons.saturn_client.killaura_range, self.settings.addons.saturn_client.killaura_cps);
                let def = SliderDef::new(2.0, 3.0, 0.1, "m", 1);
                match slider_hit(cursor, x + 64.0, y, w - 64.0, range, def) {
                    SliderHit::None => {}
                    SliderHit::Set(v) => {
                        self.settings.addons.saturn_client.killaura_range = v;
                        self.saturn_client_save();
                        return Ok(());
                    }
                    SliderHit::Drag(v) => {
                        self.settings.addons.saturn_client.killaura_range = v;
                        self.client_ui.drag_slider = Some(DragSlider {
                            kind: DragKind::Extra(Mod::Killaura, 0),
                            track: [x + 64.0, y, (w - 64.0) - 120.0, 16.0],
                            min: def.min,
                            max: def.max,
                            step: def.step,
                        });
                        return Ok(());
                    }
                }
                y += 30.0;
                let def = SliderDef::new(1.0, 20.0, 1.0, "/s", 0);
                match slider_hit(cursor, x + 64.0, y, w - 64.0, cps, def) {
                    SliderHit::None => {}
                    SliderHit::Set(v) => {
                        self.settings.addons.saturn_client.killaura_cps = v;
                        self.saturn_client_save();
                        return Ok(());
                    }
                    SliderHit::Drag(v) => {
                        self.settings.addons.saturn_client.killaura_cps = v;
                        self.client_ui.drag_slider = Some(DragSlider {
                            kind: DragKind::Extra(Mod::Killaura, 1),
                            track: [x + 64.0, y, (w - 64.0) - 120.0, 16.0],
                            min: def.min,
                            max: def.max,
                            step: def.step,
                        });
                        return Ok(());
                    }
                }
                y += 30.0;
                for (i, cw) in [(0usize, 70.0f32), (1, 54.0), (2, 50.0)] {
                    let cx = x + [0.0, 76.0, 136.0][i];
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.killaura_sort = match i {
                            0 => TargetSort::Distance,
                            1 => TargetSort::Health,
                            _ => TargetSort::Angle,
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                for (i, cw) in [(0usize, 44.0f32), (1, 40.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 50.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.killaura_line_of_sight = i == 1;
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                for (i, cw) in [(0usize, 44.0f32), (1, 40.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 50.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.killaura_jitter = i == 1;
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                for (i, cw) in [(0usize, 44.0f32), (1, 40.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 50.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.killaura_ready_only = i == 1;
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
            }
            Mod::Triggerbot => {
                for (i, cw) in [(0usize, 44.0f32), (1, 62.0), (2, 52.0)] {
                    let cx = x + [0.0, 50.0, 118.0][i];
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        let cfg = &mut self.settings.addons.saturn_client;
                        cfg.triggerbot_targets = match i {
                            0 => KillauraTargets::All,
                            1 => KillauraTargets::Players,
                            _ => KillauraTargets::Mobs,
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                let cps = self.settings.addons.saturn_client.triggerbot_cps;
                let def = SliderDef::new(1.0, 20.0, 1.0, "/s", 0);
                match slider_hit(cursor, x + 64.0, y, w - 64.0, cps, def) {
                    SliderHit::None => {}
                    SliderHit::Set(v) => {
                        self.settings.addons.saturn_client.triggerbot_cps = v;
                        self.saturn_client_save();
                        return Ok(());
                    }
                    SliderHit::Drag(v) => {
                        self.settings.addons.saturn_client.triggerbot_cps = v;
                        self.client_ui.drag_slider = Some(DragSlider {
                            kind: DragKind::Extra(Mod::Triggerbot, 0),
                            track: [x + 64.0, y, (w - 64.0) - 120.0, 16.0],
                            min: def.min,
                            max: def.max,
                            step: def.step,
                        });
                        return Ok(());
                    }
                }
                y += 30.0;
                let delay = self.settings.addons.saturn_client.triggerbot_delay;
                let def = SliderDef::new(0.0, 10.0, 1.0, "t", 0);
                match slider_hit(cursor, x + 64.0, y, w - 64.0, delay, def) {
                    SliderHit::None => {}
                    SliderHit::Set(v) => {
                        self.settings.addons.saturn_client.triggerbot_delay = v;
                        self.saturn_client_save();
                        return Ok(());
                    }
                    SliderHit::Drag(v) => {
                        self.settings.addons.saturn_client.triggerbot_delay = v;
                        self.client_ui.drag_slider = Some(DragSlider {
                            kind: DragKind::Extra(Mod::Triggerbot, 1),
                            track: [x + 64.0, y, (w - 64.0) - 120.0, 16.0],
                            min: def.min,
                            max: def.max,
                            step: def.step,
                        });
                        return Ok(());
                    }
                }
                y += 30.0;
                for (i, cw) in [(0usize, 44.0f32), (1, 40.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 50.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.triggerbot_jitter = i == 1;
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
            }
            Mod::Tracers => {
                for (i, cw) in [(0usize, 70.0f32), (1, 82.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 76.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        let cfg = &mut self.settings.addons.saturn_client;
                        cfg.tracer_start = if i == 0 {
                            TracerStart::Camera
                        } else {
                            TracerStart::Crosshair
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                let (width, distance) = (
                    self.settings.addons.saturn_client.tracer_width,
                    self.settings.addons.saturn_client.esp_distance,
                );
                let def = SliderDef::new(0.5, 4.0, 0.1, "", 1);
                match slider_hit(cursor, x + 64.0, y, w - 64.0, width, def) {
                    SliderHit::None => {}
                    SliderHit::Set(v) => {
                        self.settings.addons.saturn_client.tracer_width = v;
                        self.saturn_client_save();
                        return Ok(());
                    }
                    SliderHit::Drag(v) => {
                        self.settings.addons.saturn_client.tracer_width = v;
                        self.client_ui.drag_slider = Some(DragSlider {
                            kind: DragKind::Extra(Mod::Tracers, 0),
                            track: [x + 64.0, y, (w - 64.0) - 120.0, 16.0],
                            min: def.min,
                            max: def.max,
                            step: def.step,
                        });
                        return Ok(());
                    }
                }
                y += 30.0;
                let def = SliderDef::new(16.0, 256.0, 8.0, "m", 0);
                match slider_hit(cursor, x + 64.0, y, w - 64.0, distance, def) {
                    SliderHit::None => {}
                    SliderHit::Set(v) => {
                        self.settings.addons.saturn_client.esp_distance = v;
                        self.saturn_client_save();
                        return Ok(());
                    }
                    SliderHit::Drag(v) => {
                        self.settings.addons.saturn_client.esp_distance = v;
                        self.client_ui.drag_slider = Some(DragSlider {
                            kind: DragKind::Extra(Mod::Tracers, 1),
                            track: [x + 64.0, y, (w - 64.0) - 120.0, 16.0],
                            min: def.min,
                            max: def.max,
                            step: def.step,
                        });
                        return Ok(());
                    }
                }
            }
            Mod::HitboxExpander => {
                let expand = self.settings.addons.saturn_client.hitbox_expand;
                let def = SliderDef::new(0.1, 2.0, 0.1, "m", 1);
                match slider_hit(cursor, x + 64.0, y, w - 64.0, expand, def) {
                    SliderHit::None => {}
                    SliderHit::Set(v) => {
                        self.settings.addons.saturn_client.hitbox_expand = v;
                        self.saturn_client_save();
                        return Ok(());
                    }
                    SliderHit::Drag(v) => {
                        self.settings.addons.saturn_client.hitbox_expand = v;
                        self.client_ui.drag_slider = Some(DragSlider {
                            kind: DragKind::Extra(Mod::HitboxExpander, 0),
                            track: [x + 64.0, y, (w - 64.0) - 120.0, 16.0],
                            min: def.min,
                            max: def.max,
                            step: def.step,
                        });
                        return Ok(());
                    }
                }
            }
            Mod::Hitboxes => {
                for (i, cw) in [(0usize, 74.0f32), (1, 62.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 80.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.hitbox_mode = if i == 0 {
                            ReachMode::Crosshair
                        } else {
                            ReachMode::Nearby
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
            }
            Mod::Flight => {
                for (i, cw) in [(0usize, 66.0f32), (1, 74.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 72.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.flight_mode = if i == 0 {
                            FlightMode::Vanilla
                        } else {
                            FlightMode::Velocity
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                let (speed, vertical) = (
                    self.settings.addons.saturn_client.flight_speed,
                    self.settings.addons.saturn_client.flight_vertical,
                );
                if self.popup_slider(
                    cursor,
                    x + 64.0,
                    y,
                    w - 64.0,
                    speed,
                    SliderDef::new(0.5, 5.0, 0.1, "x", 1),
                    Mod::Flight,
                    0,
                    |c, v| c.flight_speed = v,
                ) {
                    return Ok(());
                }
                y += 30.0;
                if self.popup_slider(
                    cursor,
                    x + 64.0,
                    y,
                    w - 64.0,
                    vertical,
                    SliderDef::new(0.25, 3.0, 0.25, "x", 2),
                    Mod::Flight,
                    1,
                    |c, v| c.flight_vertical = v,
                ) {
                    return Ok(());
                }
            }
            Mod::Speed => {
                let speed = self.settings.addons.saturn_client.speed_multiplier;
                if self.popup_slider(
                    cursor,
                    x + 64.0,
                    y,
                    w - 64.0,
                    speed,
                    SliderDef::new(1.0, 4.0, 0.1, "x", 1),
                    Mod::Speed,
                    0,
                    |c, v| c.speed_multiplier = v,
                ) {
                    return Ok(());
                }
                y += 30.0;
                for (i, cw) in [(0usize, 44.0f32), (1, 40.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 50.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.speed_ground_only = i == 1;
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
            }
            Mod::NoFall => {
                for (i, cw) in [(0usize, 64.0f32), (1, 70.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 70.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.nofall_mode = if i == 0 {
                            NoFallMode::Client
                        } else {
                            NoFallMode::Packet
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
            }
            Mod::AutoEat => {
                let threshold = self.settings.addons.saturn_client.auto_eat_threshold;
                if self.popup_slider(
                    cursor,
                    x + 64.0,
                    y,
                    w - 64.0,
                    threshold,
                    SliderDef::new(0.0, 19.0, 1.0, "", 0),
                    Mod::AutoEat,
                    0,
                    |c, v| c.auto_eat_threshold = v,
                ) {
                    return Ok(());
                }
            }
            Mod::FastBreak => {
                let multiplier = self.settings.addons.saturn_client.fast_break_multiplier;
                if self.popup_slider(
                    cursor,
                    x + 64.0,
                    y,
                    w - 64.0,
                    multiplier,
                    SliderDef::new(1.0, 10.0, 0.5, "x", 1),
                    Mod::FastBreak,
                    0,
                    |c, v| c.fast_break_multiplier = v,
                ) {
                    return Ok(());
                }
            }
            Mod::Scaffold => {
                for (i, cw) in [(0usize, 58.0f32), (1, 64.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 64.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.scaffold_mode = if i == 0 {
                            ScaffoldMode::Under
                        } else {
                            ScaffoldMode::Bridge
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                let delay = self.settings.addons.saturn_client.scaffold_delay;
                if self.popup_slider(
                    cursor,
                    x + 64.0,
                    y,
                    w - 64.0,
                    delay,
                    SliderDef::new(0.0, 10.0, 1.0, "t", 0),
                    Mod::Scaffold,
                    0,
                    |c, v| c.scaffold_delay = v,
                ) {
                    return Ok(());
                }
                y += 30.0;
                for (i, cw) in [(0usize, 44.0f32), (1, 40.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 50.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.scaffold_auto_select = i == 1;
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
            }
            Mod::Nuker => {
                for (i, cw) in [(0usize, 44.0f32), (1, 52.0)] {
                    let cx = x + if i == 0 { 0.0 } else { 50.0 };
                    if hit(cursor, [cx, y - 2.0, cw, 22.0]) {
                        self.settings.addons.saturn_client.nuker_filter = if i == 0 {
                            NukerFilter::All
                        } else {
                            NukerFilter::Ores
                        };
                        self.saturn_client_save();
                        return Ok(());
                    }
                }
                y += 30.0;
                let (radius, layers) = (
                    self.settings.addons.saturn_client.nuker_radius,
                    self.settings.addons.saturn_client.nuker_layers,
                );
                if self.popup_slider(
                    cursor,
                    x + 64.0,
                    y,
                    w - 64.0,
                    radius,
                    SliderDef::new(1.0, 6.0, 1.0, "", 0),
                    Mod::Nuker,
                    0,
                    |c, v| c.nuker_radius = v,
                ) {
                    return Ok(());
                }
                y += 30.0;
                if self.popup_slider(
                    cursor,
                    x + 64.0,
                    y,
                    w - 64.0,
                    layers,
                    SliderDef::new(0.0, 4.0, 1.0, "", 0),
                    Mod::Nuker,
                    1,
                    |c, v| c.nuker_layers = v,
                ) {
                    return Ok(());
                }
            }
            _ => {
                if let Some(def) = m.slider() {
                    let v = m.slider_value(&self.settings.addons.saturn_client);
                    match slider_hit(cursor, x + 64.0, y, w - 64.0, v, def) {
                        SliderHit::None => {}
                        SliderHit::Set(new) => {
                            m.set_slider(&mut self.settings.addons.saturn_client, new);
                            self.saturn_client_save();
                            return Ok(());
                        }
                        SliderHit::Drag(new) => {
                            m.set_slider(&mut self.settings.addons.saturn_client, new);
                            self.client_ui.drag_slider = Some(DragSlider {
                                kind: DragKind::Module(m),
                                track: [x + 64.0, y, (w - 64.0) - 120.0, 16.0],
                                min: def.min,
                                max: def.max,
                                step: def.step,
                            });
                            return Ok(());
                        }
                    }
                }
            }
        }
        let _ = now;
        Ok(())
    }

    pub(super) fn saturn_client_wheel(&mut self, steps: f32) {
        if self.client_ui.expanded.is_some() {
            // The module popup's list.
            self.client_ui.module_scroll = (self.client_ui.module_scroll - steps * 30.0).max(0.0);
            return;
        }
        if self.client_ui.settings_open {
            // The sheet's own list; the draw clamps it to its content.
            self.client_ui.settings_scroll = (self.client_ui.settings_scroll - steps * 40.0).max(0.0);
            return;
        }
        self.client_ui.scroll_target = (self.client_ui.scroll_target - steps * 44.0).max(0.0);
    }

    /// Key presses for the Saturn Client: the Client page's bind capture while
    /// its menu is open, else a module's own toggle key while playing. True
    /// when the press was the client's own.
    pub(super) fn saturn_client_key(&mut self, key: winit::keyboard::KeyCode) -> bool {
        use winit::keyboard::KeyCode;
        if self.screen == Screen::SaturnClient {
            if self.client_ui.xray_search_active && key == KeyCode::Escape {
                self.client_ui.xray_search_active = false;
                return true;
            }
            if self.client_ui.expanded.is_some()
                && self.client_ui.binding.is_none()
                && key == KeyCode::Escape
            {
                self.client_ui.expanded = None;
                self.client_ui.popup_at = None;
                return true;
            }
            let Some(m) = self.client_ui.binding else {
                return false;
            };
            if key == KeyCode::Escape {
                self.client_ui.binding = None;
                return true;
            }
            let Some(name) = saturn_client::keybinds::key_name(key) else {
                return true;
            };
            let cfg = &mut self.settings.addons.saturn_client;
            // One key, one module: the old owner loses it.
            cfg.keybinds
                .retain(|_, bound| saturn_client::keybinds::key_code(bound) != Some(key));
            cfg.keybinds.insert(m.id().to_owned(), name.to_owned());
            self.client_ui.binding = None;
            self.saturn_client_save();
            return true;
        }
        if self.screen != Screen::Playing || self.title.is_some() {
            return false;
        }
        let Some(name) = saturn_client::keybinds::key_name(key) else {
            return false;
        };
        let Some(m) = self
            .settings
            .addons
            .saturn_client
            .keybinds
            .iter()
            .find(|(_, bound)| bound.as_str() == name)
            .and_then(|(id, _)| module_by_id(id))
        else {
            return false;
        };
        // A held key repeats: one toggle per press, not ten a second.
        let now = Instant::now();
        if let Some((last, at)) = &self.client_ui.bind_debounce
            && last == name
            && now.duration_since(*at).as_secs_f32() < 0.25
        {
            return true;
        }
        self.client_ui.bind_debounce = Some((name.to_owned(), now));
        m.flip(&mut self.settings.addons.saturn_client);
        self.client_ui.switch_anim = Some((m, now));
        self.saturn_client_save();
        true
    }

    /// The blocks Xray's list offers: every block with an item form, resolved
    /// once per session and shared by reference.
    fn xray_ore_names(&mut self) -> std::sync::Arc<Vec<String>> {
        if self.client_ui.xray_names.is_empty() {
            let names: Vec<String> = self
                .res
                .items()
                .items
                .iter()
                .filter(|(_, info)| info.block.is_some())
                .map(|(name, _)| name.to_string())
                .collect();
            let mut names = names;
            names.sort();
            self.client_ui.xray_names = std::sync::Arc::new(names);
        }
        std::sync::Arc::clone(&self.client_ui.xray_names)
    }

    /// One dragged slider's value at `x` (dp), landed on its step.
    fn apply_drag_value(&mut self, drag: DragSlider, x: f32) {
        let frac = ((x - drag.track[0]) / drag.track[2]).clamp(0.0, 1.0);
        let raw = drag.min + frac * (drag.max - drag.min);
        let v = ((raw / drag.step).round() * drag.step).clamp(drag.min, drag.max);
        match drag.kind {
            DragKind::Module(m) => m.set_slider(&mut self.settings.addons.saturn_client, v),
            DragKind::Extra(Mod::Killaura, 0) => {
                self.settings.addons.saturn_client.killaura_range = v;
            }
            DragKind::Extra(Mod::Killaura, 1) => {
                self.settings.addons.saturn_client.killaura_cps = v;
            }
            DragKind::Extra(Mod::Killaura, _) => {
                self.settings.addons.saturn_client.killaura_smooth = v;
            }
            DragKind::Extra(Mod::Triggerbot, 0) => {
                self.settings.addons.saturn_client.triggerbot_cps = v;
            }
            DragKind::Extra(Mod::Triggerbot, _) => {
                self.settings.addons.saturn_client.triggerbot_delay = v;
            }
            DragKind::Extra(Mod::Tracers, 0) => {
                self.settings.addons.saturn_client.tracer_width = v;
            }
            DragKind::Extra(Mod::Tracers, _) => {
                self.settings.addons.saturn_client.esp_distance = v;
            }
            DragKind::Extra(Mod::HitboxExpander, _) => {
                self.settings.addons.saturn_client.hitbox_expand = v;
            }
            DragKind::Extra(Mod::Flight, 0) => {
                self.settings.addons.saturn_client.flight_speed = v;
            }
            DragKind::Extra(Mod::Flight, _) => {
                self.settings.addons.saturn_client.flight_vertical = v;
            }
            DragKind::Extra(Mod::Speed, _) => {
                self.settings.addons.saturn_client.speed_multiplier = v;
            }
            DragKind::Extra(Mod::AutoEat, _) => {
                self.settings.addons.saturn_client.auto_eat_threshold = v;
            }
            DragKind::Extra(Mod::FastBreak, _) => {
                self.settings.addons.saturn_client.fast_break_multiplier = v;
            }
            DragKind::Extra(Mod::Scaffold, _) => {
                self.settings.addons.saturn_client.scaffold_delay = v;
            }
            DragKind::Extra(Mod::Nuker, 0) => {
                self.settings.addons.saturn_client.nuker_radius = v;
            }
            DragKind::Extra(Mod::Nuker, _) => {
                self.settings.addons.saturn_client.nuker_layers = v;
            }
            DragKind::Extra(_, _) => {}
        }
    }

    /// The cursor moved while the menu is open: a held slider follows it.
    pub(super) fn saturn_client_cursor(&mut self) {
        let Some(drag) = self.client_ui.drag_slider else {
            return;
        };
        let size = self
            .renderer
            .as_ref()
            .map_or([1280, 720], |r| [r.config.width, r.config.height]);
        let mut batch = HudBatch::new(size);
        let (x, _) = {
            let ui = Ui::new(&self.gui.atlas, &mut batch, self.cursor);
            ui.cursor
        };
        self.apply_drag_value(drag, x);
    }

    /// The mouse button came up: a dragged slider's value is saved.
    pub(super) fn saturn_client_release(&mut self) {
        if self.client_ui.drag_slider.take().is_some() {
            self.saturn_client_save();
        }
    }
}