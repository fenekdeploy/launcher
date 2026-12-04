import { describe, expect, it } from 'vitest';
import { defaultPackName } from './helpers';

describe('defaultPackName', () => {
  it('strips .zip and .mrpack extensions and avoids duplicating a leading title', () => {
    expect(defaultPackName('RLCraft', 'RLCraft 1.12.2 - Release v2.9.3.zip', null)).toBe(
      'RLCraft 1.12.2 - Release v2.9.3',
    );
    expect(defaultPackName('Fabulously Optimized', 'Fabulously Optimized-6.0.0.mrpack', null)).toBe(
      'Fabulously Optimized-6.0.0',
    );
    expect(defaultPackName('rlcraft', 'RLCraft 2.9.3.ZIP', null)).toBe('RLCraft 2.9.3');
  });

  it('combines title and version when version does not start with the title', () => {
    expect(defaultPackName('All the Mods 10', '2.14.zip', null)).toBe('All the Mods 10 2.14');
    expect(defaultPackName('Create', 'CreateMod 1.0', null)).toBe('Create CreateMod 1.0');
  });

  it('uses only the title for shared packs or empty versions', () => {
    expect(defaultPackName('Friend Pack', '2026-12-01', 'ABCD-1234')).toBe('Friend Pack');
    expect(defaultPackName('Empty Version Pack', '  ', null)).toBe('Empty Version Pack');
  });
});
