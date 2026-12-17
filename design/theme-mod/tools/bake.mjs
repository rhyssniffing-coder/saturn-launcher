// Bake the six Saturn theme packs: every PNG under packs/<id>/assets/<id>/textures/.
//
//   node tools/bake.mjs            write the packs
//   node tools/bake.mjs --report   print the manifest instead of writing files
//
// Each sprite is drawn at the size vanilla's own texture has, because the game
// reads a GUI sprite's pixel size as its GUI size (`HudAtlas::pack` only rescales
// a texture that layers over a default of the same name, and a mod's own
// namespace never does). Sizes therefore come from the vanilla tree and are
// checked, not typed by hand: see check.mjs for the other half.
import { mkdirSync, writeFileSync, existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { Canvas, parseColor, decodePng } from "./png.mjs";
import { size, VANILLA } from "./sizes.mjs";

// ---- the palette (crates/saturn-launcher/src/gui.rs; mirrored in saturn-theme) ----
const P = {
  void: parseColor("#050506"),
  charcoal: parseColor("#121215"),
  slate: parseColor("#1a1a1e"),
  silver: parseColor("#c4c9d1"),
  mist: parseColor("#868c96"),
  faint: parseColor("#545962"),
  accent: parseColor("#7aa2c2"),
  good: parseColor("#70b68b"),
  bad: parseColor("#c67070"),
};
// The two shades a plate's edges are drawn with, and the well a slot sinks into.
const BEVEL = parseColor("#2a2a31");
const LIP = parseColor("#0a0a0c");
const WELL = parseColor("#0b0b0e");
// A container plate has to stay clearly lighter than its slot wells: the old
// charcoal-on-charcoal sheet read as one black rectangle with no slots at all.
const PANEL = parseColor("#23262d");
const PANEL_RIM = parseColor("#3c4350");
const SLOT = parseColor("#0d0f13");
const SLOT_LIP = parseColor("#4a5260");
// The design system's hairline between sections (`#2A2A30`).
const RULE = parseColor("#2a2a30");

/** A raised plate: `fill`, a light top and left edge, a dark bottom and right
 *  one, all ringed by the void. `radius` knocks the corner texels out, which is
 *  what makes a nine-sliced sprite read as a rounded panel at any width. */
function plate(c, { fill = P.charcoal, edge = true, radius = 1, alpha = 255 } = {}) {
  c.rect(0, 0, c.width, c.height, fill, alpha);
  if (!edge) return;
  // A visible rim keeps small tab and button sprites from melting into the
  // dark panel behind them.
  c.hline(0, PANEL_RIM);
  c.vline(0, PANEL_RIM);
  c.hline(c.height - 1, LIP);
  c.vline(c.width - 1, LIP);
  if (radius > 0) round(c, radius);
}

/** Knock the corner texels out of the frame, to 1 pixel per corner. */
function round(c, n = 1) {
  for (let i = 0; i < n; i++) {
    for (const [x, y] of [
      [i, 0],
      [0, i],
      [c.width - 1 - i, 0],
      [c.width - 1, i],
      [i, c.height - 1],
      [0, c.height - 1 - i],
      [c.width - 1 - i, c.height - 1],
      [c.width - 1, c.height - 1 - i],
    ])
      c.set(x, y, P.void, 0);
  }
}

/** A sunken well: the void, with its lip catching the light from below. */
function well(c, { alpha = 255 } = {}) {
  c.rect(0, 0, c.width, c.height, SLOT, alpha);
  c.hline(0, LIP);
  c.vline(0, LIP);
  c.hline(c.height - 1, SLOT_LIP, 190);
  c.vline(c.width - 1, SLOT_LIP, 190);
}

/** A list header's or footer's separator at the size vanilla tiles it (32x2): one
 *  hairline of the plate rim, with its shadow under it. The old `rule` filled both
 *  rows, which reads as a band; this reads as a line. */
function hairline(c) {
  c.rect(0, 0, c.width, c.height, P.void, 0);
  c.rect(0, 0, c.width, 1, BEVEL, 210);
  c.rect(0, 1, c.width, 1, LIP, 120);
}

/** A veil: one flat translucent wash, seamless when tiled.
 *
 *  `ui::menu_background` repeats this at 32 GUI pixels over the whole screen, so
 *  it must carry no bevel and no grain — a `tile` of it there is what reads as a
 *  grid of raised cubes rather than one dark sheet over the world or the
 *  panorama. The dim is the theme's own (`eclipse::VOID`), and it is translucent
 *  on purpose: the menu is meant to show what is behind it. */
function veil(c, base = P.void, alpha = 150) {
  c.rect(0, 0, c.width, c.height, base, alpha);
}

/** Knock one corner's texels out to a quarter disc of `r` texels. */
function knock(c, x, y, r, sx, sy) {
  for (let row = 0; row < r; row++)
    for (let column = 0; column < r; column++) {
      const dx = sx > 0 ? column - (r - 0.5) : r - 0.5 - column;
      const dy = sy > 0 ? row - (r - 0.5) : r - 0.5 - row;
      if (dx * dx + dy * dy > (r - 0.5) * (r - 0.5)) c.set(x + column, y + row, P.void, 0);
    }
}

/** The theme's one glassy plate: a translucent charcoal sheet with a hairline rim,
 *  a sheen under its top edge and its corners knocked out, so a screen of these
 *  reads as a single sheet of glass rather than a stack of raised plates.
 *
 *  `top`, `bottom`, `left` and `right` say which edges of `c`'s rectangle are the
 *  panel's own: a chest's texture is blitted in two pieces (`storage.rs`), and a
 *  rim drawn where they meet would show as a line across the middle of it. */
function glass(c, x, y, w, h, opts = {}) {
  const {
    top = true,
    bottom = true,
    left = true,
    right = true,
    radius = 2,
    fill = PANEL,
    alpha = 246,
  } = opts;
  c.rect(x, y, w, h, fill, alpha);
  // The rim: the hairline catches the light along the top and the left, the void
  // weights the bottom and the right.
  if (top) c.rect(x, y, w, 1, PANEL_RIM);
  if (bottom) c.rect(x, y + h - 1, w, 1, LIP);
  if (left) c.rect(x, y, 1, h, PANEL_RIM);
  if (right) c.rect(x + w - 1, y, 1, h, LIP);
  if (top) c.rect(x + 1, y + 1, w - 2, 1, P.silver, 16);
  if (radius > 0) {
    if (top) {
      knock(c, x, y, radius, 0, 0);
      knock(c, x + w - radius, y, radius, 1, 0);
    }
    if (bottom) {
      knock(c, x, y + h - radius, radius, 0, 1);
      knock(c, x + w - radius, y + h - radius, radius, 1, 1);
    }
  }
}

/** A glyph on a plate: `draw` gets the canvas and the box the mark sits in. */
function glyph(c, draw, color = P.mist) {
  plate(c);
  draw(c, color);
}

const check = (c, color) => {
  const box = [
    [4, 9, 2, 2],
    [6, 11, 2, 2],
    [8, 9, 2, 2],
    [10, 7, 2, 2],
    [12, 5, 2, 2],
  ];
  for (const [x, y, w, h] of box) c.rect(x, y, w, h, color);
};
const cross = (c, color) => {
  for (const [x0, y0, x1, y1] of [
    [5, 5, 7, 7],
    [6, 6, 8, 8],
    [7, 7, 9, 9],
    [8, 6, 10, 8],
    [9, 5, 11, 7],
    [7, 8, 9, 10],
    [6, 9, 8, 11],
    [5, 10, 7, 12],
    [8, 8, 10, 10],
    [9, 9, 11, 11],
    [10, 10, 12, 12],
    [10, 8, 12, 10],
    [8, 10, 10, 12],
    [6, 6, 8, 8],
  ])
    c.rect(x0, y0, x1 - x0, y1 - y0, color);
};
const arrow = (up) => (c, color) => {
  const mid = Math.floor(c.height / 2);
  for (let i = 0; i < 4; i++) {
    const w = up ? 9 - 2 * i : 1 + 2 * i;
    c.rect(Math.floor((c.width - w) / 2), mid + (up ? -3 + i : i - 2), w, 1, color);
  }
};

/** A bar that fills left to right: the track, then the progress in the accent. */
function bar(c, { progress = true }) {
  well(c);
  if (progress) {
    c.rect(1, 1, c.width - 2, c.height - 2, P.accent, 235);
    c.hline(1, P.silver, 70);
  }
}

/** A HUD socket: one cell of the hotbar / armour / food strip. */
function socket(c, color = P.accent, alpha = 235) {
  well(c);
  c.rect(2, 2, c.width - 4, c.height - 4, color, alpha);
  c.hline(2, P.silver, 60);
}

/** A segmented strip `cells` wide, each cell `cell` texels with a `gap`. */
function strip(c, cells, cell, gap, paint) {
  for (let i = 0; i < cells; i++) paint(c, 1 + i * (cell + gap), 1, cell, c.height - 2);
}

// ---- the sprites, by pack -------------------------------------------------
// `{ at, draw }`: `at` is vanilla's path under textures/, `draw` fills a canvas
// of vanilla's size for it.

/** A widget's row: the surface a button, tab or field is drawn on.
 *
 *  Deliberately quiet — a translucent fill and a 1-pixel hairline, no raised
 *  bevel — because `plate` here stacks six of them into the "pile of plates" the
 *  owner objected to: the screen's one `glass` panel carries the edge, and a
 *  control only has to say where it ends. The rim survives the nine-slice
 *  (`ui::scaling` gives a button a 3-pixel border), so it stays 1 pixel wide at
 *  any button width. */
function row(c, { fill = P.charcoal, alpha = 118, rim = BEVEL, rimAlpha = 190 } = {}) {
  c.rect(0, 0, c.width, c.height, fill, alpha);
  c.rect(0, 0, c.width, 1, rim, rimAlpha);
  c.rect(0, c.height - 1, c.width, 1, rim, Math.round(rimAlpha * 0.7));
  c.rect(0, 0, 1, c.height, rim, Math.round(rimAlpha * 0.7));
  c.rect(c.width - 1, 0, 1, c.height, rim, Math.round(rimAlpha * 0.7));
}

const CORE = [
  ["gui/sprites/widget/button", (c) => row(c)],
  [
    "gui/sprites/widget/button_highlighted",
    (c) => row(c, { fill: P.slate, alpha: 170, rim: P.accent, rimAlpha: 220 }),
  ],
  ["gui/sprites/widget/button_disabled", (c) => row(c, { fill: P.void, alpha: 60, rim: P.faint, rimAlpha: 90 })],
  ["gui/sprites/widget/slider", (c) => well(c)],
  ["gui/sprites/widget/slider_highlighted", (c) => well(c)],
  ["gui/sprites/widget/slider_handle", (c) => plate(c, { fill: P.mist })],
  ["gui/sprites/widget/slider_handle_highlighted", (c) => plate(c, { fill: P.silver })],
  ["gui/sprites/widget/text_field", (c) => well(c)],
  ["gui/sprites/widget/text_field_highlighted", (c) => (well(c), c.rect(0, 0, 1, c.height, P.accent))],
  ["gui/sprites/widget/checkbox", (c) => well(c)],
  ["gui/sprites/widget/checkbox_highlighted", (c) => (well(c), c.rect(0, 0, c.width, 1, P.accent))],
  ["gui/sprites/widget/checkbox_selected", (c) => (well(c), check(c, P.silver))],
  ["gui/sprites/widget/checkbox_selected_highlighted", (c) => (well(c), check(c, P.accent))],
  ["gui/sprites/widget/tab", (c) => plate(c, { fill: P.void })],
  ["gui/sprites/widget/tab_highlighted", (c) => plate(c, { fill: P.slate })],
  ["gui/sprites/widget/tab_selected", (c) => plate(c, { fill: P.charcoal })],
  ["gui/sprites/widget/tab_selected_highlighted", (c) => plate(c, { fill: P.slate })],
  ["gui/sprites/widget/scroller", (c) => plate(c, { fill: P.mist })],
  ["gui/sprites/widget/scroller_background", (c) => well(c)],
  ["gui/sprites/widget/cross_button", (c) => glyph(c, cross, P.mist)],
  ["gui/sprites/widget/cross_button_highlighted", (c) => glyph(c, cross, P.silver)],
  ["gui/sprites/widget/page_backward", (c) => glyph(c, arrow(true), P.mist)],
  ["gui/sprites/widget/page_backward_highlighted", (c) => glyph(c, arrow(true), P.silver)],
  ["gui/sprites/widget/page_forward", (c) => glyph(c, arrow(false), P.mist)],
  ["gui/sprites/widget/page_forward_highlighted", (c) => glyph(c, arrow(false), P.silver)],
  // The menu's dim: one seamless wash, tiled at 32 pixels by `ui::menu_background`
  // over the world (in world) or the panorama (title). A `tile` here would draw a
  // grid of raised cubes; these let the screen show through.
  ["gui/menu_background", (c) => veil(c, P.void, 132)],
  ["gui/inworld_menu_background", (c) => veil(c, P.void, 150)],
  ["gui/menu_list_background", (c) => veil(c, P.charcoal, 28)],
  ["gui/inworld_menu_list_background", (c) => veil(c, P.charcoal, 32)],
  ["gui/tab_header_background", (c) => veil(c, P.charcoal, 90)],
  ["gui/header_separator", (c) => hairline(c)],
  ["gui/footer_separator", (c) => hairline(c)],
  ["gui/inworld_header_separator", (c) => hairline(c)],
  ["gui/inworld_footer_separator", (c) => hairline(c)],
  ["gui/sprites/popup/background", (c) => glass(c, 0, 0, c.width, c.height, { alpha: 240 })],
  ["gui/sprites/tooltip/background", (c) => glass(c, 0, 0, c.width, c.height, { fill: P.void, alpha: 235, radius: 1 })],
  ["gui/sprites/tooltip/frame", (c) => frame(c)],
  ["gui/sprites/dialog/warning_button", (c) => row(c, { fill: P.charcoal, alpha: 150 })],
  [
    "gui/sprites/dialog/warning_button_highlighted",
    (c) => row(c, { fill: P.slate, alpha: 190, rim: P.accent, rimAlpha: 220 }),
  ],
  ["gui/sprites/dialog/warning_button_disabled", (c) => row(c, { fill: P.void, alpha: 60, rim: P.faint, rimAlpha: 90 })],
];

/** The tooltip's 100x100 nine-slice frame: a 1-pixel silver rule at the edge of
 *  the border ring, transparent centre, so only the frame itself is drawn. */
function frame(c) {
  c.rect(0, 0, c.width, c.height, P.void, 0);
  c.rect(0, 0, c.width, 1, P.faint);
  c.rect(0, c.height - 1, c.width, 1, P.faint);
  c.rect(0, 0, 1, c.height, P.faint);
  c.rect(c.width - 1, 0, 1, c.height, P.faint);
}

const TITLE = [
  ["gui/title/minecraft", (c) => titleLogo(c)],
  ["gui/title/edition", (c) => banner(c, "RUST EDITION")],
  ["gui/title/background/panorama_overlay", (c) => c.rect(0, 0, 1, 1, P.void, 96)],
  ...[0, 1, 2, 3, 4, 5].map((n) => [`gui/title/background/panorama_${n}`, (c) => sky(c, n)]),
];

const HUD = [
  ["gui/sprites/hud/hotbar", (c) => hotbar(c)],
  ["gui/sprites/hud/hotbar_selection", (c) => selection(c)],
  ["gui/sprites/hud/hotbar_offhand_left", (c) => offhand(c)],
  ["gui/sprites/hud/hotbar_offhand_right", (c) => offhand(c)],
  ["gui/sprites/hud/hotbar_attack_indicator_background", (c) => well(c)],
  ["gui/sprites/hud/hotbar_attack_indicator_progress", (c) => bar(c, { progress: true })],
  ["gui/sprites/hud/experience_bar_background", (c) => well(c)],
  ["gui/sprites/hud/experience_bar_progress", (c) => bar(c, { progress: true })],
  ["gui/sprites/hud/jump_bar_background", (c) => well(c)],
  ["gui/sprites/hud/jump_bar_progress", (c) => bar(c, { progress: true })],
  ["gui/sprites/hud/jump_bar_cooldown", (c) => bar(c, { progress: false })],
  ["gui/sprites/hud/effect_background", (c) => socket(c, P.accent)],
  ["gui/sprites/hud/effect_background_ambient", (c) => socket(c, P.silver, 200)],
  ["gui/sprites/hud/armor_full", (c) => armourIcon(c, () => [P.silver, 255])],
  [
    "gui/sprites/hud/armor_half",
    (c) => armourIcon(c, (column) => (column < 4 ? [P.silver, 255] : [P.faint, 190])),
  ],
  ["gui/sprites/hud/armor_empty", (c) => armourIcon(c, () => [P.faint, 95])],
  ["gui/sprites/hud/air_empty", (c) => well(c)],
  ["gui/sprites/hud/food_empty", (c) => well(c)],
  ["gui/sprites/hud/food_empty_hunger", (c) => well(c)],
  ["gui/sprites/hud/crosshair", (c) => crosshair(c)],

  ["gui/sprites/boss_bar/white_background", (c) => well(c)],
  ["gui/sprites/boss_bar/white_progress", (c) => bar(c, { progress: true })],
];

const CHAT = [
  ["gui/sprites/toast/system", (c) => plate(c)],
  ["gui/sprites/toast/advancement", (c) => plate(c)],
  ["gui/sprites/toast/recipe", (c) => plate(c)],
  ["gui/sprites/toast/tutorial", (c) => plate(c)],
  ["gui/sprites/toast/now_playing", (c) => plate(c)],
  ["gui/sprites/toast/mouse", (c) => glyph(c, (cc, col) => cc.rect(6, 4, 4, 8, col), P.mist)],
  ["gui/sprites/toast/right_click", (c) => glyph(c, (cc, col) => cc.rect(6, 4, 4, 8, col), P.mist)],
  ["gui/sprites/toast/movement_keys", (c) => glyph(c, (cc, col) => cc.rect(3, 9, 10, 2, col), P.mist)],
  ["gui/sprites/toast/tree", (c) => glyph(c, (cc, col) => cc.rect(8, 4, 4, 12, col), P.good)],
  ["gui/sprites/toast/recipe_book", (c) => glyph(c, (cc, col) => cc.rect(5, 4, 10, 12, col), P.mist)],
  ["gui/sprites/toast/wooden_planks", (c) => glyph(c, (cc, col) => cc.rect(4, 6, 12, 8, col), P.mist)],
  ["gui/sprites/toast/social_interactions", (c) => glyph(c, (cc, col) => cc.rect(4, 6, 12, 6, col), P.mist)],
  ["gui/sprites/social_interactions/background", (c) => plate(c)],
  ["gui/sprites/social_interactions/mute_button", (c) => glyph(c, cross, P.mist)],
  ["gui/sprites/social_interactions/mute_button_highlighted", (c) => glyph(c, cross, P.silver)],
  ["gui/sprites/social_interactions/unmute_button", (c) => glyph(c, check, P.mist)],
  ["gui/sprites/social_interactions/unmute_button_highlighted", (c) => glyph(c, check, P.silver)],
  ["gui/sprites/social_interactions/report_button", (c) => glyph(c, (cc, col) => cc.rect(6, 4, 4, 8, col), P.bad)],
  ["gui/sprites/social_interactions/report_button_highlighted", (c) => glyph(c, (cc, col) => cc.rect(6, 4, 4, 8, col), P.silver)],
  ["gui/sprites/social_interactions/report_button_disabled", (c) => glyph(c, (cc, col) => cc.rect(6, 4, 4, 8, col), P.faint)],
  ["gui/sprites/icon/chat_modified", (c) => c.rect(1, 1, 7, 7, P.accent, 220)],
  ["gui/sprites/icon/search", (c) => (c.ring(4, 4, 4, 1, P.mist), c.rect(8, 8, 3, 3, P.mist))],
  ["gui/sprites/icon/unseen_notification", (c) => c.disc(5, 5, 4, P.accent)],
  ["gui/sprites/notification/1", (c) => c.disc(4, 4, 3, P.silver)],
  ["gui/sprites/notification/2", (c) => c.disc(4, 4, 3, P.silver)],
  ["gui/sprites/notification/3", (c) => c.disc(4, 4, 3, P.silver)],
  ["gui/sprites/notification/4", (c) => c.disc(4, 4, 3, P.silver)],
  ["gui/sprites/notification/5", (c) => c.disc(4, 4, 3, P.silver)],
  ["gui/sprites/notification/more", (c) => c.rect(1, 3, 6, 2, P.silver)],
];

/** A sunken well: slot, preview box, text field or progress socket. */
function drawWell(c, x, y, w, h, { fill = SLOT, alpha = 255 } = {}) {
  c.rect(x, y, w, h, fill, alpha);
  // A dark top/left cut with a lighter bottom/right lip: every slot reads as
  // a recess even at GUI scale 1, instead of vanishing into the plate.
  c.rect(x, y, w, 1, LIP);
  c.rect(x, y, 1, h, LIP);
  c.rect(x, y + h - 1, w, 1, SLOT_LIP, 220);
  c.rect(x + w - 1, y, 1, h, SLOT_LIP, 220);
}

/** Draws a single 18x18 slot well at (x, y) */
function slot(c, x, y) {
  drawWell(c, x, y, 18, 18);
}

/** Draws a grid of cols x rows slot wells starting at (x0, y0) */
function slotGrid(c, x0, y0, cols, rows) {
  for (let r = 0; r < rows; r++) {
    for (let col = 0; col < cols; col++) {
      slot(c, x0 + col * 18, y0 + r * 18);
    }
  }
}

/** Standard player 3x9 inventory + 1x9 hotbar */
function playerInventory(c, x0 = 7, yInv = 83, yHotbar = 141) {
  slotGrid(c, x0, yInv, 9, 3);
  slotGrid(c, x0, yHotbar, 9, 1);
  c.rect(x0, yHotbar - 3, 9 * 18, 1, RULE, 100);
}

/** Player preview socket */
function playerPreview(c, x = 25, y = 7, w = 51, h = 72) {
  drawWell(c, x, y, w, h);
  c.rect(x + 4, y + h - 4, w - 8, 1, P.slate, 120);
}

/** Recessed large 26x26 well */
function largeSlot(c, x, y) {
  drawWell(c, x, y, 26, 26);
  c.rect(x + 3, y + 3, 20, 20, P.slate, 90);
  slot(c, x + 4, y + 4);
}

/** Sleek arrow pointing right in a sunken track */
function arrowRight(c, x, y, w = 24, h = 16) {
  const mid = y + Math.floor(h / 2);
  c.rect(x, y + 2, w, h - 4, WELL, 180);
  c.rect(x, y + 2, w, 1, LIP);
  c.rect(x, y + h - 3, w, 1, BEVEL, 120);
  for (let dy = -4; dy <= 4; dy++) {
    const barW = Math.max(0, 5 - Math.abs(dy));
    c.rect(x + w - 3 - barW, mid + dy, barW, 1, P.mist, 200);
  }
  c.rect(x + 2, mid - 1, w - 7, 3, P.mist, 200);
}

/** Flame outline socket for furnace */
function flameSocket(c, x = 56, y = 36) {
  drawWell(c, x, y, 14, 14);
  const flame = [
    "...##...",
    "..####..",
    ".######.",
    ".######.",
    "########",
    "########",
    ".######.",
    "..####..",
  ];
  for (let r = 0; r < flame.length; r++) {
    for (let col = 0; col < 8; col++) {
      if (flame[r][col] === "#") {
        c.set(x + 3 + col, y + 3 + r, P.faint, 90);
      }
    }
  }
}

/** Creative inventory tab sprite (26x32) */
function creativeTab(c, { top = true, selected = false, col = 1 } = {}) {
  const w = c.width;
  const h = c.height;
  c.rect(0, 0, w, h, P.void, 0);

  const fill = selected ? P.charcoal : P.slate;
  const alpha = selected ? 245 : 175;

  if (top) {
    c.rect(0, 0, w, h, fill, alpha);
    knock(c, 0, 0, 2, 0, 0);
    knock(c, w - 2, 0, 2, 1, 0);
    c.hline(0, selected ? P.accent : BEVEL, selected ? 200 : 160);
    c.vline(0, BEVEL, 180);
    c.vline(w - 1, LIP, 180);
    if (selected) {
      c.rect(1, h - 4, w - 2, 4, P.charcoal, 255);
      c.rect(2, 1, w - 4, 1, P.accent, 220);
    } else {
      c.hline(h - 1, LIP, 140);
    }
  } else {
    c.rect(0, 0, w, h, fill, alpha);
    knock(c, 0, h - 2, 2, 0, 1);
    knock(c, w - 2, h - 2, 2, 1, 1);
    c.vline(0, BEVEL, 180);
    c.vline(w - 1, LIP, 180);
    c.hline(h - 1, selected ? P.accent : LIP, selected ? 200 : 160);
    if (selected) {
      c.rect(1, 0, w - 2, 4, P.charcoal, 255);
      c.rect(2, h - 2, w - 4, 1, P.accent, 220);
    } else {
      c.hline(0, BEVEL, 140);
    }
  }
}

const CONTAINER_DRAWERS = {
  "gui/container/inventory": (c) => {
    glass(c, 0, 0, 176, 166);
    playerPreview(c, 25, 7, 51, 72);
    slot(c, 7, 7);
    slot(c, 7, 25);
    slot(c, 7, 43);
    slot(c, 7, 61);
    slot(c, 76, 61);
    slotGrid(c, 97, 17, 2, 2);
    arrowRight(c, 134, 28, 16, 14);
    slot(c, 153, 27);
    playerInventory(c);
  },
  "gui/container/crafting_table": (c) => {
    glass(c, 0, 0, 176, 166);
    slotGrid(c, 29, 16, 3, 3);
    arrowRight(c, 89, 34, 24, 16);
    largeSlot(c, 119, 30);
    playerInventory(c);
  },
  "gui/container/crafter": (c) => {
    glass(c, 0, 0, 176, 166);
    slotGrid(c, 25, 16, 3, 3);
    arrowRight(c, 89, 34, 24, 16);
    slot(c, 133, 34);
    playerInventory(c);
  },
  "gui/container/furnace": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 55, 16);
    flameSocket(c, 56, 36);
    slot(c, 55, 52);
    arrowRight(c, 79, 34, 24, 16);
    largeSlot(c, 111, 30);
    playerInventory(c);
  },
  "gui/container/blast_furnace": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 55, 16);
    flameSocket(c, 56, 36);
    slot(c, 55, 52);
    arrowRight(c, 79, 34, 24, 16);
    largeSlot(c, 111, 30);
    playerInventory(c);
  },
  "gui/container/smoker": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 55, 16);
    flameSocket(c, 56, 36);
    slot(c, 55, 52);
    arrowRight(c, 79, 34, 24, 16);
    largeSlot(c, 111, 30);
    playerInventory(c);
  },
  "gui/container/anvil": (c) => {
    glass(c, 0, 0, 176, 166);
    drawWell(c, 59, 19, 110, 16);
    slot(c, 26, 46);
    c.rect(54, 53, 8, 2, P.mist, 160);
    c.rect(57, 50, 2, 8, P.mist, 160);
    slot(c, 75, 46);
    arrowRight(c, 98, 47, 24, 16);
    slot(c, 133, 46);
    playerInventory(c);
  },
  "gui/container/grindstone": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 48, 18);
    slot(c, 48, 39);
    arrowRight(c, 92, 33, 24, 16);
    slot(c, 128, 33);
    playerInventory(c);
  },
  "gui/container/smithing": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 7, 47);
    slot(c, 25, 47);
    slot(c, 43, 47);
    arrowRight(c, 67, 47, 24, 16);
    slot(c, 97, 47);
    playerInventory(c);
  },
  "gui/container/stonecutter": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 19, 32);
    drawWell(c, 51, 14, 80, 54);
    arrowRight(c, 118, 33, 16, 16);
    slot(c, 142, 32);
    playerInventory(c);
  },
  "gui/container/loom": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 12, 25);
    slot(c, 32, 25);
    slot(c, 22, 44);
    drawWell(c, 59, 13, 76, 56);
    slot(c, 142, 56);
    playerInventory(c);
  },
  "gui/container/cartography_table": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 14, 14);
    slot(c, 14, 51);
    drawWell(c, 66, 12, 68, 66);
    slot(c, 144, 38);
    playerInventory(c);
  },
  "gui/container/enchanting_table": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 14, 46);
    slot(c, 34, 46);
    drawWell(c, 59, 13, 109, 60);
    playerInventory(c);
  },
  "gui/container/brewing_stand": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 16, 16);
    slot(c, 78, 16);
    slot(c, 55, 50);
    slot(c, 78, 57);
    slot(c, 101, 50);
    c.rect(86, 34, 2, 23, P.slate);
    c.rect(63, 44, 24, 2, P.slate);
    c.rect(63, 44, 2, 6, P.slate);
    c.rect(87, 44, 24, 2, P.slate);
    c.rect(109, 44, 2, 6, P.slate);
    c.rect(34, 24, 26, 2, P.slate);
    drawWell(c, 60, 42, 18, 5);
    playerInventory(c);
  },
  "gui/container/dispenser": (c) => {
    glass(c, 0, 0, 176, 166);
    slotGrid(c, 61, 16, 3, 3);
    playerInventory(c);
  },
  "gui/container/horse": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 7, 17);
    slot(c, 7, 35);
    playerPreview(c, 25, 17, 51, 54);
    slotGrid(c, 79, 17, 5, 3);
    playerInventory(c);
  },
  "gui/container/nautilus": (c) => {
    glass(c, 0, 0, 176, 166);
    slot(c, 79, 34);
    playerInventory(c);
  },
  "gui/container/hopper": (c) => {
    glass(c, 0, 0, 176, 133);
    slotGrid(c, 43, 19, 5, 1);
    slotGrid(c, 7, 50, 9, 3);
    slotGrid(c, 7, 108, 9, 1);
    c.rect(7, 105, 9 * 18, 1, RULE, 100);
  },
  "gui/container/shulker_box": (c) => {
    glass(c, 0, 0, 176, 166);
    slotGrid(c, 7, 17, 9, 3);
    playerInventory(c);
  },
  "gui/container/beacon": (c) => {
    glass(c, 0, 0, 230, 219);
    drawWell(c, 35, 17, 160, 80);
    slot(c, 109, 109);
  },
  "gui/container/villager": (c) => {
    glass(c, 0, 0, 276, 166);
    drawWell(c, 4, 16, 98, 140);
    slot(c, 135, 36);
    slot(c, 161, 36);
    arrowRight(c, 185, 36, 24, 16);
    slot(c, 219, 36);
    slotGrid(c, 107, 83, 9, 3);
    slotGrid(c, 107, 141, 9, 1);
    c.rect(107, 138, 9 * 18, 1, RULE, 100);
  },
  "gui/container/generic_54": (c) => {
    glass(c, 0, 0, 176, 125, { bottom: false, radius: 0 });
    slotGrid(c, 7, 17, 9, 6);
    glass(c, 0, 126, 176, 96, { top: false, radius: 0 });
    slotGrid(c, 7, 139, 9, 3);
    slotGrid(c, 7, 197, 9, 1);
    c.rect(7, 194, 9 * 18, 1, RULE, 100);
  },
  "gui/container/gamemode_switcher": (c) => {
    glass(c, 0, 0, 125, 75);
    for (let i = 0; i < 4; i++) drawWell(c, 10 + i * 26, 14, 24, 24);
  },
  "gui/container/creative_inventory/tab_items": (c) => {
    glass(c, 0, 0, 195, 136);
    slotGrid(c, 8, 17, 9, 5);
    slotGrid(c, 8, 111, 9, 1);
    drawWell(c, 174, 17, 14, 112);
  },
  "gui/container/creative_inventory/tab_inventory": (c) => {
    glass(c, 0, 0, 195, 136);
    slot(c, 53, 5);
    slot(c, 53, 32);
    slot(c, 107, 5);
    slot(c, 107, 32);
    slot(c, 34, 19);
    drawWell(c, 72, 5, 34, 45);
    slotGrid(c, 8, 53, 9, 3);
    slotGrid(c, 8, 111, 9, 1);
    slot(c, 172, 111);
  },
  "gui/container/creative_inventory/tab_item_search": (c) => {
    glass(c, 0, 0, 195, 136);
    drawWell(c, 80, 4, 88, 12);
    slotGrid(c, 8, 17, 9, 5);
    slotGrid(c, 8, 111, 9, 1);
    drawWell(c, 174, 17, 14, 112);
  },
};

/** A container screen's panel: `[texture, rectangles]`, where each rectangle is the
 *  part of that 256x256 (or 512x256, or 128x128) texture the screen actually
 *  blits. The engine never draws these textures whole — it takes a fixed slice of
 *  one (`game.rs` `part`, `storage.rs` `sprite_region`, `stations.rs` `part`) — so
 *  only the used rectangle is painted and everything else stays transparent.
 *
 *  This is the half the packs used to miss: the slots, buttons and progress bars
 *  were dressed, the sheet they sit on was not, so an open inventory still read as
 *  vanilla's tan iron. */
const CONTAINER_PANELS = [
  ["gui/container/inventory", [[0, 0, 176, 166]]],
  ["gui/container/crafting_table", [[0, 0, 176, 166]]],
  ["gui/container/crafter", [[0, 0, 176, 166]]],
  ["gui/container/furnace", [[0, 0, 176, 166]]],
  ["gui/container/blast_furnace", [[0, 0, 176, 166]]],
  ["gui/container/smoker", [[0, 0, 176, 166]]],
  ["gui/container/anvil", [[0, 0, 176, 166]]],
  ["gui/container/grindstone", [[0, 0, 176, 166]]],
  ["gui/container/smithing", [[0, 0, 176, 166]]],
  ["gui/container/stonecutter", [[0, 0, 176, 166]]],
  ["gui/container/loom", [[0, 0, 176, 166]]],
  ["gui/container/cartography_table", [[0, 0, 176, 166]]],
  ["gui/container/enchanting_table", [[0, 0, 176, 166]]],
  ["gui/container/brewing_stand", [[0, 0, 176, 166]]],
  ["gui/container/dispenser", [[0, 0, 176, 166]]],
  ["gui/container/horse", [[0, 0, 176, 166]]],
  ["gui/container/nautilus", [[0, 0, 176, 166]]],
  ["gui/container/hopper", [[0, 0, 176, 133]]],
  ["gui/container/shulker_box", [[0, 0, 176, 167]]],
  ["gui/container/beacon", [[0, 0, 230, 219]]],
  ["gui/container/villager", [[0, 0, 276, 166]]],
  // A chest is blitted in two pieces: the box's rows from the top of the texture
  // (up to six rows, 125 pixels) and the player's half from v = 126. Neither piece
  // may draw a rim where they meet, or the panel shows a line across its middle.
  [
    "gui/container/generic_54",
    [
      [0, 0, 176, 125, { bottom: false, radius: 0 }],
      [0, 126, 176, 96, { top: false, radius: 0 }],
    ],
  ],
  ["gui/container/gamemode_switcher", [[0, 0, 125, 75]]],
  ["gui/container/creative_inventory/tab_items", [[0, 0, 195, 136]]],
  ["gui/container/creative_inventory/tab_inventory", [[0, 0, 195, 136]]],
  ["gui/container/creative_inventory/tab_item_search", [[0, 0, 195, 136]]],
];

const INVENTORY = [
  ["gui/sprites/container/slot", (c) => well(c)],
  ["gui/sprites/container/slot_highlight_back", (c) => plate(c, { fill: P.accent, alpha: 90 })],
  ["gui/sprites/container/slot_highlight_front", (c) => frame(c)],
  ["gui/sprites/container/inventory/effect_background", (c) => socket(c, P.accent)],
  ["gui/sprites/container/inventory/effect_background_ambient", (c) => socket(c, P.silver, 200)],
  ["gui/sprites/gamemode_switcher/slot", (c) => well(c)],
  ["gui/sprites/gamemode_switcher/selection", (c) => plate(c, { fill: P.accent, alpha: 70 })],
  ["gui/sprites/recipe_book/tab", (c) => plate(c, { fill: P.void })],
  ["gui/sprites/recipe_book/tab_selected", (c) => plate(c, { fill: P.charcoal })],
  ["gui/sprites/recipe_book/button", (c) => plate(c)],
  ["gui/sprites/recipe_book/button_highlighted", (c) => plate(c, { fill: P.slate })],
  ["gui/sprites/recipe_book/crafting_overlay", (c) => glyph(c, (cc, col) => cc.rect(6, 6, 12, 12, col), P.silver)],
  ["gui/sprites/recipe_book/crafting_overlay_highlighted", (c) => glyph(c, (cc, col) => cc.rect(6, 6, 12, 12, col), P.accent)],
  ["gui/sprites/recipe_book/overlay_recipe", (c) => glyph(c, (cc, col) => cc.rect(8, 8, 16, 16, col), P.silver)],
  ["gui/sprites/recipe_book/page_backward", (c) => glyph(c, arrow(true), P.mist)],
  ["gui/sprites/recipe_book/page_backward_highlighted", (c) => glyph(c, arrow(true), P.silver)],
  ["gui/sprites/recipe_book/page_forward", (c) => glyph(c, arrow(false), P.mist)],
  ["gui/sprites/recipe_book/page_forward_highlighted", (c) => glyph(c, arrow(false), P.silver)],
  ["gui/sprites/recipe_book/filter_enabled", (c) => glyph(c, (cc, col) => cc.rect(4, 6, 18, 4, col), P.silver)],
  ["gui/sprites/recipe_book/filter_disabled", (c) => glyph(c, (cc, col) => cc.rect(4, 6, 18, 4, col), P.faint)],
  ["gui/sprites/recipe_book/slot_craftable", (c) => frame(c)],
  ["gui/sprites/recipe_book/slot_uncraftable", (c) => frame(c)],
  ...["helmet", "chestplate", "leggings", "boots"].map((p) => [
    `gui/sprites/container/slot/${p}`,
    (c) => slotSocket(c, p),
  ]),
  ...["sword", "pickaxe", "axe", "shovel", "hoe", "spear"].map((p) => [
    `gui/sprites/container/slot/${p}`,
    (c) => slotSocket(c, p),
  ]),
  ["gui/sprites/container/slot/shield", (c) => slotSocket(c, "shield")],
  ["gui/sprites/container/slot/saddle", (c) => slotSocket(c, "saddle")],
  ["gui/sprites/container/slot/potion", (c) => slotSocket(c, "potion")],
  ["gui/sprites/container/anvil/text_field", (c) => well(c)],
  ["gui/sprites/container/anvil/text_field_disabled", (c) => well(c)],
  ["gui/sprites/container/anvil/error", (c) => plate(c, { fill: P.bad, alpha: 200 })],
  ["gui/sprites/container/beacon/button", (c) => plate(c)],
  ["gui/sprites/container/beacon/button_highlighted", (c) => plate(c, { fill: P.slate })],
  ["gui/sprites/container/beacon/button_selected", (c) => plate(c, { fill: P.accent, alpha: 180 })],
  ["gui/sprites/container/beacon/button_disabled", (c) => plate(c, { fill: P.void, alpha: 200 })],
  ["gui/sprites/container/creative_inventory/scroller", (c) => plate(c, { fill: P.mist })],
  ["gui/sprites/container/creative_inventory/scroller_disabled", (c) => plate(c, { fill: P.void, alpha: 60, rim: P.faint, rimAlpha: 80 })],
  ...Array.from({ length: 7 }, (_, i) => i + 1).flatMap((col) => [
    [`gui/sprites/container/creative_inventory/tab_top_selected_${col}`, (c) => creativeTab(c, { top: true, selected: true, col })],
    [`gui/sprites/container/creative_inventory/tab_top_unselected_${col}`, (c) => creativeTab(c, { top: true, selected: false, col })],
    [`gui/sprites/container/creative_inventory/tab_bottom_selected_${col}`, (c) => creativeTab(c, { top: false, selected: true, col })],
    [`gui/sprites/container/creative_inventory/tab_bottom_unselected_${col}`, (c) => creativeTab(c, { top: false, selected: false, col })],
  ]),
  // The panel each container screen sits on: the part of the texture the engine
  // blits, drawn as the theme's one glassy sheet.
  ...CONTAINER_PANELS.map(([path, rects]) => [
    path,
    (c) => {
      if (CONTAINER_DRAWERS[path]) {
        CONTAINER_DRAWERS[path](c);
      } else {
        for (const [x, y, w, h, opts] of rects) glass(c, x, y, w, h, opts ?? {});
      }
    },
  ]),
];

const CREDITS = [
  ["misc/credits_vignette", (c) => vignette(c)],
  ["gui/sprites/statistics/header", (c) => glyph(c, (cc, col) => cc.rect(3, 3, 12, 12, col), P.mist)],
  ["gui/sprites/statistics/block_mined", (c) => glyph(c, (cc, col) => cc.rect(3, 3, 12, 12, col), P.silver)],
  ["gui/sprites/statistics/item_used", (c) => glyph(c, (cc, col) => cc.rect(3, 3, 12, 12, col), P.silver)],
  ["gui/sprites/statistics/item_picked_up", (c) => glyph(c, (cc, col) => cc.rect(3, 3, 12, 12, col), P.good)],
  ["gui/sprites/statistics/item_dropped", (c) => glyph(c, (cc, col) => cc.rect(3, 3, 12, 12, col), P.bad)],
  ["gui/sprites/statistics/item_crafted", (c) => glyph(c, (cc, col) => cc.rect(3, 3, 12, 12, col), P.accent)],
  ["gui/sprites/statistics/item_broken", (c) => glyph(c, (cc, col) => cc.rect(3, 3, 12, 12, col), P.faint)],
  ["gui/sprites/statistics/sort_up", (c) => glyph(c, arrow(true), P.silver)],
  ["gui/sprites/statistics/sort_down", (c) => glyph(c, arrow(false), P.silver)],
  ["gui/sprites/pause_menu/bug", (c) => glyph(c, (cc, col) => cc.rect(4, 4, 5, 5, col), P.mist)],
  ["gui/sprites/pause_menu/player_reporting", (c) => glyph(c, (cc, col) => cc.rect(4, 4, 7, 6, col), P.mist)],
  ["gui/sprites/pause_menu/social_interactions", (c) => glyph(c, (cc, col) => cc.rect(4, 6, 12, 8, col), P.mist)],
  ["gui/sprites/advancements/box_obtained", (c) => plate(c)],
  ["gui/sprites/advancements/box_unobtained", (c) => plate(c, { fill: P.void, alpha: 210 })],
  ["gui/sprites/advancements/title_box", (c) => plate(c, { fill: P.slate })],
  ["gui/sprites/advancements/task_frame_obtained", (c) => frame(c)],
  ["gui/sprites/advancements/task_frame_unobtained", (c) => frame(c)],
  ["gui/sprites/advancements/goal_frame_obtained", (c) => frame(c)],
  ["gui/sprites/advancements/goal_frame_unobtained", (c) => frame(c)],
  ["gui/sprites/advancements/challenge_frame_obtained", (c) => frame(c)],
  ["gui/sprites/advancements/challenge_frame_unobtained", (c) => frame(c)],
  ["gui/sprites/icon/info", (c) => glyph(c, (cc, col) => cc.rect(8, 4, 4, 12, col), P.accent)],
  ["gui/sprites/icon/language", (c) => glyph(c, (cc, col) => cc.rect(3, 5, 9, 5, col), P.mist)],
  ["gui/sprites/icon/accessibility", (c) => glyph(c, (cc, col) => cc.rect(5, 3, 5, 9, col), P.mist)],
  ["gui/sprites/icon/checkmark", (c) => c.rect(1, 3, 6, 2, P.good)],
  ["gui/sprites/icon/link", (c) => glyph(c, (cc, col) => cc.rect(3, 5, 9, 5, col), P.mist)],
  ["gui/sprites/icon/link_highlighted", (c) => glyph(c, (cc, col) => cc.rect(3, 5, 9, 5, col), P.silver)],
];

const PACKS = {
  saturn_theme: { name: "Saturn theme: widgets", list: CORE },
  saturn_theme_title: { name: "Saturn theme: title", list: TITLE },
  saturn_theme_hud: { name: "Saturn theme: HUD", list: HUD },
  saturn_theme_chat: { name: "Saturn theme: chat", list: CHAT },
  saturn_theme_inventory: { name: "Saturn theme: inventory", list: INVENTORY },
  saturn_theme_credits: { name: "Saturn theme: records", list: CREDITS },
};

// ---- the drawn pieces that need more than a plate ------------------------

const LAUNCHER_ICON_PATH = join(import.meta.dirname, "..", "..", "..", "SaturnLauncher", "saturn-icon.png");

/** Title logo in `gui/title/minecraft` (1024x256):
 *  The official desktop launcher crescent icon (the silver crescent on dark transparent tile)
 *  from rust-port/SaturnLauncher/saturn-icon.png.
 *  Centered crisp and modern in the title screen's visible region (top 176 of 256 texels). */
function titleLogo(c) {
  c.rect(0, 0, c.width, c.height, P.void, 0);
  const raw = readFileSync(LAUNCHER_ICON_PATH);
  const icon = decodePng(raw);
  const targetSize = 152;
  const startX = Math.floor((c.width - targetSize) / 2);
  const startY = Math.floor((176 - targetSize) / 2);
  c.blitResampled(icon, startX, startY, targetSize, targetSize);
}

/** `gui/title/edition` at 512x64: "RUST EDITION" in the theme's own face. */
function banner(c, text) {
  c.rect(0, 0, c.width, c.height, P.void, 0);
  const scale = Math.max(1, Math.floor(c.height / 7 / 2));
  const w = Canvas.width(text, scale, scale);
  const x = Math.floor((c.width - w) / 2);
  const y = Math.floor((c.height - scale * 7) / 2);
  c.write(x, y + scale, text, P.void, scale, scale); // the extrusion
  c.write(x, y, text, P.silver, scale, scale);
  c.rect(x - 8, y + scale * 7 + scale, w + 16, 1, P.accent, 180);
}

/** A panorama face: the clean starry void, uniform across all faces with no ugly moon. */
function sky(c, face) {
  c.rect(0, 0, c.width, c.height, P.void);
  for (let y = 0; y < c.height; y++) {
    const t = y / c.height;
    c.hline(y, P.charcoal, Math.round(28 * (1 - t)));
  }
  // A deterministic star field: the same sky every bake.
  let seed = 0x2545f491 + face * 7919;
  const rnd = () => ((seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff);
  for (let i = 0; i < 90; i++) {
    const x = Math.floor(rnd() * c.width);
    const y = Math.floor(rnd() * c.height);
    c.set(x, y, i % 7 === 0 ? P.accent : P.silver, 40 + Math.floor(rnd() * 120));
  }
}

/** The hotbar strip: one plate with nine wells cut in it. */
function hotbar(c) {
  plate(c, { fill: P.charcoal, radius: 2 });
  strip(c, 9, 20, 0, (cc, x, y, w, h) => {
    cc.rect(x, y, w, h, WELL);
    cc.rect(x, y, 1, h, LIP);
    cc.rect(x, y, w, 1, LIP);
    cc.rect(x + w - 1, y, 1, h, BEVEL, 120);
    cc.rect(x, y + h - 1, w, 1, BEVEL, 120);
  });
}

/** The slot ring the hotbar puts over the selected cell. */
function selection(c) {
  c.rect(0, 0, c.width, c.height, P.void, 0);
  const w = Math.max(1, Math.round(c.width / 24));
  c.rect(0, 0, c.width, w, P.silver);
  c.rect(0, c.height - w, c.width, w, P.silver);
  c.rect(0, 0, w, c.height, P.silver);
  c.rect(c.width - w, 0, w, c.height, P.silver);
}

function offhand(c) {
  plate(c, { fill: P.charcoal });
  c.rect(0, 0, 2, c.height, P.void, 0);
}

function crosshair(c) {
  c.rect(0, 0, c.width, c.height, P.void, 0);
  const mid = Math.floor(c.width / 2);
  c.rect(mid, 0, 1, c.height, P.silver, 220);
  c.rect(0, mid, c.width, 1, P.silver, 220);
}

/** A socket's glyph as an 8x8 map, `#` ink and `o` its shadow: the piece itself —
 *  a helmet with its visor, a chestplate with its shoulders, a pair of leggings, a
 *  pair of boots — rather than the circle the old `slotMark` drew. The maps are the
 *  art; `socket` only scales and centres one. */
const MARKS = {
  helmet: [
    "..####..",
    ".######.",
    ".######.",
    ".#....#.",
    ".######.",
    "########",
    "########",
    "........",
  ],
  chestplate: [
    ".#.##.#.",
    "########",
    "########",
    ".######.",
    ".######.",
    ".######.",
    "..####..",
    "........",
  ],
  leggings: [
    "########",
    "########",
    "##....##",
    "##....##",
    "##....##",
    "##....##",
    "##....##",
    "##....##",
  ],
  boots: [
    "##....##",
    "##....##",
    "##....##",
    "##....##",
    "##....##",
    "###..###",
    "######..",
    "######..",
  ],
  sword: [
    "...##...",
    "...##...",
    "...##...",
    "...##...",
    ".######.",
    "...##...",
    "...##...",
    "..####..",
  ],
  pickaxe: [
    ".######.",
    "#..##..#",
    "...##...",
    "...##...",
    "...##...",
    "...##...",
    "........",
    "........",
  ],
  axe: [
    "..###...",
    ".#####..",
    ".#####..",
    "..###...",
    "...#....",
    "...#....",
    "...#....",
    "..##....",
  ],
  shovel: [
    "...##...",
    "...##...",
    "...##...",
    "...##...",
    "..####..",
    ".######.",
    ".######.",
    "..####..",
  ],
  hoe: [
    "#####...",
    "#####...",
    "...#....",
    "...#....",
    "...#....",
    "...#....",
    "..##....",
    "..##....",
  ],
  spear: [
    "...##...",
    "..####..",
    ".######.",
    "..####..",
    "...##...",
    "...##...",
    "...##...",
    "...##...",
  ],
  shield: [
    ".######.",
    "########",
    "########",
    "########",
    "########",
    ".######.",
    "..####..",
    "...##...",
  ],
  saddle: [
    "........",
    ".######.",
    "########",
    "##.##.##",
    "########",
    ".#....#.",
    "........",
    "........",
  ],
  potion: [
    "...##...",
    "...##...",
    "..####..",
    ".######.",
    ".######.",
    ".######.",
    ".######.",
    "..####..",
  ],
};

/** An armour or tool socket: the piece's own shape, silver, sitting in the well
 *  with its shadow one texel below, so the slot shows what belongs there. The
 *  engine draws these behind the worn piece's icon (`game.rs`
 *  `draw_inventory_slots`), so the socket reads as the frame of the armour the
 *  player is wearing rather than a bare circle. */
function slotSocket(c, kind, { ink = P.silver, alpha = 165 } = {}) {
  well(c);
  const map = MARKS[kind];
  if (!map) throw new Error(`slotSocket: no glyph for ${kind}`);
  const scale = Math.max(1, Math.floor(Math.min(c.width, c.height) / 8));
  const glyph_w = 8 * scale;
  const glyph_h = map.length * scale;
  const x = Math.floor((c.width - glyph_w) / 2);
  const y = Math.floor((c.height - glyph_h) / 2);
  map.forEach((rowText, row) => {
    for (let column = 0; column < rowText.length; column++) {
      const ch = rowText[column];
      if (ch !== "#" && ch !== "o") continue;
      c.rect(
        x + column * scale,
        y + row * scale,
        scale,
        scale,
        ch === "o" ? LIP : ink,
        ch === "o" ? 255 : alpha,
      );
    }
  });
  // The socket's own edge, so the glyph sits in a frame and not on a flat square.
  c.rect(x, y + glyph_h, glyph_w, 1, LIP, 90);
}

/** The HUD's armour bar: the chestplate's own shape, the same glyph as the
 *  inventory's socket, so the two agree. `fill` answers per column — a half point
 *  is silver on the left and faint on the right, an empty one a ghost — and every
 *  texel gets the void under it, because these sit over the world and need their
 *  own edge. Vanilla's gold is gone; the bar is the theme's. */
function armourIcon(c, fill) {
  const map = MARKS.chestplate.slice(0, 7);
  const x = Math.floor((c.width - 8) / 2);
  const y = Math.floor((c.height - map.length) / 2);
  for (let row = 0; row < map.length; row++)
    for (let column = 0; column < 8; column++) {
      if (map[row][column] !== "#") continue;
      c.set(x + column, y + row + 1, LIP, 200);
      const [color, alpha] = fill(column);
      c.set(x + column, y + row, color, alpha);
    }
}

/** The credits' vignette: the four corners drawn in, the middle clear. */
function vignette(c) {
  const cx = c.width / 2;
  const cy = c.height / 2;
  const far = Math.hypot(cx, cy);
  for (let y = 0; y < c.height; y++)
    for (let x = 0; x < c.width; x++) {
      const t = Math.hypot(x - cx, y - cy) / far;
      c.set(x, y, P.void, Math.round(Math.max(0, (t - 0.35) / 0.65) * 220));
    }
}

// ---- write ----------------------------------------------------------------

const root = join(import.meta.dirname, "..", "packs");
const report = process.argv.includes("--report");
const manifest = [];
for (const [id, { name, list }] of Object.entries(PACKS)) {
  for (const [path, draw] of list) {
    const vanilla = size(join(VANILLA, `${path}.png`));
    if (!vanilla) throw new Error(`${id}: vanilla has no ${path} to dress`);
    const c = new Canvas(vanilla.w, vanilla.h);
    draw(c);
    const file = join(root, id, "assets", id, "textures", `${path}.png`);
    manifest.push({ pack: id, packName: name, sprite: path, size: `${vanilla.w}x${vanilla.h}`, file });
    if (!report) {
      mkdirSync(join(file, ".."), { recursive: true });
      writeFileSync(file, c.png());
    }
  }
}

// Every pack also writes its manifest, so the folder is a mod the game can read.
for (const [id, { name }] of Object.entries(PACKS)) {
  const dir = join(root, id);
  if (!existsSync(dir)) mkdirSync(dir, { recursive: true });
  if (!report)
    writeFileSync(
      join(dir, "saturn-mod.toml"),
      `id = "${id}"\nname = "${name}"\nversion = "1.0.0"\ndescription = "Wears the launcher's Saturn skin inside the game: the void, charcoal plates, silver text and one cold-blue accent. Turn it off on Options > Mods for vanilla's look."\nauthors = ["Saturn"]\napi = "0.2"\nside = "client"\ncapabilities = ["registries"]\n`,
    );
}

if (report) writeFileSync(join(root, "manifest.json"), JSON.stringify(manifest, null, 1));
console.log(`${manifest.length} sprites in ${Object.keys(PACKS).length} packs${report ? " (report only)" : ""}`);
const byPack = {};
for (const m of manifest) byPack[m.pack] = (byPack[m.pack] ?? 0) + 1;
for (const [id, n] of Object.entries(byPack)) console.log(`  ${id}: ${n}`);
