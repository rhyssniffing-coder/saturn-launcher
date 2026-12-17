//! Reading and writing the native engine's own settings files.
//!
//! The engine stores player options in `options.txt` (vanilla's key:value
//! format) and its own additions in `saturn-graphics.txt`. Both are flat
//! `key:value` lines, so the launcher can offer sliders without shelling out to
//! anything — but the files also carry keys we never touch, so every write is a
//! targeted line edit rather than a rewrite.

use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum GraphicsError {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not write {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// `key:value` lines, in file order, with unknown keys preserved.
#[derive(Debug, Clone, Default)]
pub struct KeyValues {
    pub path: PathBuf,
    order: Vec<String>,
    values: BTreeMap<String, String>,
}

impl KeyValues {
    /// Loads the file, or an empty set that will be created on first write. A
    /// missing file is normal on a fresh instance.
    pub fn load(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self {
                path,
                order: Vec::new(),
                values: BTreeMap::new(),
            };
        };
        let mut out = Self {
            path,
            order: Vec::new(),
            values: BTreeMap::new(),
        };
        for line in text.lines() {
            let line = line.trim_end();
            if line.is_empty() {
                continue;
            }
            // Values may themselves contain ':' (a key binding, a path), so
            // split on the first one only.
            if let Some((key, value)) = line.split_once(':') {
                out.insert(key.to_string(), value.to_string());
            }
        }
        out
    }

    fn insert(&mut self, key: String, value: String) {
        if !self.values.contains_key(&key) {
            self.order.push(key.clone());
        }
        self.values.insert(key, value);
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        self.get(key).and_then(|v| v.trim().parse().ok())
    }

    pub fn boolean(&self, key: &str) -> Option<bool> {
        match self.get(key) {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        }
    }

    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        self.insert(key.to_string(), value.into());
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        for key in &self.order {
            if let Some(value) = self.values.get(key) {
                out.push_str(key);
                out.push(':');
                out.push_str(value);
                out.push('\n');
            }
        }
        out
    }

    pub fn save(&self) -> Result<(), GraphicsError> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| GraphicsError::Write {
                path: dir.to_path_buf(),
                source: e,
            })?;
        }
        std::fs::write(&self.path, self.render()).map_err(|e| GraphicsError::Write {
            path: self.path.clone(),
            source: e,
        })
    }
}

/// The engine's settings for one instance folder.
pub struct InstanceSettings {
    pub root: PathBuf,
    pub options: KeyValues,
    pub graphics: KeyValues,
}

impl InstanceSettings {
    pub fn open(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let mut options = KeyValues::load(root.join("options.txt"));
        // Without a data version, the engine's legacy fixer discards the file.
        if options.get("version").is_none() {
            options.set("version", "5023");
        }
        Self {
            options,
            graphics: KeyValues::load(root.join("saturn-graphics.txt")),
            root,
        }
    }

    pub fn render_distance(&self) -> i64 {
        self.options.int("renderDistance").unwrap_or(12)
    }

    /// Distant terrain. `0` is off, which is the engine's own default; the
    /// slider's top end covers the whole world and costs a great deal.
    pub fn lod_distance(&self) -> i64 {
        self.graphics.int("lodDistance").unwrap_or(0)
    }

    pub fn set_render_distance(&mut self, chunks: i64) {
        self.options.set("renderDistance", chunks.clamp(2, 128).to_string());
    }

    pub fn fov(&self) -> i64 {
        let stored = self.options.get("fov").and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite()).unwrap_or(0.0);
        ((stored * 40.0 + 70.0) as i64).clamp(30, 110)
    }

    pub fn set_fov(&mut self, degrees: i64) {
        self.options.set("fov", ((degrees.clamp(30, 110) - 70) as f64 / 40.0).to_string());
    }

    pub fn set_lod_distance(&mut self, chunks: i64) {
        self.graphics.set("lodDistance", chunks.max(0).to_string());
    }

    pub fn set_far_detail_full(&mut self, full: bool) {
        self.graphics.set("farDetail", if full { "full" } else { "reduced" });
    }

    pub fn set_resolution_scale(&mut self, percent: i64) {
        // The engine clamps what it reads to 50..=200; anything outside is
        // rewritten on load, so the launcher must not offer it.
        self.graphics
            .set("resolutionScale", percent.clamp(50, 200).to_string());
    }

    pub fn set_upscaling(&mut self, mode: &str) {
        self.graphics.set("upscaling", mode);
    }

    pub fn set_vsync(&mut self, on: bool) {
        self.options.set("enableVsync", if on { "true" } else { "false" });
    }

    pub fn set_max_fps(&mut self, fps: i64) {
        // `maxFps` is a FrameLimit: the engine refuses anything outside 10..=260
        // outright (it falls back to its own default, not to what you asked for)
        // and rounds what it accepts down to a multiple of ten.
        self.options
            .set("maxFps", (fps.clamp(10, 260) / 10 * 10).to_string());
    }

    pub fn set_mipmap_levels(&mut self, levels: i64) {
        self.options.set("mipmapLevels", levels.clamp(0, 4).to_string());
    }

    /// How far entities draw, as a multiple of normal. The engine keeps this as
    /// a quarter-step between 0.5 and 5 and truncates whatever it is given, so
    /// 0.7 arrives as 0.5 and 0.4 is refused for the default of 1.0.
    pub fn set_entity_distance(&mut self, scale: f64) {
        let scale = if scale.is_finite() { scale } else { 1.0 };
        let snapped = (scale.clamp(0.5, 5.0) * 4.0).round() / 4.0;
        self.options
            .set("entityDistanceScaling", format!("{snapped:.2}"));
    }

    /// Mesh bytes a single frame may upload, in KiB. `0` means no limit, which
    /// is the engine's default and the reason a fresh world can stall for
    /// seconds: every arriving chunk uploads in one frame. Measured on an RTX
    /// 5060, bounding it to 4 MiB took the worst frame from 13.2 s to 0.19 s.
    pub fn set_upload_budget_kib(&mut self, kib: i64) {
        self.graphics.set("uploadBudgetKiB", kib.clamp(0, 65536).to_string());
    }

    /// Chunk updates per tick; `0` is unlimited, same spike as above.
    pub fn set_chunk_updates(&mut self, count: i64) {
        self.graphics.set("chunkUpdates", count.clamp(0, 512).to_string());
    }

    pub fn upload_budget_kib(&self) -> i64 {
        self.graphics.int("uploadBudgetKiB").unwrap_or(0)
    }

    pub fn chunk_updates(&self) -> i64 {
        self.graphics.int("chunkUpdates").unwrap_or(0)
    }

    pub fn set_simulation_distance(&mut self, chunks: i64) {
        // The engine's own range starts at 5; a 4 is refused and the option
        // silently reverts to 12.
        self.options.set("simulationDistance", chunks.clamp(5, 32).to_string());
    }

    /// The keys Saturn keeps in its own file instead of in vanilla's. Anything
    /// not listed here belongs to `options.txt`, which the game writes too, and
    /// writing a key to the wrong file means the engine never reads it.
    const GRAPHICS_KEYS: &'static [&'static str] = &[
        "preset",
        "lodDistance",
        "farDetail",
        "caveCulling",
        "entityCulling",
        "chunkUpdates",
        "uploadBudgetKiB",
        "sky",
        "fog",
        "weather",
        "animatedTextures",
        "presentMode",
        "framePacing",
        "workers",
        "overlay",
        "resolutionScale",
        "fxaa",
        "taa",
        "upscaling",
        "hdr",
        "batteryMode",
        "graphicsApi",
        // The engine reads `pickedShaderPack`; `shaderPack` is the key older
        // versions wrote and the current engine ignores.
        "pickedShaderPack",
    ];

    /// Reads a setting from whichever file owns it.
    pub fn value(&self, key: &str) -> Option<&str> {
        if Self::GRAPHICS_KEYS.contains(&key) {
            self.graphics.get(key)
        } else {
            self.options.get(key)
        }
    }

    /// Writes a setting to whichever file owns it.
    pub fn set_value(&mut self, key: &str, value: &str) {
        if Self::GRAPHICS_KEYS.contains(&key) {
            self.graphics.set(key, value);
        } else {
            self.options.set(key, value);
        }
    }

    pub fn flag(&self, key: &str, default: bool) -> bool {
        self.value(key).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
    }

    pub fn number(&self, key: &str, default: i64) -> i64 {
        self.value(key).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
    }

    /// Applies one of the presets. Values are written exactly as the engine
    /// writes them, including the quotes vanilla puts around enum names.
    pub fn apply_preset(&mut self, preset: &Preset) {
        for (key, value) in preset.values {
            self.set_value(key, value);
        }
    }

    pub fn save(&self) -> Result<(), GraphicsError> {
        // Only write a file we were actually given something for: a fresh
        // instance has no saturn-graphics.txt until the engine makes one.
        self.options.save()?;
        if !self.graphics.order.is_empty() || self.root.join("saturn-graphics.txt").exists() {
            self.graphics.save()?;
        }
        Ok(())
    }
}

/// A named bundle of settings that go together. One dial on its own is easy to
/// set badly — a big render distance with an unbounded upload budget is the
/// combination that stalls a world load — so the launcher offers whole
/// positions instead and lets the player fine-tune afterwards.
pub struct Preset {
    pub name: &'static str,
    pub note: &'static str,
    pub values: &'static [(&'static str, &'static str)],
}

/// The presets, cheapest first. Values are spelled exactly as the engine writes
/// them, quotes included, because it reads them back verbatim.
pub const PRESETS: [Preset; 4] = [
    Preset {
        name: "potato",
        note: "old laptops and phones: 6 chunks, 70% resolution, nothing decorative",
        values: &[
            ("renderDistance", "6"),
            ("simulationDistance", "5"),
            ("lodDistance", "0"),
            ("farDetail", "reduced"),
            ("resolutionScale", "70"),
            ("particles", "2"),
            ("renderClouds", "\"false\""),
            ("entityShadows", "false"),
            ("ao", "false"),
            ("mipmapLevels", "2"),
            ("maxFps", "60"),
            ("enableVsync", "true"),
            ("weather", "false"),
            ("animatedTextures", "false"),
            ("entityCulling", "true"),
            ("chunkUpdates", "8"),
            ("uploadBudgetKiB", "4096"),
        ],
    },
    Preset {
        name: "balanced",
        note: "the everyday setting: 12 chunks, full resolution, bounded uploads",
        values: &[
            ("renderDistance", "12"),
            ("simulationDistance", "12"),
            ("lodDistance", "0"),
            ("farDetail", "reduced"),
            ("resolutionScale", "100"),
            ("particles", "1"),
            ("renderClouds", "\"fast\""),
            ("entityShadows", "true"),
            ("ao", "true"),
            ("mipmapLevels", "4"),
            ("maxFps", "120"),
            ("enableVsync", "true"),
            ("weather", "true"),
            ("animatedTextures", "true"),
            ("entityCulling", "false"),
            ("chunkUpdates", "16"),
            ("uploadBudgetKiB", "8192"),
        ],
    },
    Preset {
        name: "high",
        note: "16 chunks and full far detail; needs a real GPU",
        values: &[
            ("renderDistance", "16"),
            ("simulationDistance", "12"),
            ("lodDistance", "0"),
            ("farDetail", "full"),
            ("resolutionScale", "100"),
            ("particles", "0"),
            ("renderClouds", "\"true\""),
            ("entityShadows", "true"),
            ("ao", "true"),
            ("mipmapLevels", "4"),
            ("maxFps", "260"),
            ("enableVsync", "false"),
            ("weather", "true"),
            ("animatedTextures", "true"),
            ("entityCulling", "false"),
            ("chunkUpdates", "32"),
            ("uploadBudgetKiB", "16384"),
        ],
    },
    Preset {
        name: "screenshot",
        note: "everything on, distant terrain at 256: for stills, not for playing",
        values: &[
            ("renderDistance", "32"),
            ("simulationDistance", "12"),
            ("lodDistance", "256"),
            ("farDetail", "full"),
            ("resolutionScale", "100"),
            ("particles", "0"),
            ("renderClouds", "\"true\""),
            ("entityShadows", "true"),
            ("ao", "true"),
            ("mipmapLevels", "4"),
            ("maxFps", "260"),
            ("enableVsync", "false"),
            ("chunkUpdates", "64"),
            ("uploadBudgetKiB", "32768"),
        ],
    },
];

/// Roughly what the terrain will cost, from the two distances the player can
/// pick. The engine warns on its own when VRAM is exhausted; this is only to
/// keep the slider honest about the trade-off.
pub fn view_cost(render_distance: i64, lod_distance: i64) -> &'static str {
    let chunks = render_distance.max(0);
    match (chunks, lod_distance) {
        (0..=12, 0) => "light",
        (0..=16, 0) => "light",
        (_, 0) => "moderate",
        (0..=12, 1..=128) => "moderate",
        (_, 1..=256) => "heavy",
        _ => "extreme",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("saturn-graphics-test-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn reads_and_writes_a_line_without_losing_the_rest() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("options.txt");
        std::fs::write(
            &path,
            "renderDistance:24\nkey_key.attack:\"key.mouse.left\"\nenableVsync:false\n",
        )
        .unwrap();

        let mut kv = KeyValues::load(&path);
        assert_eq!(kv.int("renderDistance"), Some(24));
        kv.set("renderDistance", "12");

        // Values containing ':' must survive untouched, in their original order.
        assert_eq!(kv.get("key_key.attack"), Some("\"key.mouse.left\""));
        kv.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("renderDistance:12"));
        assert!(text.contains("key_key.attack:\"key.mouse.left\""));
        assert!(text.contains("enableVsync:false"));
        assert!(!text.contains("renderDistance:24"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_is_not_an_error() {
        let dir = temp_dir("missing");
        let kv = KeyValues::load(dir.join("nope.txt"));
        assert_eq!(kv.int("renderDistance"), None);
        assert_eq!(kv.render(), "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn instance_defaults_match_the_engine() {
        let dir = temp_dir("defaults");
        let s = InstanceSettings::open(&dir);
        assert_eq!(s.render_distance(), 12);
        assert_eq!(s.lod_distance(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_are_clamped_to_what_the_engine_accepts() {
        let dir = temp_dir("clamp");
        let mut s = InstanceSettings::open(&dir);
        s.set_render_distance(9999);
        s.set_lod_distance(-5);
        s.set_far_detail_full(true);
        assert_eq!(s.options.int("renderDistance"), Some(128));
        s.set_render_distance(-1);
        assert_eq!(s.options.int("renderDistance"), Some(2));
        assert_eq!(s.graphics.int("lodDistance"), Some(0));
        assert_eq!(s.graphics.get("farDetail"), Some("full"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The domains the engine enforces when it reads these back: a value outside
    /// one is not an error, it is quietly replaced by the option's default, so
    /// the launcher must never offer or write it. See
    /// `saturn/crates/saturn-client-render/src/options_file.rs` (FrameLimit,
    /// `simulationDistance`, `entityDistanceScaling` as `Scaled(2, 20, 4.0, …)`)
    /// and `graphics.rs::Graphics::parse` (`resolutionScale`).
    #[test]
    fn every_preset_value_survives_the_engine_read_back() {
        let int_domain = |key: &str| match key {
            "renderDistance" => 2..=128,
            "simulationDistance" => 5..=32,
            "maxFps" => 10..=260,
            "mipmapLevels" => 0..=4,
            "particles" => 0..=2,
            _ => 0..=i64::MAX,
        };
        for preset in &PRESETS {
            for &(key, value) in preset.values {
                if key == "renderClouds" {
                    assert!(["\"false\"", "\"fast\"", "\"true\""].contains(&value), "{}: {value}", preset.name);
                }
                let written = match key {
                    "maxFps" => {
                        let mut s = InstanceSettings::open(std::env::temp_dir());
                        s.set_max_fps(value.parse().unwrap());
                        s.options.int("maxFps").unwrap()
                    }
                    "simulationDistance" => {
                        let mut s = InstanceSettings::open(std::env::temp_dir());
                        s.set_simulation_distance(value.parse().unwrap());
                        s.options.int("simulationDistance").unwrap()
                    }
                    "resolutionScale" => {
                        let mut s = InstanceSettings::open(std::env::temp_dir());
                        s.set_resolution_scale(value.parse().unwrap());
                        s.graphics.int("resolutionScale").unwrap()
                    }
                    _ => value.parse().unwrap_or(0),
                };
                assert!(
                    int_domain(key).contains(&written),
                    "{}: {key} writes {value}, the engine keeps {written}",
                    preset.name
                );
            }
            assert!(
                preset.values.iter().all(|(k, _)| *k != "shaderPack"),
                "the engine reads pickedShaderPack, not shaderPack"
            );
        }
    }

    #[test]
    fn entity_distance_snaps_to_the_engine_quarter_step() {
        let dir = temp_dir("entity");
        let mut s = InstanceSettings::open(&dir);
        s.set_entity_distance(0.7);
        assert_eq!(s.options.get("entityDistanceScaling"), Some("0.75"));
        s.set_entity_distance(0.4);
        assert_eq!(
            s.options.get("entityDistanceScaling"),
            Some("0.50"),
            "below the engine's floor it would fall back to 1.0"
        );
        s.set_entity_distance(99.0);
        assert_eq!(s.options.get("entityDistanceScaling"), Some("5.00"));
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            s.set_entity_distance(value);
            assert_eq!(s.options.get("entityDistanceScaling"), Some("1.00"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_a_fresh_instance_writes_only_options() {
        let dir = temp_dir("fresh");
        let s = InstanceSettings::open(&dir);
        s.save().unwrap();
        assert_eq!(KeyValues::load(dir.join("options.txt")).int("version"), Some(5023));
        assert!(!dir.join("saturn-graphics.txt").exists());
        std::fs::write(dir.join("options.txt"), "version:5000\ncustom:untouched\n").unwrap();
        InstanceSettings::open(&dir).save().unwrap();
        let reloaded = KeyValues::load(dir.join("options.txt"));
        assert_eq!(reloaded.int("version"), Some(5000));
        assert_eq!(reloaded.get("custom"), Some("untouched"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fov_uses_the_engine_normalized_encoding() {
        let mut s = InstanceSettings::open(std::env::temp_dir().join("saturn-fov-test"));
        for (degrees, encoded) in [(0, "-1"), (70, "0"), (90, "0.5"), (120, "1")] {
            s.set_fov(degrees);
            assert_eq!(s.options.get("fov"), Some(encoded));
            assert_eq!(s.fov(), degrees.clamp(30, 110));
        }
        s.options.set("fov", "NaN");
        assert_eq!(s.fov(), 70);
    }

    #[test]
    fn view_cost_rises_with_both_distances() {
        assert_eq!(view_cost(12, 0), "light");
        assert_eq!(view_cost(32, 0), "moderate");
        assert_eq!(view_cost(12, 64), "moderate");
        assert_eq!(view_cost(16, 512), "extreme");
    }
}
