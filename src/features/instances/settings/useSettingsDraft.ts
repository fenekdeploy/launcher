import { useState } from 'react';
import type {
  IconChoice,
  InstanceSummary,
  JavaCheck,
  JavaProvider,
  LoaderKind,
  MemoryLimits,
  PhoneRendererChoice,
  PhoneResolution,
} from '../../../lib/contracts';
import { toInt } from '../../../lib/format';
import { ipc } from '../../../lib/ipc';
import { useCommand } from '../../../lib/useCommand';
import { withCopy } from '../../undo/copyGuard';
import { effectivePhoneRenderer, phoneRendererOffered, zinkOfferedFor } from '../phoneRenderer';

/** The core accepts 1–64 characters (src-tauri/src/validation.rs). */
export const NAME_MAX_LENGTH = 64;

export type JavaMode = 'managed' | 'custom';

/** What the page holds before Save: the installation's settings as typed. */
export interface SettingsDraft {
  name: string;
  /** A new picture; null keeps the one it has. */
  icon: IconChoice | null;
  loaderVersion: string | null;
  /** Cleanroom in place of Forge or back, on 1.12.2. */
  loaderKind: LoaderKind | null;
  heap: string;
  /** The memory is chosen before each launch. */
  memoryAuto: boolean;
  width: string;
  height: string;
  fullscreen: boolean;
  /** "Retina sharpness" on a Mac; true off a Mac. */
  retina: boolean;
  /** Compatibility mode; false where this computer cannot take it. */
  compat: boolean;
  launcherSkins: boolean;
  /** The mod sandbox; false where the installation has none. */
  sandbox: boolean;
  /** "No network" inside the sandbox. */
  offline: boolean;
  /** LiteLoader next to Forge. */
  liteloader: boolean;
  /** The console opens with the game. */
  openConsole: boolean;
  /** The game's resolution on a phone. */
  phoneResolution: PhoneResolution;
  /** Built-in OpenGL renderer override on a phone (`auto` follows the game). */
  phoneRenderer: PhoneRendererChoice;
  javaMode: JavaMode;
  provider: JavaProvider;
  javaPath: string;
  jvmArguments: string;
  gameArguments: string;
  /** Its group as typed; empty is none. */
  group: string;
  /** The ids of the labels it carries. */
  labels: string[];
}

function draftOf(instance: InstanceSummary): SettingsDraft {
  return {
    name: instance.displayName,
    icon: null,
    loaderVersion: instance.loader?.version ?? null,
    loaderKind: instance.loader?.kind ?? null,
    heap: String(instance.maxHeapMib),
    memoryAuto: instance.memoryAuto,
    width: String(instance.resolution.width),
    height: String(instance.resolution.height),
    fullscreen: instance.fullscreen,
    retina: instance.retina !== false,
    compat: instance.compat?.on === true,
    launcherSkins: instance.launcherSkins,
    sandbox: instance.sandbox?.on === true,
    offline: instance.sandbox?.offline === true,
    liteloader: instance.liteloader != null,
    openConsole: instance.openConsole,
    phoneResolution: instance.phoneResolution,
    phoneRenderer: effectivePhoneRenderer(instance),
    javaMode: instance.customJava === null ? 'managed' : 'custom',
    provider: instance.javaProvider ?? instance.java?.provider ?? 'mojang',
    javaPath: instance.customJava?.path ?? '',
    jvmArguments: instance.jvmArguments,
    gameArguments: instance.gameArguments,
    group: instance.group,
    labels: instance.labels,
  };
}

function sameIds(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((id, index) => id === b[index]);
}

/** The draft's values that differ from what the installation has, one by one. */
export function changedValues(instance: InstanceSummary, draft: SettingsDraft) {
  const now = draftOf(instance);
  return {
    name: draft.name.trim() !== instance.displayName,
    icon: draft.icon !== null,
    loader: draft.loaderVersion !== now.loaderVersion || draft.loaderKind !== now.loaderKind,
    heap: draft.memoryAuto !== now.memoryAuto || (!draft.memoryAuto && draft.heap !== now.heap),
    window:
      draft.width !== now.width ||
      draft.height !== now.height ||
      draft.fullscreen !== now.fullscreen,
    launcherSkins: draft.launcherSkins !== now.launcherSkins,
    liteloader: draft.liteloader !== now.liteloader,
    openConsole: draft.openConsole !== now.openConsole,
    retina: draft.retina !== now.retina,
    phoneResolution: draft.phoneResolution !== now.phoneResolution,
    phoneRenderer: draft.phoneRenderer !== now.phoneRenderer,
    compat: draft.compat !== now.compat,
    sandbox: draft.sandbox !== now.sandbox,
    offline: draft.offline !== now.offline,
    gameArguments: draft.gameArguments !== now.gameArguments,
    java:
      draft.javaMode !== now.javaMode ||
      (draft.javaMode === 'managed'
        ? draft.provider !== now.provider
        : draft.javaPath.trim() !== now.javaPath),
    jvmArguments: draft.jvmArguments !== now.jvmArguments,
    shelf: draft.group.trim() !== now.group || !sameIds(draft.labels, now.labels),
  };
}

/** Fields whose value the core would refuse. */
export interface DraftProblems {
  name: boolean;
  heap: boolean;
  window: boolean;
  javaPath: boolean;
}

function problemsOf(
  instance: InstanceSummary,
  draft: SettingsDraft,
  memory: MemoryLimits,
): DraftProblems {
  const policy = memory.policy;
  const bounds = memory.resolution;
  const inRange = (value: string, min: number, max: number) => {
    const number = toInt(value);
    return Number.isInteger(number) && number >= min && number <= max;
  };
  return {
    name: draft.name.trim() === '' || draft.name.trim().length > NAME_MAX_LENGTH,
    // The amount the installation already has stays allowed, as the core keeps it.
    heap:
      !draft.memoryAuto &&
      draft.heap !== String(instance.maxHeapMib) &&
      (policy === null
        ? !inRange(draft.heap, 1, Number.MAX_SAFE_INTEGER)
        : !inRange(draft.heap, policy.minHeapMib, policy.maxHeapMib)),
    window:
      !inRange(draft.width, bounds.minWidth, bounds.maxWidth) ||
      !inRange(draft.height, bounds.minHeight, bounds.maxHeight),
    javaPath: draft.javaMode === 'custom' && draft.javaPath.trim() === '',
  };
}

/**
 * One installation's settings as one draft (variant 1): every change waits for
 * Save, which sends only what changed: the name, the picture, memory and window, Java,
 * then the mod loader's version, installed at once. A Java with warnings stops before
 * itself and waits for the user's answer.
 */
export function useSettingsDraft(instance: InstanceSummary, memory: MemoryLimits, queued: boolean) {
  // Only the fields the player touched: the rest show what the installation has
  // now, so a change made elsewhere meanwhile (the crash window, the command palette, the
  // core) is neither shown as the player's nor written back over by Save.
  const [edits, setEdits] = useState<Partial<SettingsDraft>>({});
  const now = draftOf(instance);
  // A field that holds what the installation has follows it again (typed back, saved).
  const same = (Object.keys(edits) as (keyof SettingsDraft)[]).filter((key) =>
    key === 'labels'
      ? edits.labels !== undefined && sameIds(edits.labels, now.labels)
      : edits[key] === now[key],
  );
  if (same.length > 0) {
    const rest = { ...edits };
    for (const key of same) Reflect.deleteProperty(rest, key);
    setEdits(rest);
  }
  const draft: SettingsDraft = { ...now, ...edits };
  const [saved, setSaved] = useState(false);
  // A check of the user's own Java whose warnings wait for an answer.
  const [warnings, setWarnings] = useState<JavaCheck | null>(null);
  const id = instance.id;
  // Each part is its own command: its request ID stays for a retry of that part only.
  const rename = useCommand((requestId: string, displayName: string) =>
    ipc.renameInstance({ instanceId: id, displayName }, requestId),
  );
  const picture = useCommand((requestId: string, icon: IconChoice) =>
    ipc.setInstanceIcon({ instanceId: id, icon }, requestId),
  );
  const game = useCommand(
    (
      requestId: string,
      maxHeapMib: number,
      memoryAuto: boolean,
      width: number,
      height: number,
      fullscreen: boolean,
      gameArguments: string,
      launcherSkins: boolean,
      liteloader: boolean | undefined,
      openConsole: boolean,
      compat: boolean | null,
      phoneResolution: PhoneResolution | null,
      phoneRenderer: PhoneRendererChoice | null,
      zink: boolean | null,
      sandbox: boolean | null,
      offline: boolean | null,
      retina: boolean | null,
    ) =>
      ipc.updateInstanceSettings(
        {
          instanceId: id,
          maxHeapMib,
          memoryAuto,
          resolution: { width, height },
          fullscreen,
          gameArguments,
          launcherSkins,
          ...(liteloader === undefined ? {} : { liteloader }),
          openConsole,
          ...(compat === null ? {} : { compat }),
          ...(phoneResolution === null ? {} : { phoneResolution }),
          ...(phoneRenderer === null ? {} : { phoneRenderer }),
          ...(zink === null ? {} : { zink }),
          ...(sandbox === null ? {} : { sandbox }),
          ...(offline === null ? {} : { offline }),
          ...(retina === null ? {} : { retina }),
        },
        requestId,
      ),
  );
  const shelf = useCommand((requestId: string, group: string, labels: string[]) =>
    ipc.setInstanceShelf({ instanceId: id, group, labels }, requestId),
  );
  const check = useCommand((_requestId: string, path: string) => ipc.checkJava(id, path));
  const java = useCommand(
    (requestId: string, choice: SettingsDraft, path: string | null, accept: boolean) =>
      ipc.setInstanceJava(
        {
          instanceId: id,
          java:
            path === null
              ? { kind: 'managed', provider: choice.provider }
              : { kind: 'custom', path },
          jvmArguments: choice.jvmArguments,
          acceptIssues: accept,
        },
        requestId,
      ),
  );
  const loader = useCommand(
    async (requestId: string, version: string, kind: LoaderKind | null, waiting: boolean) => {
      const other = kind !== null && kind !== instance.loader?.kind;
      const done = await withCopy(id, (withoutCopy) =>
        ipc.setInstanceLoader(
          { instanceId: id, version, withoutCopy, ...(other ? { kind } : {}) },
          withoutCopy ? undefined : requestId,
        ),
      );
      // An install already waiting picks the new version up when it starts.
      if (!waiting) await ipc.installInstance(id);
      return done;
    },
  );
  const commands = [rename, picture, shelf, game, check, java, loader];
  const pending = commands.some((command) => command.pending);
  const error = commands.find((command) => command.error !== null)?.error ?? null;

  const changed = changedValues(instance, draft);
  const count = Object.values(changed).filter(Boolean).length;
  const problems = problemsOf(instance, draft, memory);
  const invalid = Object.values(problems).some(Boolean);

  const edit = (patch: Partial<SettingsDraft>) => {
    if (pending) return;
    setEdits((now) => ({ ...now, ...patch }));
    setSaved(false);
    setWarnings(null);
  };

  const undo = () => {
    if (pending) return;
    setEdits({});
    setWarnings(null);
    for (const command of commands) command.reset();
  };

  /** Sends what changed, part by part; stops at the first part that fails. True once
   * everything is saved (the leave question, waits for it). */
  const save = async (acceptIssues = false): Promise<boolean> => {
    if (count === 0) return true;
    if (pending || invalid) return false;
    setSaved(false);
    setWarnings(null);
    const sent = { ...draft };
    const touched = { ...edits };
    if (changed.name && (await rename.run(sent.name.trim())) === undefined) return false;
    if (sent.icon !== null) {
      if ((await picture.run(sent.icon)) === undefined) return false;
      setEdits((now) => {
        const rest = { ...now };
        Reflect.deleteProperty(rest, 'icon');
        return rest;
      });
    }
    if (changed.shelf) {
      const done = await shelf.run(sent.group.trim(), sent.labels);
      if (done === undefined) return false;
      // The core may spell the group as another installation does.
      setEdits((now) => ({ ...now, group: done.group, labels: done.labels }));
    }
    if (
      changed.heap ||
      changed.window ||
      changed.launcherSkins ||
      changed.liteloader ||
      changed.gameArguments ||
      changed.openConsole ||
      changed.compat ||
      changed.phoneResolution ||
      changed.phoneRenderer ||
      changed.sandbox ||
      changed.offline ||
      changed.retina
    ) {
      const rendererChanged = phoneRendererOffered(instance) && changed.phoneRenderer;
      const done = await game.run(
        // While the launcher chooses it, the number kept stays as it was.
        sent.memoryAuto ? instance.maxHeapMib : toInt(sent.heap),
        sent.memoryAuto,
        toInt(sent.width),
        toInt(sent.height),
        sent.fullscreen,
        sent.gameArguments,
        sent.launcherSkins,
        changed.liteloader ? sent.liteloader : undefined,
        sent.openConsole,
        // Only where it can be had, and only when it changed.
        instance.compat !== null && instance.compat !== undefined && changed.compat
          ? sent.compat
          : null,
        changed.phoneResolution ? sent.phoneResolution : null,
        rendererChanged ? sent.phoneRenderer : null,
        rendererChanged && zinkOfferedFor(instance) ? sent.phoneRenderer === 'zink' : null,
        // Only where the installation has one, and only what changed.
        instance.sandbox != null && changed.sandbox ? sent.sandbox : null,
        instance.sandbox != null && changed.offline ? sent.offline : null,
        // Only on a Mac, and only when it changed.
        instance.retina != null && changed.retina ? sent.retina : null,
      );
      if (done === undefined) return false;
    }
    if (changed.java || changed.jvmArguments) {
      let path: string | null = null;
      if (sent.javaMode === 'custom') {
        const checked = await check.run(sent.javaPath.trim());
        if (checked === undefined) return false;
        if (checked.issues.length > 0 && !acceptIssues) {
          setWarnings(checked);
          return false;
        }
        path = checked.path;
      }
      if ((await java.run(sent, path, acceptIssues)) === undefined) return false;
    }
    if (changed.loader && sent.loaderVersion !== null) {
      if ((await loader.run(sent.loaderVersion, sent.loaderKind, queued)) === undefined)
        return false;
    }
    // What was sent follows the installation again, as the core wrote it (trimmed
    // arguments, a number without leading zeros), unless edited since.
    setEdits((now) => {
      const rest = { ...now };
      for (const key of Object.keys(touched) as (keyof SettingsDraft)[]) {
        if (rest[key] === touched[key]) Reflect.deleteProperty(rest, key);
      }
      return rest;
    });
    setSaved(true);
    return true;
  };

  return {
    draft,
    edit,
    undo,
    save,
    changed,
    count,
    problems,
    invalid,
    pending,
    error,
    saved,
    warnings,
    dismissWarnings: () => {
      setWarnings(null);
    },
  };
}
