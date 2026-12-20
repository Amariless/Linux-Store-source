# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

(Tauri 2 desktop app for Linux: a WebKitGTK webview with a Svelte 5 frontend and a Rust backend. It ships as a single window with its own title bar, so it follows web rules inside a native desktop shell.)

## Users

Two kinds of users, weighted equally:

- **People new to Linux** who want to install, update and remove apps without a terminal and without breaking their system.
- **Experienced Linux users** (the author on CachyOS + KDE Plasma Wayland is the reference) who want the same ease but also want to see the details: the exact command, the signing key and fingerprint, the repository, the dependencies.

The job: find an app, understand where it comes from and whether it can be trusted, install it, keep it updated, and remove it cleanly, including everything it left behind.

The interface has to stay simple for the first group while keeping the details one step away for the second. Technical facts are never hidden, but they are not the first thing anyone has to read.

## Product Purpose

One store for every source a Linux system has: the distro's official repositories (pacman, APT, DNF), Flathub, and local files (AppImages and signed packages). It searches, shows, installs, updates and uninstalls apps from all of them, and security comes first.

It succeeds when a user can install or remove any app without opening a terminal, always knows what is about to happen to their system, and never ends up with unsigned software or leftover files they did not knowingly choose.

## Positioning

What it does differently from KDE Discover and GNOME Software:

1. **Visible security.** Before any install the user sees the origin, version, signing method, key fingerprint, size, dependencies, Flatpak permissions and the exact command. If a source cannot verify signatures, the install is blocked and the reason is shown. The one exception is the GitHub tab, where almost nothing is signed: there the user is warned, sees what could be checked, and decides.
2. **One card per app.** The same app from the native repo, Flathub, the AUR or an AppImage appears once. The user can switch between sources on the detail page and compare the reviews for each.
3. **Speed and design.** Search is instant because it runs against a local SQLite FTS5 index with no network calls. The UI follows the system palette (Caelestia Material 3 scheme, live) and the system light or dark mode.
4. **Local apps handled properly.** AppImages and loose packages are installed into known places with launchers and icons. They are uninstalled with their related files (config, cache, data) sent to the trash, and leftovers from apps removed elsewhere can be cleaned up.

## Operating Context

- **Primary environment:** CachyOS (Arch family), KDE Plasma on Wayland, NVIDIA GPU, Caelestia shell palette. This is the only setup tested on a real system.
- **Other distros:** Debian/Ubuntu and Fedora families have code paths and tests with sample output, but they are untested on real systems. Any other distro gets Flathub only.
- **Privileges:** root only through polkit (`pkexec`). Flatpak uses its own polkit.
- **Typical flows:** browse Explore (app of the day, weekly picks, trending, categories) → open a detail page → install dialog → jobs panel with live progress. Other flows: Installed (including "Tus apps" and leftovers), Updates ("Actualizar todo" on Arch, never partial), install from file by picking or drag-and-drop, and settings.
- **Updates to the store itself:** signed GitHub releases (minisign), checked when the app opens and every 6 hours.

## Capabilities and Constraints

Hard constraints future work must preserve:

- **Commands:**
  - Never run `curl | bash`, downloaded scripts, or commands built from web or metadata text.
  - A command is always a fixed absolute binary plus an array of arguments, with no shell and `--` before the target. Names and IDs are validated strictly.
  - The frontend only sends `source + id`, never commands.
- **Signatures:** a source that cannot verify signatures must not install. The error must be shown.
  - Only exception, decided by the owner on 2026-12-20: files reached through the GitHub tab. The user must tick a box first. Files opened from disk still follow the rule.
  - Never present a project as safe. No service certifies that; show only what each one actually says.
- **Privileges:** never ask for or store passwords. Root goes through polkit only.
- **Network:**
  - HTTPS only, with verified certificates (rustls), to an allowlist: flathub.org, dl.flathub.org, odrs.gnome.org, and github.com for the store's own releases.
  - The GitHub tab adds api.github.com and GitHub's file hosts, api.scorecard.dev, hashlookup.circl.lu and, only when the user downloads one, public hosts linked from a README. Its front page and filters come from a project list embedded in the app (`src-tauri/data/github.jsonl`, refreshed with `scripts/github-catalog.py` before each release), so browsing costs no GitHub requests; icons come from raw.githubusercontent.com, avatars.githubusercontent.com and dl.flathub.org. Nothing is contacted until the tab is used; after that, only api.github.com, once a day per AppImage installed from it, to announce new versions.
  - No telemetry, no accounts, no third-party cookies.
  - Images pass through the backend's `media://` protocol, and the CSP enforces this.
- **Dependencies:** minimal, and each crate or npm package is reviewed. There are no UI, icon or animation libraries: everything is Svelte and CSS.
- **Removing local apps:** files go to the freedesktop trash, never a permanent delete. User data under `~/.local/share` is unchecked by default.
- **Arch:** no partial upgrades.
- **Language:** the UI is in Spanish today, and future work should keep strings easy to translate later (preparar traducciones).
- **Not supported yet:** Snap and installing from the AUR. `.deb` files and Flatpak bundles are refused with an explanation.

## Brand Commitments

- **Name:** Linux Store.
- **Icon:** Twemoji "package" 📦 (CC BY 4.0, credited in the About dialog and in CREDITS.md).
- **Voice:** plain, direct Spanish. It explains what will happen and why, without jargon for its own sake, and states facts honestly ("sin probar en un sistema real").
- **Look:** follows the user's system: the Caelestia Material 3 palette, light or dark from the system, and title-bar buttons in the same order as KWin or GNOME.

## Evidence on Hand

- Real catalog data from the user's system (pacman sync DBs, Flathub API, AppStream) and ODRS reviews.
- Screenshots and icons come from Flathub and AppStream through the media cache.
- There are no testimonials, user counts or press, and none should be invented.

## Product Principles

1. **Show before acting.** Nothing changes on the system until the user has seen what will change, where it comes from and how it is verified.
2. **Refuse rather than risk.** If something cannot be verified, the answer is a clear "no" with the reason, not a warning to click through.
3. **Simple first, details one step away.** The default view works for someone new to Linux. Every technical fact stays reachable for those who want it.
4. **One app, one place.** Merge sources into a single identity, and let the user choose the source deliberately.
5. **Leave the system clean.** What the store installs, it can fully remove, and it says plainly what stays behind.

## Accessibility & Inclusion

- **WCAG AA:** contrast and minimum sizes in both light and dark modes. This includes the user's live Caelestia palettes, which the store does not control, so contrast must hold for whatever palette the system provides.
- **Full keyboard use:** everything works without a mouse, with visible focus. Mouse back/forward buttons and Alt+arrows navigate history.
- **Respect `prefers-reduced-motion`.**
- **Strings ready for translation:** avoid building sentences by concatenating fragments, and leave room for longer text.
