// Runs in the page before its own scripts: gives it `playlarkNative` (apps/web/src/app/native.ts), the only way it
// reaches the desktop app. `__HOST__` is replaced by the version and the window style.
(() => {
  const host = __HOST__;
  // A command that fails answers with a string; the page expects an `Error`.
  const call = (name, args) =>
    globalThis.__TAURI_INTERNALS__.invoke(name, args).catch((e) => {
      throw new Error(String(e));
    });
  const tell = (name, args) => void call(name, args).catch((e) => console.error(`${name} failed:`, e));

  // Called by the Rust side as `__playlarkHost.command(id)`; the page listens with `onCommand(fn)`.
  const listeners = { command: [], fullScreen: [], closing: [] };
  const on = (event) => (fn) => void listeners[event].push(fn);
  const send = (event) => (value) => listeners[event].forEach((fn) => fn(value));
  Object.defineProperty(globalThis, '__playlarkHost', {
    value: Object.freeze({
      command: send('command'),
      fullScreen: send('fullScreen'),
      // The window is closing: the page saves what it holds, then says so, and the window goes.
      closing: () =>
        void Promise.allSettled(listeners.closing.map((fn) => fn())).then(() => tell('close_ready')),
    }),
  });

  // Bytes cross as they are, after a line of JSON with the rest of the call.
  const withBytes = (args, bytes) => {
    const head = new TextEncoder().encode(`${JSON.stringify(args)}\n`);
    const body = new Uint8Array(head.length + bytes.length);
    body.set(head);
    body.set(bytes, head.length);
    return body;
  };

  Object.defineProperty(globalThis, 'playlarkNative', {
    value: Object.freeze({
      version: host.version,
      chrome: host.chrome,
      setMenu: (items) => tell('set_menu', { items }),
      onCommand: on('command'),
      onFullScreen: on('fullScreen'),
      onClosing: on('closing'),
      folder: Object.freeze({
        current: () => call('current_folder'),
        choose: () => call('choose_folder'),
        useMusic: () => call('use_music_folder'),
      }),
      settings: Object.freeze({
        load: () => call('load_settings'),
        save: (text) => call('save_settings', { text }),
      }),
      revealSong: (path) => call('reveal_song', { path }),
      setAppearance: (appearance) => tell('set_appearance', { appearance }),
      listFiles: () => call('list_files'),
      index: Object.freeze({
        load: () => call('load_index'),
        save: (text) => call('save_index', { text }),
        saveCover: (id, mime, bytes) => call('save_cover', withBytes([id, mime], bytes)),
        pruneCovers: (keep) => call('prune_covers', { keep }),
        loadQueue: () => call('load_queue'),
        saveQueue: (text) => call('save_queue', { text }),
        loadStats: () => call('load_stats'),
        saveStats: (text) => call('save_stats', { text }),
      }),
      playlists: Object.freeze({
        write: (path, bytes, base) => call('write_playlist', withBytes([path, base], bytes)),
        rename: (from, to) => call('rename_playlist', { from, to }),
        trash: (path, base) => call('trash_playlist', { path, base }),
      }),
      songs: Object.freeze({
        replace: (path, bytes, expected) =>
          call('replace_song', withBytes([path, expected, bytes !== null], bytes ?? new Uint8Array())),
      }),
    }),
  });

  // The web view's own right-click menu (spelling, Cut, Copy, Paste) belongs on text. The page opens its menus
  // itself; anywhere else the web view would offer to reload the page.
  addEventListener('contextmenu', (e) => {
    const field = e.target instanceof Element && e.target.closest('input, textarea, [contenteditable]');
    if (!field && !getSelection()?.toString().trim()) e.preventDefault();
  });

  // With no title bar, the toolbar drags the window and a double-click on it does what the title bar's does. Styles
  // mark the places that drag (`--app-region: drag`) and the controls in them that don't (`no-drag`).
  if (host.chrome === 'unified')
    addEventListener('mousedown', (e) => {
      if (e.button !== 0 || e.defaultPrevented || !(e.target instanceof Element)) return;
      if (getComputedStyle(e.target).getPropertyValue('--app-region').trim() !== 'drag') return;
      e.preventDefault();
      tell(e.detail === 2 ? 'title_bar_double_click' : 'drag_window');
    });
})();
