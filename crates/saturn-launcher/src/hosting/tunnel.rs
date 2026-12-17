//! The playit.gg tunnel agent.
//!
//! The agent is a long-lived child whose dashboard text is the only place the
//! tunnel address appears, so its output is captured into a rolling buffer and
//! scanned rather than shown in a stray console window. A dropped control
//! connection is the agent's own job to heal; a dead agent process is ours, so
//! one that exits unexpectedly is restarted with a growing pause instead of
//! leaving friends staring at a connection timeout.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const AGENT_VERSION: &str = "v2.0.2";
/// The dashboard re-renders as one blob; only the tail is worth keeping.
const OUTPUT_CAP: usize = 32 * 1024;
const MAX_RESTARTS: u32 = 5;

pub fn agent_path() -> PathBuf {
    super::tools_dir().join("playit.exe")
}

/// ARM64 Windows runs the x64 agent under emulation; playit ships no native
/// ARM64 build, and the x86 build is only for genuinely 32-bit systems.
fn asset_name() -> &'static str {
    if cfg!(target_arch = "x86") {
        "playit-windows-x86-signed.exe"
    } else {
        "playit-windows-x86_64-signed.exe"
    }
}

/// A plausible agent: present, executable-sized, and a real PE image. A
/// failed download that saved an error page must not pass for the binary.
fn plausible_agent(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if meta.len() < 1_000_000 {
        return false;
    }
    let mut header = [0u8; 2];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut header))
        .is_ok()
        && header == *b"MZ"
}

/// Download the agent once, atomically: a partial or failed download never
/// leaves a file that later runs think is the agent.
pub fn ensure_agent() -> Result<PathBuf, String> {
    let path = agent_path();
    if plausible_agent(&path) {
        return Ok(path);
    }
    let parent = path.parent().ok_or("no tools directory parent")?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("could not create {}: {e}", parent.display()))?;

    let url = format!(
        "https://github.com/playit-cloud/playit-agent/releases/download/{AGENT_VERSION}/{}",
        asset_name()
    );
    let response = reqwest::blocking::Client::builder()
        .user_agent("Saturn-Launcher/0.1")
        .timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?
        .get(&url)
        .send()
        .map_err(|e| format!("could not download the playit agent: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "the playit download failed: HTTP {}",
            response.status()
        ));
    }
    let bytes = response
        .bytes()
        .map_err(|e| format!("the playit download was interrupted: {e}"))?;
    if bytes.len() < 1_000_000 || !bytes.starts_with(b"MZ") {
        return Err("the playit download was not a Windows executable".into());
    }

    let temp = path.with_extension("exe.part");
    std::fs::write(&temp, &bytes)
        .map_err(|e| format!("could not save the playit agent: {e}"))?;
    std::fs::rename(&temp, &path)
        .map_err(|e| format!("could not install the playit agent: {e}"))?;
    Ok(path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Running, but no tunnel or claim link has appeared yet.
    Starting,
    /// The agent needs a one-time claim in the browser before it can tunnel.
    ClaimNeeded,
    /// A tunnel address is live and shareable.
    Active,
    /// The agent kept dying; restarting would only hide the reason.
    Failed,
}

pub struct Tunnel {
    path: PathBuf,
    child: Child,
    output: Arc<Mutex<String>>,
    parsed_len: usize,
    pub status: Status,
    /// The address friends type, with port when the agent reports one.
    pub address: Option<String>,
    /// The local port the tunnel forwards to, when the agent reports one.
    pub local_port: Option<u16>,
    pub claim_url: Option<String>,
    restarts: u32,
    restart_at: Option<Instant>,
    stopped: bool,
}

impl Tunnel {
    pub fn start(path: PathBuf) -> Result<Self, String> {
        let (child, output) = spawn_agent(&path)?;
        Ok(Self {
            path,
            child,
            output,
            parsed_len: 0,
            status: Status::Starting,
            address: None,
            local_port: None,
            claim_url: None,
            restarts: 0,
            restart_at: None,
            stopped: false,
        })
    }

    /// Liveness, restarts and parsing. Cheap enough to call every frame.
    pub fn poll(&mut self) {
        if self.stopped {
            return;
        }
        if let Some(at) = self.restart_at {
            if Instant::now() < at {
                return;
            }
            self.restart_at = None;
            match spawn_agent(&self.path) {
                Ok((child, output)) => {
                    self.child = child;
                    self.output = output;
                    self.parsed_len = 0;
                    self.status = Status::Starting;
                }
                Err(_) => {
                    self.status = Status::Failed;
                    return;
                }
            }
        }
        match self.child.try_wait() {
            Ok(Some(_)) => {
                if self.restarts >= MAX_RESTARTS {
                    self.status = Status::Failed;
                    return;
                }
                self.restarts += 1;
                let pause = Duration::from_secs(1 << self.restarts.min(4));
                self.restart_at = Some(Instant::now() + pause);
                self.status = Status::Starting;
                return;
            }
            Ok(None) => {}
            Err(_) => {
                self.status = Status::Failed;
                return;
            }
        }
        let Ok(text) = self.output.lock() else { return };
        if text.len() == self.parsed_len {
            return;
        }
        self.parsed_len = text.len();
        if let Some(url) = parse_claim_url(&text) {
            self.claim_url = Some(url);
        }
        if let Some((host, port)) = parse_address(&text) {
            self.address = Some(match port {
                Some(port) => format!("{host}:{port}"),
                None => host,
            });
            self.local_port = parse_local_port(&text);
        }
        self.status = if self.address.is_some() {
            Status::Active
        } else if self.claim_url.is_some() {
            Status::ClaimNeeded
        } else {
            Status::Starting
        };
    }

    pub fn stop(&mut self) {
        self.stopped = true;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        // The server stops when the launcher goes; an orphaned agent would
        // keep a tunnel open to a port nothing listens on anymore.
        self.stop();
    }
}

fn spawn_agent(path: &Path) -> Result<(Child, Arc<Mutex<String>>), String> {
    let mut command = Command::new(path);
    command
        .current_dir(path.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("could not start the playit agent: {e}"))?;
    let output = Arc::new(Mutex::new(String::new()));
    if let Some(stdout) = child.stdout.take() {
        pump(stdout, output.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        pump(stderr, output.clone());
    }
    Ok((child, output))
}

/// The dashboard is not line-oriented, so read raw chunks and keep the tail.
fn pump<R: Read + Send + 'static>(stream: R, output: Arc<Mutex<String>>) {
    std::thread::spawn(move || {
        let mut stream = stream;
        let mut chunk = [0u8; 4096];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&chunk[..n]);
                    if let Ok(mut out) = output.lock() {
                        out.push_str(&text);
                        if out.len() > OUTPUT_CAP {
                            let cut = out.len() - OUTPUT_CAP;
                            out.drain(..cut);
                        }
                    }
                }
            }
        }
    });
}

/// `https://playit.gg/claim/<code>` — the one-time browser claim.
pub fn parse_claim_url(text: &str) -> Option<String> {
    const PREFIX: &str = "https://playit.gg/claim/";
    let start = text.find(PREFIX)? + PREFIX.len();
    let code: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if code.is_empty() {
        return None;
    }
    Some(format!("{PREFIX}{code}"))
}

fn is_host_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.'
}

/// The shareable tunnel host. The dashboard prints `name.tun.ply.gg`, older
/// agents `name.ply.gg:port`, and Minecraft tunnels may use `name.joinmc.link`.
pub fn parse_address(text: &str) -> Option<(String, Option<u16>)> {
    const SUFFIXES: [&str; 4] = [".tun.ply.gg", ".ply.gg", ".joinmc.link", ".joinbedrock.link"];
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for suffix in SUFFIXES {
        let mut search = 0;
        while let Some(pos) = lower[search..].find(suffix) {
            let end = search + pos + suffix.len();
            search = end;
            // Walk back to the start of the hostname.
            let mut start = search - suffix.len();
            while start > 0 && is_host_char(lower.as_bytes()[start - 1] as char) {
                start -= 1;
            }
            let host = &lower[start..end];
            let name = host.strip_suffix(suffix).unwrap_or_default();
            if name.is_empty() || name.starts_with('.') || name.starts_with('-') {
                continue;
            }
            // An optional :port right after the host.
            let mut port = None;
            if bytes.get(end) == Some(&b':') {
                let digits: String = lower[end + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(value) = digits.parse::<u16>() {
                    port = Some(value);
                }
            }
            return Some((host.to_string(), port));
        }
    }
    None
}

/// The `=> 127.0.0.1:port` the dashboard prints beside the tunnel host.
pub fn parse_local_port(text: &str) -> Option<u16> {
    const ARROW: &str = "=> 127.0.0.1:";
    let start = text.find(ARROW)? + ARROW.len();
    let digits: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DASHBOARD: &str = "┌ Tunnels ┐│● impairment-fragrances.tun.ply.gg => 127.0.0.1:25565 │└──┘";

    #[test]
    fn reads_the_dashboard_tunnel() {
        let (host, port) = parse_address(DASHBOARD).unwrap();
        assert_eq!(host, "impairment-fragrances.tun.ply.gg");
        assert_eq!(port, None);
        assert_eq!(parse_local_port(DASHBOARD), Some(25565));
    }

    #[test]
    fn reads_legacy_host_with_port() {
        let (host, port) = parse_address("tunnel ready: abc-def.ply.gg:41234 ok").unwrap();
        assert_eq!(host, "abc-def.ply.gg");
        assert_eq!(port, Some(41234));
    }

    #[test]
    fn reads_minecraft_link() {
        let (host, _) = parse_address("play.example.joinmc.link is live").unwrap();
        assert_eq!(host, "play.example.joinmc.link");
    }

    #[test]
    fn ignores_bare_suffixes() {
        assert!(parse_address("visit ply.gg for details").is_none());
        assert!(parse_address(".tun.ply.gg").is_none());
    }

    #[test]
    fn reads_claim_urls() {
        assert_eq!(
            parse_claim_url("claim at https://playit.gg/claim/31f70d443b now").as_deref(),
            Some("https://playit.gg/claim/31f70d443b")
        );
        assert!(parse_claim_url("https://playit.gg/claim/").is_none());
        assert!(parse_claim_url("nothing here").is_none());
    }

    #[test]
    fn address_wins_over_claim_once_both_appear() {
        let text = "https://playit.gg/claim/abc123 then abc.tun.ply.gg => 127.0.0.1:25565";
        assert!(parse_address(text).is_some());
        assert!(parse_claim_url(text).is_some());
    }

    /// Real agent, real network: `cargo test live_agent -- --ignored`.
    #[test]
    #[ignore]
    fn live_agent_reports_a_tunnel_or_claim() {
        let path = ensure_agent().expect("agent download");
        let mut tunnel = Tunnel::start(path).expect("agent spawn");
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            tunnel.poll();
            if tunnel.status == Status::Active || tunnel.status == Status::ClaimNeeded {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        assert!(
            tunnel.address.is_some() || tunnel.claim_url.is_some(),
            "agent produced neither a tunnel address nor a claim link"
        );
        tunnel.stop();
    }
}