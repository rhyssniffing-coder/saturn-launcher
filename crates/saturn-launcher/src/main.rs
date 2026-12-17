//! `saturn` — Saturn Launcher on the command line. Reads its saved settings, picks
//! an engine and starts the game. With no arguments it plays: that is the
//! double-click path behind the desktop icon.
//!
//!   saturn                              play using launcher.json
//!   saturn versions                     what is downloaded, with its state
//!   saturn available [text]             what could be downloaded, from the cache
//!   saturn install <version>            download and verify one version
//!   saturn instance list|create|use|delete
//!   saturn config show|set|detect|path|reset
//!   saturn doctor <version> | check [host:port] | plan | uuid <name>

use saturn_launcher::{
    Engine, MinecraftDir, auth, catalog, config::Config, saturn_addons, install, installed,
    instances, launch, loaders, migrate, native, server, store::Store,
};
use std::path::PathBuf;
use std::time::Duration;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // No arguments means "play", so the desktop icon does the right thing.
    if args.is_empty() {
        args.push("play".to_string());
    }
    let mut cfg = Config::load();
    // Everything except the settings editor launches a profile, so it starts
    // from that profile's own settings; `config` edits the machine's file and
    // must not see a profile's overrides mixed into it.
    if args[0] != "config" {
        if let Some(dir) = cfg.instance.clone() {
            cfg = Config::for_instance(&dir);
        }
    }

    // The store is opened before anything else because the first run has to file
    // away what an older layout left behind, and every path below reads better
    // after that than before it.
    let mut store = Store::open();
    if args[0] != "config" && args[0] != "quiet" {
        let report = migrate::run(&mut store, MinecraftDir::detect().as_ref());
        for line in report.lines() {
            eprintln!("migrate: {line}");
        }
        // A flat instance path in the settings is the one thing that must be
        // fixed after the move, or the next start reads a folder that is gone.
        if !report.moved.is_empty() {
            if let Some(old) = Config::load().instance.clone() {
                if let Some(found) = migrate::repoint_current_instance(&store, &old) {
                    let _ = Config::set_current_instance(&found);
                    cfg.instance = Some(found);
                }
            }
        }
    }

    match args[0].as_str() {
        "config" => return cmd_config(&mut cfg, &args[1..]),
        "uuid" => {
            let name = args.get(1).cloned().unwrap_or_else(|| cfg.username.clone());
            println!("{}", auth::offline_uuid(&name));
            return;
        }
        // Instance management reads and writes the launcher's own folders, not a
        // game directory, so it runs before we resolve `.minecraft`.
        "instance" => return cmd_instance(&mut cfg, &store, &args[1..]),
        "versions" => return cmd_versions(&store, args.iter().any(|a| a == "--all")),
        "available" => return cmd_available(&store, args.get(1).map(|s| s.as_str())),
        _ => {}
    }

    let mc = store_view(&cfg, &store);
    if args[0] == "install" {
        let id = args.get(1).cloned().unwrap_or_else(|| cfg.version.clone());
        return cmd_install(&store, &cfg, &id, args.iter().any(|a| a == "--dry-run"));
    }

    match args[0].as_str() {
        "list" => cmd_list(&mc),
        "doctor" => {
            let id = args.get(1).cloned().unwrap_or_else(|| cfg.version.clone());
            cmd_doctor(&mc, &id, cfg.resources.as_deref());
        }
        "check" => cmd_check(&mut cfg, &args[1..]),
        "play" => cmd_play(&mc, &mut cfg, &args[1..]),
        "plan" => cmd_plan(&mc, &mut cfg, &args[1..]),
        other => {
            eprintln!("Unknown command: {other}");
            usage();
        }
    }
}

fn usage() {
    println!("saturn <command>                   no command plays with the saved settings");
    println!("  versions [--all]              downloaded versions and their state");
    println!("  available [text] [--fetch]    what could be downloaded, filtered");
    println!("  install <version> [--dry-run]  download profile, jar, libraries, assets");
    println!("  doctor <version>              resolve a version and report what is missing");
    println!("  check [host:port]             status ping, no login");
    println!(
        "  play [--user N] [--version V] [--server host:port] [--engine auto|java|native] [-- --game-args]"
    );
    println!("  plan <same flags>             print the command line, do not start the game");
    println!("  instance list                 the play profiles under the store");
    println!("  instance create <name> [version]  new profile, its own saves and content");
    println!("  instance use <name>           make a profile current");
    println!("  instance delete <name>        remove a profile folder");
    println!("  config show|path|reset        the saved settings");
    println!(
        "  config set <key> <value>      one of: username offline token engine version server"
    );
    println!(
        "                                memory width height fullscreen gamedir client resources"
    );
    println!("                                instance jvmargs engineargs");
    println!("  config detect                 find the native engine and its prepared files");
    println!("  uuid <name>                   offline UUID for a username");
}

/// Where versions are read and written: the store, unless the settings name a
/// game folder of their own, which is how a second drive stays usable.
fn store_view(cfg: &Config, store: &Store) -> MinecraftDir {
    match cfg.game_dir.clone().filter(|d| !d.as_os_str().is_empty()) {
        Some(dir) => MinecraftDir::new(dir),
        None => store.minecraft(),
    }
}

/// The downloaded half of the version list: what is on disk, grouped by game so
/// a loader profile sits under the Minecraft it runs on rather than beside it as
/// a fourth competing line.
fn cmd_versions(store: &Store, show_all: bool) {
    let rows = installed::list(store);
    if rows.is_empty() {
        println!("Nothing downloaded yet. Try: saturn available, then saturn install <version>.");
        println!("Store: {}", store.versions().display());
        return;
    }
    // Group by the game each profile runs on, so a loader sits with its
    // Minecraft instead of competing with it as another row.
    let mut by_game: Vec<(String, Vec<&installed::Installed>)> = Vec::new();
    for row in &rows {
        match by_game
            .iter_mut()
            .find(|(game, _)| *game == row.game_version)
        {
            Some((_, group)) => group.push(row),
            None => by_game.push((row.game_version.clone(), vec![row])),
        }
    }
    let ready_before = rows
        .iter()
        .filter(|r| r.state() == installed::State::Ready)
        .count();
    if !show_all {
        by_game.retain(|(_, rows)| rows.iter().any(|r| r.state() == installed::State::Ready));
    }
    let listed: usize = by_game.iter().map(|(_, group)| group.len()).sum();
    for (game, mut group) in by_game {
        group.sort_by_key(|r| (!r.resolved, r.loader.label().to_string()));
        println!("\n{game}");
        for row in group {
            let mark = match row.state() {
                installed::State::Ready => "ready",
                installed::State::Incomplete => "partly installed",
                installed::State::Missing => "not installed",
                installed::State::Broken => "broken",
            };
            let name = if row.id == game {
                "vanilla"
            } else {
                row.loader.label()
            };
            println!(
                "  {:<34} {:<12} {:>5}M {:>3} instance(s)  {mark}",
                row.id, name, row.size_mb, row.instances
            );
            if let Some(problem) = &row.problem {
                println!("      {problem}");
            }
        }
    }
    if listed < rows.len() {
        println!(
            "\n{listed} of {} shown — the rest are incomplete. Use --all.",
            rows.len()
        );
    } else {
        println!(
            "\n{listed} version packages, {ready_before} ready to launch. Store: {}",
            store.versions().display()
        );
    }
}

/// The downloadable half: Mojang's list plus every loader's, from the cache or
/// freshly fetched.
fn cmd_available(store: &Store, filter: Option<&str>) {
    let force = std::env::args().any(|a| a == "--fetch");
    let catalog = catalog::load_or_fetch(store, force);
    if catalog.offers.is_empty() {
        println!(
            "No catalog. Check your connection, or the cache at {}.",
            catalog::Catalog::cache_path(store).display()
        );
        return;
    }
    let age = catalog.age_secs();
    println!(
        "{} offers, cached {} — {}",
        catalog.offers.len(),
        store.catalog().display(),
        if age < 3600 {
            format!("{} min old", age / 60)
        } else {
            format!("{} h old", age / 3600)
        }
    );
    for note in &catalog.errors {
        println!("  source problem: {note}");
    }
    let needle = filter.unwrap_or("");
    let mut shown = 0usize;
    let mut last_game = String::new();
    for offer in &catalog.offers {
        if !needle.is_empty()
            && !offer.id.to_lowercase().contains(&needle.to_lowercase())
            && !offer
                .game_version
                .to_lowercase()
                .contains(&needle.to_lowercase())
        {
            continue;
        }
        // Only releases and snapshots by default: an unfiltered dump of every
        // alpha since 2010 is not a menu.
        if !matches!(
            offer.kind,
            catalog::OfferKind::Minecraft(catalog::Channel::Release | catalog::Channel::Snapshot)
                | catalog::OfferKind::LoaderBuild(_)
        ) {
            continue;
        }
        if offer.game_version != last_game {
            println!("\n{}", offer.game_version);
            last_game = offer.game_version.clone();
        }
        println!(
            "  {:<16} {:<34} {}",
            offer.kind.label(),
            offer.id,
            offer.subtitle()
        );
        shown += 1;
        if shown >= 80 {
            println!(
                "\n… {} more. Narrow it: saturn available 1.21",
                catalog.offers.len() - shown
            );
            break;
        }
    }
}

fn cmd_list(mc: &MinecraftDir) {
    let versions = saturn_launcher::scan(mc);
    if versions.is_empty() {
        println!("No versions found in {}", mc.root.display());
        return;
    }
    println!(
        "{:<28} {:<8} {:<6} {:<8} STATUS",
        "VERSION", "LOADER", "JAVA", "LIBS"
    );
    for v in versions {
        let status = if v.ready {
            "ready".to_string()
        } else {
            format!("{} missing", v.missing_count)
        };
        println!(
            "{:<28} {:<8} {:<6} {:<8} {}",
            v.id,
            v.loader,
            v.java_major
                .map(|m| m.to_string())
                .unwrap_or_else(|| "?".into()),
            v.library_count,
            status
        );
    }
}

fn cmd_doctor(mc: &MinecraftDir, id: &str, prepared: Option<&std::path::Path>) {
    if id.is_empty() {
        eprintln!("doctor needs a version id");
        return;
    }
    match mc.resolve(id) {
        Ok(v) => {
            println!("version     {}", v.id);
            println!("main class  {}", v.main_class);
            println!("java major  {:?}", v.java_major);
            println!("libraries   {}", v.libraries.len());
            println!("classpath   {} entries", v.classpath.len());
            println!("natives     {} jars", v.natives.len());
            println!("assets      {}", v.asset_index_id);
            if v.missing.is_empty() {
                println!("status      ready");
            } else {
                println!("status      {} missing:", v.missing.len());
                for m in v.missing.iter().take(20) {
                    println!("  - {m}");
                }
            }
            match launch::find_java(&mc.root, v.java_major) {
                Some(j) => println!("java        {}", j.display()),
                None => println!("java        NONE FOUND (needs major {:?})", v.java_major),
            }
        }
        Err(e) => eprintln!("{e}"),
    }
    // The install-path answer: not just what the class is missing, but whether the
    // version is owned, prepared and launchable — and which gaps are licensed.
    let r = install::readiness(mc, id, prepared);
    let prepared_desc = match r.prepared_path.as_ref() {
        Some(p) if r.prepared => p.display().to_string(),
        _ => "no".to_string(),
    };
    println!("prepared    {prepared_desc}");
    println!("readiness   {}", install::summarize(&r));
    if !r.java_ready {
        println!("next        saturn install {id}");
    }
}

/// The "not installed yet" entry point. Accepts a vanilla id or any catalog
/// offer id, so `saturn install fabric-loader-0.16.9-1.21.1` installs the loader
/// rather than looking for a Mojang manifest entry that never existed.
fn cmd_install(store: &Store, cfg: &Config, id: &str, dry_run: bool) {
    let mc = store_view(cfg, store);
    if id.is_empty() {
        eprintln!("install needs a version id: saturn install <version>");
        eprintln!("       see what there is with: saturn available");
        return;
    }
    if dry_run {
        match install::install(&mc, id, true) {
            Ok(plan) => println!(
                "\n[dry run] {} would need {} plus {} of assets. Loader offers are not sized here — \
                 run the install to see their plan.",
                plan.version,
                install::human(plan.download_bytes()),
                install::human(plan.asset_objects_bytes),
            ),
            Err(e) => eprintln!("could not describe {id}: {e}"),
        }
        return;
    }

    // A catalog hit goes through the loader path; a bare Mojang id goes straight
    // to the manifest. Trying the manifest first would 404 for every loader and
    // print a network error where the answer was one cache read away.
    let catalog = catalog::load_or_fetch(store, false);
    let offer = catalog.find(id).cloned();
    let result: Result<String, String> = if let Some(offer) =
        offer.as_ref().filter(|o| o.is_loader())
    {
        println!("installing {}", loaders::describe(offer));
        install_loader(&mc, offer)
    } else if install::profile_url_for(id).is_ok() {
        install_version(&mc, id)
    } else {
        // Nothing in the catalog and nothing in Mojang's list: say which of the
        // two were checked, rather than reporting a manifest miss for an id that
        // was never a manifest entry.
        Err(format!(
            "{id} is neither a Minecraft version nor a loader offer in the catalog.\n  try: saturn available {}   (or saturn available --fetch to refresh)",
            id.split('-').next().unwrap_or("")
        ))
    };
    println!();

    match result {
        Ok(id) => {
            let r = install::readiness(&mc, &id, None);
            println!("installed {id}.");
            println!("{}", install::summarize(&r));
            if r.java_ready {
                println!("launch      saturn play --version {id}");
            } else if r.needs_download {
                println!(
                    "next        run it again — an interrupted install picks up where it stopped."
                );
            }
        }
        Err(e) => eprintln!("install failed: {e}"),
    }
}

/// The CLI's one-line progress reporter, shared by both install paths.
fn cli_progress() -> impl FnMut(&install::Progress) {
    |p: &install::Progress| {
        if p.total > 0 {
            print!(
                "\r  {:<24} {:>5}/{} {:>10}",
                p.stage.label(),
                p.done,
                p.total,
                install::human(p.bytes_done)
            );
        } else {
            print!("\r  {:<24}", p.stage.label());
        }
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }
}

/// Install one Mojang version and hand back the id now on disk.
fn install_version(mc: &MinecraftDir, id: &str) -> Result<String, String> {
    install::install_with(mc, id, false, &mut cli_progress())
        .map(|plan| plan.version)
        .map_err(|e| e.to_string())
}

/// Install a loader offer: its profile, its parent version, its own libraries.
fn install_loader(mc: &MinecraftDir, offer: &catalog::Offer) -> Result<String, String> {
    loaders::install(mc, offer, &mut cli_progress()).map_err(|e| e.to_string())
}

/// `saturn instance list|create|use|delete|copy|rename <name> [version]` —
/// always through the store, so a profile is filed under the version it runs.
fn cmd_instance(cfg: &mut Config, store: &Store, args: &[String]) {
    let verb = args.first().map(|s| s.as_str()).unwrap_or("list");
    let default_version = cfg.version.clone();
    match verb {
        "list" => {
            let list = instances::list_all(store);
            if list.is_empty() {
                println!("No instances under {}.", store.instances().display());
                return;
            }
            let current = cfg.instance.clone();
            let mut last_version = String::new();
            for i in &list {
                if i.version != last_version {
                    println!("\n{}", i.version);
                    last_version = i.version.clone();
                }
                let mark = current.as_ref().map(|c| c == &i.path).unwrap_or(false);
                println!(
                    "  {:<22} {:>5}M {:>7} {:>10}{}  {}",
                    i.name,
                    i.size_mb,
                    format!("{}w {}m", i.worlds(), i.mods()),
                    instances::age_label(i.last_played),
                    if mark { "  <- current" } else { "" },
                    i.subtitle()
                );
            }
        }
        "create" => {
            let Some(name) = args.get(1) else {
                eprintln!("usage: saturn instance create <name> [version]");
                return;
            };
            let version = args
                .get(2)
                .cloned()
                .unwrap_or_else(|| default_version.clone());
            match instances::create(store, &version, name) {
                Ok(dir) => {
                    // Seed a profile that only pins the version, so every other
                    // setting keeps inheriting from the machine defaults.
                    let mut binding = instances::read_binding(&dir);
                    let mut cfg = Config::for_instance(&dir);
                    cfg.version = version.clone();
                    cfg.instance = Some(dir.clone());
                    if binding.loader.is_empty() {
                        binding.loader =
                            saturn_launcher::version::Loader::Vanilla.label().to_string();
                    }
                    let _ = instances::write_binding(&dir, &binding);
                    match cfg.save_profile_for(&dir) {
                        Ok(p) => println!(
                            "created {} (version {version} → {})",
                            dir.display(),
                            p.file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default()
                        ),
                        Err(e) => eprintln!("created but could not write profile: {e}"),
                    }
                }
                Err(e) => eprintln!("{e}"),
            }
        }
        "use" => {
            let Some(name) = args.get(1) else {
                eprintln!("usage: saturn instance use <name> [version]");
                return;
            };
            let version = args
                .get(2)
                .cloned()
                .unwrap_or_else(|| default_version.clone());
            let dir = store.instance(&version, &saturn_launcher::store::sanitize(name.trim()));
            let dir = if dir.is_dir() {
                dir
            } else {
                find_by_name(store, name.trim()).unwrap_or(dir)
            };
            if !dir.is_dir() {
                eprintln!(
                    "no instance {name} — create it first: saturn instance create {name} {version}"
                );
                return;
            }
            match Config::set_current_instance(&dir) {
                Ok(()) => {
                    cfg.instance = Some(dir.clone());
                    println!("current instance: {}", dir.display());
                }
                Err(e) => eprintln!("{e}"),
            }
        }
        "delete" => {
            let Some(name) = args.get(1) else {
                eprintln!("usage: saturn instance delete <name> [version]");
                return;
            };
            let version = args.get(2).cloned().unwrap_or_else(|| {
                find_by_name(store, name.trim())
                    .and_then(|dir| Some(instances::read_binding(&dir).version))
                    .unwrap_or_default()
            });
            if version.is_empty() {
                eprintln!("which version? saturn instance delete {name} <version>");
                return;
            }
            let selected = cfg.instance.clone();
            match instances::archive(store, &version, name) {
                Ok(path) => {
                    if selected.is_some_and(|old| !old.exists()) {
                        if let Err(error) = Config::clear_current_instance() {
                            eprintln!(
                                "profile archived, but selection could not be cleared: {error}"
                            );
                        }
                        cfg.instance = None;
                    }
                    println!(
                        "archived {name} to {} (saves and mods preserved)",
                        path.display()
                    );
                }
                Err(e) => eprintln!("{e}"),
            }
        }
        "copy" => {
            let (Some(name), Some(to)) = (args.get(1), args.get(2)) else {
                eprintln!("usage: saturn instance copy <name> <new name> [version]");
                return;
            };
            let version = args
                .get(3)
                .cloned()
                .unwrap_or_else(|| default_version.clone());
            match instances::copy(store, &version, name, to) {
                Ok(dir) => println!("copied to {}", dir.display()),
                Err(e) => eprintln!("{e}"),
            }
        }
        "rename" => {
            let (Some(name), Some(to)) = (args.get(1), args.get(2)) else {
                eprintln!("usage: saturn instance rename <name> <new name> [version]");
                return;
            };
            let version = args
                .get(3)
                .cloned()
                .unwrap_or_else(|| default_version.clone());
            match instances::rename(store, &version, name, to) {
                Ok(dir) => {
                    if cfg.instance.as_ref().is_some_and(|old| !old.exists()) {
                        if let Err(error) = Config::set_current_instance(&dir) {
                            eprintln!("could not update selected profile: {error}");
                        }
                        cfg.instance = Some(dir.clone());
                    }
                    println!("renamed to {}", dir.display());
                }
                Err(e) => eprintln!("{e}"),
            }
        }
        "move" => {
            let (Some(name), Some(to)) = (args.get(1), args.get(2)) else {
                eprintln!("usage: saturn instance move <name> <version>");
                return;
            };
            let from = args
                .get(3)
                .cloned()
                .unwrap_or_else(|| default_version.clone());
            match instances::set_version(store, &from, name, to) {
                Ok(dir) => {
                    if cfg.instance.as_ref().is_some_and(|old| !old.exists()) {
                        if let Err(error) = Config::set_current_instance(&dir) {
                            eprintln!("could not update selected profile: {error}");
                        }
                        cfg.instance = Some(dir.clone());
                        cfg.version = to.clone();
                    }
                    println!("moved to {}", dir.display());
                }
                Err(e) => eprintln!("{e}"),
            }
        }
        other => {
            eprintln!(
                "unknown instance command {other} (list, create, use, delete, copy, rename, move)"
            );
        }
    }
}

/// Find an instance by name alone, so a player does not have to remember which
/// version they filed it under.
fn find_by_name(store: &Store, name: &str) -> Option<PathBuf> {
    let clean = saturn_launcher::store::sanitize(name);
    instances::list_all(store)
        .into_iter()
        .find(|i| i.name == name || i.name == clean)
        .map(|i| i.path)
}

fn cmd_play(mc: &MinecraftDir, cfg: &mut Config, args: &[String]) {
    if let Err(e) = apply_flags(cfg, args) {
        eprintln!("{e}");
        return;
    }
    if cfg.version.is_empty() {
        eprintln!("No version to launch. Save one with: saturn config set version 26.3");
        return;
    }
    match cfg.resolve_engine() {
        Engine::Native => play_native(mc, cfg),
        _ => play_java(mc, cfg),
    }
}

fn play_java(mc: &MinecraftDir, cfg: &Config) {
    let resolved = match mc.resolve(&cfg.version) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    let profile = cfg.launch_profile(mc, &resolved);
    println!(
        "engine java | {} | {} as {} ({}) | {}",
        if cfg.offline {
            "offline"
        } else {
            "authenticated"
        },
        cfg.version,
        cfg.username,
        auth::offline_uuid(&cfg.username),
        cfg.server.clone().unwrap_or_else(|| "title screen".into())
    );
    match launch::launch(&profile, &resolved) {
        Ok(mut child) => match child.wait() {
            Ok(status) => println!("game exited: {status}"),
            Err(e) => eprintln!("wait failed: {e}"),
        },
        Err(e) => eprintln!("launch failed: {e}"),
    }
}

/// Print the command line without starting the game.
fn cmd_plan(mc: &MinecraftDir, cfg: &mut Config, args: &[String]) {
    if let Err(e) = apply_flags(cfg, args) {
        eprintln!("{e}");
        return;
    }
    if cfg.version.is_empty() {
        eprintln!("--version (or a saved version) is required");
        return;
    }
    match cfg.resolve_engine() {
        Engine::Native => plan_native(mc, cfg),
        _ => plan_java(mc, cfg),
    }
}

fn plan_java(mc: &MinecraftDir, cfg: &Config) {
    let resolved = match mc.resolve(&cfg.version) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    let profile = cfg.launch_profile(mc, &resolved);
    let command = launch::build_command(&profile, &resolved);

    match launch::find_java(&mc.root, resolved.java_major) {
        Some(java) => println!("{}", java.display()),
        None => println!("<no java runtime for major {:?}>", resolved.java_major),
    }
    for arg in &command {
        println!("  {arg}");
    }
    let demo = command.iter().any(|a| a == "--demo");
    println!("demo mode: {demo}");
}

fn play_native(mc: &MinecraftDir, cfg: &Config) {
    let plan = match cfg.engine_plan(mc) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    let api = match native::probe_launch_api(&plan.client) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    if let Err(error) = saturn_addons::ensure_defaults(&plan.game_dir) {
        eprintln!("could not install Saturn's default UI packs: {error}");
        return;
    }
    println!(
        "engine saturn | {} for Minecraft {} | launch API {} | {} as {}",
        api.saturn_version,
        api.minecraft_version,
        api.api_version,
        cfg.username,
        auth::offline_uuid(&cfg.username)
    );
    match native::launch_native(&plan, &api) {
        Ok(mut child) => match child.wait() {
            Ok(status) => println!("game exited: {status}"),
            Err(e) => eprintln!("wait failed: {e}"),
        },
        Err(e) => eprintln!("launch failed: {e}"),
    }
}

fn plan_native(mc: &MinecraftDir, cfg: &Config) {
    let plan = match cfg.engine_plan(mc) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    let api = match native::probe_launch_api(&plan.client) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    println!("{}", plan.client.display());
    for arg in native::build_native_args(&plan, &api) {
        println!("  {arg}");
    }
    println!(
        "session: name {}, uuid {}",
        cfg.username,
        auth::offline_uuid(&cfg.username)
    );
    println!("demo mode: false (the native engine has no demo option)");
}

fn apply_flags(cfg: &mut Config, args: &[String]) -> Result<(), String> {
    let mut i = 0;
    while i < args.len() {
        let take = |args: &[String], i: usize| args.get(i + 1).cloned();
        match args[i].as_str() {
            "--user" => {
                cfg.username = take(args, i).unwrap_or(cfg.username.clone());
                auth::validate_username(&cfg.username)?;
                i += 2;
            }
            "--version" => {
                cfg.version = take(args, i).unwrap_or_default();
                i += 2;
            }
            "--server" => {
                cfg.server = take(args, i);
                i += 2;
            }
            "--world" => {
                cfg.world = take(args, i);
                i += 2;
            }
            "--mem" => {
                cfg.memory_mb = take(args, i)
                    .and_then(|m| m.parse().ok())
                    .unwrap_or(cfg.memory_mb);
                i += 2;
            }
            "--token" => {
                cfg.access_token = take(args, i).unwrap_or_default();
                i += 2;
            }
            "--engine" => {
                cfg.engine = take(args, i)
                    .and_then(|e| Engine::parse(&e))
                    .unwrap_or(Engine::Java);
                i += 2;
            }
            "--client" => {
                cfg.client = take(args, i).map(PathBuf::from);
                i += 2;
            }
            "--resources" => {
                cfg.resources = take(args, i).map(PathBuf::from);
                i += 2;
            }
            "--instance" => {
                cfg.instance = take(args, i).map(PathBuf::from);
                i += 2;
            }
            "--fullscreen" => {
                cfg.fullscreen = true;
                i += 1;
            }
            "--online" => {
                cfg.offline = false;
                i += 1;
            }
            "--" => {
                cfg.engine_args = args[i + 1..].to_vec();
                break;
            }
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(())
}

fn cmd_config(cfg: &mut Config, args: &[String]) {
    match args.first().map(|s| s.as_str()).unwrap_or("show") {
        "path" => println!("{}", Config::file().display()),
        "reset" => {
            *cfg = Config::default();
            match cfg.save() {
                Ok(path) => println!("cleared {}", path.display()),
                Err(e) => eprintln!("{e}"),
            }
        }
        "detect" => {
            let mut roots: Vec<PathBuf> = Vec::new();
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    roots.push(dir.to_path_buf());
                    if let Some(parent) = dir.parent() {
                        roots.push(parent.to_path_buf());
                    }
                }
            }
            roots.push(std::env::current_dir().unwrap_or_default());
            for root in &roots {
                for line in cfg.detect_native(root) {
                    println!("{line}");
                }
            }
            if cfg.client.is_none() {
                println!(
                    "no saturn-client binary found beside {} — build it or set client",
                    roots[0].display()
                );
            }
            print_out(cfg);
            save(cfg);
        }
        "set" => {
            let (Some(key), Some(value)) = (args.get(1), args.get(2)) else {
                eprintln!("usage: config set <key> <value>");
                return;
            };
            match cfg.set(key, value) {
                Ok(shown) => {
                    println!("{key} = {shown}");
                    save(cfg);
                }
                Err(e) => eprintln!("{e}"),
            }
        }
        other => {
            if other == "show" {
                print_out(cfg);
            } else {
                eprintln!("unknown config command {other} (show, path, set, detect, reset)");
            }
        }
    }
}

fn save(cfg: &Config) {
    if let Err(e) = cfg.save() {
        eprintln!("could not write {}: {e}", Config::file().display());
    }
}

fn print_out(cfg: &Config) {
    println!("{}", serde_json::to_string_pretty(cfg).unwrap_or_default());
}

/// Status ping. Answers the question an offline launch cannot recover from:
/// is the server there, and is it the version being started.
fn cmd_check(cfg: &mut Config, args: &[String]) {
    let target = args
        .first()
        .cloned()
        .or_else(|| cfg.server.clone())
        .unwrap_or_else(|| {
            println!("no server given; pass host or host:port");
            "localhost:25565".to_string()
        });
    let (host, port) = match target.split_once(':') {
        Some((h, p)) => (h.to_string(), p.parse().unwrap_or(25565)),
        None => (target.clone(), 25565),
    };
    match server::ping(&host, port, Duration::from_secs(4)) {
        Ok(status) => {
            println!("{status}");
            if !status.description.is_empty() {
                println!("motd  {}", status.description);
            }
        }
        Err(e) => eprintln!("unreachable: {e}"),
    }
}
