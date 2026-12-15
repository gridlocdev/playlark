# Development

Playlark is a TypeScript pnpm workspace. One Preact build runs in the browser, inside the desktop app and from the NAS server. The desktop app is a small Rust program around the system's web view ([Tauri](https://tauri.app)). [Architecture](architecture.md) explains the layout, and the [product requirements](plans/prd.md) say exactly how everything behaves.

## Getting set up

You need Node 22.18 or later, pnpm (through corepack) and [just](https://github.com/casey/just). Run `just` on its own to list every recipe. The desktop app also needs [Rust](https://rustup.rs) 1.94 or newer and [what Tauri needs on your system](https://tauri.app/start/prerequisites/).

```bash
just setup   # corepack enable, then pnpm install
```

### Running it

| Recipe | What it runs |
| --- | --- |
| `just run-web` | The web client on http://localhost:5173 with hot reload; it opens a folder you pick |
| `just run-server [dir]` | The NAS server on http://localhost:8830, serving the built client and a music folder (the fixtures by default) |
| `just run-web-nas` | The web client with hot reload, its API proxied to `just run-server` |
| `just run-desktop` | The desktop app (builds the web client first) |
| `just run-desktop-headless` | The desktop app with `--headless`: no window, Dock icon, sound or dialog, on `./.headless-data`, playing the fixtures, answering requests on stdin (below) |
| `just cli <args>` | The `playlark` command, from source: `just cli --dir ~/Music check` |
| `just drive <steps>` | The web client in a headless browser, for a quick look: `just drive "cmd:Show Queue" shot:queue` |

The desktop app takes these settings from the environment:

| Variable              | What it does                                           |
| --------------------- | ------------------------------------------------------ |
| `PLAYLARK_MUSIC`      | The music folder, instead of the one chosen in the app |
| `PLAYLARK_USER_DATA`  | The profile folder (settings, window state)            |
| `PLAYLARK_HEADLESS=1` | The same as `--headless`                               |

The server takes `--dir`, `--port`, `--host` and `--no-auth`, or `PLAYLARK_MUSIC`, `PLAYLARK_PORT` (8830), `PLAYLARK_HOST` (127.0.0.1), `PLAYLARK_NO_AUTH`, `PLAYLARK_HOSTS` and `PLAYLARK_STATIC`. It has no accounts: on an address other machines reach it only starts with `--no-auth`, behind a reverse proxy that asks for a login.

## Checking your work

GitHub Actions (`.github/workflows/check.yml`) runs `pnpm check` and the browser scenarios, in Chromium and WebKit, on every push to `main` and every pull request. The desktop scenarios run locally only.

```bash
just check        # everything CI runs: format, lint, typecheck, tests, build, the desktop app's Rust code
just test         # the tests once (pass a file or -t "name" to narrow them)
just check-arch   # the architecture rules only
just e2e          # browser scenarios against the built web client and the server
just e2e-webkit   # the same on WebKit, the engine of Safari and of the desktop app on macOS and Linux
just e2e-desktop  # the desktop app, headless, on throwaway profiles
```

`just check` must pass before every commit. The browser scenarios run on port 8831, on a copy of `e2e/fixtures/basic` in `.e2e-data`.

Playwright can't attach to the desktop app, so a debug build answers requests on its stdin: each line is one, such as `{"id":1,"op":"eval","arg":"document.title"}`, and each line of its output is an answer. `e2e/desktopApp.ts` sends them, and `e2e/desktopPage.ts` finds the page's rows, buttons and fields. Outside Chromium, which is muted by itself, every check runs `e2e/quiet.js` in the page first: songs play for real through a gain of 0, and the page's media session goes to the check instead of the system's Now Playing.

## Audio fixtures

The tests use short generated tones with made-up tags, never real music. `just fixtures` regenerates them with ffmpeg; commit what it writes.

## Packaging

```bash
just build-desktop        # the desktop app for testing (a debug build, not packaged)
just package-desktop      # .dmg and .zip on macOS, .exe on Windows, AppImage on Linux, in apps/desktop/release
just package-desktop-dir  # the .app only (macOS), faster
just install-desktop      # macOS: package and copy to /Applications; the old copy goes to the Trash. If Playlark is running, it asks to quit it and reopens it after
```

- The package is signed ad hoc so it runs on Apple silicon. Swap `signingIdentity` in `apps/desktop/src-tauri/tauri.conf.json` for a Developer ID to distribute it.
- The release build has no developer tools, and the channel the checks use (`checks.rs`) is in debug builds only. To check a package, run `codesign --verify --deep --strict` on the app.
- Formats are decoded by the system's web view: Core Audio on macOS, WebView2 (Chromium) on Windows, and WebKitGTK with the GStreamer plugins you have installed on Linux.

## App icon

`assets/icon.svg` is the source of every icon. After changing it, run `just icons` (needs Inkscape; `icon.icns` needs macOS) and commit what it writes: `apps/desktop/build/icon.{icns,ico,png}` and the web app's icons in `apps/web/public`.

## Docker

`docker build -t playlark .` builds the NAS image: it builds the web client, then runs the server from source with no dependencies outside the workspace. `compose.example.yaml` shows how to run it; see [Running on a NAS](guides/nas.md).
