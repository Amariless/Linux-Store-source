# Changelog

## 1.7.0

- Settings: a panel that drops down from the title bar, with its own title bar and tabs, replaces the old box. Every setting is still there.
- itch.io: an optional checker, off by default (Settings, itch.io). It adds a "Check itch.io" button to the tab that works even if the rest of the tab is broken, and tells you in plain words what works, what fails, what you'll notice and what to do. You can copy the report. It only looks: it doesn't use your account or touch your games.
- A refresh button in Explore, GitHub, itch.io, CurseForge and Installed. The list stays in place while it works.
- itch.io: opening your profile no longer flashes loading placeholders when your account has no games.

## 1.6.5

- Installed: your Steam and Epic Games games now have their own section, with buttons to open them, open their folder or uninstall them. Opening and uninstalling go through Steam or Epic Games.
- Installed: programs in your home folder can now be removed, not only AppImages, when the app can tell which files are theirs. As before, everything goes to the trash and you see the list first.
- Installed: apps that Flathub no longer offers show their icon again.

## 1.6.4

- The button that opens a program's folder is now on every installed app: in the whole Installed list and on each app's page, for your distribution's packages, Flathub and the other sources, and on the page of itch.io games.
- It opens your file manager with the program already selected, when the file manager can do that.
- Installed: names have more room in a small window.

## 1.6.3

- Installed: a new button opens the folder where a program lives, for your AppImages and other programs in your home folder, and for itch.io games, where it was hidden in Options.
- Installed: in a small window, the names of your apps and games are no longer cut down to a few letters.

## 1.6.2

- Idle: the window no longer uses the processor while nothing is happening. Loading placeholders in tabs you weren't looking at kept it redrawing 60 times a second.
- Installed: long lists open and filter at once instead of taking a couple of seconds, scroll smoothly and use less memory.
- The first start shows apps sooner, later ones check your installed packages with about half the work, and saving the catalog writes far less to disk.

## 1.6.1

- Updates: "Update all" turns off once everything in that group is already queued, and while it runs you can't queue the same apps again one by one. It used to start an extra process with nothing left to do.
- Updates: apps waiting their turn say "Queued" instead of "0 %", and an updated app leaves the list right away.
- Removing something from the queue takes effect at once, instead of when the running task finishes.

## 1.6.0

- Faster: the home page opens about 15% sooner than in 1.5.0, opening the GitHub tab no longer freezes the window for a moment, and the itch.io tab shows what it already had at once and updates it in the background.
- itch.io: with your account, search finds games by name, not just by genre.
- itch.io: ratings on every card, and a filter by rating. itch.io has no such filter, so the app checks each game the first time it appears.
- itch.io: games for adults appear with their cover blurred, and the app asks before opening one or listing them. You can hide them, blur them, show them, or show just one game, and change it later in Settings.
- itch.io: a "See all games" button at the end of the tab.
- Wishlist folders: group anything you saved, from any store, in folders of your own.
- GitHub: the warning about unsigned projects goes away while you only list signed ones.
- Click an author's name to see everything else they have in that store: apps from your distribution, Flathub and elementary, GitHub projects, itch.io games and CurseForge mods.
- itch.io: when the site fails for a moment, the app tries again on its own before showing an error.
- itch.io: if searching by name fails or itch.io changes its answer, the app goes back to searching by genre and says so.
- Closing the window while something is being installed no longer cuts it off: the app asks, and can hide and close by itself when it's done. If something fails, the window comes back.
- itch.io: an installation cut off by a power failure or a crash no longer leaves files behind, and a game whose update was cut off says so until you update it again. Games that come with read-only folders can now be uninstalled.
- AppImages: replacing an old version no longer removes it until the new one is in place. Removing one that can't go to the trash (it's on another disk) keeps its launcher and tells you why.
- Closing the download window during an installation no longer deletes the file being installed.
- In the itch.io genre list only one row is highlighted at a time, and the keyboard focus ring is no longer cut off or missing in shelves and in Installed. Escape closes only the window on top.
- Error log: what failed and when is kept in a small file on your computer, without keys or your user folder. Error messages and Settings have a button that opens its folder.

## 1.5.0

- Wishlist: press the heart on any card or app page to keep it, from every store. The list is grouped by store, works offline and is saved only on your computer.
- itch.io: paid games you don't own now say Buy, with the price, and open their page in your browser. If there is a demo, you can install it. Games that run in the browser say so.
- itch.io: your profile, with your picture, your public page and your purchases, instead of just a sign-out button.
- itch.io: choose platforms (only Linux by default), a price or a maximum price, and as many genres as you like out of more than 800, with a search box and sorted by use or by name. Filters add up, are remembered, and can be cleared in one click.
- itch.io: searching by name found almost nothing, because its installer only looks through games it already knows. The search now shows the matching genre and your own games, and opens itch.io's own search for the rest.
- Enlarge the icon or cover of anything, in every store. Escape now closes only the enlarged picture, not the page behind it.
- Windows adapt to your screen: they fit on small, scaled and multiple screens, including the window for the itch.io site.
- The GitHub filter and the CurseForge sort order are remembered.

## 1.4.0

- New itch.io tab: browse games and game-making tools with a Linux version, filter by genre, price, order and tag, and install, play, update and uninstall them. Browsing needs no account; itch.io requires a free one to install. Games open in a sandbox that can't see your files, and still open if itch.io or its installer stop working. If itch.io changes, the tab reads it another way, picks up signed fixes on its own and, as a last resort, offers the itch.io site in a window of its own, where downloads can be installed too.
- If itch.io changes or fails, its tab says what happened and what you can do. The rest of the store is not affected.
- New source: elementary AppCenter. Its apps are signed and work on any distribution with Flatpak. If an author suggests a price, it is shown next to a button to support them; it is always optional.
- New AppImageHub list in the GitHub tab, with abandoned projects kept apart and a filter for signed ones.
- The app page now shows clearly who signed the app, or warns that nobody did.
- Choose which stores to see in Settings. Hiding one doesn't remove anything you installed from it, and a hidden store no longer uses the internet to load its lists.
- CurseForge, provisional and turned off: mods and add-ons for games. It only works with a CurseForge API key of your own, added in Settings. Downloads are checked against CurseForge's SHA-1, go to the folder you choose, and never replace or delete a file Linux Store didn't put there. If an author doesn't allow downloads from other apps, it opens their page instead.
- Sturdier when a store changes or fails: a broken, empty, cut-off, huge or very slow answer no longer replaces the last good list, loses what you have installed or closes the app. If one tab fails, the others keep working.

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
