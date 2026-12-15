// What the desktop checks see and do on the page of the app they drive (desktopApp.ts): its tables, buttons and dialogs,
// by the role and name a user knows them by. A click or a drag here is an event sent to the element; the checks of
// the window itself send the app real mouse events.
import { existsSync, mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { DesktopApp } from './desktopApp.ts';
import { DATA, expect, test as base } from './fixtures.ts';

/** In the page: how its elements are found. Installed by `lookAround`, as the global `ui`. */
interface Ui {
  grid(name: string): HTMLElement | undefined;
  row(text: string, grid?: string): HTMLElement;
  /** The button, menu item or tab called `name`, in the dialog called `dialog` if given. */
  button(name: string, dialog?: string): HTMLElement;
  dialog(name: string): HTMLElement | undefined;
  field(label: string): HTMLInputElement & HTMLSelectElement;
  playlists(): string[];
  mouse(el: Element, ...types: string[]): void;
}

declare global {
  const ui: Ui;
}

function lookAround(): void {
  const all = (selector: string, root: ParentNode = document) => [
    ...root.querySelectorAll<HTMLElement>(selector),
  ];
  const nameOf = (el: Element) => {
    const by = el.getAttribute('aria-labelledby');
    const label = (el as HTMLInputElement).labels?.[0];
    const named = by ? document.getElementById(by) : label;
    return (el.getAttribute('aria-label') ?? (named ?? el).textContent ?? '').trim();
  };
  const found = <T>(el: T | undefined, what: string): T => {
    if (!el) throw new Error(`There is no ${what}.`);
    return el;
  };
  const called = (want: string) => (el: Element) => nameOf(el) === want;
  const dialog = (name: string) => all('[role=dialog]').find(called(name));
  const grid = (name: string) => all('[role=grid]').find(called(name));
  const it: Ui = {
    grid,
    dialog,
    row: (text, name = 'Songs') => {
      const rows = all('tbody tr[role=row]', found(grid(name), `list ${name}`));
      return found(
        rows.find((r) => r.textContent?.includes(text)),
        `row ${text}`,
      );
    },
    button: (name, within) =>
      found(
        all('button, [role=menuitem], [role=tab]', within ? found(dialog(within), within) : document).find(
          called(name),
        ),
        `button ${name}`,
      ),
    // A label around a menu holds the menu's choices too.
    field: (label) =>
      found(
        all('input, select, textarea').find((el) => nameOf(el).startsWith(label)),
        `field ${label}`,
      ) as ReturnType<Ui['field']>,
    playlists: () =>
      all('[role=list], ul')
        .filter(called('Playlists'))
        .flatMap((l) => all('button', l))
        .map(nameOf),
    mouse: (el, ...types) => {
      for (const type of types) {
        const button = type === 'contextmenu' ? 2 : 0;
        const { left, top } = el.getBoundingClientRect();
        const at = { clientX: left + 5, clientY: top + 5 };
        el.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, button, ...at }));
      }
    },
  };
  Object.assign(globalThis, { ui: it });
}

export class DesktopPage extends DesktopApp {
  /** Waits for the page to draw, with its list read when `songs`. */
  async open(songs = true): Promise<void> {
    await this.evaluate(lookAround);
    if (songs) await expect.poll(() => this.status()).toMatch(/\d+ songs?/);
  }

  status = () => this.evaluate(() => document.querySelector('footer, [role=contentinfo]')?.textContent ?? '');
  playing = () =>
    this.evaluate(() => document.querySelector('[aria-label="Now playing"]')?.textContent ?? '');
  viewTitle = () => this.evaluate(() => document.querySelector('h1')?.textContent ?? '');
  titles = (grid = 'Songs') =>
    this.evaluate(
      (name) =>
        [...(ui.grid(name)?.querySelectorAll('tbody [role=rowheader]') ?? [])].map((t) => t.textContent),
      grid,
    );
  hasDialog = (name: string) => this.evaluate((n) => ui.dialog(n) !== undefined, name);
  click = (name: string, dialog?: string) =>
    this.evaluate((want) => ui.button(want.name, want.dialog).click(), { name, dialog });
  /** Opens a list of the sidebar, and waits for it. */
  async view(command: string, title: string): Promise<void> {
    await this.clickMenu(command);
    await expect.poll(() => this.viewTitle()).toBe(title);
  }
  select = (text: string, grid = 'Songs') =>
    this.evaluate((r) => ui.mouse(ui.row(r.text, r.grid), 'mousedown', 'mouseup', 'click'), { text, grid });
  playRow = (text: string) =>
    this.evaluate((t) => ui.mouse(ui.row(t), 'mousedown', 'mouseup', 'click', 'dblclick'), text);
  /** Drags the song's row onto a playlist in the sidebar. */
  dragToPlaylist = (song: string, playlist: string) =>
    this.evaluate(
      (d) => {
        const dataTransfer = new DataTransfer();
        const send = (el: Element, type: string) =>
          el.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer }));
        const row = ui.row(d.song);
        send(row, 'dragstart');
        const target = ui.button(d.playlist);
        send(target, 'dragover');
        send(target, 'drop');
        send(row, 'dragend');
      },
      { song, playlist },
    );
  playlists = () => this.evaluate(() => ui.playlists());
  favourite = (song: string) =>
    this.evaluate((s) => ui.row(s).querySelector('[aria-pressed]')?.getAttribute('aria-pressed'), song);
  /** What a field holds, or null when there is no such field yet. */
  fieldValue = (label: string) =>
    this.evaluate((l) => {
      try {
        return ui.field(l).value;
      } catch {
        return null;
      }
    }, label);
  /** Gives a field a new value, as typing it or choosing it does. */
  fill = (label: string, value: string) =>
    this.evaluate(
      (f) => {
        const field = ui.field(f.label);
        field.focus();
        field.value = f.value;
        for (const type of ['input', 'change']) field.dispatchEvent(new Event(type, { bubbles: true }));
      },
      { label, value },
    );
}

export interface Launch {
  readonly args?: readonly string[];
  /** The music folder, the fixtures when left out; null for none. */
  readonly music?: string | null;
  readonly usualMusic?: string;
  /** False for a run with no variables of ours but the folder. */
  readonly profile?: boolean;
}

interface Desktop {
  /** A folder of this test's own, with the profile in it. */
  readonly temp: string;
  readonly profile: string;
  launch(options?: Launch): DesktopPage;
}

export const test = base.extend<{ desktop: Desktop }>({
  // eslint-disable-next-line no-empty-pattern -- Playwright reads fixture names from this pattern.
  desktop: async ({}, use) => {
    // realpath: macOS's temp folder is behind a symlink, and the app may report the real path.
    const temp = realpathSync(mkdtempSync(path.join(tmpdir(), 'playlark-e2e-')));
    const profile = path.join(temp, 'profile');
    const apps: DesktopPage[] = [];
    const launch = ({ args = [], music = DATA, usualMusic, profile: own = true }: Launch = {}) => {
      const env: NodeJS.ProcessEnv = { ...process.env, TMPDIR: temp };
      for (const name of Object.keys(env)) if (name.startsWith('PLAYLARK_')) delete env[name];
      if (music !== null) env.PLAYLARK_MUSIC = music;
      if (usualMusic) env.PLAYLARK_USUAL_MUSIC = usualMusic;
      if (own) Object.assign(env, { PLAYLARK_HEADLESS: '1', PLAYLARK_USER_DATA: profile });
      else if (!args.includes('--headless')) throw new Error('A check never shows the app.');
      const app = new DesktopPage(env, args);
      apps.push(app);
      return app;
    };
    await use({ temp, profile, launch });
    for (const app of apps) await app.stop();
    if (existsSync(temp)) rmSync(temp, { recursive: true, force: true });
  },
});
