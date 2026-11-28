import { describe, expect, it } from 'vitest';
import type { CatalogEntry } from '../../lib/contracts';
import {
  catalogPageOf,
  catalogSearch,
  catalogWardrobeName,
  licenseName,
  sentListOf,
  sentOrder,
  sentProblemText,
} from './catalogEntries';

const entry = (overrides: Partial<Record<keyof CatalogEntry, unknown>> = {}) => ({
  id: 'abcdef012345',
  kind: 'skin',
  category: 'mages',
  title: 'Wizard',
  author: 'Steve_2',
  credit: null,
  license: null,
  texture: { hash: 'a'.repeat(64), slim: false, width: 64, height: 64, frames: 1, frameMs: [] },
  ...overrides,
});
const page = (entries: unknown[], rest: Record<string, unknown> = {}) => ({
  entries,
  total: entries.length,
  more: false,
  ...rest,
});

describe('the catalog’s answers', () => {
  it('reads a page the core sends', () => {
    expect(catalogPageOf(page([entry()]), 'skin')?.entries).toHaveLength(1);
  });

  it.each([
    ['not a page', 'junk'],
    ['no entries', { total: 0, more: false }],
    ['a total below zero', page([], { total: -1 })],
    ['a total not whole', page([], { total: 1.5 })],
    ['more not a yes or no', page([], { more: 'yes' })],
  ])('takes %s for nothing', (_name, answer) => {
    expect(catalogPageOf(answer, 'skin')).toBeNull();
  });

  it.each([
    ['another kind', { kind: 'cape' }],
    ['a bad id', { id: '../../etc' }],
    ['an unknown style', { category: 'weapons' }],
    ['an empty title', { title: '  ' }],
    ['a long title', { title: 'x'.repeat(81) }],
    ['a licence with spaces', { license: 'CC BY <b>' }],
    ['a texture without a hash', { texture: { width: 64 } }],
  ])('leaves out an entry with %s', (_name, overrides) => {
    expect(catalogPageOf(page([entry(overrides), entry()]), 'skin')?.entries).toHaveLength(1);
  });

  it('takes no more than a page', () => {
    const many = Array.from({ length: 60 }, () => entry());
    expect(catalogPageOf(page(many), 'skin')?.entries).toHaveLength(48);
  });
});

describe('the catalog’s words', () => {
  it('writes a licence as people do', () => {
    expect(licenseName('CC-BY-SA-3.0')).toBe('CC BY-SA 3.0');
    expect(licenseName('CC0-1.0')).toBe('CC0 1.0');
  });

  it('trims a search and cuts it to 64 characters', () => {
    expect(catalogSearch('  кот  ')).toBe('кот');
    expect(Array.from(catalogSearch('🐱'.repeat(80)))).toHaveLength(64);
  });

  it('keeps an entry under its title, within the wardrobe’s 32 characters', () => {
    const name = catalogWardrobeName(entry({ title: 'x'.repeat(80) }) as CatalogEntry);
    expect(Array.from(name).length).toBeLessThanOrEqual(32);
  });
});

const sentOne = (overrides: Record<string, unknown> = {}) => ({
  id: 'bbbbbbbbbbb1',
  kind: 'skin',
  title: 'Mine',
  category: 'simple',
  byNick: true,
  license: 'CC-BY-SA-4.0',
  state: 'waiting',
  created: 1_700_000_000,
  skin: { hash: 'a'.repeat(64), slim: false, width: 64, height: 64, frames: 1, frameMs: [] },
  cape: null,
  ...overrides,
});

describe('sentListOf', () => {
  it('keeps the sends that read as the core’s', () => {
    const cape = {
      hash: 'c'.repeat(64),
      slim: false,
      width: 64,
      height: 32,
      frames: 1,
      frameMs: [],
    };
    const list = sentListOf([
      sentOne(),
      sentOne({ id: 'bbbbbbbbbbb2', kind: 'set', cape }),
      sentOne({ id: '../etc/passwd' }),
      sentOne({ kind: 'set' }),
      sentOne({ kind: 'cape' }),
      sentOne({ state: 'deleted' }),
      sentOne({ category: 'weapons' }),
      sentOne({ license: 'CC0' }),
      sentOne({ title: '' }),
      sentOne({ title: 'x'.repeat(81) }),
      sentOne({ byNick: 'yes' }),
      sentOne({ created: 1.5 }),
      sentOne({ skin: { hash: '<script>' } }),
      null,
      'junk',
    ]);
    expect(list?.map((e) => e.id)).toEqual(['bbbbbbbbbbb1', 'bbbbbbbbbbb2']);
    expect(sentListOf({ catalog: [] })).toBeNull();
    expect(sentListOf(Array.from({ length: 500 }, () => sentOne()))).toHaveLength(200);
  });

  it('puts the waiting ones first, then the newest', () => {
    const list = sentListOf([
      sentOne({ id: 'bbbbbbbbbbb1', state: 'shown', created: 3 }),
      sentOne({ id: 'bbbbbbbbbbb2', state: 'waiting', created: 1 }),
      sentOne({ id: 'bbbbbbbbbbb3', state: 'refused', created: 9 }),
      sentOne({ id: 'bbbbbbbbbbb4', state: 'waiting', created: 2 }),
    ]);
    expect(sentOrder(list ?? []).map((e) => e.id.slice(-1))).toEqual(['4', '2', '1', '3']);
  });

  it('says refusals in the catalog’s words where the wardrobe’s would mislead', () => {
    expect(sentProblemText('rate_limited', 'send')).toBe(
      'You can send up to 10 an hour. Please try again later.',
    );
    expect(sentProblemText('rate_limited', 'report')).toBe(
      'Too many reports. Please try again later.',
    );
    expect(sentProblemText('not_found', 'report')).toBe('This is no longer in the catalog.');
    expect(sentProblemText('not_own', 'send')).toMatch(/Another author/);
  });
});
