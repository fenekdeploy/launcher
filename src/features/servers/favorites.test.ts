import { afterEach, describe, expect, it } from 'vitest';
import {
  MAX_FAVORITES,
  addFavorite,
  favoriteOf,
  favorites,
  forgetFavorites,
  isFavorite,
  moveFavorite,
  removeFavorite,
  updateFavorite,
} from './favorites';

const KEY = 'servers.favorites';

afterEach(() => {
  forgetFavorites();
});

describe('favoriteOf', () => {
  it('takes what we write', () => {
    expect(
      favoriteOf({ number: 'a7', name: 'Ad', address: 'play.example.net:25565', added: 5 }),
    ).toEqual({
      server: { kind: 'ad', id: '7' },
      name: 'Ad',
      address: 'play.example.net:25565',
      added: 5,
    });
    expect(
      favoriteOf({ number: '12', name: 'Six', address: '[2001:db8::1]:25565' })?.server,
    ).toEqual({ kind: 'listing', id: '12' });
  });

  it('turns away junk and injection', () => {
    const good = { number: '1', name: 'Name', address: 'host.example' };
    for (const junk of [
      null,
      undefined,
      'a1',
      42,
      [],
      { ...good, number: 1 },
      { ...good, number: '0' },
      { ...good, number: '01' },
      { ...good, number: 'a' },
      { ...good, number: '1e3' },
      { ...good, number: '1234567890123' },
      { ...good, number: '../1' },
      { ...good, name: 7 },
      { ...good, name: '' },
      { ...good, name: '\u0000‮‏ ' },
      { ...good, address: '' },
      { ...good, address: 'evil.example/<script>' },
      { ...good, address: 'javascript:alert(1)' },
      { ...good, address: 'a b' },
      { ...good, address: 'host:123456' },
      { ...good, address: 'host\n.example' },
      { ...good, address: 'a'.repeat(254) },
      { ...good, address: `[${'1:'.repeat(30)}]` },
    ]) {
      expect(favoriteOf(junk)).toBeNull();
    }
  });

  it('drops control and direction marks from the name and cuts it', () => {
    expect(favoriteOf({ number: '1', name: ' ‮evil\u0007 ', address: 'h.example' })?.name).toBe(
      'evil',
    );
    expect(favoriteOf({ number: '1', name: 'x'.repeat(500), address: 'h.example' })?.name).toBe(
      'x'.repeat(64),
    );
  });

  it('reads a bad time as none', () => {
    for (const added of [-1, Number.NaN, Infinity, '5', null]) {
      expect(favoriteOf({ number: '1', name: 'A', address: 'h.example', added })?.added).toBe(0);
    }
  });
});

describe('the favourites', () => {
  it('adds newest first, once, and takes out', () => {
    expect(addFavorite({ kind: 'ad', id: '1' }, 'One', 'one.example')).toBe(true);
    expect(addFavorite({ kind: 'listing', id: '1' }, 'Two', 'two.example')).toBe(true);
    expect(addFavorite({ kind: 'ad', id: '1' }, 'One again', 'one.example')).toBe(true);
    expect(favorites().map((one) => one.name)).toEqual(['Two', 'One']);
    expect(isFavorite({ kind: 'ad', id: '1' })).toBe(true);
    removeFavorite({ kind: 'ad', id: '1' });
    expect(isFavorite({ kind: 'ad', id: '1' })).toBe(false);
    expect(favorites()).toHaveLength(1);
  });

  it('keeps nothing it would not read back', () => {
    expect(addFavorite({ kind: 'ad', id: '1' }, 'One', 'bad address')).toBe(false);
    expect(favorites()).toEqual([]);
  });

  it(`keeps at most ${String(MAX_FAVORITES)}`, () => {
    for (let id = 1; id <= MAX_FAVORITES; id += 1) {
      expect(addFavorite({ kind: 'listing', id: String(id) }, `S${String(id)}`, 'h.example')).toBe(
        true,
      );
    }
    expect(addFavorite({ kind: 'listing', id: '999' }, 'More', 'h.example')).toBe(false);
    expect(favorites()).toHaveLength(MAX_FAVORITES);
  });

  it('survives a new run, and reads junk in the storage as nothing', () => {
    addFavorite({ kind: 'ad', id: '3' }, 'Three', 'three.example');
    const kept = localStorage.getItem(KEY);
    forgetFavorites();
    localStorage.setItem(KEY, kept ?? '');
    // A new run reads the storage afresh.
    expect(favorites().map((one) => one.server)).toEqual([{ kind: 'ad', id: '3' }]);

    for (const junk of ['{', '{"a":1}', 'null', '"x"', '[1,"a",null,{}]']) {
      forgetFavorites();
      localStorage.setItem(KEY, junk);
      expect(favorites()).toEqual([]);
    }
    forgetFavorites();
    const twice = { number: '5', name: 'Five', address: 'five.example', added: 1 };
    const many = Array.from({ length: 500 }, (_, i) => ({ ...twice, number: String(i + 1) }));
    localStorage.setItem(KEY, JSON.stringify([twice, twice, ...many]));
    expect(favorites()).toHaveLength(MAX_FAVORITES);
  });

  it('moves an ended ad to the catalog, and keeps fresh names', () => {
    addFavorite({ kind: 'ad', id: '1' }, 'Old', 'one.example');
    addFavorite({ kind: 'listing', id: '9' }, 'Nine', 'nine.example');
    updateFavorite({ kind: 'ad', id: '1' }, 'New', 'one.example:25566');
    updateFavorite({ kind: 'ad', id: '1' }, 'Bad', 'no way');
    moveFavorite({ kind: 'ad', id: '1' }, { kind: 'listing', id: '4' });
    expect(favorites()).toMatchObject([
      { server: { kind: 'listing', id: '9' } },
      { server: { kind: 'listing', id: '4' }, name: 'New', address: 'one.example:25566' },
    ]);
    // Already kept by the catalog's number: the ad's entry just goes.
    addFavorite({ kind: 'ad', id: '2' }, 'Two', 'nine.example');
    moveFavorite({ kind: 'ad', id: '2' }, { kind: 'listing', id: '9' });
    expect(favorites()).toHaveLength(2);
  });
});
