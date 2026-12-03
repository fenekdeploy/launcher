import { useSyncExternalStore } from 'react';
import type {
  ChatMessage,
  ChatRoom,
  FriendPerson,
  FriendsProblem,
  FriendsSanction,
  FriendsView,
  RoomMember,
} from '../../lib/contracts';
import { ipc, onFriendsState } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { callLineText } from '../voice/callText';
import { parseInvite } from './invite';
import { parseServerShare } from '../../lib/serverShare';
import { parseProjectShare } from '../../lib/projectShare';
import { parseFolderShare } from '../../lib/folderShare';
import { parseWorldAsk, parseWorldInvite, parseWorldOpen, worldOfPresence } from './worldInvite';
import { emoteFallback } from './emotes';

/** The last view read this run, shared across FriendsCorner, Feed, and Accounts. */
let last: FriendsView | null = null;
let unlisten: (() => void) | null = null;
let fetching = false;
let heard = false;
let generation = 0;
const listeners = new Set<() => void>();

function notify() {
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  if (unlisten === null) {
    const gen = generation;
    unlisten = onFriendsState((next) => {
      if (gen !== generation) return;
      heard = true;
      last = next;
      notify();
    });
  }
  if (last === null && !fetching) {
    fetching = true;
    const gen = generation;
    const before = heard;
    void ipc
      .friendsState()
      .then((first) => {
        if (gen !== generation || (heard && !before)) return;
        last = first;
        notify();
      })
      .catch(() => undefined)
      .finally(() => {
        if (gen === generation) fetching = false;
      });
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0 && unlisten !== null) {
      unlisten();
      unlisten = null;
    }
  };
}

function snapshot(): FriendsView | null {
  return last;
}

/** Forgets the view read this run (tests start afresh). */
export function forgetFriendsView() {
  generation += 1;
  last = null;
  fetching = false;
  heard = false;
  unlisten?.();
  unlisten = null;
}

/** Friends and chats as the launcher's core keeps them; null until read. */
export function useFriends(): FriendsView | null {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}

/** What a direct chat or group is called in the list and its header. */
export function roomTitle(room: ChatRoom, me: RoomMember | null): string {
  if (room.kind === 'group') {
    return room.name.length > 0 ? room.name : room.members.map((m) => m.nick).join(', ');
  }
  return room.members.find((m) => m.id !== me?.id)?.nick ?? room.name;
}

/**
 * The last message of a chat as its row shows it, as plain text: an invite in words,
 * "You: …" for mine, "Max: …" from someone in a group, the text alone from the other
 * one of two.
 */
export function previewText(room: ChatRoom, me: RoomMember | null): string | null {
  const t = strings.friends;
  const last = room.last;
  if (last === null) return null;
  // A call's line reads the same for both: who called is in its words.
  if (last.kind === 'call') return callLineText(last, me?.id) ?? strings.voice.call;
  const body =
    last.kind === 'shot'
      ? t.shot.preview
      : last.kind === 'pack'
        ? t.pack.preview
        : last.kind === 'emote'
          ? `${emoteFallback(last.body)} ${t.emotes.stickerPreview}`
          : parseInvite(last.body) !== null || parseServerShare(last.body) !== null
            ? t.previewServerInvite
            : parseProjectShare(last.body) !== null
              ? t.previewProjectShare
              : parseFolderShare(last.body) !== null
                ? t.favFolder.preview
                : parseWorldInvite(last.body) !== null
                  ? t.previewWorldInvite
                  : parseWorldAsk(last.body) !== null
                    ? t.previewWorldAsk
                    : parseWorldOpen(last.body) !== null
                      ? t.previewWorldOpen
                      : last.body;
  if (me !== null && last.sender === me.id) return `${t.you}: ${body}`;
  if (room.kind === 'direct') return body;
  return `${room.members.find((m) => m.id === last.sender)?.nick ?? '—'}: ${body}`;
}

/** Whether a room's notifications are currently muted for the signed-in player. */
export function isRoomMuted(
  room: Pick<ChatRoom, 'mutedUntil'>,
  nowSec: number = Math.floor(Date.now() / 1000),
): boolean {
  const until = room.mutedUntil ?? 0;
  return until === -1 || until > nowSec;
}

/** Compact one-line preview of a message or reply snapshot. */
export function replyPreviewText(message: Pick<ChatMessage, 'body' | 'kind'>): string {
  const t = strings.friends;
  if (message.kind === 'shot') return t.shot.preview;
  if (message.kind === 'pack') return t.pack.preview;
  if (message.kind === 'emote') return `${emoteFallback(message.body)} ${t.emotes.stickerPreview}`;
  if (message.kind === 'call') return strings.voice.call;
  return message.body.replace(/\s+/g, ' ').trim();
}

/** "Playing Minecraft 1.21.1", "In the world Our base", "Online" or "Offline". */
export function presenceText(person: Pick<FriendPerson, 'online' | 'playing'>): string {
  const t = strings.friends;
  if (!person.online) return t.away;
  if (person.playing === null) return t.online;
  const world = worldOfPresence(person.playing);
  return world === null ? t.playing({ game: person.playing }) : t.inWorld({ name: world });
}

export function problemText(problem: FriendsProblem): string {
  return strings.friends.problems[problem];
}

/** What a mute or ban means for the player, with when it ends. */
export function sanctionText(sanction: FriendsSanction): string {
  const t = strings.friends;
  if (sanction.until === 0) {
    return sanction.kind === 'mute' ? t.mutedForGood : t.bannedForGood;
  }
  const until = new Date(sanction.until * 1000).toLocaleString(numberLocale());
  return sanction.kind === 'mute' ? t.muted({ until }) : t.banned({ until });
}
