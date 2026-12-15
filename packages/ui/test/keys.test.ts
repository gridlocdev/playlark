import { describe, expect, it, vi } from 'vitest';
import { CommandCatalog, listenForKeys } from '../src/index.ts';

/** A window with nothing focused, or a text field, that keeps the listener for the test to call. */
function fakeWindow(inField = false) {
  let onKey: ((e: KeyboardEvent) => void) | undefined;
  const field = { ownerDocument: {}, closest: () => field };
  const target = {
    document: { activeElement: inField ? field : null },
    addEventListener: (_type: string, fn: (e: KeyboardEvent) => void) => (onKey = fn),
    removeEventListener: () => undefined,
  };
  listenForKeys(target as unknown as Window, new CommandCatalog([]), () => false);
  /** Presses a key, and says whether the browser still acts on it. */
  return (key: string, held: Partial<KeyboardEvent> = {}): boolean => {
    const preventDefault = vi.fn();
    onKey!({ key, code: '', preventDefault, ...held } as unknown as KeyboardEvent);
    return preventDefault.mock.calls.length === 0;
  };
}

describe('keys no command takes', () => {
  it('are kept from the browser outside a text field: WebKit goes back a page on Backspace, and beeps', () => {
    const press = fakeWindow();
    expect(press('Backspace')).toBe(false);
    expect(press('ü')).toBe(false);
    expect(press('Tab')).toBe(true);
    expect(press(' ')).toBe(true);
    expect(press('r', { metaKey: true })).toBe(true);
  });

  it('reach a text field', () => {
    const press = fakeWindow(true);
    expect(press('Backspace')).toBe(true);
    expect(press('ü')).toBe(true);
  });
});
