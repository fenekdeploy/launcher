import { describe, expect, it } from 'vitest';

import labymodList from '../../../shared/labymod.json';
import pinned from '../../../shared/liteloader.json';
import {
  LABYMOD_GAMES,
  LITELOADER_GAMES,
  MOD_LOADER_KINDS,
  gameLabel,
  legacyFabricGame,
  loaderVersionLabel,
  loadersFor,
  swapLoader,
} from './loaderLabel';

describe('loader labels', () => {
  it('names loader versions the way people do', () => {
    expect(loaderVersionLabel({ kind: 'forge', version: '1.21.1-52.1.0' }, '1.21.1')).toBe(
      '52.1.0',
    );
    expect(loaderVersionLabel({ kind: 'fabric', version: '0.16.14' }, '1.21.1')).toBe('0.16.14');
    expect(loaderVersionLabel({ kind: 'optifine', version: '1.21.1_HD_U_J1' }, '1.21.1')).toBe(
      'HD U J1',
    );
    expect(loaderVersionLabel({ kind: 'optifine', version: '1.8.0_HD_U_I7' }, '1.8')).toBe(
      'HD U I7',
    );
    expect(
      gameLabel({
        versionId: '1.21.10',
        loader: { kind: 'optifine', version: '1.21.10_HD_U_J7_pre11' },
      }),
    ).toContain('OptiFine HD U J7 pre11');
  });

  it('offers OptiFine for installations but not for mods', () => {
    expect(MOD_LOADER_KINDS).not.toContain('optifine');
    expect(MOD_LOADER_KINDS).toContain('neoforge');
  });
});

describe('loadersFor', () => {
  const at = (id: string, releaseTime: string | null) => ({ id, releaseTime });

  it('keeps the usual row for newer versions', () => {
    expect(loadersFor(at('1.21.1', '2024-08-08T08:24:45+00:00'), 'none')).toEqual([
      'none',
      'fabric',
      'quilt',
      'forge',
      'neoforge',
      'optifine',
      'labymod',
    ]);
    expect(loadersFor(at('1.16.5', '2021-01-14T16:05:32+00:00'), 'none')).toEqual([
      'none',
      'fabric',
      'quilt',
      'forge',
      'optifine',
      'labymod',
    ]);
    // LabyMod only where a reviewed build is for the game.
    expect(loadersFor(at('1.21.2', '2024-10-22T09:00:00+00:00'), 'none')).not.toContain('labymod');
    expect(loadersFor(undefined, 'none')).not.toContain('labymod');
  });

  it('offers Legacy Fabric and Ornithe instead of Fabric and Quilt before 1.14', () => {
    expect(loadersFor(at('1.8.9', '2015-12-03T09:24:39+00:00'), 'none')).toEqual([
      'none',
      'legacyfabric',
      'ornithe',
      'ornithequilt',
      'forge',
      'liteloader',
      'optifine',
      'labymod',
    ]);
    expect(loadersFor(at('1.13.2', '2018-10-22T11:41:07+00:00'), 'none')).toEqual([
      'none',
      'legacyfabric',
      'ornithe',
      'ornithequilt',
      'forge',
      'optifine',
    ]);
    expect(loadersFor(at('1.2.5', '2012-03-29T22:00:00+00:00'), 'none')).toEqual([
      'none',
      'ornithe',
      'forge',
      'modloader',
      'optifine',
    ]);
    // Beta and Alpha: Ornithe only; the list of each loader still decides.
    expect(loadersFor(at('b1.7.3', '2011-07-07T22:00:00+00:00'), 'none')).toContain('ornithe');
    // Babric on Beta 1.7.3 alone.
    expect(loadersFor(at('b1.7.3', '2011-07-07T22:00:00+00:00'), 'none')).toContain('babric');
    expect(loadersFor(at('b1.7.2', '2011-07-01T22:00:00+00:00'), 'none')).not.toContain('babric');
    expect(loadersFor(undefined, 'none')).not.toContain('babric');
    // ModLoader on the versions it has a pinned build for.
    expect(loadersFor(at('b1.7.3', '2011-07-07T22:00:00+00:00'), 'none')).toContain('modloader');
    expect(loadersFor(at('a1.2.6', '2010-12-02T22:00:00+00:00'), 'none')).toContain('modloader');
    expect(loadersFor(at('1.6.2', '2013-07-05T13:09:02+00:00'), 'none')).toContain('modloader');
    expect(loadersFor(at('1.6.4', '2013-09-19T15:52:37+00:00'), 'none')).not.toContain('modloader');
    expect(loadersFor(at('1.12.2', '2017-09-18T08:39:46+00:00'), 'none')).not.toContain(
      'modloader',
    );
    expect(loadersFor(undefined, 'none')).not.toContain('modloader');
    // Quilt Loader from 1.3, the first game in one jar.
    expect(loadersFor(at('1.3.1', '2012-07-31T22:00:00+00:00'), 'none')).toContain('ornithequilt');
    expect(loadersFor(at('b1.7.3', '2011-07-07T22:00:00+00:00'), 'none')).not.toContain(
      'ornithequilt',
    );
    expect(loadersFor(at('1.14', '2019-04-23T14:52:44+00:00'), 'none')).not.toContain('ornithe');
    expect(loadersFor(undefined, 'none')).not.toContain('ornithe');
    expect(loadersFor(at('special', null), 'none')).not.toContain('ornithequilt');
  });

  it('keeps the chosen loader and a version without a date', () => {
    expect(loadersFor(at('1.8.9', '2015-12-03T09:24:39+00:00'), 'fabric')).toContain('fabric');
    expect(loadersFor(at('special', null), 'none')).toEqual([
      'none',
      'fabric',
      'quilt',
      'forge',
      'neoforge',
      'optifine',
    ]);
    expect(loadersFor(undefined, 'none')).not.toContain('legacyfabric');
    expect(loadersFor(undefined, 'none')).not.toContain('liteloader');
  });

  it('offers LiteLoader on the versions it has pinned builds for', () => {
    const games = [...new Set(pinned.builds.map((b) => b.game))];
    expect([...LITELOADER_GAMES].sort()).toEqual(games.sort());
    expect(loadersFor(at('1.5.2', '2013-04-25T15:45:00+00:00'), 'none')).toContain('liteloader');
    expect(loadersFor(at('1.5.1', '2013-03-20T10:00:00+00:00'), 'none')).not.toContain(
      'liteloader',
    );
  });

  it('offers Cleanroom on 1.12.2 only, and lets it trade places with Forge there', () => {
    expect(loadersFor(at('1.12.2', '2017-09-18T08:39:46+00:00'), 'none')).toEqual([
      'none',
      'legacyfabric',
      'ornithe',
      'ornithequilt',
      'forge',
      'cleanroom',
      'liteloader',
      'optifine',
      'labymod',
    ]);
    for (const id of ['1.12.1', '1.7.10', '1.21.1'])
      expect(loadersFor(at(id, '2017-08-03T12:40:39+00:00'), 'none')).not.toContain('cleanroom');
    expect(loadersFor(undefined, 'none')).not.toContain('cleanroom');
    expect(swapLoader('forge', '1.12.2')).toBe('cleanroom');
    expect(swapLoader('cleanroom', '1.12.2')).toBe('forge');
    expect(swapLoader('forge', '1.7.10')).toBe('lwjgl3ify');
    expect(swapLoader('lwjgl3ify', '1.7.10')).toBe('forge');
    expect(swapLoader('forge', '1.8.9')).toBeNull();
    expect(swapLoader('cleanroom', '1.7.10')).toBeNull();
    expect(swapLoader('legacyfabric', '1.12.2')).toBeNull();
  });

  it('tells the releases Legacy Fabric serves', () => {
    for (const id of ['1.3.1', '1.8.9', '1.12.2', '1.13.2'])
      expect(legacyFabricGame(id)).toBe(true);
    for (const id of ['1.14', '1.2.5', '18w43b', '1.12.2-pre1', '26.1', ''])
      expect(legacyFabricGame(id)).toBe(false);
  });
});

describe('LABYMOD_GAMES', () => {
  it('names the games of the built-in LabyMod list', () => {
    const games = new Set(labymodList.builds.flatMap((b) => b.games.map((g) => g.game)));
    expect([...LABYMOD_GAMES].sort()).toEqual([...games].sort());
  });

  it('uses runtime labymodGames when supplied so signed updates and kill-switches apply', () => {
    const release = { id: '1.21.1', releaseTime: '2024-08-08T08:24:45+00:00' };
    const future = { id: '26.9', releaseTime: '2026-12-01T00:00:00+00:00' };
    // Remote kill-switch (empty signed list): hides the pill for built-in versions.
    expect(loadersFor(release, 'none', new Set())).not.toContain('labymod');
    // New version delivered by signed list: shows the pill without a launcher update.
    expect(loadersFor(future, 'none', new Set(['26.9']))).toContain('labymod');
    expect(loadersFor(future, 'none', new Set())).not.toContain('labymod');
  });
});
