import { expect, it } from 'vitest';
import { type Committed, searchKey } from './catalogMemory';

const search: Committed = {
  text: '',
  game: '',
  loader: '',
  sort: 'relevance',
  categories: [],
  collection: null,
  fit: 'light',
};

it('tells the packs of one weight from those of another', () => {
  const heavy: Committed = { ...search, fit: 'heavy' };
  expect(searchKey('modpack', heavy)).not.toBe(searchKey('modpack', search));
  // Only packs are looked through by weight.
  expect(searchKey('mod', heavy)).toBe(searchKey('mod', search));
});
