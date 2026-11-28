import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import type { AppSnapshot, FriendPerson, FriendsView, WorldsRoom } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useFriends } from '../friends/useFriends';
import {
  parseWorldAsk,
  parseWorldInvite,
  sameWorld,
  worldAskBody,
  worldOfPresence,
} from '../friends/worldInvite';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import { Cell } from './Card';
import {
  InWorldCard,
  InviteCard,
  MoreFriendsCard,
  OpenWorldCard,
  PlayingCard,
  RequestCard,
  SignInCard,
} from './FriendCards';
import { isPutOff, putOff } from './laterInvites';
import {
  forgetStopped,
  markShown,
  notePlaying,
  playingNow,
  playingVersion,
  subscribePlaying,
} from './playing';

/** What the friends cards can open. */
export interface FriendActions {
  /** Shows a room in Worlds. */
  onOpenWorld: (room: string) => void;
  /** Opens the accounts screen, where the launcher account signs in. */
  onOpenAccounts: () => void;
}

/** An invite lasts a day (the design's 24 hours). */
const INVITE_LASTS_S = 24 * 60 * 60;
/** Cards of one kind at most. */
const EACH = 3;
/** The rooms are asked again this often while the feed shows. */
const ROOMS_EVERY_MS = 60_000;

export interface Invite {
  message: number;
  code: string;
  nick: string;
  at: number;
}

/** The world invites from others among the chats' last messages, newest first. */
export function invitesOf(view: FriendsView, now = Date.now() / 1000): Invite[] {
  const me = view.me?.id;
  const found: Invite[] = [];
  for (const room of view.rooms) {
    const last = room.last;
    if (last === null || last.kind !== undefined || last.sender === me) continue;
    const code = parseWorldInvite(last.body);
    if (code === null) continue;
    if (now - last.created >= INVITE_LASTS_S || isPutOff(last.id)) continue;
    const nick = room.members.find((member) => member.id === last.sender)?.nick;
    if (nick === undefined) continue;
    found.push({ message: last.id, code, nick, at: last.created });
  }
  // One card per code: a code sent to two chats is one invite.
  const seen = new Set<string>();
  return found
    .sort((a, b) => b.at - a.at)
    .filter((invite) => !seen.has(invite.code) && seen.add(invite.code))
    .slice(0, EACH);
}

/** The player's rooms that someone else opened, the fullest first. */
export function openWorldsOf(rooms: readonly WorldsRoom[], me: string | undefined): WorldsRoom[] {
  return rooms
    .filter((room) => room.hosting && room.role !== 'owner' && room.owner !== me)
    .sort((a, b) => b.online - a.online)
    .slice(0, EACH);
}

/**
 * Friends in a world the player is not in, one card each, unless the world's card shows;
 * only for a name a room can have, since the request names it.
 */
export function inWorldsOf(
  view: FriendsView,
  rooms: readonly WorldsRoom[],
  open: readonly WorldsRoom[],
): { person: FriendPerson; world: string }[] {
  const hosts = new Set(open.map((room) => room.owner));
  return view.friends
    .flatMap((person) => {
      if (!person.online || person.playing === null || hosts.has(person.id)) return [];
      const world = worldOfPresence(person.playing);
      if (world === null || rooms.some((room) => sameWorld(room.name, world))) return [];
      // A name no room can have (controls, direction marks, too long): no request to send.
      if (parseWorldAsk(worldAskBody(world)) === null) return [];
      return [{ person, world }];
    })
    .slice(0, 50);
}

/** Friends cards the first screen holds; the ones in a game past them fold into one. */
const FIRST = 3;
/** The rest wait after this many cards of the feed. */
export const LATER_AFTER = 20;
/** Cards of the rest at most. */
const LATER_MAX = 10;
/** How often a game is looked at again (it shows after two minutes). */
const TICK_MS = 30_000;

export interface FriendCells {
  /** Before every other card under All: world invites. */
  pinned: ReactNode[];
  /** With the player's other cards at the top of All: at most three, and the fold. */
  cells: ReactNode[];
  /** Past the first 20 cards of All. */
  later: ReactNode[];
  /** Every friends card, for For you. */
  all: ReactNode[];
}

const NONE: FriendCells = { pinned: [], cells: [], later: [], all: [] };

/**
 * The feed's cards about friends: world invites pinned first, then worlds of the
 * player's rooms someone opened, friend requests, friends in other worlds and friends in a
 * game (after two minutes of it). They come and go with the friends server's own events;
 * the rooms are asked again every minute. Under All at most three come first: friends in
 * a game past them fold into one card, the rest wait past the first 20 cards. Without a
 * launcher account, until closed, a card to sign in. Nothing when they are off.
 */
export function useFriendCells(
  snapshot: AppSnapshot,
  refreshes: number,
  { onOpenWorld, onOpenAccounts }: FriendActions,
): FriendCells {
  const t = strings.feed.friends;
  const on = snapshot.settings.feed.friends;
  const view = useFriends();
  const signedIn = on && view?.signedIn === true;
  const [rooms, setRooms] = useState<WorldsRoom[]>([]);
  // A put off invite goes at once; a game shows once two minutes pass.
  const [, setTick] = useState(0);
  // The first view since the feed showed: games on then show at once.
  const fresh = useRef(true);

  useEffect(() => {
    if (!signedIn) return;
    let live = true;
    const load = () => {
      if (typeof document !== 'undefined' && document.hidden) return;
      ipc
        .worldsRooms()
        .then((found) => {
          if (live && Array.isArray(found)) setRooms(found);
        })
        .catch(() => undefined);
    };
    load();
    const timer = window.setInterval(load, ROOMS_EVERY_MS);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [signedIn, refreshes]);

  // Who plays what, kept outside: a game shows after two minutes, and greys when it stops.
  useSyncExternalStore(subscribePlaying, playingVersion);
  // A fresh look (the feed shown, Refresh): cards of friends who stopped go.
  useEffect(() => {
    forgetStopped();
  }, [refreshes]);

  useEffect(() => {
    if (!signedIn) return;
    notePlaying(view, fresh.current);
    fresh.current = false;
  }, [signedIn, view]);

  useEffect(() => {
    if (!signedIn) return;
    const timer = window.setInterval(() => {
      setTick((n) => n + 1);
    }, TICK_MS);
    return () => {
      window.clearInterval(timer);
    };
  }, [signedIn]);

  const shown = signedIn ? view : null;
  const mine = shown === null ? [] : rooms;
  const invites = shown === null ? [] : invitesOf(shown);
  const open = openWorldsOf(mine, shown?.me?.id);
  const inWorlds = shown === null ? [] : inWorldsOf(shown, mine, open);
  const requests = shown === null ? [] : [...shown.incoming].sort((a, b) => b.at - a.at);
  const games = shown === null ? [] : playingNow();
  const heads = usePlayerHeads([
    ...invites.map((invite) => invite.nick),
    ...open.map((room) => room.ownerNick),
    ...inWorlds.map(({ person }) => person.nick),
    ...requests.slice(0, LATER_MAX).map((person) => person.nick),
    ...games.map((game) => game.nick),
  ]);

  // Cards drawn now: their friends' games grey when they stop.
  const drawn = on ? games.filter((game) => !game.stopped).map((game) => game.id) : [];
  const drawnKey = drawn.join(' ');
  useEffect(() => {
    if (drawnKey !== '') markShown(drawnKey.split(' '));
  }, [drawnKey]);

  if (!on) return NONE;
  if (view !== null && !view.signedIn) {
    if (!snapshot.settings.feed.friendsSignIn) return NONE;
    const card = (
      <Cell key="friends:sign-in">
        <SignInCard
          onSignIn={onOpenAccounts}
          onClose={() => {
            void ipc.setAppSettings({ feed: { friendsSignIn: false } }).catch(() => undefined);
          }}
        />
      </Cell>
    );
    return { pinned: [], cells: [card], later: [], all: [card] };
  }

  const menu: MenuItem[] = [
    {
      kind: 'item',
      key: 'off',
      label: t.turnOff,
      onSelect: () => {
        void ipc.setAppSettings({ feed: { friends: false } }).catch(() => undefined);
      },
    },
  ];
  const common = { heads, menu };
  const pinned = invites.map((invite) => (
    <Cell key={`friends:invite:${String(invite.message)}`}>
      <InviteCard
        {...common}
        nick={invite.nick}
        code={invite.code}
        at={invite.at}
        rooms={mine}
        onOpenWorld={onOpenWorld}
        onDone={() => {
          putOff(invite.message);
          setTick((n) => n + 1);
        }}
      />
    </Cell>
  ));

  /** In a game or a world: these fold. */
  interface Entry {
    key: string;
    nick: string;
    inGame: boolean;
    stopped: boolean;
    card: ReactNode;
  }
  const entries: Entry[] = [
    ...open.map((room) => ({
      key: `friends:world:${room.id}`,
      nick: room.ownerNick,
      inGame: false,
      stopped: false,
      card: <OpenWorldCard {...common} room={room} onOpenWorld={onOpenWorld} />,
    })),
    ...requests.slice(0, LATER_MAX).map((person) => ({
      key: `friends:request:${person.id}`,
      nick: person.nick,
      inGame: false,
      stopped: false,
      card: <RequestCard {...common} person={person} />,
    })),
    ...inWorlds.map(({ person, world }) => ({
      key: `friends:in-world:${person.id}`,
      nick: person.nick,
      inGame: true,
      stopped: false,
      card: <InWorldCard {...common} person={person} world={world} />,
    })),
    ...games.map((game) => ({
      key: `friends:playing:${game.id}`,
      nick: game.nick,
      inGame: true,
      stopped: game.stopped,
      card: (
        <PlayingCard
          {...common}
          person={game}
          game={game.game}
          minutes={game.minutes}
          stopped={game.stopped}
        />
      ),
    })),
  ];
  const cell = (entry: Entry) => <Cell key={entry.key}>{entry.card}</Cell>;
  const first = entries.slice(0, FIRST);
  const rest = entries.slice(FIRST);
  // A friend who stopped greys where they are; past the first cards they just go.
  const folded = rest.filter((entry) => entry.inGame && !entry.stopped);
  const later = rest.filter((entry) => !entry.inGame).slice(0, LATER_MAX);
  const cells = first.map(cell);
  if (folded.length > 0) {
    cells.push(
      <Cell key="friends:more">
        <MoreFriendsCard {...common} nicks={folded.map((entry) => entry.nick)} />
      </Cell>,
    );
  }
  return { pinned, cells, later: later.map(cell), all: [...pinned, ...entries.map(cell)] };
}
