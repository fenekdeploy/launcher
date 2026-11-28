import { describe, expect, it } from 'vitest';
import type { InstanceSummary, ModsImportFound } from '../../lib/contracts';
import { rowsOf, sameName } from './importRows';

const found = (name: string, game: string, shared = false): ModsImportFound => ({
  key: 0,
  format: 'hmcl',
  name,
  preset: null,
  shared,
  game,
  loader: 'fabric',
  guessed: false,
  files: 1,
  bytes: 1,
  mods: 0,
  jarMods: 0,
  leftOut: 0,
  left: { skins: 0, launcher: 0, programs: 0, logs: 0, other: 0, client: 0 },
});

describe('bring-in rows', () => {
  it('compares names in any script in one Unicode form', () => {
    // A short i with its breve decomposed, as macOS keeps names.
    expect(sameName('Мой пак', ' мой ПАК ')).toBe(true);
    expect(sameName('整合包', '整合包')).toBe(true);
    expect(sameName('ม็อดแพ็ก', 'ม็อดแพ็ก')).toBe(true);
    expect(sameName('Café', 'Cafe')).toBe(false);
  });

  it('marks a build already here by its name in another form', () => {
    const existing = [
      { displayName: 'Мой пак', versionId: '1.20.1' } as unknown as InstanceSummary,
    ];
    const [row] = rowsOf([found('Мой пак', '1.20.1')], existing);
    expect(row?.had).toBe(true);
    expect(row?.on).toBe(false);
  });

  it('checks only the newest of the builds that share a game folder', () => {
    const rows = rowsOf(
      [found('own', '1.20.1'), found('new', '1.21.4', true), found('old', '1.20.4', true)],
      [],
    );
    expect(rows.map((r) => [r.found.name, r.on])).toEqual([
      ['own', true],
      ['new', true],
      ['old', false],
    ]);
  });
});
