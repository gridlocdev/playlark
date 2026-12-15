// Desktop checks: a debug build of the app, headless (no window, Dock icon, sound or system dialog) on a throwaway
// profile with the fixtures. `just e2e-desktop` builds it first. The throwaway profile matters: the app must never
// read the owner's settings, window state or music folder.
import { execFileSync } from 'node:child_process';
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  realpathSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import path from 'node:path';
import { DATA, expect, seedMix } from './fixtures.ts';
import { test, type DesktopPage } from './desktopPage.ts';
import { ROOT } from './server.ts';

const MAC = process.platform === 'darwin';

/** What `quiet.js` kept of what the page asked of the system's Now Playing. */
interface Quiet {
  readonly session: { readonly metadata: { title: string } | null; readonly playbackState: string };
  actions(): string[];
  press(action: string, details?: object): void;
}
declare const playlarkQuiet: Quiet;

const nowPlaying = (app: DesktopPage) =>
  app.evaluate(() => ({
    title: playlarkQuiet.session.metadata?.title,
    state: playlarkQuiet.session.playbackState,
  }));
const mediaKey = (app: DesktopPage, action: string) =>
  app.evaluate((key) => playlarkQuiet.press(key), action);

/** The folder's index in the data folder: one per music folder, in `libraries/<key>/`. */
function libraries(profile: string): string[] {
  const all = path.join(profile, 'libraries');
  return existsSync(all) ? readdirSync(all).map((key) => path.join(all, key)) : [];
}

test.beforeEach(({ seed }) => seed('basic'));

test.describe('Desktop app', () => {
  test('starts headless, lists the folder and plays on from song to song with nobody’s click', async ({
    desktop,
  }) => {
    const app = desktop.launch();
    await app.open();
    expect(await app.profile(), 'the throwaway profile').toBe(desktop.profile);
    expect(await app.titles()).toHaveLength(7);
    await app.playRow('Morning Tide');
    await expect.poll(() => app.playing()).toContain('Morning Tide');
    await expect.poll(() => app.window()).toMatchObject({ title: 'Morning Tide – Playlark', visible: false });
    // The hidden element the system's Now Playing follows loops silence; the song goes straight to the speakers.
    const audio = () =>
      app.evaluate(() => {
        const a = document.querySelector('audio')!;
        return { playing: !a.paused, loop: a.loop, stream: a.srcObject !== null };
      });
    await expect.poll(audio).toEqual({ playing: true, loop: true, stream: false });
    await expect.poll(() => nowPlaying(app)).toEqual({ title: 'Morning Tide', state: 'playing' });
    await expect
      .poll(() => app.playing(), { message: 'the next song follows', timeout: 10_000 })
      .toContain('Salt Air');

    // The media keys reach the page through the media session: the real ones are never taken here.
    expect(await app.evaluate(() => playlarkQuiet.actions())).toEqual(
      expect.arrayContaining(['play', 'pause', 'nexttrack', 'previoustrack', 'seekto']),
    );
    await mediaKey(app, 'pause');
    await expect.poll(() => nowPlaying(app)).toMatchObject({ state: 'paused' });
    await expect.poll(async () => (await audio()).playing).toBe(false);
    await expect.poll(async () => (await app.window()).title).toBe('Playlark');
    const before = await app.playing();
    await mediaKey(app, 'nexttrack');
    await mediaKey(app, 'play');
    await expect.poll(() => nowPlaying(app)).toMatchObject({ state: 'playing' });
    await expect.poll(() => app.playing()).not.toBe(before);

    // Show in Finder: a headless run records the file instead of opening Finder.
    await app.evaluate(() => ui.mouse(ui.row('Morning Tide'), 'contextmenu'));
    const show = MAC
      ? 'Show in Finder'
      : process.platform === 'win32'
        ? 'Show in File Explorer'
        : 'Show in File Manager';
    await app.click(show);
    await expect
      .poll(async () => (await app.log()).revealed)
      .toEqual([path.join(realpathSync(DATA), 'Northwind Quartet/Harbour Lights/01 Morning Tide.mp3')]);
    // Open Music Folder asks the system for a folder: in a headless run the picker is recorded, not shown.
    await app.clickMenu('file.openFolder');
    await expect.poll(async () => (await app.log()).dialogs).toEqual(['Open Music Folder']);
    expect((await app.window()).visible, 'no window shows on the screen').toBe(false);
    expect(await app.errors()).toEqual([]);
  });

  test('keeps the page at full speed while its window is hidden', async ({ desktop }) => {
    const app = desktop.launch();
    await app.open();
    // Left alone, WebKit runs a hidden page's timers once a second, and ever later.
    const ticks = () =>
      app.evaluate(
        () =>
          new Promise<number>((resolve) => {
            let count = 0;
            const timer = setInterval(() => count++, 50);
            setTimeout(() => (clearInterval(timer), resolve(count)), 2000);
          }),
      );
    expect(await app.evaluate(() => document.visibilityState)).toBe('hidden');
    await expect.poll(ticks, { timeout: 15_000 }).toBeGreaterThan(20);
  });

  // Only the Mac’s web view can be asked to end its process.
  if (MAC)
    test('the page comes back when its process ends', async ({ desktop }) => {
      const app = desktop.launch();
      await app.open();
      await app.request('eval', 'globalThis.before = true');
      await app.request('crash');
      // A page that is gone doesn't answer, so each question has a time limit.
      const back = () =>
        Promise.race([
          app.request('eval', "!('before' in globalThis) && document.querySelector('button') !== null"),
          new Promise((resolve) => setTimeout(() => resolve('no answer'), 300)),
        ]);
      await expect.poll(back).toBe(true);
      // The checks' helpers went with the old page.
      await app.open();
      await expect.poll(() => app.titles()).toHaveLength(7);
    });

  test('plays every kind of file in the folder', async ({ desktop }) => {
    const app = desktop.launch();
    await app.open();
    const songs = [
      'Morning Tide',
      'Salt Air',
      'Lantern Walk',
      'Static Bloom',
      'Night Bus',
      'Rain on Tin',
      'untagged',
    ];
    for (const song of songs) {
      await app.playRow(song);
      await expect.poll(() => nowPlaying(app), song).toEqual({ title: song, state: 'playing' });
    }
    expect(await app.errors()).toEqual([]);
  });

  test('reads only the part of a song asked for, and only files of the open folder', async ({ desktop }) => {
    // Longer than the parts the page reads a whole song in.
    const long = Buffer.alloc(9 * 1024 * 1024, 'Playlark');
    writeFileSync(path.join(DATA, 'Long.mp3'), long);
    writeFileSync(path.join(DATA, 'notes.txt'), 'private');
    writeFileSync(path.join(desktop.temp, 'outside.mp3'), 'private');
    symlinkSync(path.join(desktop.temp, 'outside.mp3'), path.join(DATA, 'Linked.mp3'));
    const app = desktop.launch();
    await app.open();
    const get = (url: string, range?: string) =>
      app.evaluate(
        async (asked) => {
          const reply = await fetch(asked.url, asked.range ? { headers: { Range: asked.range } } : {});
          const bytes = new Uint8Array(await reply.arrayBuffer());
          const text = new TextDecoder().decode(bytes.subarray(0, 16));
          return [reply.status, reply.headers.get('content-range'), bytes.length, text];
        },
        { url, range },
      );
    const size = long.length;
    expect(await get('./media/Long.mp3', 'bytes=8-15')).toEqual([206, `bytes 8-15/${size}`, 8, 'Playlark']);
    expect(await get('./media/Long.mp3', 'bytes=-4')).toEqual([
      206,
      `bytes ${size - 4}-${size - 1}/${size}`,
      4,
      'lark',
    ]);
    expect((await get('./media/Long.mp3', `bytes=${size}-`)).slice(0, 2)).toEqual([416, `bytes */${size}`]);
    expect((await get('./media/Long.mp3')).slice(0, 3)).toEqual([200, null, size]);
    for (const [url, status] of [
      ['./media/..%2F..%2Fpackage.json', 403],
      ['./media/%2Fetc%2Fhosts', 403],
      ['./media/Linked.mp3', 403],
      ['./media/notes.txt', 404],
      ['./media/Gone.mp3', 404],
      ['./cover/..%2Flibrary.json', 404],
      ['./cover/library.json', 404],
      ['./etc/hosts', 404],
    ] as const)
      expect((await get(url))[0], url).toBe(status);
  });

  for (const ext of ['wav', 'flac', 'mp3', 'm4a'])
    test(`joins two halves of one sine in ${ext.toUpperCase()} on the exact sample`, async ({
      desktop,
      seed,
    }) => {
      seed('gapless');
      const build = [
        '-s',
        '--filter',
        '@playlark/web',
        'exec',
        'vite',
        'build',
        '--config',
        'test/join/vite.config.ts',
      ];
      execFileSync('pnpm', build, { cwd: ROOT, stdio: 'inherit', shell: process.platform === 'win32' });
      const app = desktop.launch();
      await app.open();
      await app.request('eval', `${readFileSync(`${ROOT}.e2e-build/join.js`, 'utf8')}\n;true`);
      const [a, b] = ['01 First Half', '02 Second Half'].map(
        (name) => `./media/${encodeURIComponent(`Join ${ext}`)}/${encodeURIComponent(`${name}.${ext}`)}`,
      );
      const joined = await app.evaluate(
        ([first, second]) =>
          (
            globalThis as unknown as {
              playlarkJoin(a: string, b: string): Promise<{ lag: number; frames: number[] }>;
            }
          ).playlarkJoin(first!, second!),
        [a, b],
      );
      expect(joined).toMatchObject({ frames: [66_150, 66_150], lag: 0 });
    });

  test('keeps the index in its data folder and shows a song’s own cover', async ({ desktop, seed }) => {
    seed('covers');
    const app = desktop.launch();
    await app.open();
    const { profile } = desktop;
    await expect
      .poll(
        () => libraries(profile).some((dir) => existsSync(path.join(dir, 'library.json'))),
        'the index is saved',
      )
      .toBe(true);
    expect(readdirSync(path.join(libraries(profile)[0]!, 'covers'))).toHaveLength(1);
    await app.playRow('Framed');
    const cover = () =>
      app.evaluate(() => {
        const img = document.querySelector<HTMLImageElement>('[aria-label="Now playing"] img');
        return { src: img?.getAttribute('src') ?? '', width: img?.naturalWidth };
      });
    await expect.poll(cover).toEqual({ src: expect.stringMatching(/^\.\/cover\/[0-9a-f]{64}$/), width: 8 });
    expect(await app.errors()).toEqual([]);
  });

  test('--headless alone runs on a throwaway profile, gone when the run ends', async ({ desktop }) => {
    const app = desktop.launch({ args: ['--headless'], profile: false });
    await app.open();
    const profile = await app.profile();
    expect(realpathSync(path.dirname(profile)), 'a profile made for this run').toBe(desktop.temp);
    expect(path.basename(profile)).toMatch(/^playlark-headless-/);
    expect(existsSync(profile)).toBe(true);
    expect(await app.errors()).toEqual([]);
    await app.quit();
    expect(existsSync(profile)).toBe(false);
  });

  test('the native menu runs the app’s commands, and the page gets only its bridge', async ({ desktop }) => {
    const app = desktop.launch();
    await app.open();
    const bar = async () => new Map((await app.menu()).map((m) => [m.menu, m.items]));
    await expect
      .poll(async () => [...(await bar()).keys()])
      .toEqual([
        ...(MAC ? ['Playlark'] : []),
        ...['File', 'Edit', 'Song', 'Controls', 'View', 'Window', 'Help'],
      ]);
    if (MAC) {
      expect((await bar()).get('Playlark')).toContain('Settings…');
      expect((await bar()).get('File')).not.toContain('Settings…');
    }
    await app.view('view.albums', 'Albums');

    // Commands run in the page, with a tick set by the page alone.
    await app.clickMenu('controls.shuffle');
    const pressed = () => app.evaluate(() => ui.button('Shuffle').getAttribute('aria-pressed'));
    await expect.poll(pressed).toBe('true');

    // The page has the bridge's functions and plain values, and may call nothing else of the app or of Tauri.
    const page = await app.evaluate(async () => {
      const g = globalThis as unknown as Record<string, unknown>;
      const leaves: string[] = [];
      const walk = (o: Record<string, unknown>, at: string) => {
        for (const [k, v] of Object.entries(o)) {
          if (v && typeof v === 'object') walk(v as Record<string, unknown>, `${at}${k}.`);
          else leaves.push(`${at}${k}:${typeof v}`);
        }
      };
      walk(g.playlarkNative as Record<string, unknown>, '');
      const { invoke } = g.__TAURI_INTERNALS__ as { invoke(name: string, args: object): Promise<unknown> };
      const refused = async (name: string, args = {}) =>
        invoke(name, args).then(
          () => false,
          (e: unknown) => /not allowed/.test(String(e)),
        );
      return {
        leaves,
        node: ['require', 'process', 'module', 'ipcRenderer', '__TAURI__'].filter((n) => n in g),
        refused: [
          await refused('plugin:opener|open_url', { url: 'https://example.com' }),
          await refused('plugin:dialog|open'),
          await refused('plugin:event|listen'),
        ],
      };
    });
    expect(page.leaves.filter((l) => !/:(function|string)$/.test(l))).toEqual([]);
    expect(page.leaves).toEqual(expect.arrayContaining(['setMenu:function', 'index.saveStats:function']));
    expect(page.node).toEqual([]);
    expect(page.refused).toEqual([true, true, true]);
    expect(await app.errors()).toEqual([]);
  });

  for (const how of ['close', 'menu', ...(MAC ? (['terminate'] as const) : [])] as const)
    test(`keeps a favourite made just before it quits (${how})`, async ({ desktop }) => {
      let app = desktop.launch();
      await app.open();
      await app.select('Salt Air');
      await app.clickMenu('song.favourite');
      await expect.poll(() => app.favourite('Salt Air')).toBe('true');
      // At once, before the timed save: the quit still writes it.
      await app.quit(how);
      expect(await app.exited).toBe(0);
      app = desktop.launch();
      await app.open();
      await expect.poll(() => app.favourite('Salt Air')).toBe('true');
    });

  test('closes within seconds even when the page never answers', async ({ desktop }) => {
    const app = desktop.launch();
    await app.open();
    await app.evaluate(() => {
      const { playlarkNative } = globalThis as unknown as {
        playlarkNative: { onClosing(fn: () => Promise<void>): void };
      };
      playlarkNative.onClosing(() => new Promise(() => {}));
    });
    const start = Date.now();
    await app.quit();
    expect(await app.exited).toBe(0);
    expect(Date.now() - start).toBeGreaterThan(1500);
  });

  test('a bug in a headless run ends it with an error, with no crash report on the screen', async ({
    desktop,
  }) => {
    const app = desktop.launch();
    await app.open();
    app.request('panic', 'a deliberate error from the check').catch(() => {});
    expect(await app.exited, 'the app exits with an error code').toBe(1);
    expect(app.stderr).toContain('a deliberate error from the check');
  });

  test('the toolbar stands in for the title bar on macOS', async ({ desktop }) => {
    test.skip(!MAC, 'Other systems keep their title bar.');
    const app = desktop.launch();
    await app.open();
    const place = (selector: string) =>
      app.evaluate((s) => {
        const { x, y, width, height } = document.querySelector(s)!.getBoundingClientRect();
        return { x: x + width / 2, y: y + height / 2 };
      }, selector);
    const toolbar = await place('.pl-toolbar');
    const offCentre = async () => Math.abs((await app.window()).lights! - toolbar.y);
    expect(await offCentre(), 'the traffic lights are in the middle of it').toBeLessThanOrEqual(1);
    // macOS puts them back in its own place when the title changes.
    await app.playRow('Morning Tide');
    await expect.poll(async () => (await app.window()).title).toContain('Morning Tide');
    await expect.poll(offCentre).toBeLessThanOrEqual(1);
    await mediaKey(app, 'pause');
    await expect.poll(async () => (await app.window()).title).toBe('Playlark');
    await expect.poll(offCentre).toBeLessThanOrEqual(1);
    // Real mouse events: the toolbar drags the window, and a field in it doesn't.
    await app.request('mouse', `${toolbar.x},${toolbar.y}`);
    await expect.poll(async () => (await app.log()).titleBar).toEqual(['drag']);
    const search = await place('.pl-toolbar input');
    await app.request('mouse', `${search.x},${search.y}`);
    await expect.poll(() => app.evaluate(() => document.activeElement?.tagName)).toBe('INPUT');
    expect((await app.log()).titleBar).toEqual(['drag']);
  });
});

test.describe('Editing playlists', () => {
  test('makes, fills and deletes a playlist in the folder, with Undo', async ({ desktop }) => {
    seedMix();
    const app = desktop.launch();
    const file = (name: string) => path.join(DATA, 'Playlists', name);
    const entries = () =>
      readFileSync(file('Road Trip.m3u8'), 'utf8')
        .split('\n')
        .filter((l) => l && !l.startsWith('#'));
    const [salt, night] = [
      '../Northwind Quartet/Harbour Lights/02 Salt Air.flac',
      '../Paper Kites Club/Small Hours/2-01 Night Bus.opus',
    ];
    await app.open();
    await expect.poll(() => app.playlists()).toEqual(['Mix']);

    // New Playlist with a song selected: the new playlist holds it, and its name field is ready.
    await app.select('Salt Air');
    await app.clickMenu('playlist.new');
    await expect
      .poll(() => app.evaluate(() => document.activeElement?.getAttribute('aria-label')))
      .toMatch(/^Name of /);
    await app.type('Road Trip');
    await app.press('Enter');
    await expect.poll(() => app.playlists()).toEqual(['Mix', 'Road Trip']);
    await expect.poll(() => existsSync(file('Road Trip.m3u8'))).toBe(true);
    expect(entries()).toEqual([salt]);

    // Drag a song onto the playlist in the sidebar.
    await app.view('view.songs', 'Songs');
    await app.dragToPlaylist('Night Bus', 'Road Trip');
    await expect.poll(() => app.status()).toContain('Added 1 song to Road Trip.');
    await expect.poll(entries).toEqual([salt, night]);

    // Delete in the playlist takes the selected song out; Undo puts it back.
    await app.click('Road Trip');
    await expect.poll(() => app.titles('Road Trip')).toEqual(['Salt Air', 'Night Bus']);
    await app.select('Salt Air', 'Road Trip');
    await app.press('Delete');
    await expect.poll(() => app.titles('Road Trip')).toEqual(['Night Bus']);
    await expect.poll(entries).toEqual([night]);
    await app.press('z', true);
    await expect.poll(() => app.titles('Road Trip')).toEqual(['Salt Air', 'Night Bus']);
    await expect.poll(entries).toEqual([salt, night]);

    // Rename changes the file's name too, and Undo puts it back.
    await app.clickMenu('playlist.rename');
    await expect
      .poll(() => app.evaluate(() => document.activeElement?.getAttribute('aria-label')))
      .toBe('Name of Road Trip');
    await app.type('Commute');
    await app.press('Enter');
    await expect.poll(() => existsSync(file('Commute.m3u8'))).toBe(true);
    await expect.poll(() => app.playlists()).toEqual(['Commute', 'Mix']);
    expect(existsSync(file('Road Trip.m3u8'))).toBe(false);
    await app.press('z', true);
    await expect.poll(() => existsSync(file('Road Trip.m3u8'))).toBe(true);
    await expect.poll(() => app.playlists()).toEqual(['Mix', 'Road Trip']);

    // Delete Playlist from its right-click menu: to the trash in the data folder, and Undo brings it back.
    await app.evaluate(() => ui.mouse(ui.button('Road Trip'), 'contextmenu'));
    await app.click('Delete Playlist');
    await expect.poll(() => app.status()).toContain('Deleted Road Trip.');
    await expect.poll(() => existsSync(file('Road Trip.m3u8'))).toBe(false);
    const trash = path.join(desktop.profile, 'trash');
    expect(existsSync(path.join(trash, readdirSync(trash)[0]!, 'Playlists', 'Road Trip.m3u8'))).toBe(true);
    await app.click('Undo');
    await expect.poll(() => existsSync(file('Road Trip.m3u8'))).toBe(true);
    await expect.poll(() => app.playlists()).toEqual(['Mix', 'Road Trip']);

    // Changed elsewhere, then added to here: the app asks. ⌘↩ never picks Keep Mine, which writes over theirs.
    const theirs = '#EXTM3U\n../Field Recordings/rain-on-tin.wav\n';
    writeFileSync(file('Road Trip.m3u8'), theirs);
    await app.view('view.songs', 'Songs');
    await app.dragToPlaylist('Static Bloom', 'Road Trip');
    const conflict = 'Road Trip changed somewhere else';
    await expect.poll(() => app.hasDialog(conflict)).toBe(true);
    await app.press('Enter', true);
    expect(await app.hasDialog(conflict)).toBe(true);
    expect(readFileSync(file('Road Trip.m3u8'), 'utf8')).toBe(theirs);
    await app.click('Use Theirs', conflict);
    await expect.poll(() => app.hasDialog(conflict)).toBe(false);
    expect(await app.errors()).toEqual([]);
  });
});

test.describe('Editing tags', () => {
  test('Song Info saves a new title into the file, keeps the original in the trash, and Undo puts it back', async ({
    desktop,
  }) => {
    const song = 'Northwind Quartet/Harbour Lights/02 Salt Air.flac';
    const file = path.join(DATA, song);
    const original = readFileSync(file);
    const app = desktop.launch();
    await app.open();
    await app.select('Salt Air');
    await app.clickMenu('song.info');
    await expect.poll(() => app.fieldValue('Title')).toBe('Salt Air');
    expect(await app.evaluate(() => document.querySelector('[role=dialog]')?.textContent)).toContain('FLAC');
    await app.fill('Title', 'Sea Salt');
    await app.click('Save');
    await expect.poll(() => app.titles()).toContain('Sea Salt');
    expect(readFileSync(file).equals(original)).toBe(false);
    const trash = path.join(desktop.profile, 'trash');
    expect(readFileSync(path.join(trash, readdirSync(trash)[0]!, song)).equals(original)).toBe(true);

    await app.press('z', true);
    await expect.poll(() => app.status()).toContain('Undo Edit Tags');
    await expect.poll(() => app.titles()).toContain('Salt Air');
    expect(await app.titles()).not.toContain('Sea Salt');
    expect(await app.errors()).toEqual([]);
  });

  test('says when the file changed somewhere else, and leaves it', async ({ desktop }) => {
    const file = path.join(DATA, 'Northwind Quartet/Harbour Lights/02 Salt Air.flac');
    const app = desktop.launch();
    await app.open();
    await app.select('Salt Air');
    await app.clickMenu('song.info');
    await expect.poll(() => app.fieldValue('Title')).toBe('Salt Air');
    const theirs = Buffer.concat([readFileSync(file), Buffer.alloc(8)]);
    writeFileSync(file, theirs);
    await app.fill('Title', 'Sea Salt');
    await app.click('Save');
    await expect
      .poll(() => app.evaluate(() => document.querySelector('[role=dialog]')?.textContent))
      .toContain('02 Salt Air.flac changed somewhere else.');
    expect(readFileSync(file).equals(theirs)).toBe(true);
    expect(await app.errors()).toEqual([]);
  });
});

test.describe('Opening a music folder', () => {
  test('asks at first start, opens the Music folder, and keeps the settings in settings.json', async ({
    desktop,
  }) => {
    const { profile } = desktop;
    let app = desktop.launch({ music: null, usualMusic: DATA });
    await app.open(false);
    const question = 'Choose Your Music';
    await expect.poll(() => app.hasDialog(question)).toBe(true);
    // Choose Folder… shows the system's picker: in a headless run it is recorded and cancelled.
    await app.click('Choose Folder…', question);
    await expect.poll(async () => (await app.log()).dialogs).toEqual(['Open Music Folder']);
    expect(await app.hasDialog(question)).toBe(true);
    await app.click('Use Music Folder', question);
    await expect.poll(() => app.hasDialog(question)).toBe(false);
    await expect.poll(() => app.titles()).toHaveLength(7);
    expect(JSON.parse(readFileSync(path.join(profile, 'folder.json'), 'utf8'))).toEqual({ folder: DATA });

    for (const [appearance, dark] of [
      ['light', false],
      ['dark', true],
    ] as const) {
      await app.clickMenu('file.settings');
      await expect.poll(() => app.hasDialog('Settings')).toBe(true);
      await app.fill('Appearance', appearance);
      await app.click('Close', 'Settings');
      await expect.poll(async () => (await app.window()).dark, 'menus and title bar follow').toBe(dark);
      await expect
        .poll(() => readFileSync(path.join(profile, 'settings.json'), 'utf8'))
        .toContain(`"appearance": "${appearance}"`);
    }
    expect(await app.errors()).toEqual([]);
    await app.quit();

    // The next start opens the same folder, in the same colours.
    app = desktop.launch({ music: null });
    await app.open();
    expect(await app.titles()).toHaveLength(7);
    expect((await app.window()).dark).toBe(true);
  });

  test('names the remembered folder when it is gone, and a headless run has no Music folder of its own', async ({
    desktop,
  }) => {
    mkdirSync(desktop.profile, { recursive: true });
    const gone = path.join(desktop.temp, 'Unplugged Drive', 'Music');
    writeFileSync(path.join(desktop.profile, 'folder.json'), JSON.stringify({ folder: gone }));
    const app = desktop.launch({ music: null });
    await app.open(false);
    const question = 'Music Folder Not Found';
    await expect.poll(() => app.hasDialog(question)).toBe(true);
    const text = () => app.evaluate(() => document.body.textContent);
    expect(await text()).toContain(gone);
    await app.click('Use Music Folder', question);
    await expect.poll(async () => (await app.log()).dialogs).toEqual(['Use Music Folder']);
    await expect.poll(text).toContain('There is no Music folder.');
    expect(await app.hasDialog(question)).toBe(true);
    expect(await app.errors()).toEqual([]);
  });
});
