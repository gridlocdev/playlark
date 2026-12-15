/** The page's one keyboard listener: every key goes through the command catalog (PRD §12). */
import type { CommandCatalog, KeyFocus } from './command.ts';

/** Where keyboard focus is, for deciding which keys are commands. */
export function keyFocus(el: Element | null): KeyFocus {
  if (!el || el === el.ownerDocument?.body) return 'list';
  if (el.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"]')) return 'text';
  if (el.closest('button, a, [role=button], [role=menuitem], [role=option]')) return 'control';
  return 'list';
}

/**
 * Keys that do nothing here when no command takes them: Backspace and plain characters outside a text field. Left to
 * WebKit, Backspace goes back a page, which leaves the app, and the others make the system's error sound.
 */
function isIdleKey(e: KeyboardEvent, focus: KeyFocus): boolean {
  if (focus === 'text' || e.metaKey || e.ctrlKey || e.altKey) return false;
  return e.key === 'Backspace' || (e.key.length === 1 && e.key !== ' ');
}

/**
 * Sends key presses on `target` to the catalog. `blocked` is true while a dialog is open; then only commands
 * the catalog's gate lets through (those that toggle their own window) run. Returns a function that stops
 * listening.
 */
export function listenForKeys(target: Window, catalog: CommandCatalog, blocked: () => boolean): () => void {
  const onKey = (e: KeyboardEvent) => {
    if (e.defaultPrevented) return;
    const focus = keyFocus(target.document.activeElement);
    const result = catalog.forEvent(e, focus);
    if (isIdleKey(e, focus)) e.preventDefault();
    if (!result) return;
    if (result.kind === 'wait') {
      e.preventDefault();
      return;
    }
    if (blocked() && !catalog.gate?.(result.command)) return;
    e.preventDefault();
    catalog.run(result.command.id);
  };
  target.addEventListener('keydown', onKey);
  return () => target.removeEventListener('keydown', onKey);
}
