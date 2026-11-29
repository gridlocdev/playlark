// Song Info on the NAS: the server writes the tags into the file (PRD §18.2). The desktop app's own save is in
// desktop.spec.ts.
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { DATA, expect, openApp, runCommand, songs, statusBar, test, watchErrors } from './fixtures.ts';

test.beforeEach(({ seed }) => seed('basic'));

test.describe('Editing tags', () => {
  test('Song Info saves a new title through the server, and Undo puts it back', async ({ page }) => {
    const errors = watchErrors(page);
    const file = path.join(DATA, 'Northwind Quartet/Harbour Lights/02 Salt Air.flac');
    const original = readFileSync(file);
    await openApp(page);
    await songs(page)
      .getByRole('row', { name: /Salt Air/ })
      .click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Song Info…' }).click();
    const dialog = page.getByRole('dialog', { name: /Song Info/ });
    const title = dialog.locator('input[name="title"]');
    await expect(title).toHaveValue('Salt Air');
    await expect(dialog).toContainText('FLAC');
    // No cover, so nothing to remove.
    await expect(dialog.getByRole('button', { name: 'Remove' })).toBeDisabled();
    // The path wraps only after a "/": each folder and file name is one piece.
    for (const part of ['Northwind Quartet/', 'Harbour Lights/', '02 Salt Air.flac'])
      await expect(dialog.getByText(part, { exact: true })).toBeVisible();
    await title.fill('Sea Salt');
    await dialog.getByRole('button', { name: 'Save' }).click();
    await expect(dialog).toBeHidden();
    await expect(songs(page).getByRole('row', { name: /Sea Salt/ })).toBeVisible();
    expect(readFileSync(file).equals(original)).toBe(false);

    await page.keyboard.press('ControlOrMeta+KeyZ');
    await expect(statusBar(page)).toContainText('Undo Edit Tags');
    await expect(songs(page).getByRole('row', { name: /Salt Air/ })).toBeVisible();
    await expect(songs(page).getByRole('row', { name: /Sea Salt/ })).toHaveCount(0);
    expect(errors).toEqual([]);
  });
  test('⌘↩ saves Song Info from any field, as Save does, and closes Settings', async ({ page }) => {
    const errors = watchErrors(page);
    await openApp(page);
    await songs(page)
      .getByRole('row', { name: /Salt Air/ })
      .click();
    await runCommand(page, 'Song Info');
    const dialog = page.getByRole('dialog', { name: /Song Info/ });
    // A wrong track number is named, and nothing is saved.
    const track = dialog.locator('input[name="track"]');
    await track.fill('x');
    await track.press('ControlOrMeta+Enter');
    await expect(dialog).toContainText('Track must be a whole number');
    await expect(dialog).toBeVisible();
    await track.fill('');
    const title = dialog.locator('input[name="title"]');
    await title.fill('Sea Salt');
    await title.press('ControlOrMeta+Enter');
    await expect(dialog).toBeHidden();
    await expect(songs(page).getByRole('row', { name: /Sea Salt/ })).toBeVisible();

    // Settings saves as you go: ⌘↩ in a field closes it, as Close does.
    await runCommand(page, 'Settings');
    const settings = page.getByRole('dialog', { name: 'Settings' });
    await settings.getByLabel('Crossfade').focus();
    await page.keyboard.press('ControlOrMeta+Enter');
    await expect(settings).toBeHidden();
    expect(errors).toEqual([]);
  });
});
