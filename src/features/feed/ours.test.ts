import { afterEach, describe, expect, it } from 'vitest';
import type { FeedItem } from '../../lib/contracts';
import { instanceFixture, ourCardFixture as ourCard } from '../../test/fixtures';
import { withOurs } from './list';
import {
  domainOf,
  firstStart,
  forgetOurs,
  hideNews,
  markOpened,
  NEW_FOR_MS,
  ourPlace,
  ourShown,
  systemOf,
  wasOpened,
  type OurPlace,
} from './ours';

const NOW = Date.parse('2026-11-16T12:00:00Z');

const here: OurPlace = { system: 'windows', rtx: false, oldPlayer: false, signedOut: false };

describe('our cards', () => {
  afterEach(() => {
    forgetOurs();
  });

  it('show only on their systems and while their condition does not hold', () => {
    expect(ourShown(ourCard(), here)).toBe(true);
    expect(ourShown(ourCard({ systems: ['windows', 'linux'] }), here)).toBe(true);
    expect(ourShown(ourCard({ systems: ['macos'] }), here)).toBe(false);
    // A card for some systems waits while this one is not known.
    expect(ourShown(ourCard({ systems: ['windows'] }), { ...here, system: null })).toBe(false);
    expect(ourShown(ourCard({ unless: 'rtx' }), { ...here, rtx: true })).toBe(false);
    expect(ourShown(ourCard({ unless: 'oldPlayer' }), { ...here, oldPlayer: true })).toBe(false);
    expect(ourShown(ourCard({ unless: 'signedOut' }), { ...here, signedOut: true })).toBe(false);
    expect(ourShown(ourCard({ unless: 'signedOut' }), here)).toBe(true);
  });

  it('stay hidden once hidden, and an article opens by itself once', () => {
    hideNews('l-20261116-abc123');
    expect(ourShown(ourCard(), here)).toBe(false);
    expect(ourShown(ourCard({ id: 'l-other' }), here)).toBe(true);
    // Junk is never kept.
    hideNews('<img onerror=x>');
    expect(localStorage.getItem('feed.hiddenNews')).not.toContain('img');
    expect(wasOpened('l-a')).toBe(false);
    markOpened('l-a');
    expect(wasOpened('l-a')).toBe(true);
  });

  it('read a junk storage as nothing kept', () => {
    localStorage.setItem('feed.hiddenNews', '{"not":"a list"}');
    localStorage.setItem('feed.firstSeen', 'yesterday');
    expect(ourShown(ourCard(), here)).toBe(true);
    expect(firstStart([], NOW)).toBe(NOW);
  });

  it('count a player new for a week from the first start', () => {
    expect(ourPlace([], 'linux', true, NOW).oldPlayer).toBe(false);
    // The feed was first shown here more than a week ago.
    localStorage.setItem('feed.firstSeen', String(NOW - NEW_FOR_MS - 1));
    expect(ourPlace([], 'linux', true, NOW).oldPlayer).toBe(true);
    forgetOurs();
    // An installation made long ago counts too.
    const old = { ...instanceFixture(), createdAt: '2026-01-01T00:00:00Z' };
    expect(ourPlace([old], 'linux', true, NOW).oldPlayer).toBe(true);
    const place = ourPlace([{ ...instanceFixture(), rtx: null }], 'linux', false, NOW);
    expect(place.signedOut).toBe(true);
    expect(place.rtx).toBe(false);
  });

  it('name a link by its ASCII host, never decoded', () => {
    expect(domainOf('https://www.nvidia.com/drivers?x=1')).toBe('www.nvidia.com');
    expect(domainOf('https://xn--80aswg.xn--p1ai/')).toBe('xn--80aswg.xn--p1ai');
    expect(domainOf('https://пример.рф/')).toBe('xn--e1afmkfd.xn--p1ai');
    expect(domainOf('javascript:alert(1)')).toBeNull();
    expect(domainOf('not a url')).toBeNull();
  });

  it('know only the systems they name', () => {
    expect(systemOf('windows')).toBe('windows');
    expect(systemOf('ios')).toBeNull();
  });
});

describe('withOurs', () => {
  const note = (id: string, date: string): FeedItem => ({
    type: 'note',
    note: {
      id,
      title: id,
      date,
      summary: '',
      translated: false,
      version: null,
      kind: null,
      image: null,
      imageWidth: null,
      imageHeight: null,
      url: null,
    },
  });
  const tile = (date: string) => ({ card: { date } });
  const items = [note('n-1', '2026-11-15T00:00:00Z'), note('n-2', '2026-11-01T00:00:00Z')];

  it('puts our tiles among the list by their time', () => {
    const newer = tile('2026-11-16T00:00:00Z');
    const middle = tile('2026-11-10T00:00:00Z');
    expect(withOurs(items, [middle, newer], false)).toEqual([newer, items[0], middle, items[1]]);
  });

  it('keeps an older tile back while more pages come', () => {
    const old = tile('2026-10-01T00:00:00Z');
    expect(withOurs(items, [old], true)).toEqual(items);
    expect(withOurs(items, [old], false)).toEqual([...items, old]);
  });
});
