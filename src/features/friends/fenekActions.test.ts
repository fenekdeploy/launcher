import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { ContentItem, FenekAct } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import {
  type ActContext,
  type ActHands,
  actLook,
  shortTitle,
  actOf,
  actPick,
  namedInstance,
  runAct,
} from './fenekActions';

const hands: ActHands = {
  fitting: () => Promise.resolve([]),
  install: () => Promise.resolve('done'),
  installPack: () => Promise.resolve('done'),
  openProject: () => undefined,
  openCrash: () => undefined,
  newInstallation: () => undefined,
  bringIn: () => undefined,
  openWorlds: () => undefined,
};

function context(over: Partial<ActContext> = {}): ActContext {
  return {
    settings: snapshotFixture().settings,
    instance: instanceFixture({ displayName: 'Survival', versionId: '1.21.4' }),
    project: null,
    crashed: false,
    memoryMax: 8192,
    ...over,
  };
}

function item(over: Partial<ContentItem>): ContentItem {
  return {
    path: 'mods/sodium-0.6.jar',
    folder: 'mods',
    name: 'sodium-0.6.jar',
    world: null,
    enabled: true,
    size: 1,
    directory: false,
    projectId: null,
    versionId: null,
    title: 'Sodium',
    versionNumber: null,
    icon: null,
    dependency: false,
    ...over,
  } as ContentItem;
}

describe("Fenek's actions", () => {
  it('keeps only actions of ours with what each takes', () => {
    const fits = (kind: string, value: string, project = false) =>
      actOf({ kind, value }, project) !== null;
    expect(fits('memory', '4096')).toBe(true);
    expect(fits('memory', 'auto')).toBe(true);
    for (const odd of ['4000', '512', '65536', '04096', '4 GB', ''])
      expect(fits('memory', odd)).toBe(false);
    expect(fits('disable_mod', 'Better Combat (Fabric)')).toBe(true);
    for (const odd of ['', ' Sodium', '../mods/x.jar', 'mods/x', 'a\nb', 'x'.repeat(81)])
      expect(fits('disable_mod', odd)).toBe(false);
    expect(fits('open_folder', 'screenshots')).toBe(true);
    expect(fits('open_folder', '/etc')).toBe(false);
    expect(fits('java', '21')).toBe(true);
    expect(fits('java', '22')).toBe(false);
    expect(fits('repair', '')).toBe(true);
    expect(fits('repair', 'now')).toBe(false);
    expect(fits('install', '')).toBe(false);
    expect(fits('install', '', true)).toBe(true);
    expect(fits('delete_world', '')).toBe(false);
    expect(actOf('theme', false)).toBeNull();
  });

  it('asks for an installation before an action about one', async () => {
    const memory: FenekAct = { kind: 'memory', value: '4096' };
    expect(actPick(memory, context())).toBe('any');
    expect(actPick({ kind: 'theme', value: 'dark' }, context())).toBeNull();
    await expect(runAct(memory, context({ instance: null }), hands)).rejects.toThrow(
      /Choose an installation/,
    );
    const done = actLook(
      { kind: 'gamepad', value: 'off' },
      context({ instance: instanceFixture({ gamepad: null }) }),
    );
    expect(done.blocked).toBe("It's already like that here");
  });

  it('turns a mod off by its name and back on, and says when there is none', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    let items = [
      item({}),
      item({ path: 'mods/lithium.jar', name: 'lithium.jar', title: 'Lithium' }),
    ];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'mods_content') return { items, worlds: [], pack: null };
      if (cmd === 'mods_set_enabled') {
        items = items.map((i) => (i.path === 'mods/sodium-0.6.jar' ? { ...i, enabled: false } : i));
        return null;
      }
      return null;
    });
    const act: FenekAct = { kind: 'disable_mod', value: 'sodium' };
    const done = await runAct(act, context(), hands);
    expect(done?.what).toBe('sodium is off');
    const switched = calls.filter((c) => c.cmd === 'mods_set_enabled');
    expect(switched).toHaveLength(1);
    expect(
      (switched[0]?.args as { request: { payload: { path: string; enabled: boolean } } }).request
        .payload,
    ).toMatchObject({ path: 'mods/sodium-0.6.jar', enabled: false });
    await expect(runAct({ kind: 'disable_mod', value: 'Iris' }, context(), hands)).rejects.toThrow(
      /no mod called Iris/,
    );
  });

  it('gives memory and puts the old back on undo', async () => {
    const calls: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'update_instance_settings')
        calls.push((args as { request: { payload: unknown } }).request.payload);
      return instanceFixture();
    });
    const instance = instanceFixture({ maxHeapMib: 2048, memoryAuto: false });
    const done = await runAct({ kind: 'memory', value: '4096' }, context({ instance }), hands);
    await done?.undo?.();
    expect(calls).toMatchObject([
      { instanceId: instance.id, maxHeapMib: 4096, memoryAuto: false },
      { instanceId: instance.id, maxHeapMib: 2048, memoryAuto: false },
    ]);
  });

  it("leaves the tagline out of a project's name", () => {
    for (const [title, name] of [
      ['Fenek Horror: The Mirage Stalker — Survival Horror', 'Fenek Horror'],
      ['Fenek Zoom — Smooth Optical Zoom', 'Fenek Zoom'],
      ['Sodium', 'Sodium'],
      ['X - Y', 'X - Y'],
    ] as const) {
      expect(shortTitle(title)).toBe(name);
    }
  });

  it('installs into a fitting installation, installs a pack through its dialog, opens the page of a map and turns a mod off on undo', async () => {
    const sodium = { kind: 'mod' as const, slug: 'sodium', title: 'Sodium' };
    const install: FenekAct = { kind: 'install', value: '' };
    expect(actPick(install, context({ project: sodium }))).toBe('fitting');
    const pack = { kind: 'modpack' as const, slug: 'rlcraft', title: 'RLCraft' };
    expect(actPick(install, context({ project: pack }))).toBeNull();

    const opened: string[] = [];
    const ends: ('done' | 'closed' | 'failed')[] = ['closed', 'failed', 'done'];
    const own: ActHands = {
      ...hands,
      install: () => Promise.resolve(ends.shift() ?? 'done'),
      openProject: (p) => opened.push(p.slug),
    };
    // Closed: nothing happened; failed: says so; done: undone by turning the mod off.
    expect(await runAct(install, context({ project: sodium }), own)).toBeNull();
    await expect(runAct(install, context({ project: sodium }), own)).rejects.toThrow(
      /didn't install/,
    );
    const switched: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'mods_content') return { items: [item({})], worlds: [], pack: null };
      if (cmd === 'mods_set_enabled') switched.push(args);
      return null;
    });
    const done = await runAct(install, context({ project: sodium }), own);
    expect(done?.what).toBe('Sodium is installed');
    await done?.undo?.();
    expect(switched).toHaveLength(1);

    const packed = await runAct(install, context({ project: pack, instance: null }), own);
    expect(packed?.what).toBe('RLCraft is installed');
    expect(packed?.undo).toBeNull();
    const map = { kind: 'world' as const, slug: 'skyblock', title: 'Skyblock' };
    const page = await runAct(install, context({ project: map }), own);
    expect(page?.what).toBe('Its page is open');
    expect(opened).toEqual(['skyblock']);
  });

  it('switches the graphics only where the game has the choice, and puts it back', async () => {
    const vulkan: FenekAct = { kind: 'graphics', value: 'vulkan' };
    const old = instanceFixture({ graphics: {} });
    expect(actLook(vulkan, context({ instance: old })).blocked).toMatch(/26\.2/);
    const offered = instanceFixture({ graphics: { offered: true } });
    expect(actLook(vulkan, context({ instance: offered })).blocked).toBeNull();
    const calls: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'update_instance_settings')
        calls.push((args as { request: { payload: unknown } }).request.payload);
      return instanceFixture();
    });
    const done = await runAct(vulkan, context({ instance: offered }), hands);
    expect(done?.what).toBe('The game draws with Vulkan');
    await done?.undo?.();
    expect(calls).toMatchObject([{ graphics: 'vulkan' }, { graphics: 'game' }]);
  });

  it('says when every mod is up to date and takes no action that is not a list item', async () => {
    mockIPC((cmd) => (cmd === 'mods_updates' ? [] : null));
    const done = await runAct({ kind: 'update_mods', value: '' }, context(), hands);
    expect(done).toEqual({ what: 'All the mods are up to date', undo: null });
    expect(actOf({ kind: 'graphics', value: 'directx' }, false)).toBeNull();
    expect(actOf({ kind: 'copy_installation', value: '' }, false)).not.toBeNull();
  });

  it('switches a launcher setting and puts it back, and opens a crash only after one', async () => {
    const patches: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'set_app_settings')
        patches.push((args as { request: { payload: unknown } }).request.payload);
      return snapshotFixture().settings;
    });
    const off: FenekAct = { kind: 'chat_sound', value: 'off' };
    const settings = { ...snapshotFixture().settings, chatSound: true };
    const done = await runAct(off, context({ settings }), hands);
    await done?.undo?.();
    expect(patches).toEqual([{ chatSound: false }, { chatSound: true }]);
    expect(actLook(off, context({ settings: { ...settings, chatSound: false } })).blocked).toBe(
      "It's already like that here",
    );
    const crash: FenekAct = { kind: 'crash_window', value: '' };
    expect(actLook(crash, context()).blocked).toBe("The game hasn't crashed lately");
    expect(actLook(crash, context({ crashed: true })).blocked).toBeNull();
  });

  it('takes the installation the player named, a game for a new one, and the memory there is', () => {
    const survival = instanceFixture({ id: 's', displayName: 'Survival 2' });
    const chosen = instanceFixture({ id: 'c', displayName: 'Creative' });
    const act = actOf({ kind: 'memory', value: '4096', place: 'survival 2' }, false);
    expect(act?.place).toBe('survival 2');
    if (act === null) throw new Error('no act');
    expect(namedInstance(act, [chosen, survival], chosen)?.id).toBe('s');
    expect(namedInstance({ ...act, place: 'Hardcore' }, [chosen, survival], chosen)?.id).toBe('c');
    expect(actOf({ kind: 'memory', value: '4096', place: '../x' }, false)).toBeNull();

    expect(actOf({ kind: 'new_installation', value: '1.20.1 forge' }, false)).not.toBeNull();
    expect(actOf({ kind: 'new_installation', value: '1.20.1 optifine' }, false)).toBeNull();
    const made: unknown[] = [];
    void runAct({ kind: 'new_installation', value: '1.20.1 forge' }, context(), {
      ...hands,
      newInstallation: (version, loader) => made.push([version, loader]),
    });
    expect(made).toEqual([['1.20.1', 'forge']]);
    expect(actLook({ kind: 'new_installation', value: '1.20.1 forge' }, context()).where).toBe(
      'Minecraft 1.20.1 with Forge',
    );

    expect(actLook({ kind: 'memory', value: '16384' }, context()).blocked).toMatch(/at most/);
    expect(actLook({ kind: 'memory', value: '6144' }, context()).blocked).toBeNull();
  });

  it('renames the installation and back, wears a cosmetic in its slot, and refuses a locked one', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    const item = (id: string, slot: string, unlock = 'free') => ({ id, slot, unlock });
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'skins_decor_catalog')
        return {
          items: [item('fox_ears', 'head'), item('crown', 'head'), item('wings', 'back', 'reward')],
        };
      if (cmd === 'skins_decor_mine') return { worn: ['crown', 'cape_x'], open: [] };
      return instanceFixture();
    });
    const instance = instanceFixture({ displayName: 'Survival' });
    const renamed = await runAct(
      { kind: 'rename_installation', value: 'Hardcore' },
      context({ instance }),
      hands,
    );
    await renamed?.undo?.();
    const names = calls
      .filter((c) => c.cmd === 'rename_instance')
      .map((c) => (c.args as { request: { payload: { displayName: string } } }).request.payload);
    expect(names.map((n) => n.displayName)).toEqual(['Hardcore', 'Survival']);

    const worn = await runAct({ kind: 'wear_cosmetic', value: 'fox ears' }, context(), hands);
    expect(worn).not.toBeNull();
    const wear = calls.filter((c) => c.cmd === 'skins_decor_wear').map((c) => c.args);
    expect(wear).toEqual([{ ids: ['cape_x', 'fox_ears'], trophies: null }]);
    await expect(
      runAct({ kind: 'wear_cosmetic', value: 'wings' }, context(), hands),
    ).rejects.toThrow(/isn't open for you/);
    expect(actOf({ kind: 'window_size', value: '1920x1080' }, false)).not.toBeNull();
    expect(actOf({ kind: 'window_size', value: '100x100' }, false)).toBeNull();
  });

  it('puts on a Minecraft cape by its name and back, and backs up one world by its name', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'skins_wardrobe')
        return { worn: { skin: null, cape: null, uploads: null }, items: [], sets: [] };
      if (cmd === 'mc_skin_state')
        return {
          account: { id: 'acc', name: 'Steve' },
          capes: [
            { id: 'm', name: 'Migrator', src: null, worn: false },
            { id: 'p', name: 'Pan', src: null, worn: true },
          ],
        };
      if (cmd === 'instance_saves')
        return { worlds: [{ folder: 'New World (2)', name: 'My Castle' }], total: 1 };
      return null;
    });
    const done = await runAct({ kind: 'wear_cape', value: 'migrator' }, context(), hands);
    await done?.undo?.();
    const capes = calls.filter((c) => c.cmd === 'mc_skin_cape').map((c) => c.args);
    expect(capes).toEqual([
      { profileId: 'acc', capeId: 'm' },
      { profileId: 'acc', capeId: 'p' },
    ]);
    await expect(runAct({ kind: 'wear_cape', value: 'Vanilla' }, context(), hands)).rejects.toThrow(
      /don't have a cape/,
    );

    const backup = await runAct({ kind: 'backup_world', value: 'my castle' }, context(), hands);
    expect(backup?.what).toBe('My Castle is backed up');
    const made = calls.find((c) => c.cmd === 'create_backup')?.args as {
      request: { payload: { scope: unknown } };
    };
    expect(made.request.payload.scope).toEqual({ kind: 'world', name: 'New World (2)' });
  });
});
