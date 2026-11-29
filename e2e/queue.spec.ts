// The queue (PRD §8.2, §8.4, §8.5): editing Up Next, Play Next and Add to Queue, shuffle, loop, and the queue
// put back after a reload.
import type { Page } from '@playwright/test';
import {
  expect,
  nowPlaying,
  openApp,
  runCommand,
  songs,
  statusBar,
  test,
  waitForApp,
  watchErrors,
} from './fixtures.ts';

test.beforeEach(({ seed }) => seed('basic'));

const queuePanel = (page: Page) => page.getByRole('complementary', { name: 'Queue' });
const upNext = (page: Page) => queuePanel(page).getByRole('listbox', { name: 'Up Next' });
/** Each Up Next entry's title: the first line of its text (title, artist, time). */
const upNextTitles = async (page: Page) =>
  (await upNext(page).getByRole('option').allInnerTexts()).map((t) => t.split('\n')[0]!.trim());

/** Plays the list from `title`, pauses at once so the 2 s songs stay put, and shows the queue. */
async function playPaused(page: Page, title: string): Promise<void> {
  await songs(page)
    .getByRole('row', { name: new RegExp(title) })
    .dblclick();
  await expect(nowPlaying(page)).toContainText(title);
  await nowPlaying(page).getByRole('button', { name: 'Pause' }).click();
  await runCommand(page, 'Show Queue');
}

test.describe('The queue', () => {
  test('Up Next loses a song to its × or Delete, takes a drag to reorder, and Clear empties it', async ({
    page,
  }) => {
    const errors = watchErrors(page);
    await openApp(page);
    await playPaused(page, 'Rain on Tin');
    await expect
      .poll(() => upNextTitles(page))
      .toEqual(['Morning Tide', 'Salt Air', 'Lantern Walk', 'Static Bloom', 'Night Bus', 'untagged']);
    // The × shows on hover and is for the mouse; an option's contents are presentational, so screen readers use
    // Delete.
    const salt = upNext(page).getByRole('option', { name: /Salt Air/ });
    await salt.hover();
    await salt.getByRole('button', { name: /^Remove / }).click();
    await upNext(page)
      .getByRole('option', { name: /Night Bus/ })
      .click();
    await page.keyboard.press('Delete');
    await expect
      .poll(() => upNextTitles(page))
      .toEqual(['Morning Tide', 'Lantern Walk', 'Static Bloom', 'untagged']);
    await upNext(page)
      .getByRole('option', { name: /untagged/ })
      .dragTo(upNext(page).getByRole('option', { name: /Morning Tide/ }), {
        targetPosition: { x: 20, y: 2 },
      });
    await expect
      .poll(() => upNextTitles(page))
      .toEqual(['untagged', 'Morning Tide', 'Lantern Walk', 'Static Bloom']);
    await queuePanel(page).getByRole('button', { name: 'Clear' }).click();
    await expect(queuePanel(page)).toContainText('Nothing after this song.');
    await expect(nowPlaying(page)).toContainText('Rain on Tin');
    expect(errors).toEqual([]);
  });
});

test.describe('Play Next and Add to Queue', () => {
  test('the song menu puts a song next or last, and says so', async ({ page }) => {
    const errors = watchErrors(page);
    await openApp(page);
    await playPaused(page, 'Rain on Tin');
    await runCommand(page, 'Clear Up Next');
    const nightBus = songs(page).getByRole('row', { name: /Night Bus/ });
    const row = (await nightBus.boundingBox())!;
    await nightBus.click({ button: 'right', position: { x: 200, y: row.height / 2 } });
    // The menu opens where the click was, over the page, not as buttons at the end of it.
    const box = (await page.getByRole('menu').boundingBox())!;
    expect(Math.abs(box.x - (row.x + 200))).toBeLessThan(4);
    expect(Math.abs(box.y - (row.y + row.height / 2))).toBeLessThan(4);
    await page.getByRole('menu').getByRole('menuitem', { name: 'Add to Queue' }).click();
    await expect(statusBar(page)).toContainText('Added Night Bus to the queue.');
    await songs(page)
      .getByRole('row', { name: /Salt Air/ })
      .click({ button: 'right' });
    await page.getByRole('menu').getByRole('menuitem', { name: 'Play Next' }).click();
    await expect(statusBar(page)).toContainText('Playing next: Salt Air');
    await expect.poll(() => upNextTitles(page)).toEqual(['Salt Air', 'Night Bus']);
    await page.keyboard.press('ControlOrMeta+ArrowDown');
    await expect(nowPlaying(page)).toContainText('Salt Air');
    expect(errors).toEqual([]);
  });
});

test.describe('Shuffle and loop', () => {
  test('an album’s Shuffle button plays it shuffled, and the toggles turn on and off', async ({ page }) => {
    const errors = watchErrors(page);
    await openApp(page);
    await page.getByRole('navigation', { name: 'Library' }).getByRole('button', { name: 'Albums' }).click();
    await page
      .getByRole('region', { name: 'Albums' })
      .getByRole('button', { name: /Harbour Lights/ })
      .click();
    await page.getByRole('button', { name: 'Shuffle Harbour Lights' }).click();
    const bar = nowPlaying(page);
    const shuffle = bar.getByRole('button', { name: 'Shuffle' });
    await expect(shuffle).toHaveAttribute('aria-pressed', 'true');
    await bar.getByRole('button', { name: 'Pause' }).click();
    await runCommand(page, 'Show Queue');
    const playing = (await queuePanel(page).getByRole('group', { name: 'Now Playing' }).innerText())
      .split('\n')[0]!
      .trim();
    const rest = await upNextTitles(page);
    expect([playing, ...rest].sort()).toEqual(['Lantern Walk', 'Morning Tide', 'Salt Air']);
    await page.keyboard.press('ControlOrMeta+KeyS');
    await expect(shuffle).toHaveAttribute('aria-pressed', 'false');

    const song = bar.getByRole('button', { name: 'Loop this song' });
    const all = bar.getByRole('button', { name: 'Loop Queue' });
    await expect(song).toHaveAttribute('title', /^Loop this song \(/);
    await all.click();
    await expect(all).toHaveAttribute('aria-pressed', 'true');
    await page.keyboard.press('ControlOrMeta+Alt+KeyR');
    await expect(song).toHaveAttribute('aria-pressed', 'true');
    await expect(all).toHaveAttribute('aria-pressed', 'false');
    // Loop This Song plays the 2 s song again instead of moving on.
    await bar.getByRole('button', { name: 'Play' }).click();
    const position = bar.getByRole('slider', { name: 'Position' });
    const at = async () => Number(await position.inputValue());
    await expect.poll(at, { timeout: 10_000 }).toBeGreaterThan(1.2);
    await expect.poll(at, { timeout: 10_000 }).toBeLessThan(1);
    await expect(bar).toContainText(playing);
    await expect(bar.getByRole('button', { name: 'Pause' })).toBeVisible();
    await song.click();
    await expect(song).toHaveAttribute('aria-pressed', 'false');
    expect(errors).toEqual([]);
  });
});

test.describe('Picking up where you left off', () => {
  test('after a reload the queue is back, paused on the same song', async ({ page }) => {
    const errors = watchErrors(page);
    await openApp(page);
    await playPaused(page, 'Salt Air');
    const kept = () =>
      page.evaluate(
        () =>
          new Promise<number>((resolve, reject) => {
            const open = indexedDB.open('playlark');
            open.onerror = () => reject(open.error);
            open.onsuccess = () => {
              const count = open.result.transaction('queue').objectStore('queue').count();
              count.onerror = () => reject(count.error);
              count.onsuccess = () => resolve(count.result);
            };
          }),
      );
    await expect.poll(kept).toBe(1);
    await page.reload();
    await waitForApp(page);
    const bar = nowPlaying(page);
    await expect(bar).toContainText('Salt Air');
    await expect(bar.getByRole('button', { name: 'Play' })).toBeVisible();
    await runCommand(page, 'Show Queue');
    await expect
      .poll(() => upNextTitles(page))
      .toEqual(['Lantern Walk', 'Static Bloom', 'Night Bus', 'untagged']);
    await bar.getByRole('button', { name: 'Play' }).click();
    await expect(bar.getByRole('button', { name: 'Pause' })).toBeVisible();
    expect(errors).toEqual([]);
  });
});
