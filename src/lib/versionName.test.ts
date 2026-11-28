import { describe, expect, it } from 'vitest';
import { parseTestVersion, versionName, type TestKind } from './versionName';

const english = (kind: TestKind, release: string, n: string) =>
  `${release} ${{ snapshot: 'Snapshot', pre: 'Pre-release', rc: 'Release Candidate' }[kind]} ${n}`;

describe('parseTestVersion', () => {
  it('reads the ids Mojang uses for test versions', () => {
    expect(parseTestVersion('26.4-snapshot-10')).toEqual({
      release: '26.4',
      kind: 'snapshot',
      n: 10,
    });
    expect(parseTestVersion('26.4-pre-1')).toEqual({ release: '26.4', kind: 'pre', n: 1 });
    expect(parseTestVersion('26.3-rc-3')).toEqual({ release: '26.3', kind: 'rc', n: 3 });
    expect(parseTestVersion('1.21.10-pre2')).toEqual({ release: '1.21.10', kind: 'pre', n: 2 });
    expect(parseTestVersion('1.16-rc1')).toEqual({ release: '1.16', kind: 'rc', n: 1 });
    expect(parseTestVersion('1.14 Pre-Release 1')).toEqual({ release: '1.14', kind: 'pre', n: 1 });
    expect(parseTestVersion('1.14.4 Pre-Release 7')).toEqual({
      release: '1.14.4',
      kind: 'pre',
      n: 7,
    });
  });

  it('leaves releases, weekly snapshots and old versions alone', () => {
    for (const id of ['26.3', '1.21.10', '24w14a', '25w45a', 'b1.7.3', 'a1.0.4', 'rd-132211']) {
      expect(parseTestVersion(id)).toBeNull();
    }
  });

  it('refuses odd and junk ids', () => {
    for (const id of [
      '',
      ' 26.4-pre-1',
      '26.4-pre-1 ',
      '26.4-pre-',
      '26.4-pre-01',
      '26.4-pre-1000',
      '26.4-PRE-1',
      '26.4-beta-1',
      '26.4-snapshot-10a',
      '1.RV-Pre1',
      '1.14.3 - Combat Test',
      '26-pre-1',
      '1234.4-pre-1',
      '26.4-pre-1\n',
      '26.4-pre-١',
      '26.4.1.2-rc-1',
      '<b>26.4</b>-pre-1',
      `26.4-snapshot-${'1'.repeat(40)}`,
      'x'.repeat(10_000),
    ]) {
      expect(parseTestVersion(id)).toBeNull();
    }
    expect(parseTestVersion(null as unknown as string)).toBeNull();
    expect(parseTestVersion(42 as unknown as string)).toBeNull();
  });
});

describe('versionName', () => {
  it('names test versions in the words given', () => {
    expect(versionName('26.4-snapshot-10', english)).toBe('26.4 Snapshot 10');
    expect(versionName('26.4-pre-1', english)).toBe('26.4 Pre-release 1');
    expect(versionName('26.4-rc-2', english)).toBe('26.4 Release Candidate 2');
    expect(versionName('1.21-pre1', english)).toBe('1.21 Pre-release 1');
    expect(versionName('1.14 Pre-Release 3', english)).toBe('1.14 Pre-release 3');
  });

  it('gives any other id back as it is', () => {
    for (const id of ['26.3', '24w14a', 'b1.7.3', '1.RV-Pre1', '', 'Fabric 0.16']) {
      expect(versionName(id, english)).toBe(id);
    }
  });

  it('passes the words only what it read', () => {
    const seen: string[] = [];
    versionName('26.4-snapshot-7', (kind, release, n) => {
      seen.push(kind, release, n);
      return '';
    });
    expect(seen).toEqual(['snapshot', '26.4', '7']);
  });
});
