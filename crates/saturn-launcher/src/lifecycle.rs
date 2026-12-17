//! Event-driven game supervision, independent of the page or window visibility.
//!
//! One worker blocks on the child process. Pipe readers keep a bounded tail;
//! neither output nor a hidden window needs a polling/render loop.

use crate::{Config, Engine, MinecraftDir, Store, auth, launch, native};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

const LOG_LINES: usize = 256;
const LOG_LINE_BYTES: usize = 2048;
const LOG_BYTES: usize = 128 * 1024;

type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameEvent {
    Started { pid: u32 },
    Exited { success: bool, code: Option<i32> },
    Failed(String),
}

#[derive(Default)]
struct LogTail {
    lines: VecDeque<String>,
    bytes: usize,
}

impl LogTail {
    fn push(&mut self, mut line: String) {
        if line.len() > LOG_LINE_BYTES {
            let mut end = LOG_LINE_BYTES;
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            line.truncate(end);
        }
        while self.lines.len() >= LOG_LINES || self.bytes + line.len() > LOG_BYTES {
            if let Some(old) = self.lines.pop_front() {
                self.bytes -= old.len();
            } else {
                break;
            }
        }
        self.bytes += line.len();
        self.lines.push_back(line);
    }

    fn take(&mut self) -> Vec<String> {
        self.bytes = 0;
        self.lines.drain(..).collect()
    }
}

struct Shared {
    active: AtomicBool,
    pid: AtomicU32,
    logs: Mutex<LogTail>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            active: AtomicBool::new(true),
            pid: AtomicU32::new(0),
            logs: Mutex::new(LogTail::default()),
        }
    }
}

/// Dropping the UI handle does not kill a running game.
/// The worker retains its process handle until exit and then reaps it.
pub struct GameSession {
    events: mpsc::Receiver<GameEvent>,
    shared: Arc<Shared>,
}

impl GameSession {
    pub fn start(
        cfg: Config,
        mc: MinecraftDir,
        api: Option<native::LaunchApi>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let wake: Wake = Arc::new(wake);
        Self::spawn(cfg, mc, api, wake.clone(), wake)
    }

    /// Separate callbacks allow the window to be restored from a worker even
    /// when the platform does not paint an invisible native viewport.
    pub fn start_with_callbacks(
        cfg: Config,
        mc: MinecraftDir,
        api: Option<native::LaunchApi>,
        on_started: impl Fn() + Send + Sync + 'static,
        on_finished: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::spawn(cfg, mc, api, Arc::new(on_started), Arc::new(on_finished))
    }

    fn spawn(
        cfg: Config,
        mc: MinecraftDir,
        api: Option<native::LaunchApi>,
        started: Wake,
        finished: Wake,
    ) -> Self {
        let (tx, events) = mpsc::sync_channel(4);
        let shared = Arc::new(Shared::default());
        let worker = shared.clone();
        let failed = shared.clone();
        let failed_tx = tx.clone();
        let failed_wake = finished.clone();
        let result = thread::Builder::new()
            .name("saturn-game".into())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let child = start_game(cfg, &mc, api)?;
                    crate::discord_presence::set_in_game(true);
                    let out = supervise(child, &worker, &tx, &started);
                    crate::discord_presence::set_in_game(false);
                    out
                }));
                worker.active.store(false, Ordering::Release);
                worker.pid.store(0, Ordering::Release);
                let event = match outcome {
                    Ok(Ok(status)) => GameEvent::Exited {
                        success: status.success(),
                        code: status.code(),
                    },
                    Ok(Err(error)) => GameEvent::Failed(error),
                    Err(_) => GameEvent::Failed(
                        "Game preparation stopped unexpectedly. Check the launcher log.".into(),
                    ),
                };
                let _ = tx.send(event);
                finished();
            });
        if let Err(error) = result {
            failed.active.store(false, Ordering::Release);
            let _ = failed_tx.send(GameEvent::Failed(format!(
                "Could not start the game worker: {error}"
            )));
            failed_wake();
        }
        Self { events, shared }
    }

    pub fn try_event(&self) -> Option<GameEvent> {
        self.events.try_recv().ok()
    }

    pub fn is_running(&self) -> bool {
        self.shared.active.load(Ordering::Acquire)
    }

    pub fn pid(&self) -> Option<u32> {
        let pid = self.shared.pid.load(Ordering::Acquire);
        (pid != 0).then_some(pid)
    }

    pub fn take_logs(&self) -> Vec<String> {
        self.shared
            .logs
            .lock()
            .map(|mut tail| tail.take())
            .unwrap_or_default()
    }
}

fn start_game(
    mut cfg: Config,
    mc: &MinecraftDir,
    api: Option<native::LaunchApi>,
) -> Result<Child, String> {
    auth::validate_username(&cfg.username)?;
    if cfg.version.is_empty() || !crate::store::is_safe_segment(&cfg.version) {
        return Err("Choose an installed Minecraft version.".into());
    }
    // Play always opens Minecraft's menu. Old auto-join settings stay in the
    // user's file but are not silently carried into the redesigned launch flow.
    cfg.server = None;
    cfg.world = None;
    if cfg.instance.is_none() {
        cfg.instance = Some(Store::open().instance(
            &cfg.version,
            if cfg.engine == Engine::Native {
                "default-saturn"
            } else {
                "default"
            },
        ));
    }
    let dir = cfg.instance.as_ref().expect("default profile set above");
    crate::instances::reject_links(dir)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for kind in crate::Content::ALL {
        let folder = Store::content_in(dir, kind);
        crate::instances::reject_links(&folder)?;
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    match cfg.engine {
        Engine::Native => {
            let plan = cfg.engine_plan(mc)?;
            let api = match api {
                Some(api) => api,
                None => native::probe_launch_api(&plan.client).map_err(|e| e.to_string())?,
            };
            if !api.minecraft_version.is_empty() && api.minecraft_version != cfg.version {
                return Err(format!(
                    "This Saturn engine supports Minecraft {}, not {}.",
                    api.minecraft_version, cfg.version
                ));
            }
            native::launch_native_with_renderer(&plan, &api, native::Output::Pipe, &cfg.renderer)
                .map_err(|e| e.to_string())
        }
        Engine::Auto | Engine::Java => {
            let resolved = mc.resolve(&cfg.version).map_err(|e| e.to_string())?;
            let profile = cfg.launch_profile(mc, &resolved);
            launch::launch_with_java(
                &profile,
                &resolved,
                native::Output::Pipe,
                cfg.java_path.as_deref(),
            )
            .map_err(|e| e.to_string())
        }
    }
}

fn supervise(
    mut child: Child,
    shared: &Arc<Shared>,
    tx: &mpsc::SyncSender<GameEvent>,
    started: &Wake,
) -> Result<std::process::ExitStatus, String> {
    let pid = child.id();
    shared.pid.store(pid, Ordering::Release);
    pipe_reader(child.stdout.take(), shared.clone());
    pipe_reader(child.stderr.take(), shared.clone());
    let _ = tx.send(GameEvent::Started { pid });
    started();
    child
        .wait()
        .map_err(|e| format!("Could not wait for Minecraft: {e}"))
}

fn pipe_reader<R: Read + Send + 'static>(pipe: Option<R>, shared: Arc<Shared>) {
    let Some(pipe) = pipe else { return };
    let _ = thread::Builder::new()
        .name("saturn-output".into())
        .spawn(move || {
            let mut reader = BufReader::with_capacity(4096, pipe);
            let mut line = Vec::with_capacity(LOG_LINE_BYTES);
            loop {
                let buffer = match reader.fill_buf() {
                    Ok([]) | Err(_) => {
                        if !line.is_empty() {
                            push_bytes(&shared, &line);
                        }
                        return;
                    }
                    Ok(buffer) => buffer,
                };
                let newline = buffer.iter().position(|b| *b == b'\n');
                let consume = newline.map(|i| i + 1).unwrap_or(buffer.len());
                let content = newline.unwrap_or(buffer.len());
                let keep = content.min(LOG_LINE_BYTES.saturating_sub(line.len()));
                line.extend_from_slice(&buffer[..keep]);
                reader.consume(consume);
                if newline.is_some() {
                    push_bytes(&shared, &line);
                    line.clear();
                }
            }
        });
}

fn push_bytes(shared: &Shared, bytes: &[u8]) {
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    if let Ok(mut tail) = shared.logs.lock() {
        tail.push(String::from_utf8_lossy(bytes).into_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_tail_is_bounded_by_bytes_and_lines() {
        let mut log = LogTail::default();
        for _ in 0..10_000 {
            log.push("x".repeat(10_000));
        }
        assert!(log.lines.len() <= LOG_LINES);
        assert!(log.bytes <= LOG_BYTES);
        assert!(log.lines.iter().all(|l| l.len() <= LOG_LINE_BYTES));
        let saved = log.take();
        assert!(!saved.is_empty());
        assert_eq!(log.bytes, 0);
        assert!(log.lines.is_empty());
    }

    #[test]
    fn unicode_log_truncation_stays_on_a_character_boundary() {
        let mut log = LogTail::default();
        log.push("\u{1f30d}".repeat(3000));
        assert!(log.take()[0].len() <= LOG_LINE_BYTES);
    }

    #[test]
    fn child_exit_wakes_once_without_ui_polling() {
        use std::process::{Command, Stdio};
        use std::sync::atomic::AtomicUsize;
        let mut command = if cfg!(windows) {
            let mut c = Command::new("cmd.exe");
            c.args(["/D", "/C", "exit", "0"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "exit 0"]);
            c
        };
        let child = command
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let shared = Arc::new(Shared::default());
        let (tx, rx) = mpsc::sync_channel(4);
        let wakes = Arc::new(AtomicUsize::new(0));
        let wake_count = wakes.clone();
        let wake: Wake = Arc::new(move || {
            wake_count.fetch_add(1, Ordering::Relaxed);
        });
        let status = supervise(child, &shared, &tx, &wake).unwrap();
        assert!(status.success());
        assert!(matches!(rx.try_recv().unwrap(), GameEvent::Started { .. }));
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn invalid_launch_returns_failure_without_a_game_process() {
        let cfg = Config {
            version: "../escape".into(),
            ..Config::default()
        };
        let session = GameSession::start(cfg, MinecraftDir::new("unused"), None, || {});
        let event = session
            .events
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        assert!(matches!(event, GameEvent::Failed(_)));
        assert!(!session.is_running());
        assert_eq!(session.pid(), None);
    }

    #[test]
    fn failed_preparation_notifies_finish_without_a_start_callback() {
        let (tx, rx) = mpsc::channel();
        let started = tx.clone();
        let cfg = Config {
            version: "../invalid".into(),
            ..Config::default()
        };
        let session = GameSession::start_with_callbacks(
            cfg,
            MinecraftDir::new("unused"),
            None,
            move || {
                let _ = started.send("started");
            },
            move || {
                let _ = tx.send("finished");
            },
        );
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),
            "finished"
        );
        assert!(matches!(session.try_event(), Some(GameEvent::Failed(_))));
        assert!(session.try_event().is_none());
        assert!(!session.is_running());
    }
}
