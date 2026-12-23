# Changelog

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
