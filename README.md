# Saturn Launcher

A Minecraft launcher for Windows, written in Rust.

![Saturn Launcher](docs/screenshot-play.png)

It runs two editions from the same window. **Saturn Edition** is Minecraft on an
engine written from scratch in Rust, so there's no Java involved at any point.
**Java Edition** is normal Minecraft, with Vanilla, Fabric and Quilt profiles
installed straight from the launcher and Forge/NeoForge installs picked up from
their own installer output.

Both editions use the same profile system. A profile is just a folder, so you
can point either edition at a world you already have.

## Download

Get the build for your machine from
[Releases](https://github.com/rhyssniffing-coder/saturn-launcher/releases) and run it. No
installer, no extraction step.

| File | For |
| --- | --- |
| `Saturn-Launcher-x64.exe` | most 64-bit Windows PCs, and ARM64 Windows through emulation |
| `Saturn-Launcher-x86.exe` | 32-bit Windows (Java Edition only) |

Each release includes a `checksums.txt` so you can verify the download first.

Settings, profiles and game data live in `%APPDATA%\Saturn` and whichever game
folder you choose in Settings. Nothing is written next to the executable unless
you put a `launcher.json` there yourself.

## Features

Saturn Edition ships with its mods and the cheat client built in. The in-game
menu has toggleable modules, keybinds and per-module settings, and it's the same
launcher UI you see out of game.

The mod manager pulls from Modrinth, resolves dependencies, and keeps a
separate mod folder per profile so two instances can run different mod sets.
Search results show project icons, compatibility and installed state, and a
version picker lets you install any build that fits the profile. CurseForge
works with your own API key. Saturn Edition has its own page for native packs,
resource packs and shaders, since its mods aren't Java jars.

Accounts are offline-only for now. You pick a username and the launcher derives
a stable offline UUID from it. Microsoft login isn't implemented.

Discord Rich Presence is owned by the launcher: "In the launcher" while the
window is open, "In game" once a session it started is running.

The interface is egui, with graphics and performance settings, UI scaling,
reduced-motion options and a session log viewer. The Settings page also writes
the active profile's `options.txt` / `saturn-graphics.txt` through performance
presets and sliders, and Java launches use tuned G1 defaults unless you pass
your own `-XX:` arguments.

## Updates

The launcher checks GitHub for a new release on startup. If there is one it
opens a small update popup with the new version and the short changelog, and
downloads in the background while you keep playing. A Saturn chip above
Settings keeps the progress bar in view on every page; **Restart to update**
appears there and in the popup when the new build is ready.

![Update downloading in the background](docs/screenshot-updating.png)

Releases can include a bsdiff patch next to the full binary. If your version has
one, only the changed bytes are downloaded; otherwise it falls back to the full
build.

## Building

Rust stable, edition 2024, so 1.85 or newer. On Windows you also need Visual
Studio Build Tools with the C++ workload and a Windows SDK. For ARM64 and x86
cross builds, add the matching MSVC component and:

```
rustup target add aarch64-pc-windows-msvc i686-pc-windows-msvc
```

Build and test the launcher:

```
cargo build --release -p saturn-launcher --bins
cargo test -p saturn-launcher
```

Three binaries come out of that: `saturn-launcher.exe` (windowed), `saturn.exe`
(command line) and `saturn-setup.exe` (per-user install with shortcuts).

The engine is a separate workspace, so launcher builds don't recompile it:

```
cd saturn
cargo build --release -p saturn-client
```

### Release builds

`crates/saturn-launcher/build.rs` embeds the runtime into the launcher so a
release executable is self-contained. Two environment variables control it.

`SATURN_BUNDLE_CLIENT` is the path to a built `saturn-client` binary. Without it
the build looks in `saturn/target/release` and `SaturnLauncher/`.

`SATURN_BUNDLE_EXPORTERS` is a compiled exporter bundle: a `manifest.json` plus
class files. Run the launcher's Saturn setup once on a machine with a JDK and the
bundle appears under `saturn/.local/exporters/<key>/`. Without it, setup
compiles the exporters itself and needs a full JDK on the player's machine.

For delta updates, `saturn-patch old.exe new.exe out.bsdiff` builds a patch
between two launcher binaries. Upload it as
`Saturn-patch-<old version>-<arch>.bsdiff` with arch as `x64`, `ARM64` or `x86`,
and launchers on that old version download only the patch.

`SaturnLauncher/publish-launcher.ps1` builds and deploys a per-user install on
Windows, including the icon and shortcuts.

## Repository layout

```
crates/saturn-launcher/   launcher: GUI, CLI, installer, mod manager, presence
saturn/                 native engine workspace (client, render, world,
                         protocol, mods, anticheat, prepare, …)
SaturnLauncher/           icon sources and the Windows publish script
docs/                    screenshots
```

## License

The launcher is GPL-3.0-only, see `LICENSE`. The vendored engine under
`saturn/` is MIT, see `saturn/LICENSE`.

Minecraft is a trademark of Mojang Synergies AB / Microsoft. Saturn is an
independent project and is not affiliated with or endorsed by Mojang or
Microsoft.
