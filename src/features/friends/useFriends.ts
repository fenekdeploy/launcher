import { parseTouchShare } from '../../lib/touchShare';
import { useSyncExternalStore } from 'react';
import type {
  ChatMessage,
  ChatRoom,
  FriendActivity,
  FriendPerson,
  FriendStatus,
  FriendsProblem,
  FriendsSanction,
  FriendsView,
  PresenceMode,
  RoomMember,
} from '../../lib/contracts';
import { ipc, onFriendsState } from '../../lib/ipc';
import { gameVersionName } from '../../lib/format';
import { shownServerAddress } from '../../lib/serverAddress';
import { numberLocale, strings } from '../../lib/strings';
import { callLineText } from '../voice/callText';
import { parseInvite } from './invite';
import { parseServerShare } from '../../lib/serverShare';
import { parseProjectShare } from '../../lib/projectShare';
import { parseFolderShare } from '../../lib/folderShare';
import {
  parseWorldAsk,
  parseWorldCall,
  parseWorldInvite,
  parseWorldOpen,
  worldOfPresence,
} from './worldInvite';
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
                : parseWorldInvite(last.body) !== null || parseWorldCall(last.body) !== null
                  ? t.previewWorldInvite
                  : parseWorldAsk(last.body) !== null
                    ? t.previewWorldAsk
                    : parseWorldOpen(last.body) !== null
                      ? t.previewWorldOpen
                      : parseTouchShare(last.body) !== null
                        ? strings.touch.chat.preview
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
  if (parseTouchShare(message.body) !== null) return strings.touch.chat.preview;
  return message.body.replace(/\s+/g, ' ').trim();
}

/** The signed-in player's presence mode, falling back to `visible` for older cores. */
export function myPresenceMode(view: Pick<FriendsView, 'visible' | 'status'>): PresenceMode {
  if (view.status === 'online' || view.status === 'dnd' || view.status === 'invisible') {
    return view.status;
  }
  return view.visible ? 'online' : 'invisible';
}

/** A friend's effective presence status, falling back to `online` for older servers. */
export function friendStatus(person: Pick<FriendPerson, 'online' | 'status'>): FriendStatus {
  if (person.status === 'online' || person.status === 'dnd' || person.status === 'offline') {
    return person.status;
  }
  return person.online ? 'online' : 'offline';
}

/** "Minecraft 1.21.4" or "Minecraft 1.21.4 · Fabric" from a structured activity. */
export function activityGameLabel(
  activity: Pick<FriendActivity, 'version' | 'loader'> | null | undefined,
): string | null {
  const version = activity?.version?.trim() ?? '';
  if (version.length === 0) return null;
  const game = strings.loaders.game({ version: gameVersionName(version) });
  const loader = activity?.loader ?? null;
  return loader === null ? game : `${game} · ${strings.loaders.names[loader]}`;
}

/** "In Our base", "On play.hypixel.net", "Minecraft 1.21.4", "Do not disturb", "Online" or "Offline". */
export function presenceText(
  person: Pick<FriendPerson, 'online' | 'status' | 'playing' | 'activity'>,
): string {
  const t = strings.friends;
  const status = friendStatus(person);
  if (status === 'offline') return t.away;
  const activity = person.activity ?? null;
  if (activity !== null) {
    if (activity.kind === 'world' && activity.worldName != null && activity.worldName.length > 0) {
      return t.inWorld({ name: activity.worldName });
    }
    if (activity.kind === 'server' && activity.server != null && activity.server.length > 0) {
      return t.presence.onServer({ server: shownServerAddress(activity.server) });
    }
    const game = activityGameLabel(activity);
    if (game !== null) return game;
  }
  if (person.playing !== null) {
    const world = worldOfPresence(person.playing);
    return world === null ? person.playing : t.inWorld({ name: world });
  }
  return status === 'dnd' ? t.presence.dnd : t.online;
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
