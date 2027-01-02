import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useState } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { FriendPerson, WorldsRoom } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { markStep } from '../../lib/onboarding';
import { isolate, strings } from '../../lib/strings';
import { PlayerHead } from '../friends/People';
import { showChat, showFriends } from '../friends/showChat';
import { useAction } from '../friends/useAction';
import { known, look, mayLookByItself, type Looked } from '../friends/inviteLooks';
import { worldAskBody } from '../friends/worldInvite';
import { asked } from '../worlds/askedWorlds';
import { worldsErrorText } from '../worlds/useWorlds';
import { PersonalFrame } from './PersonalFrame';
import { plain } from './plain';
import styles from './Personal.module.css';
import { relativeTime } from './when';
import { gameVersionName } from '../../lib/format';

const t = strings.feed.friends;
function since(seconds: number): string {
  return seconds > 0 ? relativeTime(new Date(seconds * 1000).toISOString()) : '';
}

interface Common {
  heads: ReadonlyMap<string, string>;
  /** The ⋯ menu: friends off in the feed. */
  menu: readonly MenuItem[];
}

function Problem({ text }: { text: string | null }) {
  return text === null ? null : <ErrorLine className={styles.problem}>{text}</ErrorLine>;
}

/**
 * A friend's invite to a world, from the chat (pinned first while unanswered): what
 * the world is once known, Join and Later. Gone once taken, put off, refused by the
 * service (expired, used up) or for a world the player is in already.
 */
export function InviteCard({
  heads,
  menu,
  nick,
  code,
  at,
  rooms,
  onOpenWorld,
  onDone,
}: Common & {
  nick: string;
  code: string;
  /** When it was sent, Unix seconds. */
  at: number;
  /** The rooms the player is in. */
  rooms: readonly WorldsRoom[];
  onOpenWorld: (room: string) => void;
  /** Taken, put off or no longer good: the card goes. */
  onDone: () => void;
}) {
  const [result, setResult] = useState<Looked | null>(() => known(code));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (result !== null || !mayLookByItself()) return;
    let on = true;
    void look(code).then((next) => {
      if (on) setResult(next);
    });
    return () => {
      on = false;
    };
  }, [code, result]);

  const preview = result !== null && 'preview' in result ? result.preview : null;
  const gone =
    (result !== null && 'refused' in result) ||
    (preview !== null && rooms.some((room) => room.id === preview.room));
  useEffect(() => {
    if (gone) onDone();
  }, [gone, onDone]);
  if (gone) return null;

  const join = () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    ipc
      .worldsRedeem(code)
      .then((room) => {
        markStep('world');
        onDone();
        onOpenWorld(room.id);
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
      })
      .finally(() => {
        setBusy(false);
      });
  };

  const f = strings.friends;
  const facts =
    preview === null
      ? ''
      : preview.mods === null
        ? f.worldFacts({
            name: plain(preview.name),
            version: gameVersionName(preview.minecraft),
          })
        : f.worldFactsMods({
            name: plain(preview.name),
            version: gameVersionName(preview.minecraft),
            mods: preview.mods,
          });
  return (
    <PersonalFrame
      when={since(at)}
      menu={menu}
      picture={<PlayerHead nick={nick} heads={heads} size={40} />}
      title={t.inviteTitle({ nick: isolate(nick) })}
      line={
        <>
          <span dir="auto">{facts}</span>
          {preview?.hosting === true && ` · ${f.worldOpen}`}
        </>
      }
    >
      <Problem text={error} />
      <div className={styles.actions}>
        <Button
          variant="primary"
          aria-disabled={busy || undefined}
          aria-busy={busy || undefined}
          onClick={join}
        >
          <Icon name="worlds" size={18} /> {t.join}
        </Button>
        <Button variant="ghost" disabled={busy} onClick={onDone}>
          {t.later}
        </Button>
      </div>
    </PersonalFrame>
  );
}

/** A world of the player's rooms someone else opened: who hosts it, how many play, Join. */
export function OpenWorldCard({
  heads,
  menu,
  room,
  onOpenWorld,
}: Common & { room: WorldsRoom; onOpenWorld: (room: string) => void }) {
  return (
    <PersonalFrame
      when=""
      menu={menu}
      picture={<PlayerHead nick={room.ownerNick} heads={heads} size={40} />}
      title={t.openTitle({ name: plain(room.name) })}
      line={t.openLine({
        owner: isolate(room.ownerNick),
        online: Math.max(0, room.online),
        max: Math.max(0, room.maxPlayers),
      })}
    >
      <div className={styles.actions}>
        <Button
          variant="primary"
          onClick={() => {
            onOpenWorld(room.id);
          }}
        >
          <Icon name="worlds" size={18} /> {t.join}
        </Button>
      </div>
    </PersonalFrame>
  );
}

/** A friend in a world the player is not in: a request for an invite, once. */
export function InWorldCard({
  heads,
  menu,
  person,
  world,
}: Common & { person: FriendPerson; world: string }) {
  const action = useAction();
  const key = `${person.id}/${world}`;
  const [sent, setSent] = useState(() => asked.has(key));
  const ask = () => {
    if (action.pending || sent) return;
    void action
      .run(async () => {
        const chat = await ipc.friendsOpenDirect(person.id);
        await ipc.friendsSend(chat, worldAskBody(world));
        return true;
      })
      .then((done) => {
        if (done === null) return;
        asked.add(key);
        setSent(true);
      });
  };
  return (
    <PersonalFrame
      when=""
      menu={menu}
      picture={<PlayerHead nick={person.nick} heads={heads} size={40} />}
      title={t.inWorldTitle({ nick: isolate(person.nick), name: plain(world) })}
      line={t.inWorldLine}
    >
      <Problem text={action.error} />
      <div className={styles.actions}>
        {sent ? (
          <span className={styles.note} role="status">
            <Icon name="check" size={16} /> {t.asked}
          </span>
        ) : (
          <Button aria-disabled={action.pending || undefined} onClick={ask}>
            <Icon name="send" size={18} /> {t.ask}
          </Button>
        )}
      </div>
    </PersonalFrame>
  );
}

/** Someone asks to be the player's friend: Accept or Decline. */
export function RequestCard({ heads, menu, person }: Common & { person: FriendPerson }) {
  const action = useAction();
  const act = (what: 'accept' | 'decline') => {
    if (!action.pending) void action.run(() => ipc.friendsAct(what, person.id));
  };
  return (
    <PersonalFrame
      when={since(person.at)}
      menu={menu}
      picture={<PlayerHead nick={person.nick} heads={heads} size={40} />}
      title={t.requestTitle({ nick: isolate(person.nick) })}
      line=""
    >
      <Problem text={action.error} />
      <div className={styles.actions}>
        <Button
          variant="primary"
          aria-disabled={action.pending || undefined}
          onClick={() => {
            act('accept');
          }}
        >
          {t.accept}
        </Button>
        <Button
          aria-disabled={action.pending || undefined}
          onClick={() => {
            act('decline');
          }}
        >
          {t.decline}
        </Button>
      </div>
    </PersonalFrame>
  );
}

/** Without a launcher account: sign in to see friends here, or never this card again. */
export function SignInCard({ onSignIn, onClose }: { onSignIn: () => void; onClose: () => void }) {
  return (
    <PersonalFrame
      when=""
      menu={[]}
      picture={
        <span className={styles.badge} aria-hidden="true">
          <Icon name="friends" size={22} />
        </span>
      }
      title={t.signInTitle}
      line={null}
    >
      <div className={styles.actions}>
        <Button variant="primary" onClick={onSignIn}>
          {t.signIn}
        </Button>
        <Button variant="ghost" onClick={onClose}>
          {t.dontShow}
        </Button>
      </div>
    </PersonalFrame>
  );
}

/**
 * A friend playing a game (shown after two minutes of it): what, for how long, and a
 * message. One that stopped while it showed stays grey until the next fresh look.
 */
export function PlayingCard({
  heads,
  menu,
  person,
  game,
  minutes,
  stopped,
}: Common & {
  person: Pick<FriendPerson, 'id' | 'nick'>;
  game: string;
  /** Minutes in the game, when the launcher saw it start; null when it did not. */
  minutes: number | null;
  stopped: boolean;
}) {
  const action = useAction();
  const write = () => {
    if (action.pending) return;
    void action
      .run(() => ipc.friendsOpenDirect(person.id))
      .then((room) => {
        if (room !== null) showChat(room);
      });
  };
  return (
    <div className={stopped ? styles.stopped : undefined}>
      <PersonalFrame
        when=""
        menu={menu}
        picture={<PlayerHead nick={person.nick} heads={heads} size={40} />}
        title={t.playingTitle({ nick: isolate(person.nick), game: plain(game) })}
        line={stopped ? t.stopped : minutes === null ? t.playingNow : t.playingFor({ minutes })}
      >
        <Problem text={action.error} />
        <div className={styles.actions}>
          <Button aria-disabled={action.pending || undefined} onClick={write}>
            <Icon name="chat" size={18} /> {t.message}
          </Button>
        </div>
      </PersonalFrame>
    </div>
  );
}

/** The friends in a game past the first cards, as one: their nicks and the friends sheet. */
export function MoreFriendsCard({
  heads,
  menu,
  nicks,
}: Common & {
  nicks: readonly string[];
}) {
  return (
    <PersonalFrame
      when=""
      menu={menu}
      picture={
        <span className={styles.heads}>
          {nicks.slice(0, 3).map((nick) => (
            <PlayerHead key={nick} nick={nick} heads={heads} size={28} />
          ))}
        </span>
      }
      title={t.moreTitle({ count: nicks.length })}
      line={nicks
        .slice(0, 6)
        .map((nick) => isolate(nick))
        .join(', ')}
    >
      <div className={styles.actions}>
        <Button onClick={showFriends}>
          <Icon name="friends" size={18} /> {t.moreOpen}
        </Button>
      </div>
    </PersonalFrame>
  );
}
