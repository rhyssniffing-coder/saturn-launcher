//! Discord Rich Presence owned by the launcher: "Playing Saturn" while the
//! window is open, and "In game" while a Minecraft session it started runs.
//! The game itself no longer announces anything (the launcher hands it
//! `SATURN_NO_DISCORD=1`), so this is the single presence on the profile. It
//! talks to Discord's local IPC socket directly — no SDK — and a missing
//! Discord is not an error: the thread retries quietly.
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

/// Fallback application id. Discord renders "Playing <name>" from the
/// application *registered* at this id, not from the payload — so this preset
/// is Saturn's own registered application. Settings (or `SATURN_DISCORD_APP_ID`)
/// can still point at a different one.
const CLIENT_ID: &str = "1569410346874048673";

/// A Saturn-registered application id chosen in Settings; empty keeps the preset.
static CONFIGURED_ID: Mutex<Option<String>> = Mutex::new(None);

/// Set before [`start`]; a blank id keeps the built-in one.
pub fn set_app_id(id: &str) {
    let id = id.trim();
    *CONFIGURED_ID.lock().unwrap_or_else(|e| e.into_inner()) =
        (!id.is_empty()).then(|| id.to_owned());
}

/// The application id: `SATURN_DISCORD_APP_ID` wins, then the Settings id, then
/// the preset.
fn client_id() -> String {
    std::env::var("SATURN_DISCORD_APP_ID")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .or_else(|| {
            CONFIGURED_ID
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        })
        .unwrap_or_else(|| CLIENT_ID.to_owned())
}
/// Between two tries to reach Discord while it isn't running.
const RETRY: Duration = Duration::from_secs(15);
/// The activity is sent again this often, so a Discord restarted meanwhile
/// gets it back.
const REFRESH: Duration = Duration::from_secs(60);

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

static THREAD: OnceLock<()> = OnceLock::new();
static STOP: Mutex<bool> = Mutex::new(false);
static IN_GAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// A pipe that exists but refuses our write: Discord runs at a higher integrity
/// level (started as administrator) than the launcher.
static DENIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WARNED: std::sync::Once = std::sync::Once::new();

/// Starts the presence thread once. Safe to call on every launch.
pub fn start() {
    if THREAD.get().is_some() {
        return;
    }
    if std::env::var_os("SATURN_NO_DISCORD").is_some_and(|v| v != "0") {
        return;
    }
    let _ = THREAD.set(());
    let log = crate::config_dir().join("discord-presence.log");
    let _ = std::fs::write(&log, "");
    diag(&format!(
        "start pid={} client_id={} no_discord={:?}",
        std::process::id(),
        client_id(),
        std::env::var_os("SATURN_NO_DISCORD")
    ));
    let _ = std::thread::Builder::new()
        .name("Discord presence".into())
        .spawn(run);
}

/// A Minecraft session the launcher started is running: the activity switches
/// to "In game" on the same connection, and back to "In the launcher" after.
pub fn set_in_game(in_game: bool) {
    IN_GAME.store(in_game, std::sync::atomic::Ordering::Relaxed);
}

fn in_game() -> bool {
    IN_GAME.load(std::sync::atomic::Ordering::Relaxed)
}

/// On quit: lets Discord drop the activity.
pub fn stop() {
    *STOP.lock().unwrap_or_else(|e| e.into_inner()) = true;
}

fn run() {
    let started = unix_now();
    loop {
        if stopped() {
            return;
        }
        match Client::connect() {
            Some(client) => {
                if !run_connected(client, started) {
                    return;
                }
            }
            None => {
                let denied = DENIED.swap(false, std::sync::atomic::Ordering::Relaxed);
                debug(&format!("connect failed; denied={denied}; retrying in {RETRY:?}"));
                if denied {
                    WARNED.call_once(|| {
                        eprintln!(
                            "Saturn: Discord refused the presence connection (access denied). \
                             Discord is likely running as administrator: run it normally, or \
                             start the launcher as administrator, so both share one integrity level."
                        );
                    });
                }
                std::thread::sleep(RETRY);
            }
        }
    }
}

fn stopped() -> bool {
    *STOP.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps one connection across launcher and game states; false when the app is
/// closing, true when the pipe dropped and [`run`] should reconnect.
fn run_connected(mut client: Client, started: u64) -> bool {
    let mut shown = in_game();
    if client.set_activity(activity(started, shown)).is_err() {
        return true;
    }
    let mut refresh = Instant::now() + REFRESH;
    loop {
        if stopped() {
            client.clear();
            return false;
        }
        let now_in_game = in_game();
        if now_in_game != shown || Instant::now() >= refresh {
            shown = now_in_game;
            if client.set_activity(activity(started, shown)).is_err() {
                return true;
            }
            refresh = Instant::now() + REFRESH;
        }
        // Sleep in steps so closing the window or starting a game is noticed at once.
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn activity(started: u64, in_game: bool) -> Value {
    json!({
        "name": "Saturn",
        "details": "Saturn",
        "state": if in_game { "In game" } else { "In the launcher" },
        "timestamps": {"start": started},
        "assets": {"large_image": "saturn", "large_text": "Saturn"},
    })
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Appends one line to `%APPDATA%/Saturn/discord-presence.log` so a silent GUI
/// failure can be read back. Reset once per launch by [`start`].
fn diag(msg: &str) {
    use std::io::Write;
    let path = crate::config_dir().join("discord-presence.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{}] {msg}", unix_now());
    }
}

/// Verbose tracing (each pipe attempt, each accepted reply) only when the player
/// asks for it with `SATURN_DISCORD_DEBUG=1`; the log stays quiet otherwise.
fn debug(msg: &str) {
    if std::env::var_os("SATURN_DISCORD_DEBUG").is_some_and(|v| v != "0") {
        diag(msg);
    }
}

/// Called once at startup, before the window opens. Discord's IPC pipe carries
/// the integrity level of the Discord process that owns it: when Discord runs
/// as administrator, a normal launcher is refused write access (Windows
/// no-write-up) and presence silently never appears. If a pipe exists but
/// denies us and we are not already elevated, relaunch once at matching
/// integrity (one UAC prompt) and hand off. Being elevated already is the loop
/// guard: an elevated copy that is still refused just carries on without RPC.
pub fn ensure_integrity() {
    if std::env::var_os("SATURN_NO_DISCORD").is_some_and(|v| v != "0") {
        return;
    }
    if !discord_denies_write() {
        return;
    }
    if is_elevated() {
        diag("Discord pipe denies write but launcher is already elevated; not relaunching");
        return;
    }
    diag("Discord pipe denies write; relaunching elevated to match Discord");
    if relaunch_elevated() {
        std::process::exit(0);
    }
    diag("elevation relaunch failed or was declined; continuing without presence");
}

/// True when a Discord pipe exists but refuses our read-write open. A pipe that
/// opens means we can already talk to Discord; no pipe at all means Discord is
/// not running, and neither case needs elevation.
fn discord_denies_write() -> bool {
    let mut denied = false;
    for path in sockets() {
        match std::fs::OpenOptions::new().read(true).write(true).open(&path) {
            Ok(_) => return false,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => denied = true,
            Err(_) => {}
        }
    }
    denied
}

#[cfg(windows)]
fn is_elevated() -> bool {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(handle: isize, access: u32, token: *mut isize) -> i32;
        fn GetTokenInformation(
            token: isize,
            class: i32,
            info: *mut u8,
            len: u32,
            ret: *mut u32,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn CloseHandle(handle: isize) -> i32;
    }
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_ELEVATION: i32 = 20;
    unsafe {
        let mut token: isize = 0;
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation: u32 = 0;
        let mut ret: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TOKEN_ELEVATION,
            &mut elevation as *mut u32 as *mut u8,
            4,
            &mut ret,
        );
        CloseHandle(token);
        ok != 0 && elevation != 0
    }
}

#[cfg(not(windows))]
fn is_elevated() -> bool {
    false
}

/// Relaunches this executable elevated via the shell's `runas` verb, forwarding
/// the original arguments. Returns true when the shell accepted the request
/// (the caller then exits); false on failure or a declined UAC prompt.
#[cfg(windows)]
fn relaunch_elevated() -> bool {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            verb: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return false,
    };
    let params = std::env::args()
        .skip(1)
        .map(|a| quote_arg(&a))
        .collect::<Vec<_>>()
        .join(" ");
    let dir = exe.parent().map(|p| p.as_os_str().to_owned()).unwrap_or_default();
    let verb = wide(std::ffi::OsStr::new("runas"));
    let file = wide(exe.as_os_str());
    let params = wide(std::ffi::OsStr::new(&params));
    let dir = wide(&dir);
    unsafe { ShellExecuteW(0, verb.as_ptr(), file.as_ptr(), params.as_ptr(), dir.as_ptr(), 1) > 32 }
}

/// Quotes one argument for the Windows command line so forwarded paths with
/// spaces survive the relaunch.
#[cfg(windows)]
fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c == ' ' || c == '\t' || c == '"') {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => {
                backslashes += 1;
                out.push('\\');
            }
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                backslashes = 0;
                out.push(c);
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

#[cfg(not(windows))]
fn relaunch_elevated() -> bool {
    false
}

struct Client {
    pipe: std::fs::File,
    nonce: u64,
}

impl Client {
    /// The first Discord pipe that answers the handshake with READY — the same
    /// confirmation the game's presence waits for, so a refused app id or a
    /// half-open pipe is noticed instead of silently showing nothing.
    fn connect() -> Option<Self> {
        for path in sockets() {
            let pipe = match std::fs::OpenOptions::new().read(true).write(true).open(&path) {
                Ok(pipe) => pipe,
                Err(e) => {
                    debug(&format!("open {} -> {} ({:?})", path.display(), e, e.kind()));
                    if e.kind() == std::io::ErrorKind::PermissionDenied {
                        DENIED.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    continue;
                }
            };
            debug(&format!("open {} -> OK", path.display()));
            let mut client = Self { pipe, nonce: 0 };
            match client.handshake() {
                Ok(()) => {
                    diag("handshake -> READY");
                    return Some(client);
                }
                Err(e) => diag(&format!("handshake -> err {e}")),
            }
        }
        None
    }

    fn handshake(&mut self) -> std::io::Result<()> {
        let hello = json!({"v": 1, "client_id": client_id()});
        self.pipe.write_all(&encode(HANDSHAKE, &hello))?;
        self.reply(|frame| frame["evt"] == "READY")
    }

    fn set_activity(&mut self, activity: Value) -> std::io::Result<()> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        let command = json!({
            "cmd": "SET_ACTIVITY",
            "args": {"pid": std::process::id(), "activity": activity},
            "nonce": nonce,
        });
        self.pipe.write_all(&encode(FRAME, &command))?;
        self.reply(|frame| frame["nonce"] == nonce.as_str())
    }

    /// Reads until the frame `ours` picks, answering pings; a CLOSE is fatal.
    fn reply(&mut self, ours: impl Fn(&Value) -> bool) -> std::io::Result<()> {
        loop {
            match read_frame(&mut self.pipe)? {
                (FRAME, frame) if ours(&frame) => {
                    if frame["evt"] == "ERROR" {
                        diag(&format!("Discord ERROR frame: {frame}"));
                        eprintln!("Saturn: Discord presence: {}", frame["data"]["message"]);
                    } else {
                        debug(&format!("reply ok: {frame}"));
                    }
                    return Ok(());
                }
                (PING, frame) => self.pipe.write_all(&encode(PONG, &frame))?,
                (CLOSE, frame) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionAborted,
                        frame["message"].as_str().unwrap_or("closed").to_owned(),
                    ));
                }
                _ => {}
            }
        }
    }

    fn clear(&mut self) {
        let _ = self.set_activity(Value::Null);
        let _ = self.pipe.write_all(&encode(CLOSE, &json!({})));
    }
}

fn encode(op: u32, value: &Value) -> Vec<u8> {
    let payload = value.to_string().into_bytes();
    let mut out = Vec::with_capacity(payload.len() + 8);
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

fn read_frame(pipe: &mut std::fs::File) -> std::io::Result<(u32, Value)> {
    let mut head = [0u8; 8];
    pipe.read_exact(&mut head)?;
    let op = u32::from_le_bytes(head[0..4].try_into().expect("4 bytes"));
    let len = u32::from_le_bytes(head[4..8].try_into().expect("4 bytes")) as usize;
    let mut payload = vec![0; len.min(64 * 1024)];
    pipe.read_exact(&mut payload)?;
    let value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    Ok((op, value))
}

/// Where Discord listens: named pipes on Windows, sockets beside the runtime
/// folders elsewhere.
fn sockets() -> Vec<PathBuf> {
    let names = (0..10).map(|n| format!("discord-ipc-{n}"));
    if cfg!(windows) {
        return names.map(|n| PathBuf::from(r"\\?\pipe\").join(n)).collect();
    }
    let mut dirs: Vec<PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    dirs.push("/tmp".into());
    dirs.dedup();
    let mut paths = Vec::new();
    for dir in dirs {
        for sub in ["", "app/com.discordapp.Discord", "snap.discord"] {
            paths.extend(names.clone().map(|n| dir.join(sub).join(n)));
        }
    }
    paths
}
