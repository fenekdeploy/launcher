import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  helpLinkOf,
  instanceLinkOf,
  inviteLinkOf,
  isSiteLink,
  openScreenOf,
  playLinkOf,
  readShareCode,
  serverLinkOf,
  shareLinkOf,
  sharePageOf,
  shownShareCode,
  siteLinkOf,
  versionLinkOf,
} from './siteLinks';
import { ipc } from './ipc';
import { loadAddedSiteLanguages, resetSiteLanguagesForTests, sitePageUrl } from './sitePage';

describe('siteLinkOf', () => {
  it('reads the pages of the site and the launcher links', () => {
    for (const [text, kind, slug] of [
      ['https://fenek.to/ru/mod/sodium-extra/', 'mod', 'sodium-extra'],
      ['https://fenek.to/ru/mod/sodium-extra', 'mod', 'sodium-extra'],
      ['fenek.to/mod/sodium-extra/', 'mod', 'sodium-extra'],
      ['fenek.to/en/mod/sodium-extra', 'mod', 'sodium-extra'],
      ['  https://www.fenek.to/ar/shader/bsl/  ', 'shader', 'bsl'],
      ['https://fenek.to/ru/modpack/cobblemon?ref=1#versions', 'modpack', 'cobblemon'],
      ['http://fenek.to/ru/map/skyblock_2', 'world', 'skyblock_2'],
      ['HTTPS://FENEK.TO/ru/datapack/a-b', 'datapack', 'a-b'],
      ['https://fenek.to/ru/resourcepack/x', 'resourcepack', 'x'],
      ['https://fenek.to/es/mod/sodium/', 'mod', 'sodium'],
      ['https://fenek.to/uk/shader/iris/', 'shader', 'iris'],
      ['https://fenek.to/pt-br/modpack/fast/', 'modpack', 'fast'],
      ['fenek://mod/sodium', 'mod', 'sodium'],
      ['FENEK://map/one/', 'world', 'one'],
      [
        'https://fenek.to/search/?open=mod/veinminer-curseforge-d3114d',
        'mod',
        'veinminer-curseforge-d3114d',
      ],
      ['https://fenek.to/ru/search?open=shader/bsl', 'shader', 'bsl'],
      ['fenek.to/search/?q=vein&open=map/one', 'world', 'one'],
    ] as const) {
      expect(siteLinkOf(text), text).toEqual({ kind, slug });
    }
    expect(sharePageOf('K7QM3XRP', 'pt-BR')).toBe('https://fenek.to/pt-br/share/K7QM-3XRP/');
    expect(sharePageOf('K7QM3XRP', 'es-MX')).toBe('https://fenek.to/es/share/K7QM-3XRP/');
    expect(sharePageOf('K7QM3XRP', 'pt-PT')).toBe('https://fenek.to/share/K7QM-3XRP/');
  });

  it('leaves everything else to the word search', () => {
    for (const text of [
      '',
      'sodium',
      'sodium extra',
      'https://fenek.to/ru/mod/sodium extra',
      'https://fenek.to/ru/mod',
      'https://fenek.to/en/ru/mod/sodium',
      'https://fenek.to/mod',
      'https://fenek.to/ru/sodium',
      'https://fenek.to/de/mod/sodium',
      'https://fenek.to/ru/mods/sodium',
      'https://fenek.to/ru/world/sodium',
      'https://fenek.to/ru/constructor/sodium',
      'https://fenek.to/ru/mod/sodium/versions',
      'https://fenek.to/ru/mod/Sodium',
      'https://fenek.to/ru/mod/-sodium',
      'https://fenek.to/ru/mod/so%2Fdium',
      'https://fenek.to/ru/mod/%2e%2e',
      'https://fenek.to/ru/mod/../../etc',
      'https://fenek.to:8443/ru/mod/sodium',
      'https://user:pass@fenek.to/ru/mod/sodium',
      'https://fenek.to.evil.example/ru/mod/sodium',
      'https://evil.example/fenek.to/ru/mod/sodium',
      'https://evillapi.sh/ru/mod/sodium',
      'https://mods.lapi.sh/ru/mod/sodium',
      'ftp://fenek.to/ru/mod/sodium',
      'javascript:alert(1)',
      'file:///ru/mod/sodium',
      'fenek://mod/sodium?install=1',
      'fenek://mod/sodium/versions',
      'fenek://world/sodium',
      'fenek://constructor/sodium',
      'fenek://__proto__/x',
      'fenek://toString/x',
      'https://fenek.to/ru/__proto__/x',
      `https://fenek.to/ru/mod/${'a'.repeat(65)}`,
      `https://fenek.to/ru/mod/a?${'b'.repeat(400)}`,
      'https://fenek.to/search/',
      'https://fenek.to/search/?open=mod',
      'https://fenek.to/search/?open=mod/sodium/versions',
      'https://fenek.to/search/?open=mod/../admin',
      'https://fenek.to/de/search/?open=mod/sodium',
      'https://fenek.to/ru/x/search/?open=mod/sodium',
      'https://fenek.to/ru/mod/sodium/search?open=mod/x',
      'https://fenek.to/search/?open=__proto__/x',
    ]) {
      expect(siteLinkOf(text), text).toBeNull();
    }
  });
});

describe('isSiteLink', () => {
  it('takes only a known kind and a catalog slug from the core', () => {
    expect(isSiteLink({ kind: 'world', slug: 'skyblock' })).toBe(true);
    for (const value of [
      null,
      undefined,
      'fenek://mod/sodium',
      {},
      { kind: 'map', slug: 'skyblock' },
      { kind: 'mod', slug: '' },
      { kind: 'mod', slug: '../x' },
      { kind: 'mod', slug: 1 },
      { kind: 'toString', slug: 'x' },
    ]) {
      expect(isSiteLink(value)).toBe(false);
    }
  });
});

describe('serverLinkOf', () => {
  it('takes a server only by its number', () => {
    expect(serverLinkOf({ kind: 'server', slug: '1042' })).toEqual({ kind: 'listing', id: '1042' });
    expect(serverLinkOf({ kind: 'server', slug: 'a77' })).toEqual({ kind: 'ad', id: '77' });
    for (const value of [
      null,
      'server',
      { kind: 'server' },
      { kind: 'server', slug: 1042 },
      { kind: 'server', slug: '0' },
      { kind: 'server', slug: 'play.example.com' },
      { kind: 'mod', slug: '1042' },
    ]) {
      expect(serverLinkOf(value)).toBeNull();
    }
    expect(isSiteLink({ kind: 'server', slug: '1042' })).toBe(false);
  });

  it('reads what a link to play asks', () => {
    expect(playLinkOf({ kind: 'play', slug: '4812', build: 2, from: 'qr' })).toEqual({
      server: '4812',
      build: 2,
      from: 'qr',
    });
    expect(playLinkOf({ kind: 'play', slug: '4812' })).toEqual({
      server: '4812',
      build: null,
      from: 'link',
    });
    expect(playLinkOf({ kind: 'play', slug: '7', build: 9, from: 'Evil word' })).toEqual({
      server: '7',
      build: null,
      from: 'link',
    });
    for (const value of [null, { kind: 'server', slug: '7' }, { kind: 'play', slug: 'a7' }]) {
      expect(playLinkOf(value)).toBeNull();
    }
  });

  it('opens a catalog server a link to play on names', () => {
    expect(serverLinkOf({ kind: 'play', slug: '4812', build: 2, from: 'qr' })).toEqual({
      kind: 'listing',
      id: '4812',
    });
    for (const slug of ['a77', '0', '4812/2', 'play.example.com']) {
      expect(serverLinkOf({ kind: 'play', slug })).toBeNull();
    }
  });
});

describe('share codes', () => {
  it('reads a code as players type or paste it', () => {
    expect(readShareCode('k7qm-3xrp')).toBe('K7QM3XRP');
    expect(readShareCode('  K7QM 3XRP ')).toBe('K7QM3XRP');
    expect(readShareCode('fenek://share/K7QM-3XRP/')).toBe('K7QM3XRP');
    expect(shownShareCode('K7QM3XRP')).toBe('K7QM-3XRP');
    expect(readShareCode('https://fenek.to/ru/share/K7QM-3XRP')).toBe('K7QM3XRP');
    expect(readShareCode('fenek.to/ar/share/k7qm3xrp/?from=chat')).toBe('K7QM3XRP');
    expect(readShareCode('https://evil.example/ru/share/K7QM-3XRP')).toBeNull();
    expect(readShareCode('https://fenek.to/de/share/K7QM-3XRP')).toBeNull();
    expect(readShareCode('https://fenek.to/share/K7QM-3XRP/')).toBe('K7QM3XRP');
    expect(sharePageOf('K7QM3XRP', 'ru')).toBe('https://fenek.to/ru/share/K7QM-3XRP/');
    expect(sharePageOf('K7QM3XRP', 'de')).toBe('https://fenek.to/share/K7QM-3XRP/');
    for (const junk of [
      '',
      'K7QM3XR',
      'K7QM3XRPA',
      'K7QM-3XR0',
      'K7QM-3XRI',
      'К7QM3XRP',
      'fenek://mod/K7QM3XRP',
      'https://fenek.to/share/K7QM3XRP/x',
      '<img src=x>',
      '-'.repeat(40),
    ]) {
      expect(readShareCode(junk)).toBeNull();
    }
  });

  it('opens only a game version the core passed', () => {
    expect(versionLinkOf({ kind: 'version', slug: '26.4-rc-1' })).toBe('26.4-rc-1');
    expect(versionLinkOf({ kind: 'version', slug: 'b1.7.3' })).toBe('b1.7.3');
    for (const slug of ['', '.x', '-x', '1.21 9', '1/2', 'a'.repeat(65), 7]) {
      expect(versionLinkOf({ kind: 'version', slug })).toBeNull();
    }
    expect(versionLinkOf({ kind: 'mod', slug: '1.21.9' })).toBeNull();
    expect(versionLinkOf(null)).toBeNull();
    expect(isSiteLink({ kind: 'version', slug: '1.21.9' })).toBe(false);
  });

  it('opens only a share link the core passed', () => {
    expect(shareLinkOf({ kind: 'share', slug: 'K7QM3XRP' })).toBe('K7QM3XRP');
    expect(shareLinkOf({ kind: 'share', slug: 'k7qm3xrp' })).toBeNull();
    expect(shareLinkOf({ kind: 'mod', slug: 'K7QM3XRP' })).toBeNull();
    expect(shareLinkOf({ kind: 'share', slug: 7 })).toBeNull();
    expect(shareLinkOf(null)).toBeNull();
    expect(isSiteLink({ kind: 'share', slug: 'K7QM3XRP' })).toBe(false);
  });

  it("opens only a help guide's screen the core passed", () => {
    expect(openScreenOf({ kind: 'open', slug: 'installations' })).toBe('installations');
    expect(openScreenOf({ kind: 'open', slug: 'new-installation' })).toBe('new-installation');
    expect(openScreenOf({ kind: 'open', slug: 'installation-settings' })).toBe(
      'installation-settings',
    );
    expect(openScreenOf({ kind: 'open', slug: 'mods' })).toBe('mods');
    expect(openScreenOf({ kind: 'open', slug: 'worlds' })).toBe('worlds');
    expect(openScreenOf({ kind: 'open', slug: 'accounts' })).toBe('accounts');
    expect(openScreenOf({ kind: 'open', slug: 'skins' })).toBe('skins');
    expect(openScreenOf({ kind: 'open', slug: 'servers' })).toBe('servers');
    expect(openScreenOf({ kind: 'open', slug: 'friends' })).toBe('friends');
    expect(openScreenOf({ kind: 'open', slug: 'settings' })).toBe('settings');
    expect(openScreenOf({ kind: 'open', slug: 'settings-feed' })).toBe('settings-feed');
    expect(openScreenOf({ kind: 'open', slug: 'settings-privacy' })).toBe('settings-privacy');
    expect(openScreenOf({ kind: 'open', slug: 'settings-voice' })).toBe('settings-voice');
    expect(openScreenOf({ kind: 'open', slug: 'themes' })).toBe('themes');
    expect(openScreenOf({ kind: 'open', slug: 'earn' })).toBe('earn');
    expect(openScreenOf({ kind: 'open', slug: 'backups' })).toBe('backups');
    for (const junk of [
      { kind: 'open', slug: 'settings-reset' },
      { kind: 'open', slug: 'Installations' },
      { kind: 'open', slug: 'toString' },
      { kind: 'open', slug: '__proto__' },
      { kind: 'open', slug: 1 },
      { kind: 'mod', slug: 'installations' },
      null,
      'installations',
    ])
      expect(openScreenOf(junk)).toBeNull();
    expect(isSiteLink({ kind: 'open', slug: 'installations' })).toBe(false);
  });
});

describe('helpLinkOf', () => {
  it('reads what the player asked for in the uninstaller', () => {
    const crash = { runId: 'run-1', instanceId: 'i-1', fix: 'disable_mod' };
    expect(helpLinkOf({ kind: 'help', slug: 'crash-fix', crash })).toEqual({
      what: 'crash',
      ...crash,
    });
    expect(
      helpLinkOf({ kind: 'help', slug: 'crash', crash: { runId: 'run-1', instanceId: 'i-1' } }),
    ).toEqual({ what: 'crash', runId: 'run-1', instanceId: 'i-1', fix: null });
    expect(helpLinkOf({ kind: 'help', slug: 'fenek' })).toEqual({ what: 'fenek' });
    const way = { launcher: 'accounts', open: [{ nav: 'account' }], ring: { role: 'menu' } };
    expect(helpLinkOf({ kind: 'help', slug: 'nick', way })).toEqual({ what: 'way', way });
  });
  it('has nothing for a topic without a place, and for other links', () => {
    for (const value of [null, { kind: 'help', slug: 'crash' }, { kind: 'open', slug: 'mods' }])
      expect(helpLinkOf(value)).toBeNull();
  });
});

describe('inviteLinkOf', () => {
  it("reads a friend's invite and nothing else", () => {
    expect(inviteLinkOf({ kind: 'invite', slug: 'k7qm3xrp' })).toBe('k7qm3xrp');
    for (const slug of ['K7QM3XRP', 'k7qm3xr', 'k7qm3xrp/', '<b>k7qm3', 'k7qm3xr0', null])
      expect(inviteLinkOf({ kind: 'invite', slug })).toBeNull();
    expect(inviteLinkOf({ kind: 'share', slug: 'k7qm3xrp' })).toBeNull();
  });
});

describe('instanceLinkOf', () => {
  const id = '0b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e';
  it('reads an installation the core opens or starts', () => {
    expect(instanceLinkOf({ kind: 'instance', slug: id, from: 'shortcut' })).toEqual({
      instanceId: id,
      start: false,
      smooth: false,
      from: 'shortcut',
    });
    expect(instanceLinkOf({ kind: 'instance', slug: id, start: true, from: 'steam' })).toEqual({
      instanceId: id,
      start: true,
      smooth: false,
      from: 'steam',
    });
    expect(instanceLinkOf({ kind: 'instance', slug: id, start: true, smooth: true })?.smooth).toBe(
      true,
    );
    // Only a true start starts, and an odd `from` is a shortcut.
    expect(instanceLinkOf({ kind: 'instance', slug: id, start: 'yes', from: 'x' })).toEqual({
      instanceId: id,
      start: false,
      smooth: false,
      from: 'shortcut',
    });
  });
  it('refuses anything else', () => {
    for (const value of [
      null,
      'instance',
      { kind: 'instance', slug: id.toUpperCase() },
      { kind: 'instance', slug: '../x' },
      { kind: 'mod', slug: id },
      { kind: 'instance' },
    ]) {
      expect(instanceLinkOf(value)).toBeNull();
    }
  });
});

describe('loadAddedSiteLanguages', () => {
  afterEach(() => {
    resetSiteLanguagesForTests();
    vi.restoreAllMocks();
  });

  it('adds valid server-provided site languages to sitePageUrl and siteLinkOf', async () => {
    expect(sitePageUrl('de-AT', 'mods')).toBe('https://fenek.to/mods/');
    expect(siteLinkOf('https://fenek.to/de/mod/sodium')).toBeNull();

    vi.spyOn(ipc, 'siteLanguages').mockResolvedValueOnce(['de', 'zh-cn', '../evil', 'BAD_TAG']);
    await loadAddedSiteLanguages();

    expect(sitePageUrl('de-AT', 'mods')).toBe('https://fenek.to/de/mods/');
    expect(sitePageUrl('zh-CN', 'mods')).toBe('https://fenek.to/zh-cn/mods/');
    expect(siteLinkOf('https://fenek.to/de/mod/sodium')).toEqual({ kind: 'mod', slug: 'sodium' });
    expect(siteLinkOf('https://fenek.to/../evil/mod/sodium')).toBeNull();
  });
});
