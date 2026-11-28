import { describe, expect, it } from 'vitest';
import {
  artOf,
  artLayers,
  artRuns,
  autoKey,
  iconName,
  installIconKeys,
  lookOf,
  type IconSource,
} from './installIcon';

const source = (over: Partial<IconSource> = {}): IconSource => ({
  id: 'a3c1e2d4-0000-4000-8000-000000000001',
  versionId: '1.21.1',
  loader: null,
  icon: null,
  pack: null,
  packProject: null,
  picture: null,
  ...over,
});

describe('installation icons', () => {
  it('chooses a picture from the loader and the version', () => {
    expect(autoKey(source({ loader: { kind: 'forge' } }))).toBe('anvil');
    expect(autoKey(source({ loader: { kind: 'neoforge' } }))).toBe('anvil');
    expect(autoKey(source({ loader: { kind: 'fabric' } }))).toBe('spool');
    expect(autoKey(source({ loader: { kind: 'quilt' } }))).toBe('spool');
    expect(autoKey(source({ loader: { kind: 'optifine' } }))).toBe('ender_eye');
    for (const old of ['1.7.10', '1.5.2', 'b1.7.3', 'a1.2.6', 'c0.30_01c', 'rd-132211']) {
      expect(autoKey(source({ versionId: old }))).toBe('cobblestone');
    }
    for (const test of ['24w14a', '1.21-pre1', '1.21.2-rc1']) {
      expect(autoKey(source({ versionId: test }))).toBe('amethyst');
    }
    const natural = new Set(
      Array.from({ length: 40 }, (_, i) => autoKey(source({ id: `id-${String(i)}` }))),
    );
    expect(
      [...natural].every((k) =>
        ['grass_block', 'snowy_grass', 'sand', 'mycelium', 'podzol', 'crimson_nylium'].includes(k),
      ),
    ).toBe(true);
    expect(natural.size).toBeGreaterThan(3);
    // The same installation keeps its block.
    expect(autoKey(source())).toBe(autoKey(source()));
  });

  it('shows the own picture, then the chosen one, then the modpack icon', () => {
    const png = 'data:image/png;base64,iVBORw0KGgo=';
    const pack = 'https://files-mods.lapi.sh/icons/pack.png';
    expect(lookOf(source({ icon: { kind: 'picture', sha256: 'x' }, picture: png, pack }))).toEqual({
      kind: 'image',
      src: png,
    });
    expect(
      lookOf(source({ icon: { kind: 'art', key: 'tnt_unknown', ground: '#ffffff' }, pack })),
    ).toEqual({ kind: 'image', src: pack });
    expect(lookOf(source({ icon: { kind: 'art', key: 'sand', ground: '#ffffff' }, pack }))).toEqual(
      { kind: 'art', key: 'sand', ground: '#ffffff' },
    );
    // A picture kept without its file, or a foreign icon, gives the launcher's choice.
    expect(lookOf(source({ icon: { kind: 'picture', sha256: 'x' } }))).toEqual({
      kind: 'art',
      key: autoKey(source()),
      ground: null,
    });
    expect(lookOf(source({ pack: 'https://evil.example/x.png' })).kind).toBe('art');
    expect(
      lookOf(source({ picture: 'javascript:alert(1)', icon: { kind: 'picture', sha256: 'x' } }))
        .kind,
    ).toBe('art');
  });

  it('draws every picture on a 32 × 32 grid with known colours', () => {
    for (const key of installIconKeys()) {
      const art = artOf(key);
      expect(art.rows).toHaveLength(32);
      for (const row of art.rows) {
        expect(row).toHaveLength(32);
        for (const c of row)
          if (c !== '.') expect(art.palette[c], `${key} ${c}`).toMatch(/^#[0-9a-f]{6}$/);
      }
      expect(artRuns(art).length).toBeGreaterThan(0);
      expect(artLayers(art).length).toBe(new Set(artRuns(art).map((run) => run.fill)).size);
      expect(iconName(key)).not.toBe(key);
    }
  });

  it('leaves see-through pixels out of the runs', () => {
    expect(artRuns({ rows: ['.aa.', 'b..b'], palette: { a: '#111111', b: '#222222' } })).toEqual([
      { x: 1, y: 0, w: 2, fill: '#111111' },
      { x: 0, y: 1, w: 1, fill: '#222222' },
      { x: 3, y: 1, w: 1, fill: '#222222' },
    ]);
  });
});
