// What the connection check window works out from `worlds_connection`: the relays' order,
// the map's geometry, why the game does not go direct and the report to copy.
import type { WorldsConnection, WorldsPlace } from '../../lib/contracts';
import { numberLocale, strings } from '../../lib/strings';
import { EUROPE, WORLD, type LandGrid } from './landDots';

const t = strings.worlds.check;

/** How often the window asks the core again while it is open. */
export const LOOK_EVERY_MS = 2000;
/** A ping the window believes: a whole number of milliseconds up to a minute. */
const MAX_MS = 60_000;

export type Look = WorldsConnection['relays'][number];
export type Guest = NonNullable<WorldsConnection['guest']>;
export type Network = WorldsConnection['network'];
export type View = 'world' | 'europe';

export const fine = (ms: number | null | undefined): number | null =>
  typeof ms === 'number' && Number.isInteger(ms) && ms >= 0 && ms <= MAX_MS ? ms : null;

/** Nearest first; those that did not answer last, in the service's order. */
export function nearestFirst(relays: readonly Look[]): Look[] {
  return relays
    .map((relay, index) => ({ relay, index, ms: fine(relay.ms) }))
    .sort((a, b) => (a.ms ?? Infinity) - (b.ms ?? Infinity) || a.index - b.index)
    .map(({ relay }) => relay);
}

/** The part of the world a view shows, in cells of the world grid: its north-west corner
 * and width; its height is the width over the map's aspect (`aspectOf`). */
export interface Window {
  x: number;
  y: number;
  w: number;
}

/** How much wider than high the map is: in the computer's dialog, and on a phone, where
 * a taller map keeps the blocks large enough to see. */
export const aspectOf = (phone: boolean) => (phone ? 1.6 : 3);

export const COLS = WORLD.rows[0]?.length ?? 180;
export const ROWS = WORLD.rows.length;

/** Where a grid's north-west corner and its cells stand in the world grid. */
const frame = (grid: LandGrid) => ({
  x: (grid.lon0 - WORLD.lon0) / WORLD.step,
  y: (WORLD.lat1 - grid.lat1) / WORLD.step,
  unit: grid.step / WORLD.step,
  cols: grid.rows[0]?.length ?? 0,
});

export const WINDOWS: Record<View, Window> = {
  world: { x: 0, y: 0, w: COLS },
  europe: (() => {
    const f = frame(EUROPE);
    return { x: f.x, y: f.y, w: f.cols * f.unit };
  })(),
};

/** On a phone: the world from the Atlantic to the Pacific, and Europe a little closer. */
const PHONE_WINDOWS: Record<View, Window> = {
  world: { x: (-58 - WORLD.lon0) / WORLD.step, y: (WORLD.lat1 - 70) / WORLD.step, w: 94 },
  europe: {
    x: WINDOWS.europe.x,
    y: WINDOWS.europe.y - 2,
    w: WINDOWS.europe.w * 0.85,
  },
};

export const windowsFor = (phone: boolean) => (phone ? PHONE_WINDOWS : WINDOWS);

/** A place's point in the world grid. */
export const pointOf = (place: WorldsPlace) => ({
  x: (place.lon - WORLD.lon0) / WORLD.step,
  y: (WORLD.lat1 - place.lat) / WORLD.step,
});

/** A share of a whole as a CSS percentage. */
export const percent = (part: number, whole: number) => `${String((part / whole) * 100)}%`;

/** The view a place is seen closest in. */
export function viewOf(place: WorldsPlace): View {
  const p = pointOf(place);
  const e = WINDOWS.europe;
  return p.x >= e.x && p.x <= e.x + e.w && p.y >= e.y && p.y <= e.y + e.w / 3 ? 'europe' : 'world';
}

/** Land as blocks, like a map in the game: `merge` × `merge` cells make a
 * block where at least half of them are land. One path draws them all. */
const paths = new Map<string, string>();
export function landBlocks(grid: LandGrid, merge: 1 | 2): string {
  const id = `${String(grid.lon0)}:${String(grid.lat1)}:${String(grid.step)}:${String(merge)}`;
  const known = paths.get(id);
  if (known !== undefined) return known;
  const f = frame(grid);
  const n = (value: number) => String(+value.toFixed(3));
  const block = f.unit * merge;
  const side = block * 0.84;
  const inset = (block - side) / 2;
  const parts: string[] = [];
  for (let y = 0; y < grid.rows.length; y += merge) {
    for (let x = 0; x < (grid.rows[y]?.length ?? 0); x += merge) {
      let land = 0;
      for (let dy = 0; dy < merge; dy++) {
        for (let dx = 0; dx < merge; dx++) if (grid.rows[y + dy]?.[x + dx] === '1') land++;
      }
      if (land * 2 < merge * merge) continue;
      const left = f.x + x * f.unit + inset;
      const top = f.y + y * f.unit + inset;
      parts.push(`M${n(left)} ${n(top)}h${n(side)}v${n(side)}h${n(-side)}z`);
    }
  }
  const path = parts.join('');
  paths.set(id, path);
  return path;
}

export type Side = 'above' | 'below' | 'left' | 'right';
interface Box {
  l: number;
  t: number;
  r: number;
  b: number;
}

/**
 * Where each pin's words go so that none covers another pin, other words or `kept`
 * (the scale switch): pins in pixels with their words' size and distance from the pin,
 * the first ones placed first. Where every side is covered, the side covered least.
 */
export function placeWords(
  pins: readonly {
    name: string;
    x: number;
    y: number;
    w: number;
    h: number;
    gap: number;
    first?: Side | undefined;
  }[],
  width: number,
  height: number,
  kept: readonly Box[] = [],
): Record<string, Side> {
  const taken: Box[] = [
    ...kept,
    ...pins.map((p) => ({ l: p.x - 8, t: p.y - 8, r: p.x + 8, b: p.y + 8 })),
  ];
  const out: Record<string, Side> = {};
  for (const pin of pins) {
    const gap = pin.gap;
    const at = (side: Side): Box =>
      side === 'right'
        ? { l: pin.x + gap, t: pin.y - pin.h / 2, r: pin.x + gap + pin.w, b: pin.y + pin.h / 2 }
        : side === 'left'
          ? { l: pin.x - gap - pin.w, t: pin.y - pin.h / 2, r: pin.x - gap, b: pin.y + pin.h / 2 }
          : side === 'above'
            ? { l: pin.x - pin.w / 2, t: pin.y - gap - pin.h, r: pin.x + pin.w / 2, b: pin.y - gap }
            : {
                l: pin.x - pin.w / 2,
                t: pin.y + gap,
                r: pin.x + pin.w / 2,
                b: pin.y + gap + pin.h,
              };
    // How much of the words would be covered or off the map.
    const covered = (q: Box) => {
      const inside =
        Math.max(0, Math.min(q.r, width) - Math.max(q.l, 0)) *
        Math.max(0, Math.min(q.b, height) - Math.max(q.t, 0));
      let hidden = (q.r - q.l) * (q.b - q.t) - inside;
      for (const o of taken) {
        hidden +=
          Math.max(0, Math.min(q.r, o.r) - Math.max(q.l, o.l)) *
          Math.max(0, Math.min(q.b, o.b) - Math.max(q.t, o.t));
      }
      return hidden;
    };
    const order: Side[] =
      pin.first === 'above'
        ? ['above', 'below', 'right', 'left']
        : ['right', 'left', 'above', 'below'];
    let side: Side = order[0] ?? 'right';
    let least = Infinity;
    for (const s of order) {
      const c = covered(at(s));
      if (c < least) {
        least = c;
        side = s;
      }
      if (c === 0) break;
    }
    out[pin.name] = side;
    taken.push(at(side));
  }
  return out;
}

/** How long a packet takes to cross a leg on screen, in seconds: quicker for a lower ping. */
export const tripSeconds = (ms: number | null): number =>
  ms === null ? 2 : +Math.min(4, Math.max(0.8, 0.5 + ms / 50)).toFixed(2);

/** Why the game goes through a relay, from what the network check found. */
export function whyText(network: Network, hosting = false): string {
  if (network === null) return t.whyUnknown;
  if (network.captive === true) return t.whyCaptive;
  if (!network.udp) return t.whyUdp;
  if (network.portsVary === true) return hosting ? t.hostWhyRouter : t.whyRouter;
  return hosting ? t.hostWhyGuest : t.whyHost;
}

/** "Pings from this computer, measured a minute ago.", in the interface language. */
export function measuredText(secs: number | null): string {
  if (secs === null || !Number.isInteger(secs) || secs < 0) return t.notMeasured;
  const time = new Intl.RelativeTimeFormat(numberLocale(), { numeric: 'auto' });
  const when =
    secs < 5
      ? time.format(0, 'second')
      : secs < 60
        ? time.format(-secs, 'second')
        : time.format(-Math.floor(secs / 60), 'minute');
  return t.measured({ when });
}

/**
 * What "Copy report" puts on the clipboard: fixed words, the relays by their
 * three-letter codes, and numbers; never an address, a nick or a room.
 */
/** A guest of the world this computer hosts: how they reach it. */
export interface HostGuest {
  nick: string;
  path: 'direct' | 'relay' | null;
  ms: number | null;
}

/** The world this computer hosts for the room, for its owner's check. */
export interface HostView {
  open: boolean;
  guests: readonly HostGuest[];
}

export function connectionReport(
  connection: WorldsConnection,
  room: string,
  now = new Date(),
  host: HostView | null = null,
): string {
  const code = (relay: Look | undefined) => {
    const known = relay?.place?.code;
    return known !== undefined && /^[a-z]{3}$/.test(known) ? known : 'unknown';
  };
  const ms = (value: number | null) => (value === null ? 'unknown' : `${String(value)} ms`);
  const yes = (value: boolean | null) => (value === null ? 'unknown' : value ? 'yes' : 'no');
  const relays = nearestFirst(connection.relays);
  const guest = connection.guest?.room === room ? connection.guest : null;
  const used = guest?.path === 'relay' ? relays.find((r) => r.name === guest.relay) : undefined;
  const lines = [`Connection check ${now.toISOString().slice(0, 16)}Z`];
  if (host !== null) {
    // Paths and pings only: never a guest's nick.
    lines.push(`Hosting: ${host.open ? 'open' : 'closed'}`);
    if (host.open) {
      const guests = host.guests.map((g) => {
        const value = fine(g.ms);
        return `${g.path ?? 'searching'} ${value === null ? 'unknown' : ms(value)}`;
      });
      lines.push(`Guests: ${guests.length > 0 ? guests.join(', ') : 'none'}`);
    }
  } else if (guest === null) {
    lines.push('Path: not in the game');
  } else {
    const path =
      guest.path === null ? 'searching' : guest.path === 'relay' ? `relay ${code(used)}` : 'direct';
    lines.push(`Path: ${path}`);
    const history = guest.history.map(fine).filter((v): v is number => v !== null);
    const span =
      history.length > 0
        ? ` (last ${String(history.length)} looks: ${String(Math.min(...history))}-${String(Math.max(...history))} ms)`
        : '';
    lines.push(`Ping to host: ${ms(fine(guest.ms))}${span}`);
    if (used !== undefined) lines.push(`Ping to relay: ${ms(fine(used.ms))}`);
    const lost = guest.lostTenths;
    if (lost !== null && Number.isInteger(lost) && lost >= 0 && lost <= 1000) {
      lines.push(`Lost packets: ${(lost / 10).toFixed(1)} %`);
    }
  }
  const listed = relays.map((r) => {
    const value = fine(r.ms);
    return `${code(r)} ${value === null ? 'no answer' : ms(value)}${r === used ? ' (in use)' : ''}`;
  });
  lines.push(`Relays: ${listed.length > 0 ? listed.join(', ') : 'none'}`);
  const secs = connection.measuredSecs;
  lines.push(`Relays measured: ${secs === null ? 'not yet' : `${String(secs)} s ago`}`);
  const n = connection.network;
  lines.push(
    n === null
      ? 'Network: not checked'
      : `Network: UDP ${yes(n.udp)}, IPv6 ${yes(n.ipv6)}, ports vary ${yes(n.portsVary)}, sign-in page ${yes(n.captive)}`,
  );
  return lines.join('\n');
}
