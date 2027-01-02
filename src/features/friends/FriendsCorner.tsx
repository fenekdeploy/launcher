import {
  type Dispatch,
  type SetStateAction,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { runGuide } from '../../app/guide';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { coveredByDialog, inDialog } from '../../components/dialogStack';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type {
  AppSnapshot,
  FenekProject,
  FriendsView,
  InstanceSummary,
  LoaderKind,
  ModsVersion,
  PresenceMode,
  SettingsView,
  SiteLink,
} from '../../lib/contracts';
import { ipc, onFriendsMessage, onNotificationClicked } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import { ChatList } from './ChatList';
import { ChatView } from './ChatView';
import { ConfirmEmail } from '../accounts/ConfirmEmail';
import { type AddTarget, AddDialog } from '../mods/AddDialog';
import { installKind } from '../mods/helpers';
import { PackDialog } from '../mods/PackDialog';
import { bestPack, bestVersion } from '../mods/versions';
import { FenekChat, FenekRow } from './FenekChat';
import type { InstallEnd } from './fenekActions';
import { FENEK, handed } from './fenekStore';
import { openCrashSheet } from '../instances/crashSheetOpen';
import { focusLost } from './focus';
import { openReview } from '../reviews/openReview';
import styles from './Friends.module.css';
import { FriendsTab } from './FriendsTab';
import type { GameForInvites, ServersForInvites } from './InviteCard';
import type { SharedServer } from '../../lib/serverShare';
import { useServerPlay } from '../feed/useServerPlay';
import { type McPlay, MinecraftTab } from './MinecraftTab';
import { mcShown, mcWaitingIn, useMcPeek } from './useMcFriends';
import { NewGroup } from './NewGroup';
import { NowOnline } from './NowOnline';
import { PlayerHead, Presence } from './People';
import { RequestsTab } from './RequestsTab';
import { onHideFriends, onShowChat, onShowFriends } from './showChat';
import { matches } from './search';
import { OnlineFaces, QuietFriends, Search } from './Side';
import { playChime, unlockSoundOnFirstInput } from './sound';
import { Spinner } from './Spinner';
import {
  isRoomMuted,
  myPresenceMode,
  problemText,
  roomTitle,
  sanctionText,
  useFriends,
} from './useFriends';
import { InvitedBy } from './InvitedBy';
import { FirstFriend, GhostRows, MyNick, SignedOut } from './Welcome';
import { IncomingCall, RailCall } from '../voice/CallParts';
import { usePushToTalk } from '../voice/pushKey';
import { ringingFor, useVoice } from '../voice/useVoice';

const t = strings.friends;
type Tab = 'chats' | 'friends' | 'requests' | 'minecraft';
const TABS: readonly Tab[] = ['chats', 'friends', 'requests', 'minecraft'];

/** The running game's server as an invite, and the installations to join with. */
function gameForInvites(
  snapshot: AppSnapshot,
  openWorld: (room: string) => void,
  servers?: ServersForInvites,
  openProject?: (link: SiteLink) => void,
  openShare?: (code: string, from?: string) => void,
): GameForInvites {
  const run = snapshot.currentRun;
  const running =
    run !== null &&
    run.kind === 'game' &&
    !['exited', 'failed', 'cancelled', 'stopped'].includes(run.state);
  const instance =
    run?.instanceId == null ? undefined : snapshot.instances.find((i) => i.id === run.instanceId);
  return {
    invite:
      running && run.server !== null && instance !== undefined
        ? { server: run.server, version: instance.versionId, loader: instance.loader?.kind ?? null }
        : null,
    instances: snapshot.instances,
    running,
    openWorld,
    servers,
    openProject,
    openShare,
  };
}

/** Where the sheet was: it opens again on the same tab and chat. */
interface Place {
  tab: Tab;
  room: string | null;
  /** A new group is being made in the conversation pane. */
  grouping: boolean;
}

/**
 * Friends and chats of the launcher account: a row of concept A's rail with a
 * count of unread messages and requests, and the whole friends system in a side sheet
 * at the window's inline end.
 */
export function FriendsCorner({
  snapshot,
  onOpenAccounts,
  onOpenWorld,
  onOpenWorlds,
  onOpenServer,
  onOpenProject,
  onOpenShare,
  onOpenFeed,
  onOpenReviews,
  onPlayInstallation,
  onNewInstallation,
  onOpenView,
}: {
  snapshot: AppSnapshot;
  onOpenAccounts: () => void;
  /** Opens a screen one of Fenek's answers named. */
  onOpenView?: (view: 'home' | 'mods' | 'settings') => void;
  /** Starts an installation through the launch bar ("Play together"). */
  onPlayInstallation?: (instanceId: string) => void;
  /** Opens the form of a new installation. */
  /** Opens the form of a new installation, with a game when one is given. */
  onNewInstallation?: (
    version?: string | null,
    loader?: LoaderKind | null,
    bringIn?: boolean,
  ) => void;
  /** Shows a server a friend shared in Servers. */
  onOpenServer?: (server: SharedServer, address: string) => void;
  /** Shows a catalog project a friend shared in Mods. */
  onOpenProject?: (link: SiteLink) => void;
  /** Shows a modpack a friend shared by its code in Mods, to install. */
  onOpenShare?: (code: string, from?: string) => void;
  /** Shows the feed, where a pack a friend updated is. */
  onOpenFeed?: () => void;
  /** Shows "My reviews" when the player clicked a review-reply notification. */
  onOpenReviews?: () => void;
  /** Shows a room in Worlds, such as one joined from a chat invite. */
  onOpenWorld: (room: string) => void;
  /** Shows Worlds, where a world for friends is made. */
  onOpenWorlds: () => void;
}) {
  const settings = snapshot.settings;
  const [open, setOpen] = useState(false);
  const [place, setPlace] = useState<Place>({ tab: 'chats', room: null, grouping: false });
  const buttonRef = useRef<HTMLButtonElement>(null);
  const slot = useRef<HTMLDivElement>(null);
  // Play of shared servers is kept here, not by a card, so an install started from a
  // chat still joins when the chat is closed.
  const serverPlay = useServerPlay(snapshot);
  const game = gameForInvites(
    snapshot,
    (room) => {
      setOpen(false);
      onOpenWorld(room);
    },
    {
      snapshot,
      play: serverPlay,
      open: (server, address) => {
        setOpen(false);
        onOpenServer?.(server, address);
      },
    },
    onOpenProject === undefined
      ? undefined
      : (link) => {
          setOpen(false);
          onOpenProject(link);
        },
    onOpenShare === undefined
      ? undefined
      : (code, from) => {
          setOpen(false);
          onOpenShare(code, from);
        },
  );
  const view = useFriends();
  const mcView = useMcPeek();
  // Another screen asked for a chat: the sheet opens on it.
  useEffect(
    () =>
      onShowChat((room) => {
        setPlace({ tab: 'chats', room, grouping: false });
        setOpen(true);
      }),
    [],
  );
  // A click on a system notification: the sheet opens on the chat or the requests it
  // told about (the tray's «Chats» on the chats), and a world's opening shows its room. Asked at once too: a click that
  // made the window anew came before this listened.
  const openWorldRef = useRef(onOpenWorld);
  const openFeedRef = useRef(onOpenFeed);
  const openReviewsRef = useRef(onOpenReviews);
  useLayoutEffect(() => {
    openWorldRef.current = onOpenWorld;
    openFeedRef.current = onOpenFeed;
    openReviewsRef.current = onOpenReviews;
  });
  useEffect(() => {
    let gone = false;
    const take = () => {
      ipc
        .notificationClicked()
        .then((target) => {
          if (gone || target == null) return;
          if (target.kind === 'world') {
            setOpen(false);
            openWorldRef.current(target.id);
            return;
          }
          if (target.kind === 'feed') {
            setOpen(false);
            openFeedRef.current?.();
            return;
          }
          if (target.kind === 'reviews') {
            setOpen(false);
            openReviewsRef.current?.();
            return;
          }
          if (target.kind === 'crash' || target.kind === 'crashInstall') {
            setOpen(false);
            openCrashSheet(target.kind === 'crashInstall');
            return;
          }
          if (target.kind === 'minecraft') {
            setPlace({ tab: 'minecraft', room: null, grouping: false });
            setOpen(true);
            return;
          }
          setPlace(
            target.kind === 'chat'
              ? { tab: 'chats', room: target.id, grouping: false }
              : target.kind === 'chats'
                ? { tab: 'chats', room: null, grouping: false }
                : { tab: target.kind, room: null, grouping: false },
          );
          setOpen(true);
        })
        .catch(() => undefined);
    };
    take();
    const stop = onNotificationClicked(take);
    return () => {
      gone = true;
      stop();
    };
  }, []);
  /** Opens the sheet itself. Signed out, it is about friends again after a look at Fenek. */
  const openFriends = () => {
    if (view?.signedIn !== true && handed() === null)
      setPlace((now) => (now.room === FENEK ? { ...now, room: null } : now));
    setOpen(true);
  };
  const openFriendsRef = useRef(openFriends);
  useEffect(() => {
    openFriendsRef.current = openFriends;
  });
  // Another screen asked for the sheet itself.
  useEffect(
    () =>
      onShowFriends(() => {
        openFriendsRef.current();
      }),
    [],
  );
  useEffect(
    () =>
      onHideFriends(() => {
        setOpen(false);
      }),
    [],
  );
  // The chat on screen makes no sound for its own messages; none is while a new group
  // is being made in its place.
  useChime(view, settings, open && place.tab === 'chats' && !place.grouping ? place.room : null);
  usePushToTalk(settings.voice);

  // Like a press on the scrim, the focus or a press going anywhere outside the sheet and
  // its row puts the sheet away: nothing under it can be reached while it is open. A
  // dialog over it (a question from the launcher, the command palette) keeps it, with
  // its scrim, and so does a lost focus. Escape closes it from anywhere, unless a
  // control in it took the key (a menu, a question) or a dialog is open (the key is
  // the dialog's).
  useEffect(() => {
    if (!open) return;
    const dialogOpen = () =>
      coveredByDialog(null) || document.querySelector('[aria-modal="true"]') !== null;
    const elsewhere = (target: EventTarget | null) =>
      target instanceof Node &&
      !(slot.current?.contains(target) ?? true) &&
      !inDialog(target) &&
      !dialogOpen();
    const onFocus = (event: FocusEvent) => {
      if (elsewhere(event.target)) setOpen(false);
    };
    const onPress = (event: PointerEvent) => {
      if (elsewhere(event.target)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing) return;
      if (dialogOpen()) return;
      setOpen(false);
      buttonRef.current?.focus();
    };
    document.addEventListener('focusin', onFocus, true);
    document.addEventListener('pointerdown', onPress, true);
    window.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('focusin', onFocus, true);
      document.removeEventListener('pointerdown', onPress, true);
      window.removeEventListener('keydown', onKey);
    };
  }, [open]);

  if (view === null) return null;
  const requests = (view.signedIn ? view.incoming.length : 0) + mcWaitingIn(mcView);
  const waiting = (view.signedIn ? view.unread : 0) + requests;
  // Closing puts focus back on the rail's row.
  const close = () => {
    setOpen(false);
    buttonRef.current?.focus();
  };
  const name = [
    t.open,
    view.signedIn && view.unread > 0 && t.unread({ count: view.unread }),
    requests > 0 && t.requestsWaiting({ count: requests }),
  ]
    .filter(Boolean)
    .join(', ');
  return (
    <div ref={slot} className={styles.railSlot} data-sheet={open || undefined}>
      <InvitedBy view={view} onSignIn={openFriends} />
      <VoiceCorner
        view={view}
        ring={settings.chatSound && myPresenceMode(view) !== 'dnd'}
        openRoom={open && place.tab === 'chats' && !place.grouping ? place.room : null}
        onOpenChat={(room) => {
          setPlace({ tab: 'chats', room, grouping: false });
          setOpen(true);
        }}
      />
      <button
        ref={buttonRef}
        type="button"
        className={styles.railButton}
        aria-label={name}
        aria-expanded={open}
        title={t.open}
        onClick={() => {
          if (open) {
            close();
            return;
          }
          openFriends();
        }}
      >
        <Icon name="friends" className={styles.railIcon} />
        <span className={styles.railLabel} aria-hidden="true">
          {t.title}
        </span>
        {waiting > 0 && <span className={styles.badge}>{waiting > 99 ? '99+' : waiting}</span>}
      </button>
      {/* After its row, so Tab goes from one into the other. */}
      {open && (
        <>
          <FriendsSheet
            view={view}
            settings={settings}
            crashed={(snapshot.lastRun?.diagnosis ?? null) !== null}
            memoryMax={snapshot.memory.policy?.maxHeapMib ?? null}
            game={game}
            place={place}
            onPlace={setPlace}
            onOpenAccounts={() => {
              setOpen(false);
              onOpenAccounts();
            }}
            onOpenWorld={game.openWorld}
            onOpenWorlds={() => {
              setOpen(false);
              onOpenWorlds();
            }}
            onOpenView={(next) => {
              setOpen(false);
              onOpenView?.(next);
            }}
            mcPlay={
              onPlayInstallation === undefined || onNewInstallation === undefined
                ? undefined
                : {
                    instances: snapshot.instances,
                    running: game.running,
                    onPlay: (id) => {
                      setOpen(false);
                      onPlayInstallation(id);
                    },
                    onCreate: (version, loader, bringIn) => {
                      setOpen(false);
                      onNewInstallation(version, loader, bringIn);
                    },
                  }
            }
            onClose={close}
          />
          <div className={styles.scrim} aria-hidden="true" onClick={close} />
        </>
      )}
    </div>
  );
}

/**
 * The player's call on the rail and a call coming in above the launch bar, on
 * every screen. The card stays away while its chat is open: the chat's strip asks there.
 */
function VoiceCorner({
  view,
  ring,
  openRoom,
  onOpenChat,
}: {
  view: FriendsView;
  ring: boolean;
  openRoom: string | null;
  onOpenChat: (room: string) => void;
}) {
  const voice = useVoice();
  const me = view.me?.id;
  const mine = voice.state.room === null ? undefined : voice.calls.get(voice.state.room);
  const mineRoom = mine === undefined ? undefined : view.rooms.find((r) => r.id === mine.room);
  const other = mineRoom?.kind === 'direct' ? mineRoom.members.find((m) => m.id !== me) : undefined;
  const incoming = [...voice.calls.values()].find(
    (call) => ringingFor(call, me) && call.room !== voice.state.room && call.room !== openRoom,
  );
  const caller =
    incoming === undefined ? undefined : view.friends.find((f) => f.id === incoming.caller);
  const heads = usePlayerHeads(
    [
      other?.nick,
      caller?.nick,
      ...(mineRoom?.kind === 'group' ? mineRoom.members.map((m) => m.nick) : []),
    ].filter((n) => n !== undefined),
  );
  return (
    <>
      {mine !== undefined &&
        mineRoom !== undefined &&
        (other !== undefined || mineRoom.kind === 'group') && (
          <RailCall
            call={mine}
            state={voice.state}
            room={mineRoom}
            me={view.me}
            other={other}
            heads={heads}
            onOpen={() => {
              onOpenChat(mine.room);
            }}
          />
        )}
      {incoming !== undefined && caller !== undefined && (
        <IncomingCall key={incoming.id} call={incoming} caller={caller} heads={heads} ring={ring} />
      )}
    </>
  );
}

/**
 * The chime for a message from someone else or a new friend request. While the
 * launcher is not in front, the system notification (made by the core) speaks
 * instead, unless the player turned those off. A chat open on screen makes no
 * sound for its own messages.
 */
function useChime(view: FriendsView | null, settings: SettingsView, openRoom: string | null) {
  const me = view?.me?.id ?? null;
  const rooms = view?.rooms;
  const dnd = view !== null && myPresenceMode(view) === 'dnd';
  const latest = useRef({ me, rooms, dnd, settings, openRoom });
  useEffect(() => {
    latest.current = { me, rooms, dnd, settings, openRoom };
  }, [me, rooms, dnd, settings, openRoom]);
  const requests = useRef<Set<string> | null>(null);

  useEffect(() => unlockSoundOnFirstInput(), []);

  const wanted = () => {
    const { dnd, settings } = latest.current;
    if (dnd) return false;
    return settings.chatSound && (document.hasFocus() || !settings.chatNotifications);
  };

  useEffect(
    () =>
      onFriendsMessage((message) => {
        const { me, rooms, openRoom } = latest.current;
        if (message.sender === me) return;
        const target = rooms?.find((r) => r.id === message.room);
        if (target !== undefined && isRoomMuted(target)) return;
        if (message.room === openRoom && document.hasFocus()) return;
        if (wanted()) playChime();
      }),
    [],
  );

  // A request that was not there before: the first state only remembers.
  const incoming = view?.incoming;
  useEffect(() => {
    if (incoming === undefined) return;
    const ids = new Set(incoming.map((p) => p.id));
    const before = requests.current;
    requests.current = ids;
    if (before !== null && [...ids].some((id) => !before.has(id)) && wanted()) playChime();
  }, [incoming]);
}

/** Every player the sheet may show a face of, the player too, once. */
function nicksOf(view: FriendsView): string[] {
  const people = [...view.friends, ...view.incoming, ...view.outgoing, ...view.blocked];
  const members = view.rooms.flatMap((room) => room.members);
  const others = [...people, ...members]
    .filter((person) => person.id !== view.me?.id)
    .map((person) => person.nick);
  // The player's own face, in the sheet's head, last.
  return view.me === null ? others : [...others, view.me.nick];
}

function FriendsSheet({
  view,
  settings,
  crashed,
  memoryMax,
  game,
  place,
  onPlace,
  onOpenAccounts,
  onOpenWorld,
  onOpenWorlds,
  onOpenView,
  mcPlay,
  onClose,
}: {
  view: FriendsView;
  settings: SettingsView;
  /** The last game crashed: its window can open again. */
  crashed: boolean;
  /** The most memory this computer can give a game, in MiB. */
  memoryMax: number | null;
  game: GameForInvites;
  place: Place;
  onPlace: Dispatch<SetStateAction<Place>>;
  onOpenAccounts: () => void;
  onOpenWorld: (room: string) => void;
  onOpenWorlds: () => void;
  onOpenView: (view: 'home' | 'mods' | 'settings') => void;
  mcPlay: McPlay | undefined;
  onClose: () => void;
}) {
  // The install dialog an action of Fenek's opened, over the sheet.
  const [adding, setAdding] = useState<AddTarget | null>(null);
  const [packing, setPacking] = useState<{ title: string; version: ModsVersion } | null>(null);
  // How the install a Fenek card opened ends: told to the card once.
  const installEnd = useRef<((end: InstallEnd | Promise<InstallEnd>) => void) | null>(null);
  // One install at a time: the one opened before it ends as closed.
  const nextInstall = (resolve: (end: InstallEnd | Promise<InstallEnd>) => void) => {
    installEnd.current?.('closed');
    installEnd.current = resolve;
  };
  const chosenInstance = game.instances.find((i) => i.id === settings.selectedInstanceId) ?? null;
  const openProject = (link: SiteLink) => {
    if (game.openProject !== undefined) game.openProject(link);
    else {
      onClose();
      onOpenView('mods');
    }
  };
  const sheet = useRef<HTMLElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const plus = useRef<HTMLButtonElement>(null);
  const pane = useRef<HTMLDivElement>(null);
  // The control that had the focus last, and where it goes when the new group's form goes.
  const lastFocus = useRef<HTMLElement | null>(null);
  const afterGroup = useRef<'chat' | 'plus' | null>(null);
  const [needsShown, setNeedsShown] = useState(false);
  const [query, setQuery] = useState('');
  // Add a friend in the head was pressed: the nick field takes the focus once it shows.
  const [addFocus, setAddFocus] = useState(false);
  const addFocused = useCallback(() => {
    setAddFocus(false);
  }, []);
  const headingId = useId();
  const tabsId = useId();
  const heads = usePlayerHeads(nicksOf(view));
  // Opening the sheet moves the focus into it.
  useEffect(() => {
    heading.current?.focus();
  }, []);
  // The new group's form went: the focus goes to the group made, or back to "+".
  const { grouping } = place;
  useEffect(() => {
    const next = afterGroup.current;
    afterGroup.current = null;
    if (grouping || next === null || !focusLost()) return;
    const target = next === 'chat' ? pane.current?.querySelector('textarea') : plus.current;
    target?.focus();
  }, [grouping]);
  // Whatever else took the focus away with it (a chat left, the last request answered):
  // the open tab takes it, so Tab and Escape go on working in the sheet.
  useEffect(() => {
    const gone = lastFocus.current;
    if (gone === null || gone.isConnected || !focusLost()) return;
    const tab = sheet.current?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]');
    (tab ?? heading.current)?.focus();
  });
  const mcView = useMcPeek();
  const mcWaiting = mcWaitingIn(mcView);
  const unconfirmed = view.problem === 'email_not_confirmed';
  const ready = view.signedIn && view.problem === null && view.me !== null;
  const { tab } = place;
  const room = place.room === null ? undefined : view.rooms.find((r) => r.id === place.room);
  const show = (next: Partial<Place>) => {
    onPlace((current) => ({ ...current, ...next }));
  };
  const openRoom = (id: string) => {
    onPlace({ tab: 'chats', room: id, grouping: false });
  };
  const chatOpen =
    !unconfirmed && view.signedIn && tab === 'chats' && !grouping && room !== undefined;
  const groupOpen = !unconfirmed && view.signedIn && tab === 'chats' && grouping;
  // Fenek, the AI helper, is a chat of its own, pinned first.
  const fenekOpen = !unconfirmed && ready && tab === 'chats' && !grouping && place.room === FENEK;
  const fenekShown = matches(strings.friends.fenek.name, query);
  usePhoneBack(!chatOpen && !groupOpen && !fenekOpen, onClose, 'overlay');
  usePhoneBack(
    groupOpen,
    () => {
      afterGroup.current = 'plus';
      onPlace((current) => ({ ...current, grouping: false }));
    },
    'overlay',
  );
  const fewFriends = view.friends.length < 2;
  const nothingFound =
    query.trim().length > 0 &&
    !fenekShown &&
    !view.rooms.some((r) => matches(roomTitle(r, view.me), query)) &&
    !view.friends.some((person) => matches(person.nick, query));

  const addFriend = () => {
    // With no friends the first step in the chats tab has the field.
    if (view.friends.length === 0) show({ tab: 'chats', room: null, grouping: false });
    else show({ tab: 'friends' });
    setAddFocus(true);
  };
  const newGroup = () => {
    if (fewFriends) setNeedsShown(true);
    else show({ tab: 'chats', grouping: true });
  };

  let body;
  if (unconfirmed) {
    body = <ConfirmEmail whole text={strings.friends.emailNeeded} />;
  } else if (!view.signedIn) {
    // Minecraft's own friends need no launcher account: with a Microsoft account
    // saved, the sheet is their list, under a word on what signing in adds.
    // Someone who came to ask Fenek needs our account all the same.
    const asking = place.tab === 'chats' && place.room === FENEK;
    body =
      !asking && mcShown(mcView) ? (
        <MinecraftTab
          onOpenAccounts={onOpenAccounts}
          play={mcPlay}
          note={
            <Notice tone="info" dismissKey="friends.mcSignedOut">
              {t.mc.signedOut}{' '}
              <Button size="small" onClick={onOpenAccounts}>
                {t.signIn}
              </Button>
            </Notice>
          }
        />
      ) : (
        <SignedOut asking={asking} kept={handed() !== null} onOpenAccounts={onOpenAccounts} />
      );
  } else {
    const label = (item: Tab) => {
      const count =
        item === 'chats'
          ? view.unread
          : item === 'requests'
            ? view.incoming.length
            : item === 'minecraft'
              ? mcWaiting
              : 0;
      return count > 0 ? t.tabCount({ label: t.tabs[item], count }) : t.tabs[item];
    };
    body = (
      <>
        <div
          role="tablist"
          aria-label={t.title}
          className={styles.tabs}
          onKeyDown={(event) => {
            const keys: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1 };
            let step = keys[event.key];
            const at = TABS.indexOf(tab);
            let next: Tab | undefined;
            if (event.key === 'Home') next = TABS[0];
            else if (event.key === 'End') next = TABS[TABS.length - 1];
            else if (step !== undefined) {
              if (getComputedStyle(event.currentTarget).direction === 'rtl') step = -step;
              next = TABS[(at + step + TABS.length) % TABS.length];
            }
            if (next === undefined) return;
            event.preventDefault();
            show({ tab: next });
            event.currentTarget.querySelector<HTMLElement>(`[data-tab="${next}"]`)?.focus();
          }}
        >
          {TABS.map((item) => (
            <button
              key={item}
              type="button"
              role="tab"
              id={`${tabsId}-${item}`}
              data-tab={item}
              aria-selected={tab === item}
              aria-controls={`${tabsId}-panel`}
              tabIndex={tab === item ? 0 : -1}
              className={styles.tab}
              onClick={() => {
                show({ tab: item });
              }}
            >
              {label(item)}
            </button>
          ))}
        </div>
        <div
          role="tabpanel"
          id={`${tabsId}-panel`}
          aria-labelledby={`${tabsId}-${tab}`}
          className={styles.tabPanel}
        >
          {tab === 'chats' && (
            <div
              className={styles.split}
              data-open={grouping || room !== undefined || fenekOpen ? 'pane' : undefined}
            >
              <div className={styles.side}>
                {view.friends.length === 0 && view.rooms.length === 0 ? (
                  <>
                    {ready && (
                      <FenekRow
                        replies={view.fenekReplies ?? []}
                        chosen={fenekOpen}
                        onOpen={() => {
                          openRoom(FENEK);
                        }}
                      />
                    )}
                    <GhostRows />
                  </>
                ) : (
                  <>
                    <Search value={query} onChange={setQuery} />
                    <OnlineFaces view={view} heads={heads} onOpen={openRoom} />
                    <div className={styles.chatList}>
                      {ready && fenekShown && (
                        <FenekRow
                          replies={view.fenekReplies ?? []}
                          chosen={fenekOpen}
                          onOpen={() => {
                            openRoom(FENEK);
                          }}
                        />
                      )}
                      <ChatList
                        view={view}
                        heads={heads}
                        chosen={room?.id ?? null}
                        query={query}
                        onOpen={openRoom}
                      />
                      <QuietFriends view={view} heads={heads} query={query} onOpen={openRoom} />
                      {nothingFound && <p className={styles.muted}>{t.nothingFound}</p>}
                    </div>
                  </>
                )}
                {view.me !== null && view.friends.length > 0 && (
                  <div className={styles.sideEnd}>
                    <MyNick nick={view.me.nick} compact />
                  </div>
                )}
              </div>
              <div ref={pane} className={styles.pane}>
                {grouping ? (
                  <NewGroup
                    view={view}
                    heads={heads}
                    onDone={(created) => {
                      afterGroup.current = created === null ? 'plus' : 'chat';
                      onPlace((current) => ({
                        tab: 'chats',
                        room: created ?? current.room,
                        grouping: false,
                      }));
                    }}
                  />
                ) : fenekOpen && view.me !== null ? (
                  <FenekChat
                    key={view.me.id}
                    account={view.me.id}
                    replies={view.fenekReplies ?? []}
                    onBack={() => {
                      onPlace((current) => ({ ...current, room: null }));
                    }}
                    onAction={(action, question) => {
                      if (action === 'open_mods') onOpenView('mods');
                      else if (action === 'open_installations') onOpenView('home');
                      else if (action === 'open_settings') onOpenView('settings');
                      else if (action === 'open_accounts') onOpenAccounts();
                      else if (action === 'open_friends') show({ tab: 'friends', room: null });
                      else {
                        onClose();
                        openReview({ kind: 'question', message: question });
                      }
                    }}
                    actContext={{ settings, instance: chosenInstance, crashed, memoryMax }}
                    instances={game.instances}
                    hands={{
                      openCrash: () => {
                        onClose();
                        openCrashSheet();
                      },
                      newInstallation: (version, loader) => {
                        if (mcPlay !== undefined) mcPlay.onCreate(version, loader);
                        else onOpenView('home');
                      },
                      bringIn: () => {
                        if (mcPlay !== undefined) mcPlay.onCreate(null, null, true);
                        else onOpenView('home');
                      },
                      openWorlds: onOpenWorlds,
                      installPack: async (project) => {
                        const versions = await ipc.modsVersions(project.slug, '', null);
                        const pack = bestPack(versions);
                        if (pack === undefined) return 'nofit';
                        return new Promise((resolve) => {
                          // Done once the pack made its installation; closed, nothing happened.
                          nextInstall(resolve);
                          setAdding(null);
                          setPacking({ title: project.title, version: pack });
                        });
                      },
                      openProject: (project) => {
                        openProject({ kind: project.kind, slug: project.slug });
                      },
                      fitting: async (project) => {
                        const versions = await ipc.modsVersions(project.slug, null, null);
                        return game.instances.filter(
                          (instance) => versionFor(project, versions, instance) !== undefined,
                        );
                      },
                      install: async (project, instance) => {
                        const versions = await ipc.modsVersions(project.slug, null, null);
                        const chosen = versionFor(project, versions, instance);
                        if (chosen === undefined) return 'nofit';
                        return new Promise((resolve) => {
                          // Queued, it ends when the job does; closed first, nothing happened.
                          nextInstall(resolve);
                          setPacking(null);
                          setAdding({
                            instance,
                            versionId: chosen.id,
                            title: project.title,
                            kind: installKind(project.kind, chosen),
                            replaces: null,
                            world: null,
                          });
                        });
                      },
                    }}
                    onShow={(way) => {
                      // The chat makes room, then the guide opens the screen and rings the part.
                      onClose();
                      void runGuide(way.open, way.ring);
                    }}
                  />
                ) : room !== undefined ? (
                  <ChatView
                    key={room.id}
                    room={room}
                    view={view}
                    game={game}
                    heads={heads}
                    onBack={() => {
                      onPlace((current) => ({ ...current, room: null }));
                    }}
                    onLeft={() => {
                      // Only if it is still the chat on screen: the player may have moved on.
                      const left = room.id;
                      onPlace((current) =>
                        current.room === left ? { ...current, room: null } : current,
                      );
                    }}
                  />
                ) : view.friends.length === 0 ? (
                  <FirstFriend
                    nick={view.me?.nick ?? ''}
                    addFocus={addFocus}
                    onAddFocused={addFocused}
                    onOpenWorlds={onOpenWorlds}
                  />
                ) : (
                  <NowOnline
                    view={view}
                    heads={heads}
                    game={game}
                    onOpen={openRoom}
                    onOpenWorld={onOpenWorld}
                    onRequests={() => {
                      show({ tab: 'requests' });
                    }}
                  />
                )}
              </div>
            </div>
          )}
          {tab === 'friends' && (
            <FriendsTab
              view={view}
              settings={settings}
              game={game}
              heads={heads}
              addFocus={addFocus}
              onAddFocused={addFocused}
              onOpen={openRoom}
            />
          )}
          {tab === 'requests' && (
            <RequestsTab view={view} heads={heads} addFocus={addFocus} onAddFocused={addFocused} />
          )}
          {tab === 'minecraft' && <MinecraftTab onOpenAccounts={onOpenAccounts} play={mcPlay} />}
        </div>
      </>
    );
  }

  return (
    <>
      <section
        ref={sheet}
        className={styles.sheet}
        aria-labelledby={headingId}
        onFocus={(event) => {
          lastFocus.current = event.target instanceof HTMLElement ? event.target : null;
        }}
      >
        <div className={styles.head}>
          <h2 id={headingId} ref={heading} className={styles.title} tabIndex={-1}>
            {t.open}
          </h2>
          {ready && view.me !== null && <StatusPill me={view.me} view={view} heads={heads} />}
          <span className={styles.headGap} />
          {ready && onPhone() ? (
            // A phone has room for one button: "+" holds Add a friend and New group.
            <MoreMenu
              label={t.addOrGroup}
              ariaLabel={t.addOrGroup}
              icon={<Icon name="plus" size={18} />}
              iconOnly
              caret={false}
              current={false}
              buttonClassName={styles.plusMenu}
              entries={[
                { kind: 'item', key: 'add', label: t.addFriend, onSelect: addFriend },
                {
                  kind: 'item',
                  key: 'group',
                  label: t.newGroup,
                  ...(fewFriends ? { hint: t.newGroupNeeds } : {}),
                  onSelect: newGroup,
                },
              ]}
            />
          ) : (
            ready && (
              <>
                <Button size="small" onClick={addFriend}>
                  <Icon name="plus" size={16} />
                  {t.addFriend}
                </Button>
                <Button
                  ref={plus}
                  size="small"
                  className={styles.square}
                  aria-label={t.newGroup}
                  title={fewFriends ? t.newGroupNeeds : t.newGroup}
                  // Not yet for so few friends: a press says why.
                  aria-disabled={fewFriends || undefined}
                  data-unavailable={fewFriends || undefined}
                  onClick={newGroup}
                >
                  <Icon name="users" size={18} />
                </Button>
              </>
            )
          )}
          <button
            type="button"
            className={styles.close}
            aria-label={t.close}
            title={t.close}
            onClick={onClose}
          >
            <Icon name="x" size={18} />
          </button>
        </div>
        {needsShown && fewFriends && (
          <p className={styles.muted} role="status">
            {t.newGroupNeeds}
          </p>
        )}
        {view.sanction !== null && <Notice tone="warning">{sanctionText(view.sanction)}</Notice>}
        {view.signedIn && view.problem !== null ? (
          !unconfirmed && <Notice tone="warning">{problemText(view.problem)}</Notice>
        ) : view.signedIn && view.me === null ? (
          <Spinner label={t.connecting} />
        ) : (
          view.signedIn && !view.connected && <Notice tone="info">{t.offline}</Notice>
        )}
        {body}
      </section>
      {packing !== null && (
        <PackDialog
          title={packing.title}
          version={packing.version}
          onDone={() => {
            installEnd.current?.('done');
            installEnd.current = null;
            setPacking(null);
          }}
          onClose={() => {
            installEnd.current?.('closed');
            installEnd.current = null;
            setPacking(null);
          }}
        />
      )}
      {adding !== null && (
        <AddDialog
          key={adding.versionId}
          target={adding}
          onQueued={(over) => {
            installEnd.current?.(over.then((done) => (done ? 'done' : 'failed')));
            installEnd.current = null;
          }}
          onClose={() => {
            installEnd.current?.('closed');
            installEnd.current = null;
            setAdding(null);
          }}
        />
      )}
    </>
  );
}

/** The version of a catalog project an install from Fenek's card puts into the
 * installation, or undefined when none fits it. */
function versionFor(
  project: FenekProject,
  versions: readonly ModsVersion[],
  instance: InstanceSummary,
): ModsVersion | undefined {
  return bestVersion(project.kind, versions, instance, project.kind === 'datapack', true);
}

/** The signed-in player's nick and presence mode switcher (Online, Do not disturb, Invisible). */
function StatusPill({
  me,
  view,
  heads,
}: {
  me: { id: string; nick: string };
  view: FriendsView;
  heads: ReadonlyMap<string, string>;
}) {
  const mode = myPresenceMode(view);
  const shownStatus = !view.connected
    ? 'offline'
    : mode === 'dnd'
      ? 'dnd'
      : mode === 'online'
        ? 'online'
        : 'offline';
  const label = !view.connected
    ? t.away
    : mode === 'dnd'
      ? t.presence.dnd
      : mode === 'online'
        ? t.presence.online
        : t.presence.invisible;
  const pick = (next: PresenceMode) => {
    void ipc.friendsSetStatus(next).catch(() => undefined);
  };
  const entries: MenuItem[] = [
    {
      kind: 'item',
      key: 'online',
      label: t.presence.online,
      hint: t.presence.onlineHint,
      current: mode === 'online',
      onSelect: () => {
        pick('online');
      },
    },
    {
      kind: 'item',
      key: 'dnd',
      label: t.presence.dnd,
      hint: t.presence.dndHint,
      current: mode === 'dnd',
      onSelect: () => {
        pick('dnd');
      },
    },
    {
      kind: 'item',
      key: 'invisible',
      label: t.presence.invisible,
      hint: t.presence.invisibleHint,
      current: mode === 'invisible',
      onSelect: () => {
        pick('invisible');
      },
    },
  ];
  return (
    <MoreMenu
      label={`${t.presence.statusMenu}: ${label}`}
      ariaLabel={`${me.nick} — ${t.presence.statusMenu}: ${label}`}
      current={false}
      caret
      iconOnly
      buttonClassName={styles.me}
      icon={
        <>
          <PlayerHead nick={me.nick} heads={heads} size={24} />
          <bdi className={styles.nick}>{me.nick}</bdi>
          <Presence
            person={{ online: shownStatus !== 'offline', status: shownStatus, playing: null }}
            label={label}
          />
        </>
      }
      entries={entries}
    />
  );
}
