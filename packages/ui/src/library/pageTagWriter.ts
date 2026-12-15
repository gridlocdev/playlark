/**
 * Saving a song's tags in the desktop app (PRD §11.3): the page writes the new file's bytes and checks them, and the
 * app puts them in the old file's place.
 */
import { type TagEdit, TagCheckError, rewriteTags } from '@playlark/core';
import type { FileFacts, TagWriteResult, TagWriter } from './sources.ts';

/** What swapping a song's file gives back: its new facts, or why it was refused. */
export type SongReplaced =
  | { readonly ok: true; readonly file: FileFacts }
  | { readonly ok: false; readonly code: string; readonly message: string };

/**
 * Puts `bytes` in the place of the song at `path` if it still has the facts `expected`, and keeps the old file in the
 * trash. With null it only checks the facts.
 */
export type SongReplacer = (
  path: string,
  bytes: Uint8Array | null,
  expected: FileFacts,
) => Promise<SongReplaced>;

export function pageTagWriter(
  read: (path: string) => Promise<ArrayBuffer>,
  replace: SongReplacer,
): TagWriter {
  return {
    write: async (path, edit, expected): Promise<TagWriteResult> => {
      const failed = (reason: string) => ({
        ok: false as const,
        code: 'failed' as const,
        message: `Couldn’t save ${path.split('/').pop()}: ${reason}`,
      });
      const swap = async (bytes: Uint8Array | null, undo: TagEdit): Promise<TagWriteResult> => {
        const done = await replace(path, bytes, expected);
        if (done.ok) return { ok: true, file: done.file, undo };
        return done.code === 'changed'
          ? { ok: false, code: 'changed', message: done.message }
          : failed(done.message);
      };
      try {
        // First, so bytes from a file changed elsewhere are never taken for the ones the page knows.
        const same = await swap(null, {});
        if (!same.ok) return same;
        const { bytes, undo } = await rewriteTags(new Uint8Array(await read(path)), path, edit);
        return bytes ? await swap(bytes, undo) : { ...same, undo };
      } catch (e) {
        return failed(
          e instanceof TagCheckError
            ? 'the check after writing failed. The file wasn’t changed.'
            : e instanceof Error
              ? e.message
              : String(e),
        );
      }
    },
  };
}
