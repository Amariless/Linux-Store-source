# Changelog

## 1.4.0

- New itch.io tab: browse games and game-making tools with a Linux version, filter by genre, price, order and tag, and install, play, update and uninstall them. Browsing needs no account; itch.io requires a free one to install. Games open in a sandbox that can't see your files, and still open if itch.io or its installer stop working. If itch.io changes, the tab reads it another way, picks up signed fixes on its own and, as a last resort, offers the itch.io site in a window of its own, where downloads can be installed too.
- If itch.io changes or fails, its tab says what happened and what you can do. The rest of the store is not affected.
- New source: elementary AppCenter. Its apps are signed and work on any distribution with Flatpak. If an author suggests a price, it is shown next to a button to support them; it is always optional.
- New AppImageHub list in the GitHub tab, with abandoned projects kept apart and a filter for signed ones.
- The app page now shows clearly who signed the app, or warns that nobody did.
- Choose which stores to see in Settings. Hiding one doesn't remove anything you installed from it.

## 1.3.1

- The pointer now turns into a text cursor over any text you can select, such as descriptions, reviews, versions, logs and commands. More of it can be selected and copied.
- Selecting text in a dialog and releasing the mouse outside it no longer closes the dialog.
- Smoother scrolling through long lists of apps.
- Updated two components, cookie and rustls, that had security advisories.

## 1.3.0

- Works on openSUSE Leap and Tumbleweed, and with snap apps if your system has snap.
- New welcome screen inside the window: pick your language and theme, see where apps come from, or skip it.
- New System theme that follows your desktop's colors and updates as you change them. Light and dark are still there.
- Fixed installing from Fedora's repositories, which could fail with "unknown repository".
- Fixed the signature check on Fedora 45, which keeps its repositories in a new folder.
- Removing a Flathub app also removes the components nothing else uses. This can free several gigabytes.
- If another program is installing something, Linux Store waits instead of failing.
- Common errors are explained in your language, with the original message below.
- Tells you when a restart is needed to finish an update.
- Flags installed Flathub apps that are no longer maintained.
- On read-only systems such as Silverblue or SteamOS, only shows what can be installed there.
- The AppImage is smaller.
