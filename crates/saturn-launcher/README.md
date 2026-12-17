# Saturn Launcher

A Minecraft launcher written in Rust, for servers that run with
`online-mode=false`.

Built for WaffySMP: save your settings once, double-click the icon, land in the
world. It starts either engine — a Java client found in your own `.minecraft`, or
a native Rust engine with no JVM at all. It ships no game files and reads only
what you already installed.

## Two programs

| Binary | What it is |
|---|---|
| `saturn-launcher.exe` | the windowed app: rail, Play, Instances, Settings, live Log. No console — the game's stdout and stderr are piped into the Log page |
| `saturn.exe` | the same core on the command line, for scripting and for testing an argument list with `plan` |

Both read one JSON file, so what you set in the window is what the CLI uses.

```
crates/saturn-launcher/
├── src/auth.rs      offline identity — deterministic UUIDs
├── src/config.rs    the saved settings, engine choice, plans for both engines
├── src/version.rs   read + flatten version profiles out of .minecraft
├── src/launch.rs    build the command line, find Java, spawn the JVM
├── src/native.rs    spawn a native Rust engine over its Launch API
├── src/server.rs    Server List Ping, no login required
├── src/lib.rs       public surface + VersionSummary for the UI
├── src/gui.rs       `saturn-launcher` — the windowed app
└── src/main.rs      `saturn` — the CLI
```

## The Saturn engine

`rust-port/saturn` is a vendored copy of the Saturn engine (MIT), rebuilt as
**Saturn**: the shipped binary is `saturn-client.exe`, the window title, the boot
wordmark, the loading-screen tagline, the log prefixes, Discord's status text and
the embedded `.ico` all say Saturn. Internal crate names, module paths and the
`SATURN_*` environment variables were left alone on purpose — renaming them
breaks `saturn-prepare` and the Launch API contract for no player-visible gain.

The rebrand is applied by `SaturnLauncher/rebrand-engine.ps1` (bulk visible
strings) plus hand edits, and `SaturnLauncher/make-icon.ps1` draws the icon from
geometry into a multi-resolution `.ico` that both executables embed.

## Status

| Piece | State |
|---|---|
| Offline UUID derivation | **Verified** against this server's `usercache.json` |
| Version resolution | **Verified** — 4 installed versions, all ready |
| `inheritsFrom` merging | **Verified** — Fabric profiles resolve to vanilla jars |
| Classpath + natives | **Verified** — 71–75 entries per version |
| Java discovery | **Verified** — picks the runtime matching `javaVersion.major` |
| Feature-gated arguments | **Verified** — no more accidental demo mode |
| Java launch | **Verified end-to-end** — 1.21.1 reaches the title screen |
| Native launch | **Verified end-to-end** — first frame 128 ms warm, 2.5 s cold |
| Server ping | **Verified** against a loopback server; refuses dead hosts |
| Saved config | **Verified** — 27 tests |
| Windowed launcher | **Verified** — renders, streams the game log, no console |
| Web UI (`apps/launcher-ui`) | static mockup, superseded by `saturn-launcher` |

## What works right now

```powershell
$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
cd rust-port

& $cargo test -p saturn-launcher      # 27 tests, all passing
& $cargo build --release -p saturn-launcher

.\target\release\saturn.exe list
.\target\release\saturn.exe doctor 26.3
.\target\release\saturn.exe check 10.11.157.166:25565
.\target\release\saturn.exe uuid Notch
.\target\release\saturn.exe plan --version 1.21.1 --server 10.11.157.166:25565
.\target\release\saturn.exe play --version 1.21.1 --server 10.11.157.166:25565
.\target\release\saturn-launcher.exe            # the window
```

`plan` prints the assembled command line and a final `demo mode: true|false`
without starting the game, so argument problems are readable before launch.
`check` asks a server for its status the way the server list does — no login, no
session — and reports version, player count and latency.


## Settings

Everything lives in one JSON file: `%APPDATA%\Saturn\launcher.json`, or a
`launcher.json` sitting next to `saturn-launcher.exe` when there is one, which is
what makes `SaturnLauncher/` in this workspace a self-contained install. Command
line flags override the file for that run and never rewrite it.

```powershell
saturn-launcher config show
saturn-launcher config set username Waffy
saturn-launcher config set version 26.3
saturn-launcher config set server 10.11.157.166:25565
saturn-launcher config set engine auto        # auto | java | native
saturn-launcher config set memory 8192
saturn-launcher config set fullscreen true
saturn-launcher config set jvmargs "-XX:+UseZGC,-XX:+AlwaysPreTouch"
saturn-launcher config detect                 # find the native engine and its files
saturn-launcher config reset
```

`username offline token engine version server world memory width height
fullscreen gamedir client resources instance jvmargs engineargs` are the keys.
Anything after `--` is handed to the engine untouched, which is how
`--benchmark standard` reaches a native build.

## Offline identity

`offline: true` (the default) means no Mojang round trip:

- `--uuid` is the version-3 UUID of `OfflinePlayer:<name>`, which is what an
  offline-mode server derives independently, so inventories survive restarts.
- `--accessToken` is that UUID without dashes, not the literal `0` — some server
  plugins treat an obviously empty session as suspicious.
- `--userType` is `legacy`.

Set `offline false` and the identity is treated as authenticated instead. An
online-mode server will still refuse a session it cannot verify with Mojang, and
nothing here tries to talk it out of that.


## Why it used to open in demo mode

Mojang does not put `--demo` in a version profile unconditionally — it gates it:

```json
{ "rules": [{ "action": "allow", "features": { "is_demo_user": true } }], "value": "--demo" }
```

Rules were evaluated on `os` only, and a rule with no `os` always matched, so
every launch asked for a demo. Same for `--width/--height` and the
`--quickPlay*` groups, which arrived with their `${...}` placeholders unfilled.

`Rule::features` is now matched against the launcher's enabled-feature set, and
a gated group whose placeholders never resolved is dropped rather than passed
through. `is_demo_user` is only ever switched on when `LaunchProfile::demo` is
true, which nothing in the CLI does.

`list` output on this machine:

```
VERSION                      LOADER   JAVA   LIBS     STATUS
1.21.1                       Vanilla  21     97       ready
26.3                         Vanilla  25     114      ready
fabric-loader-0.19.5-1.21.1  Fabric   21     105      ready
fabric-loader-0.19.5-26.3    Fabric   25     121      ready
```

## The offline UUID, and why it matters

A cracked server does not ask Mojang who you are, so the client invents an
identity. Vanilla's rule is a version-3 UUID from `OfflinePlayer:<name>`, and the
server derives the same value independently. If the launcher gets this wrong,
every session spawns you as a brand new player and your inventory is gone.

Verified against real data — `uuid player` returns
`b1033201-7292-3cac-9bf0-2059ac139adc`, which is exactly the UUID in
`server/usercache.json`. The test suite pins three of these.

## Java selection

The launcher reads `javaVersion.majorVersion` from the profile and refuses
runtimes older than it. This matters here: `java` on PATH is Oracle **1.8.0_401**,
which cannot run anything modern. The launcher finds the Mojang runtimes under
`.minecraft/runtime/` instead — `java-runtime-delta` (21) for 1.21.1,
`java-runtime-epsilon` (25) for 26.3.

## Two engines

`--engine java` (the default) spawns a JVM from a version profile in `.minecraft`.
`--engine native` spawns a native Rust engine binary instead — no Java at runtime.

The native path speaks Saturn's [Launch API](https://github.com/saturn-rust/saturn)
(`docs/api/launch.md`, v0.1.0), which is a closed allowlist: the launcher asks the
binary what it accepts with `--launch-api` and passes only those options, because
anything else is refused with exit code 2. Identity goes to the process over
stdin as session JSON, never as a command-line argument, so nothing here logs a token.

```powershell
# one-off: build the engine's game data from your own 26.3 install
cd rust-port/saturn
cargo run --release -p saturn-prepare -- --prepare --server-jar ../.saturn-cache/server-26.3.jar --output .local/prepared-26.3
cargo build --profile fast -p saturn-client

# then launch it through waffy
.\target\debug\waffy-launch.exe plan --engine native --version 26.3 --user Waffy `
  --client .\..\saturn\target\fast\saturn-client.exe `
  --resources .\..\saturn\.local\prepared-26.3 `
  --server 10.11.157.166:25565
```

`--client`, `--resources` and `--instance` also read `WAFFY_ENGINE_CLIENT`,
`WAFFY_ENGINE_RESOURCES` and `WAFFY_INSTANCE_DIR`, and `WAFFY_ENGINE=native`
switches the default engine.

The engine clone, Mojang's server jar and every prepared file stay out of version
control — see `rust-port/.gitignore`. Saturn ships no Minecraft content and reads
only a copy you already own; the same goes for this launcher.

## Next steps

1. **Wire the UI to the core.** Add Tauri and expose `scan()` and `launch()` as
   commands. The HTML is already shaped around `VersionSummary`.
2. **Asset repair.** `missing` is reported but nothing downloads yet. A repair
   pass against `piston-meta` would fix a half-downloaded install.
3. **Server ping.** The UI shows "offline mode" statically; a real status ping
   would make it honest.
4. **A native instance layout.** `--instance` defaults to the `.minecraft` folder;
   Saturn expects one folder per instance with its own `saves/` and `options.txt`.

## Licence

MIT for this code. Minecraft is Mojang's; this launcher ships no game files and
reads only what you already installed.
