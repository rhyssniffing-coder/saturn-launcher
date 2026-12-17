//! Saturn's native launcher. Service work outlives pages and never runs in paint callbacks.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "ui/motion.rs"]
mod motion;
#[path = "ui/notices.rs"]
mod notices_ui;
#[path = "ui/jobs.rs"]
mod jobs;
#[path = "ui/hud_editor.rs"]
mod hud_editor;
#[path = "ui/library.rs"]
mod library;
#[path = "ui/mods.rs"]
mod mods_ui;
#[path = "ui/pages.rs"]
mod pages;
#[path = "ui/preferences.rs"]
mod preferences;
#[path = "ui/profiles.rs"]
mod profiles_ui;
#[path = "ui/servers.rs"]
mod servers_ui;
#[path = "ui/session.rs"]
mod session_ui;
#[path = "ui/update_ui.rs"]
mod update_ui;
#[path = "ui/visuals.rs"]
mod visuals;

use saturn_launcher::addon_config;
use saturn_launcher::catalog::{self, Catalog, Offer};
use saturn_launcher::config::{Config, Engine};
use saturn_launcher::saturn_addons::{self, PackEntry, PackKind};
use saturn_launcher::mod_browser::{
    self, InstalledMod, ModVersion, Project, Provider, SearchQuery, SearchResults,
};
use saturn_launcher::native::LaunchApi;
use saturn_launcher::native_setup;
use saturn_launcher::{MinecraftDir, Store, auth, instances, loaders, mods};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use jobs::{Job, Snapshot, Wake};
use library::{ChannelFilter, Family, LocalVersion, Source};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use visuals::*;

const BRAND: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../SaturnLauncher/saturn-icon.png"
));
const LOG_CAP: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Play,
    Versions,
    Mods,
    Servers,
    SaturnMods,
    Settings,
    /// Profile management for one game family, reached from the Play dock.
    Profiles,
}

impl Page {
    fn label(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Versions => "Versions",
            Self::Mods => "Mods",
            Self::Servers => "Servers",
            Self::SaturnMods => "Saturn Mods",
            Self::Settings => "Settings",
            Self::Profiles => "Profiles",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Play => Icon::Play,
            Self::Versions => Icon::Versions,
            Self::Mods => Icon::Mods,
            Self::Servers => Icon::Server,
            Self::SaturnMods => Icon::Moon,
            Self::Settings => Icon::Settings,
            Self::Profiles => Icon::Moon,
        }
    }

}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SettingsCategory {
    #[default]
    General,
    Launcher,
    Advanced,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SaturnTab {
    #[default]
    Packs,
    Resources,
    Shaders,
    Addons,
}

impl SaturnTab {
    const ALL: [Self; 4] = [Self::Packs, Self::Resources, Self::Shaders, Self::Addons];

    /// `SATURN_SHOT_TAB`: which Saturn Mods tab a screenshot opens onto.
    fn from_shot_env() -> Option<Self> {
        match std::env::var("SATURN_SHOT_TAB")
            .ok()?
            .to_ascii_lowercase()
            .as_str()
        {
            "mods" | "packs" | "cheats" => Some(Self::Packs),
            "resources" | "resource packs" | "resourcepacks" => Some(Self::Resources),
            "shaders" | "shader packs" | "shaderpacks" => Some(Self::Shaders),
            "addons" | "add-ons" | "add_ons" => Some(Self::Addons),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Packs => "Mods",
            Self::Resources => "Resource Packs",
            Self::Shaders => "Shader Packs",
            Self::Addons => "Add-ons",
        }
    }
}

struct SaturnSnapshot {
    dir: PathBuf,
    addons: addon_config::AddonConfig,
    resources: Vec<PackEntry>,
    shaders: Vec<PackEntry>,
    selected_resources: Vec<String>,
    selected_shader: String,
    theme_installed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SaturnClientCategory {
    #[default]
    Combat,
    Movement,
    Render,
    Player,
    World,
}

impl SaturnClientCategory {
    const ALL: [Self; 5] = [Self::Combat, Self::Movement, Self::Render, Self::Player, Self::World];

    fn label(self) -> &'static str {
        match self {
            Self::Combat => "Combat",
            Self::Movement => "Movement",
            Self::Render => "Render",
            Self::Player => "Player",
            Self::World => "World & Utility",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum AddonCategory {
    #[default]
    Visual,
    Hud,
    Chat,
}

#[derive(Default)]
struct SaturnState {
    tab: SaturnTab,
    addons: addon_config::AddonConfig,
    addons_category: AddonCategory,
    dir: Option<PathBuf>,
    dirty: bool,
    error: Option<String>,
    job: Option<Job<SaturnSnapshot>>,
    resources: Vec<PackEntry>,
    shaders: Vec<PackEntry>,
    selected_resources: Vec<String>,
    selected_shader: String,
    theme_installed: bool,
    client_modal_open: bool,
    hud_editor_open: bool,
    client_category: SaturnClientCategory,
}

struct Inventory {
    versions: Vec<LocalVersion>,
    profiles: Vec<instances::Instance>,
}

struct NativeSurvey {
    discovered: bool,
    client: Option<PathBuf>,
    resources: Option<PathBuf>,
    api: Option<LaunchApi>,
    problem: Option<String>,
    resources_ready: bool,
    bundle_current: bool,
}

struct Notice {
    id: u64,
    text: String,
    bad: bool,
    at: Instant,
}

#[derive(Default)]
struct Fields {
    game_dir: String,
    client: String,
    resources: String,
    java: String,
    jvm_args: String,
    engine_args: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfileAction {
    Create,
    Rename,
    Copy,
    Version,
    Archive,
}

struct ProfileDraft {
    action: ProfileAction,
    source: Option<instances::Instance>,
    name: String,
    version: String,
    engine: Engine,
    confirmed: bool,
}

struct Mutation {
    job: Job<MutationResult>,
    targets: Vec<PathBuf>,
}

struct VersionPicker {
    project: Project,
    query: SearchQuery,
    versions: Vec<ModVersion>,
    selected: Option<String>,
    job: Option<Job<Vec<ModVersion>>>,
    error: Option<String>,
}

/// A mod is ready to install, but the selected profile is not a modded Java
/// version. The user picks the installed Fabric/Forge/etc. version to use.
struct ModTargetPicker {
    project: Project,
    version: Option<String>,
    query: SearchQuery,
    candidates: Vec<LocalVersion>,
}

/// `SATURN_SHOT=<page>` plus `SATURN_SHOT_PATH=<png>` opens straight onto one page,
/// saves a frame and exits. Used to look at every page without clicking through.
/// `SATURN_SHOT_FRAMES=<n>` sets how many frames to settle first (default 120),
/// so mid-animation states can be captured too. `SATURN_SHOT_SWITCH=<page>`
/// switches tabs after boot, and `SATURN_SHOT_DELAY_MS` captures that many
/// milliseconds after the switch, so the entrance can be seen from a warm window.
struct Shot {
    page: Page,
    /// Optional Saturn Mods tab, so every tab can be captured unattended.
    tab: Option<SaturnTab>,
    /// `SATURN_SHOT_SERVERS=create` opens the new-server form on top of the page.
    servers_create: bool,
    /// `SATURN_SHOT_SWITCH=<page>` performs a real tab switch after boot, so
    /// the entrance animation can be captured from a warm window.
    switch: Option<Page>,
    /// `SATURN_SHOT_SWITCH_AT_MS=<n>` time after the boot reveal before the
    /// switch happens, so the first page has settled first.
    switch_after: Duration,
    /// `SATURN_SHOT_DELAY_MS=<n>` time after the switch to capture.
    delay: Duration,
    switched_at: Option<Instant>,
    switched: bool,
    path: PathBuf,
    frames: u32,
    wait: u32,
    requested: bool,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

fn shot_page(value: &str) -> Option<Page> {
    match value.to_ascii_lowercase().as_str() {
        "play" => Some(Page::Play),
        "versions" => Some(Page::Versions),
        "mods" => Some(Page::Mods),
        "servers" => Some(Page::Servers),
        "saturn" | "saturnmods" | "saturn mods" => Some(Page::SaturnMods),
        "settings" => Some(Page::Settings),
        "profiles" => Some(Page::Profiles),
        _ => None,
    }
}

impl Shot {
    fn from_env() -> Option<Self> {
        let page = shot_page(&std::env::var("SATURN_SHOT").ok()?).or_else(|| {
            eprintln!(
                "SATURN_SHOT: unknown page {}",
                std::env::var("SATURN_SHOT").unwrap_or_default()
            );
            None
        })?;
        let switch = std::env::var("SATURN_SHOT_SWITCH")
            .ok()
            .and_then(|value| shot_page(&value));
        let path = std::env::var("SATURN_SHOT_PATH").ok()?;
        Some(Self {
            page,
            tab: SaturnTab::from_shot_env().filter(|_| page == Page::SaturnMods),
            servers_create: std::env::var("SATURN_SHOT_SERVERS")
                .map(|value| value.eq_ignore_ascii_case("create"))
                .unwrap_or(false),
            switch,
            switch_after: Duration::from_millis(
                std::env::var("SATURN_SHOT_SWITCH_AT_MS")
                    .ok()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(900),
            ),
            delay: Duration::from_millis(
                std::env::var("SATURN_SHOT_DELAY_MS")
                    .ok()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(40),
            ),
            switched_at: None,
            switched: false,
            path: PathBuf::from(path),
            frames: 0,
            wait: std::env::var("SATURN_SHOT_FRAMES")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(120),
            requested: false,
            done: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        })
    }
}

enum MutationResult {
    Installed(String),
    Profile {
        path: PathBuf,
        select: bool,
        message: String,
    },
    Archived {
        previous: PathBuf,
        path: PathBuf,
    },
    NativeReady(native_setup::Runtime),
    ModsChanged(String),
}

pub struct Launcher {
    ctx: egui::Context,
    wake: Wake,
    cfg: Config,
    store: Store,
    fields: Fields,
    settings_dirty: bool,
    settings_category: SettingsCategory,
    page: Page,
    entered: Instant,
    boot: Option<Instant>,
    boot_revealed: bool,
    closing: Option<Instant>,
    active: bool,
    brand: Option<egui::TextureHandle>,
    /// The brand mark with its black tile keyed out, for the update banner.
    moon: Option<egui::TextureHandle>,
    hero: Option<egui::TextureHandle>,
    edition_icons: Vec<(Family, egui::TextureHandle)>,
    art_job: Option<Job<Vec<(String, egui::ColorImage)>>>,
    mod_provider: Provider,
    mod_query: String,
    mod_category: String,
    mod_results: SearchResults,
    mod_search: Option<Job<(SearchQuery, SearchResults)>>,
    mod_result_query: Option<SearchQuery>,
    mod_local_job: Option<Job<(PathBuf, Vec<InstalledMod>)>>,
    java_mods: Vec<InstalledMod>,
    /// Remote project icons by URL, and the batch currently in flight.
    mod_icons: std::collections::HashMap<String, egui::TextureHandle>,
    mod_icon_job: Option<Job<Vec<(String, Option<egui::ColorImage>)>>>,
    mod_icon_loading: std::collections::HashSet<String>,
    mod_icon_failed: std::collections::HashSet<String>,
    mod_version_picker: Option<VersionPicker>,
    mod_target_picker: Option<ModTargetPicker>,
    /// Screenshot harness hooks for the Mods page.
    mods_preview_query: Option<String>,
    mods_preview_versions: bool,
    mod_offset: u32,
    mods_installed_only: bool,
    mods_compatible_only: bool,
    versions: Vec<LocalVersion>,
    profiles: Vec<instances::Instance>,
    inventory_job: Option<Job<Inventory>>,
    inventory_again: bool,
    native_job: Option<Job<NativeSurvey>>,
    native_api: Option<LaunchApi>,
    native_problem: Option<String>,
    native_resources_ready: bool,
    /// The saved client is the one this launcher bundles.
    native_bundle_current: bool,
    native_setting_up: bool,
    native_setup_error: Option<String>,
    catalog: Catalog,
    catalog_job: Option<Job<Catalog>>,
    catalog_started: bool,
    family: Family,
    channel: ChannelFilter,
    version_query: String,
    offer_indices: Vec<usize>,
    offer_filter_dirty: bool,
    versions_installed_only: bool,
    mutation: Option<Mutation>,
    profiles_open: bool,
    profiles_expanded: bool,
    profiles_anim: f32,
    /// The family whose profiles page is open.
    profile_family: Family,
    profile_query: String,
    profile_version_filter: Option<String>,
    profile_managed_only: bool,
    profile_draft: Option<ProfileDraft>,
    native_mods: Vec<mods::Installed>,
    native_mods_job: Option<Job<(PathBuf, Vec<mods::Installed>)>>,
    saturn: SaturnState,
    notices: VecDeque<Notice>,
    notice_seq: u64,
    /// Output of the latest game launch only, for the console.
    game_log: VecDeque<String>,
    log_open: bool,
    log_follow: bool,
    session: Option<saturn_launcher::lifecycle::GameSession>,
    session_target: Option<PathBuf>,
    session_started: bool,
    shot: Option<Shot>,
    servers: servers_ui::ServersState,
    window_hidden: std::sync::Arc<std::sync::atomic::AtomicBool>,
    update_job: Option<Job<Option<saturn_launcher::update::Update>>>,
    update: Option<saturn_launcher::update::Update>,
    /// The update notice popup is open (found on boot or reopened from the chip).
    update_popup: bool,
    /// The version the popup and chip are talking about, kept after `update`
    /// is consumed so "Restart to finish" can name it.
    update_target: String,
    /// The simplified release notes, kept for the popup after the download
    /// consumes the `Update`.
    update_notes: Vec<String>,
    update_install: Option<Job<PathBuf>>,
    update_ready: Option<PathBuf>,
}

impl Launcher {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        style(&cc.egui_ctx);
        let global = Config::load();
        let cfg = global
            .instance
            .as_ref()
            .map(|dir| Config::for_instance(dir))
            .unwrap_or(global);
        let mut app = Self {
            ctx: cc.egui_ctx.clone(),
            wake: Wake::new(cc.egui_ctx.clone()),
            cfg,
            store: Store::open(),
            fields: Fields::default(),
            settings_dirty: false,
            settings_category: SettingsCategory::General,
            page: Page::Play,
            entered: Instant::now(),
            boot: None,
            boot_revealed: false,
            closing: None,
            active: true,
            brand: texture(&cc.egui_ctx, "saturn-brand", BRAND),
            moon: moon_texture(&cc.egui_ctx),
            hero: None,
            edition_icons: load_edition_icons(&cc.egui_ctx),
            art_job: None,
            mod_provider: Provider::Modrinth,
            mod_query: String::new(),
            mod_category: String::new(),
            mod_results: SearchResults::default(),
            mod_search: None,
            mod_result_query: None,
            mod_local_job: None,
            java_mods: Vec::new(),
            mod_icons: std::collections::HashMap::new(),
            mod_icon_job: None,
            mod_icon_loading: std::collections::HashSet::new(),
            mod_icon_failed: std::collections::HashSet::new(),
            mod_version_picker: None,
            mod_target_picker: None,
            mods_preview_query: std::env::var("SATURN_MODS_QUERY")
                .ok()
                .filter(|query| !query.trim().is_empty()),
            mods_preview_versions: std::env::var_os("SATURN_MODS_VERSIONS").is_some(),
            mod_offset: 0,
            mods_installed_only: std::env::var_os("SATURN_MODS_INSTALLED").is_some(),
            mods_compatible_only: true,
            versions: Vec::new(),
            profiles: Vec::new(),
            inventory_job: None,
            inventory_again: false,
            native_job: None,
            native_api: None,
            native_problem: None,
            native_resources_ready: false,
            native_bundle_current: false,
            native_setting_up: false,
            native_setup_error: None,
            catalog: Catalog::default(),
            catalog_job: None,
            catalog_started: false,
            family: Family::Vanilla,
            channel: ChannelFilter::Release,
            version_query: String::new(),
            offer_indices: Vec::new(),
            offer_filter_dirty: true,
            versions_installed_only: false,
            mutation: None,
            profiles_open: false,
            profiles_expanded: false,
            profiles_anim: 0.0,
            profile_family: Family::Fabric,
            profile_query: String::new(),
            profile_version_filter: None,
            profile_managed_only: false,
            profile_draft: None,
            native_mods: Vec::new(),
            native_mods_job: None,
            saturn: SaturnState::default(),
            notices: VecDeque::new(),
            notice_seq: 0,
            game_log: VecDeque::new(),
            log_open: false,
            log_follow: true,
            session: None,
            session_target: None,
            session_started: false,
            shot: Shot::from_env(),
            servers: servers_ui::ServersState::default(),
            window_hidden: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            update_job: None,
            update: None,
            update_popup: false,
            update_target: String::new(),
            update_notes: Vec::new(),
            update_install: None,
            update_ready: None,
        };
        app.apply_fields();
        app.refresh_inventory();
        // The screenshot harness opens a page without a navigation click, so
        // pages that load on navigation need their first load here.
        if app.shot.as_ref().is_some_and(|shot| shot.page == Page::Mods) {
            app.refresh_java_mods();
        }
        app.probe_native(true);
        app.load_art();
        // Debug builds never self-update unless asked, so a dev exe is not swapped out.
        let self_update_allowed = !cfg!(debug_assertions)
            || std::env::var_os("SATURN_UPDATE_DEBUG").is_some();
        if self_update_allowed && std::env::var_os("SATURN_LAUNCHER_NO_SELF_UPDATE").is_none() {
            app.update_job = Some(Job::spawn(
                app.wake.clone(),
                "Checking for updates",
                |_| saturn_launcher::update::check_latest(),
            ));
        }
        if let Ok(page) = std::env::var("SATURN_PREVIEW_PAGE") {
            app.goto(match page.as_str() {
                "versions" => Page::Versions,
                "mods" => Page::Mods,
                "servers" => Page::Servers,
                "saturn" => Page::SaturnMods,
                "settings" => Page::Settings,
                "profiles" => Page::Profiles,
                _ => Page::Play,
            });
        }
        // `SATURN_PREVIEW_UPDATE=1.0.0` shows the update popup and chip without
        // waiting for a real release, so the surface can be looked at and
        // screenshotted unattended. Prefix the version with `chip:` to show
        // only the rail chip.
        if let Ok(value) = std::env::var("SATURN_PREVIEW_UPDATE") {
            let (show_popup, version) = match value.strip_prefix("chip:") {
                Some(version) => (false, version),
                None => (true, value.as_str()),
            };
            let version = version.trim().trim_start_matches('v').to_string();
            app.update_target = version.clone();
            app.update_notes = vec![
                "Profiles now live in the play dock, with a full management tab for each game family.".into(),
                "The HUD editor matches the game's layout, and HUD changes now save and apply.".into(),
                "Mods have a cleaner layout, a Compatible filter and a green recommended build.".into(),
                "Native startup binds block models in parallel, cutting the slowest load stage.".into(),
                "Updates require a published checksum, with host allowlists and download caps.".into(),
            ];
            app.update = Some(saturn_launcher::update::Update {
                version,
                url: "https://github.com/rhyssniffing-coder/saturn-launcher/releases".into(),
                notes: app.update_notes.clone(),
                asset: None,
                patch: None,
                checksums: None,
            });
            app.update_popup = show_popup;
        }
        // `SATURN_PREVIEW_PROFILES` opens the Play profile bar for screenshots.
        if std::env::var_os("SATURN_PREVIEW_PROFILES").is_some() {
            app.profiles_expanded = true;
        }
        // `SATURN_PREVIEW_HUD` opens the HUD editor for screenshots.
        if std::env::var_os("SATURN_PREVIEW_HUD").is_some() {
            app.saturn.hud_editor_open = true;
        }
        // `SATURN_PREVIEW_NOTICE` opens a toast so its motion can be checked.
        if let Ok(text) = std::env::var("SATURN_PREVIEW_NOTICE") {
            match text.strip_prefix("bad:") {
                Some(error) => app.fail(error.to_owned()),
                None => app.note(text),
            }
        }
        app
    }

    fn apply_fields(&mut self) {
        self.fields.game_dir = display_path(self.cfg.game_dir.as_deref());
        self.fields.client = display_path(self.cfg.client.as_deref());
        self.fields.resources = display_path(self.cfg.resources.as_deref());
        self.fields.java = display_path(self.cfg.java_path.as_deref());
        self.fields.jvm_args = self.cfg.jvm_args.join(", ");
        self.fields.engine_args = self.cfg.engine_args.join(", ");
        self.settings_dirty = false;
    }

    fn external_root(&self) -> Option<PathBuf> {
        self.cfg
            .game_dir
            .clone()
            .or_else(|| MinecraftDir::detect().map(|mc| mc.root))
    }

    fn selected_source(&self) -> Source {
        self.versions
            .iter()
            .find(|row| row.version.id == self.cfg.version)
            .map(|row| row.source.clone())
            .unwrap_or_else(|| {
                self.external_root()
                    .map(Source::External)
                    .unwrap_or(Source::Store)
            })
    }

    fn profile_dir(&self) -> PathBuf {
        self.cfg.instance.clone().unwrap_or_else(|| {
            self.store.instance(
                &self.cfg.version,
                if self.cfg.engine == Engine::Native {
                    "default-saturn"
                } else {
                    "default"
                },
            )
        })
    }

    fn profile_name(&self) -> String {
        match &self.cfg.instance {
            Some(path) => self
                .profiles
                .iter()
                .find(|profile| same_path(&profile.path, path))
                .map(|profile| profile.name.clone())
                .unwrap_or_else(|| {
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string()
                }),
            None => "Default profile".into(),
        }
    }

    fn selected_family(&self) -> Family {
        if self.cfg.engine == Engine::Native {
            Family::Saturn
        } else {
            self.versions
                .iter()
                .find(|row| row.version.id == self.cfg.version)
                .map(|row| Family::of(row.version.loader))
                .unwrap_or(Family::Vanilla)
        }
    }

    fn game_version(&self) -> String {
        if self.cfg.engine == Engine::Native {
            self.native_api
                .as_ref()
                .map(|api| api.minecraft_version.clone())
                .unwrap_or_else(|| self.cfg.version.clone())
        } else {
            self.versions
                .iter()
                .find(|row| row.version.id == self.cfg.version)
                .map(|row| row.version.game_version.clone())
                .unwrap_or_else(|| self.cfg.version.clone())
        }
    }

    fn refresh_inventory(&mut self) {
        if self.inventory_job.is_some() {
            self.inventory_again = true;
            return;
        }
        let store = self.store.clone();
        let external = self.external_root();
        self.inventory_job = Some(Job::spawn(
            self.wake.clone(),
            "Reading installed versions",
            move |_| {
                Ok(Inventory {
                    versions: library::inventory(&store, external),
                    profiles: instances::list_all(&store),
                })
            },
        ));
    }

    fn probe_native(&mut self, _discover: bool) {
        if self.native_job.is_some() || self.native_setting_up { return; }
        self.native_api = None;
        self.native_problem = None;
        self.native_resources_ready = false;
        self.native_bundle_current = false;
        let cfg = self.cfg.clone();
        let store = self.store.clone();
        self.native_job = Some(Job::spawn(
            self.wake.clone(), "Checking Saturn runtime", move |_| {
                let survey = native_setup::survey(&cfg, &store);
                Ok(NativeSurvey {
                    discovered: survey.client.is_some(),
                    resources_ready: survey.resources_ready,
                    client: survey.client,
                    resources: survey.resources,
                    api: survey.api,
                    problem: survey.problem,
                    bundle_current: survey.bundle_current,
                })
            },
        ));
    }

    fn native_needs_setup(&self) -> bool {
        self.native_api.is_none() || !self.native_resources_ready || !self.native_bundle_current
    }

    fn setup_native(&mut self) {
        if self.running() || self.mutation.is_some() || self.native_job.is_some() { return; }
        if self.settings_dirty {
            self.fail("Save or discard your settings before setting up Saturn.");
            return;
        }
        let cfg = self.cfg.clone();
        let store = self.store.clone();
        let target = store.root().join("runtime");
        self.native_setup_error = None;
        self.native_setting_up = true;
        self.notices.clear();
        let job = Job::spawn(self.wake.clone(), "Setting up Saturn", move |reporter| {
            native_setup::setup(&cfg, &store, &mut |progress| {
                reporter.update(progress.title, progress.detail, progress.fraction);
            }).map(MutationResult::NativeReady)
        });
        self.mutation = Some(Mutation { job, targets: vec![target] });
    }

    fn load_catalog(&mut self, force: bool) {
        if self.catalog_job.is_some() {
            return;
        }
        self.catalog_started = true;
        let store = self.store.clone();
        self.catalog_job = Some(Job::spawn(
            self.wake.clone(),
            "Loading version catalog",
            move |_| Ok(catalog::load_or_fetch(&store, force)),
        ));
    }

    fn install_offer(&mut self, offer: Offer) {
        if self.mutation.is_some() || self.running() {
            return;
        }
        let source = self
            .external_root()
            .map(Source::External)
            .unwrap_or(Source::Store);
        let mc = source.minecraft(&self.store);
        let target = mc.versions_dir();
        let title = format!("Installing {}", loaders::describe(&offer));
        let options = saturn_launcher::install::InstallOptions {
            download_workers: self.cfg.download_workers as usize,
        };
        let job = Job::spawn(self.wake.clone(), title, move |reporter| {
            loaders::install_with_options(&mc, &offer, &options, &mut |progress| {
                reporter.install(progress)
            })
            .map(MutationResult::Installed)
            .map_err(|error| error.to_string())
        });
        self.mutation = Some(Mutation {
            job,
            targets: vec![target],
        });
    }

    fn load_art(&mut self) {
        self.hero = None;
        self.edition_icons
            .retain(|(family, _)| *family != Family::Vanilla);
        let resources = self.cfg.resources.clone();
        self.art_job = Some(Job::spawn(
            self.wake.clone(),
            "Loading artwork",
            move |_| {
                let Some(root) = resources else {
                    return Ok(Vec::new());
                };
                let mut output = Vec::new();
                for (name, relative) in [
                    (
                        "hero",
                        "assets/minecraft/textures/gui/title/background/panorama_3.png",
                    ),
                    ("grass", "pack.png"),
                ] {
                    let path = root.join(relative);
                    if path.metadata().map_or(true, |m| m.len() > 8 * 1024 * 1024) {
                        continue;
                    }
                    let Ok(bytes) = std::fs::read(path) else {
                        continue;
                    };
                    let Ok(mut image) = image::load_from_memory(&bytes) else {
                        continue;
                    };
                    if name == "hero" {
                        let y = image.height() * 34 / 100;
                        let height = image.height() * 44 / 100;
                        image = image.crop_imm(0, y, image.width(), height.max(1)).resize(
                            1024,
                            450,
                            image::imageops::FilterType::Triangle,
                        );
                    } else {
                        image = image.thumbnail(64, 64);
                    }
                    let image = image.to_rgba8();
                    output.push((
                        name.to_owned(),
                        egui::ColorImage::from_rgba_unmultiplied(
                            [image.width() as usize, image.height() as usize],
                            image.as_raw(),
                        ),
                    ));
                }
                Ok(output)
            },
        ));
    }

    fn drain_art(&mut self) {
        if let Some(result) = self.art_job.as_ref().and_then(Job::poll) {
            self.art_job = None;
            if let Ok(images) = result {
                for (name, image) in images {
                    let texture = self.ctx.load_texture(
                        &name,
                        image,
                        if name == "grass" {
                            egui::TextureOptions::NEAREST
                        } else {
                            egui::TextureOptions::LINEAR
                        },
                    );
                    if name == "hero" {
                        self.hero = Some(texture);
                    } else {
                        self.edition_icons
                            .retain(|(family, _)| *family != Family::Vanilla);
                        self.edition_icons.push((Family::Vanilla, texture));
                    }
                }
            }
        }
    }

    fn refresh_native_mods(&mut self) {
        if self.cfg.version.is_empty() {
            self.native_mods.clear();
            return;
        }
        let dir = self.profile_dir();
        self.native_mods_job = Some(Job::spawn(
            self.wake.clone(),
            "Reading Saturn mods",
            move |_| {
                let _ = saturn_addons::ensure_saturn_client_mod(&dir);
                let installed = mods::installed(&dir);
                Ok((dir, installed))
            },
        ));
    }

    /// Read the profile's native add-on contract and pack drawers off the UI
    /// thread. A first native profile also gets the default-on UI packs.
    fn refresh_saturn_page(&mut self) {
        if self.cfg.version.is_empty() {
            self.saturn.job = None;
            self.saturn.dir = None;
            self.saturn.resources.clear();
            self.saturn.shaders.clear();
            self.saturn.selected_resources.clear();
            self.saturn.selected_shader.clear();
            return;
        }
        let dir = self.profile_dir();
        let native = self.cfg.engine == Engine::Native;
        self.saturn.job = Some(Job::spawn(
            self.wake.clone(),
            "Reading Saturn add-ons",
            move |_| {
                if native {
                    saturn_addons::ensure_defaults(&dir)?;
                }
                let addons = saturn_addons::load(&dir)?;
                let resources = saturn_addons::discover_packs(&dir, PackKind::Resource);
                let shaders = saturn_addons::discover_packs(&dir, PackKind::Shader);
                let selected_resources = saturn_addons::selected_resource_packs(&dir);
                let selected_shader = saturn_addons::selected_shader_pack(&dir);
                let theme_installed = saturn_addons::theme_installed(&dir);
                Ok(SaturnSnapshot {
                    dir,
                    addons,
                    resources,
                    shaders,
                    selected_resources,
                    selected_shader,
                    theme_installed,
                })
            },
        ));
    }

    /// One file mutation at a time, with the profile marked busy until it ends.
    fn apply_saturn_mutation(
        &mut self,
        title: &'static str,
        work: impl FnOnce(&Path) -> Result<String, String> + Send + 'static,
    ) {
        if self.mutation.is_some()
            || self.cfg.version.is_empty()
            || self.cfg.engine != Engine::Native
            || self.target_busy(&self.profile_dir())
        {
            return;
        }
        let dir = self.profile_dir();
        let target = dir.clone();
        let job = Job::spawn(self.wake.clone(), title, move |_| {
            let message = work(&dir)?;
            Ok(MutationResult::ModsChanged(message))
        });
        self.mutation = Some(Mutation {
            job,
            targets: vec![target],
        });
    }

    /// Place a shortcut on the user's Desktop, with the launcher's own icon.
    #[cfg(windows)]
    fn create_desktop_shortcut(&mut self) {
        use std::os::windows::process::CommandExt;
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => {
                self.fail(format!("Could not find the launcher path: {error}"));
                return;
            }
        };
        let icon = saturn_launcher::config_dir().join("saturn.ico");
        if let Some(parent) = icon.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let icon = match std::fs::write(
            &icon,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../SaturnLauncher/saturn.ico"
            )),
        ) {
            Ok(()) => icon,
            Err(_) => exe.clone(),
        };
        let quote = |path: &std::path::Path| path.to_string_lossy().replace('\'', "''");
        let dir = exe
            .parent()
            .map(quote)
            .unwrap_or_else(|| ".".to_owned());
        let script = format!(
            "$ErrorActionPreference='Stop'; $d=[Environment]::GetFolderPath('Desktop'); \
             $l=Join-Path $d 'Saturn Launcher.lnk'; \
             $s=(New-Object -ComObject WScript.Shell).CreateShortcut($l); \
             $s.TargetPath='{}'; $s.WorkingDirectory='{}'; \
             $s.IconLocation='{},0'; $s.Description='Saturn Launcher'; \
             $s.Save(); Write-Output $l",
            quote(&exe),
            dir,
            quote(&icon),
        );
        match std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .creation_flags(0x0800_0000)
            .output()
        {
            Ok(output) if output.status.success() => {
                self.note("Desktop icon created.");
            }
            Ok(output) => {
                let detail = String::from_utf8_lossy(&output.stderr);
                self.fail(format!(
                    "Could not create the desktop icon: {}",
                    detail.trim()
                ));
            }
            Err(error) => self.fail(format!("Could not create the desktop icon: {error}")),
        }
    }

    fn save_addons(&mut self) {
        if self.mutation.is_some()
            || self.cfg.version.is_empty()
            || self.cfg.engine != Engine::Native
            || self.target_busy(&self.profile_dir())
        {
            self.fail("Saturn add-ons were not saved because this profile is busy.");
            return;
        }
        let cfg = self.saturn.addons.clone();
        self.apply_saturn_mutation("Saving Saturn add-ons", move |dir| {
            saturn_addons::save(dir, &cfg)?;
            Ok("Saturn add-ons saved for this profile.".into())
        });
    }

    /// Drives `SATURN_SHOT`: let a few frames settle, grab the window, write a
    /// PNG, quit. Only active when the environment asked for it.
    fn shot_tick(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        if self.shot.is_none() {
            return;
        }
        // A real tab switch after the boot page has settled: reset the capture
        // clock so SATURN_SHOT_DELAY_MS counts from the page change.
        let switch = self.shot.as_ref().and_then(|shot| {
            if !shot.switched
                && shot.switch.is_some()
                && self.boot_revealed
                && self.entered.elapsed() >= shot.switch_after
            {
                shot.switch
            } else {
                None
            }
        });
        if let Some(page) = switch {
            if let Some(shot) = self.shot.as_mut() {
                shot.switched = true;
                shot.switched_at = Some(Instant::now());
                shot.frames = 0;
                shot.switch = None;
                // Keep the shot harness from snapping back to the boot page.
                shot.page = page;
            }
            self.goto(page);
            return;
        }
        let Some(shot) = self.shot.as_mut() else { return };
        if shot.done.load(Ordering::Relaxed) {
            self.shot = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        shot.frames += 1;
        ctx.request_repaint();
        // With a pending switch, keep running until it happens; the capture
        // count starts at zero once the page has changed.
        if shot.switch.is_some() {
            return;
        }
        if let Some(at) = shot.switched_at {
            if at.elapsed() < shot.delay {
                return;
            }
        } else if shot.frames < shot.wait || shot.requested {
            return;
        }
        if shot.requested {
            return;
        }
        shot.requested = true;
        let path = shot.path.clone();
        let done = shot.done.clone();
        ctx.request_screenshot(move |image| {
            let [w, h] = image.size;
            let mut rgba = Vec::with_capacity(w * h * 4);
            for pixel in &image.pixels {
                rgba.extend_from_slice(&pixel.to_array());
            }
            let saved = image::RgbaImage::from_raw(w as u32, h as u32, rgba)
                .ok_or_else(|| "screenshot buffer did not match its size".to_string())
                .and_then(|buffer| buffer.save(&path).map_err(|error| error.to_string()));
            match saved {
                Ok(()) => eprintln!("shot {} ({w}x{h})", path.display()),
                Err(error) => eprintln!("shot failed: {error}"),
            }
            done.store(true, Ordering::Relaxed);
        });
    }

    fn start_update(&mut self, update: saturn_launcher::update::Update) {
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => {
                self.fail(format!("Could not locate the launcher file: {error}"));
                return;
            }
        };
        self.update_popup = false;
        self.update_target = update.version.clone();
        self.update_notes = update.notes.clone();
        let version = update.version.clone();
        self.update_install = Some(Job::spawn(
            self.wake.clone(),
            format!("Updating to {version}"),
            move |reporter| {
                let mut report = |done: u64, total: u64| {
                    reporter.update(
                        format!("Updating to {version}"),
                        if total > 0 {
                            format!("{} / {}", jobs::bytes(done), jobs::bytes(total))
                        } else {
                            jobs::bytes(done)
                        },
                        (total > 0).then(|| done as f32 / total as f32),
                    );
                };
                saturn_launcher::update::install(&exe, &update, &mut report)
            },
        ));
    }

    fn drain(&mut self) {
        if let Some(result) = self.update_job.as_ref().and_then(Job::poll) {
            self.update_job = None;
            if let Ok(Some(update)) = result {
                if std::env::var_os("SATURN_UPDATE_AUTO").is_some() {
                    self.start_update(update);
                } else {
                    self.update_target = update.version.clone();
                    self.update_notes = update.notes.clone();
                    self.update = Some(update);
                    self.update_popup = true;
                }
            }
        }
        if let Some(result) = self.update_install.as_ref().and_then(Job::poll) {
            self.update_install = None;
            match result {
                Ok(exe) => {
                    self.update_ready = Some(exe);
                    self.update = None;
                    // The download is done: bring the notice back with the
                    // restart action instead of leaving it only in the rail.
                    self.update_popup = true;
                }
                Err(error) => self.fail(error),
            }
        }
        if let Some(result) = self.inventory_job.as_ref().and_then(Job::poll) {
            self.inventory_job = None;
            match result {
                Ok(inventory) => {
                    self.versions = inventory.versions;
                    self.profiles = inventory.profiles;
                    self.offer_filter_dirty = true;
                }
                Err(error) => self.fail(error),
            }
            if self.inventory_again {
                self.inventory_again = false;
                self.refresh_inventory();
            }
        }
        if let Some(result) = self.native_job.as_ref().and_then(Job::poll) {
            self.native_job = None;
            match result {
                Ok(survey) => {
                    // Discovery is read-only and must not create an unsaved draft
                    // that disables Play/Setup on every clean launch.
                    if survey.discovered && !self.settings_dirty {
                        self.cfg.client = survey.client;
                        if survey.resources.is_some() { self.cfg.resources = survey.resources; }
                        self.fields.client = display_path(self.cfg.client.as_deref());
                        self.fields.resources = display_path(self.cfg.resources.as_deref());
                        self.load_art();
                    }
                    self.native_api = survey.api;
                    self.native_problem = survey.problem;
                    self.native_resources_ready = survey.resources_ready;
                    self.native_bundle_current = survey.bundle_current;
                }
                Err(error) => self.fail(error),
            }
        }
        if let Some(result) = self.catalog_job.as_ref().and_then(Job::poll) {
            self.catalog_job = None;
            match result {
                Ok(catalog) => {
                    self.catalog = catalog;
                    self.offer_filter_dirty = true;
                }
                Err(error) => self.fail(error),
            }
        }
        if let Some(result) = self.native_mods_job.as_ref().and_then(Job::poll) {
            self.native_mods_job = None;
            match result {
                Ok((path, installed)) if same_path(&path, &self.profile_dir()) => {
                    self.native_mods = installed
                }
                Ok(_) => self.refresh_native_mods(),
                Err(error) => self.fail(error),
            }
        }
        if let Some(result) = self.saturn.job.as_ref().and_then(Job::poll) {
            self.saturn.job = None;
            match result {
                Ok(snapshot) if same_path(&snapshot.dir, &self.profile_dir()) => {
                    self.saturn.dir = Some(snapshot.dir);
                    self.saturn.addons = snapshot.addons;
                    self.saturn.resources = snapshot.resources;
                    self.saturn.shaders = snapshot.shaders;
                    self.saturn.selected_resources = snapshot.selected_resources;
                    self.saturn.selected_shader = snapshot.selected_shader;
                    self.saturn.theme_installed = snapshot.theme_installed;
                    self.saturn.dirty = false;
                    self.saturn.error = None;
                }
                Ok(_) => self.refresh_saturn_page(),
                Err(error) => {
                    self.saturn.error = Some(error.clone());
                    self.fail(error);
                }
            }
        }
        if let Some(result) = self.mutation.as_ref().and_then(|job| job.job.poll()) {
            self.mutation = None;
            let was_native_setup = std::mem::take(&mut self.native_setting_up);
            if was_native_setup {
                if let Err(error) = &result { self.native_setup_error = Some(error.clone()); }
            }
            match result {
                Ok(MutationResult::Installed(id)) => {
                    self.note(format!(
                        "{id} installed. Select it from your library to play."
                    ));
                    self.refresh_inventory();
                }
                Ok(MutationResult::Profile {
                    path,
                    select,
                    message,
                }) => {
                    if select {
                        self.select_profile(Some(path));
                    }
                    self.note(message);
                    self.profile_draft = None;
                    self.refresh_inventory();
                }
                Ok(MutationResult::Archived { previous, path }) => {
                    if self
                        .cfg
                        .instance
                        .as_ref()
                        .is_some_and(|current| same_path(current, &previous))
                    {
                        self.select_profile(None);
                    }
                    self.note(format!(
                        "Profile archived at {}. Its saves and mods were kept.",
                        path.display()
                    ));
                    self.profile_draft = None;
                    self.refresh_inventory();
                }
                Ok(MutationResult::NativeReady(runtime)) => {
                    let version = runtime.api.minecraft_version.clone();
                    let saved = Config::save_native_paths(&runtime.client, &runtime.resources);
                    self.cfg.client = Some(runtime.client);
                    self.cfg.resources = Some(runtime.resources);
                    self.cfg.runtime = native_setup::bundle_id().into();
                    self.native_api = Some(runtime.api);
                    self.native_resources_ready = true;
                    self.native_bundle_current = true;
                    self.native_problem = None;
                    self.apply_fields();
                    self.load_art();
                    if let Err(error) = saved {
                        self.settings_dirty = true;
                        self.fail(format!("Saturn is ready, but its paths could not be saved: {error}"));
                    } else {
                        self.select_version(&version, Engine::Native);
                        self.note("Saturn setup complete. The native client is ready to play.");
                    }
                    self.refresh_inventory();
                }
                Ok(MutationResult::ModsChanged(message)) => {
                    self.note(message);
                    self.refresh_native_mods();
                    self.refresh_saturn_page();
                    self.refresh_java_mods();
                }
                Err(error) => self.fail(error),
            }
        }
        self.drain_mods();
        self.drain_session();
    }

    fn goto(&mut self, page: Page) {
        if self.page == page {
            return;
        }
        self.page = page;
        self.entered = Instant::now();
        match page {
            Page::Versions if !self.catalog_started => self.load_catalog(false),
            Page::SaturnMods => {
                self.refresh_native_mods();
                self.refresh_saturn_page();
            }
            Page::Mods => self.refresh_java_mods(),
            Page::Profiles => self.refresh_inventory(),
            _ => {}
        }
    }

    fn global_progress(&self) -> Option<Snapshot> {
        self.mutation
            .as_ref()
            .map(|job| job.job.snapshot())
            .or_else(|| self.catalog_job.as_ref().map(Job::snapshot))
            .or_else(|| self.inventory_job.as_ref().map(Job::snapshot))
            .or_else(|| self.native_job.as_ref().map(Job::snapshot))
            .or_else(|| self.saturn.job.as_ref().map(Job::snapshot))
            // Server installs, backups, wipes and mod downloads use the same
            // bar as everything else, so the dock reports one job at a time
            // no matter which page started it.
            .or_else(|| self.servers.job.as_ref().map(Job::snapshot))
            .or_else(|| self.servers.mod_install.as_ref().map(Job::snapshot))
            .or_else(|| self.servers.mod_search.as_ref().map(Job::snapshot))
            .or_else(|| self.servers.catalog_job.as_ref().map(Job::snapshot))
    }

    fn target_busy(&self, target: &Path) -> bool {
        self.running_target()
            .is_some_and(|running| same_path(running, target))
            || self
                .mutation
                .as_ref()
                .is_some_and(|mutation| mutation.targets.iter().any(|path| same_path(path, target)))
    }

    fn note(&mut self, message: impl Into<String>) {
        self.message(message.into(), false);
    }

    fn fail(&mut self, message: impl Into<String>) {
        self.message(message.into(), true);
    }

    fn message(&mut self, text: String, bad: bool) {
        self.notice_seq = self.notice_seq.wrapping_add(1);
        self.notices.push_back(Notice {
            id: self.notice_seq,
            text,
            bad,
            at: Instant::now(),
        });
        while self.notices.len() > 3 {
            self.notices.pop_front();
        }
    }

    fn record_game_line(&mut self, mut message: String) {
        if message.len() > 2048 {
            let mut end = 2048;
            while !message.is_char_boundary(end) {
                end -= 1;
            }
            message.truncate(end);
        }
        self.game_log.push_back(message);
        while self.game_log.len() > LOG_CAP {
            self.game_log.pop_front();
        }
    }

    fn open_discord(&mut self) {
        if self.cfg.discord_invite.trim().is_empty() {
            self.goto(Page::Settings);
            self.note("Add your community's Discord invite in Settings.");
            return;
        }
        match discord_url(&self.cfg.discord_invite) {
            Ok(url) => self.ctx.open_url(egui::OpenUrl::new_tab(url)),
            Err(error) => self.fail(error),
        }
    }
}

impl eframe::App for Launcher {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // eframe calls logic for worker events even while no UI is painted.
        self.active = ctx
            .input(|input| input.focused && !input.viewport().minimized.unwrap_or(false))
            && !self
                .window_hidden
                .load(std::sync::atomic::Ordering::Relaxed);
        self.wake.set_active(self.active);
        self.drain();
        // `SATURN_MODS_QUERY` fills the search box once the Mods page and a
        // modded profile are ready, so screenshots can show real results.
        if let Some(query) = self.mods_preview_query.clone() {
            if self.page == Page::Mods
                && self.mod_filters().is_some()
                && self.mod_search.is_none()
                && self.mod_result_query.is_none()
            {
                self.mod_query = query;
                self.mods_preview_query = None;
                self.mod_offset = 0;
                self.search_mods();
            }
        }
        self.poll_servers();
        self.shot_tick(ctx);
        if ctx.input(|input| input.viewport().close_requested()) {
            if self.session.is_some() || self.servers.proc.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.window_hidden
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                self.wake.set_active(false);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else if self.mutation.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.note("An installation is still running. You can minimize the launcher while it finishes.");
            } else if self.closing.is_none() {
                // Hold the window open for one short fade, then let it go.
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.closing = Some(Instant::now());
            }
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        if self.shot.is_some() {
            // Screenshot runs are often launched from a background shell, so
            // the window may never take focus. Force the same warm state the
            // user sees after clicking a tab.
            self.active = true;
        }
        self.drain_art();
        if let Some(shot) = self.shot.as_ref() {
            let (page, tab, create) = (shot.page, shot.tab, shot.servers_create);
            let changed = self.page != page;
            self.page = page;
            if page == Page::SaturnMods {
                if let Some(tab) = tab {
                    self.saturn.tab = tab;
                }
                if changed {
                    self.refresh_native_mods();
                    self.refresh_saturn_page();
                }
            }
            if page == Page::Servers && create && !self.servers.create_open {
                self.servers.create_open = true;
                self.servers.draft.name = "Survival".into();
                self.start_catalog(saturn_launcher::hosting::ServerKind::Vanilla, String::new());
            }
        }
        if self
            .window_hidden
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        // Close: one short fade-and-settle, then the window actually goes.
        let close_t = self
            .closing
            .map(|start| (start.elapsed().as_secs_f32() / 0.24).min(1.0))
            .unwrap_or(0.0);
        let close_eased = motion::ease_in_out_cubic(close_t);
        if self.closing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
            if close_t >= 1.0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        let zoom = self.cfg.interface_scale.clamp(85, 125) as f32 / 100.0;
        ctx.set_zoom_factor(zoom * (1.0 - close_eased * 0.05));

        // Boot: the mark arrives first, then the launcher fades in behind it.
        let boot_elapsed = self.boot.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
        let boot_motion = !self.cfg.reduced_motion && self.closing.is_none();
        let reveal = if boot_motion {
            motion::ease_out_cubic(((boot_elapsed - 0.45) / 0.40).clamp(0.0, 1.0))
        } else {
            1.0
        };
        let intro = if boot_motion {
            if boot_elapsed < 0.45 {
                1.0
            } else {
                1.0 - ((boot_elapsed - 0.45) / 0.30).clamp(0.0, 1.0)
            }
        } else {
            0.0
        };
        if boot_motion && !self.boot_revealed && boot_elapsed >= 0.45 {
            // Let the page slide in as the intro lifts, not before.
            self.boot_revealed = true;
            self.entered = Instant::now();
        }
        if intro >= 1.0 {
            root.disable();
        }
        if boot_motion && boot_elapsed < 0.95 {
            ctx.request_repaint_after(Duration::from_millis(16));
        }

        // Ambient wash goes down first, on the window's own layer, so every
        // translucent pane above it has something to sit on.
        let backdrop = root.max_rect();
        ambient(
            &ctx,
            &root.painter().clone(),
            backdrop,
            self.cfg.ambient_motion && !self.cfg.reduced_motion && self.active,
        );

        egui::Panel::left("navigation")
            .resizable(false)
            .exact_size(188.0)
            .frame(
                egui::Frame::NONE
                    .fill(RAIL)
                    .inner_margin(egui::Margin::symmetric(14, 20)),
            )
            .show(root, |ui| self.ui_navigation(ui));

        // The dock grows and shrinks with its progress row instead of snapping.
        let dock_height = ctx.animate_value_with_time(
            egui::Id::unique("launch-dock-height"),
            if self.global_progress().is_some() { 126.0 } else { 90.0 },
            if self.cfg.reduced_motion { 0.0 } else { 0.28 },
        );
        egui::Panel::bottom("launch-dock")
            .resizable(false)
            .exact_size(dock_height)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(13, 14, 17))
                    .inner_margin(egui::Margin::symmetric(28, 16)),
            )
            .show(root, |ui| self.ui_dock(ui));

        egui::Panel::top("page-header")
            .resizable(false)
            .exact_size(83.0)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::symmetric(28, 20)),
            )
            .show(root, |ui| {
                // The title rises a few pixels with the page and fades in,
                // overshooting a touch like the cards below it.
                let elapsed = self.entered.elapsed().as_secs_f32();
                let progress = if self.cfg.reduced_motion || !self.active {
                    1.0
                } else {
                    (elapsed / 0.24).min(1.0)
                };
                let eased = motion::ease_out_back(progress);
                let rect = ui.max_rect().translate(Vec2::new(0.0, (1.0 - eased) * 9.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    ui.multiply_opacity(eased);
                    self.ui_header(ui);
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::symmetric(28, 12)),
            )
            .show(root, |ui| {
                // The page itself appears at once; its cards pop in one after
                // another (visuals::card_show). Animating the cards instead of
                // the whole page keeps the motion legible and the layout still.
                let elapsed = self.entered.elapsed().as_secs_f32();
                let entrance = if self.cfg.reduced_motion || !self.active {
                    None
                } else {
                    Some(elapsed)
                };
                let page_t = entrance
                    .map(|t| motion::ease_out_cubic((t / 0.26).min(1.0)))
                    .unwrap_or(1.0);
                let rect = ui.available_rect_before_wrap().translate(Vec2::new(
                    0.0,
                    (1.0 - page_t) * 8.0,
                ));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    ui.multiply_opacity(page_t);
                    visuals::begin_page_entrance(&ctx, entrance);
                    match self.page {
                        Page::Play => self.ui_play(ui),
                        Page::Versions => self.ui_versions(ui),
                        Page::Mods => self.ui_java_mods(ui),
                        Page::Servers => self.ui_servers(ui),
                        Page::SaturnMods => self.ui_native_mods(ui),
                        Page::Settings => self.ui_settings(ui),
                        Page::Profiles => self.ui_profiles_page(ui),
                    }
                    // Modals and the dock paint after the page and must
                    // not join its stagger.
                    visuals::begin_page_entrance(&ctx, None);
                });
                let ambient = self.cfg.ambient_motion && !self.cfg.reduced_motion;
                let entering = elapsed < visuals::PAGE_ENTER_TIME;
                if self.active && !self.cfg.reduced_motion && (entering || ambient) {
                    ctx.request_repaint_after(Duration::from_millis(if entering {
                        16
                    } else {
                        40
                    }));
                }
            });
        self.ui_profiles(&ctx);
        self.ui_hud_editor(&ctx);
        self.ui_mod_versions(&ctx);
        self.ui_mod_target_picker(&ctx);
        self.ui_update_popup(&ctx);
        self.ui_notices(&ctx);
        self.ui_saturn_client_module_manager(&ctx);
        self.ui_log(&ctx);
        self.ui_server_create(&ctx);
        servers_ui::ui_server_confirm(self, &ctx);
        // Root-Ui opacity never reached the child panels, so the reveal and
        // close fades are painted as a veil over the window instead.
        let veil = close_eased.max(1.0 - reveal);
        if veil > 0.0 {
            let rect = root.max_rect();
            let painter = egui::Painter::new(ctx.clone(), root.layer_id(), rect);
            painter.rect_filled(rect, 0.0, BACKGROUND.gamma_multiply(veil));
        }
        if intro > 0.0 {
            self.paint_intro(root, boot_elapsed, intro);
        }
    }
}

fn moon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory(BRAND).ok()?.to_rgba8();
    let mut rgba = image.as_raw().clone();
    // The icon ships on a black rounded tile. Keep the crescent and its soft
    // edges as alpha, so the update banner has a moon without a black plate.
    for pixel in rgba.chunks_exact_mut(4) {
        let luminance = (0.2126 * f32::from(pixel[0])
            + 0.7152 * f32::from(pixel[1])
            + 0.0722 * f32::from(pixel[2]))
            / 255.0;
        let alpha = ((luminance - 0.08) / 0.30).clamp(0.0, 1.0);
        let alpha = alpha * alpha * (3.0 - 2.0 * alpha);
        pixel[3] = (f32::from(pixel[3]) * alpha).round() as u8;
    }
    let size = [image.width() as usize, image.height() as usize];
    Some(ctx.load_texture(
        "saturn-moon",
        egui::ColorImage::from_rgba_unmultiplied(size, &rgba),
        egui::TextureOptions::LINEAR,
    ))
}

fn display_path(path: Option<&Path>) -> String {
    path.map(|path| path.display().to_string())
        .unwrap_or_default()
}

fn optional_path(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    (!value.is_empty()).then(|| PathBuf::from(value))
}

fn same_path(left: &Path, right: &Path) -> bool {
    if cfg!(windows) {
        left.to_string_lossy()
            .replace('\\', "/")
            .eq_ignore_ascii_case(&right.to_string_lossy().replace('\\', "/"))
    } else {
        left == right
    }
}

fn discord_url(value: &str) -> Result<String, String> {
    let url = reqwest::Url::parse(value.trim())
        .map_err(|_| "Enter a full HTTPS Discord invite URL.".to_string())?;
    let valid_host = url.host_str().is_some_and(|host| {
        host == "discord.gg" || (host == "discord.com" && url.path().starts_with("/invite/"))
    });
    if url.scheme() != "https"
        || !valid_host
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path().trim_matches('/').is_empty()
    {
        return Err("Use an HTTPS invite on discord.gg or discord.com/invite/.".into());
    }
    Ok(url.to_string())
}

fn load_edition_icons(ctx: &egui::Context) -> Vec<(Family, egui::TextureHandle)> {
    let icons: &[(Family, &str, &[u8])] = &[
        (
            Family::Fabric,
            "fabric",
            include_bytes!("../assets/fabric.png"),
        ),
        (
            Family::Forge,
            "forge",
            include_bytes!("../assets/forge.png"),
        ),
        (
            Family::Quilt,
            "quilt",
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../saturn/launcher/assets/logos/quilt.png"
            )),
        ),
        (
            Family::NeoForge,
            "neoforge",
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../saturn/launcher/assets/logos/neoforge.png"
            )),
        ),
    ];
    icons
        .iter()
        .filter_map(|(family, name, bytes)| {
            texture(ctx, name, bytes).map(|texture| (*family, texture))
        })
        .collect()
}

fn main() -> Result<(), eframe::Error> {
    // A previous self-update leaves the old binary beside the new one.
    if let Ok(exe) = std::env::current_exe() {
        saturn_launcher::update::cleanup_previous(&exe);
    }
    // "Playing Saturn" on Discord while the window is open and while a game it
    // started runs; the launcher owns the single presence for both.
    let presence_cfg = saturn_launcher::config::Config::load();
    if presence_cfg.discord_presence {
        // If Discord runs elevated, a normal launcher cannot write its pipe;
        // relaunch once at matching integrity before the window opens.
        saturn_launcher::discord_presence::ensure_integrity();
        saturn_launcher::discord_presence::set_app_id(&presence_cfg.discord_app_id);
        saturn_launcher::discord_presence::start();
    }
    let icon = image::load_from_memory(BRAND).ok().map(|image| {
        let image = image.to_rgba8();
        std::sync::Arc::new(egui::IconData {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        })
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1120.0, 760.0])
        .with_min_inner_size([920.0, 640.0])
        .with_title("Saturn Launcher");
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Saturn Launcher",
        options,
        Box::new(|cc| Ok(Box::new(Launcher::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_icon_is_a_silver_crescent_on_a_dark_transparent_tile() {
        let image = image::load_from_memory(BRAND)
            .expect("the launcher PNG must decode")
            .to_rgba8();
        assert_eq!(image.dimensions(), (512, 512));
        for (x, y) in [(0, 0), (511, 0), (0, 511), (511, 511)] {
            assert_eq!(image.get_pixel(x, y)[3], 0, "corners must stay transparent");
        }
        let background = image.get_pixel(256, 256);
        assert_eq!(background[3], 255);
        assert!(background.0[..3].iter().all(|channel| *channel < 16));

        let silver_pixels = image
            .pixels()
            .filter(|pixel| {
                let [red, green, blue, alpha] = pixel.0;
                alpha == 255
                    && (180..=220).contains(&red)
                    && red <= green
                    && green <= blue
                    && blue - red < 24
            })
            .count();
        assert!(silver_pixels > 10_000, "the silver crescent must remain visible");
    }

    #[test]
    fn windows_icon_contains_all_launcher_display_sizes() {
        let ico = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../SaturnLauncher/saturn.ico"
        ));
        assert_eq!(&ico[..4], &[0, 0, 1, 0], "must be a Windows icon");
        let count = usize::from(u16::from_le_bytes([ico[4], ico[5]]));
        let sizes = [16_u32, 20, 24, 32, 40, 48, 64, 128, 256];
        assert_eq!(count, sizes.len());
        let mut next_offset = 6 + 16 * count;
        for (index, expected_size) in sizes.into_iter().enumerate() {
            let entry = &ico[6 + index * 16..6 + (index + 1) * 16];
            let width = if entry[0] == 0 { 256 } else { u32::from(entry[0]) };
            let height = if entry[1] == 0 { 256 } else { u32::from(entry[1]) };
            assert_eq!((width, height), (expected_size, expected_size));
            assert_eq!(u16::from_le_bytes([entry[6], entry[7]]), 32);
            let length = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            assert_eq!(offset, next_offset, "icon entries must not overlap");
            next_offset = offset.checked_add(length).expect("valid icon length");
            let bytes = ico.get(offset..next_offset).expect("complete icon payload");
            if expected_size < 256 {
                // Small entries must be plain DIBs: PNG below 256px is outside
                // the ICO spec and GDI+/taskbar decoders show it as garbage.
                assert_eq!(u32::from_le_bytes(bytes[0..4].try_into().unwrap()), 40);
                assert_eq!(i32::from_le_bytes(bytes[4..8].try_into().unwrap()), expected_size as i32);
                assert_eq!(i32::from_le_bytes(bytes[8..12].try_into().unwrap()), expected_size as i32 * 2);
                assert_eq!(u16::from_le_bytes(bytes[14..16].try_into().unwrap()), 32);
            } else {
                assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
                let image = image::load_from_memory(bytes).expect("each icon size must decode");
                assert_eq!((image.width(), image.height()), (expected_size, expected_size));
            }
        }
        assert_eq!(next_offset, ico.len());
    }

    #[test]
    fn discord_links_reject_unrelated_hosts_and_protocols() {
        assert!(discord_url("https://example.invalid/invite/abc").is_err());
        assert!(discord_url("javascript:alert(1)").is_err());
        assert!(discord_url("https://discord.gg/").is_err());
    }

    #[test]
    fn profile_default_does_not_append_instances_twice() {
        let store = Store::with_root(PathBuf::from("test-home"));
        assert_eq!(
            store.instance("1.21.1", "default"),
            PathBuf::from("test-home/instances/1.21.1/default")
        );
    }
}
