//! The Servers page.
//!
//! Left column is the rack, right column is the selected machine. Everything
//! that touches the network or the disk is handed back to the caller as an
//! `Action`, so this file stays a pure painter and the launcher owns the work.

use super::*;
use saturn_launcher::hosting::{
    self, ServerKind, ServerRecord, ServerStore, backup, process, props, provision, tunnel,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Console,
    Settings,
    Mods,
    Version,
    Data,
}

impl Tab {
    const ALL: [Self; 5] = [
        Self::Console,
        Self::Settings,
        Self::Mods,
        Self::Version,
        Self::Data,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Console => "Console",
            Self::Settings => "Settings",
            Self::Mods => "Mods",
            Self::Version => "Version",
            Self::Data => "Data",
        }
    }
}

/// Width of the server rack column, card border and padding included.
const RACK_WIDTH: f32 = 268.0;

/// What the page wants done. Applied by `Launcher::apply_server_actions`.
#[allow(dead_code)]
pub(super) enum Action {
    Start(String),
    Stop,
    Restart(String),
    Install(String),
    Replace(String, ServerKind, String, String),
    SaveProps(String),
    Backup(String, backup::Scope),
    Restore(String, PathBuf),
    DeleteBackup(PathBuf),
    Open(PathBuf),
    Copy(String),
    OpenUrl(String),
    LookUpIp,
    Create,
    LoadCatalog(ServerKind, String),
    SearchMods,
    InstallMod(String),
    RemoveMod(String),
    ToggleMod(String, String, bool),
    SendConsole(String),
    AddWhitelist(String, String),
    StartTunnel,
    StopTunnel,
}

/// The new-server form. Kept apart from the record so a half-filled form never
/// looks like a server that exists.
pub(super) struct Draft {
    pub name: String,
    pub kind: ServerKind,
    pub game: String,
    pub loader: String,
    pub port: u16,
    pub memory: u32,
    pub threads: u32,
    pub online: bool,
    pub eula: bool,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: ServerKind::Vanilla,
            game: String::new(),
            loader: String::new(),
            port: 25565,
            memory: 4096,
            threads: 0,
            online: true,
            eula: false,
        }
    }
}

/// What the confirm sheet is asking about. Delete and reset are different
/// enough that sharing a scope would put a wipe behind a delete button.
pub(super) enum Confirm {
    Reset(String, backup::Scope),
    Delete(String),
    Restore(String, PathBuf),
    DeleteBackup(String, PathBuf),
}

impl Confirm {
    fn id(&self) -> &str {
        match self {
            Self::Reset(id, _) | Self::Delete(id) | Self::Restore(id, _) | Self::DeleteBackup(id, _) => id,
        }
    }
}

pub(super) struct ServersState {
    pub store: ServerStore,
    pub selected: Option<String>,
    pub tab: Tab,
    pub proc: Option<process::ServerProcess>,
    pub running_id: Option<String>,
    pub mod_query: String,
    pub mod_results: SearchResults,
    pub mod_search: Option<Job<(String, SearchResults)>>,
    pub mod_install: Option<Job<String>>,
    pub mods_here: Vec<InstalledMod>,
    pub console_input: String,
    pub console_cache: Vec<String>,
    pub console_rev: u64,
    pub props: Option<props::Properties>,
    pub props_dirty: bool,
    pub job: Option<Job<String>>,
    pub busy: Option<String>,
    pub create_open: bool,
    pub draft: Draft,
    pub games: Vec<String>,
    pub loaders: Vec<String>,
    pub catalog_job: Option<Job<(ServerKind, Vec<String>, Vec<String>)>>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub confirm: Option<Confirm>,
    pub icons: Vec<(ServerKind, egui::TextureHandle)>,
    pub follow: bool,
    pub show_snapshots: bool,
    pub measured: Option<u64>,
    pub exit_code: Option<i32>,
    /// The address the internet sees, fetched on demand.
    pub public_ip: Option<String>,
    pub public_job: Option<Job<String>>,
    pub whitelist_input: String,
    pub tunnel: Option<tunnel::Tunnel>,
    /// The agent download, when it has not been fetched yet.
    pub tunnel_job: Option<Job<std::path::PathBuf>>,
    /// When the rack was first painted, so rows can arrive in sequence.
    pub entered: std::time::Instant,
}

impl Drop for ServersState {
    fn drop(&mut self) {
        if let Some(mut tunnel) = self.tunnel.take() {
            tunnel.stop();
        }
    }
}

impl Default for ServersState {
    fn default() -> Self {
        Self {
            store: ServerStore::load(),
            selected: None,
            tab: Tab::default(),
            proc: None,
            running_id: None,
            mod_query: String::new(),
            mod_results: SearchResults::default(),
            mod_search: None,
            mod_install: None,
            mods_here: Vec::new(),
            console_input: String::new(),
            console_cache: Vec::new(),
            console_rev: 0,
            props: None,
            props_dirty: false,
            job: None,
            busy: None,
            create_open: false,
            draft: Draft::default(),
            games: Vec::new(),
            loaders: Vec::new(),
            catalog_job: None,
            error: None,
            notice: None,
            confirm: None,
            icons: Vec::new(),
            follow: true,
            show_snapshots: false,
            measured: None,
            exit_code: None,
            public_ip: None,
            public_job: None,
            whitelist_input: String::new(),
            tunnel: None,
            tunnel_job: None,
            entered: std::time::Instant::now(),
        }
    }
}

impl ServersState {
    pub fn icon(&self, kind: ServerKind) -> Option<&egui::TextureHandle> {
        self.icons
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, handle)| handle)
    }

    pub fn record(&self, id: &str) -> Option<&ServerRecord> {
        self.store.get(id)
    }

    pub fn selected_record(&self) -> Option<&ServerRecord> {
        self.selected.as_deref().and_then(|id| self.store.get(id))
    }

    pub fn is_running(&self, id: &str) -> bool {
        self.running_id.as_deref() == Some(id) && self.proc.is_some()
    }
}

pub(super) fn load_icons(ctx: &egui::Context) -> Vec<(ServerKind, egui::TextureHandle)> {
    let sources: &[(ServerKind, &str, &[u8])] = &[
        (ServerKind::Vanilla, "server-vanilla", include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/vanilla.png"))),
        (ServerKind::Fabric, "server-fabric", include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fabric.png"))),
        (ServerKind::Forge, "server-forge", include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/forge.png"))),
        (ServerKind::NeoForge, "server-neoforge", include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/neoforge.png"))),
        (ServerKind::Pumpkin, "server-pumpkin", include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/pumpkin.png"))),
    ];
    sources
        .iter()
        .filter_map(|(kind, name, bytes)| texture(ctx, name, bytes).map(|handle| (*kind, handle)))
        .collect()
}

impl Launcher {
    /// Runs every frame, whatever page is open: a server does not stop because
    /// the user looked at the mods list.
    pub(super) fn poll_servers(&mut self) {
        let code = match self.servers.proc.as_mut() {
            Some(proc) => proc.poll(),
            None => None,
        };
        if let Some(code) = code {
            self.servers.exit_code = Some(code);
            let id = self.servers.running_id.take();
            if let Some(proc) = self.servers.proc.take() {
                self.servers.console_cache = proc.snapshot();
            }
            if let Some(id) = id {
                let name = self
                    .servers
                    .record(&id)
                    .map(|r| r.name.clone())
                    .unwrap_or_else(|| id.clone());
                if code == 0 {
                    self.servers.notice = Some(format!("{name} stopped."));
                } else {
                    self.servers.error =
                        Some(format!("{name} exited with code {code}. Check the console."));
                }
            }
        }
        self.drain_server_messages();
    }

    /// Server events belong in the launcher's one notice channel, not a second
    /// banner the user has to learn.
    fn drain_server_messages(&mut self) {
        if let Some(error) = self.servers.error.take() {
            self.fail(error);
        }
        if let Some(note) = self.servers.notice.take() {
            self.message(note, false);
        }
    }

    pub(super) fn ui_servers(&mut self, ui: &mut egui::Ui) {
        if self.servers.icons.is_empty() {
            self.servers.icons = load_icons(ui.ctx());
        }
        self.poll_server_jobs();

        let mut actions: Vec<Action> = Vec::new();
        let empty_rack = self.servers.store.servers.is_empty();
        {
            let st = &mut self.servers;
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, "New server", st.job.is_none()).clicked() {
                        actions.push(Action::Create);
                    }
                });
            });
            ui.add_space(10.0);

            // A long install stays visible on the page, not just in the dock,
            // so you can read it while looking at the server it belongs to.
            if let Some(progress) = st
                .job
                .as_ref()
                .map(Job::snapshot)
                .or_else(|| st.mod_install.as_ref().map(Job::snapshot))
            {
                progress_panel(ui, &progress);
                ui.add_space(10.0);
            }

            if empty_rack {
                empty(
                    ui,
                    "No servers yet",
                    "Choose a runtime. Saturn installs it.",
                    Icon::Server,
                );
            } else {
                if st.selected.is_none() {
                    st.selected = st.store.servers.first().map(|r| r.id.clone());
                }

                let avail_w = ui.available_width();
                let rack_w = if avail_w < 700.0 {
                    (avail_w * 0.36).clamp(190.0, 240.0)
                } else {
                    RACK_WIDTH
                };
                let rack_height = ui.available_height().max(160.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(rack_w, rack_height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_max_width(rack_w);
                            let servers = st.store.servers.clone();
                            let running_count = servers
                                .iter()
                                .filter(|record| st.is_running(&record.id))
                                .count();
                            let selected_id = st.selected.clone();
                            card_show(ui, |ui| {
                                    let inner = rack_w - 36.0;
                                    ui.set_width(inner);
                                    ui.set_height(rack_height - 36.0);
                                    ui.horizontal(|ui| {
                                        eyebrow(ui, "SERVERS");
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let label = if running_count > 0 {
                                                    format!("{running_count} up")
                                                } else {
                                                    format!("{}", servers.len())
                                                };
                                                ui.label(
                                                    egui::RichText::new(label)
                                                        .size(10.0)
                                                        .color(if running_count > 0 {
                                                            GOOD
                                                        } else {
                                                            FAINT
                                                        }),
                                                );
                                            },
                                        );
                                    });
                                    ui.add_space(8.0);
                                    egui::ScrollArea::vertical()
                                        .id_salt("server-rack")
                                        .auto_shrink([false, false])
                                        .max_width(inner)
                                        .show(ui, |ui| {
                                            ui.set_max_width(inner);
                                            for (index, record) in servers.iter().enumerate() {
                                                let mut row_actions = Vec::new();
                                                scroll_reveal(
                                                    ui,
                                                    ("server", record.id.clone()),
                                                    index,
                                                    58.0,
                                                    |ui| {
                                                        server_row(
                                                            ui,
                                                            st,
                                                            record,
                                                            index,
                                                            &mut row_actions,
                                                        );
                                                    },
                                                );
                                                actions.extend(row_actions);
                                            }
                                        });
                                },
                            );
                            let _ = selected_id;
                        },
                    );
                    ui.add_space(14.0);
                    ui.vertical(|ui| detail(ui, st, &mut actions));
                });
            }
        }
        self.apply_server_actions(actions);
        self.drain_server_messages();
    }

    fn poll_server_jobs(&mut self) {
        if let Some(job) = self.servers.job.as_ref()
            && let Some(result) = job.poll()
        {
            self.servers.job = None;
            self.servers.busy = None;
            match result {
                Ok(message) => {
                    self.servers.notice = Some(message);
                    self.servers.store = ServerStore::load();
                }
                Err(error) => self.servers.error = Some(error),
            }
        }
        if let Some(job) = self.servers.catalog_job.as_ref()
            && let Some(result) = job.poll()
        {
            self.servers.catalog_job = None;
            match result {
                Ok((kind, games, loaders)) => {
                    if self.servers.draft.kind == kind {
                        if !games.is_empty() && self.servers.draft.game.is_empty() {
                            self.servers.draft.game = games[0].clone();
                        }
                        self.servers.games = games;
                        if !loaders.is_empty() {
                            self.servers.draft.loader = loaders[0].clone();
                            self.servers.loaders = loaders;
                        }
                    }
                }
                Err(error) => self.servers.error = Some(error),
            }
        }
        if let Some(job) = self.servers.mod_search.as_ref()
            && let Some(result) = job.poll()
        {
            self.servers.mod_search = None;
            match result {
                Ok((_query, results)) => self.servers.mod_results = results,
                Err(error) => self.servers.error = Some(error),
            }
        }
        if let Some(job) = self.servers.mod_install.as_ref()
            && let Some(result) = job.poll()
        {
            self.servers.mod_install = None;
            match result {
                Ok(message) => {
                    self.servers.notice = Some(message);
                    if let Some(id) = self.servers.selected.clone() {
                        self.servers.mods_here =
                            mod_browser::local_mods(&hosting::dir_of(&id));
                    }
                }
                Err(error) => self.servers.error = Some(error),
            }
        }
        if let Some(job) = self.servers.public_job.as_ref()
            && let Some(result) = job.poll()
        {
            self.servers.public_job = None;
            match result {
                Ok(ip) => self.servers.public_ip = Some(ip),
                Err(error) => self.servers.error = Some(error),
            }
        }
        if let Some(job) = self.servers.tunnel_job.as_ref()
            && let Some(result) = job.poll()
        {
            self.servers.tunnel_job = None;
            match result {
                Ok(path) => match tunnel::Tunnel::start(path) {
                    Ok(t) => self.servers.tunnel = Some(t),
                    Err(error) => self.servers.error = Some(error),
                },
                Err(error) => self.servers.error = Some(error),
            }
        }
        if let Some(t) = self.servers.tunnel.as_mut() {
            t.poll();
            if t.status == tunnel::Status::Failed {
                self.servers.tunnel = None;
                self.servers.error = Some(
                    "The playit agent kept stopping. Check your connection, then open the tunnel again."
                        .into(),
                );
            } else if t.status == tunnel::Status::Starting {
                // The address and claim link arrive a few seconds in; without
                // ambient motion nothing else would repaint to show them.
                self.ctx
                    .request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        if self.servers.tunnel_job.is_some() {
            self.ctx
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    fn apply_server_actions(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Create => {
                    self.servers.create_open = true;
                    self.servers.draft = Draft::default();
                    self.servers.draft.online = !self.cfg.offline;
                    self.servers.games.clear();
                    self.servers.loaders.clear();
                    self.start_catalog(ServerKind::Vanilla, String::new());
                }
                Action::LoadCatalog(kind, game) => self.start_catalog(kind, game),
                Action::Copy(text) => {
                    self.ctx.copy_text(text.clone());
                    self.servers.notice = Some(format!("Copied {text} to clipboard."));
                }
                Action::Open(path) => open_folder(&path),
                Action::OpenUrl(url) => {
                    let _ = open_url(&url);
                }
                Action::Start(id) => self.start_server(&id),
                Action::Stop => self.stop_server(),
                Action::Restart(id) => {
                    self.stop_server();
                    self.start_server(&id);
                }
                Action::SearchMods => self.search_server_mods(),
                Action::LookUpIp => {
                    if self.servers.public_job.is_none() {
                        self.servers.public_job = Some(Job::spawn(
                            self.wake.clone(),
                            "Finding your address",
                            |_| hosting::public_ip(),
                        ));
                    }
                }
                Action::InstallMod(project) => self.install_server_mod(&project),
                Action::RemoveMod(filename) => self.remove_server_mod(&filename),
                Action::Install(id) => self.install_server(&id, None),
                Action::Replace(id, kind, game, loader) => {
                    self.install_server(&id, Some((kind, game, loader)))
                }
                Action::SaveProps(id) => self.save_props(&id),
                Action::Backup(id, scope) => self.backup_server(&id, scope),
                Action::Restore(id, path) => self.restore_server(&id, path),
                Action::DeleteBackup(path) => {
                    let _ = backup::delete_archive(&path);
                    self.servers.notice = Some("Backup deleted.".into());
                    self.servers.measured = None;
                }
                Action::ToggleMod(id, filename, on) => self.toggle_server_mod(&id, &filename, on),
                Action::SendConsole(cmd) => {
                    if let Some(proc) = self.servers.proc.as_mut() {
                        let _ = proc.write_line(&cmd);
                    }
                }
                Action::AddWhitelist(id, username) => self.add_whitelist_player(&id, &username),
                Action::StartTunnel => {
                    if self.servers.tunnel.is_none() && self.servers.tunnel_job.is_none() {
                        // The download must not freeze the UI; when the agent
                        // is already on disk this job finishes immediately.
                        self.servers.tunnel_job = Some(Job::spawn(
                            self.wake.clone(),
                            "Preparing playit",
                            |_| tunnel::ensure_agent(),
                        ));
                    }
                }
                Action::StopTunnel => {
                    if let Some(mut t) = self.servers.tunnel.take() {
                        t.stop();
                    }
                    self.servers.notice = Some("Playit tunnel stopped.".into());
                }
            }
        }
    }

    pub(crate) fn start_catalog(&mut self, kind: ServerKind, game: String) {
        let snapshots = self.servers.show_snapshots;
        self.servers.catalog_job = Some(Job::spawn(
            self.wake.clone(),
            "Reading versions",
            move |_| {
                let games = provision::game_versions(kind, snapshots)?;
                let loaders = if kind.has_loader_version() {
                    let first = if game.is_empty() {
                        games.first().cloned().unwrap_or_default()
                    } else {
                        game
                    };
                    provision::loader_versions(kind, &first).unwrap_or_default()
                } else {
                    Vec::new()
                };
                Ok((kind, games, loaders))
            },
        ));
    }

    fn install_server(
        &mut self,
        id: &str,
        replace: Option<(ServerKind, String, String)>,
    ) {
        if self.servers.job.is_some() {
            return;
        }
        let Some(record) = self.servers.record(id).cloned() else { return };
        let mut record = record;
        if let Some((kind, game, loader)) = replace {
            record.kind = kind;
            record.game_version = game;
            record.loader_version = loader;
            record.java_major = hosting::java_requirement(&record.game_version);
            if let Some(slot) = self.servers.store.get_mut(id) {
                slot.kind = record.kind;
                slot.game_version = record.game_version.clone();
                slot.loader_version = record.loader_version.clone();
                slot.java_major = record.java_major;
            }
            let _ = self.servers.store.save();
        }
        self.servers.busy = Some(format!("Installing {}", record.name));
        self.servers.job = Some(Job::spawn(
            self.wake.clone(),
            format!("Installing {}", record.name),
            move |reporter| {
                // Java is checked before the runtime is fetched, so a missing
                // JDK fails in a second rather than after a gigabyte.
                {
                    let mut say = |text: String| reporter.update("Preparing", text, None);
                    if record.kind.is_java() {
                        say(format!("Checking for Java {}", record.java_major));
                        let dir = hosting::dir_of(&record.id);
                        if saturn_launcher::launch::find_java(&dir, Some(record.java_major)).is_none() {
                            return Err(format!(
                                "No Java {} found. Install a JDK {} or newer, then install again.",
                                record.java_major, record.java_major
                            ));
                        }
                    }
                }
                let mut on = |step: provision::Step| match step {
                    provision::Step::Say(text) => reporter.update("Installing", text, None),
                    provision::Step::Bytes(done, total) => {
                        let fraction = total
                            .filter(|t| *t > 0)
                            .map(|t| done as f32 / t as f32);
                        reporter.update(
                            "Downloading",
                            format!("{} / {}", jobs::bytes(done), total.map(jobs::bytes).unwrap_or_default()),
                            fraction,
                        );
                    }
                };
                provision::install(&record, &mut on)?;
                Ok(format!("{} is installed.", record.name))
            },
        ));
    }

    fn start_server(&mut self, id: &str) {
        if self.servers.proc.is_some() {
            self.servers.error = Some("A server is already running.".into());
            return;
        }
        let Some(mut record) = self.servers.record(id).cloned() else { return };
        // Sync required Java version for this game version
        let req = hosting::java_requirement(&record.game_version);
        if record.java_major < req {
            record.java_major = req;
            if let Some(slot) = self.servers.store.get_mut(&record.id) {
                slot.java_major = req;
                let _ = self.servers.store.save();
            }
        }
        let dir = hosting::dir_of(&record.id);
        if !hosting::looks_installed(&record) {
            self.servers.error = Some(format!(
                "{} is not installed.",
                record.name
            ));
            return;
        }
        if record.kind.is_java() && !props::eula_accepted(&dir) {
            self.servers.error = Some(
                "Accept the Minecraft EULA for this server before starting it.".into(),
            );
            return;
        }
        self.servers.console_cache.clear();
        self.servers.console_rev = 0;
        match process::ServerProcess::spawn(&record) {
            Ok(proc) => {
                self.servers.proc = Some(proc);
                self.servers.running_id = Some(record.id.clone());
                self.servers.exit_code = None;
                self.servers.tab = Tab::Console;
                if let Some(slot) = self.servers.store.get_mut(&record.id) {
                    slot.last_started = Some(hosting::now_secs());
                    let _ = self.servers.store.save();
                }
            }
            Err(error) => self.servers.error = Some(error),
        }
    }

    fn stop_server(&mut self) {
        if let Some(proc) = self.servers.proc.as_mut() {
            if let Err(error) = proc.stop(Duration::from_secs(30)) {
                self.servers.error = Some(error);
            }
        }
        self.servers.proc = None;
        if let Some(mut t) = self.servers.tunnel.take() {
            t.stop();
        }
        self.servers.running_id = None;
    }

    fn save_props(&mut self, id: &str) {
        let Some(props) = self.servers.props.as_ref() else { return };
        let path = props::path_for(&hosting::dir_of(id));
        match props.save(&path) {
            Ok(()) => {
                self.servers.props_dirty = false;
                self.servers.notice = Some("Server settings saved. Restart to apply.".into());
            }
            Err(error) => self.servers.error = Some(error),
        }
    }

    fn backup_server(&mut self, id: &str, scope: backup::Scope) {
        if self.servers.job.is_some() {
            return;
        }
        let Some(record) = self.servers.record(id).cloned() else { return };
        if self.servers.is_running(id) {
            self.servers.error =
                Some("Stop the server first.".into());
            return;
        }
        self.servers.busy = Some("Backing up".into());
        self.servers.job = Some(Job::spawn(self.wake.clone(), "Backing up", move |reporter| {
            let mut say = |text: String| reporter.update("Backing up", text, None);
            let path = backup::backup(&record, scope, &mut say)?;
            Ok(format!("Backup written to {}", path.display()))
        }));
    }

    fn wipe_server(&mut self, id: &str, scope: backup::Scope) {
        if self.servers.job.is_some() {
            return;
        }
        let Some(record) = self.servers.record(id).cloned() else { return };
        if self.servers.is_running(id) {
            self.servers.error = Some("Stop the server before deleting its data.".into());
            return;
        }
        self.servers.busy = Some("Backing up, then deleting".into());
        self.servers.job = Some(Job::spawn(
            self.wake.clone(),
            "Resetting data",
            move |reporter| {
                let mut say = |text: String| reporter.update("Resetting", text, None);
                backup::backup(&record, scope, &mut say)?;
                backup::wipe(&record, scope, &mut say)?;
                Ok(format!("{} was reset ({})", record.name, scope.label()))
            },
        ));
    }

    fn delete_server(&mut self, id: &str) {
        let Some(record) = self.servers.record(id).cloned() else { return };
        if self.servers.is_running(id) {
            self.stop_server();
        }
        let dir = hosting::dir_of(&record.id);
        // The folder holds worlds; move it to the recycle bin rather than
        // unlinking it, so a misclick is recoverable.
        if dir.is_dir() && !trash(&dir) {
            self.servers.error = Some(format!(
                "Could not move {} to the recycle bin. Nothing was deleted.",
                dir.display()
            ));
            return;
        }
        self.servers.store.servers.retain(|s| s.id != id);
        let _ = self.servers.store.save();
        if self.servers.selected.as_deref() == Some(id) {
            self.servers.selected = None;
        }
        self.servers.notice = Some(format!("{} removed.", record.name));
    }


    fn server_mod_query(&self, record: &ServerRecord) -> Option<SearchQuery> {
        let loader = match record.kind {
            ServerKind::Fabric => "fabric",
            ServerKind::Forge => "forge",
            ServerKind::NeoForge => "neoforge",
            _ => return None,
        };
        Some(SearchQuery {
            provider: Provider::Modrinth,
            query: self.servers.mod_query.trim().to_string(),
            game_version: record.game_version.clone(),
            loader: loader.to_string(),
            category: String::new(),
            offset: 0,
        })
    }

    fn search_server_mods(&mut self) {
        if self.servers.mod_search.is_some() {
            return;
        }
        let Some(record) = self.servers.selected_record().cloned() else { return };
        let Some(query) = self.server_mod_query(&record) else {
            self.servers.error =
                Some("This runtime takes no mods.".into());
            return;
        };
        let key = query.query.clone();
        self.servers.mod_search = Some(Job::spawn(self.wake.clone(), "Searching mods", move |_| {
            let results = mod_browser::search(&query)?;
            Ok((key, results))
        }));
    }

    fn install_server_mod(&mut self, project_id: &str) {
        if self.servers.mod_install.is_some() {
            return;
        }
        let Some(record) = self.servers.selected_record().cloned() else { return };
        let Some(query) = self.server_mod_query(&record) else { return };
        let Some(project) = self
            .servers
            .mod_results
            .projects
            .iter()
            .find(|project| project.id == project_id)
            .cloned()
        else {
            return;
        };
        let dir = hosting::dir_of(&record.id);
        let title = project.title.clone();
        self.servers.mod_install = Some(Job::spawn(
            self.wake.clone(),
            format!("Adding {title}"),
            move |reporter| {
                let mut on = |progress: mod_browser::ModProgress| {
                    let fraction = (progress.total > 0)
                        .then(|| progress.done as f32 / progress.total as f32);
                    reporter.update("Adding mod", progress.label, fraction);
                };
                let installed = mod_browser::install_project(&query, &project, &dir, &mut on)?;
                Ok(format!("{title}: {} file(s) added to the server.", installed.len()))
            },
        ));
    }

    fn remove_server_mod(&mut self, filename: &str) {
        let Some(id) = self.servers.selected.clone() else { return };
        let path = hosting::dir_of(&id).join("mods").join(filename);
        match std::fs::remove_file(&path) {
            Ok(()) => {
                self.servers.mods_here = mod_browser::local_mods(&hosting::dir_of(&id));
                self.servers.notice = Some(format!("{filename} removed."));
            }
            Err(error) => self.servers.error = Some(format!("could not remove {filename}: {error}")),
        }
    }

    fn toggle_server_mod(&mut self, id: &str, filename: &str, enable: bool) {
        let dir = hosting::dir_of(id);
        if let Err(error) = mod_browser::set_enabled(&dir, filename, enable) {
            self.servers.error = Some(error);
        } else {
            self.servers.mods_here = mod_browser::local_mods(&dir);
        }
    }

    fn restore_server(&mut self, id: &str, archive: PathBuf) {
        if self.servers.job.is_some() {
            return;
        }
        let Some(record) = self.servers.record(id).cloned() else { return };
        if self.servers.is_running(id) {
            self.servers.error = Some("Stop the server before restoring a backup.".into());
            return;
        }
        self.servers.busy = Some("Restoring backup".into());
        self.servers.job = Some(Job::spawn(self.wake.clone(), "Restoring backup", move |reporter| {
            let mut say = |text: String| reporter.update("Restoring", text, None);
            say("Writing safety snapshot first".into());
            let _ = backup::backup(&record, backup::Scope::Worlds, &mut |_| ());
            say("Unpacking archive files".into());
            backup::restore(&record, &archive, &mut say)?;
            Ok("Backup successfully restored.".into())
        }));
    }

    fn add_whitelist_player(&mut self, id: &str, username: &str) {
        let username = username.trim();
        if username.is_empty() { return; }
        if self.servers.is_running(id) {
            if let Some(proc) = self.servers.proc.as_mut() {
                let _ = proc.write_line(&format!("whitelist add {username}"));
                self.servers.notice = Some(format!("Executed 'whitelist add {username}'."));
            }
        } else {
            let dir = hosting::dir_of(id);
            let whitelist_file = dir.join("whitelist.json");
            let mut list: Vec<serde_json::Value> = std::fs::read_to_string(&whitelist_file)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default();
            if !list.iter().any(|v| v.get("name").and_then(|n| n.as_str()) == Some(username)) {
                let uuid = crate::auth::offline_uuid(username);
                list.push(serde_json::json!({
                    "uuid": uuid,
                    "name": username,
                }));
                if let Ok(json_text) = serde_json::to_string_pretty(&list) {
                    let _ = std::fs::write(&whitelist_file, json_text);
                    self.servers.notice = Some(format!("Added {username} to whitelist."));
                }
            } else {
                self.servers.notice = Some(format!("{username} is already on the whitelist."));
            }
        }
    }

    /// The create modal. Split out so the page body stays readable.
    pub(super) fn ui_server_create(&mut self, ctx: &egui::Context) {
        if !self.servers.create_open {
            return;
        }
        let mut open = true;
        let mut submitted = false;
        let mut actions: Vec<Action> = Vec::new();
        let screen_w = ctx.input(|i| i.raw.screen_rect).map(|r| r.width()).unwrap_or(1000.0);
        egui::Window::new("New server")
            .open(&mut open)
            .resizable(false)
            .default_width(500.0)
            .max_width((screen_w - 32.0).max(300.0))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                let st = &mut self.servers;
                eyebrow(ui, "NAME");
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut st.draft.name)
                        .hint_text("Saturday SMP")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(14.0);

                eyebrow(ui, "RUNTIME");
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for kind in ServerKind::ALL {
                        let selected = st.draft.kind == kind;
                        let response = egui::Frame::NONE
                            .fill(if selected { RAISED } else { Color32::TRANSPARENT })
                            .stroke(Stroke::new(1.0, if selected { ACCENT } else { BORDER }))
                            .corner_radius(7.0)
                            .inner_margin(egui::Margin::symmetric(9, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if let Some(handle) = st.icon(kind) {
                                        ui.add(
                                            egui::Image::new(handle)
                                                .fit_to_exact_size(Vec2::splat(16.0)),
                                        );
                                    }
                                    ui.label(
                                        egui::RichText::new(kind.label())
                                            .size(11.5)
                                            .color(if selected { SILVER } else { MUTED }),
                                    );
                                });
                            })
                            .response;
                        let response = ui.interact(
                            response.rect,
                            ui.scope_id().with(("kind-chip", kind.slug())),
                            egui::Sense::click(),
                        );
                        if response.clicked() && st.draft.kind != kind {
                            st.draft.kind = kind;
                            st.draft.game.clear();
                            st.draft.loader.clear();
                            st.games.clear();
                            st.loaders.clear();
                            actions.push(Action::LoadCatalog(kind, String::new()));
                        }
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(st.draft.kind.blurb())
                        .size(10.5)
                        .color(FAINT),
                );
                ui.add_space(14.0);

                let game_label = if st.draft.kind == ServerKind::Pumpkin {
                    "PUMPKIN BUILD"
                } else {
                    "GAME VERSION"
                };
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        eyebrow(ui, game_label);
                        ui.add_space(4.0);
                        let text = if st.draft.game.is_empty() {
                            "loading".to_string()
                        } else {
                            st.draft.game.clone()
                        };
                        egui::ComboBox::from_id_salt("draft-game")
                            .width(200.0)
                            .selected_text(text)
                            .show_ui(ui, |ui| {
                                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                                    for game in &st.games {
                                        if ui
                                            .selectable_label(&st.draft.game == game, game)
                                            .clicked()
                                            && &st.draft.game != game
                                        {
                                            st.draft.game = game.clone();
                                            st.draft.loader.clear();
                                            if st.draft.kind.has_loader_version() {
                                                actions.push(Action::LoadCatalog(
                                                    st.draft.kind,
                                                    game.clone(),
                                                ));
                                            }
                                        }
                                    }
                                });
                            });
                    });
                    if st.draft.kind.has_loader_version() {
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            eyebrow(ui, "LOADER");
                            ui.add_space(4.0);
                            let text = if st.draft.loader.is_empty() {
                                "loading".to_string()
                            } else {
                                st.draft.loader.clone()
                            };
                            egui::ComboBox::from_id_salt("draft-loader")
                                .width(160.0)
                                .selected_text(text)
                                .show_ui(ui, |ui| {
                                    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                                        for loader in &st.loaders {
                                            ui.selectable_value(
                                                &mut st.draft.loader,
                                                loader.clone(),
                                                loader,
                                            );
                                        }
                                    });
                                });
                        });
                    }
                });
                ui.add_space(14.0);

                eyebrow(ui, "MEMORY");
                ui.add_space(4.0);
                ui.add(
                    egui::Slider::new(&mut st.draft.memory, 1024..=16384)
                        .suffix(" MB")
                        .step_by(512.0),
                );
                ui.add_space(12.0);

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        eyebrow(ui, "PORT");
                        ui.add_space(4.0);
                        ui.add(egui::DragValue::new(&mut st.draft.port).range(1024..=65535));
                    });
                    if process::is_port_in_use(st.draft.port) {
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.add_space(14.0);
                            status_badge(ui, false, "IN USE");
                        });
                    }
                    ui.add_space(20.0);
                    ui.vertical(|ui| {
                        eyebrow(ui, "CPU THREADS");
                        ui.add_space(4.0);
                        ui.add(
                            egui::DragValue::new(&mut st.draft.threads)
                                .range(0..=64)
                                .custom_formatter(|n, _| {
                                    if n < 1.0 { "all".to_string() } else { format!("{n:.0}") }
                                }),
                        );
                    });
                });
                ui.add_space(14.0);

                let mut online = st.draft.online;
                ui.horizontal(|ui| {
                    toggle_switch(ui, &mut online);
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Verify player accounts")
                            .size(12.0)
                            .color(SILVER),
                    );
                });
                st.draft.online = online;
                ui.add_space(10.0);

                let mut eula = st.draft.eula;
                ui.checkbox(&mut eula, "I accept the Minecraft EULA");
                st.draft.eula = eula;
                ui.add_space(14.0);

                let port_busy = process::is_port_in_use(st.draft.port);
                let ready = !st.draft.name.trim().is_empty()
                    && !st.draft.game.is_empty()
                    && st.draft.eula
                    && (!st.draft.kind.has_loader_version() || !st.draft.loader.is_empty())
                    && !port_busy
                    && st.job.is_none();
                if primary(ui, "Create and install", ready).clicked() {
                    submitted = true;
                }
            });
        self.servers.create_open = open && !submitted;
        if submitted {
            self.commit_draft();
        }
        self.apply_server_actions(actions);
        self.drain_server_messages();
    }

    fn commit_draft(&mut self) {
        let draft = &self.servers.draft;
        let name = draft.name.trim().to_string();
        if name.is_empty() || draft.game.is_empty() {
            return;
        }
        let id = self.servers.store.next_id(&name, draft.kind);
        let record = ServerRecord {
            id: id.clone(),
            name: name.clone(),
            kind: draft.kind,
            game_version: draft.game.clone(),
            loader_version: draft.loader.clone(),
            port: draft.port,
            memory_mb: draft.memory,
            cpu_threads: draft.threads,
            java_major: hosting::java_requirement(&draft.game),
            created: hosting::now_secs(),
            last_started: None,
            extra_args: Vec::new(),
        };
        let dir = hosting::dir_of(&id);
        if let Err(error) = std::fs::create_dir_all(&dir) {
            self.servers.error = Some(format!("could not create {}: {error}", dir.display()));
            return;
        }
        if let Err(error) = props::Properties::fresh(record.port).save(&props::path_for(&dir)) {
            self.servers.error = Some(error);
            return;
        }
        if draft.online {
            // Default already true; explicit for the offline path below.
        } else {
            let path = props::path_for(&dir);
            let mut file = props::Properties::load(&path);
            file.set_bool("online-mode", false);
            file.set_bool("enforce-secure-profile", false);
            let _ = file.save(&path);
        }
        if draft.eula && record.kind.is_java() {
            let _ = props::write_eula(&dir);
        }
        self.servers.store.servers.push(record.clone());
        if let Err(error) = self.servers.store.save() {
            self.servers.error = Some(error);
            return;
        }
        self.servers.selected = Some(id.clone());
        self.servers.tab = Tab::Console;
        self.servers.draft = Draft::default();
        self.install_server(&id, None);
    }
}

/// Trim text to a pixel budget, with an ellipsis when it does not fit. The
/// rack rows are painted by hand, so nothing else will clip them for us.
fn fitted(ui: &egui::Ui, text: &str, font: &egui::FontId, max: f32) -> String {
    let measure = |s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if measure(text) <= max {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        probe.push('…');
        if measure(&probe) > max {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn masked_connectivity_button(ui: &mut egui::Ui, tag: &str, value: &str, active: bool) -> egui::Response {
    let tag_font = egui::FontId::proportional(10.5);
    let value_font = egui::FontId::monospace(11.0);
    let painter = ui.painter();
    let tag_galley = painter.layout_no_wrap(tag.to_owned(), tag_font, MUTED);
    let value_galley = painter.layout_no_wrap(value.to_owned(), value_font.clone(), SILVER);
    let mask_galley = painter.layout_no_wrap("•••.•••.•••".into(), value_font, FAINT);
    let text_w = tag_galley.size().x + 4.0 + value_galley.size().x.max(mask_galley.size().x);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(text_w + 22.0, 26.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("m"), response.hovered(), 0.12);
    let flash = motion::click_flash(&ctx, response.id.with("f"), response.clicked());
    let painter = ui.painter();
    let fill = if active {
        Color32::from_rgba_premultiplied(46, 125, 79, 45)
    } else {
        lerp_color(SURFACE, RAISED, hover)
    };
    painter.add(egui::epaint::RectShape::filled(rect, 6.0, fill));
    painter.add(egui::epaint::RectShape::stroke(
        rect,
        6.0,
        Stroke::new(1.0, if active { GOOD } else { lerp_color(BORDER, ACCENT, hover * 0.5) }),
        egui::StrokeKind::Inside,
    ));
    motion::flash(painter, rect, 6.0, flash);
    let x = rect.left() + 10.0;
    painter.galley(Pos2::new(x, rect.center().y - tag_galley.size().y / 2.0), tag_galley.clone(), if active { GOOD } else { MUTED });
    let value_x = x + tag_galley.size().x + 4.0;
    if response.hovered() {
        painter.galley(Pos2::new(value_x, rect.center().y - value_galley.size().y / 2.0), value_galley, SILVER);
    } else {
        painter.galley(Pos2::new(value_x, rect.center().y - mask_galley.size().y / 2.0), mask_galley, FAINT);
        // A soft veil over the smudged address keeps it from reading at a glance.
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(value_x, rect.center().y - 5.0),
                Pos2::new(value_x + value_galley.size().x.max(38.0), rect.center().y + 5.0),
            ),
            2.0,
            SURFACE.gamma_multiply(0.55),
        );
    }
    response
}

fn connectivity_button(ui: &mut egui::Ui, tag: &str, value: &str, active: bool) -> egui::Response {
    let bg = if active {
        Color32::from_rgba_premultiplied(46, 125, 79, 45)
    } else {
        SURFACE
    };
    let border = if active {
        Stroke::new(1.0, GOOD)
    } else {
        Stroke::new(1.0, BORDER)
    };

    let mut job = egui::text::LayoutJob::default();
    job.append(
        &format!("{tag} "),
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(10.5),
            color: if active { GOOD } else { MUTED },
            ..Default::default()
        },
    );
    job.append(
        value,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::monospace(11.0),
            color: SILVER,
            ..Default::default()
        },
    );

    ui.add(
        egui::Button::new(job)
            .fill(bg)
            .stroke(border)
            .corner_radius(6.0)
            .min_size(Vec2::new(0.0, 26.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One row in the rack: icon, name, runtime, and a state dot that is worth
/// reading at a glance.
fn server_row(
    ui: &mut egui::Ui,
    st: &mut ServersState,
    record: &ServerRecord,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let selected = st.selected.as_deref() == Some(record.id.as_str());
    let running = st.is_running(&record.id);
    let installed = hosting::looks_installed(record);
    let width = ui.available_width();
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(width, 62.0), egui::Sense::click());
    response = response.on_hover_cursor(egui::CursorIcon::PointingHand);

    let ctx = ui.ctx().clone();
    let hover = motion::spring(&ctx, response.id.with("hov"), response.hovered(), 0.16);
    let on = motion::spring(&ctx, response.id.with("sel"), selected, 0.24);

    // Rows arrive in sequence rather than all at once.
    let entry = if st.entered.elapsed().as_secs_f32() < 0.6 {
        let delay = index as f32 * 0.035;
        let t = ((st.entered.elapsed().as_secs_f32() - delay) / 0.26).clamp(0.0, 1.0);
        motion::ease_out_cubic(t)
    } else {
        1.0
    };

    // A row paints inside its own rect and nowhere else. Without this the name
    // and icon bleed into the detail pane beside the rack.
    let p = ui.painter().with_clip_rect(rect);
    let row = rect.shrink2(Vec2::new(0.0, 1.5)).translate(Vec2::new(0.0, (1.0 - entry) * 7.0));

    if entry < 1.0 {
        ctx.request_repaint();
    }

    if hover > 0.01 || on > 0.01 {
        motion::surface(&p, row, 9.0, hover * (1.0 - on), on);
    }

    // Selection rail: grows out of the centre rather than snapping in.
    if on > 0.01 {
        let bar = Rect::from_center_size(
            Pos2::new(row.left() + 2.0, row.center().y),
            Vec2::new(2.5, (row.height() - 18.0) * on),
        );
        p.add(eframe::egui::epaint::RectShape::filled(bar, 1.25, ACCENT));
    }

    let tile = Rect::from_min_size(row.min + Vec2::new(13.0, 15.0), Vec2::splat(32.0));
    motion::icon_tile(&p, tile, 8.0);
    match st.icon(record.kind) {
        Some(handle) => {
            p.image(
                handle.id(),
                tile.shrink(5.0),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            p.rect_filled(tile.shrink(5.0), 4.0, BORDER);
        }
    }

    let text_left = row.min.x + 55.0;
    let text_width = (row.right() - 34.0 - text_left).max(24.0);
    let name_font = egui::FontId::proportional(12.5);
    let meta_font = egui::FontId::proportional(10.0);
    p.text(
        Pos2::new(text_left, row.min.y + 15.0),
        egui::Align2::LEFT_TOP,
        fitted(ui, &record.name, &name_font, text_width),
        name_font,
        lerp_color(if selected { SILVER } else { MUTED }, SILVER, hover.max(on)),
    );
    p.text(
        Pos2::new(text_left, row.min.y + 33.0),
        egui::Align2::LEFT_TOP,
        fitted(
            ui,
            &format!("{} · :{}", record.title(), record.port),
            &meta_font,
            text_width,
        ),
        meta_font,
        FAINT,
    );

    let dot = if running {
        GOOD
    } else if installed {
        FAINT
    } else {
        WARN
    };
    motion::status_lamp(&ctx, &p, Pos2::new(row.right() - 16.0, row.center().y), dot, running);

    if response.clicked() {
        st.selected = Some(record.id.clone());
        st.props = Some(props::Properties::load(&props::path_for(&hosting::dir_of(&record.id))));
        st.props_dirty = false;
        st.measured = None;
    }
    response.context_menu(|ui| {
        if running {
            if ui.button("Stop server").clicked() {
                actions.push(Action::Stop);
                ui.close();
            }
        } else if installed {
            if ui.button("Start server").clicked() {
                actions.push(Action::Start(record.id.clone()));
                ui.close();
            }
        }
        if ui.button("Open folder").clicked() {
            actions.push(Action::Open(hosting::dir_of(&record.id)));
            ui.close();
        }
        if ui.button("Back up worlds").clicked() {
            actions.push(Action::Backup(record.id.clone(), backup::Scope::Worlds));
            ui.close();
        }
        ui.separator();
        if ui.button("Delete server").clicked() {
            st.confirm = Some(Confirm::Delete(record.id.clone()));
            ui.close();
        }
    });
}

fn detail(ui: &mut egui::Ui, st: &mut ServersState, actions: &mut Vec<Action>) {
    let Some(record) = st.selected_record().cloned() else {
        empty(ui, "Nothing selected", "Select a server.", Icon::Server);
        return;
    };
    let running = st.is_running(&record.id);
    let installed = hosting::looks_installed(&record);

    if st.public_ip.is_none() && st.public_job.is_none() {
        actions.push(Action::LookUpIp);
    }

    // Row 1: Identity & Action controls
    ui.horizontal(|ui| {
        let (mark, _) = ui.allocate_exact_size(Vec2::splat(46.0), egui::Sense::hover());
        motion::icon_tile(ui.painter(), mark, 11.0);
        if let Some(handle) = st.icon(record.kind) {
            ui.painter().image(
                handle.id(),
                mark.shrink(8.0),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&record.name).size(19.0).strong().color(SILVER));
                if running {
                    status_badge(ui, true, "ONLINE");
                } else if installed {
                    status_badge(ui, false, "STOPPED");
                } else {
                    status_badge(ui, false, "NOT INSTALLED");
                }
            });
            ui.label(egui::RichText::new(format!("{} · Port {}", record.title(), record.port)).size(11.0).color(MUTED));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if button(ui, "Folder").on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Open server folder in Explorer").clicked() {
                actions.push(Action::Open(hosting::dir_of(&record.id)));
            }
            if running {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Stop")
                                .size(12.0)
                                .strong()
                                .color(BACKGROUND),
                        )
                        .fill(BAD)
                        .stroke(Stroke::NONE)
                        .corner_radius(6.0)
                        .min_size(Vec2::new(76.0, 30.0)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    actions.push(Action::Stop);
                }
                if action_btn(ui, "Restart", false, true)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    actions.push(Action::Restart(record.id.clone()));
                }
            } else {
                let enabled = installed && st.job.is_none();
                if primary(ui, "Start Server", enabled)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    actions.push(Action::Start(record.id.clone()));
                }
            }
        });
    });
    ui.add_space(6.0);

    // Row 2: Connectivity bar (auto-wraps on smaller windows)
    ui.horizontal_wrapped(|ui| {
        let local_addr = if record.port == 25565 {
            "localhost".to_string()
        } else {
            format!("localhost:{}", record.port)
        };
        if connectivity_button(ui, "Local", &local_addr, false)
            .on_hover_text(format!("Connect from this PC: '{local_addr}'"))
            .clicked()
        {
            actions.push(Action::Copy(local_addr));
        }

        if let Some(ip) = &st.public_ip {
            let addr = if record.port == 25565 {
                ip.clone()
            } else {
                format!("{}:{}", ip, record.port)
            };
            if masked_connectivity_button(ui, "Public IP", &addr, false)
                .on_hover_text(format!("Hover to reveal, click to copy. Requires port {} to be forwarded for outside friends.", record.port))
                .clicked()
            {
                actions.push(Action::Copy(addr));
            }
        } else if st.public_job.is_some() {
            ui.label(egui::RichText::new("Resolving IP...").size(11.0).color(FAINT));
        }

        let tunnel_state = st.tunnel.as_ref().map(|t| t.status);
        let tunnel_on = tunnel_state.is_some();
        let tunnel_label = match tunnel_state {
            Some(tunnel::Status::Active) => "Active",
            Some(tunnel::Status::ClaimNeeded) => "Claim",
            Some(tunnel::Status::Starting) => "Starting…",
            Some(tunnel::Status::Failed) => "Open Tunnel",
            None if st.tunnel_job.is_some() => "Fetching…",
            None => "Open Tunnel",
        };
        if connectivity_button(ui, "Playit", tunnel_label, tunnel_on)
            .on_hover_text(match tunnel_state {
                Some(tunnel::Status::Active) => "Playit tunnel is running. Click to stop.",
                Some(tunnel::Status::ClaimNeeded) => {
                    "One-time setup: click to claim this agent in your browser, then the tunnel goes live."
                }
                Some(tunnel::Status::Starting) => "The playit agent is connecting…",
                _ => "Zero-config tunnel via playit.gg (works without router port forwarding)",
            })
            .clicked()
        {
            match tunnel_state {
                Some(tunnel::Status::ClaimNeeded) => {
                    if let Some(url) = st.tunnel.as_ref().and_then(|t| t.claim_url.clone()) {
                        actions.push(Action::OpenUrl(url));
                    }
                }
                Some(_) => actions.push(Action::StopTunnel),
                None => actions.push(Action::StartTunnel),
            }
        }
        if let Some(t) = st.tunnel.as_ref()
            && let Some(address) = t.address.clone()
        {
            let mismatch = running
                && t.local_port.is_some_and(|port| port != record.port);
            if connectivity_button(ui, "Tunnel", &address, true)
                .on_hover_text(if mismatch {
                    format!(
                        "Friends type '{address}'.\nHeads up: the tunnel forwards to port {}, but this server listens on {}. Edit the tunnel at playit.gg to match.",
                        t.local_port.unwrap_or(0),
                        record.port
                    )
                } else {
                    format!("Friends type '{address}' to join through playit.gg.")
                })
                .clicked()
            {
                actions.push(Action::Copy(address));
            }
        }
    });
    ui.add_space(6.0);

    ui.horizontal_wrapped(|ui| {
        for tab in Tab::ALL {
            if pill_tab(ui, tab.label(), st.tab == tab).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                st.tab = tab;
                if tab == Tab::Settings {
                    st.props = Some(props::Properties::load(&props::path_for(&hosting::dir_of(&record.id))));
                    st.props_dirty = false;
                }
                if tab == Tab::Mods {
                    st.mods_here = mod_browser::local_mods(&hosting::dir_of(&record.id));
                }
            }
        }
    });
    ui.add_space(8.0);

    match st.tab {
        Tab::Console => console_tab(ui, st, &record, running),
        Tab::Settings => {
            egui::ScrollArea::vertical()
                .id_salt("server-settings")
                .auto_shrink([false, false])
                .show(ui, |ui| settings_tab(ui, st, &record, actions));
        }
        Tab::Mods => {
            egui::ScrollArea::vertical()
                .id_salt("server-mods")
                .auto_shrink([false, false])
                .show(ui, |ui| mods_tab(ui, st, &record, actions));
        }
        Tab::Version => {
            egui::ScrollArea::vertical()
                .id_salt("server-version")
                .auto_shrink([false, false])
                .show(ui, |ui| version_tab(ui, st, &record, actions));
        }
        Tab::Data => {
            egui::ScrollArea::vertical()
                .id_salt("server-data")
                .auto_shrink([false, false])
                .show(ui, |ui| data_tab(ui, st, &record, actions));
        }
    }
}

/// One line of state plus a thin bar. Used for anything that streams bytes, so
/// a download always has a visible numerator and denominator.
fn progress_panel(ui: &mut egui::Ui, progress: &Snapshot) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(&progress.title).size(11.0).color(ACCENT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(fraction) = progress.fraction {
                ui.label(
                    egui::RichText::new(format!("{:.0}%", fraction * 100.0))
                        .size(10.0)
                        .color(MUTED),
                );
            }
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&progress.detail).size(10.0).color(FAINT),
                )
                .truncate(),
            );
        });
    });
    let (bar, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 3.0),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(bar, 1.5, BORDER);
    if let Some(fraction) = progress.fraction {
        ui.painter().rect_filled(
            Rect::from_min_size(bar.min, Vec2::new(bar.width() * fraction.clamp(0.0, 1.0), 3.0)),
            1.5,
            ACCENT,
        );
    }
}

fn console_tab(ui: &mut egui::Ui, st: &mut ServersState, _record: &ServerRecord, running: bool) {
    if let Some(proc) = st.proc.as_ref() {
        let rev = proc.revision();
        if rev != st.console_rev || st.console_cache.is_empty() {
            st.console_rev = rev;
            st.console_cache = proc.snapshot();
        }
    }

    let height = (ui.available_height() - 44.0).max(180.0);
    card_show(ui, |ui| {
        ui.set_min_height(height);
        ui.horizontal(|ui| {
            let state = st
                .proc
                .as_ref()
                .map(|p| p.state)
                .unwrap_or(process::State::Stopped);
            status_badge(ui, running, state.label());
            if let Some(proc) = st.proc.as_ref() {
                let secs = proc.uptime().as_secs();
                ui.label(
                    egui::RichText::new(format!(
                        "uptime {}h {:02}m   pid {}",
                        secs / 3600,
                        (secs % 3600) / 60,
                        proc.pid
                    ))
                    .size(10.5)
                    .color(MUTED),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.checkbox(&mut st.follow, "Auto-scroll");
                if ui.small_button("Clear").clicked() {
                    st.console_cache.clear();
                }
            });
        });
        ui.add_space(6.0);
        if st.console_cache.is_empty() {
            if running {
                ui.label(
                    egui::RichText::new("Waiting for server output...")
                        .size(11.5)
                        .color(FAINT),
                );
            }
        } else {
            egui::ScrollArea::vertical()
                .id_salt("server-console")
                .stick_to_bottom(st.follow)
                .max_height(height - 36.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for line in &st.console_cache {
                        let color = if line.contains("ERROR") || line.contains("Exception") || line.contains("FATAL") {
                            BAD
                        } else if line.contains("WARN") {
                            WARN
                        } else if line.contains("joined the game") || line.contains("left the game") {
                            GOOD
                        } else if line.contains("Done (") || line.contains("Server started") {
                            ACCENT
                        } else {
                            MUTED
                        };
                        ui.label(egui::RichText::new(line).size(10.5).monospace().color(color));
                    }
                });
        }
    });
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        let enabled = running;
        let response = ui.add_enabled(
            enabled,
            egui::TextEdit::singleline(&mut st.console_input)
                .hint_text(if running { "Type a command..." } else { "Server stopped" })
                .desired_width((ui.available_width() - 80.0).max(120.0)),
        );
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (action_btn(ui, "Send", true, enabled).clicked() || enter) && !st.console_input.trim().is_empty() {
            if let Some(proc) = st.proc.as_mut() {
                let _ = proc.write_line(st.console_input.trim());
            }
            st.console_input.clear();
        }
    });
}

fn settings_tab(ui: &mut egui::Ui, st: &mut ServersState, record: &ServerRecord, actions: &mut Vec<Action>) {
    if st.props.is_none() {
        st.props = Some(props::Properties::load(&props::path_for(&hosting::dir_of(&record.id))));
    }
    let running = st.is_running(&record.id);
    let Some(props) = st.props.as_mut() else { return };

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("server.properties")
                .size(11.0)
                .color(FAINT),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if primary(ui, "Save", st.props_dirty).clicked() {
                actions.push(Action::SaveProps(record.id.clone()));
            }
            if button(ui, "Open folder").clicked() {
                actions.push(Action::Open(hosting::dir_of(&record.id)));
            }
        });
    });
    if running {
        ui.label(
            egui::RichText::new("Applies on restart.")
                .size(10.5)
                .color(WARN),
        );
    }
    ui.add_space(8.0);

    let before = props.render();
    section(ui, "ACCESS & SECURITY", |ui| {
        setting(ui, "Verify accounts", "Require official Minecraft authentication.", |ui| {
            let mut value = props.bool_of("online-mode", true);
            if toggle_switch(ui, &mut value).changed() {
                props.set_bool("online-mode", value);
                if !value {
                    props.set_bool("enforce-secure-profile", false);
                }
            }
        });

        setting(ui, "Whitelist only", "Only listed player names may join.", |ui| {
            let mut value = props.bool_of("white-list", false);
            if toggle_switch(ui, &mut value).changed() {
                props.set_bool("white-list", value);
            }
        });
        if props.bool_of("white-list", false) {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut st.whitelist_input)
                        .hint_text("Player username")
                        .desired_width(140.0),
                );
                if button(ui, "Add player").clicked() && !st.whitelist_input.trim().is_empty() {
                    actions.push(Action::AddWhitelist(record.id.clone(), st.whitelist_input.trim().to_string()));
                    st.whitelist_input.clear();
                }
            });
            ui.add_space(4.0);
        }

        setting(ui, "Enforce secure profile", "Cryptographic chat signing.", |ui| {
            let mut value = props.bool_of("enforce-secure-profile", true);
            if toggle_switch(ui, &mut value).changed() {
                props.set_bool("enforce-secure-profile", value);
            }
        });

        setting(ui, "Remote console (RCON)", "Allows remote management.", |ui| {
            let mut value = props.bool_of("enable-rcon", false);
            if toggle_switch(ui, &mut value).changed() {
                props.set_bool("enable-rcon", value);
            }
        });
        if props.bool_of("enable-rcon", false) {
            setting(ui, "RCON password", "Remote console password.", |ui| {
                let mut pw = props.get("rcon.password").unwrap_or("").to_string();
                if ui.add(egui::TextEdit::singleline(&mut pw).password(true).desired_width(180.0)).changed() {
                    props.set("rcon.password", pw);
                }
            });
        }

        setting(ui, "Max players", "Slots the server allows.", |ui| {
            let mut value = props.number_of("max-players", 20);
            if ui.add(egui::DragValue::new(&mut value).range(1..=1000)).changed() {
                props.set_number("max-players", value);
            }
        });

        setting(ui, "Message of the day", "Shown in the server list.", |ui| {
            let mut value = props.get("motd").unwrap_or("A Minecraft Server").to_string();
            if ui
                .add(egui::TextEdit::singleline(&mut value).desired_width(260.0))
                .changed()
            {
                props.set("motd", value);
            }
        });
    });

    section(ui, "PERFORMANCE", |ui| {
        setting(ui, "View distance", "Chunks sent to clients. Biggest cost.", |ui| {
            let mut value = props.number_of("view-distance", 10);
            if ui.add(egui::Slider::new(&mut value, 2..=32)).changed() {
                props.set_number("view-distance", value);
            }
        });
        setting(ui, "Simulation distance", "Chunks that keep ticking.", |ui| {
            let mut value = props.number_of("simulation-distance", 10);
            if ui.add(egui::Slider::new(&mut value, 2..=32)).changed() {
                props.set_number("simulation-distance", value);
            }
        });
        setting(ui, "Compression threshold", "Bytes before packets compress. -1 disables.", |ui| {
            let mut value = props.number_of("network-compression-threshold", 256);
            if ui.add(egui::DragValue::new(&mut value).range(-1..=65_536)).changed() {
                props.set_number("network-compression-threshold", value);
            }
        });
        setting(ui, "Max tick time", "Watchdog limit in ms.", |ui| {
            let mut value = props.number_of("max-tick-time", 60_000);
            if ui.add(egui::DragValue::new(&mut value).range(-1..=600_000)).changed() {
                props.set_number("max-tick-time", value);
            }
        });
    });

    section(ui, "WORLD", |ui| {
        setting(ui, "Difficulty", "Peaceful to hard.", |ui| {
            let current = props.get("difficulty").unwrap_or("normal").to_string();
            egui::ComboBox::from_id_salt("prop-difficulty")
                .selected_text(current.clone())
                .show_ui(ui, |ui| {
                    for option in ["peaceful", "easy", "normal", "hard"] {
                        if ui.selectable_label(current == option, option).clicked() {
                            props.set("difficulty", option);
                        }
                    }
                });
        });
        setting(ui, "Gamemode", "Starting mode for new players.", |ui| {
            let current = props.get("gamemode").unwrap_or("survival").to_string();
            egui::ComboBox::from_id_salt("prop-gamemode")
                .selected_text(current.clone())
                .show_ui(ui, |ui| {
                    for option in ["survival", "creative", "adventure", "spectator"] {
                        if ui.selectable_label(current == option, option).clicked() {
                            props.set("gamemode", option);
                        }
                    }
                });
        });
        setting(ui, "PvP", "Players damage each other.", |ui| {
            let mut value = props.bool_of("pvp", true);
            if toggle_switch(ui, &mut value).changed() {
                props.set_bool("pvp", value);
            }
        });
        setting(ui, "Allow flight", "Stops kicks for flying players.", |ui| {
            let mut value = props.bool_of("allow-flight", false);
            if toggle_switch(ui, &mut value).changed() {
                props.set_bool("allow-flight", value);
            }
        });
        setting(ui, "Spawn protection", "Radius where only ops build.", |ui| {
            let mut value = props.number_of("spawn-protection", 16);
            if ui.add(egui::DragValue::new(&mut value).range(0..=1000)).changed() {
                props.set_number("spawn-protection", value);
            }
        });
    });

    section(ui, "RESOURCES", |ui| {
        if let Some(slot) = st.store.get_mut(&record.id) {
            let mut memory = slot.memory_mb;
            let mut threads = slot.cpu_threads;
            let mut changed = false;
            setting(ui, "Memory ceiling", "Heap limit.", |ui| {
                if ui
                    .add(egui::Slider::new(&mut memory, 1024..=32768).suffix(" MB").step_by(512.0))
                    .changed()
                {
                    changed = true;
                }
            });
            setting(ui, "CPU threads", "Zero uses every core.", |ui| {
                if ui
                    .add(egui::DragValue::new(&mut threads).range(0..=64).custom_formatter(|n, _| {
                        if n < 1.0 { "all".to_string() } else { format!("{n:.0}") }
                    }))
                    .changed()
                {
                    changed = true;
                }
            });
            if changed {
                slot.memory_mb = memory;
                slot.cpu_threads = threads;
                let _ = st.store.save();
            }
        }
        ui.label(
            egui::RichText::new("Applies on restart.")
                .size(10.5)
                .color(FAINT),
        );
    });

    if props.render() != before {
        st.props_dirty = true;
    }
}

fn version_tab(ui: &mut egui::Ui, st: &mut ServersState, record: &ServerRecord, actions: &mut Vec<Action>) {
    let installed = hosting::looks_installed(record);
    card_show(ui, |ui| {
        ui.horizontal(|ui| {
            if let Some(handle) = st.icon(record.kind) {
                ui.add(egui::Image::new(handle).fit_to_exact_size(Vec2::splat(22.0)));
            }
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(record.kind.label()).size(12.5).color(SILVER));
                ui.label(
                    egui::RichText::new(if installed {
                        format!("{} installed", record.title())
                    } else {
                        "not installed".to_string()
                    })
                    .size(10.5)
                    .color(if installed { GOOD } else { WARN }),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let enabled = st.job.is_none() && !st.is_running(&record.id);
                if button(ui, "Reinstall").on_hover_text("Re-download the runtime, keeping the world").clicked()
                    && enabled
                {
                    actions.push(Action::Install(record.id.clone()));
                }
                if button(ui, "Open folder").clicked() {
                    actions.push(Action::Open(hosting::dir_of(&record.id)));
                }
            });
        });
    });
    ui.add_space(10.0);

    section(ui, "REPLACE RUNTIME", |ui| {
        ui.label(
            egui::RichText::new(
                "Keeps the world, mods and settings.",
            )
            .size(11.0)
            .color(MUTED),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for kind in ServerKind::ALL {
                if segmented_chip(ui, kind.label(), record.kind == kind, None).clicked()
                    && record.kind != kind
                {
                    actions.push(Action::LoadCatalog(kind, String::new()));
                    st.draft.kind = kind;
                    st.draft.game.clear();
                    st.draft.loader.clear();
                    st.games.clear();
                    st.loaders.clear();
                    st.create_open = false;
                }
            }
        });
        ui.add_space(6.0);
        if st.draft.kind == record.kind && !st.games.is_empty() {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("replace-game")
                    .width(180.0)
                    .selected_text(if st.draft.game.is_empty() {
                        record.game_version.clone()
                    } else {
                        st.draft.game.clone()
                    })
                    .show_ui(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            for game in &st.games {
                                if ui
                                    .selectable_label(&st.draft.game == game, game)
                                    .clicked()
                                {
                                    st.draft.game = game.clone();
                                    st.draft.loader.clear();
                                    if kind_needs_loader(record.kind) {
                                        actions.push(Action::LoadCatalog(record.kind, game.clone()));
                                    }
                                }
                            }
                        });
                    });
                if kind_needs_loader(record.kind) && !st.loaders.is_empty() {
                    egui::ComboBox::from_id_salt("replace-loader")
                        .width(150.0)
                        .selected_text(if st.draft.loader.is_empty() {
                            record.loader_version.clone()
                        } else {
                            st.draft.loader.clone()
                        })
                        .show_ui(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                for loader in &st.loaders {
                                    ui.selectable_value(&mut st.draft.loader, loader.clone(), loader);
                                }
                            });
                        });
                }
                let ready = !st.draft.game.is_empty()
                    && (!kind_needs_loader(record.kind) || !st.draft.loader.is_empty())
                    && st.job.is_none()
                    && !st.is_running(&record.id);
                if primary(ui, "Apply", ready).clicked() {
                    actions.push(Action::Replace(
                        record.id.clone(),
                        record.kind,
                        st.draft.game.clone(),
                        st.draft.loader.clone(),
                    ));
                }
            });
        } else if st.draft.kind != record.kind {
            ui.label(
                egui::RichText::new("Pick a version to switch runtimes.")
                    .size(10.5)
                    .color(FAINT),
            );
        }
    });

    ui.add_space(10.0);
    section(ui, "FILES", |ui| {
        setting(ui, "Mods", "Jars in the mods folder load on the next start.", |ui| {
            if button(ui, "Open mods").clicked() {
                let dir = hosting::dir_of(&record.id).join("mods");
                let _ = std::fs::create_dir_all(&dir);
                actions.push(Action::Open(dir));
            }
        });
        setting(ui, "Runtime folder", "Everything this server owns lives here.", |ui| {
            ui.label(
                egui::RichText::new(hosting::dir_of(&record.id).display().to_string())
                    .size(10.0)
                    .monospace()
                    .color(FAINT),
            );
        });
    });
}


fn mods_tab(ui: &mut egui::Ui, st: &mut ServersState, record: &ServerRecord, actions: &mut Vec<Action>) {
    let supported = matches!(
        record.kind,
        ServerKind::Fabric | ServerKind::Forge | ServerKind::NeoForge
    );
    if !supported {
        card_show(ui, |ui| {
            ui.label(
                egui::RichText::new(if record.kind == ServerKind::Pumpkin {
                    "Pumpkin does not load these mods."
                } else {
                    "Vanilla has no mod loader."
                })
                .size(11.5)
                .color(MUTED),
            );
            if button(ui, "Open mods folder").clicked() {
                let dir = hosting::dir_of(&record.id).join("mods");
                let _ = std::fs::create_dir_all(&dir);
                actions.push(Action::Open(dir));
            }
        });
        return;
    }

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut st.mod_query)
                .hint_text("sodium, lithium, create…")
                .desired_width((ui.available_width() - 190.0).max(160.0)),
        );
        if button(ui, "Search").clicked() {
            actions.push(Action::SearchMods);
        }
        if button(ui, "Open folder").clicked() {
            let dir = hosting::dir_of(&record.id).join("mods");
            let _ = std::fs::create_dir_all(&dir);
            actions.push(Action::Open(dir));
        }
    });
    ui.label(
        egui::RichText::new(format!(
            "{} {} only.",
            record.kind.label(),
            record.game_version
        ))
        .size(10.0)
        .color(FAINT),
    );
    ui.add_space(8.0);

    if !st.mod_results.projects.is_empty() {
        section(ui, "RESULTS", |ui| {
            for project in st.mod_results.projects.iter().take(8) {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&project.title).size(12.0).color(SILVER));
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · {} downloads",
                                if project.author.is_empty() {
                                    "unknown"
                                } else {
                                    &project.author
                                },
                                project.downloads
                            ))
                            .size(10.0)
                            .color(FAINT),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_btn(ui, "Add", false, st.mod_install.is_none()).clicked() {
                            actions.push(Action::InstallMod(project.id.clone()));
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
        ui.add_space(8.0);
    }

    section(ui, "ON THIS SERVER", |ui| {
        if st.mods_here.is_empty() {
            ui.label(
                egui::RichText::new("No jars installed yet.")
                    .size(11.0)
                    .color(FAINT),
            );
        }
        for installed in st.mods_here.clone() {
            ui.horizontal(|ui| {
                let mut on = installed.enabled;
                if toggle_switch(ui, &mut on).changed() {
                    actions.push(Action::ToggleMod(record.id.clone(), installed.filename.clone(), on));
                }
                status_badge(ui, installed.enabled, if installed.enabled { "ACTIVE" } else { "OFF" });
                ui.label(
                    egui::RichText::new(&installed.filename)
                        .size(11.0)
                        .monospace()
                        .color(if installed.enabled { SILVER } else { FAINT }),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if action_btn(ui, "Remove", false, true).clicked() {
                        actions.push(Action::RemoveMod(installed.filename.clone()));
                    }
                });
            });
            ui.add_space(4.0);
        }
    });
}

fn kind_needs_loader(kind: ServerKind) -> bool {
    kind.has_loader_version()
}

fn data_tab(ui: &mut egui::Ui, st: &mut ServersState, record: &ServerRecord, actions: &mut Vec<Action>) {
    let dir = hosting::dir_of(&record.id);
    if st.measured.is_none() {
        st.measured = Some(backup::size_of(&dir));
    }
    let size = st.measured.unwrap_or(0);
    let archives = backup::archives(record);

    card_show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                eyebrow(ui, "ON DISK");
                ui.label(
                    egui::RichText::new(backup::human_size(size))
                        .size(16.0)
                        .color(SILVER),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, "Open folder").clicked() {
                    actions.push(Action::Open(dir.clone()));
                }
                if button(ui, "Recalculate").clicked() {
                    st.measured = None;
                }
            });
        });
    });
    ui.add_space(10.0);

    section(ui, "BACKUPS & RESTORE", |ui| {
        if archives.is_empty() {
            ui.label(
                egui::RichText::new("No backups created yet.")
                    .size(11.0)
                    .color(FAINT),
            );
        } else {
            for (path, bytes) in archives.iter().take(8) {
                let p = path.clone();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(
                            path.file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default(),
                        )
                        .size(11.0)
                        .monospace()
                        .color(MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_btn(ui, "Delete", false, true).clicked() {
                            st.confirm = Some(Confirm::DeleteBackup(record.id.clone(), p.clone()));
                        }
                        if action_btn(ui, "Restore", true, !st.is_running(&record.id)).clicked() {
                            st.confirm = Some(Confirm::Restore(record.id.clone(), p.clone()));
                        }
                        ui.label(
                            egui::RichText::new(backup::human_size(*bytes))
                                .size(10.0)
                                .color(FAINT),
                        );
                    });
                });
                ui.add_space(3.0);
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, "Back up worlds").clicked() {
                actions.push(Action::Backup(record.id.clone(), backup::Scope::Worlds));
            }
            if button(ui, "Back up everything").clicked() {
                actions.push(Action::Backup(record.id.clone(), backup::Scope::Everything));
            }
        });
    });

    ui.add_space(10.0);
    section(ui, "RESET", |ui| {
        ui.label(
            egui::RichText::new("A zip backup is automatically created before wiping.")
                .size(10.5)
                .color(FAINT),
        );
        ui.add_space(6.0);
        for scope in [backup::Scope::Worlds, backup::Scope::Everything] {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(scope.label()).size(12.0).color(SILVER));
                    ui.label(
                        egui::RichText::new(scope.blurb())
                            .size(10.5)
                            .color(FAINT),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if action_btn(ui, "Reset", false, !st.is_running(&record.id)).clicked() {
                        st.confirm = Some(Confirm::Reset(record.id.clone(), scope));
                    }
                });
            });
            ui.add_space(8.0);
        }
    });

    ui.add_space(10.0);
    section(ui, "REMOVE", |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Moves the entire server to the Windows Recycle Bin.")
                    .size(10.5)
                    .color(FAINT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_btn(ui, "Delete server", false, true).clicked() {
                    st.confirm = Some(Confirm::Delete(record.id.clone()));
                    st.notice = None;
                }
            });
        });
    });
}

/// The confirm sheet. Nothing destructive happens without passing through it.
pub(super) fn ui_server_confirm(launcher: &mut Launcher, ctx: &egui::Context) {
    let Some(confirm) = launcher.servers.confirm.take() else { return };
    let id = confirm.id().to_string();
    let Some(record) = launcher.servers.record(&id).cloned() else { return };
    let mut open = true;
    let mut go = false;
    let mut cancel = false;
    let title = match &confirm {
        Confirm::Delete(_) => "Delete server",
        Confirm::Reset(_, _) => "Reset data",
        Confirm::Restore(_, _) => "Restore backup",
        Confirm::DeleteBackup(_, _) => "Delete backup",
    };
    egui::Window::new(title)
        .open(&mut open)
        .resizable(false)
        .default_width(440.0)
        .show(ctx, |ui| {
            match &confirm {
                Confirm::Delete(_) => {
                    ui.label(
                        egui::RichText::new(&record.name).size(13.0).color(SILVER),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("The folder and everything in it go to the recycle bin.")
                            .size(11.0)
                            .color(MUTED),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Restorable from the bin until you empty it.")
                            .size(10.5)
                            .color(GOOD),
                    );
                }
                Confirm::Reset(_, scope) => {
                    ui.label(
                        egui::RichText::new(format!("{} · {}", record.name, scope.label()))
                            .size(13.0)
                            .color(SILVER),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(scope.blurb())
                            .size(11.0)
                            .color(MUTED),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("A zip backup is written first.")
                            .size(10.5)
                            .color(GOOD),
                    );
                }
                Confirm::Restore(_, archive) => {
                    let fname = archive
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    ui.label(egui::RichText::new(format!("Restore {}", fname)).size(13.0).color(SILVER));
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Restores world files from this backup. Saturn will take a safety snapshot of your current state first.")
                            .size(11.0)
                            .color(MUTED),
                    );
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Safe & fully reversible.").size(10.5).color(GOOD));
                }
                Confirm::DeleteBackup(_, archive) => {
                    let fname = archive
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    ui.label(egui::RichText::new(format!("Delete {}", fname)).size(13.0).color(SILVER));
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Permanently removes this zip archive from disk.")
                            .size(11.0)
                            .color(WARN),
                    );
                }
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let (label, is_danger) = match &confirm {
                    Confirm::Delete(_) => ("Delete", true),
                    Confirm::Reset(_, _) => ("Back up and continue", false),
                    Confirm::Restore(_, _) => ("Restore Backup", false),
                    Confirm::DeleteBackup(_, _) => ("Delete", true),
                };
                if is_danger {
                    if ui.add(egui::Button::new(egui::RichText::new(label).size(12.0).strong().color(BACKGROUND))
                        .fill(BAD)
                        .corner_radius(6.0)).clicked() {
                        go = true;
                    }
                } else {
                    if action_btn(ui, label, true, true).clicked() {
                        go = true;
                    }
                }
                if button(ui, "Cancel").clicked() {
                    cancel = true;
                }
            });
        });
    if go {
        match confirm {
            Confirm::Delete(_) => launcher.confirm_delete(&id),
            Confirm::Reset(_, scope) => launcher.confirm_wipe(&id, scope),
            Confirm::Restore(id, path) => launcher.restore_server(&id, path),
            Confirm::DeleteBackup(_, path) => {
                let _ = backup::delete_archive(&path);
                launcher.servers.notice = Some("Backup deleted.".into());
                launcher.servers.measured = None;
            }
        }
    } else if cancel || !open {
        launcher.servers.confirm = None;
    } else {
        launcher.servers.confirm = Some(confirm);
    }
}

impl Launcher {
    fn confirm_wipe(&mut self, id: &str, scope: backup::Scope) {
        self.wipe_server(id, scope);
    }

    fn confirm_delete(&mut self, id: &str) {
        self.delete_server(id);
    }
}

/// `std::fs` has no recycle bin, and deleting a world folder outright is not
/// something a launcher should be able to do by accident.
fn trash(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        let script = format!(
            "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory('{}', 'OnlyErrorDialogs', 'SendToRecycleBin')",
            path.display().to_string().replace('\'', "''")
        );
        hosting::silent("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        std::fs::remove_dir_all(path).is_ok()
    }
}

fn open_url(url: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        hosting::silent("cmd")
            .args(["/c", "start", "", url])
            .spawn()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open").arg(url).spawn()?;
        Ok(())
    }
}

/// Reveal a folder in Explorer. The launcher's own `open_folder` lives in the
/// pages module and is not visible here.
fn open_folder(dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}