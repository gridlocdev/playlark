import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { memorySource, readTags } from '@playlark/core';
import { describe, expect, it } from 'vitest';
import { pageTagWriter, type FileFacts, type SongReplaced } from '../src/index.ts';

const SONG = fileURLToPath(
  new URL('../../../e2e/fixtures/basic/Northwind Quartet/Harbour Lights/02 Salt Air.flac', import.meta.url),
);
const PATH = 'Harbour Lights/02 Salt Air.flac';

/** A folder holding one song, whose app replaces it when it still has the facts asked for. */
async function folder() {
  let file = new Uint8Array(await readFile(SONG));
  const facts: FileFacts = { size: file.length, mtime: 1 };
  const calls: (number | null)[] = [];
  const answer: { refuse?: SongReplaced } = {};
  const writer = pageTagWriter(
    () => Promise.resolve(file.slice().buffer),
    (_path, bytes, expected) => {
      calls.push(bytes?.length ?? null);
      if (bytes && answer.refuse) return Promise.resolve(answer.refuse);
      if (expected.mtime !== facts.mtime)
        return Promise.resolve({ ok: false, code: 'changed', message: 'It changed.' });
      if (!bytes) return Promise.resolve({ ok: true, file: expected });
      file = bytes.slice();
      return Promise.resolve({ ok: true, file: { size: file.length, mtime: 2 } });
    },
  );
  const title = async () => {
    const read = await readTags(memorySource(file), PATH);
    return read.ok ? read.tags.title : read.error;
  };
  return { writer, facts, calls, answer, title };
}

describe('saving tags in the desktop app (§11.3)', () => {
  it('checks the file first, then puts the rewritten one in its place', async () => {
    const { writer, facts, calls, title } = await folder();
    const saved = await writer.write(PATH, { title: 'Sea Salt' }, facts);
    expect(saved).toMatchObject({ ok: true, file: { mtime: 2 }, undo: { title: 'Salt Air' } });
    expect(await title()).toBe('Sea Salt');
    expect(calls).toEqual([null, expect.any(Number)]);
  });

  it('writes nothing when nothing changes, or when the file did elsewhere', async () => {
    const { writer, facts, calls, title } = await folder();
    expect(await writer.write(PATH, {}, facts)).toMatchObject({ ok: true, file: facts });
    const stale = await writer.write(PATH, { title: 'Sea Salt' }, { ...facts, mtime: 9 });
    expect(stale).toEqual({ ok: false, code: 'changed', message: 'It changed.' });
    expect(calls).toEqual([null, null]);
    expect(await title()).toBe('Salt Air');
  });

  it('names the song when the app can’t write it', async () => {
    const { writer, facts, answer } = await folder();
    answer.refuse = { ok: false, code: 'failed', message: 'the disk is full' };
    const result = await writer.write(PATH, { title: 'Sea Salt' }, facts);
    const message = 'Couldn’t save 02 Salt Air.flac: the disk is full';
    expect(result).toEqual({ ok: false, code: 'failed', message });
  });
});
