import { afterEach, describe, expect, it } from 'vitest';
import type { OperationProgress } from './contracts';
import { gameVersionName, progressPercent, toInt } from './format';
import { loadLanguage, setLanguage } from './strings';

const base: OperationProgress = {
  sessionEpoch: 'e',
  operationId: 'op',
  instanceId: 'i',
  kind: 'install',
  sequence: 1,
  revision: 1,
  phase: 'downloading',
  downloadedBytes: 250,
  totalDownloadBytes: 1000,
  verifiedFiles: 9,
  totalFiles: 10,
  bytesPerSecond: null,
  currentFiles: [],
  approval: null,
  timestamp: '2026-10-19T00:00:00Z',
};

describe('progressPercent', () => {
  it('counts bytes while downloading and files while checking', () => {
    expect(progressPercent(base)).toBe(25);
    expect(progressPercent({ ...base, phase: 'checking_files' })).toBe(90);
  });

  it('is unknown without a total or progress', () => {
    expect(progressPercent(null)).toBeNull();
    expect(progressPercent({ ...base, totalDownloadBytes: null })).toBeNull();
    expect(progressPercent({ ...base, totalDownloadBytes: 0 })).toBeNull();
  });
});

describe('toInt', () => {
  it('reads whole numbers only', () => {
    expect(toInt(' 4096 ')).toBe(4096);
    expect(toInt('4.5')).toBeNaN();
    expect(toInt('')).toBeNaN();
  });
});

describe('gameVersionName', () => {
  afterEach(() => {
    setLanguage('en');
  });

  it('names test versions as Mojang writes them', () => {
    expect(gameVersionName('26.4-snapshot-10')).toBe('26.4 Snapshot 10');
    expect(gameVersionName('26.4-pre-1')).toBe('26.4 Pre-release 1');
    expect(gameVersionName('26.4-rc-1')).toBe('26.4 Release Candidate 1');
  });

  it('keeps releases, weekly snapshots and unknown ids', () => {
    expect(gameVersionName('26.3')).toBe('26.3');
    expect(gameVersionName('24w14a')).toBe('24w14a');
    expect(gameVersionName('1.RV-Pre1')).toBe('1.RV-Pre1');
  });

  it('uses the chosen language', async () => {
    setLanguage(await loadLanguage('ru'));
    expect(gameVersionName('26.4-snapshot-10')).toBe('26.4 снапшот 10');
    expect(gameVersionName('26.4-pre-1')).toBe('26.4 пре-релиз 1');
  });
});
