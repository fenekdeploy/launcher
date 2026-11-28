import { afterEach, describe, expect, it } from 'vitest';
import {
  MAX_TRUSTED,
  forgetTrusted,
  setAlwaysAsk,
  trust,
  trustedBuild,
  trustedOf,
  untrust,
} from './trusted';

const KEY = 'servers.trusted';

const entry = {
  server: '4812',
  build: 2,
  name: 'Block Town',
  buildName: 'Light',
  address: 'play.example.net',
};

afterEach(() => {
  forgetTrusted();
});

describe('trusted servers', () => {
  it('joins at once only with the build that was trusted', () => {
    expect(trustedBuild('4812', null)).toBeNull();
    expect(trust(entry)).toBe(true);
    expect(trustedBuild('4812', null)).toBe(2);
    expect(trustedBuild('4812', 2)).toBe(2);
    expect(trustedBuild('4812', 1)).toBeNull();
    expect(trustedBuild('7', null)).toBeNull();
    setAlwaysAsk(true);
    expect(trustedBuild('4812', 2)).toBeNull();
    setAlwaysAsk(false);
    untrust('4812');
    expect(trustedBuild('4812', 2)).toBeNull();
  });

  it('reads back only what we wrote, bounded', () => {
    localStorage.setItem(
      KEY,
      JSON.stringify([
        { ...entry, added: 1 },
        { ...entry, server: 'a7' },
        { ...entry, server: '9', build: 5 },
        { ...entry, server: '10', address: 'evil.com\r\nx' },
        { ...entry, server: '11', name: '‮' },
        { ...entry, server: '4812', build: 1 },
        'junk',
        ...Array.from({ length: 300 }, (_, i) => ({ ...entry, server: String(100 + i) })),
      ]),
    );
    forgetTrustedMemoryOnly();
    expect(trustedBuild('4812', null)).toBe(2);
    expect(trustedBuild('9', null)).toBeNull();
    expect(trustedBuild('10', null)).toBeNull();
    expect(trustedBuild(String(100 + MAX_TRUSTED), null)).toBeNull();
    expect(trustedOf({ ...entry, name: ' A\u0000b ', added: -1 })).toEqual({
      ...entry,
      name: 'Ab',
      added: 0,
    });
  });

  it('survives storage that cannot be read', () => {
    localStorage.setItem(KEY, '{');
    forgetTrustedMemoryOnly();
    expect(trustedBuild('4812', null)).toBeNull();
    expect(trust(entry)).toBe(true);
    expect(trustedBuild('4812', null)).toBe(2);
  });
});

/** Drops what this run read, so storage is read again. */
function forgetTrustedMemoryOnly() {
  const kept = localStorage.getItem(KEY);
  forgetTrusted();
  if (kept !== null) localStorage.setItem(KEY, kept);
}
