//! The title screen's Alts menu: saved offline names to switch between, the
//! quick way to play as a different alt without a launcher trip.
use super::{Game, Screen};
use saturn_client::hud::HudBatch;
use saturn_client::ui_theme::{self, Face, Ui, color::with_alpha};
use saturn_client::Result;

const BACKGROUND: u32 = ui_theme::color::hex(0x131416, 255);
const SURFACE: u32 = ui_theme::color::hex(0x191B1E, 255);
const RAISED: u32 = ui_theme::color::hex(0x212327, 255);
const BORDER: u32 = ui_theme::color::hex(0x2D3034, 255);
const SILVER: u32 = ui_theme::color::hex(0xE5E8EA, 255);
const MUTED: u32 = ui_theme::color::hex(0x969CA3, 255);
const FAINT: u32 = ui_theme::color::hex(0x6C737C, 255);
const ACCENT: u32 = ui_theme::color::hex(0x9DB8C3, 255);

#[derive(Default)]
pub(super) struct AltsState {
    pub names: Vec<String>,
    pub loaded: bool,
    pub typing: String,
    pub edit: bool,
    pub note: Option<String>,
}

impl Game<'_> {
    fn alts_dir() -> std::path::PathBuf {
        Self::options_path()
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default()
    }

    fn alts_load(&mut self) {
        if self.alts.loaded {
            return;
        }
        self.alts.loaded = true;
        let text = ui_theme::preference(&Self::alts_dir(), "alts").unwrap_or_default();
        self.alts.names = text
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .collect();
    }

    fn alts_save(&self) {
        ui_theme::set_preference(
            &Self::alts_dir(),
            "alts",
            Some(&self.alts.names.join(",")),
        );
    }

    /// `Player` names the window, from the account joins actually use.
    fn current_name(&self) -> String {
        saturn_client::auth::current()
            .map(|s| s.name.clone())
            .unwrap_or_else(|| self.options.player_name())
    }

    fn use_alt(&mut self, name: String) {
        if !saturn_client::offline_name::is_valid(&name) {
            self.alts.note = Some("That name is not valid for Minecraft.".to_owned());
            return;
        }
        if saturn_client::auth::current().is_some_and(|s| !s.is_offline()) {
            self.alts.note = Some(
                "This game is signed in with a Microsoft account; alts are for offline play."
                    .to_owned(),
            );
            return;
        }
        let dir = Self::alts_dir();
        let _ = std::fs::write(
            dir.join(saturn_client::offline_name::FILE),
            format!("name:{name}\n"),
        );
        self.options.player_name = Some(name.clone());
        // The session is what joins and single player read, so switching it
        // is what actually changes the account (name and offline UUID).
        saturn_client::auth::set_current(saturn_client::auth::AuthSession::offline(&name));
        self.alts.note = Some(format!("Playing as {name}. Joins use it from now on."));
    }

    pub(super) fn open_alts(&mut self) {
        self.alts_load();
        self.alts.edit = false;
        self.alts.note = None;
        self.screen = Screen::Alts;
        self.capture(false);
    }

    pub(super) fn close_alts(&mut self) {
        self.alts.edit = false;
        self.screen = Screen::Playing;
    }

    pub(super) fn draw_alts(&mut self, batch: &mut HudBatch) {
        let mut ui = Ui::new(&self.gui.atlas, batch, self.cursor);
        let (sw, sh) = (ui.w, ui.h);
        ui.rounded(0.0, 0.0, sw, sh, 0.0, with_alpha(BACKGROUND, 0.82));
        let w = (sw - 80.0).clamp(320.0, 520.0);
        let h = (sh - 80.0).clamp(300.0, 460.0);
        let (x, y) = (((sw - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
        ui.rounded(x, y, w, h, 12.0, BACKGROUND);
        ui.border(x, y, w, h, 12.0, BORDER);
        ui_theme::draw_icon(&mut ui, x + 24.0, y + 26.0, 20.0);
        ui.text(Face::SemiBold, 16.0, x + 42.0, y + 15.0, SILVER, "Alts");
        ui.text(
            Face::Regular,
            10.5,
            x + 42.0,
            y + 36.0,
            MUTED,
            &format!("Playing as {}", self.current_name()),
        );
        // Close X.
        let close = [x + w - 40.0, y + 12.0, 24.0, 24.0];
        let close_hover = hit(self.cursor, close);
        ui.rounded(close[0], close[1], close[2], close[3], 6.0, if close_hover { RAISED } else { SURFACE });
        ui.border(close[0], close[1], close[2], close[3], 6.0, BORDER);
        let c = if close_hover { SILVER } else { MUTED };
        stroke(&mut ui, [close[0] + 8.0, close[1] + 8.0], [close[0] + 16.0, close[1] + 16.0], 1.6, c);
        stroke(&mut ui, [close[0] + 16.0, close[1] + 8.0], [close[0] + 8.0, close[1] + 16.0], 1.6, c);
        ui.rounded(x + 12.0, y + 56.0, w - 24.0, 1.0, 0.0, BORDER);

        let current = self.current_name();
        let mut row_y = y + 66.0;
        for i in 0..self.alts.names.len().min(8) {
            let name = self.alts.names[i].clone();
            let row = [x + 12.0, row_y, w - 24.0, 32.0];
            let hovered = hit(self.cursor, row);
            ui.rounded(row[0], row[1], row[2], row[3], 8.0, if hovered { RAISED } else { SURFACE });
            ui.border(row[0], row[1], row[2], row[3], 8.0, BORDER);
            let is_current = name == current;
            ui.rounded(row[0], row[1] + 7.0, 2.0, 18.0, 1.0, if is_current { ACCENT } else { FAINT });
            ui.text(Face::Medium, 12.5, row[0] + 12.0, row[1] + 9.0, SILVER, &name);
            let chip = [row[0] + row[2] - 78.0, row[1] + 6.0, 46.0, 20.0];
            let chip_hover = hit(self.cursor, chip);
            ui.rounded(chip[0], chip[1], chip[2], chip[3], 5.0, if chip_hover { RAISED } else { BACKGROUND });
            ui.border(chip[0], chip[1], chip[2], chip[3], 5.0, if is_current { ACCENT } else { BORDER });
            ui.text_centered(Face::Regular, 10.5, chip[0] + chip[2] / 2.0, chip[1] + 3.0, if is_current { ACCENT } else { MUTED }, if is_current { "In use" } else { "Use" });
            let del = [row[0] + row[2] - 26.0, row[1] + 6.0, 20.0, 20.0];
            let del_hover = hit(self.cursor, del);
            ui.rounded(del[0], del[1], del[2], del[3], 5.0, if del_hover { RAISED } else { SURFACE });
            ui.border(del[0], del[1], del[2], del[3], 5.0, BORDER);
            let dc = if del_hover { SILVER } else { FAINT };
            stroke(&mut ui, [del[0] + 6.0, del[1] + 6.0], [del[0] + 14.0, del[1] + 14.0], 1.4, dc);
            stroke(&mut ui, [del[0] + 14.0, del[1] + 6.0], [del[0] + 6.0, del[1] + 14.0], 1.4, dc);
            row_y += 38.0;
        }
        if self.alts.names.is_empty() {
            ui.text(Face::Regular, 11.5, x + 16.0, row_y + 6.0, MUTED, "No alts saved yet: add the current name below.");
            row_y += 30.0;
        }
        if let Some(note) = &self.alts.note {
            ui.text(Face::Regular, 10.5, x + 16.0, row_y + 4.0, ACCENT, note);
        }

        // The new-name field and its two actions.
        let field = [x + 12.0, y + h - 66.0, w - 116.0, 28.0];
        ui.rounded(field[0], field[1], field[2], field[3], 8.0, SURFACE);
        ui.border(field[0], field[1], field[2], field[3], 8.0, if self.alts.edit { ACCENT } else { BORDER });
        let shown = if self.alts.typing.is_empty() {
            if self.alts.edit { "|".to_owned() } else { "New alt name...".to_owned() }
        } else if self.alts.edit {
            format!("{}|", self.alts.typing)
        } else {
            self.alts.typing.clone()
        };
        let ink = if self.alts.typing.is_empty() && !self.alts.edit { FAINT } else { SILVER };
        ui.text(Face::Regular, 12.0, field[0] + 10.0, field[1] + 5.0, ink, &shown);
        let add = [x + w - 98.0, field[1], 40.0, 28.0];
        let add_hover = hit(self.cursor, add);
        ui.rounded(add[0], add[1], add[2], add[3], 8.0, if add_hover { RAISED } else { SURFACE });
        ui.border(add[0], add[1], add[2], add[3], 8.0, BORDER);
        ui.text_centered(Face::Regular, 11.0, add[0] + 20.0, add[1] + 6.0, if add_hover { SILVER } else { MUTED }, "Add");
        let save_current = [x + w - 54.0, field[1], 42.0, 28.0];
        let save_hover = hit(self.cursor, save_current);
        ui.rounded(save_current[0], save_current[1], save_current[2], save_current[3], 8.0, if save_hover { RAISED } else { SURFACE });
        ui.border(save_current[0], save_current[1], save_current[2], save_current[3], 8.0, BORDER);
        ui.text_centered(Face::Regular, 10.0, save_current[0] + 21.0, save_current[1] + 6.0, if save_hover { SILVER } else { MUTED }, "+Me");
        ui.text(Face::Mono, 9.0, x + 14.0, y + h - 30.0, FAINT, "Enter adds, Esc closes");
        ui.finish();
    }

    pub(super) fn alts_click(&mut self) -> Result<()> {
        let size = self
            .renderer
            .as_ref()
            .map_or([1280, 720], |r| [r.config.width, r.config.height]);
        let mut batch = HudBatch::new(size);
        let (sw, sh, cursor) = {
            let ui = Ui::new(&self.gui.atlas, &mut batch, self.cursor);
            (ui.w, ui.h, ui.cursor)
        };
        let w = (sw - 80.0).clamp(320.0, 520.0);
        let h = (sh - 80.0).clamp(300.0, 460.0);
        let (x, y) = (((sw - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
        let close = [x + w - 40.0, y + 12.0, 24.0, 24.0];
        if hit(cursor, close) || !hit(cursor, [x, y, w, h]) {
            self.close_alts();
            return Ok(());
        }
        let mut row_y = y + 66.0;
        for i in 0..self.alts.names.len().min(8) {
            let row = [x + 12.0, row_y, w - 24.0, 32.0];
            if hit(cursor, row) {
                let del = [row[0] + row[2] - 26.0, row[1] + 6.0, 20.0, 20.0];
                if hit(cursor, del) {
                    self.alts.names.remove(i);
                    self.alts_save();
                    return Ok(());
                }
                // The rest of the row uses the alt; a miss beside the X does nothing.
                if cursor.0 < del[0] - 4.0 {
                    let name = self.alts.names[i].clone();
                    self.use_alt(name);
                    return Ok(());
                }
            }
            row_y += 38.0;
        }
        let field = [x + 12.0, y + h - 66.0, w - 116.0, 28.0];
        if hit(cursor, field) {
            self.alts.edit = true;
            return Ok(());
        }
        let add = [x + w - 98.0, field[1], 40.0, 28.0];
        if hit(cursor, add) {
            let name = self.alts.typing.trim().to_owned();
            if !saturn_client::offline_name::is_valid(&name) {
                self.alts.note = Some("That name is not valid for Minecraft.".to_owned());
                return Ok(());
            }
            if !self.alts.names.contains(&name) {
                self.alts.names.push(name.clone());
                self.alts_save();
            }
            self.use_alt(name);
            self.alts.typing.clear();
            self.alts.edit = false;
            return Ok(());
        }
        let save_current = [x + w - 54.0, field[1], 42.0, 28.0];
        if hit(cursor, save_current) {
            let name = self.current_name();
            if !self.alts.names.contains(&name) {
                self.alts.names.push(name);
                self.alts_save();
            }
            return Ok(());
        }
        Ok(())
    }

    pub(super) fn alts_key(&mut self, key: winit::keyboard::KeyCode, text: Option<&str>) -> bool {
        use winit::keyboard::KeyCode;
        if self.screen != Screen::Alts {
            return false;
        }
        if self.alts.edit {
            match key {
                KeyCode::Escape => self.alts.edit = false,
                KeyCode::Backspace => {
                    self.alts.typing.pop();
                }
                KeyCode::Enter | KeyCode::NumpadEnter => self.alts.edit = false,
                _ => {
                    if let Some(text) = text {
                        for c in text.chars() {
                            if c.is_ascii_alphanumeric() || c == '_' {
                                if self.alts.typing.len() < 16 {
                                    self.alts.typing.push(c);
                                }
                            }
                        }
                    }
                }
            }
            return true;
        }
        if key == KeyCode::Escape {
            self.close_alts();
            return true;
        }
        false
    }
}

fn hit(cursor: (f32, f32), [x, y, w, h]: [f32; 4]) -> bool {
    cursor.0 >= x && cursor.0 <= x + w && cursor.1 >= y && cursor.1 <= y + h
}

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
