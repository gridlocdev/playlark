# Changelog

## Unreleased

- Quitting the desktop app right after favouriting a song or changing the queue keeps the change. The window now waits for the app's last saves, for up to 2 seconds, before it closes.
- ⌘↩ (Ctrl+Enter) saves Song Info, or closes Settings, from any field in it. It does what a click on **Save** does: nothing while Save is greyed out, and a wrong track number is named instead of saved. It never answers a question that writes over something, such as **Keep Mine** for a playlist changed elsewhere.
- Shift+F10 or the Menu key opens the song list's menu for the selected songs, under the cursor row.
- Firefox and Safari open a music folder in the browser build too, through the browser's folder picker.
- Safari: Tab stops on every button and menu, a clicked button has the keyboard, a tap plays a song on a phone, and Backspace never leaves the app.
- Safari: M4A songs with no iTunes gapless data no longer lose up to 20 ms at the start, and mono MP3s no longer lose 12 ms.
- Linux: in WebKit browsers such as GNOME Web, gapless MP3s no longer start 12 ms late after the song before, and M4As no longer repeat a sample where they join.
- **Press a Shortcut…** in the Keyboard Shortcuts window (⌘/) shows which command a key runs, without running it. Esc or **Stop** ends it, and it ends by itself after 30 seconds without a key.
- Keyboard focus is drawn by the app in one ring, in light and dark. The song list rings the row the arrow keys move from, album covers, artists and subfolders are one Tab stop each with the arrow keys inside, and closing a dialog puts focus back on the song or album it was opened from, even when it was opened from ⌘K.
- The desktop app is built with Tauri instead of Electron. It runs in the system's own web view, so it is a fraction of the size, and it opens your folder, settings, library, window and zoom as they were. On a Mac it needs macOS 15.4 or later.
- On the Mac, ALAC songs play. MP3 sound inside an M4A or WAV file no longer does, HE-AAC v2 plays in mono, and 5.1 AAC plays with its channels in the wrong places.
- If you build Playlark yourself, `just install-desktop` offers to quit a running copy and opens it again after installing.

## 1.0.0 (2026-11-22)

The first release of Playlark, a music player for a folder of your own music files. It runs as a desktop app, in the browser and from a small server on your NAS.

### What's new

- **Your folder is the library.** Open a folder and Playlark lists every MP3, FLAC, M4A (AAC and ALAC), Ogg Vorbis, Opus and WAV file in it, from the files' own tags. Nothing is imported or copied, and the library opens at once the next time.
- **Gapless playback.** Each song starts on the exact sample the last one ends, so live albums and mixes play without a gap. ReplayGain evens out loudness, and an optional crossfade blends songs from different albums.
- **A queue you can see and change.** Playing a song queues the list from there. Drag to reorder, use **Play Next** and **Add to Queue**, and turn on **Shuffle**, **Loop This Song** or **Loop Queue**. The queue comes back paused on the same song and second next time.
- **Browse and search.** Albums, Artists and Folders pages with covers, a sortable Songs list, and search (⌘F) that ignores case and accents.
- **Playlists.** Every `.m3u8` and `.m3u` file in the folder shows in the sidebar. In the desktop app and on the NAS server you can make, fill, reorder, rename and delete them, with Undo.
- **Favourites and play counts.** Mark songs with ♥, and find them under **Favourites**, **Recently Added** and **Most Played**.
- **Song Info (⌘I).** See a song's tags, cover and file details. In the desktop app and on the NAS server you can edit tags and covers for one song or many. Each file is checked after writing, the original goes to the trash, and ⌘Z puts it back.
- **Keyboard first.** ⌘K runs any command by name, and ⌘/ lists every shortcut. Media keys and the lock screen work too.
- **Play from your NAS.** The server serves your music folder and the player to any browser on your network, shares favourites and play counts between devices, and has a Docker image you build from the source. It has no sign-in, so keep it on a network you trust or behind a login. On a phone it has a tab bar, a full-screen player and **Add to Home Screen**.
- **Settings (⌘,).** Light, Dark or System appearance, ReplayGain, crossfade and rescan on start.
- **The `playlark` command.** List, search and check your library, edit tags and playlists, and play songs from a terminal, with `--json` output for scripts.
