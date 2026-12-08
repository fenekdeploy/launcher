import {
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import a11y from '../../components/a11y.module.css';
import type { ChatRoom, FriendPerson, FriendsView } from '../../lib/contracts';
import { emailNotConfirmed, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { ConfirmEmail } from '../accounts/ConfirmEmail';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import { openDirect } from './direct';
import { PlayerHead, Presence } from './People';
import { useFriends } from './useFriends';
import styles from './ShareWithFriends.module.css';

/** Friends at most before the list gets a search. */
const SEARCH_FROM = 6;

type Words = typeof strings.servers.share;

/** The words every window shares (read when drawn: the language can change). */
function common(): Words {
  return strings.servers.share;
}

/** The words of a window: the server's, with what a kind of share says its own way. */
export type ShareWords = Pick<
  Words,
  | 'button'
  | 'title'
  | 'lead'
  | 'invite'
  | 'inviteName'
  | 'signedOut'
  | 'noFriends'
  | 'noLauncherHint'
>;

/** What a window shares: the chat message, the site's page and how it names it. */
export interface Shared {
  /** The chat message its card reads (serverShare.ts, projectShare.ts); made when
   * sent for a share that first has to be opened (a single-player world). */
  body?: string | (() => Promise<string>);
  /** Sends it into a room another way than as a message's words (a screenshot goes
   * through the core, "Screenshot to a friend"): used in place of `body`. */
  send?: (room: string) => Promise<unknown>;
  /** Its page on the site, for friends without the launcher; null when it has none
   * (a screenshot is kept nowhere but the sender's launcher). */
  url: string | null;
  name: string;
  /** Under the name: a server's address, a project's kind. */
  detail: string;
  detailLtr: boolean;
  icon: ReactNode;
  words: ShareWords;
}

/**
 * «Invite friends»: a window that sends a server or a catalog project
 * into a friend's or a group's chat, where it shows as a card, and gives a link to its
 * page on the site for friends without the launcher. An icon button, or with its words
 * when `labelled`.
 */
export function ShareWithFriends({
  share,
  className,
  labelled = false,
  startOpen = false,
}: {
  share: Shared;
  className?: string | undefined;
  labelled?: boolean;
  /** The window is open from the start (the game's [To a friend] asked for it). */
  startOpen?: boolean;
}) {
  const t = share.words;
  const [open, setOpen] = useState(startOpen);
  const button = useRef<HTMLButtonElement>(null);
  const panelId = useId();
  const close = useCallback((focusBack: boolean) => {
    setOpen(false);
    if (focusBack) button.current?.focus();
  }, []);
  usePhoneBack(
    open,
    () => {
      close(true);
    },
    'popup',
  );
  return (
    <>
      {labelled ? (
        <button
          ref={button}
          type="button"
          className={className}
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-controls={open ? panelId : undefined}
          onClick={() => {
            setOpen((now) => !now);
          }}
        >
          <Icon name="share" size={18} />
          {t.button}
        </button>
      ) : (
        <Button
          ref={button}
          variant="ghost"
          size="small"
          className={className}
          aria-label={t.button}
          title={t.button}
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-controls={open ? panelId : undefined}
          onClick={() => {
            setOpen((now) => !now);
          }}
        >
          <Icon name="share" size={16} />
        </Button>
      )}
      {open && <SharePanel id={panelId} share={share} anchor={button} onClose={close} />}
    </>
  );
}

type Sent = 'sending' | 'sent' | 'failed';

function SharePanel({
  id,
  share,
  anchor,
  onClose,
}: {
  id: string;
  share: Shared;
  anchor: React.RefObject<HTMLButtonElement | null>;
  onClose: (focusBack: boolean) => void;
}) {
  const view = useFriends();
  const panel = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [place, setPlace] = useState<{ top: number; left: number } | null>(null);

  // Under the button; over it when the window has no room below. Placed again when
  // the friends come and the window grows.
  const ready = view !== null;
  useLayoutEffect(() => {
    const button = anchor.current;
    const box = panel.current;
    if (button === null || box === null) return;
    const rect = button.getBoundingClientRect();
    const height = box.offsetHeight;
    const width = box.offsetWidth;
    const below = window.innerHeight - rect.bottom;
    const top = below >= height + 8 || below >= rect.top ? rect.bottom + 6 : rect.top - height - 6;
    const rtl = getComputedStyle(button).direction === 'rtl';
    // From the window's left edge. A button in the window's start half opens it toward
    // the end, its start on the button's start (a project's card); else its end meets the
    // button's end (a server's line).
    const inStartHalf = rtl
      ? rect.right > window.innerWidth / 2
      : rect.left < window.innerWidth / 2;
    const left = inStartHalf === rtl ? rect.right - width : rect.left;
    setPlace({
      top: Math.max(8, Math.min(top, window.innerHeight - height - 8)),
      left: Math.max(8, Math.min(left, window.innerWidth - width - 8)),
    });
  }, [anchor, ready]);

  // A press elsewhere, a scroll of the page or a resize closes it; Escape too.
  useEffect(() => {
    const outside = (event: PointerEvent) => {
      const at = event.target as Node | null;
      if (anchor.current?.contains(at) || panel.current?.contains(at)) return;
      onClose(false);
    };
    const scrolled = (event: Event) => {
      if (event.target instanceof Node && panel.current?.contains(event.target)) return;
      onClose(false);
    };
    const resized = () => {
      onClose(false);
    };
    document.addEventListener('pointerdown', outside);
    window.addEventListener('scroll', scrolled, true);
    window.addEventListener('resize', resized);
    return () => {
      document.removeEventListener('pointerdown', outside);
      window.removeEventListener('scroll', scrolled, true);
      window.removeEventListener('resize', resized);
    };
  }, [anchor, onClose]);

  // The focus goes into the window, to its first control.
  useEffect(() => {
    panel.current?.querySelector<HTMLElement>('input, button')?.focus();
  }, [ready]);

  return (
    <div
      ref={panel}
      id={id}
      className={styles.panel}
      role="dialog"
      aria-labelledby={titleId}
      data-placed={place === null ? undefined : 'true'}
      style={place === null ? undefined : { top: place.top, left: place.left }}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.stopPropagation();
          onClose(true);
        }
      }}
    >
      <div className={styles.head}>
        {share.icon}
        <div className={styles.headText}>
          <h2 id={titleId} className={styles.title}>
            {share.words.title}
          </h2>
          <p className={styles.sub}>
            <bdi>{share.name}</bdi>
            {' · '}
            {share.detailLtr ? <span dir="ltr">{share.detail}</span> : share.detail}
          </p>
        </div>
      </div>
      <Friends view={view} share={share} />
      {share.url === null ? (
        <div className={styles.link}>
          <p className={styles.muted}>{share.words.noLauncherHint}</p>
        </div>
      ) : (
        <LinkPart url={share.url} words={share.words} />
      )}
    </div>
  );
}

/** Who can be invited: friends, those online first, then the groups. */
function Friends({ view, share }: { view: FriendsView | null; share: Shared }) {
  const t = common();
  const w = share.words;
  const [query, setQuery] = useState('');
  const [sent, setSent] = useState<ReadonlyMap<string, Sent>>(new Map());
  /** A send was refused: the account's email is not confirmed yet. */
  const [refusedEmail, setRefusedEmail] = useState(false);
  const friends = [...(view?.friends ?? [])].sort(
    (a, b) => Number(b.online) - Number(a.online) || a.nick.localeCompare(b.nick),
  );
  const heads = usePlayerHeads(friends.map((friend) => friend.nick));
  if (view === null) return <p className={styles.lead}>{t.loading}</p>;
  if (!view.signedIn) return <p className={styles.lead}>{w.signedOut}</p>;
  if (refusedEmail || view.problem === 'email_not_confirmed') {
    return (
      <ConfirmEmail
        text={strings.friends.emailNeeded}
        onConfirmed={() => {
          setRefusedEmail(false);
          setSent(new Map());
        }}
      />
    );
  }
  const groups = view.rooms.filter((room) => room.kind === 'group');
  if (friends.length === 0 && groups.length === 0) {
    return <p className={styles.lead}>{w.noFriends}</p>;
  }

  const send = (key: string, room: () => Promise<string>) => {
    const state = sent.get(key);
    if (state === 'sending' || state === 'sent') return;
    const mark = (next: Sent) => {
      setSent((now) => new Map(now).set(key, next));
    };
    mark('sending');
    const { body, send: sendTo } = share;
    room()
      .then(async (roomId) => {
        if (sendTo !== undefined) return sendTo(roomId);
        if (body === undefined) throw new Error('nothing to send');
        return ipc.friendsSend(roomId, typeof body === 'string' ? body : await body());
      })
      .then(() => {
        mark('sent');
      })
      .catch((e: unknown) => {
        mark('failed');
        if (emailNotConfirmed(e)) setRefusedEmail(true);
      });
  };

  const words = query.trim().toLowerCase();
  const shownFriends = friends.filter((f) => f.nick.toLowerCase().includes(words));
  const shownGroups = groups.filter((g) => g.name.toLowerCase().includes(words));
  return (
    <>
      <p className={styles.lead}>{w.lead}</p>
      {friends.length + groups.length >= SEARCH_FROM && (
        <label className={styles.find}>
          <Icon name="search" size={16} />
          <input
            type="search"
            value={query}
            placeholder={t.find}
            aria-label={t.find}
            maxLength={40}
            onChange={(event) => {
              setQuery(event.target.value);
            }}
          />
        </label>
      )}
      {shownFriends.length + shownGroups.length === 0 ? (
        <p className={styles.lead}>{t.nothing}</p>
      ) : (
        <ul className={styles.people} aria-label={t.who}>
          {shownFriends.map((friend) => (
            <FriendRow
              key={friend.id}
              friend={friend}
              heads={heads}
              words={share.words}
              state={sent.get(friend.id)}
              onSend={() => {
                send(friend.id, () => openDirect(view, friend.id));
              }}
            />
          ))}
          {shownGroups.map((room) => (
            <GroupRow
              key={room.id}
              room={room}
              words={share.words}
              state={sent.get(room.id)}
              onSend={() => {
                send(room.id, () => Promise.resolve(room.id));
              }}
            />
          ))}
        </ul>
      )}
    </>
  );
}

function FriendRow({
  friend,
  heads,
  words,
  state,
  onSend,
}: {
  friend: FriendPerson;
  heads: ReadonlyMap<string, string>;
  words: ShareWords;
  state: Sent | undefined;
  onSend: () => void;
}) {
  return (
    <li className={styles.person}>
      <PlayerHead nick={friend.nick} heads={heads} size={28} />
      <span className={styles.who}>
        <bdi className={styles.nick}>{friend.nick}</bdi>
        <Presence person={friend} />
      </span>
      <SendButton name={friend.nick} words={words} state={state} onSend={onSend} />
    </li>
  );
}

function GroupRow({
  room,
  words,
  state,
  onSend,
}: {
  room: ChatRoom;
  words: ShareWords;
  state: Sent | undefined;
  onSend: () => void;
}) {
  return (
    <li className={styles.person}>
      <span className={styles.groupTile} aria-hidden="true">
        <Icon name="users" size={16} />
      </span>
      <span className={styles.who}>
        <bdi className={styles.nick}>{room.name}</bdi>
        <span className={styles.muted}>{common().group({ count: room.members.length })}</span>
      </span>
      <SendButton name={room.name} words={words} state={state} onSend={onSend} />
    </li>
  );
}

/** «Invite», then «Sent» with a tick; «Try again» when it did not go. */
function SendButton({
  name,
  words,
  state,
  onSend,
}: {
  name: string;
  words: ShareWords;
  state: Sent | undefined;
  onSend: () => void;
}) {
  const t = common();
  if (state === 'sent') {
    return (
      <span className={styles.done} role="status">
        <Icon name="check" size={16} />
        {t.sent}
      </span>
    );
  }
  return (
    <span className={styles.send}>
      {state === 'failed' && (
        <span className={styles.failed} role="alert">
          {t.failed}
        </span>
      )}
      <Button
        size="small"
        variant="secondary"
        aria-label={words.inviteName({ name })}
        aria-disabled={state === 'sending' ? 'true' : undefined}
        aria-busy={state === 'sending' ? 'true' : undefined}
        onClick={onSend}
      >
        {state === 'failed' ? t.again : words.invite}
      </Button>
    </span>
  );
}

/** The page on the site, for friends without the launcher. */
export function LinkPart({ url, words }: { url: string; words: ShareWords }) {
  const t = common();
  const [copied, setCopied] = useState(false);
  const shown = url.replace(/^https:\/\//, '');
  return (
    <div className={styles.link}>
      <p className={styles.linkTitle}>{t.noLauncher}</p>
      <p className={styles.muted}>{words.noLauncherHint}</p>
      <div className={styles.linkLine}>
        <code dir="ltr" title={url}>
          {shown}
        </code>
        <Button
          size="small"
          variant="ghost"
          className={styles.copyLink}
          aria-label={t.copyLink}
          title={copied ? t.copied : t.copyLink}
          onClick={() => {
            void navigator.clipboard
              .writeText(url)
              .then(() => {
                setCopied(true);
                window.setTimeout(() => {
                  setCopied(false);
                }, 1500);
              })
              .catch(() => undefined);
          }}
        >
          <Icon name={copied ? 'check' : 'copy'} size={16} />
        </Button>
      </div>
      <p className={a11y.visuallyHidden} role="status">
        {copied ? t.copied : ''}
      </p>
    </div>
  );
}

/** The friends to send it to, inside another window (a shared file's last step). */
export function FriendsPart({ share }: { share: Shared }) {
  const view = useFriends();
  return <Friends view={view} share={share} />;
}
