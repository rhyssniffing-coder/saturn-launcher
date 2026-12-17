//! Layout of vanilla's `Hud` as draw calls (`GuiGraphicsExtractor` blits,
//! fills and text): the hotbar with its selection, off-hand slot, items and
//! attack indicator, the crosshair, armour, hearts, food, air bubbles, mount
//! hearts and the experience bar, plus the draw-call types and colour
//! helpers the other layouts share (`hud_overlays`, `chat`). Computed without
//! drawing so the parity fixture can compare them with the vanilla client.
use crate::{font::Font, text::Text};
use saturn_core::random::{LegacyRandom, RandomSource};
use std::borrow::Cow;

/// A `Matrix3x2fStack` operation applied to a copy of the current pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PoseOp {
    Translate(f32, f32),
    Scale(f32, f32),
}

/// A JOML `Matrix3x2f` as `[m00, m01, m10, m11, m20, m21]`.
pub type Pose = [f32; 6];
pub const IDENTITY: Pose = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Applies `op` like JOML's `translate` / `scale` (same float order).
pub fn pose_apply(m: &mut Pose, op: PoseOp) {
    match op {
        PoseOp::Translate(x, y) => {
            m[4] += m[0] * x + m[2] * y;
            m[5] += m[1] * x + m[3] * y;
        }
        PoseOp::Scale(x, y) => {
            m[0] *= x;
            m[1] *= x;
            m[2] *= y;
            m[3] *= y;
        }
    }
}

/// The render pipeline of a texture blit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    /// `GUI_TEXTURED`.
    Textured,
    /// `VIGNETTE`: `dst * (1 - src)`.
    Vignette,
    /// `GUI_NAUSEA_OVERLAY`: additive.
    Nausea,
    /// `CROSSHAIR`: `BlendFunction.INVERT`, the colour under it inverted.
    Crosshair,
}
impl Blend {
    pub fn pipeline(self) -> &'static str {
        match self {
            Blend::Textured => "pipeline/gui_textured",
            Blend::Vignette => "pipeline/vignette",
            Blend::Nausea => "pipeline/gui_nausea_overlay",
            Blend::Crosshair => "pipeline/crosshair",
        }
    }
}

/// One `GuiGraphicsExtractor` call.
#[derive(Clone, Debug, PartialEq)]
pub enum GuiDraw {
    /// `blitSprite(pipeline, sprite, x, y, w, h, color)`; `region` =
    /// (spriteW, spriteH, u, v) for the partial overload.
    Sprite {
        sprite: Cow<'static, str>,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        region: Option<[i32; 4]>,
        color: u32,
        blend: Blend,
    },
    /// `blitSprite(pipeline, TextureAtlasSprite, ...)` with a block atlas
    /// sprite (the nether portal overlay).
    AtlasSprite {
        sprite: Cow<'static, str>,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
    },
    /// `blit(pipeline, texture, x, y, u, v, w, h, srcW, srcH, texW, texH,
    /// color)`; `texture` is the path under `textures/` without `.png`.
    Blit {
        texture: Cow<'static, str>,
        blend: Blend,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        uv: [f32; 2],
        src: [i32; 2],
        tex: [i32; 2],
        color: u32,
    },
    /// `fill(x0, y0, x1, y1, color)` with the corners sorted.
    Fill {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
    },
    /// `text(font, text, x, y, argb, dropShadow)`.
    Text {
        text: Text,
        x: i32,
        y: i32,
        color: u32,
        shadow: bool,
    },
    /// `item(owner, stack, x, y, seed)` for a hotbar slot (0-8, 40 = off hand)
    /// under the pose's x/y scale about (cx, cy) (the pop squeeze).
    Item {
        slot: u32,
        x: i32,
        y: i32,
        seed: i32,
        scale: [f32; 2],
        pivot: [f32; 2],
    },
    /// `pose().pushMatrix()` followed by `ops`.
    Push(Vec<PoseOp>),
    /// `pose().popMatrix()`.
    Pop,
}

pub const WHITE: u32 = 0xFFFF_FFFF;

fn sprite(sprite: &'static str, x: i32, y: i32, w: i32, h: i32) -> GuiDraw {
    GuiDraw::Sprite {
        sprite: Cow::Borrowed(sprite),
        x,
        y,
        w,
        h,
        region: None,
        color: WHITE,
        blend: Blend::Textured,
    }
}
fn region(
    sprite: &'static str,
    size: [i32; 2],
    uv: [i32; 2],
    at: [i32; 2],
    w: i32,
    h: i32,
) -> GuiDraw {
    GuiDraw::Sprite {
        sprite: Cow::Borrowed(sprite),
        x: at[0],
        y: at[1],
        w,
        h,
        region: Some([size[0], size[1], uv[0], uv[1]]),
        color: WHITE,
        blend: Blend::Textured,
    }
}
/// A draw through `RenderPipelines.CROSSHAIR`.
fn crosshair_blend(mut d: GuiDraw) -> GuiDraw {
    if let GuiDraw::Sprite { blend, .. } = &mut d {
        *blend = Blend::Crosshair;
    }
    d
}
/// The source rect of a crosshair drawn smaller than its sprite: the centre
/// `w x h` GUI pixels, copied texel for texel, not the whole sprite squashed
/// into them. A 15px sprite's arms are one texel wide, and at a non-integer
/// GUI scale a downscale leaves the centre row and column between physical
/// pixel centres, so a nearest sample hits only transparent texels and the
/// cross disappears. Cropping keeps the arm texels (and their width).
fn crosshair_center_crop(mut r: crate::hud::Rect, w: i32, h: i32) -> crate::hud::Rect {
    let (w, h) = (w.max(0) as f32, h.max(0) as f32);
    let (sw, sh) = (r.w as f32, r.h as f32);
    if sw > 0.0 && w < sw {
        let (du, offset) = (r.u1 - r.u0, (sw - w) / 2.0);
        let u0 = r.u0 + du * offset / sw;
        r.u1 = u0 + du * w / sw;
        r.u0 = u0;
    }
    if sh > 0.0 && h < sh {
        let (dv, offset) = (r.v1 - r.v0, (sh - h) / 2.0);
        let v0 = r.v0 + dv * offset / sh;
        r.v1 = v0 + dv * h / sh;
        r.v0 = v0;
    }
    r
}
/// `graphics.fill`: the corners are sorted.
pub fn fill(x0: i32, y0: i32, x1: i32, y1: i32, color: u32) -> GuiDraw {
    GuiDraw::Fill {
        x0: x0.min(x1),
        y0: y0.min(y1),
        x1: x0.max(x1),
        y1: y0.max(y1),
        color,
    }
}
/// `graphics.text`: dropped when fully transparent.
fn text(out: &mut Vec<GuiDraw>, text: Text, x: i32, y: i32, color: u32, shadow: bool) {
    if color >> 24 != 0 {
        out.push(GuiDraw::Text {
            text,
            x,
            y,
            color,
            shadow,
        });
    }
}
/// `Options.getBackgroundColor(float)`: `chat_only` = `backgroundForChatOnly`.
pub fn background_color(chat_only: bool, opacity: f64, default: f32) -> u32 {
    let a = if chat_only { default } else { opacity as f32 };
    color_from_float(a, 0.0, 0.0, 0.0)
}

/// `Mth.floor`.
pub fn floor(x: f32) -> i32 {
    let i = x as i32;
    if x < i as f32 { i - 1 } else { i }
}
/// `Mth.ceil`.
pub fn ceil(x: f32) -> i32 {
    let i = x as i32;
    if x > i as f32 { i + 1 } else { i }
}
/// `ARGB.as8BitChannel`.
pub fn as8(v: f32) -> u32 {
    floor(v * 255.0) as u32
}
/// `ARGB.white(float)`.
pub fn white(alpha: f32) -> u32 {
    (as8(alpha) << 24) | 0xFF_FFFF
}
/// `ARGB.colorFromFloat`.
pub fn color_from_float(a: f32, r: f32, g: f32, b: f32) -> u32 {
    argb(as8(a), as8(r), as8(g), as8(b))
}
/// `ARGB.color(a, r, g, b)`.
pub fn argb(a: u32, r: u32, g: u32, b: u32) -> u32 {
    (a & 255) << 24 | (r & 255) << 16 | (g & 255) << 8 | (b & 255)
}
/// `ARGB.multiply`.
pub fn multiply(l: u32, r: u32) -> u32 {
    if l == WHITE {
        return r;
    }
    if r == WHITE {
        return l;
    }
    let c = |s: u32| ((l >> s) & 255) * ((r >> s) & 255) / 255;
    argb(c(24), c(16), c(8), c(0))
}
/// `Mth.lerpDiscrete`.
pub fn lerp_discrete(alpha: f32, p0: i32, p1: i32) -> i32 {
    p0 + floor(alpha * (p1 - p0 - 1) as f32) + i32::from(alpha > 0.0)
}
/// `Mth.hsvToArgb`.
pub fn hsv_to_argb(hue: f32, saturation: f32, value: f32, alpha: u32) -> u32 {
    let h = (hue * 6.0) as i32 % 6;
    let f = hue * 6.0 - h as f32;
    let p = value * (1.0 - saturation);
    let q = value * (1.0 - f * saturation);
    let t = value * (1.0 - (1.0 - f) * saturation);
    let (r, g, b) = match h {
        0 => (value, t, p),
        1 => (q, value, p),
        2 => (p, value, t),
        3 => (p, q, value),
        4 => (t, p, value),
        _ => (value, p, q),
    };
    let c = |v: f32| ((v * 255.0) as i32).clamp(0, 255) as u32;
    argb(alpha, c(r), c(g), c(b))
}
/// `Font.width` of styled text.
pub fn width(font: &Font, t: &Text) -> i32 {
    font.width_text(t) as i32
}

/// `Hud.extractItemHotbar` inputs.
pub struct HotbarInputs {
    pub selected: i32,
    /// The main arm is the right one (the off hand sits left of the hotbar).
    pub right_handed: bool,
    pub offhand: bool,
    /// Pop time minus partial tick (`ItemStack.getPopTime`) per hotbar slot
    /// that holds an item, then the off hand.
    pub slots: [Option<f32>; 9],
    pub offhand_pop: f32,
    /// `getAttackStrengthScale(0)` when the attack indicator is in HOTBAR mode.
    pub attack: Option<f32>,
}

/// `Hud.extractItemHotbar`.
pub fn hotbar(w: i32, h: i32, i: &HotbarInputs) -> Vec<GuiDraw> {
    let mut out = Vec::new();
    let center = w / 2;
    out.push(sprite("hud/hotbar", center - 91, h - 22, 182, 22));
    out.push(sprite(
        "hud/hotbar_selection",
        center - 91 - 1 + i.selected * 20,
        h - 22 - 1,
        24,
        23,
    ));
    // The off hand is opposite the main arm.
    let offhand_left = i.right_handed;
    if i.offhand {
        if offhand_left {
            out.push(sprite(
                "hud/hotbar_offhand_left",
                center - 91 - 29,
                h - 23,
                29,
                24,
            ));
        } else {
            out.push(sprite(
                "hud/hotbar_offhand_right",
                center + 91,
                h - 23,
                29,
                24,
            ));
        }
    }
    let slot = |slot: u32, x: i32, y: i32, seed: i32, pop: f32, out: &mut Vec<GuiDraw>| {
        let (scale, pivot) = if pop > 0.0 {
            let squeeze = 1.0 + pop / 5.0;
            (
                [1.0 / squeeze, (squeeze + 1.0) / 2.0],
                [(x + 8) as f32, (y + 12) as f32],
            )
        } else {
            ([1.0, 1.0], [0.0, 0.0])
        };
        out.push(GuiDraw::Item {
            slot,
            x,
            y,
            seed,
            scale,
            pivot,
        });
    };
    let mut seed = 1;
    for (n, pop) in i.slots.iter().enumerate() {
        if let Some(pop) = pop {
            slot(
                n as u32,
                center - 90 + n as i32 * 20 + 2,
                h - 16 - 3,
                seed,
                *pop,
                &mut out,
            );
        }
        seed += 1;
    }
    if i.offhand {
        let x = if offhand_left {
            center - 91 - 26
        } else {
            center + 91 + 10
        };
        slot(40, x, h - 16 - 3, seed, i.offhand_pop, &mut out);
    }
    if let Some(scale) = i.attack
        && scale < 1.0
    {
        let y = h - 20;
        let x = if offhand_left {
            center + 91 + 6
        } else {
            center - 91 - 22
        };
        let progress = (scale * 19.0) as i32;
        out.push(sprite(
            "hud/hotbar_attack_indicator_background",
            x,
            y,
            18,
            18,
        ));
        out.push(region(
            "hud/hotbar_attack_indicator_progress",
            [18, 18],
            [0, 18 - progress],
            [x, y + 18 - progress],
            18,
            progress,
        ));
    }
    out
}

/// `Hud.extractCrosshair`'s full attack indicator: at full strength on a
/// living, alive `crosshairPickEntity` (`target`) with a weapon slower than
/// `MIN_CROSSHAIR_ATTACK_SPEED` (`delay` is
/// `getCurrentItemAttackStrengthDelay`).
pub fn full_attack_indicator(scale: f32, delay: f32, target: Option<bool>) -> bool {
    scale >= 1.0 && delay > 5.0 && target == Some(true)
}

/// `Hud.extractCrosshair` (first person, not hidden for spectators), every
/// sprite through the inverting `CROSSHAIR` pipeline: `attack` is
/// `getAttackStrengthScale(0)` in CROSSHAIR indicator mode and `full`
/// whether the full indicator shows ([`full_attack_indicator`]).
pub fn crosshair(w: i32, h: i32, attack: Option<f32>, full: bool) -> Vec<GuiDraw> {
    crosshair_draws(w, h, attack, full)
        .into_iter()
        .map(crosshair_blend)
        .collect()
}

/// `Hud.extractCrosshair` with the launcher's "Crosshair size" applied to the
/// **Vanilla** preset. The slider used to be a no-op there, so a player could
/// not shrink a crosshair a resource pack had made too large. `size` 5.0 is
/// the shipped default and maps to 1:1 vanilla (the 15x15 sprite whose white
/// plus is 9px across); lower values keep the centre of the sprite at 1:1
/// (`paint` crops it) rather than squashing the arms sub-pixel.
/// The attack indicator keeps vanilla's exact position and sprites.
pub fn crosshair_sized(w: i32, h: i32, attack: Option<f32>, full: bool, size: f32) -> Vec<GuiDraw> {
    let scale = (size / 5.0).clamp(0.35, 2.0);
    if (scale - 1.0).abs() <= f32::EPSILON {
        return crosshair(w, h, attack, full);
    }
    let side = crosshair_side(scale);
    crosshair_draws_sized(w, h, attack, full, side)
        .into_iter()
        .map(crosshair_blend)
        .collect()
}

/// The scaled side of the 15x15 crosshair sprite, always **odd**.
///
/// The vanilla sprite is a plus centred on one texel: 15 wide with the white
/// arms meeting on column 7. The centre crop in `paint` takes an odd side, so
/// the arm texel sits exactly in the middle of every size. An even side would
/// centre the crop between two texels and the cross would read as a T or an L.
fn crosshair_side(scale: f32) -> i32 {
    // Round to the nearest odd side, ties shrinking: the slider's job is to
    // make a too-large pack crosshair smaller, so it must never grow one.
    let side = (15.0 * scale).round() as i32;
    let side = if side % 2 == 0 { side - 1 } else { side };
    side.clamp(5, 29)
}
fn crosshair_draws(w: i32, h: i32, attack: Option<f32>, full: bool) -> Vec<GuiDraw> {
    crosshair_draws_sized(w, h, attack, full, 15)
}
fn crosshair_draws_sized(
    w: i32,
    h: i32,
    attack: Option<f32>,
    full: bool,
    side: i32,
) -> Vec<GuiDraw> {
    let mut out = vec![sprite("hud/crosshair", (w - side) / 2, (h - side) / 2, side, side)];
    if let Some(scale) = attack {
        let (x, y) = (w / 2 - 8, h / 2 - 7 + 16);
        if full {
            out.push(sprite("hud/crosshair_attack_indicator_full", x, y, 16, 16));
        } else if scale < 1.0 {
            let progress = (scale * 17.0) as i32;
            out.push(sprite(
                "hud/crosshair_attack_indicator_background",
                x,
                y,
                16,
                4,
            ));
            out.push(region(
                "hud/crosshair_attack_indicator_progress",
                [16, 4],
                [0, 0],
                [x, y],
                progress,
                4,
            ));
        }
    }
    out
}

/// `ExperienceBar.extractBackground` and `ContextualBar.extractExperienceLevel`;
/// `width` measures text with the font.
pub fn experience(
    w: i32,
    h: i32,
    progress: f32,
    level: i32,
    bar: bool,
    width: &dyn Fn(&str) -> i32,
) -> Vec<GuiDraw> {
    let mut out = Vec::new();
    if bar {
        let (left, top) = (w / 2 - 91, h - 32 + 3);
        let filled = (progress * 183.0) as i32;
        out.push(sprite("hud/experience_bar_background", left, top, 182, 5));
        if filled > 0 {
            out.push(region(
                "hud/experience_bar_progress",
                [182, 5],
                [0, 0],
                [left, top],
                filled,
                5,
            ));
        }
    }
    if level > 0 {
        let text = level.to_string();
        let x = (w - width(&text)) / 2;
        let y = h - 24 - 9 - 2;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            self::text(
                &mut out,
                Text::literal(&text),
                x + dx,
                y + dy,
                0xFF00_0000,
                false,
            );
        }
        self::text(&mut out, Text::literal(text), x, y, 0xFF80_FF20, false);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HeartKind {
    Normal,
    Poisoned,
    Withered,
    Frozen,
}

/// State kept between frames (`Hud.lastHealth`, `displayHealth`, ...).
#[derive(Clone, Debug, Default)]
pub struct HealthHud {
    pub last_health: i32,
    pub display_health: i32,
    /// `Util.getMillis()` of the last health change.
    pub last_health_time: i64,
    pub health_blink_time: i64,
    /// `Hud.leftHeight` and `rightHeight` once the health, armor, food, mount
    /// and air layers have run; the selected item name and the action bar sit
    /// above them.
    pub left_height: i32,
    pub right_height: i32,
    /// `Hud.lastBubblePopSoundPlayed`.
    pub last_bubble_pop_sound: i32,
    /// The `ui.hud.bubble_pop` volume and pitch `playAirBubblePoppedSound`
    /// asked for this frame; the caller plays it and clears it.
    pub bubble_pop_sound: Option<(f32, f32)>,
}

pub struct HealthInputs {
    /// `Hud.tickCount`.
    pub tick: i32,
    /// `Util.getMillis()` now.
    pub millis: i64,
    pub health: f32,
    pub max_health: f32,
    pub absorption: f32,
    pub armor: i32,
    pub food: i32,
    pub saturation: f32,
    pub kind: HeartKind,
    pub regeneration: bool,
    pub hunger: bool,
    pub hardcore: bool,
    /// `damageCooldownTime > 0`.
    pub damage_cooldown: bool,
    /// `getAirSupply`, `getMaxAirSupply`, `isEyeInFluid(WATER)`.
    pub air: i32,
    pub max_air: i32,
    pub under_water: bool,
    /// `getVehicleMaxHearts` of the ridden living vehicle (0 = none).
    pub vehicle_hearts: i32,
}

/// `Hud.getVehicleMaxHearts` for a vehicle that shows its health.
pub fn vehicle_max_hearts(max_health: f32) -> i32 {
    (((max_health + 0.5) as i32) / 2).min(30)
}

/// `Hud.extractVehicleHealth`.
pub fn vehicle_health(w: i32, h: i32, hearts: i32, health: f32) -> Vec<GuiDraw> {
    let mut out = Vec::new();
    let current = f64::from(health).ceil() as i32;
    let x_right = w / 2 + 91;
    let mut yo = h - 39;
    let mut hearts = hearts;
    let mut base = 0;
    while hearts > 0 {
        let row = hearts.min(10);
        hearts -= row;
        for i in 0..row {
            let xo = x_right - i * 8 - 9;
            out.push(sprite("hud/heart/vehicle_container", xo, yo, 9, 9));
            if i * 2 + 1 + base < current {
                out.push(sprite("hud/heart/vehicle_full", xo, yo, 9, 9));
            }
            if i * 2 + 1 + base == current {
                out.push(sprite("hud/heart/vehicle_half", xo, yo, 9, 9));
            }
        }
        yo -= 10;
        base += 20;
    }
    out
}

fn heart(
    kind: Option<HeartKind>,
    absorbing: bool,
    hardcore: bool,
    half: bool,
    blink: bool,
) -> &'static str {
    // Hud.HeartType sprites: [full, full_blinking, half, half_blinking] x [normal, hardcore].
    let table: [&'static str; 8] = match (kind, absorbing) {
        (None, _) => [
            "hud/heart/container",
            "hud/heart/container_blinking",
            "hud/heart/container",
            "hud/heart/container_blinking",
            "hud/heart/container_hardcore",
            "hud/heart/container_hardcore_blinking",
            "hud/heart/container_hardcore",
            "hud/heart/container_hardcore_blinking",
        ],
        (_, true) => [
            "hud/heart/absorbing_full",
            "hud/heart/absorbing_full_blinking",
            "hud/heart/absorbing_half",
            "hud/heart/absorbing_half_blinking",
            "hud/heart/absorbing_hardcore_full",
            "hud/heart/absorbing_hardcore_full_blinking",
            "hud/heart/absorbing_hardcore_half",
            "hud/heart/absorbing_hardcore_half_blinking",
        ],
        (Some(HeartKind::Normal), _) => [
            "hud/heart/full",
            "hud/heart/full_blinking",
            "hud/heart/half",
            "hud/heart/half_blinking",
            "hud/heart/hardcore_full",
            "hud/heart/hardcore_full_blinking",
            "hud/heart/hardcore_half",
            "hud/heart/hardcore_half_blinking",
        ],
        (Some(HeartKind::Poisoned), _) => [
            "hud/heart/poisoned_full",
            "hud/heart/poisoned_full_blinking",
            "hud/heart/poisoned_half",
            "hud/heart/poisoned_half_blinking",
            "hud/heart/poisoned_hardcore_full",
            "hud/heart/poisoned_hardcore_full_blinking",
            "hud/heart/poisoned_hardcore_half",
            "hud/heart/poisoned_hardcore_half_blinking",
        ],
        (Some(HeartKind::Withered), _) => [
            "hud/heart/withered_full",
            "hud/heart/withered_full_blinking",
            "hud/heart/withered_half",
            "hud/heart/withered_half_blinking",
            "hud/heart/withered_hardcore_full",
            "hud/heart/withered_hardcore_full_blinking",
            "hud/heart/withered_hardcore_half",
            "hud/heart/withered_hardcore_half_blinking",
        ],
        (Some(HeartKind::Frozen), _) => [
            "hud/heart/frozen_full",
            "hud/heart/frozen_full_blinking",
            "hud/heart/frozen_half",
            "hud/heart/frozen_half_blinking",
            "hud/heart/frozen_hardcore_full",
            "hud/heart/frozen_hardcore_full_blinking",
            "hud/heart/frozen_hardcore_half",
            "hud/heart/frozen_hardcore_half_blinking",
        ],
    };
    table[usize::from(hardcore) * 4 + usize::from(half) * 2 + usize::from(blink)]
}

impl HealthHud {
    /// `Hud.extractPlayerHealth` for a screen of `w` x `h` GUI pixels.
    pub fn layout(&mut self, i: &HealthInputs, w: i32, h: i32) -> Vec<GuiDraw> {
        let mut out = Vec::new();
        let tick = i64::from(i.tick);
        let current = ceil(i.health);
        let blink = self.health_blink_time > tick && (self.health_blink_time - tick) / 3 % 2 == 1;
        if current < self.last_health && i.damage_cooldown {
            self.last_health_time = i.millis;
            self.health_blink_time = tick + 20;
        } else if current > self.last_health && i.damage_cooldown {
            self.last_health_time = i.millis;
            self.health_blink_time = tick + 10;
        }
        if i.millis - self.last_health_time > 1000 {
            self.display_health = current;
            self.last_health_time = i.millis;
        }
        self.last_health = current;
        let old = self.display_health;
        let mut random = LegacyRandom::new(i64::from(i.tick.wrapping_mul(312_871)));
        let mut next = |bound: i32| random.next_int_bound(bound).unwrap_or(0);
        let (x_left, x_right, y_base) = (w / 2 - 91, w / 2 + 91, h - 39);
        let max_health = i.max_health.max(old.max(current) as f32);
        let absorption = ceil(i.absorption);
        let rows = ceil((max_health + absorption as f32) / 2.0 / 10.0);
        let row_height = (10 - (rows - 2)).max(3);
        let mut y_air = y_base - 10;
        self.left_height = 39 + (rows - 1) * row_height + 10 + if i.armor > 0 { 10 } else { 0 };
        // The mount's heart rows (`extractVehicleHealth`); food adds its row below.
        self.right_height = 39 + 10 * ((i.vehicle_hearts + 9) / 10);
        let offset_index = if i.regeneration {
            i.tick % ceil(max_health + 5.0)
        } else {
            -1
        };
        if i.armor > 0 {
            let y = y_base - (rows - 1) * row_height - 10;
            for n in 0..10 {
                let x = x_left + n * 8;
                if n * 2 + 1 < i.armor {
                    out.push(sprite("hud/armor_full", x, y, 9, 9));
                }
                if n * 2 + 1 == i.armor {
                    out.push(sprite("hud/armor_half", x, y, 9, 9));
                }
                if n * 2 + 1 > i.armor {
                    out.push(sprite("hud/armor_empty", x, y, 9, 9));
                }
            }
        }
        let containers = f64::from(max_health / 2.0).ceil() as i32;
        let absorb_containers = (f64::from(absorption) / 2.0).ceil() as i32;
        for c in (0..containers + absorb_containers).rev() {
            let (row, column) = (c / 10, c % 10);
            let x = x_left + column * 8;
            let mut y = y_base - row * row_height;
            if current + absorption <= 4 {
                y += next(2);
            }
            if c < containers && c == offset_index {
                y -= 2;
            }
            out.push(sprite(
                heart(None, false, i.hardcore, false, blink),
                x,
                y,
                9,
                9,
            ));
            let halves = c * 2;
            if c >= containers {
                let ah = halves - containers * 2;
                if ah < absorption {
                    let withered = i.kind == HeartKind::Withered;
                    let name = heart(
                        Some(i.kind),
                        !withered,
                        i.hardcore,
                        ah + 1 == absorption,
                        false,
                    );
                    out.push(sprite(name, x, y, 9, 9));
                }
            }
            if blink && halves < old {
                let name = heart(Some(i.kind), false, i.hardcore, halves + 1 == old, true);
                out.push(sprite(name, x, y, 9, 9));
            }
            if halves < current {
                let name = heart(
                    Some(i.kind),
                    false,
                    i.hardcore,
                    halves + 1 == current,
                    false,
                );
                out.push(sprite(name, x, y, 9, 9));
            }
        }
        if i.vehicle_hearts == 0 {
            let (empty, half, full) = if i.hunger {
                (
                    "hud/food_empty_hunger",
                    "hud/food_half_hunger",
                    "hud/food_full_hunger",
                )
            } else {
                ("hud/food_empty", "hud/food_half", "hud/food_full")
            };
            for n in 0..10 {
                let mut y = y_base;
                if i.saturation <= 0.0 && i.tick % (i.food * 3 + 1) == 0 {
                    y += next(3) - 1;
                }
                let x = x_right - n * 8 - 9;
                out.push(sprite(empty, x, y, 9, 9));
                if n * 2 + 1 < i.food {
                    out.push(sprite(full, x, y, 9, 9));
                }
                if n * 2 + 1 == i.food {
                    out.push(sprite(half, x, y, 9, 9));
                }
            }
            y_air -= 10;
            self.right_height += 10;
        }
        // Hud.extractAirBubbles.
        let max_air = i.max_air.max(1);
        let air = i.air.clamp(0, max_air);
        if i.under_water || air < max_air {
            self.right_height += 10;
            let rows = (f64::from(i.vehicle_hearts) / 10.0).ceil() as i32;
            let y = y_air - (rows - 1) * 10;
            let bubble = |offset: i32| ceil(((air + offset) * 10) as f32 / max_air as f32);
            let full = bubble(-2);
            let popping = bubble(0);
            let delay = i32::from(air != 0 && i.under_water);
            let empty = 10 - bubble(delay);
            if !i.under_water {
                self.last_bubble_pop_sound = 0;
            }
            for b in 1..=10 {
                let x = x_right - (b - 1) * 8 - 9;
                if b <= full {
                    out.push(sprite("hud/air", x, y, 9, 9));
                } else if full != popping && b == popping && i.under_water {
                    out.push(sprite("hud/air_bursting", x, y, 9, 9));
                    // Hud.playAirBubblePoppedSound.
                    if self.last_bubble_pop_sound != b {
                        let volume = 0.5 + 0.1 * (empty - 3 + 1).max(0) as f32;
                        let pitch = 1.0 + 0.1 * (empty - 5 + 1).max(0) as f32;
                        self.bubble_pop_sound = Some((volume, pitch));
                        self.last_bubble_pop_sound = b;
                    }
                } else if b > 10 - empty {
                    let wobble = if empty == 10 && i.tick % 2 == 0 {
                        next(2)
                    } else {
                        0
                    };
                    out.push(sprite("hud/air_empty", x, y + wobble, 9, 9));
                }
            }
        }
        out
    }
}

/// Draws the calls with the HUD batch under their poses; items are left to
/// the caller (they need the item renderer) and so are the vignette and
/// nausea blits (their blending needs the screen-effect pipeline).
pub fn paint(batch: &mut crate::hud::HudBatch, atlas: &crate::hud::HudAtlas, draws: &[GuiDraw]) {
    let mut stack = vec![IDENTITY];
    // One buffer for the sprite keys, instead of a string per drawn sprite.
    let mut name = String::new();
    for d in draws {
        let start = batch.vertices.len();
        let pose = *stack.last().unwrap_or(&IDENTITY);
        match d {
            GuiDraw::Sprite {
                sprite,
                x,
                y,
                w,
                h,
                region,
                color,
                blend,
            } => {
                // Effect sprites belong to the mob_effect atlas directory (a
                // content mod's under its namespace); the other blitSprite
                // ids refer to GUI sprites.
                name.clear();
                let effect = sprite.starts_with("mob_effect/")
                    || sprite
                        .split_once(':')
                        .is_some_and(|(_, path)| path.starts_with("mob_effect/"));
                if !effect {
                    name.push_str("gui/sprites/");
                }
                name.push_str(sprite);
                let found = match effect {
                    true => atlas.sprite_or_missing(&name),
                    false => atlas.sprites.get(name.as_str()).copied(),
                };
                let Some(mut r) = found else {
                    continue;
                };
                // Only the crosshair itself is a shrunk sprite: the attack
                // indicator shares its pipeline but draws at sprite size, and
                // its progress bar is a region of the left part, not a crop.
                if *blend == Blend::Crosshair && sprite.as_ref() == "hud/crosshair" {
                    r = crosshair_center_crop(r, *w, *h);
                }
                if let Some([sw, sh, u, v]) = *region {
                    let (du, dv) = (r.u1 - r.u0, r.v1 - r.v0);
                    let u0 = r.u0 + du * u as f32 / sw as f32;
                    let v0 = r.v0 + dv * v as f32 / sh as f32;
                    r.u1 = u0 + du * *w as f32 / sw as f32;
                    r.v1 = v0 + dv * *h as f32 / sh as f32;
                    r.u0 = u0;
                    r.v0 = v0;
                }
                batch.rect_uv(*x as f32, *y as f32, *w as f32, *h as f32, r, abgr(*color));
                if *blend == Blend::Crosshair {
                    batch.invert_since(start);
                }
            }
            GuiDraw::AtlasSprite {
                sprite,
                x,
                y,
                w,
                h,
                color,
            } => {
                batch.sprite_scaled(
                    atlas,
                    sprite,
                    *x as f32,
                    *y as f32,
                    *w as f32,
                    *h as f32,
                    abgr(*color),
                );
            }
            GuiDraw::Blit {
                texture,
                blend: Blend::Textured,
                x,
                y,
                w,
                h,
                uv,
                src,
                tex,
                color,
            } => {
                let Some(mut r) = atlas.sprites.get(texture.as_ref()).copied() else {
                    continue;
                };
                let (du, dv) = (r.u1 - r.u0, r.v1 - r.v0);
                let u0 = r.u0 + du * uv[0] / tex[0] as f32;
                let v0 = r.v0 + dv * uv[1] / tex[1] as f32;
                r.u1 = r.u0 + du * (uv[0] + src[0] as f32) / tex[0] as f32;
                r.v1 = r.v0 + dv * (uv[1] + src[1] as f32) / tex[1] as f32;
                r.u0 = u0;
                r.v0 = v0;
                batch.rect_uv(*x as f32, *y as f32, *w as f32, *h as f32, r, abgr(*color));
            }
            GuiDraw::Blit { .. } | GuiDraw::Item { .. } => {}
            GuiDraw::Fill {
                x0,
                y0,
                x1,
                y1,
                color,
            } => {
                batch.fill(
                    atlas,
                    *x0 as f32,
                    *y0 as f32,
                    (x1 - x0) as f32,
                    (y1 - y0) as f32,
                    abgr(*color),
                );
            }
            GuiDraw::Text {
                text,
                x,
                y,
                color,
                shadow,
            } => {
                batch.text_styled(atlas, text, *x as f32, *y as f32, abgr(*color), *shadow);
            }
            GuiDraw::Push(ops) => {
                let mut m = pose;
                for op in ops {
                    pose_apply(&mut m, *op);
                }
                stack.push(m);
            }
            GuiDraw::Pop => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
        }
        if pose != IDENTITY {
            for v in &mut batch.vertices[start..] {
                let [x, y] = v.pos;
                v.pos = [
                    pose[0] * x + pose[2] * y + pose[4],
                    pose[1] * x + pose[3] * y + pose[5],
                ];
            }
        }
    }
}

/// An ARGB colour as the HUD batch's packed RGBA.
pub fn abgr(color: u32) -> u32 {
    let [a, r, g, b] = color.to_be_bytes();
    crate::hud::rgba(r, g, b, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(draws: &[GuiDraw]) -> Option<(i32, i32, i32, i32, Blend)> {
        draws.first().and_then(|d| match d {
            GuiDraw::Sprite { sprite, x, y, w, h, blend, .. } if sprite == "hud/crosshair" => {
                Some((*x, *y, *w, *h, *blend))
            }
            _ => None,
        })
    }

    #[test]
    fn the_shipped_default_size_is_exactly_vanilla() {
        // 5.0 is Crosshair::default().size; nothing about the vanilla draw
        // list may change at the default, including the attack indicator.
        for (w, h) in [(320, 240), (427, 255), (1920, 1080)] {
            for attack in [None, Some(0.0), Some(0.5), Some(1.0)] {
                assert_eq!(
                    crosshair_sized(w, h, attack, false, 5.0),
                    crosshair(w, h, attack, false)
                );
            }
        }
    }

    #[test]
    fn the_size_slider_shrinks_the_vanilla_preset() {
        assert_eq!(base(&crosshair(320, 240, None, false)), Some((152, 112, 15, 15, Blend::Crosshair)));
        // 2.5 is half the default: a 15px sprite becomes 7px (odd, so the plus
        // keeps its centre texel), still centred.
        let small = crosshair_sized(320, 240, None, false, 2.5);
        assert_eq!(base(&small), Some((156, 116, 7, 7, Blend::Crosshair)));
        // 1.0 clamps to the 35% floor so the cross never disappears.
        let tiny = crosshair_sized(320, 240, None, false, 1.0);
        assert_eq!(base(&tiny).unwrap().2, 5);
        assert_eq!(base(&tiny).unwrap().3, 5);
    }

    #[test]
    fn a_shrunk_vanilla_crosshair_samples_its_arm_texels() {
        // A 15x15 crosshair at (8,8) in a 64px atlas. Shrinking to 5 GUI
        // pixels must take the centre 5 texels (columns/rows 5..10), which
        // contain the one-texel arms at 7; squashing all 15 texels into 5
        // leaves the arms between physical pixel centres at some GUI scales.
        let sprite = crate::hud::Rect {
            u0: 8.0 / 64.0,
            v0: 8.0 / 64.0,
            u1: 23.0 / 64.0,
            v1: 23.0 / 64.0,
            w: 15,
            h: 15,
        };
        let cropped = crosshair_center_crop(sprite, 5, 5);
        assert_eq!((cropped.u0 * 64.0, cropped.u1 * 64.0), (13.0, 18.0));
        assert_eq!((cropped.v0 * 64.0, cropped.v1 * 64.0), (13.0, 18.0));
        let arm = 8.0 + 7.0;
        assert!(cropped.u0 * 64.0 <= arm && arm + 1.0 <= cropped.u1 * 64.0);
        assert!(cropped.v0 * 64.0 <= arm && arm + 1.0 <= cropped.v1 * 64.0);
        // Enlarging keeps the whole sprite: the slider only shrinks it.
        assert_eq!(crosshair_center_crop(sprite, 21, 21).u0, sprite.u0);
        assert_eq!(crosshair_center_crop(sprite, 21, 21).u1, sprite.u1);
    }

    #[test]
    fn scaling_never_moves_the_attack_indicator() {
        let vanilla = crosshair(320, 240, Some(0.5), false);
        let scaled = crosshair_sized(320, 240, Some(0.5), false, 2.5);
        assert_eq!(vanilla.len(), scaled.len());
        assert_eq!(vanilla[1..], scaled[1..]);
    }

    #[test]
    fn every_scaled_vanilla_crosshair_keeps_a_centre_texel() {
        // The 15x15 sprite is a plus centred on one texel. An even side leaves
        // no centre column, so the nearest-neighbour sampler drops an arm and
        // the cross reads as a T or an L. Every slider position must stay odd.
        for step in 0..=300 {
            let size = 1.0 + step as f32 * 0.05;
            let draws = crosshair_sized(320, 240, None, false, size);
            let (x, y, w, h, _) = base(&draws).expect("the crosshair sprite is drawn");
            assert_eq!(w % 2, 1, "size {size} drew an even {}px side", w);
            assert_eq!(h % 2, 1, "size {size} drew an even {}px side", h);
            // Centred the way vanilla centres it: `(screen - side) / 2`, so an
            // odd sprite sits half a pixel left of centre and never drifts.
            assert_eq!(x, (320 - w) / 2, "size {size} is off centre");
            assert_eq!(y, (240 - h) / 2, "size {size} is off centre");
        }
    }

    #[test]
    fn the_largest_scaled_crosshair_stays_on_screen() {
        // 16.0 is the slider's maximum: the side must not outgrow the GUI.
        for (w, h) in [(320, 240), (427, 255)] {
            let draws = crosshair_sized(w, h, None, false, 16.0);
            let (x, y, side, _, _) = base(&draws).unwrap();
            assert!(side <= w && side <= h);
            assert!(x >= 0 && y >= 0);
            assert!(x + side <= w && y + side <= h);
        }
    }
}
