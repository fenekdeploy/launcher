// The launcher's own drawn achievement pictures, built into the app so they
// show offline and at once. A book item whose id has no picture here (one added on the
// server later) shows the drawing the signed book brought, else its chat emote `icon`.
import { emoteUrl, isEmoteId } from '../friends/emotes';
import { sentOf } from './sent';

const STILL = import.meta.glob<string>('./icons/*.webp', {
  eager: true,
  import: 'default',
  query: '?url',
});

function byId(animated: boolean): ReadonlyMap<string, string> {
  const out = new Map<string, string>();
  for (const [path, url] of Object.entries(STILL)) {
    const name = path.slice('./icons/'.length, -'.webp'.length);
    const isAnim = name.endsWith('.anim');
    if (isAnim !== animated) continue;
    out.set(isAnim ? name.slice(0, -'.anim'.length) : name, url);
  }
  return out;
}

const DRAWN = byId(false);
const MOVING = byId(true);

/** The badge drawn when an id names no picture or emote the launcher has. */
const FALLBACK = 'react_medal';

/** Bigger than this, an earned badge that has a moving picture plays it. */
const MOVING_FROM = 72;

const stillMotion = () =>
  typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

/** The picture of an achievement: its own drawing, else its emote. */
export function badgeUrl(id: string, icon: string, size: number, earned: boolean): string {
  const own = DRAWN.has(id);
  const sent = own ? undefined : sentOf(id);
  const moving = own ? MOVING.get(id) : (sent?.moving ?? undefined);
  if (moving !== undefined && earned && size >= MOVING_FROM && !stillMotion()) return moving;
  const drawn = DRAWN.get(id) ?? sent?.picture ?? undefined;
  if (drawn !== undefined) return drawn;
  return emoteUrl(isEmoteId(icon) ? icon : FALLBACK);
}

/** Whether the launcher has its own drawing of `id`. */
export function drawsOwn(id: string): boolean {
  return DRAWN.has(id);
}
