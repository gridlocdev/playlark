import { commandMenu, expect, nowPlaying, openApp, songs, test, viewTitle, watchErrors } from './fixtures.ts';

test.describe('Keyboard shortcuts', () => {
  test('before anything is typed, ⌘K lists the commands that can run now first', async ({ page, seed }) => {
    seed('basic');
    const errors = watchErrors(page);
    await openApp(page);
    await page.keyboard.press('ControlOrMeta+KeyK');
    const options = page.getByRole('listbox').getByRole('option');
    await expect(options.first()).toBeVisible();
    const disabled = await options.evaluateAll((els) =>
      els.map((el) => el.getAttribute('aria-disabled') === 'true'),
    );
    expect(disabled.indexOf(true)).toBeGreaterThan(0);
    expect(disabled.slice(disabled.indexOf(true))).not.toContain(false);
    expect(errors).toEqual([]);
  });

  test('Press a Shortcut names the command a key runs without running it, and Esc gives the keys back', async ({
    page,
  }) => {
    const errors = watchErrors(page);
    await openApp(page);
    await page.keyboard.press('ControlOrMeta+Slash');
    const dialog = page.getByRole('dialog', { name: 'Keyboard Shortcuts' });
    await expect(dialog).toBeVisible();

    await dialog.getByRole('button', { name: 'Press a Shortcut…' }).click();
    const status = dialog.getByRole('status');
    await expect(status).toContainText('Press a shortcut');
    await page.keyboard.press('ControlOrMeta+KeyK');
    await expect(status).toContainText('Command Menu');
    await expect(commandMenu(page)).toBeHidden();
    await page.keyboard.press('ControlOrMeta+Shift+KeyJ');
    await expect(status).toHaveText('No command uses that key.');

    // Stop leaves the mode and keeps the window.
    await dialog.getByRole('button', { name: 'Stop' }).click();
    await expect(status).toBeHidden();
    await expect(dialog).toBeVisible();

    // Esc always leaves the mode, and then closes the window as it always does.
    await dialog.getByRole('button', { name: 'Press a Shortcut…' }).click();
    await expect(status).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(dialog).toBeHidden();
    await page.keyboard.press('ControlOrMeta+KeyK');
    await expect(commandMenu(page)).toBeVisible();
    expect(errors).toEqual([]);
  });

  test('the keys for Folders, paging, Select the Playing Song, Favourite, Loop Queue and Skip Back do what Help says', async ({
    page,
    seed,
  }) => {
    seed('basic');
    const errors = watchErrors(page);
    await openApp(page);
    const list = songs(page);
    const rows = list.locator('tbody tr[role="row"]');

    await page.keyboard.press('ControlOrMeta+Digit4');
    await expect(viewTitle(page)).toHaveText('Folders');
    await page.keyboard.press('ControlOrMeta+Digit1');
    await expect(viewTitle(page)).toHaveText('Songs');

    // PageDown from the first row: seven songs fit on one page, so it lands on the last.
    await rows.first().click();
    await page.keyboard.press('PageDown');
    await expect(rows.last()).toHaveAttribute('aria-selected', 'true');

    // ⌥⌘F favourites the selected song.
    const heart = rows.last().getByRole('button', { name: 'Favourite' });
    await expect(heart).toHaveAttribute('aria-pressed', 'false');
    await page.keyboard.press('ControlOrMeta+Alt+KeyF');
    await expect(heart).toHaveAttribute('aria-pressed', 'true');

    // ⌘L selects the song that is playing, wherever the selection was.
    await rows.nth(2).dblclick();
    const bar = nowPlaying(page);
    await expect(bar.getByRole('button', { name: 'Pause' })).toBeVisible();
    await rows.first().click();
    await page.keyboard.press('ControlOrMeta+KeyL');
    await expect(rows.nth(2)).toHaveAttribute('aria-selected', 'true');
    await expect(rows.first()).toHaveAttribute('aria-selected', 'false');

    // ⌥⇧⌘R loops the queue.
    const loopQueue = bar.getByRole('button', { name: 'Loop Queue' });
    await page.keyboard.press('ControlOrMeta+Alt+Shift+KeyR');
    await expect(loopQueue).toHaveAttribute('aria-pressed', 'true');

    // ⌥⌘← skips back 10 s, which is the start of a short song.
    const position = bar.getByRole('slider', { name: 'Position' });
    const at = async () => Number(await position.inputValue());
    await expect.poll(at).toBeGreaterThan(0.8);
    await page.keyboard.press('ControlOrMeta+Alt+ArrowLeft');
    await expect.poll(at).toBeLessThan(0.6);
    expect(errors).toEqual([]);
  });
});
