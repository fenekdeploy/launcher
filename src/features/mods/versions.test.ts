import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ModsVersion } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { loaderOf, userFacingPhoneRisks } from './helpers';
import { bestPack, bestVersion, dayOf, displayVersionNumber, pageOf, shortDayOf } from './versions';

describe('dayOf', () => {
  const now = Date.UTC(2026, 9, 23);

  it('names the day, with the year only when it is another one', () => {
    expect(dayOf(Date.UTC(2026, 9, 12, 12) / 1000, now)).toBe('October 12');
    expect(shortDayOf(Date.UTC(2025, 9, 12, 12) / 1000, now)).toBe('Oct 12, 2025');
  });

  it('gives no date for a time the catalog should never send', () => {
    for (const seconds of [0, -5, Number.NaN, Number.POSITIVE_INFINITY, 1e13, 9.2e18]) {
      expect(dayOf(seconds, now)).toBe('');
      expect(shortDayOf(seconds, now)).toBe('');
    }
  });
});

describe('bestVersion on a phone', () => {
  const fabric = instanceFixture({
    versionId: '1.21.4',
    loader: { kind: 'fabric', version: '0.16.10' },
  });

  const makeVersion = (id: string, overrides: Partial<ModsVersion> = {}): ModsVersion => ({
    id,
    projectId: 'p1',
    number: id,
    name: id,
    changelog: [],
    channel: 'release',
    published: 1_760_000_000,
    downloads: 100,
    saved: 'none',
    games: ['1.21.4'],
    loaders: ['fabric'],
    files: [
      {
        name: `${id}.jar`,
        size: 1024,
        sha256: null,
        primary: true,
        url: null,
        held: false,
        checked: false,
      },
    ],
    dependencies: [],
    goneAt: null,
    source: null,
    phone: [],
    pcOnly: [],
    ...overrides,
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('prefers a phone-compatible version over a newer pcOnly release on Android', () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    const newerPcOnly = makeVersion('2.0', { pcOnly: ['windows', 'linux'] });
    const olderCompat = makeVersion('1.0', { pcOnly: [] });
    expect(bestVersion('mod', [newerPcOnly, olderCompat], fabric, false)?.id).toBe('1.0');
  });

  it('falls back to a pcOnly version on Android when no compatible version exists', () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    const onlyPc = makeVersion('2.0', { pcOnly: ['windows', 'linux'] });
    expect(bestVersion('mod', [onlyPc], fabric, false)?.id).toBe('2.0');
  });

  it('keeps the newest release on desktop regardless of pcOnly', () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (X11; Linux x86_64)');
    const newerPcOnly = makeVersion('2.0', { pcOnly: ['windows', 'linux'] });
    const olderCompat = makeVersion('1.0', { pcOnly: [] });
    expect(bestVersion('mod', [newerPcOnly, olderCompat], fabric, false)?.id).toBe('2.0');
  });

  it('prefers a working version over a newer version that failed on all test phones', () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    const broken = makeVersion('2.0', {
      phoneFail: [
        {
          game: '1.21.4',
          loader: 'fabric',
          loaderVersion: '0.20.1',
          phones: 3,
          passed: 0,
          failed: 3,
          reason: 'gl_unsupported',
          failedSlots: ['adreno', 'mali-old', 'tablet'],
          at: 1_760_000_000,
        },
      ],
    });
    const partial = makeVersion('1.5', {
      phone: [
        {
          game: '1.21.4',
          loader: 'fabric',
          loaderVersion: '0.20.1',
          phones: 3,
          passed: 2,
          at: 1_760_000_000,
        },
      ],
      phoneFail: [
        {
          game: '1.21.4',
          loader: 'fabric',
          loaderVersion: '0.20.1',
          phones: 3,
          passed: 2,
          failed: 1,
          reason: 'native_crash',
          failedSlots: ['mali-old'],
          at: 1_760_000_000,
        },
      ],
    });
    const working = makeVersion('1.0');
    expect(bestVersion('mod', [broken, partial, working], fabric, false)?.id).toBe('1.0');
    expect(bestVersion('mod', [broken, partial], fabric, false)?.id).toBe('1.5');
  });

  it('prefers desktop-compatible versions over likely_incompatible or os_incompatible ones', () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Macintosh; Mac OS X)');
    const macIntelOnly = makeVersion('2.0', {
      nativeTargets: ['macos-x64'],
      nativeCompat: 'likely_incompatible',
      nativePlatforms: ['macos-x64'],
    });
    const manualBlocked = makeVersion('1.9', {
      incompatibleOs: ['macos-arm64'],
      nativeCompat: 'os_incompatible',
    });
    const universal = makeVersion('1.5', {
      nativeTargets: ['macos-x64', 'macos-arm64'],
      nativeCompat: 'ok',
    });
    expect(bestVersion('mod', [macIntelOnly, manualBlocked, universal], fabric, false)?.id).toBe(
      '1.5',
    );
    expect(bestVersion('mod', [macIntelOnly, manualBlocked], fabric, false)?.id).toBe('2.0');
  });

  it('deprioritizes manually marked os_incompatible versions on a phone even with a past pass', () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    const blocked = makeVersion('2.0', {
      nativeCompat: 'os_incompatible',
      incompatibleOs: ['android'],
      phone: [
        {
          game: '1.21.4',
          loader: 'fabric',
          loaderVersion: '0.20.1',
          phones: 2,
          passed: 2,
          at: 1_760_000_000,
        },
      ],
    });
    const clean = makeVersion('1.0');
    expect(bestVersion('mod', [blocked, clean], fabric, false)?.id).toBe('1.0');
  });
});

describe('userFacingPhoneRisks', () => {
  it('surfaces only high-precision flags on unverified versions', () => {
    expect(
      userFacingPhoneRisks({
        phone: [],
        pcOnly: [],
        phoneRisks: ['vulkan_only', 'desktop_gui', 'desktop_gl', 'runtime_native_dl'],
      }),
    ).toEqual(['vulkan_only', 'desktop_gui']);
    expect(
      userFacingPhoneRisks({
        phone: [],
        pcOnly: [],
        phoneRisks: ['desktop_gl', 'runtime_native_dl'],
      }),
    ).toEqual([]);
  });

  it('suppresses soft risks when real phone checks, pcOnly, os_incompatible, or phoneFail exist', () => {
    expect(
      userFacingPhoneRisks({
        phone: [
          {
            game: '1.21.4',
            loader: 'fabric',
            loaderVersion: '0.20.1',
            phones: 3,
            passed: 3,
            at: 1_760_000_000,
          },
        ],
        pcOnly: [],
        phoneRisks: ['vulkan_only'],
      }),
    ).toEqual([]);
    expect(
      userFacingPhoneRisks({
        phone: [],
        pcOnly: ['windows'],
        phoneRisks: ['desktop_gui'],
      }),
    ).toEqual([]);
    expect(
      userFacingPhoneRisks({
        phone: [],
        pcOnly: [],
        nativeCompat: 'os_incompatible',
        phoneRisks: ['vulkan_only'],
      }),
    ).toEqual([]);
    expect(
      userFacingPhoneRisks({
        phone: [],
        pcOnly: [],
        phoneFail: [
          {
            game: '1.21.4',
            loader: 'fabric',
            loaderVersion: '0.20.1',
            phones: 3,
            passed: 0,
            failed: 3,
            reason: 'gl_unsupported',
            failedSlots: ['adreno'],
            at: 1_760_000_000,
          },
        ],
        phoneRisks: ['vulkan_only'],
      }),
    ).toEqual([]);
  });
});

describe('bestPack', () => {
  const makePackVersion = (id: string, overrides: Partial<ModsVersion> = {}): ModsVersion => ({
    id,
    projectId: 'pack-1',
    number: id,
    name: id,
    changelog: [],
    channel: 'release',
    published: 1_760_000_000,
    downloads: 100,
    saved: 'all',
    games: ['1.21.1'],
    loaders: ['fabric'],
    files: [
      {
        name: `${id}.mrpack`,
        size: 2048,
        sha256: null,
        primary: true,
        url: null,
        held: false,
        checked: true,
      },
    ],
    dependencies: [],
    goneAt: null,
    source: 'modrinth',
    phone: [],
    pcOnly: [],
    ...overrides,
  });

  it('keeps unchecked and queued packs working as before', () => {
    const newer = makePackVersion('2.0', { packCheck: 'queued' });
    const older = makePackVersion('1.0');
    expect(bestPack([newer, older])?.id).toBe('2.0');
  });

  it('picks the newest passing version over newer failing or queued versions', () => {
    const failedNew = makePackVersion('3.0', { packCheck: 'fails' });
    const queuedNew = makePackVersion('2.5', { packCheck: 'queued' });
    const worksNew = makePackVersion('2.0', { packCheck: 'works' });
    const worksOld = makePackVersion('1.0', { packCheck: 'works' });
    expect(bestPack([failedNew, queuedNew, worksNew, worksOld])?.id).toBe('2.0');
  });

  it('honors newestWorking when provided by the catalog versions page', () => {
    const failedNew = makePackVersion('2.0', { packCheck: 'static_fail' });
    const betaWorks = makePackVersion('1.5-beta', { channel: 'beta', packCheck: 'works' });
    const releaseWorks = makePackVersion('1.0', { channel: 'release', packCheck: 'works' });
    expect(bestPack([failedNew, betaWorks, releaseWorks], '1.5-beta')?.id).toBe('1.5-beta');
    expect(
      pageOf({ total: 3, versions: [], games: [], loaders: [], newestWorking: '1.5-beta' }),
    ).toEqual({
      total: 3,
      versions: [],
      games: [],
      loaders: [],
      newestWorking: '1.5-beta',
    });
  });

  it('returns undefined when runtime checks have failed and no passing version exists', () => {
    const failedNew = makePackVersion('2.0', { packCheck: 'fails' });
    const queuedOld = makePackVersion('1.0', { packCheck: 'queued' });
    expect(bestPack([failedNew, queuedOld])).toBeUndefined();
    expect(bestPack([makePackVersion('1.0', { packCheck: 'static_fail' })])?.id).toBe('1.0');
  });
});

describe('displayVersionNumber', () => {
  it('strips trailing archive and mod file extensions case-insensitively', () => {
    expect(displayVersionNumber("Vuzj's 3D Christmas Tools (Version 1.0.0).zip")).toBe(
      "Vuzj's 3D Christmas Tools (Version 1.0.0)",
    );
    expect(displayVersionNumber('sodium-fabric-0.6.0.JAR')).toBe('sodium-fabric-0.6.0');
    expect(displayVersionNumber('Fabulously.Optimized-6.6.0.mrpack')).toBe(
      'Fabulously.Optimized-6.6.0',
    );
    expect(displayVersionNumber('pack-1.0.tar.gz')).toBe('pack-1.0');
  });

  it('keeps normal version numbers and extension-only strings intact', () => {
    expect(displayVersionNumber('0.6.0+mc1.21.1')).toBe('0.6.0+mc1.21.1');
    expect(displayVersionNumber('.zip')).toBe('.zip');
  });
});

describe('loaderOf', () => {
  const on = (kind: 'fabric' | 'quilt' | 'legacyfabric' | 'cleanroom' | 'labymod' | 'ornithe') =>
    instanceFixture({ versionId: '1.21.1', loader: { kind, version: '1' } });

  it('names a loader the catalog filters by, so the search is never refused', () => {
    expect(loaderOf('mod', on('fabric'))).toBe('fabric');
    expect(loaderOf('mod', on('quilt'))).toBe('quilt');
    expect(loaderOf('mod', on('legacyfabric'))).toBe('legacy-fabric');
    expect(loaderOf('mod', on('cleanroom'))).toBe('forge');
    expect(loaderOf('mod', on('labymod'))).toBe('');
    expect(loaderOf('mod', on('ornithe'))).toBe('');
    expect(loaderOf('shader', on('fabric'))).toBe('');
    expect(loaderOf('mod', null)).toBe('');
  });
});
