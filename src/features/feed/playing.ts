import type { FriendsView } from '../../lib/contracts';
import { worldOfPresence } from '../friends/worldInvite';

/** A friend's game shows in the feed after this long, so short runs and crashes do not. */
export const PLAYING_AFTER_MS = 2 * 60_000;

interface Seen {
  nick: string;
  game: string;
  /** When the launcher saw the game start; null when it was already on when first seen. */
  since: number | null;
}

/** Friends in a game (not a world: worlds have their own cards), by id, while the launcher runs. */
const seen = new Map<string, Seen>();
/** Friends whose game card the player saw: when they stop, it greys until a fresh look. */
const shown = new Set<string>();
/** Those that stopped while their card showed. */
const stopped = new Map<string, Seen>();
/** Changes with every note, for the cards to draw again. */
let version = 0;
const listeners = new Set<() => void>();

function changed() {
  version += 1;
  for (const listener of listeners) listener();
}

export function subscribePlaying(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function playingVersion(): number {
  return version;
}

/** The game a friend plays now, when it is a game and not a world. */
export function gameOf(person: { online: boolean; playing: string | null }): string | null {
  if (!person.online || person.playing === null) return null;
  return worldOfPresence(person.playing) === null ? person.playing : null;
}

/**
 * Notes who plays what. `fresh` is the first view since the feed showed: a game on
 * then started at an unknown time, so it shows at once and without minutes.
 */
export function notePlaying(view: FriendsView, fresh: boolean, now = Date.now()) {
  const playing = new Set<string>();
  for (const person of view.friends) {
    const game = gameOf(person);
    if (game === null) continue;
    playing.add(person.id);
    stopped.delete(person.id);
    const was = seen.get(person.id);
    if (was === undefined || was.game !== game) {
      seen.set(person.id, { nick: person.nick, game, since: fresh ? null : now });
    }
  }
  for (const [id, was] of seen) {
    if (playing.has(id)) continue;
    seen.delete(id);
    if (shown.has(id)) stopped.set(id, was);
    shown.delete(id);
  }
  changed();
}

export interface Playing {
  id: string;
  nick: string;
  game: string;
  /** Whole minutes in the game; null when unknown. */
  minutes: number | null;
  stopped: boolean;
}

/** The friends whose game the feed shows now, the longest playing first, then those that stopped. */
export function playingNow(now = Date.now()): Playing[] {
  const on: (Playing & { since: number })[] = [];
  for (const [id, { nick, game, since }] of seen) {
    if (since !== null && now - since < PLAYING_AFTER_MS) continue;
    on.push({
      id,
      nick,
      game,
      minutes: since === null ? null : Math.floor((now - since) / 60_000),
      stopped: false,
      since: since ?? 0,
    });
  }
  on.sort((a, b) => a.since - b.since || a.nick.localeCompare(b.nick));
  const gone = [...stopped].map(([id, { nick, game }]) => ({
    id,
    nick,
    game,
    minutes: null,
    stopped: true,
  }));
  return [
    ...on.map(({ id, nick, game, minutes }) => ({ id, nick, game, minutes, stopped: false })),
    ...gone,
  ];
}

/** These game cards were shown. */
export function markShown(ids: readonly string[]) {
  for (const id of ids) if (seen.has(id)) shown.add(id);
}

/** A fresh look: the cards of friends who stopped go. */
export function forgetStopped() {
  if (stopped.size === 0) return;
  stopped.clear();
  changed();
}

/** For tests: nothing seen. */
export function forgetPlaying() {
  seen.clear();
  shown.clear();
  stopped.clear();
}
