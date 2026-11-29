// Favourites and play counts in the browser: the heart, the Favourites collection, and keeping them for the next visit.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, openApp, test, viewTitle, watchErrors } from './fixtures.ts';
import { SERVER_DATA } from './server.ts';

test.beforeEach(({ seed }) => {
  seed('basic');
});

test.describe('Favourites and play counts', () => {
  test('a heart puts the song in Favourites, Undo takes it out, and it is kept after a reload', async ({
    page,
  }) => {
    const errors = watchErrors(page);
    await openApp(page);
    // Empty Favourites: nothing to play, and it says how to fill it.
    await page.getByRole('list', { name: 'Collections' }).getByRole('button', { name: 'Favourites' }).click();
    await expect(page.getByRole('button', { name: 'Play Favourites' })).toBeDisabled();
    await expect(page.getByRole('button', { name: 'Shuffle Favourites' })).toBeDisabled();
    // And looks it: a disabled button is faded, not drawn like one that works.
    await expect(page.getByRole('button', { name: 'Play Favourites' })).toHaveCSS('opacity', '0.45');
    await expect(page.getByText('Click the heart beside a song')).toBeVisible();
    await page.keyboard.press('ControlOrMeta+Digit1');
    const row = page.getByRole('row', { name: /Rain on Tin/ });
    await row.hover();
    const heart = row.getByRole('button', { name: 'Favourite' });
    await heart.click();
    await expect(heart).toHaveAttribute('aria-pressed', 'true');

    const collections = page.getByRole('list', { name: 'Collections' });
    await collections.getByRole('button', { name: 'Favourites' }).click();
    await expect(viewTitle(page)).toHaveText('Favourites');
    const list = page.getByRole('grid', { name: 'Favourites' });
    await expect(list.locator('tbody tr')).toHaveCount(1);
    await expect(list.locator('tbody tr')).toContainText('Rain on Tin');

    await page.keyboard.press('ControlOrMeta+z');
    await expect(page.getByText('Songs you favourite appear here.')).toBeVisible();
    await page.keyboard.press('ControlOrMeta+Shift+z');
    await expect(list.locator('tbody tr')).toHaveCount(1);

    // Written at most every 2 s, and when the page goes away.
    const saved = join(SERVER_DATA, 'stats.json');
    await expect
      .poll(() => existsSync(saved) && readFileSync(saved, 'utf8'), { timeout: 10_000 })
      .toContain('"favourite":true');
    await page.reload();
    await collections.getByRole('button', { name: 'Favourites' }).click();
    await expect(page.getByRole('grid', { name: 'Favourites' }).locator('tbody tr')).toContainText(
      'Rain on Tin',
    );
    await collections.getByRole('button', { name: 'Most Played' }).click();
    await expect(page.getByText('Songs you play appear here.')).toBeVisible();
    expect(errors).toEqual([]);
  });
});
