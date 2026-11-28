import { afterEach, describe, expect, it } from 'vitest';
import { MAX_RECENT, forgetRecentQueries, recentQueries, rememberQuery } from './recentQueries';

describe('recent queries', () => {
  afterEach(() => {
    forgetRecentQueries();
  });

  it('keeps the newest first, once each, at most a few', () => {
    rememberQuery('sodium');
    rememberQuery('  Iris  ');
    rememberQuery('SODIUM');
    for (let i = 0; i < 10; i += 1) rememberQuery(`q${String(i)}`);
    expect(recentQueries()).toHaveLength(MAX_RECENT);
    expect(recentQueries()[0]).toBe('q9');
    forgetRecentQueries();
    rememberQuery('sodium');
    rememberQuery('  Iris  ');
    rememberQuery('SODIUM');
    expect(recentQueries()).toEqual(['SODIUM', 'Iris']);
  });

  it('leaves out empty, junk and stored things that are not queries', () => {
    rememberQuery('   ');
    rememberQuery('‮\u0000');
    expect(recentQueries()).toEqual([]);
    forgetRecentQueries();
    localStorage.setItem(
      'palette.recent',
      JSON.stringify([42, null, { a: 1 }, 'x'.repeat(5000), ' ok\u0007 ', 'ok']),
    );
    expect(recentQueries()).toEqual(['ok']);
    forgetRecentQueries();
    localStorage.setItem('palette.recent', '{not json');
    expect(recentQueries()).toEqual([]);
  });
});
