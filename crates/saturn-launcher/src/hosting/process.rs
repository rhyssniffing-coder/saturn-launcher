//! The server process.
//!
//! One child, two pipes, and a reader thread per stream. Everything the server
//! says lands in a bounded ring buffer the console page paints from; nothing is
//! parsed except the two lines that mean "ready" and "stopping". A server that
//! dies is not restarted automatically — a crash loop hides the crash.

use super::{ServerKind, ServerRecord, dir_of, launch_args_file};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const LOG_CAP: usize = 2000;

/// Check if a local TCP port is already in use by another program or bound socket.
pub fn is_port_in_use(port: u16) -> bool {
    TcpListener::bind(("0.0.0.0", port)).is_err()
}

/// Strip ANSI escape codes (e.g. \x1b[32m or \x1b[0m) so log lines stay clean and readable.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next(); // consume '['
            while let Some(&next) = chars.peek() {
                chars.next();
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Stopped,
    Starting,
    Running,
    Stopping,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stopped => "Stopped",
            Self::Starting => "Starting",
            Self::Running => "Running",
            Self::Stopping => "Stopping",
        }
    }
}

pub struct ServerProcess {
    child: Child,
    stdin: Option<ChildStdin>,
    pub log: Arc<Mutex<VecDeque<String>>>,
    pub revision: Arc<AtomicU64>,
    pub ready: Arc<AtomicBool>,
    pub started: Instant,
    pub state: State,
    pub pid: u32,
}

impl ServerProcess {
    /// Start the server in its own directory. The caller is responsible for
    /// the EULA and for a properties file existing.
    pub fn spawn(record: &ServerRecord) -> Result<Self, String> {
        let dir = dir_of(&record.id);
        if !dir.is_dir() {
            return Err(format!("{} is missing", dir.display()));
        }
        if is_port_in_use(record.port) {
            return Err(format!(
                "Port {} is already in use by another program. Change the port in Settings or close the conflicting application.",
                record.port
            ));
        }
        let (mut command, args) = launch_command(record, &dir)?;

        command
            .current_dir(&dir)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window: the launcher's own console is the console.
            command.creation_flags(0x0800_0000);
        }

        let mut child = command
            .spawn()
            .map_err(|e| format!("could not start the server: {e}"))?;
        let pid = child.id();
        let stdin = child.stdin.take();
        let log: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
        let revision = Arc::new(AtomicU64::new(1));
        let ready = Arc::new(AtomicBool::new(false));

        if let Some(stdout) = child.stdout.take() {
            pump(stdout, log.clone(), revision.clone(), ready.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            pump(stderr, log.clone(), revision.clone(), ready.clone());
        }

        Ok(Self {
            child,
            stdin,
            log,
            revision,
            ready,
            started: Instant::now(),
            state: State::Starting,
            pid,
        })
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    pub fn write_line(&mut self, line: &str) -> Result<(), String> {
        let Some(stdin) = self.stdin.as_mut() else {
            return Err("the server's input is closed".into());
        };
        stdin
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("could not send the command: {e}"))
    }

    /// Ask the server to stop the way a player with op rights would. It saves
    /// the world on the way out, which is the entire reason not to kill it.
    pub fn stop(&mut self, patience: Duration) -> Result<(), String> {
        self.state = State::Stopping;
        let _ = self.write_line("stop");
        let deadline = Instant::now() + patience;
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => {
                    self.state = State::Stopped;
                    return Ok(());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(120)),
                Err(e) => return Err(e.to_string()),
            }
        }
        // Out of patience: the world may be mid-save, but a hung server is
        // worse than a slightly stale chunk.
        self.child.kill().map_err(|e| format!("could not stop the server: {e}"))?;
        let _ = self.child.wait();
        self.state = State::Stopped;
        Ok(())
    }

    /// Non-blocking liveness check; also promotes `Starting` to `Running` once
    /// the server says it is done loading.
    pub fn poll(&mut self) -> Option<i32> {
        if self.state == State::Starting && self.ready.load(Ordering::Relaxed) {
            self.state = State::Running;
        }
        match self.child.try_wait() {
            Ok(Some(status)) => {
                self.state = State::Stopped;
                Some(status.code().unwrap_or(-1))
            }
            Ok(None) => None,
            Err(_) => Some(-1),
        }
    }

    pub fn uptime(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.log
            .lock()
            .map(|log| log.iter().cloned().collect())
            .unwrap_or_default()
    }
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        // A launcher closing must not orphan a server holding the world files.
        if self.state != State::Stopped {
            let _ = self.write_line("stop");
            for _ in 0..40 {
                if matches!(self.child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn pump<R: std::io::Read + Send + 'static>(
    stream: R,
    log: Arc<Mutex<VecDeque<String>>>,
    revision: Arc<AtomicU64>,
    ready: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let reader = BufReader::new(stream);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            let mut clean = strip_ansi(&line);
            // A runaway log line must not grow the console without bound.
            if clean.len() > 8 * 1024 {
                let mut cut = 8 * 1024;
                while !clean.is_char_boundary(cut) {
                    cut -= 1;
                }
                clean.truncate(cut);
                clean.push_str("… (line truncated)");
            }
            if clean.contains("Done (") || clean.contains("Server started") {
                ready.store(true, Ordering::Relaxed);
            }
            if let Ok(mut log) = log.lock() {
                if log.len() >= LOG_CAP {
                    log.pop_front();
                }
                log.push_back(clean);
                revision.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
}

/// Build the command line for a kind. Returns the command plus its arguments,
/// with the working directory set by the caller.
pub fn launch_command(record: &ServerRecord, dir: &PathBuf) -> Result<(Command, Vec<String>), String> {
    match record.kind {
        ServerKind::Pumpkin => {
            let exe = dir.join("pumpkin.exe");
            if !exe.is_file() {
                return Err("pumpkin.exe is missing. Reinstall.".into());
            }
            Ok((Command::new(exe), Vec::new()))
        }
        ServerKind::Forge | ServerKind::NeoForge => {
            let args_file = launch_args_file(record)
                .ok_or("Launch arguments are missing. Reinstall.")?;
            let jvm_file = dir.join("user_jvm_args.txt");
            let mut memory = record.memory_args();
            // Log4Shell mitigation for older versions
            if record.java_major < 17 {
                memory.push("-Dlog4j2.formatMsgNoLookups=true".to_string());
            }
            memory.extend(record.extra_args.iter().cloned());
            // One argument per line: a path with spaces survives the argfile
            // parser instead of being split into two broken arguments.
            let argfile = memory
                .iter()
                .map(|arg| {
                    if arg.contains(' ') {
                        format!("\"{arg}\"")
                    } else {
                        arg.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            std::fs::write(&jvm_file, format!("{argfile}\n"))
                .map_err(|e| format!("could not write {}: {e}", jvm_file.display()))?;
            let java = java_for(record, dir)?;
            Ok((
                Command::new(java),
                vec![
                    format!("@{}", jvm_file.display()),
                    format!("@{}", args_file.display()),
                    "nogui".to_string(),
                ],
            ))
        }
        _ => {
            let jar = dir.join("server.jar");
            if !jar.is_file() {
                return Err("server.jar is missing. Reinstall.".into());
            }
            let java = java_for(record, dir)?;
            let mut args = record.memory_args();
            // Log4Shell mitigation for older versions
            if record.java_major < 17 {
                args.push("-Dlog4j2.formatMsgNoLookups=true".to_string());
            }
            args.extend(record.extra_args.iter().cloned());
            args.push("-jar".into());
            args.push(jar.display().to_string());
            args.push("nogui".into());
            Ok((Command::new(java), args))
        }
    }
}

fn java_for(record: &ServerRecord, dir: &PathBuf) -> Result<PathBuf, String> {
    let req = super::java_requirement(&record.game_version);
    let wanted = req.max(record.java_major).max(17);
    crate::launch::find_java(dir, Some(wanted)).ok_or_else(|| {
        format!(
            "No Java {wanted} found for Minecraft {}. Install a JDK.",
            record.game_version
        )
    })
}

/// `world`, `world_nether`, `world_the_end` for whatever `level-name` is set to.
pub fn world_dirs(dir: &std::path::Path) -> Vec<PathBuf> {
    let props = super::props::Properties::load(&super::props::path_for(dir));
    let level = safe_level_name(props.get("level-name").unwrap_or("world"));
    let mut out = vec![dir.join(&level)];
    for suffix in ["_nether", "_the_end"] {
        let candidate = dir.join(format!("{level}{suffix}"));
        if candidate.exists() {
            out.push(candidate);
        }
    }
    out
}

/// `level-name` is a folder name, not a path. Backup and wipe both act on it,
/// so a value like `../../other` must never leave the server directory.
pub fn safe_level_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let clean = !trimmed.is_empty()
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.contains(['/', '\\', ':', '*','?', '"', '<', '>', '|'])
        && !trimmed.contains("..");
    if clean {
        trimmed.to_string()
    } else {
        "world".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_dirs_follow_level_name() {
        let root = std::env::temp_dir().join("saturn-world-test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut props = super::super::props::Properties::default();
        props.set("level-name", "smp");
        props.save(&super::super::props::path_for(&root)).unwrap();
        std::fs::create_dir_all(root.join("smp")).unwrap();
        std::fs::create_dir_all(root.join("smp_nether")).unwrap();
        let dirs = world_dirs(&root);
        assert_eq!(dirs.len(), 2);
        assert!(dirs[0].ends_with("smp"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn level_names_cannot_escape_the_server_folder() {
        assert_eq!(safe_level_name("smp"), "smp");
        assert_eq!(safe_level_name("  "), "world");
        assert_eq!(safe_level_name("../../elsewhere"), "world");
        assert_eq!(safe_level_name("..\\elsewhere"), "world");
        assert_eq!(safe_level_name("a/../b"), "world");
        assert_eq!(safe_level_name("C:\\windows"), "world");
        assert_eq!(safe_level_name(".."), "world");
    }
}
