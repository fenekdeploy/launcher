import { useEffect, useState, useSyncExternalStore } from 'react';
import type { CallView, VoiceProblem, VoiceState } from '../../lib/contracts';
import { ipc, onFriendsCall, onVoiceState, voiceProblem } from '../../lib/ipc';

/** No call and no microphone check. */
export const IDLE: VoiceState = {
  room: null,
  testing: false,
  muted: false,
  deafened: false,
  levelDb: -90,
  speaking: false,
  speakers: [],
  mutedPeers: [],
  paths: {},
  problem: null,
  keyWindowOnly: false,
};

/** The calls of the account's rooms and how the player's own call sounds. */
export interface Voice {
  /** By room. */
  calls: ReadonlyMap<string, CallView>;
  state: VoiceState;
  /** Why starting, taking or leaving a room's call last failed. */
  failed: { room: string; problem: VoiceProblem } | null;
}

let voice: Voice = { calls: new Map(), state: IDLE, failed: null };
const listeners = new Set<() => void>();
let stop: (() => void) | null = null;

function tell(next: Voice) {
  voice = next;
  for (const listener of listeners) listener();
}

/** A call view from the core, checked enough to draw from. */
function usable(call: unknown): call is CallView {
  if (typeof call !== 'object' || call === null) return false;
  const c = call as Partial<CallView>;
  return (
    typeof c.room === 'string' &&
    typeof c.caller === 'string' &&
    typeof c.ringing === 'boolean' &&
    typeof c.direct === 'boolean' &&
    Array.isArray(c.seats)
  );
}

/** A state from the core, checked enough to draw from. */
function usableState(state: unknown): state is VoiceState {
  if (typeof state !== 'object' || state === null) return false;
  const s = state as Partial<VoiceState>;
  return (
    typeof s.testing === 'boolean' &&
    Array.isArray(s.speakers) &&
    Array.isArray(s.mutedPeers) &&
    typeof s.paths === 'object' &&
    (s.paths as unknown) !== null
  );
}

function setCall(room: string, call: CallView | null) {
  const calls = new Map(voice.calls);
  if (call === null) calls.delete(room);
  else calls.set(room, call);
  tell({ ...voice, calls });
}

function listen() {
  // An event that came first is newer than the answer.
  const heard = new Set<string>();
  let stateHeard = false;
  const stopCalls = onFriendsCall(({ room, call }) => {
    heard.add(room);
    setCall(room, usable(call) ? call : null);
  });
  const stopState = onVoiceState((state) => {
    stateHeard = true;
    if (usableState(state)) tell({ ...voice, state });
  });
  void ipc
    .voiceCalls()
    .then((list) => {
      if (!Array.isArray(list)) return;
      const calls = new Map([...voice.calls].filter(([room]) => heard.has(room)));
      for (const call of list) {
        if (usable(call) && !heard.has(call.room)) calls.set(call.room, call);
      }
      tell({ ...voice, calls });
    })
    .catch(() => undefined);
  void ipc
    .voiceState()
    .then((state: unknown) => {
      if (!stateHeard && usableState(state)) tell({ ...voice, state });
    })
    .catch(() => undefined);
  return () => {
    stopCalls();
    stopState();
  };
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  stop ??= listen();
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) {
      stop?.();
      stop = null;
    }
  };
}

/** The calls and the player's call as the core tells them. */
export function useVoice(): Voice {
  return useSyncExternalStore(subscribe, () => voice);
}

/** Forgets what was heard (tests start afresh). */
export function forgetVoice() {
  voice = { calls: new Map(), state: IDLE, failed: null };
}

function settle(room: string, problem: VoiceProblem | null): VoiceProblem | null {
  if (problem !== null || voice.failed?.room === room) {
    tell({ ...voice, failed: problem === null ? null : { room, problem } });
  }
  return problem;
}

/** Whether the account sits in the call. */
export function seated(call: CallView, me: string | undefined): boolean {
  return me !== undefined && call.seats.some((seat) => seat.id === me);
}

/** A direct call ringing for the player, who has not taken it. */
export function ringingFor(call: CallView, me: string | undefined): boolean {
  return call.direct && call.ringing && me !== undefined && call.caller !== me && !seated(call, me);
}

/** Starts or takes the room's call, leaving another one first. */
export async function joinCall(room: string): Promise<VoiceProblem | null> {
  try {
    const current = voice.state.room;
    if (current !== null && current !== room) await ipc.voiceLeave(current);
    await ipc.voiceJoin(room);
    return settle(room, null);
  } catch (e) {
    return settle(room, voiceProblem(e));
  }
}

/** Leaves the room's call, or turns down one that rings. */
export async function leaveCall(room: string): Promise<VoiceProblem | null> {
  try {
    await ipc.voiceLeave(room);
    return settle(room, null);
  } catch (e) {
    return settle(room, voiceProblem(e));
  }
}

const seconds = () => Math.floor(Date.now() / 1000);

/** Seconds now, read again every second while `on` (and once as it turns on). */
export function useNow(on: boolean): number {
  const [now, setNow] = useState(seconds);
  useEffect(() => {
    if (!on) return;
    const tick = () => {
      setNow(seconds());
    };
    const first = window.setTimeout(tick, 0);
    const timer = window.setInterval(tick, 1000);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(timer);
    };
  }, [on]);
  return now;
}

/** "4:12" or "1:04:12" of a call that went on for `seconds`. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const pad = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${String(h)}:${pad(m)}:${pad(s % 60)}` : `${String(m)}:${pad(s % 60)}`;
}

/** Per-friend volume in this run, in percent (the core keeps it for this run's calls). */
const volumes = new Map<string, number>();

export function friendVolume(id: string): number {
  return volumes.get(id) ?? 100;
}

export async function setFriendVolume(id: string, percent: number): Promise<void> {
  const volume = Math.min(200, Math.max(0, Math.round(percent)));
  volumes.set(id, volume);
  await ipc.voicePeerVolume(id, volume).catch(() => undefined);
}
