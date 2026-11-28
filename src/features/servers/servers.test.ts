import { describe, expect, it } from 'vitest';
import type { ServerAd } from '../../lib/contracts';
import { filterAds, newerFirst, sortAds } from './servers';

function ad(id: string, overrides: Partial<ServerAd> = {}): ServerAd {
  return {
    id,
    name: `Server ${id}`,
    address: `play${id}.example.net`,
    text: 'A server.',
    version: '1.21.4',
    versions: ['1.21.4'],
    icon: null,
    up: true,
    online: 10,
    max: 100,
    startsAt: null,
    endsAt: 2_000_000_000,
    weight: 10,
    erid: null,
    banner: null,
    licensed: null,
    tags: [],
    vetted: false,
    ...overrides,
  };
}

const ids = (ads: ServerAd[]) => ads.map((a) => a.id);

describe('servers list', () => {
  it('puts newer versions first, snapshots after releases', () => {
    expect(['1.8.9', '1.21.11', '26.3', '1.21.4', '25w14a', '1.21'].sort(newerFirst)).toEqual([
      '26.3',
      '1.21.11',
      '1.21.4',
      '1.21',
      '1.8.9',
      '25w14a',
    ]);
  });

  it('finds by name or address', () => {
    const ads = [
      ad('1', { name: 'Северный Край', tags: ['rpg'] }),
      ad('2', { address: 'mc.blockforge.net', versions: ['1.21.11', '1.21.4'] }),
      ad('3', { tags: ['pvp'] }),
    ];
    expect(ids(filterAds(ads, ''))).toEqual(['1', '2', '3']);
    expect(ids(filterAds(ads, '  северный '))).toEqual(['1']);
    expect(ids(filterAds(ads, 'BLOCKFORGE'))).toEqual(['2']);
    // Junk in the box finds nothing and breaks nothing.
    expect(filterAds(ads, '.*(' + 'x'.repeat(500))).toEqual([]);
  });

  it('orders by the service or newest first', () => {
    const ads = [
      ad('1', { online: 5, startsAt: 100 }),
      ad('2', { online: 50, startsAt: null }),
      ad('3', { up: false, online: null, startsAt: 300 }),
      ad('4', { online: null, startsAt: 200 }),
      ad('5', { online: 50, startsAt: 100 }),
    ];
    expect(ids(sortAds(ads, 'popular'))).toEqual(['1', '2', '3', '4', '5']);
    expect(ids(sortAds(ads, 'newest'))).toEqual(['3', '4', '1', '5', '2']);
  });
});
