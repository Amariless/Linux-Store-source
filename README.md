<p align="center">
  <img src="docs/banner.png" alt="Linux Store" width="100%">
</p>

> **Looking for the app?** Download it from **[Amariless/Linux-Store](https://github.com/Amariless/Linux-Store/releases/latest)**. This repository holds the source code.

<p>
  <img src="https://img.shields.io/badge/license-MIT-7fbbb3" alt="MIT license">
  <img src="https://img.shields.io/badge/Tauri-2-3d444d" alt="Tauri 2">
  <img src="https://img.shields.io/badge/Rust-backend-3d444d" alt="Rust">
  <img src="https://img.shields.io/badge/Svelte-5-3d444d" alt="Svelte 5">
</p>

Linux Store is an app store for Linux: one window to find, install, update and remove apps from the distribution's repositories, Flathub, elementary AppCenter, snap, GitHub projects and itch.io. CurseForge is included but turned off. The backend is Rust on Tauri 2; the interface is Svelte 5.

## How it works

```mermaid
flowchart LR
  UI["src/<br/>Svelte 5 interface"]
  CMD["commands.rs<br/>Tauri commands"]
  IDX["index.rs<br/>SQLite FTS5 catalog"]
  SRC["sources/<br/>pacman, apt, dnf,<br/>zypper, flatpak, snap"]
  ITCH["itch/<br/>itch.io: lists, butler,<br/>sandboxed games"]
  JOBS["jobs.rs + exec.rs<br/>task queue,<br/>commands without a shell"]
  GH["github/<br/>catalog, releases,<br/>README, checks"]
  NET["http.rs + media.rs<br/>HTTPS (rustls),<br/>media:// images"]
  UI -- "source + id" --> CMD
  CMD --> IDX & SRC & JOBS & GH
  UI --> ITCH --> NET
  SRC --> IDX
  GH --> NET
  CMD --> NET
```

- **One catalog.** `distro.rs` reads `/etc/os-release` and picks the native source. Each source in `sources/` loads its packages and AppStream data (`appstream.rs`, and `dep11.rs` for Debian's YAML) into a local SQLite FTS5 index, so search works offline. The same app from different sources is merged by AppStream id or by name.
- **The interface only sends `source + id`.** The backend looks the id up in its own index and builds the command itself: an absolute path, a fixed list of arguments and `--` before the target. Package names and app ids are validated; nothing goes through a shell.
- **Signatures first.** Before planning and again right before installing, the backend checks that the source requires signatures: pacman `SigLevel`, APT `trusted=yes` / `allow-insecure`, DNF and zypper `gpgcheck`, and the Flathub remote's GPG settings. If not, the install is blocked.
- **Root only through polkit** (`pkexec`); Flatpak uses its own polkit rules.
- **Network.** HTTPS only, with verified certificates. Images go through the backend's `media://` protocol, so the WebView never contacts third parties, and the CSP enforces it.
- **GitHub is the exception**, because almost no project signs its files: the file type is decided by its content, the SHA-256 is compared with GitHub's, the hash is looked up in CIRCL hashlookup, and the user always has to tick a box. The home page comes from a list of about 2,000 projects shipped with the app (`src-tauri/data/github.jsonl`).
- **AppImageHub** is a second list in the GitHub tab (`src-tauri/data/appimagehub.jsonl`), made with `scripts/github-catalog.py appimagehub`.
- **itch.io is kept apart** in [`itch/`](itch/LEEME.md), backend and interface, because it depends on a service and a program (butler) that can change. That folder has its own guide, a check against the live service and tests with a fake server.
- **CurseForge is provisional and off**, in [`curseforge/`](curseforge/LEEME.md). It only uses the official API with a key each user adds in Settings; no key ships with the app. While it is off, it makes no requests and its interface isn't loaded.
- **A store can fail without breaking the rest.** Every answer is checked before it is used or saved, with size and time limits (`appstream.rs`, `github/`, `itch/`, `curseforge/`). Lists of installed things keep a previous copy and any entry they don't understand (`keep.rs`), a panic only stops its own task, and each tab has its own error boundary (`Safe.svelte`). Data files for itch.io and CurseForge can be corrected remotely with a signed fix (`fixes.rs`). The `respuestas_rotas` tests cover each store.

## Build it

You need Node.js, a stable Rust toolchain, WebKitGTK 4.1 and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/). To run it you also need `flatpak` and a polkit agent.

```bash
npm install
npm run tauri dev               # run in development
npm test                        # Rust tests: command building, source checks, parsers
npm run check                   # Svelte and TypeScript checks
npx tauri build --no-bundle     # optimized program in src-tauri/target/release
```

Tests that drive the real app in an invisible session, with a home folder of their own and fake servers:

```bash
python3 scripts/prueba-interfaz.py src-tauri/target/release/linux-store   # covers and wishlist
python3 scripts/prueba-ventana.py src-tauri/target/release/linux-store    # window size on several screens
python3 itch/pruebas/interfaz.py src-tauri/target/release/linux-store     # itch.io
python3 curseforge/pruebas/interfaz.py src-tauri/target/release/linux-store   # CurseForge
```

Read-only tests against the real system (catalog, signatures and an install plan for GIMP):

```bash
cd src-tauri && cargo test -- --ignored --nocapture sistema_real
```

`scripts/build-portable.sh` builds the released files inside an Ubuntu 22.04 container (`packaging/build/Dockerfile`), so they run with glibc 2.35 or newer, and refuses a binary that needs more.

## Project layout

```
src/                     Svelte 5 interface
├── pages/               Home, Explore, Search, GitHub, Installed, Updates
├── components/          app cards, app page, install and remove dialogs, welcome, settings
├── lib/                 store, Tauri API wrappers, i18n, themes
└── locales/             translations (the Spanish text is the key)
itch/                    everything about itch.io, with its own guide (LEEME.md)
curseforge/              everything about CurseForge (provisional, off), with its own guide
src-tauri/
├── src/sources/         pacman, apt, dnf, zypper, flatpak, elementary and snap
├── src/github/          catalog, release assets, README, update tracking
├── src/index.rs         SQLite FTS5 catalog
├── src/jobs.rs          task queue with live progress
├── src/exec.rs          command execution without a shell
├── src/pgp.rs           signature and keyring checks
├── src/reviews.rs       ODRS ratings and reviews
├── src/selfupdate.rs    signed self-update from the downloads repository
└── data/github.jsonl    the GitHub tab's project list
packaging/               .desktop file, build container and AppImage fix
scripts/                 release, portable build, benchmark, GitHub catalog and translation tools
```

## Speed

Linux Store 1.4.0 with a catalog of 4,096 apps (20,213 packages from the CachyOS repositories, Flathub and elementary AppCenter):

| | Median | Range |
|---|---|---|
| Open, until the first apps show | 546 ms | 484–632 ms |
| First search, right after opening | 86 ms | 74–97 ms |
| Each further letter typed | 65 ms | 59–107 ms |
| Memory after opening | 297 MB | 294–397 MB |
| Memory after searching and scrolling | 455 MB | 439–549 MB |

- **Scrolling** through the list of all apps: a median of 16 ms per frame, with 2.4% of the frames late and the worst at 68 ms.
- **First launch ever**, with the catalog still to be built: 1.8 s, measured once.
- Both search times include the 40 ms the app waits in case you type another letter. Memory is PSS and counts the WebKit processes. During the first seconds the update check adds some more: about 80 MB with pacman.
- **Stores you hide cost nothing**: hiding GitHub, itch.io, elementary and AppImageHub made no requests to itch.io and used about 50 MB less than visiting them all.

Measured on 24 December 2026 on a Ryzen 7 8700F with 62 GB of RAM, CachyOS and kernel 7.4, opening the app 10 times in an invisible 1280×800 screen (`kwin_wayland --virtual`). A slower computer will give higher figures. To repeat it on yours:

```bash
scripts/benchmark.py path/to/linux-store
```

## Releases

`scripts/release.sh <version> "<notes>"` builds the single binary, the AppImage, the `.deb` and the `.rpm`, signs the first two, verifies the signature the same way the app will, and publishes them to [Amariless/Linux-Store](https://github.com/Amariless/Linux-Store) under fixed names. Refresh the GitHub tab's list first with `python3 scripts/github-catalog.py`.

## Local data

- `~/.local/state/linux-store/registro.log`: what failed and when, without keys. At most 1 MB, and never sent anywhere.
- `~/.cache/linux-store/index.sqlite`: the catalog. Only a cache; safe to delete.
- `~/.cache/linux-store/media/`: icons and screenshots, at most 400 MB, and anything unused for 90 days is removed.
- `~/.config/linux-store/settings.json`: preferences.
- `~/.config/linux-store/curseforge.clave`: your CurseForge key, if you add one (mode 600).
- `~/.local/share/linux-store/`: what was installed from GitHub, itch.io and CurseForge.
- `~/.local/share/linux-store/deseados.json`, `deseados-carpetas.json` and `deseados/`: your wishlist, its folders and its icons.
- `~/.local/share/linux-store/odrs.json`: the random identifier that signs your reviews (mode 600).

## License

Linux Store's own code is under the [MIT license](LICENSE). The app icon is the "package" emoji from [Twemoji](https://github.com/jdecked/twemoji), © Twitter, Inc. and other contributors, under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/); see [CREDITS.md](CREDITS.md) for the changes made to it.
