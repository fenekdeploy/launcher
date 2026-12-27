// An invite to a world with friends: an ordinary chat message with
// the room's invite code, which the launcher turns into a card.
//
//   🌍 world AbCdEfGhIjKlMnOpQrStUv
//
// The code comes from another player: only its shape is checked here, the
// worlds service decides where it leads.

const PREFIX = '🌍 world ';
const CODE = /^[A-Za-z0-9_-]{22}$/;

export function worldInviteBody(code: string): string {
  return `${PREFIX}${code}`;
}

/** The invite code in a message, or null when the message is something else. */
export function parseWorldInvite(body: string): string | null {
  if (!body.startsWith(PREFIX)) return null;
  const code = body.slice(PREFIX.length);
  return CODE.test(code) ? code : null;
}

/** Presence of a game in a room's world, as the core reports it. */
const WORLD_PRESENCE = '🌍 ';

/** The world's name when a friend plays in one, else null. */
export function worldOfPresence(playing: string): string | null {
  if (!playing.startsWith(WORLD_PRESENCE)) return null;
  const name = playing.slice(WORLD_PRESENCE.length).trim();
  return name === '' ? null : name;
}

// A request for an invite to the world a friend plays in: an ordinary chat message
// with the world's name as the friend's presence shows it.
//
//   🙋 world Our base
//
// The one asked sends an invite to their room of that name, if they manage it.

const ASK_PREFIX = '🙋 world ';
/** A room's name is 1–64 characters; presence keeps the first 56 of it. */
const NAME_MAX = 64;
const PRESENCE_NAME_MAX = 56;
/** Line breaks, controls and direction marks: never in a world's name. */
function notInName(c: number): boolean {
  return (
    c < 0x20 ||
    (c >= 0x7f && c <= 0x9f) ||
    c === 0x200e ||
    c === 0x200f ||
    (c >= 0x202a && c <= 0x202e) ||
    (c >= 0x2066 && c <= 0x2069)
  );
}

export function worldAskBody(name: string): string {
  return `${ASK_PREFIX}${name}`;
}

/** The world's name in a request for an invite, or null when the message is something else. */
export function parseWorldAsk(body: string): string | null {
  if (!body.startsWith(ASK_PREFIX)) return null;
  const name = body.slice(ASK_PREFIX.length).trim();
  const chars = Array.from(name);
  const clean = chars.every((c) => !notInName(c.codePointAt(0) ?? 0));
  return chars.length > 0 && chars.length <= NAME_MAX && clean ? name : null;
}

/** Whether a room is the world a presence or a request names (its first 56 characters). */
export function sameWorld(roomName: string, named: string): boolean {
  return Array.from(roomName).slice(0, PRESENCE_NAME_MAX).join('').trim() === named.trim();
}

// A request to open a room's world: an ordinary chat message with the room's ID, which
// the launcher turns into a card for the one who opens it.
//
//   🔓 world 0b6f2c1e-5d4a-4f3b-9c2d-1e0f9a8b7c6d
//
// The room's name is never in the message: each side reads it from its own rooms.

const OPEN_PREFIX = '🔓 world ';
/** A room's ID as the service makes them: a lowercase hyphenated UUID. */
const ROOM_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

export function worldOpenBody(room: string): string {
  return `${OPEN_PREFIX}${room}`;
}

/** The room in a request to open its world, or null when the message is something else. */
export function parseWorldOpen(body: string): string | null {
  return roomAfter(OPEN_PREFIX, body);
}

// A call to come into a room its reader is in already: an ordinary chat message with the
// room's ID, so a friend invited again uses up none of the room's invites.
//
//   🌍 room 0b6f2c1e-5d4a-4f3b-9c2d-1e0f9a8b7c6d

const CALL_PREFIX = '🌍 room ';

export function worldCallBody(room: string): string {
  return `${CALL_PREFIX}${room}`;
}

/** The room a member is called into, or null when the message is something else. */
export function parseWorldCall(body: string): string | null {
  return roomAfter(CALL_PREFIX, body);
}

function roomAfter(prefix: string, body: string): string | null {
  const room = body.slice(prefix.length);
  return body.startsWith(prefix) && ROOM_ID.test(room) ? room : null;
}
