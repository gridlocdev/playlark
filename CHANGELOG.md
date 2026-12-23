# Changelog

## 2.0.0 (2026-12-22)

### Before you update

- **The Mac app needs macOS 15.4 or later.** It was macOS 13. On an older macOS, stay on Playlark 1.0.0.
- **A few kinds of audio file change in the Mac app.** MP3 sound inside an M4A or WAV file no longer plays, HE-AAC v2 plays in mono, and 5.1 AAC plays with its channels in the wrong places.
- **On Linux, the desktop app plays what your system can.** It now uses the GStreamer plugins you have installed, so a format without its plugin won't play.
- **Building the desktop app needs Rust.** Install [Rust](https://rustup.rs) 1.94 or newer and [what Tauri needs on your system](https://tauri.app/start/prerequisites/) first.

### What's new

- **Open a music folder in Firefox and Safari.** The browser version now works there too, through the browser's own folder picker. You pick the folder again on each visit, and tags and playlists can't be edited there, as in Chrome and Edge.
- **Apple Lossless on the Mac.** ALAC songs now play in the Mac app.
- **Find out what a key does.** In the Keyboard Shortcuts window (⌘/), click **Press a Shortcut…** and press any key: the window shows which command it runs, without running it. Esc or **Stop** ends it, and it ends by itself after 30 seconds without a key.
- **⌘↩ saves from any field.** ⌘↩ (Ctrl+Enter) saves Song Info, or closes Settings, from any field in it. It does what a click on **Save** does: nothing while Save is greyed out, and a wrong track number is named instead of saved. It never answers a question that writes over something, such as **Keep Mine** for a playlist changed elsewhere.
- **Open the song menu from the keyboard.** Shift+F10 or the Menu key opens the song list's menu for the selected songs.

### Improvements

- **A much smaller desktop app.** It runs in the system's own web view instead of bringing a copy of Chromium, so it is a fraction of the size. It opens your folder, settings, library, window and zoom as they were.
- **You can always see where the keyboard is.** One focus ring shows it, in light and dark. The song list rings the row the arrow keys move from, and album covers, artists and subfolders are one Tab stop each with the arrow keys inside. Closing a dialog puts focus back on the song or album it was opened from, even when it was opened from ⌘K.
- **Song Info, Settings and album pages fit a phone.** Each label sits above its field, Song Info shows the cover above the tags, the album grid fits two covers across, and an album's **Shuffle** button stays on screen.
- **Controls match the rest of the app.** Dropdowns, checkboxes, the seek and volume sliders and the search box's clear button have Playlark's own look in light and dark, and scroll bars are thinner.
- **Buttons that can't do anything look it.** Disabled buttons are faded. **Play** and **Shuffle** are off when nothing on the page can play, and so is **Remove** in Song Info when a song has no cover.
- **Playlists count their missing songs.** A playlist reads "2 songs · 1 missing", for example, and a missing song no longer shows as Unknown Artist and Unknown Album.
- **Empty pages say what to do.** Favourites explains how to favourite a song, and a search that finds nothing says which fields it looks at.
- **⌘K starts with what you can do now.** Before you type, commands that can't run at the moment come last.
- **Easier to read.** The space bar is written **Space** in the Mac's shortcuts instead of a symbol, and a song's path in Song Info wraps between folder names.
- **Better with a screen reader.** Each row in the song list is named by its song's title, and the details line on an album, artist, playlist or search page is read with its heading.
- If you build Playlark yourself, `just install-desktop` offers to quit a running copy and opens it again after installing.

### Bugs fixed

- Quitting the desktop app right after favouriting a song or changing the queue keeps the change. The window now waits for the app's last saves, for up to 2 seconds, before it closes.
- The **Songs** heading in search results shows in full instead of being cut off.
- In Safari, Tab stops on every button and menu, a clicked button has the keyboard, a tap plays a song on a phone, and Backspace never leaves the app.
- In Safari, M4A songs with no iTunes gapless data no longer lose up to 20 ms at the start, and mono MP3s no longer lose 12 ms.
- In WebKit browsers on Linux, such as GNOME Web, gapless MP3s no longer start 12 ms late after the song before, and M4As no longer repeat a sample where they join.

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
