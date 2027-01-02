import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type {
  InstanceSummary,
  LocalWorld,
  OperationResult,
  RoomConsent,
  WorldsRoom,
  WorldsState,
} from '../../lib/contracts';
import { ipc, isLauncherError } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useParentPin } from '../parental/useParentPin';
import { worldsErrorText, worldsMarked } from './useWorlds';

const t = strings.worlds;

export interface RoomTarget {
  /** The room's id: known even before the list of rooms is. */
  roomId: string;
  /** The room as the list has it, when it does. */
  room: WorldsRoom | null;
  /** The room's world when it is kept on this computer. */
  local: LocalWorld | null;
  state: WorldsState;
  /** The user's installations, used to choose a local modded installation for customMods rooms. */
  instances?: readonly InstanceSummary[] | undefined;
  /** The room's installation installs now or waits its turn. */
  installing?: boolean | undefined;
  /** How that installation failed to install last. */
  failure?: OperationResult | null | undefined;
  /** The local world changed (the EULA was accepted). */
  onLocal: (world: LocalWorld) => void;
}

export type RoomActionsApi = ReturnType<typeof useRoomActions>;

/**
 * Open, close, join, leave and play a room, as this computer can now. A press while a
 * step goes does nothing: the pressed button keeps the focus (a disabled one loses it
 * in WebView2 and WebKit), so buttons show `aria-disabled` while `busy`. The ways out
 * (Leave the world, Join again, Close the world) wait only for each other: a Play that
 * installs mods does not keep the player in the room. Another `roomId` (the band follows
 * the room this computer is in) starts afresh, and what was under way for the last one
 * is left undone.
 */
export function useRoomActions({
  roomId,
  room,
  local,
  instances = [],
  installing = false,
  failure = null,
  onLocal,
}: Omit<RoomTarget, 'state'>) {
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  /** Opening the world was refused for this computer's memory: MiB it has and needs. */
  const [short, setShort] = useState<{ have: number; need: number } | null>(null);
  const [busy, setBusy] = useState(false);
  const [leaving, setLeaving] = useState(false);
  /** "Join" on a sleeping world: waiting for it to wake. */
  const [waking, setWaking] = useState(false);
  const [consent, setConsent] = useState<RoomConsent | null>(null);
  // What the mods question answers: Play, or getting ready before the world opens.
  const [intent, setIntent] = useState<'play' | 'prepare'>('play');
  /** Everything the room plays is on this computer: told after Download ahead. */
  const [prepared, setPrepared] = useState(false);
  /** Guest's chosen installation when joining a single-player room with customMods. */
  const [pickedInstance, setPickedInstance] = useState<string>('');
  const [target, setTarget] = useState(roomId);
  if (target !== roomId) {
    setTarget(roomId);
    setError(null);
    setNote(null);
    setBusy(false);
    setLeaving(false);
    setWaking(false);
    setConsent(null);
    setIntent('play');
    setPrepared(false);
    setPickedInstance('');
    setShort(null);
  }
  // An install that failed while the room is on screen tells why there; what failed
  // before is not told again.
  const failed = failure?.operationId ?? null;
  const [seenFailure, setSeenFailure] = useState(failed);
  if (seenFailure !== failed) {
    setSeenFailure(failed);
    if (failure?.error != null && target === roomId) {
      setNote(null);
      setError(worldsErrorText(failure.error));
    }
  }
  const customMods = room?.customMods === true && room.role !== 'owner';
  const matchingInstances = useMemo(() => {
    if (!customMods) return [];
    return (
      instances
        // Another room's installation plays only that room: the launcher refuses it.
        .filter((i) => i.health === 'ready' && i.versionId === room.minecraft && !i.worldRoom)
        .sort((a, b) => Number(b.loader !== null) - Number(a.loader !== null))
    );
  }, [customMods, instances, room]);
  const chosenInstance = matchingInstances.some((i) => i.id === pickedInstance)
    ? pickedInstance
    : (matchingInstances[0]?.id ?? null);
  // Counts the rooms followed and the ways out taken: what a step started before
  // either changed is left undone.
  const rooms = useRef(0);
  const ways = useRef(0);
  // Before the room can be pressed: a press counted for no room would be left undone, and
  // its button busy for good.
  useLayoutEffect(() => {
    rooms.current += 1;
  }, [roomId]);
  // Download ahead is done already when the room's installation holds what it plays:
  // asked again whenever the room plays another version or another set of mods, and when
  // its installation has finished installing.
  const plays = room === null ? null : `${room.minecraft} ${room.lastPack?.version ?? ''}`;
  useEffect(() => {
    if (installing || plays === null || room?.role === 'owner' || room?.customMods === true) return;
    let gone = false;
    ipc
      .worldsPrepared(roomId)
      .then((done) => {
        if (!gone) setPrepared(done);
      })
      .catch(() => undefined);
    return () => {
      gone = true;
    };
  }, [roomId, plays, installing, room?.role, room?.customMods]);

  const pin = useParentPin();

  /**
   * `said` is false where the state already tells why a step failed. `again` runs
   * the step anew once a parent's PIN it waited for is entered.
   */
  const run = (
    action: (stale: () => boolean) => Promise<unknown>,
    said = true,
    again?: () => void,
  ) => {
    if (busy) return;
    const room0 = rooms.current;
    const way0 = ways.current;
    const stale = () => rooms.current !== room0 || ways.current !== way0;
    setError(null);
    setNote(null);
    setBusy(true);
    action(stale)
      .catch((e: unknown) => {
        if (stale()) return;
        setNote(null);
        if (again !== undefined && pin.asked(e, again)) return;
        if (isLauncherError(e) && e.code === 'INSUFFICIENT_MEMORY') {
          const [have, need] = [e.params?.['physicalMib'], e.params?.['neededMib']];
          if (typeof have === 'number' && typeof need === 'number') {
            setShort({ have, need });
            return;
          }
        }
        // The state names a failed start, but not that the mods went back.
        if (said || worldsMarked(e, 'worldsRolledBack')) setError(worldsErrorText(e));
      })
      .finally(() => {
        if (rooms.current === room0) setBusy(false);
      });
  };

  /** A way out: it ends the question about the mods and what Play was doing. */
  const leave = (action: () => Promise<unknown>, said = true) => {
    if (leaving) return;
    const room0 = rooms.current;
    ways.current += 1;
    setConsent(null);
    setError(null);
    setNote(null);
    setLeaving(true);
    action()
      .catch((e: unknown) => {
        if (said && rooms.current === room0) setError(worldsErrorText(e));
      })
      .finally(() => {
        if (rooms.current === room0) setLeaving(false);
      });
  };

  /**
   * Plays the room, or with `prepare` only gets its installation ready before the world
   * opens: the room's mods (once agreed to), Minecraft and Java. `accept` is the room
   * pack the player agreed to install.
   */
  const play = (accept?: string, mode: 'play' | 'prepare' = 'play') => {
    if (busy || leaving) return;
    if (customMods) {
      if (chosenInstance === null) return;
      run(async () => {
        await ipc.worldsPlay(roomId, undefined, chosenInstance);
      });
      return;
    }
    setConsent(null);
    setIntent(mode);
    run(
      async (stale) => {
        const pack = room === null ? null : room.hosting ? room.pack : (room.lastPack ?? null);
        if (pack !== null && room?.role !== 'owner') {
          setNote(t.installingMods);
        }
        const instance = await ipc.worldsInstance(roomId, accept);
        if (stale()) return;
        setNote(null);
        if (instance.consent !== null) {
          setConsent(instance.consent);
          return;
        }
        if (!instance.ready) {
          await ipc.installInstance(instance.instanceId);
          // Download ahead shows the install itself (RoomPrepare).
          if (stale() || mode === 'prepare') return;
          setNote(t.installing);
          return;
        }
        if (mode === 'prepare') {
          setPrepared(true);
          return;
        }
        await ipc.worldsPlay(roomId);
      },
      true,
      () => {
        play(accept, mode);
      },
    );
  };

  return {
    /** The parent's PIN dialog, while a room's mods wait for it. */
    pin: pin.dialog,
    busy,
    leaving,
    short,
    forgetShort: () => {
      setShort(null);
    },
    consent,
    note,
    error,
    prepared,
    customMods,
    roomMinecraft: room?.minecraft ?? null,
    matchingInstances,
    chosenInstance,
    setChosenInstance: setPickedInstance,
    play,
    /** Download ahead: the room's installation made ready, nothing started. */
    prepare: () => {
      play(undefined, 'prepare');
    },
    /** Yes to the mods question: what asked it goes on. */
    accept: (sha256: string) => {
      play(sha256, intent);
    },
    acceptEula: () => {
      if (local === null) return;
      run(async () => {
        onLocal(await ipc.worldsAcceptEula(local.id));
      });
    },
    host: () => {
      run(() => ipc.worldsHost(roomId), false);
    },
    join: () => {
      run(() => ipc.worldsJoin(roomId), false);
    },
    waking,
    /** Join a sleeping world: it wakes, opens, and this computer joins. */
    wakeJoin: () => {
      if (busy) return;
      setWaking(true);
      run(
        () =>
          ipc
            .worldsWakeJoin(roomId)
            .catch((e: unknown) => {
              // Stopped waiting: nothing to say.
              if (isLauncherError(e) && e.code === 'OPERATION_CANCELLED') return;
              throw e;
            })
            .finally(() => {
              setWaking(false);
            }),
        true,
      );
    },
    cancelWake: () => {
      void ipc.worldsWakeCancel().catch(() => undefined);
    },
    /** A guest whose connection was lost: out, then in again. */
    joinAgain: () => {
      leave(() => ipc.worldsDisconnect().then(() => ipc.worldsJoin(roomId)), false);
    },
    stopHosting: () => {
      leave(() => ipc.worldsStopHosting());
    },
    disconnect: () => {
      leave(() => ipc.worldsDisconnect());
    },
    decline: () => {
      if (busy) return;
      setConsent(null);
    },
  };
}
