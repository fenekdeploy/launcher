// What Fenek's answers may offer to do in the launcher: one table of actions, each
// with how its card names it, how it is done on the player's press and how it is undone.
// The list itself and the values each takes are `shared/fenek-actions.json`, checked by
// the bot, the friends service and the core alike (`shared/fenek-act`); a new action is
// a line there and a row here. Each row does its work through the launcher's own
// commands, the same the settings and installation screens use.

import type { IconName } from '../../components/Icon';
import type {
  FenekAct,
  FenekActKind,
  FenekProject,
  GameFolder,
  DuringGameMode,
  GraphicsChoice,
  InstanceSummary,
  LoaderKind,
  SettingsView,
  Theme,
} from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { LANGUAGES, strings } from '../../lib/strings';
import { allowPadMode, padModeAllowed } from '../gamepad/mode/padMode';
import { duplicateFirst } from '../instances/duplicateFirst';
import { decorName } from '../skins/decorData';
import { updateEach } from '../mods/updateAll';

const t = strings.friends.fenek.act;

const THEMES: readonly Theme[] = ['light', 'dark', 'system'];
const JAVAS = ['8', '11', '16', '17', '21', '25'];
const GRAPHICS: readonly GraphicsChoice[] = ['opengl', 'vulkan', 'game'];
const loaderName = (loader: LoaderKind) =>
  (strings.mods.loaderNames as Record<string, string | undefined>)[loader] ?? loader;
const duringName = (mode: string) => (t.during as Record<string, string | undefined>)[mode] ?? mode;
const graphicsName = (choice: string) => (choice === 'vulkan' ? 'Vulkan' : 'OpenGL');
const FOLDERS: readonly (GameFolder | 'game')[] = [
  'game',
  'mods',
  'config',
  'crash-reports',
  'logs',
  'saves',
  'resourcepacks',
  'shaderpacks',
  'screenshots',
];
const PLACE = /^[^\s/\\<>:*?"|\p{Cc}](?:[^/\\<>:*?"|\p{Cc}]{0,62}[^\s/\\<>:*?"|\p{Cc}])?$/u;
const MOD_NAME = /^[^\s/\\<>:*?"|\p{Cc}](?:[^/\\<>:*?"|\p{Cc}]{0,78}[^\s/\\<>:*?"|\p{Cc}])?$/u;

/** Memory as the card says it. */
const amountOf = (mib: number) => formatBytes(mib * 1024 * 1024);

/** A mod's name folded: letters and digits only, in lower case. */
const folded = (name: string) => name.toLocaleLowerCase().replace(/[^\p{L}\p{N}]/gu, '');

/** What a row needs to know of the launcher. */
export interface ActContext {
  settings: SettingsView;
  /** The installation the card is about: the one chosen by Play, or the player's pick. */
  instance: InstanceSummary | null;
  project: FenekProject | null;
  /** The last game crashed and its window can open again. */
  crashed: boolean;
  /** The most memory this computer can give a game, in MiB; null when unknown. */
  memoryMax: number | null;
}

/** Which installations a card offers to choose from: any, only those the project fits,
 * or none when the action is not about one. */
export type ActPick = 'any' | 'fitting' | null;

/** How a card reads: its icon, what pressing does, and where or what it is now. */
export interface ActLook {
  icon: IconName;
  what: string;
  where: string;
  /** Pressing would change nothing, or cannot: the card says so without a button. */
  blocked: string | null;
}

/** What pressing did: the card's line and how to undo it, when it can be. */
export interface ActDone {
  what: string;
  undo: (() => Promise<void>) | null;
}

/** How an install the player was asked about ended. */
export type InstallEnd = 'done' | 'failed' | 'closed' | 'nofit';

/** What the launcher hands the rows that open its own screens. */
export interface ActHands {
  /** The installations a version of the project fits. */
  fitting: (project: FenekProject) => Promise<readonly InstanceSummary[]>;
  /** Opens the add dialog for the project in the installation and tells how it ended. */
  install: (project: FenekProject, instance: InstanceSummary) => Promise<InstallEnd>;
  /** Opens the modpack's install dialog, which makes its own installation. */
  installPack: (project: FenekProject) => Promise<InstallEnd>;
  /** Opens the project's page in Mods. */
  openProject: (project: FenekProject) => void;
  /** Opens the window of the last crash again. */
  openCrash: () => void;
  /** Opens the form of a new installation, with the game when there is one. */
  newInstallation: (version: string | null, loader: LoaderKind | null) => void;
  /** Opens bringing an installation in from another launcher. */
  bringIn: () => void;
  /** Opens Worlds, where the player invites friends into the world they play. */
  openWorlds: () => void;
}

/** A project's name without its tagline: "Fenek Horror" of "Fenek Horror: The Mirage
 * Stalker — Survival Horror" (Fenek shortens it the same way in his words). */
export function shortTitle(title: string): string {
  const head = (/^(.*?)(?:: | — | – | \| | - )/.exec(title)?.[1] ?? title).trim();
  return Array.from(head).length < 3 ? title : head;
}

interface Row {
  pick: (ctx: ActContext) => ActPick;
  look: (value: string, ctx: ActContext) => ActLook;
  /** Null when nothing happened (the player closed the dialog). */
  run: (value: string, ctx: ActContext, hands: ActHands) => Promise<ActDone | null>;
}

/** A window size of `<width>x<height>` within the bounds the shared check keeps. */
function sizeFits(size: string): boolean {
  const m = /^([1-9][0-9]{2,3})x([1-9][0-9]{2,3})$/.exec(size);
  if (m === null) return false;
  const [width, height] = [Number(m[1]), Number(m[2])];
  return width >= 640 && width <= 7680 && height >= 480 && height <= 4320;
}

/** A game for a new installation: a version, then maybe a loader. */
const GAME = /^[A-Za-z0-9][A-Za-z0-9._+-]{0,31}(?: (fabric|quilt|forge|neoforge))?$/;

/** The version and loader of a new installation's game, as an action gives them. */
function gameOf(value: string): { version: string | null; loader: LoaderKind | null } {
  const [version = '', loader = ''] = value.split(' ');
  return {
    version: version === '' ? null : version,
    loader: loader === '' ? null : (loader as LoaderKind),
  };
}

const languageName = (tag: string) => LANGUAGES.find((l) => l.tag === tag)?.name ?? tag;
const themeName = (theme: string) => strings.settings.themes[theme as Theme];

/** The installation's line on a card. */
function placeOf(
  instance: InstanceSummary,
  line: (v: { name: string; version: string }) => string,
) {
  return line({ name: instance.displayName, version: instance.versionId });
}

/** A row about one installation: the one chosen by Play, which the card lets the player
 * change; with none, the card asks to choose one first. */
function onInstance(
  icon: IconName,
  what: (value: string) => string,
  already: (value: string, instance: InstanceSummary) => boolean,
  run: (value: string, instance: InstanceSummary) => Promise<ActDone>,
): Row {
  return {
    pick: () => 'any',
    look: (value, { instance }) => ({
      icon,
      what: what(value),
      where: instance === null ? '' : placeOf(instance, t.place),
      blocked: instance !== null && already(value, instance) ? t.already : null,
    }),
    run: (value, { instance }) => {
      if (instance === null) return Promise.reject(new Error(t.chooseInstallation));
      return run(value, instance);
    },
  };
}

/** A launcher switch: on or off, put back on Undo. */
function onOff(
  icon: IconName,
  words: { on: string; off: string; onDone: string; offDone: string },
  now: (ctx: ActContext) => boolean,
  set: (on: boolean) => Promise<void>,
): Row {
  return {
    pick: () => null,
    look: (value, ctx) => ({
      icon,
      what: value === 'on' ? words.on : words.off,
      where: '',
      blocked: now(ctx) === (value === 'on') ? t.already : null,
    }),
    run: async (value) => {
      const on = value === 'on';
      await set(on);
      return {
        what: on ? words.onDone : words.offDone,
        undo: () => set(!on),
      };
    },
  };
}

/** A memory row that says so when this computer cannot give that much. */
function withLimit(row: Row): Row {
  return {
    ...row,
    look: (value, ctx) => {
      const look = row.look(value, ctx);
      return value !== 'auto' && ctx.memoryMax !== null && Number(value) > ctx.memoryMax
        ? { ...look, blocked: t.memoryTooMuch({ amount: amountOf(ctx.memoryMax) }) }
        : look;
    },
  };
}

/** An installation's switch: on or off, put back on Undo. */
function instanceSwitch(
  icon: IconName,
  words: { on: string; off: string; onDone: string; offDone: string },
  now: (instance: InstanceSummary) => boolean,
  set: (instance: InstanceSummary, on: boolean) => Promise<unknown>,
): Row {
  return onInstance(
    icon,
    (value) => (value === 'on' ? words.on : words.off),
    (value, instance) => now(instance) === (value === 'on'),
    async (value, instance) => {
      const on = value === 'on';
      await set(instance, on);
      return {
        what: on ? words.onDone : words.offDone,
        undo: async () => {
          await set(instance, !on);
        },
      };
    },
  );
}

/** A switch of the launcher's settings. */
function appSwitch(
  icon: IconName,
  words: { on: string; off: string; onDone: string; offDone: string },
  key: 'startWithSystem' | 'discordPresence' | 'metered',
): Row {
  return onOff(
    icon,
    words,
    ({ settings }) => settings[key],
    async (on) => {
      await ipc.setAppSettings({ [key]: on });
    },
  );
}

/** Words of a switch, by the start of their catalog keys. */
const switchWords = (on: string, off: string, onDone: string, offDone: string) => ({
  on,
  off,
  onDone,
  offDone,
});

/** The cosmetic of that name the player may wear: free, or opened for them. */
async function cosmeticNamed(name: string) {
  const want = folded(name);
  const [catalog, mine] = await Promise.all([ipc.skinsDecorCatalog(), ipc.skinsDecorMine()]);
  const item = catalog.items.find((i) => folded(decorName(i.id)) === want || folded(i.id) === want);
  if (item === undefined) throw new Error(t.cosmeticMissing({ name }));
  if (item.unlock !== 'free' && !mine.open.includes(item.id))
    throw new Error(t.cosmeticLocked({ name: decorName(item.id) }));
  return { item, catalog, mine };
}

/** Puts on the cape of that name: one of the player's own in the launcher first, else a
 * Minecraft cape of the account. The Undo puts back what was worn. */
async function wearCape(name: string): Promise<ActDone> {
  const want = folded(name);
  const closet = await ipc.skinsWardrobe();
  const own = closet.items.find((i) => i.kind === 'cape' && folded(i.name) === want);
  if (own !== undefined) {
    const before = closet.items.find(
      (i) => i.kind === 'cape' && i.texture.hash === closet.worn.cape?.hash,
    );
    await ipc.skinsWardrobeChange({ action: 'wear', of: 'item', id: own.id });
    return {
      what: t.wearDone({ name: own.name }),
      undo:
        before === undefined
          ? null
          : async () => {
              await ipc.skinsWardrobeChange({ action: 'wear', of: 'item', id: before.id });
            },
    };
  }
  const mc = await ipc.mcSkinState(null);
  const cape = mc.capes.find((c) => folded(c.name) === want);
  if (cape === undefined) throw new Error(t.capeMissing({ name }));
  const before = mc.capes.find((c) => c.worn)?.id ?? null;
  await ipc.mcSkinCape(mc.account.id, cape.id);
  return {
    what: t.wearDone({ name: cape.name }),
    undo: async () => {
      await ipc.mcSkinCape(mc.account.id, before);
    },
  };
}

/** The settings an installation keeps, with one change. */
function settingsWith(
  instance: InstanceSummary,
  change: {
    maxHeapMib?: number;
    memoryAuto?: boolean;
    compat?: boolean;
    graphics?: GraphicsChoice;
    fullscreen?: boolean;
    openConsole?: boolean;
    ownGameSettings?: boolean;
    resolution?: { width: number; height: number };
  },
) {
  return ipc.updateInstanceSettings({
    instanceId: instance.id,
    maxHeapMib: change.maxHeapMib ?? instance.maxHeapMib,
    resolution: change.resolution ?? instance.resolution,
    ...(change.memoryAuto === undefined ? {} : { memoryAuto: change.memoryAuto }),
    ...(change.compat === undefined ? {} : { compat: change.compat }),
    ...(change.graphics === undefined ? {} : { graphics: change.graphics }),
    ...(change.fullscreen === undefined ? {} : { fullscreen: change.fullscreen }),
    ...(change.openConsole === undefined ? {} : { openConsole: change.openConsole }),
    ...(change.ownGameSettings === undefined ? {} : { ownGameSettings: change.ownGameSettings }),
  });
}

/** The installation's mod of that name: its file, on or off; null when none or several. */
async function modNamed(instance: InstanceSummary, name: string) {
  const want = folded(name);
  const { items } = await ipc.modsContent(instance.id);
  const found = items.filter(
    (i) =>
      i.folder === 'mods' &&
      want !== '' &&
      (folded(i.title ?? '') === want || folded(i.name.replace(/\.jar$/i, '')) === want),
  );
  return found.length === 1 ? (found[0] ?? null) : null;
}

/** Turns the installation's mod of that name on or off; it fails when there is none. */
async function switchMod(instance: InstanceSummary, name: string, on: boolean): Promise<void> {
  const mod = await modNamed(instance, name);
  if (mod === null) throw new Error(t.modMissing({ name }));
  if (mod.enabled !== on) await ipc.modsSetEnabled(instance.id, mod.path, on);
}

const ROWS: Record<FenekActKind, Row> = {
  language: {
    pick: () => null,
    look: (value, { settings }) => ({
      icon: 'letters',
      what: t.language({ name: languageName(value) }),
      where: t.languageNow({ name: languageName(settings.language) }),
      blocked: null,
    }),
    run: async (value, { settings }) => {
      const before = settings.language;
      await ipc.setAppSettings({ language: value });
      return {
        what: t.language({ name: languageName(value) }),
        undo: async () => {
          await ipc.setAppSettings({ language: before });
        },
      };
    },
  },
  theme: {
    pick: () => null,
    look: (value, { settings }) => ({
      icon: 'palette',
      what: t.theme({ name: themeName(value) }),
      where: t.themeNow({ name: themeName(settings.theme) }),
      blocked: null,
    }),
    run: async (value, { settings }) => {
      const before = settings.theme;
      await ipc.setAppSettings({ theme: value as Theme });
      return {
        what: t.theme({ name: themeName(value) }),
        undo: async () => {
          await ipc.setAppSettings({ theme: before });
        },
      };
    },
  },
  smooth_play: onInstance(
    'gauge',
    (value) => (value === 'on' ? t.smoothOn : t.smoothOff),
    (value, instance) => (instance.smooth !== null) === (value === 'on'),
    async (value, instance) => {
      const on = value === 'on';
      const payload = { instanceId: instance.id };
      await (on ? ipc.smoothOn(payload) : ipc.smoothOff(payload));
      return {
        what: on ? t.smoothOnDone : t.smoothOffDone,
        undo: async () => {
          await (on ? ipc.smoothOff(payload) : ipc.smoothOn(payload));
        },
      };
    },
  ),
  memory: withLimit(
    onInstance(
      'memory',
      (value) => (value === 'auto' ? t.memoryAuto : t.memory({ amount: amountOf(Number(value)) })),
      (value, instance) =>
        value === 'auto'
          ? instance.memoryAuto
          : !instance.memoryAuto && instance.maxHeapMib === Number(value),
      async (value, instance) => {
        const before = { maxHeapMib: instance.maxHeapMib, memoryAuto: instance.memoryAuto };
        const auto = value === 'auto';
        await settingsWith(
          instance,
          auto ? { memoryAuto: true } : { maxHeapMib: Number(value), memoryAuto: false },
        );
        return {
          what: auto ? t.memoryAutoDone : t.memoryDone({ amount: amountOf(Number(value)) }),
          undo: async () => {
            await settingsWith(instance, before);
          },
        };
      },
    ),
  ),
  gamepad: onInstance(
    'gamepad',
    (value) => (value === 'on' ? t.gamepadOn : t.gamepadOff),
    (value, instance) => (instance.gamepad !== null) === (value === 'on'),
    async (value, instance) => {
      const on = value === 'on';
      const payload = { instanceId: instance.id };
      await (on ? ipc.gamepadOn(payload) : ipc.gamepadOff(payload));
      return {
        what: on ? t.gamepadOnDone : t.gamepadOffDone,
        undo: async () => {
          await (on ? ipc.gamepadOff(payload) : ipc.gamepadOn(payload));
        },
      };
    },
  ),
  compat_mode: onInstance(
    'wrench',
    (value) => (value === 'on' ? t.compatOn : t.compatOff),
    (value, instance) => (instance.compat != null) === (value === 'on'),
    async (value, instance) => {
      const on = value === 'on';
      await settingsWith(instance, { compat: on });
      return {
        what: on ? t.compatOnDone : t.compatOffDone,
        undo: async () => {
          await settingsWith(instance, { compat: !on });
        },
      };
    },
  ),
  java: onInstance(
    'java',
    (value) => t.java({ major: value }),
    () => false,
    async (value, instance) => {
      await ipc.useLauncherJava({ instanceId: instance.id, major: Number(value) });
      // The launcher fetches that Java when the game starts; another choice is in the
      // installation's settings.
      return { what: t.javaDone({ major: value }), undo: null };
    },
  ),
  disable_mod: onInstance(
    'mods',
    (value) => t.disableMod({ name: value }),
    () => false,
    async (value, instance) => {
      await switchMod(instance, value, false);
      return {
        what: t.disableModDone({ name: value }),
        undo: () => switchMod(instance, value, true),
      };
    },
  ),
  enable_mod: onInstance(
    'mods',
    (value) => t.enableMod({ name: value }),
    () => false,
    async (value, instance) => {
      await switchMod(instance, value, true);
      return {
        what: t.enableModDone({ name: value }),
        undo: () => switchMod(instance, value, false),
      };
    },
  ),
  repair: onInstance(
    'wrench',
    () => t.repair,
    () => false,
    async (_value, instance) => {
      await ipc.repairInstance(instance.id);
      return { what: t.repairDone, undo: null };
    },
  ),
  open_folder: onInstance(
    'folder',
    (value) => (value === 'game' ? t.gameFolder : t.folder({ folder: value })),
    () => false,
    async (value, instance) => {
      await ipc.openInstanceFolder(
        instance.id,
        undefined,
        value === 'game' ? null : (value as GameFolder),
      );
      return { what: t.opened, undo: null };
    },
  ),
  graphics: (() => {
    const row = onInstance(
      'gauge',
      (value) =>
        value === 'game'
          ? t.graphicsGame
          : value === 'vulkan'
            ? t.graphicsVulkan
            : t.graphicsOpengl,
      (value, instance) => (instance.graphics.choice ?? 'game') === value,
      async (value, instance) => {
        const before = instance.graphics.choice ?? 'game';
        await settingsWith(instance, { graphics: value as GraphicsChoice });
        return {
          what:
            value === 'game' ? t.graphicsGameDone : t.graphicsDone({ name: graphicsName(value) }),
          undo: async () => {
            await settingsWith(instance, { graphics: before });
          },
        };
      },
    );
    // Only a game that can draw both ways (26.2 and later) has the choice.
    return {
      ...row,
      look: (value: string, ctx: ActContext) => {
        const look = row.look(value, ctx);
        return ctx.instance !== null && ctx.instance.graphics.offered !== true
          ? { ...look, blocked: t.graphicsNotOffered }
          : look;
      },
    };
  })(),
  update_mods: onInstance(
    'update',
    () => t.updateMods,
    () => false,
    async (_value, instance) => {
      const offers = await ipc.modsUpdates(instance.id);
      if (offers.length === 0) return { what: t.updateModsNone, undo: null };
      // The files before it are kept, as "Update all" in Mods keeps them.
      const { failed } = await updateEach(instance.id, offers, () => undefined);
      const count = offers.length - failed;
      return {
        what: failed === 0 ? t.updateModsDone({ count }) : t.updateModsSome({ count, failed }),
        undo:
          count === 0
            ? null
            : async () => {
                await ipc.modsRestoreOld(instance.id);
              },
      };
    },
  ),
  copy_installation: onInstance(
    'copy',
    () => t.copy,
    () => false,
    async (_value, instance) => {
      // A copy is never deleted by Fenek: there is no Undo.
      const made = await duplicateFirst(instance, () => undefined);
      return { what: t.copyDone({ name: made.displayName }), undo: null };
    },
  ),
  chat_sound: onOff(
    'bell',
    {
      on: t.chatSoundOn,
      off: t.chatSoundOff,
      onDone: t.chatSoundOnDone,
      offDone: t.chatSoundOffDone,
    },
    ({ settings }) => settings.chatSound,
    async (on) => {
      await ipc.setAppSettings({ chatSound: on });
    },
  ),
  notifications: onOff(
    'bell',
    {
      on: t.notificationsOn,
      off: t.notificationsOff,
      onDone: t.notificationsOnDone,
      offDone: t.notificationsOffDone,
    },
    ({ settings }) => settings.chatNotifications,
    async (on) => {
      await ipc.setAppSettings({ chatNotifications: on });
    },
  ),
  launcher_gamepad: onOff(
    'gamepad',
    { on: t.padOn, off: t.padOff, onDone: t.padOnDone, offDone: t.padOffDone },
    () => padModeAllowed(),
    (on) => {
      allowPadMode(on);
      return Promise.resolve();
    },
  ),
  crash_window: {
    pick: () => null,
    look: (_value, { crashed }) => ({
      icon: 'warn',
      what: t.crash,
      where: '',
      blocked: crashed ? null : t.noCrash,
    }),
    run: (_value, _ctx, hands) => {
      hands.openCrash();
      return Promise.resolve({ what: t.opened, undo: null });
    },
  },
  fullscreen: instanceSwitch(
    'computer',
    switchWords(t.fullscreenOn, t.fullscreenOff, t.fullscreenOnDone, t.fullscreenOffDone),
    (instance) => instance.fullscreen,
    (instance, on) => settingsWith(instance, { fullscreen: on }),
  ),
  console: instanceSwitch(
    'console',
    switchWords(t.consoleOn, t.consoleOff, t.consoleOnDone, t.consoleOffDone),
    (instance) => instance.openConsole,
    (instance, on) => settingsWith(instance, { openConsole: on }),
  ),
  own_game_settings: instanceSwitch(
    'sliders',
    switchWords(t.ownOn, t.ownOff, t.ownOnDone, t.ownOffDone),
    (instance) => instance.ownGameSettings,
    (instance, on) => settingsWith(instance, { ownGameSettings: on }),
  ),
  window_size: onInstance(
    'computer',
    (value) => t.windowSize({ size: value.replace('x', ' × ') }),
    (value, instance) =>
      `${String(instance.resolution.width)}x${String(instance.resolution.height)}` === value,
    async (value, instance) => {
      const [width = 0, height = 0] = value.split('x').map(Number);
      const before = instance.resolution;
      await settingsWith(instance, { resolution: { width, height } });
      return {
        what: t.windowSizeDone({ size: value.replace('x', ' × ') }),
        undo: async () => {
          await settingsWith(instance, { resolution: before });
        },
      };
    },
  ),
  rename_installation: onInstance(
    'edit',
    (value) => t.rename({ name: value }),
    (value, instance) => instance.displayName === value,
    async (value, instance) => {
      const before = instance.displayName;
      await ipc.renameInstance({ instanceId: instance.id, displayName: value });
      return {
        what: t.renameDone({ name: value }),
        undo: async () => {
          await ipc.renameInstance({ instanceId: instance.id, displayName: before });
        },
      };
    },
  ),
  during_game: {
    pick: () => null,
    look: (value, { settings }) => ({
      icon: 'play',
      what: t.duringGame({ how: duringName(value) }),
      where: t.languageNow({ name: duringName(settings.duringGameMode) }),
      blocked: settings.duringGameMode === value ? t.already : null,
    }),
    run: async (value, { settings }) => {
      const before = settings.duringGameMode;
      await ipc.setAppSettings({ duringGameMode: value as DuringGameMode });
      return {
        what: t.duringGame({ how: duringName(value) }),
        undo: async () => {
          await ipc.setAppSettings({ duringGameMode: before });
        },
      };
    },
  },
  start_with_system: appSwitch(
    'power',
    switchWords(t.startOn, t.startOff, t.startOnDone, t.startOffDone),
    'startWithSystem',
  ),
  discord_status: appSwitch(
    'discord',
    switchWords(t.discordOn, t.discordOff, t.discordOnDone, t.discordOffDone),
    'discordPresence',
  ),
  metered: appSwitch(
    'downloads',
    switchWords(t.meteredOn, t.meteredOff, t.meteredOnDone, t.meteredOffDone),
    'metered',
  ),
  launcher_update: {
    pick: () => null,
    look: () => ({ icon: 'update', what: t.launcherUpdate, where: '', blocked: null }),
    run: async () => {
      // A new version shows the launcher's own update offer, which asks before it installs.
      const found = await ipc.checkForUpdate();
      return {
        what:
          found.version !== null && found.phase !== 'idle' && found.phase !== 'failed'
            ? t.launcherUpdateFound({ version: found.version })
            : t.launcherUpdateNone,
        undo: null,
      };
    },
  },
  backup_installation: onInstance(
    'db',
    () => t.backup,
    () => false,
    async (_value, instance) => {
      // A backup is never deleted by Fenek: there is no Undo.
      await ipc.createBackup(instance.id, { kind: 'installation' });
      return { what: t.backupDone, undo: null };
    },
  ),
  invite_friends: {
    pick: () => null,
    look: () => ({ icon: 'worlds', what: t.inviteFriends, where: '', blocked: null }),
    run: (_value, _ctx, hands) => {
      hands.openWorlds();
      return Promise.resolve({ what: t.opened, undo: null });
    },
  },
  pack_code: onInstance(
    'share',
    () => t.packCode,
    () => false,
    async (_value, instance) => {
      const share = await ipc.modsShare(instance.id);
      return { what: t.packCodeDone({ code: share.code }), undo: null };
    },
  ),
  bring_in: {
    pick: () => null,
    look: () => ({ icon: 'import', what: t.bringIn, where: '', blocked: null }),
    run: (_value, _ctx, hands) => {
      hands.bringIn();
      return Promise.resolve({ what: t.opened, undo: null });
    },
  },
  diagnostics: {
    pick: () => null,
    look: () => ({ icon: 'stethoscope', what: t.diagnostics, where: '', blocked: null }),
    run: async () => {
      // The player picks where the file goes; nothing is sent.
      const saved = await ipc.exportDiagnostics(null);
      return saved.saved ? { what: t.diagnosticsDone, undo: null } : null;
    },
  },
  wear_cosmetic: {
    pick: () => null,
    look: (value) => ({
      icon: 'sparkles',
      what: t.wear({ name: value }),
      where: '',
      blocked: null,
    }),
    run: async (value) => {
      const { item, catalog, mine } = await cosmeticNamed(value);
      const before = mine.worn;
      // One item a slot: it takes the place of what is worn there.
      const slotOf = (id: string) => catalog.items.find((i) => i.id === id)?.slot;
      const worn = [...before.filter((id) => slotOf(id) !== item.slot), item.id];
      await ipc.skinsDecorWear(worn);
      return {
        what: t.wearDone({ name: decorName(item.id) }),
        undo: async () => {
          await ipc.skinsDecorWear(before);
        },
      };
    },
  },
  wear_cape: {
    pick: () => null,
    look: (value) => ({ icon: 'cape', what: t.wear({ name: value }), where: '', blocked: null }),
    run: (value) => wearCape(value),
  },
  backup_world: onInstance(
    'db',
    (value) => t.backupWorld({ name: value }),
    () => false,
    async (value, instance) => {
      const want = folded(value);
      const { worlds } = await ipc.instanceSaves(instance.id);
      const world = worlds.find((w) => folded(w.name) === want || folded(w.folder) === want);
      if (world === undefined) throw new Error(t.worldMissing({ name: value }));
      // A backup is never deleted by Fenek: there is no Undo.
      await ipc.createBackup(instance.id, { kind: 'world', name: world.folder });
      return { what: t.backupWorldDone({ name: world.name }), undo: null };
    },
  ),
  new_installation: {
    pick: () => null,
    look: (value) => {
      const { version, loader } = gameOf(value);
      return {
        icon: 'plus',
        what: t.newInstallation,
        where:
          version === null
            ? ''
            : loader === null
              ? t.newGame({ version })
              : t.newGameWith({ version, loader: loaderName(loader) }),
        blocked: null,
      };
    },
    run: (value, _ctx, hands) => {
      const { version, loader } = gameOf(value);
      hands.newInstallation(version, loader);
      return Promise.resolve({ what: t.newInstallationDone, undo: null });
    },
  },
  install: {
    // A modpack makes its own installation and a map its world: no installation to choose.
    pick: ({ project }) =>
      project?.kind === 'modpack' || project?.kind === 'world' ? null : 'fitting',
    look: (_value, { instance, project }) => ({
      icon: 'mods',
      what: t.install({ title: shortTitle(project?.title ?? '') }),
      where:
        project?.kind === 'modpack'
          ? t.packWhere
          : project?.kind === 'world' || instance === null
            ? ''
            : placeOf(instance, t.into),
      blocked: null,
    }),
    run: async (_value, { instance, project }, hands) => {
      if (project === null) throw new Error(t.chooseInstallation);
      if (project.kind === 'world') {
        hands.openProject(project);
        return { what: t.pageOpened, undo: null };
      }
      if (project.kind !== 'modpack' && instance === null) throw new Error(t.chooseInstallation);
      const end =
        project.kind === 'modpack' || instance === null
          ? await hands.installPack(project)
          : await hands.install(project, instance);
      if (end === 'closed') return null;
      if (end === 'nofit') throw new Error(t.installNoFit({ title: shortTitle(project.title) }));
      if (end === 'failed') throw new Error(t.installFailed({ title: shortTitle(project.title) }));
      // Undone by turning the mod off: nothing is deleted.
      return {
        what: t.installDone({ title: shortTitle(project.title) }),
        undo:
          project.kind === 'mod' && instance !== null
            ? () => switchMod(instance, project.title, false)
            : null,
      };
    },
  },
};

/** The card of an action: how it reads now. */
export function actLook(act: FenekAct, ctx: ActContext): ActLook {
  return ROWS[act.kind].look(act.value, ctx);
}

/** Which installations the card of an action lets the player choose from. */
export function actPick(act: FenekAct, ctx: ActContext): ActPick {
  return ROWS[act.kind].pick(ctx);
}

/** Does an action on the player's press; null when nothing happened. */
export function runAct(act: FenekAct, ctx: ActContext, hands: ActHands): Promise<ActDone | null> {
  return ROWS[act.kind].run(act.value, ctx, hands);
}

/** An action kept on this device, checked again; null for anything else. */
export function actOf(value: unknown, hasProject: boolean): FenekAct | null {
  if (typeof value !== 'object' || value === null) return null;
  const { kind, value: given } = value as Record<string, unknown>;
  if (typeof given !== 'string') return null;
  const fits =
    (kind === 'language' && LANGUAGES.some((l) => l.tag === given)) ||
    (kind === 'theme' && (THEMES as readonly string[]).includes(given)) ||
    (kind === 'smooth_play' && (given === 'on' || given === 'off')) ||
    (kind === 'install' && given === '' && hasProject) ||
    (kind === 'memory' &&
      (given === 'auto' ||
        (/^[1-9][0-9]{3,4}$/.test(given) &&
          Number(given) >= 1024 &&
          Number(given) <= 32768 &&
          Number(given) % 512 === 0))) ||
    ((kind === 'gamepad' ||
      kind === 'fullscreen' ||
      kind === 'console' ||
      kind === 'own_game_settings' ||
      kind === 'start_with_system' ||
      kind === 'discord_status' ||
      kind === 'metered' ||
      kind === 'compat_mode' ||
      kind === 'chat_sound' ||
      kind === 'notifications' ||
      kind === 'launcher_gamepad') &&
      (given === 'on' || given === 'off')) ||
    (kind === 'java' && JAVAS.includes(given)) ||
    ((kind === 'disable_mod' ||
      kind === 'enable_mod' ||
      kind === 'wear_cosmetic' ||
      kind === 'wear_cape' ||
      kind === 'backup_world') &&
      MOD_NAME.test(given)) ||
    (kind === 'rename_installation' && PLACE.test(given)) ||
    (kind === 'window_size' && sizeFits(given)) ||
    (kind === 'during_game' &&
      ['keep_open', 'unload_and_return', 'close_launcher'].includes(given)) ||
    ((kind === 'repair' ||
      kind === 'update_mods' ||
      kind === 'copy_installation' ||
      kind === 'crash_window' ||
      kind === 'launcher_update' ||
      kind === 'backup_installation' ||
      kind === 'invite_friends' ||
      kind === 'pack_code' ||
      kind === 'bring_in' ||
      kind === 'diagnostics') &&
      given === '') ||
    (kind === 'graphics' && (GRAPHICS as readonly string[]).includes(given)) ||
    (kind === 'new_installation' && (given === '' || GAME.test(given))) ||
    (kind === 'open_folder' && (FOLDERS as readonly string[]).includes(given));
  const { place } = value as Record<string, unknown>;
  const named = place === undefined || place === '' ? '' : place;
  if (!fits || typeof named !== 'string' || (named !== '' && !PLACE.test(named))) return null;
  return named === '' ? { kind, value: given } : { kind, value: given, place: named };
}

/** The installation an action names, by its name, else the chosen one. */
export function namedInstance(
  act: FenekAct,
  instances: readonly InstanceSummary[],
  chosen: InstanceSummary | null,
): InstanceSummary | null {
  if (act.place === undefined) return chosen;
  const want = folded(act.place);
  return instances.find((i) => folded(i.displayName) === want) ?? chosen;
}
