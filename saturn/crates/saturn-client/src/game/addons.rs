//! The launcher's profile-scoped Saturn add-ons (`settings.addons`, the
//! `saturn-addons.json` contract) wired into the game. The legacy `Extras` bus
//! (`addon_bridge`) already mirrors a subset; the rest lives here and is read
//! straight from `settings.addons`, which stays authoritative for every field.
//! Each feature does nothing while its toggle is off, so vanilla is unchanged
//! by default. The native hooks (`native_zoom`, `native_minimap`, `native_hud`,
//! `native_key`, `native_wheel`) delegate here as the built-in fallback a mod
//! can still replace.
use super::{Game, native_hooks::{NativeMinimap, NativeZoom}, names::NAME_TAG_UNIT, view_vector};
use saturn_client::{
    addon_config::{CrosshairStyle, InputDisplay, Position, ReachMode},
    brewing,
    chat::ChatSource,
    extras::Corner,
    extras_hud::{self, Corners},
    gizmos::{Gizmos, STROKE_WIDTH},
    hud::{HudAtlas, HudBatch},
    hud_layout::{self, GuiDraw},
    items::ItemStack,
    lang,
    mesher::Vertex,
    text::{GRAY, GREEN, Text, WHITE},
};
use glam::DVec3;
use std::time::Duration;
use winit::keyboard::KeyCode;

/// A `Position` fraction to the legacy HUD screen `Corner` (the minimap still
/// stacks through `Corners`, so it needs one).
fn corner_of(p: Position) -> Corner {
    match (p.x >= 0.5, p.y >= 0.5) {
        (false, false) => Corner::TopLeft,
        (true, false) => Corner::TopRight,
        (false, true) => Corner::BottomLeft,
        (true, true) => Corner::BottomRight,
    }
}
/// `[r, g, b, a]` to the gizmos' ARGB.
fn argb(c: [u8; 4]) -> u32 {
    (u32::from(c[3]) << 24) | (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2])
}
/// `0xRRGGBB` (the config's colours) to the gizmos' opaque ARGB.
fn argb_rgb(c: u32) -> u32 {
    0xFF00_0000 | (c & 0x00FF_FFFF)
}
/// `[r, g, b]` to a text colour (0xRRGGBB).
fn rgb(c: [u8; 3]) -> u32 {
    (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2])
}
/// A compact key label: the bound key's own name when short, a fixed
/// abbreviation for the special actions.
fn short_label(action: &str, display: &str) -> String {
    let fixed = match action {
        "key.jump" => Some("SPC"),
        "key.sneak" => Some("SHF"),
        "key.sprint" => Some("CTL"),
        "key.attack" => Some("LMB"),
        "key.use" => Some("RMB"),
        _ => None,
    };
    if let Some(f) = fixed {
        return f.to_owned();
    }
    if display.chars().count() <= 2 {
        display.to_uppercase()
    } else {
        display.chars().take(3).collect()
    }
}
/// `MobEffectInstance.getAmplifier` as the roman suffix the tooltip shows
/// (`potion.potency.N`); level 1 carries none.
fn roman(n: i32) -> String {
    match n {
        2 => "II",
        3 => "III",
        4 => "IV",
        5 => "V",
        6 => "VI",
        7 => "VII",
        8 => "VIII",
        9 => "IX",
        10 => "X",
        _ => return n.to_string(),
    }
    .to_owned()
}
/// Borrow owned panel lines as the `&str` slices `draw_panel_at` takes.
fn panel_refs(v: &[(String, u32)]) -> Vec<(&str, u32)> {
    v.iter().map(|(s, c)| (s.as_str(), *c)).collect()
}
/// One crosshair rect, with a 1px black outline behind it for contrast when the
/// player asks for one (`Crosshair.outline`).
fn cross_rect(out: &mut Vec<GuiDraw>, r: [i32; 4], color: u32, outline: bool) {
    let [x0, y0, x1, y1] = r;
    if outline {
        out.push(hud_layout::fill(x0 - 1, y0 - 1, x1 + 1, y1 + 1, 0xFF00_0000));
    }
    out.push(hud_layout::fill(x0, y0, x1, y1, color));
}

impl Game<'_> {
    /// The built-in zoom (`native_zoom`): hold the configured key, scroll to
    /// adjust the factor while `zoom_scroll` is on.
    pub(super) fn addons_zoom(&self) -> Option<NativeZoom> {
        let a = &self.settings.addons;
        if !a.zoom || !self.extras.zoom_held {
            return None;
        }
        let factor = if self.extras.zoom_factor > 1.0 {
            self.extras.zoom_factor
        } else {
            a.zoom_factor
        };
        Some(NativeZoom {
            factor,
            smooth: a.zoom_smooth,
            turn: 1.0 / factor.max(1.0),
        })
    }
    /// The built-in minimap (`native_minimap`), drawn by Saturn's own minimap.
    pub(super) fn addons_minimap(&self) -> Option<NativeMinimap> {
        let m = &self.settings.addons.minimap;
        if !m.enabled {
            return None;
        }
        Some(NativeMinimap {
            corner: corner_of(m.position),
            position: m.position,
            size: f32::from(m.size),
            blocks_per_pixel: m.blocks_per_pixel,
            rotate: m.rotate,
            round: m.round,
        })
    }
    /// A key went down or up (`native_key`): track the hold-to-zoom key.
    /// Right Shift is Saturn Client's global shortcut and is owned by
    /// `toggle_saturn_client`, not here, so the control socket cannot toggle
    /// twice in one press.
    pub(super) fn addons_key(&mut self, key: &str, pressed: bool) {
        if self.settings.addons.zoom && key == self.settings.addons.zoom_key {
            self.extras.zoom_held = pressed;
            if !pressed {
                self.extras.zoom_factor = 0.0;
            }
        }
    }
    /// Wheel steps (`native_wheel`): adjust the zoom factor while held.
    pub(super) fn addons_wheel(&mut self, steps: f32, claimed: &mut bool) {
        let a = &self.settings.addons;
        if a.zoom && a.zoom_scroll && self.extras.zoom_held {
            let base = if self.extras.zoom_factor > 1.0 {
                self.extras.zoom_factor
            } else {
                a.zoom_factor
            };
            self.extras.zoom_factor = (base + steps * 0.5).clamp(2.0, 10.0);
            *claimed = true;
        }
    }
    /// The local player's ping in milliseconds, for the HUD; none until the
    /// player list carries it.
    pub(super) fn addons_ping(&self) -> Option<i32> {
        self.remote.as_ref().and_then(|r| r.own_latency())
    }
    /// The add-ons' HUD panels (`native_hud`): stats, keystrokes, armour and
    /// effects, each at its own adjustable position, scale and opacity. The
    /// data is gathered before the atlas is borrowed so the draws stay simple.
    pub(super) fn addons_hud(&mut self, batch: &mut HudBatch, _corners: &mut Corners) {
        if !self.native_playing() || self.ui.hide_gui {
            return;
        }
        let hud = self.settings.addons.hud.clone();
        let (fps, _min, _low) = self.frame_reading();
        let ((cps_l, cps_r), _mouse) = self.mouse_reading();
        let player = self.native_player();
        let ping = self.addons_ping().filter(|ms| *ms >= 0);
        let totems = self
            .inventory_counts()
            .get("minecraft:totem_of_undying")
            .copied()
            .unwrap_or(0);
        // Keystrokes: the held state of each action's actual binding.
        const ACTIONS: [&str; 9] = [
            "key.forward",
            "key.left",
            "key.back",
            "key.right",
            "key.jump",
            "key.sneak",
            "key.sprint",
            "key.attack",
            "key.use",
        ];
        let mut held = [false; 9];
        let mut labels: [String; 9] = Default::default();
        for (i, name) in ACTIONS.iter().enumerate() {
            if let Some((down, label)) = self.native_mapping(name) {
                held[i] = down;
                labels[i] = short_label(name, &label);
            }
        }
        // Armour: each equipped piece's remaining durability.
        let mut armor: Vec<(String, u32)> = Vec::new();
        if hud.armor {
            for slot in self.armor.iter().flatten() {
                let name = lang::tr(&format!("item.{}", slot.item.replace(':', ".")), &[]);
                let max = self.res.items().get(&slot.item).map_or(0, |i| i.max_damage);
                if max > 0 {
                    let left = max.saturating_sub(slot.damage);
                    let pct = (f64::from(left) / f64::from(max) * 100.0).round() as i32;
                    let color = if pct > 50 {
                        GREEN
                    } else if pct > 25 {
                        0xFFAA00
                    } else {
                        0xFF5555
                    };
                    armor.push((format!("{name} {pct}%"), color));
                } else {
                    armor.push((name, WHITE));
                }
            }
        }
        // Effects: name, amplifier and remaining duration.
        let mut effects: Vec<(String, u32)> = Vec::new();
        if hud.effects {
            let rate = self.clock.rate();
            for e in &self.potions.effects.list {
                if !e.visible {
                    continue;
                }
                let name = lang::tr(&brewing::description_id(e.id), &[]);
                let level = e.amplifier + 1;
                let suffix = if level >= 2 {
                    format!(" {}", roman(level))
                } else {
                    String::new()
                };
                let duration = if e.duration < 0 {
                    "**:**".to_owned()
                } else {
                    brewing::format_tick_duration(e.duration, rate)
                };
                let color = brewing::effect(e.id).map_or(WHITE, |d| d.color);
                effects.push((format!("{name}{suffix} {duration}"), color));
            }
        }
        // Draw: the atlas borrow is shared, the batch is independent.
        let atlas = &self.gui.atlas;
        let (scale, opacity) = (hud.scale, hud.opacity);
        let mut stats: Vec<(String, u32)> = Vec::new();
        if hud.fps {
            stats.push((format!("{fps} FPS"), WHITE));
        }
        if hud.cps {
            stats.push((format!("{cps_l} | {cps_r} CPS"), WHITE));
        }
        if hud.coordinates
            && let Some(p) = player
        {
            stats.push((
                format!("XYZ: {:.1} / {:.1} / {:.1}", p.x, p.y, p.z),
                WHITE,
            ));
        }
        if hud.ping
            && let Some(ms) = ping
        {
            stats.push((format!("Ping: {ms} ms"), WHITE));
        }
        if hud.totems {
            stats.push((format!("Totems: {totems}"), 0xFFE070));
        }
        extras_hud::draw_panel_at(batch, atlas, hud.stats_position, &panel_refs(&stats), scale, opacity);
        extras_hud::draw_panel_at(batch, atlas, hud.armor_position, &panel_refs(&armor), scale, opacity);
        extras_hud::draw_panel_at(
            batch,
            atlas,
            hud.effects_position,
            &panel_refs(&effects),
            scale,
            opacity,
        );
        if hud.keystrokes {
            draw_keystrokes(
                batch,
                atlas,
                hud.keys_position,
                hud.input_display,
                &held,
                &labels,
                scale,
                opacity,
            );
        }
    }
    /// Freecam is on: the launcher toggle while playing with nothing over the
    /// world. The camera detaches; the player stands still (its input is
    /// zeroed in `tick_remote`).
    pub(super) fn addons_freecam_active(&self) -> bool {
        self.settings.addons.freecam && self.native_playing()
    }
    /// Move the detached camera once a frame from the held keys, along the
    /// view's horizontal forward and right, at `freecam_speed` blocks times ten
    /// per second. Called from `extras_frame`.
    pub(super) fn addons_freecam_frame(&mut self, elapsed: Duration) {
        if !self.addons_freecam_active() {
            self.extras.freecam = None;
            return;
        }
        let mut pos = match self.extras.freecam {
            Some(p) => p,
            None => self.eye_position().unwrap_or([0.0, 64.0, 0.0]),
        };
        let speed = f64::from(self.settings.addons.freecam_speed) * 10.0 * elapsed.as_secs_f64();
        let f = view_vector(self.yaw, 0.0);
        let r = [-f[2], 0.0, f[0]];
        let mut d = [0.0_f64; 3];
        for (k, sign, v) in [
            (KeyCode::KeyW, 1.0, f),
            (KeyCode::KeyS, -1.0, f),
            (KeyCode::KeyD, 1.0, r),
            (KeyCode::KeyA, -1.0, r),
        ] {
            if self.keys.contains(&k) {
                for i in 0..3 {
                    d[i] += sign * v[i];
                }
            }
        }
        if self.keys.contains(&KeyCode::Space) {
            d[1] += 1.0;
        }
        if self.keys.contains(&KeyCode::ShiftLeft) {
            d[1] -= 1.0;
        }
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if len > 0.0 {
            for i in 0..3 {
                pos[i] += d[i] / len * speed;
            }
        }
        self.extras.freecam = Some(pos);
    }
    /// The render camera override: the detached position while freecam is on,
    /// the default otherwise. The view still turns with the mouse.
    pub(super) fn addons_freecam_camera(
        &self,
        default: DVec3,
        yaw: f32,
        pitch: f32,
    ) -> (DVec3, f32, f32) {
        if self.addons_freecam_active()
            && let Some(p) = self.extras.freecam
        {
            return (DVec3::from_array(p), yaw, pitch);
        }
        (default, yaw, pitch)
    }
    /// The reach display: every mob's hitbox, red out of reach and green in
    /// reach (under the crosshair only in `Crosshair` mode, any nearby mob in
    /// `Nearby` mode). Added to the frame's gizmos beside F3+B.
    pub(super) fn addons_reach_gizmos(&self, g: &mut Gizmos, camera: [f64; 3], partial: f32) {
        let cfg = &self.settings.addons;
        let client_cfg = &cfg.saturn_client;
        let client_active = client_cfg.enabled;
        // Any in-world screen (chat, an inventory, options) keeps the world
        // behind it, so the ESP stays up while the player types or clicks.
        if (!cfg.reach.enabled && !client_active) || self.title.is_some() {
            return;
        }
        let far = argb(cfg.hitbox_far);
        let near = argb(cfg.hitbox_reach);
        let target = self.mob_hit().map(|(i, _)| i);
        let eye = self.eye_position();
        let reach = if client_active && client_cfg.reach_distance > 3.0 {
            f64::from(client_cfg.reach_distance)
        } else {
            self.entity_reach
        };
        // Tracers start just under the camera (the rendered eye), so in first
        // person they angle out from below the centre instead of running
        // straight along the view, and they glide with the camera's own
        // partial-tick motion while walking instead of stepping a tick behind.
        // The Crosshair choice starts them further out along the view instead.
        let tracer_eye = match client_cfg.tracer_start {
            saturn_client::addon_config::TracerStart::Crosshair => {
                let look = saturn_world::view_direction::view_vector(self.pitch, self.yaw);
                [
                    camera[0] + look.x * 1.2,
                    camera[1] + look.y * 1.2,
                    camera[2] + look.z * 1.2,
                ]
            }
            saturn_client::addon_config::TracerStart::Camera => {
                [camera[0], camera[1] - 0.25, camera[2]]
            }
        };
        let shift_of = |m: &saturn_client::mobs::Mob| -> [f64; 3] {
            let t = f64::from(partial);
            let (a, b) = (m.previous, m.position);
            [
                (a.x + (b.x - a.x) * t) - b.x,
                (a.y + (b.y - a.y) * t) - b.y,
                (a.z + (b.z - a.z) * t) - b.z,
            ]
        };
        for (i, m) in self.mobs.iter().enumerate() {
            if m.removed || m.invisible {
                continue;
            }
            let b = m.bounds();
            let s = shift_of(m);
            let (lo, hi) = (b.min_position(), b.max_position());
            let (lo, hi) = (
                [lo.x + s[0], lo.y + s[1], lo.z + s[2]],
                [hi.x + s[0], hi.y + s[1], hi.z + s[2]],
            );

            if cfg.reach.enabled {
                let in_reach = eye.is_some_and(|e| {
                    let c = b.center();
                    let (dx, dy, dz) = (c.x - e[0], c.y - e[1], c.z - e[2]);
                    (dx * dx + dy * dy + dz * dz).sqrt() <= reach
                });
                let green = match cfg.reach.mode {
                    ReachMode::Nearby => in_reach,
                    ReachMode::Crosshair => in_reach && target == Some(i),
                };
                g.cuboid(
                    lo,
                    hi,
                    if green { near } else { far },
                    STROKE_WIDTH,
                );
            }

            if client_active {
                let is_player = m.kind.id.ends_with("player");
                let color = if is_player {
                    client_cfg.player_color
                } else {
                    client_cfg.esp_color
                };
                if client_cfg.entity_esp {
                    g.cuboid_on_top(
                        lo,
                        hi,
                        argb_rgb(color),
                        2.0,
                    );
                }
                if client_cfg.tracers {
                    let c = b.center();
                    g.on_top.push(saturn_client::gizmos::Line {
                        start: tracer_eye,
                        end: [c.x + s[0], c.y + s[1], c.z + s[2]],
                        color: argb_rgb(color),
                        width: client_cfg.tracer_width,
                    });
                }
            }
        }
        if !client_active {
            return;
        }
        // The storage and item ESPs see through walls, within 128 blocks.
        let near_eye = |x: f64, y: f64, z: f64| {
            eye.is_some_and(|e| {
                let (dx, dy, dz) = (x - e[0], y - e[1], z - e[2]);
                dx * dx + dy * dy + dz * dz <= f64::from(client_cfg.esp_distance).powi(2)
            })
        };
        if client_cfg.chest_esp || client_cfg.storage_esp {
            for (&(x, y, z), be) in &self.world.block_entities {
                let (fx, fy, fz) = (f64::from(x), f64::from(y), f64::from(z));
                if !near_eye(fx + 0.5, fy + 0.5, fz + 0.5) {
                    continue;
                }
                // A chest-type container holds 27+ slots; the smaller
                // Chest entries are hoppers, dispensers and droppers.
                let color = match be {
                    saturn_client::containers::BlockEntity::Chest(slots) if slots.len() >= 27 => {
                        client_cfg.chest_esp.then_some(argb_rgb(client_cfg.storage_color))
                    }
                    saturn_client::containers::BlockEntity::Chest(_)
                    | saturn_client::containers::BlockEntity::Furnace(_)
                    | saturn_client::containers::BlockEntity::Brewing(_)
                    | saturn_client::containers::BlockEntity::Crafter(_) => {
                        client_cfg.storage_esp.then_some(argb_rgb(client_cfg.storage_color))
                    }
                    _ => None,
                };
                if let Some(color) = color {
                    g.cuboid_on_top([fx, fy, fz], [fx + 1.0, fy + 1.0, fz + 1.0], color, 2.0);
                }
            }
        }
        if client_cfg.item_esp {
            for item in &self.dropped {
                let p = item.position;
                if !near_eye(p.x, p.y, p.z) {
                    continue;
                }
                let b = item.bounds();
                let (lo, hi) = (b.min_position(), b.max_position());
                g.cuboid_on_top([lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z], argb_rgb(client_cfg.item_color), 1.5);
            }
        }
        // Xray's Highlight mode: boxes around the chosen ores (the world
        // stays whole; the scan is game/cheats.rs's).
        if client_cfg.xray
            && matches!(
                client_cfg.xray_mode,
                saturn_client::addon_config::XrayMode::Highlight
            )
        {
            let color = argb_rgb(client_cfg.esp_color);
            for p in &self.cheats.xray_boxes {
                let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
                g.cuboid_on_top([x - 0.02, y - 0.02, z - 0.02], [x + 1.02, y + 1.02, z + 1.02], color, 1.0);
            }
        }
        if client_cfg.breadcrumbs {
            for pair in self.cheats.breadcrumbs.windows(2) {
                g.on_top.push(saturn_client::gizmos::Line {
                    start: pair[0],
                    end: pair[1],
                    color: argb_rgb(client_cfg.esp_color),
                    width: 2.0,
                });
            }
        }
    }
    /// Waypoints as see-through billboards (`RenderPipelines.TEXT_SEE_THROUGH`):
    /// the name and distance, coloured, visible through blocks. Matched by
    /// dimension; appended to the frame's see-through name-tag pass.
    pub(super) fn addons_waypoint_geometry(&mut self, camera: DVec3, see_through: &mut Vec<Vertex>) {
        if self.title.is_some() || self.ui.hide_gui {
            return;
        }
        let dim = self.dim.id();
        let Some(p) = self.player.as_ref() else {
            return;
        };
        let at = DVec3::new(p.position.x, p.position.y, p.position.z);
        let mut patches = Vec::new();
        let world = &self.waypoint_world;
        for w in &self.settings.addons.waypoints {
            if !w.enabled
                || w.dimension != dim
                || (!w.world.is_empty() && &w.world != world)
            {
                continue;
            }
            let pos = DVec3::from_array(w.position);
            let dist = (pos - at).length();
            let label = format!("{} {:.0}m", w.name, dist);
            let lines = [(Text::colored(label, rgb(w.color)), 0.0)];
            patches.extend(self.name_tag_quads(
                pos - camera,
                &lines,
                0xFF,
                true,
                2,
                0,
                NAME_TAG_UNIT,
                see_through,
            ));
        }
        self.map_patches.extend(patches);
    }
    /// A received chat line's display treatment: a grey `[HH:MM] ` prefix when
    /// timestamps are on. The content keeps its own style.
    pub(super) fn addons_chat_display(&self, content: Text, _source: ChatSource) -> Text {
        if self.settings.addons.chat.timestamps {
            let stamp = format!("[{}] ", chrono::Local::now().format("%H:%M"));
            return Text::colored(stamp, GRAY).append(content);
        }
        content
    }
    /// A received chat line's side effects: auto-GG on a configured completion
    /// phrase (rate-limited), and the client-side kill sound when a death
    /// message credits the local player as the killer.
    pub(super) fn addons_chat_events(&mut self, plain: &str, _source: ChatSource) {
        let cfg = self.settings.addons.clone();
        let lower = plain.to_lowercase();
        if cfg.chat.auto_gg
            && !cfg.chat.completion_phrases.is_empty()
            && cfg
                .chat
                .completion_phrases
                .iter()
                .any(|p| lower.contains(&p.to_lowercase()))
        {
            let now = self.started.elapsed().as_secs_f64();
            let last = self.extras.auto_gg_at.unwrap_or(f64::NEG_INFINITY);
            if now - last >= 5.0 {
                self.extras.auto_gg_at = Some(now);
                let msg = cfg.chat.gg_message.clone();
                self.send_chat(&msg);
            }
        }
        if cfg.kill_sound.enabled
            && let Some(name) = self.remote.as_ref().map(|r| r.profile_name.clone())
            && !name.is_empty()
            && lower.rfind(" by ").is_some_and(|i| lower[i + 4..].contains(&name.to_lowercase()))
        {
            // `ClientLevel.playLocalSound` at the listener: a client-only
            // flourish, no attenuation. A configured local Ogg file plays in
            // place of the preset event (dragon, firework, totem).
            if cfg.kill_sound.file.is_empty() {
                self.audio
                    .play(&cfg.kill_sound.event, None, cfg.kill_sound.volume, 1.0);
            } else {
                self.audio.play_file(
                    std::path::Path::new(&cfg.kill_sound.file),
                    cfg.kill_sound.volume,
                );
            }
            if cfg.kill_sound.effects
                && let Some(at) = self.eye_position()
            {
                // A short totem-style ring around the listener, client-only.
                let opts = saturn_client::particles::ParticleOptions::simple(
                    saturn_client::particles::ParticleType::TotemOfUndying,
                );
                for i in 0..12 {
                    let a = f64::from(i) * std::f64::consts::TAU / 12.0;
                    let v = [a.cos() * 0.3, 0.25, a.sin() * 0.3];
                    self.particles.add(&opts, at, v);
                }
            }
        }
    }
    /// Item tooltip extras (`native_tooltip`): AppleSkin-style food numbers
    /// (`FoodProperties` nutrition/saturation) and a shulker box's contents
    /// (`ItemContainerContents.addToTooltip`), each behind its own toggle. The
    /// vanilla container lines are suppressed for a previewed shulker box so
    /// the list is not drawn twice.
    pub(super) fn addons_tooltip(&self, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
        let a = &self.settings.addons;
        if a.food_info
            && let Some(item) = self.res.items().get(&stack.item)
            && let Some((nutrition, saturation)) = item.food
        {
            lines.push((Text::colored(format!("Nutrition: {nutrition}"), 0xFFAA00), u32::MAX));
            lines.push((Text::colored(format!("Saturation: {saturation:.1}"), GRAY), u32::MAX));
        }
        if a.shulker_preview
            && stack.item.ends_with("shulker_box")
            && let Some(data) = stack.data()
            && !data.container.is_empty()
        {
            lines.push((Text::colored("Contents:", GRAY), u32::MAX));
            for (_, slot) in &data.container {
                let name = lang::tr(&format!("item.{}", slot.item.replace(':', ".")), &[]);
                let count = slot.count;
                lines.push((Text::colored(format!("  {name} x{count}"), WHITE), u32::MAX));
            }
        }
    }
    /// A custom crosshair (`Hud.extractCrosshair`): the configured preset drawn
    /// as coloured rects (or an atlas image), keeping vanilla's attack
    /// indicator. Only called when the style is not `Vanilla`.
    pub(super) fn addons_crosshair(
        &self,
        wi: i32,
        hi: i32,
        attack: Option<f32>,
        full: bool,
    ) -> Vec<GuiDraw> {
        let c = &self.settings.addons.crosshair;
        let (cx, cy) = (wi / 2, hi / 2);
        let s = c.size.round() as i32;
        let g = c.gap.round() as i32;
        let t = (c.thickness.round() as i32).max(1);
        let color = argb(c.color);
        let mut out = Vec::new();
        let image_drawn = c.style == CrosshairStyle::Image
            && !c.image.is_empty()
            && self.gui.atlas.sprites.contains_key(c.image.as_str());
        if image_drawn {
            out.push(GuiDraw::Sprite {
                sprite: std::borrow::Cow::Owned(c.image.clone()),
                x: cx - s,
                y: cy - s,
                w: s * 2,
                h: s * 2,
                region: None,
                color: u32::MAX,
                blend: hud_layout::Blend::Textured,
            });
        } else {
            let h = t / 2;
            match c.style {
                CrosshairStyle::Dot => cross_rect(&mut out, [cx - t, cy - t, cx + t, cy + t], color, c.outline),
                CrosshairStyle::Ring => {
                    cross_rect(&mut out, [cx - s, cy - s, cx + s, cy - s + t], color, c.outline);
                    cross_rect(&mut out, [cx - s, cy + s - t, cx + s, cy + s], color, c.outline);
                    cross_rect(&mut out, [cx - s, cy - s, cx - s + t, cy + s], color, c.outline);
                    cross_rect(&mut out, [cx + s - t, cy - s, cx + s, cy + s], color, c.outline);
                }
                // Cross, and an Image whose sprite is not in the atlas.
                _ => {
                    cross_rect(&mut out, [cx - s, cy - h, cx - g, cy - h + t], color, c.outline);
                    cross_rect(&mut out, [cx + g, cy - h, cx + s, cy - h + t], color, c.outline);
                    cross_rect(&mut out, [cx - h, cy - s, cx - h + t, cy - g], color, c.outline);
                    cross_rect(&mut out, [cx - h, cy + g, cx - h + t, cy + s], color, c.outline);
                }
            }
        }
        // Keep the attack indicator; drop only vanilla's base crosshair sprite.
        for d in hud_layout::crosshair(wi, hi, attack, full) {
            if let GuiDraw::Sprite { sprite, .. } = &d
                && sprite == "hud/crosshair"
            {
                continue;
            }
            out.push(d);
        }
        out
    }
}

/// The keystrokes overlay: a compact WASD grid plus the mouse buttons, each
/// box lighting while its action is held, filtered by `input_display`. Drawn
/// at base size then scaled about its anchor so the text scales with the boxes.
fn draw_keystrokes(
    batch: &mut HudBatch,
    atlas: &HudAtlas,
    pos: Position,
    display: InputDisplay,
    held: &[bool; 9],
    labels: &[String; 9],
    scale: f32,
    opacity: f32,
) {
    let keys = display != InputDisplay::Mouse;
    let mouse = display != InputDisplay::Keyboard;
    let (bw, bh, gap) = (22.0, 16.0, 2.0);
    let step_x = bw + gap;
    let step_y = bh + gap;
    let cols = if keys { 3 } else { 2 };
    let rows = usize::from(keys) * 3 + usize::from(mouse);
    let base_w = cols as f32 * bw + (cols as f32 - 1.0) * gap;
    let base_h = rows as f32 * bh + (rows.saturating_sub(1)) as f32 * gap;
    let [ax, ay] = pos.pixels([batch.width, batch.height], [base_w * scale, base_h * scale]);
    let start = batch.vertices.len();
    {
        let mut box_at = |col: usize, row: usize, idx: usize| {
            let x = ax + col as f32 * step_x;
            let y = ay + row as f32 * step_y;
            extras_hud::draw_key_box(batch, atlas, [x, y, bw, bh], &labels[idx], held[idx], opacity);
        };
        if keys {
            box_at(1, 0, 0); // W
            box_at(0, 1, 1); // A
            box_at(1, 1, 2); // S
            box_at(2, 1, 3); // D
            box_at(0, 2, 5); // Shift
            box_at(1, 2, 4); // Space
            box_at(2, 2, 6); // Ctrl
        }
        if mouse {
            let row = if keys { 3 } else { 0 };
            box_at(0, row, 7); // LMB
            box_at(1, row, 8); // RMB
        }
    }
    batch.scale_since(start, ax, ay, scale, scale);
}