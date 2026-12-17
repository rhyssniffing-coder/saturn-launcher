//! A conservative bridge from the profile-scoped `saturn-addons.json`
//! ([`crate::addon_config::AddonConfig`]) onto the legacy fields the game
//! already reads. [`crate::settings::Settings::load`] calls [`apply`] **only**
//! when that file is actually present and parsed successfully; otherwise the
//! legacy `saturn-extras.txt` (`crate::extras::Extras`) and `options.txt` stay
//! authoritative. The bridge is deliberately surgical: it writes only the
//! fields below and never resets the rest of `Extras`/`Settings`, so unrelated
//! in-game options (dynamic lights, auto-reconnect, own name tag, chat/video
//! options, ...) survive untouched.
//!
//! A present file is authoritative even where a value equals the addon
//! default: serde fills absent keys with defaults and the launcher writes the
//! whole contract, so a default in the file is an explicit "off". The full,
//! authoritative config for every field always remains in
//! `Settings::addons`; this module only mirrors a subset onto the legacy bus.
//!
//! # Live: mirrored onto a legacy field with an existing runtime consumer
//! - `fullbright` -> `Extras::fullbright` (renderer `gamma`/fullbright).
//! - `zoom`, `zoom_key`, `zoom_factor` -> `Extras::zoom`/`zoom_key`/
//!   `zoom_level`, `zoom_smooth` -> `Extras::zoom_smooth`.
//! - `hud.fps`/`cps`/`keystrokes` -> `Extras::fps`/`keystrokes_cps`/
//!   `keystrokes`; `hud.stats_position`/`keys_position` ->
//!   `Extras::fps_corner`/`keystrokes_corner` (fraction to screen corner).
//! - `minimap.*` -> `Extras::minimap`, `minimap_corner`, `minimap_size`,
//!   `minimap_round`, `minimap_zoom`, `minimap_rotate` (snapped to the legacy
//!   discrete steps).
//! - `mouse_tweaks` -> `Extras::mouse_tweaks`; `sort` -> `Extras::sort`.
//! - `sprint` -> `Settings::toggle_sprint` (the vanilla toggleSprint option).
//!   `Toggle` turns it on; `Hold` (default) and `Always` leave it off.
//!
//! # Persisted-only: no matching legacy field or runtime consumer
//! These stay authoritative in `Settings::addons` and are *not* wired to any
//! behaviour, to avoid inventing false runtime effects:
//! `zoom_scroll`; `hud.input_display`, `scale`, `opacity`, `coordinates`,
//! `armor`, `effects`, `totems`, `ping`, `armor_position`, `effects_position`;
//! `short_fire`/`short_shield`; the whole `crosshair` (style, color, size,
//! gap, thickness, outline, image); `reach` and `hitbox_far`/`hitbox_reach`;
//! `chat.enhanced`/`timestamps`/`auto_gg`/`gg_message`/`completion_phrases`;
//! `freecam`/`freecam_speed`, `xray`, `motion_blur`, `item_physics`,
//! `shulker_preview`, `waypoints`, `kill_sound`, `food_info`; `ui_theme`,
//! `ui_motion`, `ui_opacity`;
//! and the `extra` unknown-root map.
use crate::addon_config::{AddonConfig, Position, SprintMode};
use crate::extras::{Corner, Extras, MINIMAP_SIZES, MINIMAP_ZOOMS};
use crate::settings::Settings;

/// A `Position` fraction (0..1) to the legacy HUD screen `Corner`.
fn corner(p: Position) -> Corner {
    match (p.x >= 0.5, p.y >= 0.5) {
        (false, false) => Corner::TopLeft,
        (true, false) => Corner::TopRight,
        (false, true) => Corner::BottomLeft,
        (true, true) => Corner::BottomRight,
    }
}
/// Snap a minimap size in pixels to the legacy `MINIMAP_SIZES` steps.
fn nearest_size(size: u16) -> u8 {
    let target = i32::from(size);
    MINIMAP_SIZES
        .iter()
        .map(|&(s, _)| s)
        .min_by_key(|&s| (i32::from(s) - target).abs())
        .unwrap_or(96)
}
/// Snap blocks-per-pixel to the legacy `MINIMAP_ZOOMS` steps.
fn nearest_zoom(z: f32) -> f32 {
    MINIMAP_ZOOMS
        .iter()
        .copied()
        .min_by(|a, b| (*a - z).abs().total_cmp(&(*b - z).abs()))
        .unwrap_or(1.0)
}
/// Overwrite only the matching legacy `Extras` fields from `addons`.
fn bridge_extras(e: &mut Extras, a: &AddonConfig) {
    e.fullbright = a.fullbright;
    e.zoom = a.zoom;
    if a.zoom_key.starts_with("key.") {
        e.zoom_key = a.zoom_key.clone();
    }
    e.zoom_level = a.zoom_factor.round().clamp(2.0, 10.0) as u8;
    e.zoom_smooth = a.zoom_smooth;

    e.fps = a.hud.fps;
    e.keystrokes = a.hud.keystrokes;
    e.keystrokes_cps = a.hud.cps;
    e.fps_corner = corner(a.hud.stats_position);
    e.keystrokes_corner = corner(a.hud.keys_position);

    e.minimap = a.minimap.enabled;
    e.minimap_corner = corner(a.minimap.position);
    e.minimap_size = nearest_size(a.minimap.size);
    e.minimap_round = a.minimap.round;
    e.minimap_zoom = nearest_zoom(a.minimap.blocks_per_pixel);
    e.minimap_rotate = a.minimap.rotate;

    e.mouse_tweaks = a.mouse_tweaks;
    e.sort = a.sort;
}
/// Make a present `saturn-addons.json` authoritative over the matching legacy
/// fields. Call only after `Settings::load` confirmed the file exists and was
/// parsed; see the module docs for the exact live/persisted-only split.
pub fn apply(settings: &mut Settings) {
    let a = settings.addons.clone();
    bridge_extras(&mut settings.extras, &a);
    // SprintMode::Toggle is the vanilla toggleSprint option the game reads.
    // Hold (default) and Always leave it off; Always has no vanilla switch and
    // remains authoritative in `addons.sprint` (persisted-only).
    settings.toggle_sprint = a.sprint == SprintMode::Toggle;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn parsed() -> AddonConfig {
        AddonConfig::parse(
            br#"{
                "fullbright": true,
                "zoom": true, "zoom_key": "key.keyboard.c", "zoom_factor": 6.0,
                "zoom_smooth": false, "zoom_scroll": false,
                "hud": {"fps": true, "cps": true, "keystrokes": true,
                        "stats_position": {"x": 0.9, "y": 0.1},
                        "keys_position": {"x": 0.1, "y": 0.9}},
                "minimap": {"enabled": true, "size": 128, "blocks_per_pixel": 2.0,
                            "rotate": true, "round": false,
                            "position": {"x": 0.05, "y": 0.95}},
                "mouse_tweaks": true, "sort": true,
                "sprint": "toggle"
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn mirrors_matching_fields_and_leaves_unrelated_legacy_options_alone() {
        let mut s = Settings::default();
        s.addons = parsed();
        // Unrelated legacy fields, set away from their defaults: the bridge
        // must not clobber any of them.
        s.extras.dynamic_lights = true;
        s.extras.auto_reconnect = true;
        s.extras.own_name_tag = true;
        s.extras.mouse_tweaks_wheel = false;
        s.extras.sort_key = "key.keyboard.r".into();
        s.extras.zoom_sensitivity = false;
        s.extras.fps_lows = true;
        s.toggle_crouch = true;

        apply(&mut s);
        let e = &s.extras;
        assert!(e.fullbright && e.zoom);
        assert_eq!(e.zoom_key, "key.keyboard.c");
        assert_eq!(e.zoom_level, 6);
        assert!(!e.zoom_smooth);
        assert!(e.fps && e.keystrokes && e.keystrokes_cps);
        assert_eq!(e.fps_corner, Corner::TopRight);
        assert_eq!(e.keystrokes_corner, Corner::BottomLeft);
        assert!(e.minimap && e.minimap_rotate && !e.minimap_round);
        assert_eq!(e.minimap_corner, Corner::BottomLeft);
        assert_eq!(e.minimap_size, 128);
        assert_eq!(e.minimap_zoom, 2.0);
        assert!(e.mouse_tweaks && e.sort);
        assert!(s.toggle_sprint);
        // Unrelated fields survive.
        assert!(e.dynamic_lights && e.auto_reconnect && e.own_name_tag);
        assert!(!e.mouse_tweaks_wheel);
        assert_eq!(e.sort_key, "key.keyboard.r");
        assert!(!e.zoom_sensitivity);
        assert!(e.fps_lows);
        assert!(s.toggle_crouch);
        assert_eq!(s.fov, 70.0);
    }

    #[test]
    fn conversions_snap_to_the_legacy_discrete_steps() {
        assert_eq!(corner(Position { x: 0.02, y: 0.04 }), Corner::TopLeft);
        assert_eq!(corner(Position { x: 0.98, y: 0.04 }), Corner::TopRight);
        assert_eq!(corner(Position { x: 0.02, y: 0.75 }), Corner::BottomLeft);
        assert_eq!(corner(Position { x: 0.98, y: 0.75 }), Corner::BottomRight);
        assert_eq!(nearest_size(70), 64);
        assert_eq!(nearest_size(100), 96);
        assert_eq!(nearest_size(160), 128);
        assert_eq!(nearest_zoom(0.6), 0.5);
        assert_eq!(nearest_zoom(3.5), 4.0);
    }

    #[test]
    fn sprint_hold_and_always_do_not_enable_toggle_sprint() {
        let mut s = Settings::default();
        s.addons.sprint = SprintMode::Always;
        apply(&mut s);
        assert!(!s.toggle_sprint);
        s.addons.sprint = SprintMode::Hold;
        apply(&mut s);
        assert!(!s.toggle_sprint);
    }

    #[test]
    fn a_present_file_is_authoritative_but_an_absent_one_is_not() {
        let root = std::env::temp_dir().join(format!(
            "saturn-addon-bridge-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let options = root.join("options.txt"); // intentionally absent
        let legacy = root.join(crate::extras::FILE);
        let addons = root.join(crate::addon_config::FILE);
        // Legacy file: fullbright on, mouse tweaks off, sort on, plus an
        // unrelated field (dynamic lights) that must never be clobbered.
        fs::write(
            &legacy,
            "fullbright:true\nmouseTweaks:false\nsort:true\ndynamicLights:true\n",
        )
        .unwrap();

        // No addon file: the legacy bus stays authoritative.
        let plain = Settings::load(&options);
        assert!(plain.extras.fullbright);
        assert!(!plain.extras.mouse_tweaks);
        assert!(plain.extras.sort);
        assert!(plain.extras.dynamic_lights);

        // A present, valid addon file with opposite values wins.
        fs::write(
            &addons,
            r#"{"fullbright":false,"mouse_tweaks":true,"sort":false}"#,
        )
        .unwrap();
        let bridged = Settings::load(&options);
        assert!(!bridged.extras.fullbright);
        assert!(bridged.extras.mouse_tweaks);
        assert!(!bridged.extras.sort);
        // The unrelated legacy option is still untouched.
        assert!(bridged.extras.dynamic_lights);

        // A malformed file must not replace the legacy values with defaults.
        fs::write(&addons, b"not JSON").unwrap();
        let malformed = Settings::load(&options);
        assert!(malformed.extras.fullbright);
        assert!(!malformed.extras.mouse_tweaks);
        assert!(malformed.extras.sort);
        assert!(malformed.extras.dynamic_lights);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_empty_but_present_file_is_still_authoritative() {
        let mut s = Settings::default();
        s.extras.fullbright = true; // legacy value
        s.addons = AddonConfig::parse(br#"{}"#).unwrap();
        apply(&mut s);
        // serde fills absent keys with defaults; a present file is the whole
        // authoritative contract, so the default "off" wins.
        assert!(!s.extras.fullbright);
        assert!(!s.toggle_sprint);
    }
}
