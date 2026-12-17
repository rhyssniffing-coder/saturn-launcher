//! The launcher's Saturn cheat modules (`settings.addons.saturn_client`) wired
//! into the game tick. The motion body carries the movement flags
//! (`sync_body`); everything the tick itself drives lives here. Each feature
//! does nothing while its toggle is off, so vanilla is unchanged by default.
//! The integrated server re-reads `saturn-addons.json` when the window saves
//! it, so the owner's guest body and the server's picks agree with the client.
use super::{Game, Hit, Screen};
use saturn_client::addon_config::{
    AddonConfig, AimMode, SaturnClientModules, FlightMode, KillauraTargets, NoFallMode,
    NukerFilter, ScaffoldMode, TargetSort,
};
use saturn_client::cheats::MotionCheats;
use saturn_client::items::ItemStack;
use saturn_client::motion::PlayerMotion;
use saturn_protocol::packets::play::{self, Serverbound as S};
use saturn_protocol::packets::Empty;
use std::time::SystemTime;

/// Per-game cheat bookkeeping.
pub(super) struct CheatState {
    /// Flight was forced last tick: turning the cheat off restores the
    /// vanilla flying speed and drops a survival player back down.
    flight_was: bool,
    /// The integrated server's addons-file stamp and its reload countdown.
    addons_stamp: Option<(u64, SystemTime)>,
    reload_in: u32,
    /// The breadcrumb trail (world positions), capped.
    pub breadcrumbs: Vec<[f64; 3]>,
    breadcrumb_skip: u32,
    /// The bobber's bite was already reeled in, so one bite is one cast.
    fish_reeled: bool,
    /// Nuker's in-flight survival break: the block started last tick, whose
    /// STOP goes out this tick.
    nuker_stop: Option<[i32; 3]>,
    /// Auto Login: the countdown to the first `/login` after joining, and
    /// whether it went out for the server being played.
    login_in: i32,
    login_sent: bool,
    login_for: Option<String>,
    /// Xray's chosen blocks resolved to state ids, and the settings that made
    /// them (only when the settings change are they resolved again).
    pub xray_states: Option<std::sync::Arc<std::collections::HashSet<u32>>>,
    xray_sig: Option<(u8, Vec<String>)>,
    /// Highlight mode's boxes around the ores and its rescan countdown.
    pub xray_boxes: Vec<[i32; 3]>,
    xray_scan_in: u32,
    /// Triggerbot's current target and how long the crosshair has held it.
    trigger_target: Option<u32>,
    trigger_ticks: u32,
    /// Scaffold's own place cooldown, in ticks.
    scaffold_cool: u32,
    /// Auto Drop's countdown to the next thrown stack, in ticks.
    auto_drop_in: u32,
    /// A local RNG for timing jitter, kept apart from the world's generator
    /// so cheat randomness never shifts a vanilla random draw.
    jitter: u64,
}

impl Default for CheatState {
    fn default() -> Self {
        Self {
            flight_was: false,
            addons_stamp: None,
            reload_in: 0,
            breadcrumbs: Vec::new(),
            breadcrumb_skip: 0,
            fish_reeled: false,
            nuker_stop: None,
            login_in: 0,
            login_sent: false,
            login_for: None,
            xray_states: None,
            xray_sig: None,
            xray_boxes: Vec::new(),
            xray_scan_in: 0,
            trigger_target: None,
            trigger_ticks: 0,
            scaffold_cool: 0,
            auto_drop_in: 0,
            jitter: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| u64::from(d.subsec_nanos()) | 1)
                .unwrap_or(0x9E37_79B9_7F4A_7C15),
        }
    }
}

impl CheatState {
    /// xorshift64*: a timing decision that never touches the world's RNG.
    fn next_fraction(&mut self) -> f32 {
        let mut x = self.jitter.max(1);
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.jitter = x;
        let value = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((value >> 40) as f32) / (1u32 << 24) as f32
    }
}

/// Mirror the modules onto a motion body: the movement flags, forced flight
/// and parkour's auto-jump. Called on the client body each tick, and on the
/// server's owner guest and prediction replay so all simulate alike.
pub(super) fn sync_body(
    player: &mut PlayerMotion,
    modules: &SaturnClientModules,
    state: &mut CheatState,
    creative: bool,
) {
    player.cheats = MotionCheats::from_modules(modules);
    // Vanilla flight is only legal where the server already allows it:
    // creative, spectator, or a granted ability. Velocity flight overrides the
    // body directly instead, so it lifts anywhere — and is exactly what a
    // prediction check catches, which is why the strict preset forbids it.
    let velocity = modules.enabled
        && modules.flight
        && matches!(modules.flight_mode, FlightMode::Velocity);
    let allowed = player.may_fly || player.spectator || creative || velocity;
    let flight = modules.enabled && modules.flight && allowed;
    if flight {
        player.may_fly = true;
        player.flying = true;
        // 0.05 is vanilla's flying speed; the slider scales it 0.5x..5x.
        player.flying_speed = 0.05 * modules.flight_speed.max(0.1);
    } else if state.flight_was {
        player.flying_speed = 0.05;
        // Restore the server's own permission, not the one this module set:
        // `may_fly` may still be the forced value from the last tick.
        player.may_fly = creative || player.spectator;
        if !creative && !player.spectator {
            player.flying = false;
        }
    }
    state.flight_was = flight;
    if modules.enabled && modules.parkour {
        player.auto_jump_enabled = true;
    }
}

impl Game<'_> {
    /// The integrated server keeps the window's saved cheats: the file is
    /// authoritative, looked at by stamp every half second (the window saves
    /// it on every toggle).
    pub(super) fn refresh_server_addons(&mut self) {
        if self.options.execution_role != super::execution_role::ExecutionRole::IntegratedServer {
            return;
        }
        if self.cheats.reload_in > 0 {
            self.cheats.reload_in -= 1;
            return;
        }
        self.cheats.reload_in = 10;
        let path = Self::options_path()
            .parent()
            .map(|dir| dir.join("saturn-addons.json"));
        let Some(path) = path else {
            return;
        };
        let stamp = std::fs::metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok().map(|t| (m.len(), t)));
        if stamp == self.cheats.addons_stamp {
            return;
        }
        self.cheats.addons_stamp = stamp;
        if stamp.is_none() {
            return;
        }
        if let Ok(addons) = AddonConfig::load(path.parent().expect("a file has a parent")) {
            self.settings.addons = addons;
        }
    }

    /// The tick's cheat work, before the player's own movement step.
    pub(super) fn tick_cheats(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let modules = self.settings.addons.saturn_client.clone();
        if !modules.enabled {
            if !self.cheats.breadcrumbs.is_empty() {
                self.cheats.breadcrumbs.clear();
            }
            return Ok(());
        }
        if self.screen == Screen::Dead && modules.auto_respawn {
            self.respawn_player()?;
            return Ok(());
        }
        let playing = self.screen == Screen::Playing;
        if modules.fast_place && self.ticks.is_multiple_of(2) {
            // A place is a tick event with a four-tick vanilla cooldown;
            // clearing it every tick sends one per tick. Two ticks keeps the
            // feature fast without a per-tick place a server flags.
            self.use_delay = 0;
        }
        self.cheat_auto_login(&modules);
        if playing {
            self.cheat_combat(&modules);
            self.cheat_bow(&modules);
            self.cheat_eat(&modules);
            self.cheat_fish(&modules);
            self.cheat_tool(&modules);
            self.cheat_scaffold(&modules);
            self.cheat_nuker(&modules);
            self.cheat_auto_drop(&modules);
            self.cheat_breadcrumbs(&modules);
            if modules.xray
                && matches!(
                    modules.xray_mode,
                    saturn_client::addon_config::XrayMode::Highlight
                )
            {
                self.cheat_xray_scan(&modules);
            }
        }
        if modules.anti_hunger
            && let Some(player) = self.player.as_mut()
        {
            player.health.food.food = 20;
            player.health.food.saturation = 20.0;
        }
        if self.ticks.is_multiple_of(20) {
            if modules.auto_totem {
                self.cheat_totem();
            }
            if modules.auto_armor {
                self.cheat_armor();
            }
        }
        Ok(())
    }

    /// Xray's chosen blocks resolved to state ids, or none for every ore.
    /// Runs whenever the menu saves anything; resolving is only done when the
    /// picks changed.
    pub(super) fn refresh_xray_states(&mut self) {
        use saturn_client::addon_config::XrayMode;
        let cfg = &self.settings.addons.saturn_client;
        let active = cfg.enabled && cfg.xray;
        let highlight = matches!(cfg.xray_mode, XrayMode::Highlight);
        let sig = (
            (active as u8) | ((highlight as u8) << 1),
            cfg.xray_ores.clone(),
        );
        if self.cheats.xray_sig.as_ref() == Some(&sig) {
            return;
        }
        self.cheats.xray_sig = Some(sig);
        self.cheats.xray_boxes.clear();
        self.cheats.xray_scan_in = 0;
        if !active {
            if self.cheats.xray_states.take().is_some() {
                self.streaming.xray_states = None;
                self.all_sections_changed();
            }
            return;
        }
        // A classic Xray with no picks keeps the engine's own ore set.
        if !highlight && cfg.xray_ores.is_empty() {
            if self.cheats.xray_states.take().is_some() {
                self.streaming.xray_states = None;
                self.all_sections_changed();
            }
            return;
        }
        let registry = self.pack.assets.registry;
        let mut ids = std::collections::HashSet::new();
        for i in 0..registry.len() {
            if let Some(state) = registry.state(saturn_world::registry::BlockStateId(i as u32)) {
                let picked = if cfg.xray_ores.is_empty() {
                    // Highlight with no picks: every vanilla ore, resolved
                    // once here instead of string-matching each scanned block.
                    state.name.ends_with("_ore")
                        || matches!(
                            &*state.name,
                            "minecraft:ancient_debris" | "minecraft:gilded_blackstone"
                        )
                } else {
                    cfg.xray_ores.iter().any(|n| n == &*state.name)
                };
                if picked {
                    ids.insert(i as u32);
                }
            }
        }
        let ids = std::sync::Arc::new(ids);
        self.streaming.xray_states = Some(std::sync::Arc::clone(&ids));
        self.cheats.xray_states = Some(ids);
        self.all_sections_changed();
    }

    /// Highlight mode: the boxes around the picked ores near the player,
    /// rescanned every two seconds.
    fn cheat_xray_scan(&mut self, modules: &SaturnClientModules) {
        if self.cheats.xray_scan_in > 0 {
            self.cheats.xray_scan_in -= 1;
            return;
        }
        self.cheats.xray_scan_in = 40;
        self.cheats.xray_boxes.clear();
        let Some(position) = self.player.as_ref().map(|p| p.position) else {
            return;
        };
        let (cx, cy, cz) = (
            position.x.floor() as i32,
            position.y.floor() as i32,
            position.z.floor() as i32,
        );
        let states = self.cheats.xray_states.clone();
        let radius = 24;
        let mut hit = |id: saturn_world::registry::BlockStateId| match &states {
            Some(set) => set.contains(&id.0),
            None => {
                let name: &str = &self.res.facts().get(id).name;
                name.ends_with("_ore")
                    || matches!(name, "minecraft:ancient_debris" | "minecraft:gilded_blackstone")
            }
        };
        // Walk whole sections and let their palettes reject the empty ones:
        // a 79k-block cube is mostly stone, and reading one palette per
        // section costs far less than reading 4096 blocks.
        let lo = [cx - radius, cy - 16, cz - radius];
        let hi = [cx + radius, cy + 16, cz + radius];
        let mut boxes = Vec::new();
        'scan: for sy in lo[1] >> 4..=hi[1] >> 4 {
            for sx in lo[0] >> 4..=hi[0] >> 4 {
                for sz in lo[2] >> 4..=hi[2] >> 4 {
                    let base = [sx << 4, sy << 4, sz << 4];
                    let top = [base[0] + 15, base[1] + 15, base[2] + 15];
                    if !self.world.may_hold(base, top, &mut hit) {
                        continue;
                    }
                    for x in base[0]..=top[0] {
                        if (x - cx).abs() > radius {
                            continue;
                        }
                        for y in base[1]..=top[1] {
                            if (y - cy).abs() > 16 {
                                continue;
                            }
                            for z in base[2]..=top[2] {
                                if (z - cz).abs() > radius {
                                    continue;
                                }
                                if hit(self.world.block(x, y, z)) {
                                    boxes.push([x, y, z]);
                                    if boxes.len() >= 1500 {
                                        break 'scan;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        self.cheats.xray_boxes = boxes;
        let _ = modules;
    }

    /// Auto Login: the last `/login <password>` typed for this server address
    /// goes out again shortly after joining. The passwords live in
    /// `saturn-addons.json` beside the game's options.
    fn cheat_auto_login(&mut self, modules: &SaturnClientModules) {
        let Some(address) = self.server_address().map(str::to_owned) else {
            self.cheats.login_sent = false;
            self.cheats.login_in = 0;
            self.cheats.login_for = None;
            return;
        };
        if self.cheats.login_for.as_deref() != Some(&address) {
            self.cheats.login_for = Some(address);
            self.cheats.login_sent = false;
            // Plugins load their commands first; two seconds is plenty.
            self.cheats.login_in = 40;
            return;
        }
        if !modules.auto_login || self.cheats.login_sent {
            return;
        }
        if self.cheats.login_in > 0 {
            self.cheats.login_in -= 1;
            return;
        }
        let Some(password) = modules.login_passwords.get(&address).cloned() else {
            return;
        };
        self.send_chat(&format!("/login {password}"));
        self.cheats.login_sent = true;
    }

    /// Remembers `/login <password>` for the server being played (Auto Login).
    pub(super) fn remember_login(&mut self, message: &str) {
        let Some(rest) = message.strip_prefix("/login ") else {
            return;
        };
        let password = rest.trim();
        if password.is_empty() || password.len() > 128 {
            return;
        }
        let Some(address) = self.server_address().map(str::to_owned) else {
            return;
        };
        let cfg = &mut self.settings.addons.saturn_client;
        if cfg.login_passwords.get(&address).map(String::as_str) == Some(password) {
            return;
        }
        cfg.login_passwords.insert(address, password.to_owned());
        self.saturn_client_save();
    }

    /// Killaura picks the best living mob in reach and clicks it without
    /// moving the camera; triggerbot clicks the crosshair's mob; auto-weapon
    /// picks the hardest hotbar item first.
    ///
    /// The server still sees a player's click: the carried-slot packet leaves
    /// first, the silent rotation is sent right before `Attack`, reach and
    /// line of sight are vanilla's, and the arm swing (`Punch`) follows. A
    /// hand-rolled `Attack` with no swing is the first thing a kill-aura check
    /// looks for. Smooth aim turns the real camera in bounded steps instead,
    /// which is the rotation a strict server expects to see.
    fn cheat_combat(&mut self, modules: &SaturnClientModules) {
        if self.spectator() {
            return;
        }
        if modules.killaura {
            let Some(index) = self.cheat_aura_target() else {
                return;
            };
            let silent = match modules.killaura_aim {
                AimMode::Silent => {
                    // The aim is only ever sent as a rotation packet: `self.yaw`,
                    // `self.pitch` and the player model keep the player's own view.
                    let Some((yaw, pitch)) = self.cheat_aim_at(index) else {
                        return;
                    };
                    // Only click once that view's own ray pick holds the target, so
                    // reach and line of sight are vanilla's.
                    if self.mob_hit_along(yaw, pitch).map(|(hit, _)| hit) != Some(index) {
                        return;
                    }
                    Some((yaw, pitch))
                }
                AimMode::Smooth => {
                    // The camera itself turns, so the movement packet carries
                    // human-sized rotation deltas and the player model follows.
                    self.cheat_look_at(
                        index,
                        modules.killaura_smooth,
                        modules.killaura_smooth * 0.6,
                    );
                    let Some((want_yaw, want_pitch)) = self.cheat_aim_at(index) else {
                        return;
                    };
                    if yaw_gap(self.yaw, want_yaw) > 4.0 || (self.pitch - want_pitch).abs() > 4.0 {
                        return;
                    }
                    if self.mob_hit().map(|(hit, _)| hit) != Some(index) {
                        return;
                    }
                    None
                }
            };
            if !self.cheat_click_now(modules.killaura_cps, modules.killaura_jitter) {
                return;
            }
            // A click only lands at full attack strength: the server sees the
            // cadence a weapon's cooldown produces, and the hit is not one of
            // the weak spam hits a kill-aura check looks for.
            if modules.killaura_ready_only && self.attack_strength_scale() < 0.95 {
                return;
            }
            if modules.auto_weapon {
                self.cheat_best_weapon();
                // The slot packet must leave before the attack that uses it.
                self.sync_carried_slot();
            }
            match (self.remote.is_some(), silent) {
                (true, Some((yaw, pitch))) => self.remote_attack_mob(index, yaw, pitch),
                (true, None) => {
                    self.remote_start_attack();
                }
                (false, Some((yaw, pitch))) => self.attack_mob_silent(index, yaw, pitch),
                (false, None) => {
                    self.attack();
                }
            }
            return;
        }
        if modules.triggerbot {
            let Some(index) = self.cheat_trigger_target() else {
                self.cheats.trigger_target = None;
                self.cheats.trigger_ticks = 0;
                return;
            };
            let id = self.mobs[index].id;
            if self.cheats.trigger_target != Some(id) {
                self.cheats.trigger_target = Some(id);
                self.cheats.trigger_ticks = 0;
            }
            // A person does not click the instant the crosshair touches a
            // target; the delay is configurable in ticks.
            let delay = modules.triggerbot_delay.round() as u32;
            if self.cheats.trigger_ticks < delay {
                self.cheats.trigger_ticks += 1;
                return;
            }
            if !self.cheat_click_now(modules.triggerbot_cps, modules.triggerbot_jitter) {
                return;
            }
            if modules.auto_weapon {
                self.cheat_best_weapon();
                self.sync_carried_slot();
            }
            if self.remote.is_some() {
                self.remote_start_attack();
            } else {
                self.attack();
            }
        }
    }

    /// One click at most per tick. Jitter makes the interval uneven like a
    /// human's; without it the old fixed tick cycle is kept.
    fn cheat_click_now(&mut self, cps: f32, jitter: bool) -> bool {
        // A click is a tick event, not a wall-clock one: two full-strength
        // hits in one tick is exactly what an attack-speed check flags.
        let cps = cps.clamp(1.0, 20.0);
        if jitter {
            self.cheats.next_fraction() < cps / 20.0
        } else {
            let every = (20.0 / cps).round().max(1.0) as u64;
            self.ticks.is_multiple_of(every)
        }
    }

    /// Aim at a mob's centre, as yaw and pitch, without touching the view.
    fn cheat_aim_at(&self, index: usize) -> Option<(f32, f32)> {
        let eye = self.eye_position()?;
        let center = self.mobs[index].bounds().center();
        let (dx, dy, dz) = (center.x - eye[0], center.y - eye[1], center.z - eye[2]);
        let yaw = (-dx).atan2(dz).to_degrees() as f32;
        let pitch = (-dy).atan2((dx * dx + dz * dz).sqrt()).to_degrees() as f32;
        Some((yaw, pitch.clamp(-90.0, 90.0)))
    }

    /// The in-frame fallback (the deprecated path): damage the target with the
    /// view pointed at it for that one call, then put the player's view back
    /// before anything renders. A remote game never comes through here; it
    /// sends the silent rotation with the attack packet instead.
    fn attack_mob_silent(&mut self, index: usize, yaw: f32, pitch: f32) {
        let saved = (self.yaw, self.pitch);
        let saved_body = self.player.as_ref().map(|p| (p.yaw, p.head_yaw, p.pitch));
        self.yaw = yaw;
        self.pitch = pitch;
        if let Some(p) = self.player.as_mut() {
            p.yaw = yaw;
            p.head_yaw = yaw;
            p.pitch = pitch;
        }
        self.attack_mob(index);
        self.swing_arm();
        self.yaw = saved.0;
        self.pitch = saved.1;
        if let (Some(p), Some(body)) = (self.player.as_mut(), saved_body) {
            p.yaw = body.0;
            p.head_yaw = body.1;
            p.pitch = body.2;
        }
    }

    /// Triggerbot's target: the crosshair's living mob, by its own pick.
    fn cheat_trigger_target(&self) -> Option<usize> {
        use saturn_client::addon_config::KillauraTargets;
        let (index, _) = self.mob_hit()?;
        let m = &self.mobs[index];
        if m.removed || !m.alive() {
            return None;
        }
        // A crosshair on a mob behind a wall is not a click a person can make.
        if !self.cheat_visible(index) {
            return None;
        }
        let player = m.kind.id.ends_with("player");
        let wanted = match self.settings.addons.saturn_client.triggerbot_targets {
            KillauraTargets::All => true,
            KillauraTargets::Players => player,
            KillauraTargets::Mobs => !player,
        };
        wanted.then_some(index)
    }

    /// The best pickable living mob inside the vanilla entity-interaction
    /// range and target choice (all, players only or mobs only). The server
    /// validates the hit against that range, so aiming past it only produces
    /// rejected attacks a reach check flags.
    fn cheat_aura_target(&self) -> Option<usize> {
        let cfg = &self.settings.addons.saturn_client;
        let eye = self.eye_position()?;
        let reach = cfg.killaura_range.clamp(2.0, self.entity_reach as f32) as f64;
        let mut best: Option<(usize, f64)> = None;
        for (i, m) in self.mobs.iter().enumerate() {
            if m.removed || !m.alive() || Some(m.id) == self.riding {
                continue;
            }
            let player = m.kind.id.ends_with("player");
            let wanted = match cfg.killaura_targets {
                KillauraTargets::All => true,
                KillauraTargets::Players => player,
                KillauraTargets::Mobs => !player,
            };
            if !wanted {
                continue;
            }
            let d2 = m.bounds().distance_squared_to_point(saturn_core::geometry::Vec3::new(
                eye[0], eye[1], eye[2],
            ));
            if d2 > reach * reach {
                continue;
            }
            if cfg.killaura_line_of_sight && !self.cheat_visible(i) {
                continue;
            }
            let score = match cfg.killaura_sort {
                TargetSort::Distance => d2,
                TargetSort::Health => f64::from(m.health),
                TargetSort::Angle => {
                    let Some((yaw, pitch)) = self.cheat_aim_at(i) else {
                        continue;
                    };
                    f64::from(yaw_gap(self.yaw, yaw) + (self.pitch - pitch).abs())
                }
            };
            if best.is_none_or(|b| score < b.1) {
                best = Some((i, score));
            }
        }
        best.map(|(i, _)| i)
    }

    /// A clear line between the eyes and a mob's centre, tested against the
    /// same block shapes the crosshair uses.
    fn cheat_visible(&self, index: usize) -> bool {
        let Some(eye) = self.eye_position() else {
            return false;
        };
        let center = self.mobs[index].bounds().center();
        let d = [center.x - eye[0], center.y - eye[1], center.z - eye[2]];
        let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if distance <= 0.05 {
            return true;
        }
        let dir = [d[0] / distance, d[1] / distance, d[2] / distance];
        self.clip_ray(eye, dir, (distance - 0.08).max(0.0)).is_none()
    }

    /// Turn the view toward a mob's centre in bounded steps: spread over
    /// ticks so the rotation packets carry human-sized deltas instead of one
    /// 180° snap. Kill aura's smooth mode and the bow aimbot share this.
    fn cheat_look_at(&mut self, index: usize, yaw_step: f32, pitch_step: f32) {
        let Some((yaw, pitch)) = self.cheat_aim_at(index) else {
            return;
        };
        self.yaw = turn_toward(self.yaw, yaw, yaw_step);
        self.pitch = turn_toward(self.pitch, pitch, pitch_step);
        if let Some(player) = self.player.as_mut() {
            player.yaw = self.yaw;
            player.head_yaw = self.yaw;
            player.pitch = self.pitch;
        }
    }

    /// The hotbar's highest attack damage.
    pub(super) fn cheat_best_weapon(&mut self) {
        let mut best: Option<(usize, f32)> = None;
        for slot in 0..9 {
            let Some(stack) = self.inventory.get(slot).and_then(|s| s.as_ref()) else {
                continue;
            };
            let damage = self
                .items()
                .get(&stack.item)
                .map_or(0.0, |info| info.attack_damage);
            if best.is_none_or(|b| damage > b.1) {
                best = Some((slot, damage));
            }
        }
        if let Some((slot, damage)) = best
            && damage > 1.0
            && slot != self.selected
        {
            self.selected = slot;
        }
    }

    /// Fast bow: the charge is full the moment it starts. Bow aimbot keeps the
    /// nearest mob in the view while the arrow is drawn.
    fn cheat_bow(&mut self, modules: &SaturnClientModules) {
        let using_bow = self.using.is_some_and(|(slot, _)| {
            self.stack_in(slot)
                .is_some_and(|s| &*s.item == "minecraft:bow")
        });
        if !using_bow {
            return;
        }
        if modules.fast_bow
            && let Some((slot, _)) = self.using
        {
            self.using = Some((slot, 20));
        }
        if modules.bow_aimbot
            && let Some(index) = self.cheat_aura_target()
        {
            self.cheat_look_at(index, 30.0, 20.0);
        }
    }

    /// Auto-eat keeps a food item in use while the hunger bar is at or below
    /// the configured threshold.
    fn cheat_eat(&mut self, modules: &SaturnClientModules) {
        if !modules.auto_eat {
            return;
        }
        let hungry = self
            .player
            .as_ref()
            .is_some_and(|p| p.health.food.food as f32 <= modules.auto_eat_threshold);
        if !hungry {
            return;
        }
        if let Some((slot, _)) = self.using
            && self.stack_in(slot).is_some_and(|s| {
                self.items().get(&s.item).is_some_and(|i| i.food.is_some())
            })
        {
            // The use continues only while the use key reads held.
            self.right = true;
            return;
        }
        if self.using.is_some() {
            return;
        }
        // Find a food item, hotbar first, and hold it.
        let mut found: Option<usize> = None;
        for slot in (0..9).chain(9..self.inventory.len()) {
            let Some(stack) = self.inventory.get(slot).and_then(|s| s.as_ref()) else {
                continue;
            };
            if self.items().get(&stack.item).is_some_and(|i| i.food.is_some()) {
                found = Some(slot);
                break;
            }
        }
        let Some(slot) = found else {
            return;
        };
        if self.remote.is_some() {
            // The server owns the inventory: a local swap would only change
            // this window's copy. Click the slot instead, which is a packet.
            use saturn_client::menu::Input;
            if slot >= 9 {
                // SWAP with a hotbar button moves the food to the held slot.
                self.remote_menu_ops(&[(Some(slot), self.selected as i32, Input::Swap)]);
                return;
            }
            self.selected = slot;
            self.sync_carried_slot();
        } else if slot >= 9 {
            self.inventory.swap(slot, self.selected);
        } else {
            self.selected = slot;
        }
        if let Some(info) = self.held().and_then(|s| self.items().get(&s.item)).cloned() {
            if self.start_eating(&info) {
                self.right = true;
            }
        }
    }

    /// Auto-fish reels the moment the bobber bites, once per bite.
    fn cheat_fish(&mut self, modules: &SaturnClientModules) {
        if !modules.auto_fish {
            return;
        }
        if !self.hook.as_ref().is_some_and(|h| h.nibble > 0) {
            self.cheats.fish_reeled = false;
            return;
        }
        if std::mem::take(&mut self.cheats.fish_reeled) {
            return;
        }
        self.cheats.fish_reeled = true;
        let rod = self
            .inventory
            .iter()
            .flatten()
            .find(|s| &*s.item == "minecraft:fishing_rod")
            .cloned()
            .or_else(|| {
                self.offhand
                    .as_ref()
                    .filter(|s| &*s.item == "minecraft:fishing_rod")
                    .cloned()
            });
        if let Some(rod) = rod {
            self.use_fishing_rod(&rod);
        }
    }

    /// Auto-totem keeps a totem in the offhand while one is in the inventory.
    fn cheat_totem(&mut self) {
        if self.offhand.is_some() {
            return;
        }
        let Some(slot) = self
            .inventory
            .iter()
            .position(|s| s.as_ref().is_some_and(|s| &*s.item == "minecraft:totem_of_undying"))
        else {
            return;
        };
        if self.remote.is_some() {
            // SWAP with button 40 is vanilla's offhand swap, and unlike a
            // local assignment the server can see it.
            use saturn_client::menu::Input;
            self.remote_menu_ops(&[(Some(slot), 40, Input::Swap)]);
            return;
        }
        self.offhand = self.inventory[slot].take();
    }

    /// Auto-armor fills each empty armor slot with the best piece carrying
    /// (the armor attribute's total), and upgrades a worn piece in place.
    fn cheat_armor(&mut self) {
        let slots = ["head", "chest", "legs", "feet"];
        for (i, slot) in slots.iter().enumerate() {
            // The scan borrows the item tables; the swap runs after it ends.
            let pick = {
                let items = self.items();
                let armor_of = |stack: &ItemStack| -> f64 {
                    let info = items.get(&stack.item);
                    let attribute = |id: &str| {
                        info.map_or(0.0, |info| {
                            info.modifiers
                                .iter()
                                .filter(|(a, _, _, _, _)| a == id)
                                .map(|(_, _, amount, _, _)| *amount)
                                .sum()
                        })
                    };
                    // Protection-like levels on top of the armor points and
                    // toughness: protection first, then the damage types a
                    // set is worn against (feather falling counts for boots).
                    let protection = [
                        "minecraft:protection",
                        "minecraft:fire_protection",
                        "minecraft:blast_protection",
                        "minecraft:projectile_protection",
                        "minecraft:feather_falling",
                    ]
                    .iter()
                    .map(|id| f64::from(stack.enchantment_level(id)))
                    .sum::<f64>();
                    attribute("minecraft:armor") * 4.0
                        + protection
                        + attribute("minecraft:armor_toughness") * 1.5
                };
                let mut best: Option<(usize, f64)> = None;
                for (j, stack) in self.inventory.iter().enumerate() {
                    let Some(stack) = stack else {
                        continue;
                    };
                    let info = items.get(&stack.item);
                    if !info.is_some_and(|info| info.equip_slot.as_deref() == Some(*slot)) {
                        continue;
                    }
                    let value = armor_of(stack);
                    if best.is_none_or(|b| value > b.1) {
                        best = Some((j, value));
                    }
                }
                best.map(|(j, value)| (j, value, self.armor[i].as_ref().map(armor_of).unwrap_or(-1.0)))
            };
            if let Some((j, value, worn)) = pick
                && value > worn
            {
                if self.remote.is_some() {
                    // Shift-clicking the piece is the server's own equip path:
                    // it lands in the matching armor slot and the old piece is
                    // moved back into the inventory.
                    use saturn_client::menu::Input;
                    self.remote_menu_ops(&[(Some(j), 0, Input::QuickMove)]);
                    return;
                }
                let piece = self.inventory[j].take().expect("found above");
                self.inventory[j] = self.armor[i].replace(piece);
            }
        }
    }

    /// Auto-tool holds the hotbar's fastest harvesting tool for the block
    /// being dug, before the dig's speed is reckoned.
    fn cheat_tool(&mut self, modules: &SaturnClientModules) {
        if !modules.auto_tool {
            return;
        }
        let pos = if let Some(r) = self.remote.as_ref() {
            if !r.is_destroying {
                return;
            }
            r.destroying.map(|(p, _, _)| p)
        } else {
            self.mining.as_ref().map(|m| m.pos)
        };
        let Some(pos) = pos else {
            return;
        };
        let state = self.world.block(pos[0], pos[1], pos[2]);
        let best = {
            let facts = self.res.facts().get(state);
            if facts.hardness <= 0.0 {
                return;
            }
            let items = self.items();
            let score = |stack: Option<&ItemStack>| {
                let speed = items.mining_speed(stack, &facts.name);
                let harvest =
                    !facts.requires_tool || items.correct_for_drops(stack, &facts.name);
                speed * if harvest { 1.0 } else { 0.01 }
            };
            let current = score(self.inventory.get(self.selected).and_then(|s| s.as_ref()));
            let mut best: Option<(usize, f32)> = None;
            for slot in 0..9 {
                let value = score(self.inventory.get(slot).and_then(|s| s.as_ref()));
                if value > current && best.is_none_or(|b| value > b.1) {
                    best = Some((slot, value));
                }
            }
            best
        };
        if let Some((slot, _)) = best {
            self.selected = slot;
        }
    }

    /// Scaffold places a block under the feet while walking over air, or
    /// bridges in front while moving (its own delay, and Auto Select swaps to
    /// the first hotbar block when the hand holds something else).
    fn cheat_scaffold(&mut self, modules: &SaturnClientModules) {
        if !modules.scaffold {
            self.cheats.scaffold_cool = 0;
            return;
        }
        if self.cheats.scaffold_cool > 0 {
            self.cheats.scaffold_cool -= 1;
            return;
        }
        if self.use_delay > 0 {
            return;
        }
        let Some(player) = self.player.as_ref() else {
            return;
        };
        if player.flying {
            return;
        }
        let (feet, on_ground) = (player.position, player.ground.on_ground);
        let held_is_block = self.held().is_some_and(|s| {
            self.items().get(&s.item).is_some_and(|i| i.block.is_some())
        });
        if !held_is_block {
            if !modules.scaffold_auto_select {
                return;
            }
            let Some(slot) = (0..9).find(|slot| {
                self.inventory
                    .get(*slot)
                    .and_then(|s| s.as_ref())
                    .and_then(|s| self.items().get(&s.item))
                    .is_some_and(|i| i.block.is_some())
            }) else {
                return;
            };
            self.selected = slot;
            // The server has to see the swap before the place that uses it.
            self.sync_carried_slot();
        }
        let (fx, fy, fz) = (
            feet.x.floor() as i32,
            feet.y.floor() as i32,
            feet.z.floor() as i32,
        );
        let mut face = [0, 1, 0];
        let mut point = [0.0, 0.0, 0.0];
        let support = match modules.scaffold_mode {
            ScaffoldMode::Under => {
                if on_ground {
                    return;
                }
                let below = [fx, fy - 1, fz];
                let under = [fx, fy - 2, fz];
                if !self.block_is_air(below) || self.block_is_air(under) {
                    return;
                }
                point = [
                    f64::from(under[0]) + 0.5,
                    f64::from(under[1]) + 1.0,
                    f64::from(under[2]) + 0.5,
                ];
                under
            }
            ScaffoldMode::Bridge => {
                // The block under the feet is the one clicked: its side face
                // toward the front places the bridge block level with it.
                let f = saturn_world::view_direction::view_vector(0.0, self.yaw);
                let (dx, dz) = if f.x.abs() > f.z.abs() {
                    (if f.x >= 0.0 { 1 } else { -1 }, 0)
                } else {
                    (0, if f.z >= 0.0 { 1 } else { -1 })
                };
                let stand = [fx, fy - 1, fz];
                let target = [fx + dx, fy - 1, fz + dz];
                if !self.block_is_air(target) || self.block_is_air(stand) {
                    return;
                }
                face = [dx, 0, dz];
                point = [
                    f64::from(stand[0]) + 0.5 + f64::from(dx) * 0.5,
                    f64::from(stand[1]) + 0.5,
                    f64::from(stand[2]) + 0.5 + f64::from(dz) * 0.5,
                ];
                stand
            }
        };
        let hit = Hit {
            pos: support,
            face,
            point,
        };
        if self.use_hand(Some(&hit)).unwrap_or(false) {
            self.cheats.scaffold_cool = modules.scaffold_delay.round() as u32;
        }
    }

    /// Whether the movement packet should claim ground this tick (No Fall,
    /// Packet mode). The claim is only made while falling and within a few
    /// blocks of solid ground, so it resets the server's fall distance right
    /// before impact rather than hanging in the air for the whole fall — the
    /// shape a ground check flags hardest.
    pub(super) fn cheat_packet_on_ground(&self, player: &PlayerMotion) -> bool {
        let cfg = &self.settings.addons.saturn_client;
        if !(cfg.enabled && cfg.no_fall && matches!(cfg.nofall_mode, NoFallMode::Packet)) {
            return false;
        }
        if player.ground.on_ground || player.velocity.y >= 0.0 || player.fall_distance <= 0.0 {
            return false;
        }
        let x = player.position.x.floor() as i32;
        let y = player.position.y.floor() as i32;
        let z = player.position.z.floor() as i32;
        (1..=4).any(|dy| !self.block_is_air([x, y - dy, z]))
    }

    /// Whether a block position holds air, for the scaffold's footing probes.
    fn block_is_air(&self, p: [i32; 3]) -> bool {
        self.res
            .facts()
            .is_air(self.world.block(p[0], p[1], p[2]))
    }

    /// Nuker breaks the blocks around the feet: creative instantly, survival
    /// one block per tick with the START and the STOP on separate ticks and a
    /// fresh sequence id each. Sixteen START/STOP pairs in a single tick (the
    /// old shape) is a packet burst no vanilla client ever sends.
    fn cheat_nuker(&mut self, modules: &SaturnClientModules) {
        if !modules.nuker {
            self.cheats.nuker_stop = None;
            return;
        }
        // Finish last tick's survival break before starting the next one.
        if self.remote.is_some() {
            if let Some(pos) = self.cheats.nuker_stop.take() {
                self.swing_arm();
                self.send(S::Punch(Empty));
                let sequence = self.next_sequence();
                self.send(S::PlayerAction(play::PlayerAction {
                    action: 3,
                    pos,
                    direction: 1,
                    sequence,
                }));
                return;
            }
        } else {
            self.cheats.nuker_stop = None;
        }
        let Some(player) = self.player.as_ref() else {
            return;
        };
        let center = [
            player.position.x.floor() as i32,
            player.position.y.floor() as i32,
            player.position.z.floor() as i32,
        ];
        let radius = modules.nuker_radius.ceil() as i32;
        let layers = modules.nuker_layers.round() as i32;
        let ores_only = matches!(modules.nuker_filter, NukerFilter::Ores);
        for dy in -layers..=layers {
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let pos = [center[0] + dx, center[1] + dy, center[2] + dz];
                    let state = self.world.block(pos[0], pos[1], pos[2]);
                    let facts = self.res.facts().get(state);
                    if facts.hardness < 0.0
                        || self.res.facts().is_air(state)
                        || facts.fluid != saturn_client::blocks::Fluid::None
                    {
                        continue;
                    }
                    if ores_only && !is_ore(&facts.name) {
                        continue;
                    }
                    if self.remote.is_some() {
                        self.swing_arm();
                        self.send(S::Punch(Empty));
                        let sequence = self.next_sequence();
                        self.predict_break(pos, state, sequence);
                        self.send(S::PlayerAction(play::PlayerAction {
                            action: 0,
                            pos,
                            direction: 1,
                            sequence,
                        }));
                        if !self.creative {
                            // The matching STOP leaves next tick.
                            self.cheats.nuker_stop = Some(pos);
                        }
                        return;
                    }
                    if self.break_block(pos).is_ok() {
                        return;
                    }
                }
            }
        }
    }

    /// Auto Drop throws the configured items away (a curated junk list when
    /// none are set), one whole stack per interval. Remote games throw
    /// through the inventory menu's THROW click, the packet a player's drop
    /// key produces, so the server sees an ordinary action.
    fn cheat_auto_drop(&mut self, modules: &SaturnClientModules) {
        if !modules.auto_drop {
            self.cheats.auto_drop_in = 0;
            return;
        }
        if self.cheats.auto_drop_in > 0 {
            self.cheats.auto_drop_in -= 1;
            return;
        }
        self.cheats.auto_drop_in =
            (modules.auto_drop_interval * 20.0).round().max(1.0) as u32;
        const JUNK: [&str; 5] = [
            "minecraft:rotten_flesh",
            "minecraft:poisonous_potato",
            "minecraft:pufferfish",
            "minecraft:spider_eye",
            "minecraft:bone",
        ];
        let wanted = |item: &str| {
            if modules.auto_drop_items.is_empty() {
                return JUNK.contains(&item);
            }
            modules.auto_drop_items.iter().any(|w| {
                let w = w.trim();
                w == item
                    || (!w.contains(':') && item.strip_prefix("minecraft:") == Some(w))
            })
        };
        let Some(slot) = self
            .inventory
            .iter()
            .position(|s| s.as_ref().is_some_and(|s| wanted(&s.item)))
        else {
            return;
        };
        if self.remote.is_some() {
            use saturn_client::menu::Input;
            // Button 1 with Throw drops the whole stack.
            self.remote_menu_ops(&[(Some(slot), 1, Input::Throw)]);
            return;
        }
        if let Some(stack) = self.inventory[slot].take() {
            self.player_drop(stack);
        }
    }

    /// Breadcrumbs keep the walked trail for the gizmo pass to draw.
    fn cheat_breadcrumbs(&mut self, modules: &SaturnClientModules) {
        if !modules.breadcrumbs {
            if !self.cheats.breadcrumbs.is_empty() {
                self.cheats.breadcrumbs.clear();
            }
            return;
        }
        if self.cheats.breadcrumb_skip > 0 {
            self.cheats.breadcrumb_skip -= 1;
            return;
        }
        self.cheats.breadcrumb_skip = 2;
        let Some(player) = self.player.as_ref() else {
            return;
        };
        let point = [player.position.x, player.position.y + 0.1, player.position.z];
        let moved = self
            .cheats
            .breadcrumbs
            .last()
            .is_none_or(|last| {
                let d = [point[0] - last[0], point[1] - last[1], point[2] - last[2]];
                d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > 0.04
            });
        if moved {
            self.cheats.breadcrumbs.push(point);
            if self.cheats.breadcrumbs.len() > 1024 {
                self.cheats.breadcrumbs.remove(0);
            }
        }
    }
}

/// An ore as the Xray and Nuker ore filter understand it: any `_ore` block
/// plus the two Nether ores that break the naming rule.
pub(super) fn is_ore(name: &str) -> bool {
    name.ends_with("_ore")
        || matches!(
            name,
            "minecraft:ancient_debris" | "minecraft:gilded_blackstone"
        )
}

/// A bounded turn: `step` degrees at most, across the shortest arc, wrapped
/// back into vanilla's -180..180 yaw range. Rotation packets then carry
/// human-sized deltas instead of one snap.
fn turn_toward(from: f32, to: f32, step: f32) -> f32 {
    let delta = (to - from + 540.0).rem_euclid(360.0) - 180.0;
    (from + delta.clamp(-step, step) + 540.0).rem_euclid(360.0) - 180.0
}

/// How far apart two yaws are, taking the short way round.
fn yaw_gap(a: f32, b: f32) -> f32 {
    ((b - a + 540.0).rem_euclid(360.0) - 180.0).abs()
}

#[cfg(test)]
mod tests {
    use super::{turn_toward, yaw_gap};

    #[test]
    fn a_turn_is_bounded_and_takes_the_short_way_round() {
        assert_eq!(turn_toward(0.0, 90.0, 30.0), 30.0);
        assert_eq!(turn_toward(0.0, 10.0, 30.0), 10.0);
        assert_eq!(turn_toward(350.0, 10.0, 5.0), -5.0);
        assert_eq!(turn_toward(10.0, 350.0, 5.0), 5.0);
        assert_eq!(turn_toward(-170.0, 170.0, 10.0), -180.0);
    }

    #[test]
    fn a_yaw_gap_wraps_around_north() {
        assert_eq!(yaw_gap(350.0, 10.0), 20.0);
        assert_eq!(yaw_gap(-170.0, 170.0), 20.0);
        assert_eq!(yaw_gap(0.0, 180.0), 180.0);
    }
}