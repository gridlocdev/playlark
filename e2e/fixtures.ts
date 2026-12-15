// Shared scenario setup. `seed('basic')` replaces the served music folder with a copy of e2e/fixtures/basic,
// so each test starts from known files. The page runs on the real clock: songs play in real time (2 s each).
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, test as base, type Page } from '@playwright/test';
import { DATA, seedData } from './server.ts';

export { expect };
export { DATA, seedData } from './server.ts';

/** Silences the page and keeps it off the system's Now Playing (see the file). */
export const QUIET_PAGE = fileURLToPath(new URL('./quiet.js', import.meta.url));

export const test = base.extend<{ seed: (fixture: string) => void }>({
  // Headless Chromium is muted by itself. WebKit would play aloud.
  context: async ({ context, browserName }, use) => {
    if (browserName !== 'chromium') await context.addInitScript({ path: QUIET_PAGE });
    await use(context);
  },
  // eslint-disable-next-line no-empty-pattern -- Playwright reads fixture names from this pattern.
  seed: async ({}, use) => {
    await use(seedData);
  },
});

/** The songs table. */
export const songs = (page: Page) => page.getByRole('grid', { name: 'Songs' });

/** The now-playing bar. */
export const nowPlaying = (page: Page) => page.getByRole('region', { name: 'Now playing' });

/** The song titles in the list, top to bottom. */
/** The status bar along the bottom: the latest notice, the scan and the song count. */
export const statusBar = (page: Page) => page.getByRole('contentinfo');

/** The current view's title, above the list. */
export const viewTitle = (page: Page) => page.getByRole('heading', { level: 1 });

export const titles = (page: Page) => songs(page).getByRole('rowheader').allInnerTexts();

/** An album, artist, playlist or search page's heading; its facts line ("2 songs") is its description. */
export const pageHeading = (page: Page) => page.getByRole('main').getByRole('heading', { level: 2 });

/** Songs the app couldn't read: their row's tooltip says why. */
export const unreadable = (page: Page) => songs(page).getByTitle(/^Can’t read this file/);

/**
 * Open the app the way a user does, and wait until the scan has listed the songs. The page loads before the app
 * has picked its source and drawn, and a key pressed sooner goes nowhere.
 */
export async function openApp(page: Page): Promise<void> {
  await page.goto('/');
  await waitForApp(page);
}

/** The app has drawn and finished scanning: the songs table has rows and the status bar counts them. */
export async function waitForApp(page: Page): Promise<void> {
  await songs(page).locator('tbody tr').first().waitFor();
  await expect(statusBar(page)).toContainText(/\d+ songs?/);
}

/** Failed requests the app expects and handles, by status, method and URL. Everything else is an error. */
const EXPECTED: readonly { status: number; method: string; url: RegExp }[] = [];

/**
 * WebKit reports the save of the stats that a reload cuts off; Chromium drops it without a word. The page never asks
 * another origin for anything, so nothing else says this.
 */
const CUT_OFF = /^\/127\.0\.0\.1:\d+\/api\/stats due to access control checks\.$/;

/**
 * Collect what went wrong on the page: uncaught errors, console errors and failed requests. The browser's own
 * "Failed to load resource" line names no URL, so the request is reported instead, with its URL.
 */
export function watchErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on('pageerror', (error) => {
    if (!CUT_OFF.test(error.message)) errors.push(error.message);
  });
  page.on('console', (message) => {
    if (message.type() === 'error' && !message.text().startsWith('Failed to load resource')) {
      errors.push(message.text());
    }
  });
  page.on('response', (response) => {
    const status = response.status();
    const method = response.request().method();
    const url = response.url();
    if (
      status >= 400 &&
      !EXPECTED.some((e) => e.status === status && e.method === method && e.url.test(url))
    ) {
      errors.push(`${status} ${method} ${url}`);
    }
  });
  return errors;
}

/** The ⌘K menu: a dialog named "Command menu" holding a combobox, with an option for each entry. */
export const commandMenu = (page: Page) => page.getByRole('dialog', { name: 'Command menu' });

/**
 * Run a command from ⌘K by its name. Type the way a person does: wait until focus is in the field, then use the
 * keyboard. `fill()` right after a field appears can land before the component has set itself up, and be lost.
 */
export async function runCommand(page: Page, name: string): Promise<void> {
  await page.keyboard.press('ControlOrMeta+KeyK');
  const menu = commandMenu(page);
  await expect(menu.getByRole('combobox')).toBeFocused();
  await page.keyboard.type(name);
  await page.keyboard.press('Enter');
  await expect(menu).toBeHidden();
}

/** Puts `Playlists/Mix.m3u8` in the served folder, naming two songs and one file that isn't there. */
export function seedMix(): void {
  mkdirSync(path.join(DATA, 'Playlists'), { recursive: true });
  writeFileSync(
    path.join(DATA, 'Playlists', 'Mix.m3u8'),
    '#EXTM3U\n../Field Recordings/rain-on-tin.wav\n../Gone/away.mp3\n../Loose/untagged.mp3\n',
  );
}
