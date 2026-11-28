import { describe, expect, it } from 'vitest';
import type { ModsImportFound } from '../../lib/contracts';
import type { Row } from './importRows';
import { fitTicks, isPhoneLauncher, SPARE_BYTES } from './phoneMove';

const row = (key: number, bytes: number, on = true): Row => ({
  found: { key, bytes } as ModsImportFound,
  on,
  game: '1.21.1',
  had: false,
  instance: null,
  state: 'idle',
  error: null,
  catalog: null,
});

describe('phone move', () => {
  it('ticks the builds that fit, in their order, with room to spare', () => {
    const rows = [row(0, 100), row(1, 300), row(2, 50), row(3, 10, false)];
    const { rows: out, cut } = fitTicks(rows, SPARE_BYTES + 160);
    expect(out.map((r) => r.on)).toEqual([true, false, true, false]);
    expect(cut).toBe(true);
  });

  it('leaves the rows as they are without a free space, or when all fit', () => {
    const rows = [row(0, 100), row(1, 300, false)];
    expect(fitTicks(rows, null)).toEqual({ rows, cut: false });
    expect(fitTicks(rows, SPARE_BYTES + 100).cut).toBe(false);
    // Less than the spare room: nothing fits.
    expect(fitTicks(rows, 5).rows.map((r) => r.on)).toEqual([false, false]);
  });

  it('knows the phone launchers', () => {
    expect(['pojav', 'amethyst', 'zalith', 'fcl'].every((l) => isPhoneLauncher(l as never))).toBe(
      true,
    );
    expect(isPhoneLauncher('prism')).toBe(false);
  });
});
