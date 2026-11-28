import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import type { FriendPerson, FriendsView, WorldsRoom } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { asked } from '../worlds/askedWorlds';
import { openDirect } from './direct';
import styles from './Friends.module.css';
import type { GameForInvites } from './InviteCard';
import { inviteBody } from './invite';
import { PlayerHead, Presence } from './People';
import { useAction } from './useAction';
import { myRooms } from './worldAsks';
import { sameWorld, worldAskBody, worldOfPresence } from './worldInvite';
import { shownServerAddress } from '../../lib/serverAddress';

const t = strings.friends;
const n = strings.worlds.friendsNow;
/** Friends shown at most; the Friends tab has them all. */
const MAX_SHOWN = 5;

/** In a world first, then in a game, then the rest; by nick within each. */
function rank(person: FriendPerson): number {
  if (person.playing === null) return 2;
  return worldOfPresence(person.playing) === null ? 1 : 0;
}

/**
 * The conversation pane with no chat chosen (variant 1 of the friends board): the
 * friends online now, each a press from a chat, their world (open it when it is the
 * player's, else ask for an invite) or the player's server; then the first friend
 * request with Accept and Decline.
 */
export function NowOnline({
  view,
  heads,
  game,
  onOpen,
  onOpenWorld,
  onRequests,
}: {
  view: FriendsView;
  heads: ReadonlyMap<string, string>;
  game: GameForInvites;
  onOpen: (room: string) => void;
  onOpenWorld: (room: string) => void;
  onRequests: () => void;
}) {
  const action = useAction();
  const answer = useAction();
  const [rooms, setRooms] = useState<WorldsRoom[]>([]);
  // A request or invite sent shows at once; `asked` keeps requests while the launcher runs.
  const [sent, setSent] = useState<ReadonlySet<string>>(new Set());
  const onlineId = useId();
  const requestId = useId();
  useEffect(() => {
    let live = true;
    myRooms()
      .then((list) => {
        if (live) setRooms(list);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  const online = view.friends
    .filter((person) => person.online)
    .sort((a, b) => rank(a) - rank(b) || a.nick.localeCompare(b.nick));
  const shown = online.slice(0, MAX_SHOWN);
  const busy = action.pending || undefined;
  const first = view.incoming[0];
  const mark = (key: string) => {
    setSent((current) => new Set(current).add(key));
  };
  const chat = (person: FriendPerson) => {
    if (action.pending) return;
    void action
      .run(() => openDirect(view, person.id))
      .then((room) => {
        if (room !== null) onOpen(room);
      });
  };

  return (
    <div className={styles.home}>
      <section className={styles.group} aria-labelledby={onlineId}>
        <div className={styles.groupHead}>
          <span className={styles.headTip}>
            <h3 id={onlineId} className={styles.subtitle}>
              {t.nowOnline}
            </h3>
            <HelpTip label={t.nowOnline}>{t.chooseChat}</HelpTip>
          </span>
        </div>
        {action.error !== null && (
          <p className={styles.error} role="alert">
            {action.error}
          </p>
        )}
        {shown.length === 0 ? (
          <p className={styles.muted}>{t.nobodyOnline}</p>
        ) : (
          <ul className={styles.nowList}>
            {shown.map((person) => {
              const world = person.playing === null ? null : worldOfPresence(person.playing);
              const mine = world === null ? undefined : rooms.find((r) => sameWorld(r.name, world));
              const key = `${person.id}/${world ?? ''}`;
              const invite = game.invite;
              return (
                <li key={person.id} className={styles.nowCard}>
                  <div className={styles.nowWho}>
                    <PlayerHead nick={person.nick} heads={heads} size={36} />
                    <span className={styles.who}>
                      <bdi className={styles.nick}>{person.nick}</bdi>
                      <Presence person={person} />
                    </span>
                    <Button
                      size="small"
                      className={styles.square}
                      aria-label={n.messageNamed({ nick: person.nick })}
                      title={t.message}
                      aria-disabled={busy}
                      onClick={() => {
                        chat(person);
                      }}
                    >
                      <Icon name="chat" size={18} />
                    </Button>
                  </div>
                  {world !== null ? (
                    <div className={styles.nowPlace}>
                      <Icon name="worlds" size={18} />
                      <bdi className={styles.nowPlaceName}>{world}</bdi>
                      {mine !== undefined ? (
                        <Button
                          size="small"
                          variant="primary"
                          aria-label={n.openNamed({ name: isolate(mine.name) })}
                          onClick={() => {
                            onOpenWorld(mine.id);
                          }}
                        >
                          {n.open}
                        </Button>
                      ) : asked.has(key) || sent.has(key) ? (
                        <span className={styles.done} role="status">
                          <Icon name="check" size={16} />
                          {n.asked}
                        </span>
                      ) : (
                        <Button
                          size="small"
                          aria-label={n.askNamed({ nick: person.nick, name: isolate(world) })}
                          aria-disabled={busy}
                          onClick={() => {
                            if (action.pending) return;
                            void action
                              .run(async () => {
                                const room = await openDirect(view, person.id);
                                await ipc.friendsSend(room, worldAskBody(world));
                                return true;
                              })
                              .then((done) => {
                                if (done === null) return;
                                asked.add(key);
                                mark(key);
                              });
                          }}
                        >
                          {n.ask}
                        </Button>
                      )}
                    </div>
                  ) : (
                    invite !== null && (
                      <div className={styles.nowPlace}>
                        <Icon name="server" size={18} />
                        <bdi className={styles.nowPlaceName} dir="ltr">
                          {shownServerAddress(invite.server)}
                        </bdi>
                        {sent.has(`${person.id}/server`) ? (
                          <span className={styles.done} role="status">
                            <Icon name="check" size={16} />
                            {t.inviteSent({ nick: person.nick })}
                          </span>
                        ) : (
                          <Button
                            size="small"
                            aria-disabled={busy}
                            onClick={() => {
                              if (action.pending) return;
                              void action
                                .run(async () => {
                                  const room = await openDirect(view, person.id);
                                  await ipc.friendsSend(room, inviteBody(invite));
                                  return true;
                                })
                                .then((done) => {
                                  if (done !== null) mark(`${person.id}/server`);
                                });
                            }}
                          >
                            {t.inviteFriend}
                          </Button>
                        )}
                      </div>
                    )
                  )}
                </li>
              );
            })}
          </ul>
        )}
        {online.length > shown.length && (
          <p className={styles.muted}>{t.moreOnline({ count: online.length - shown.length })}</p>
        )}
      </section>
      {first !== undefined && (
        <section className={styles.group} aria-labelledby={requestId}>
          <h3 id={requestId} className={styles.subtitle}>
            {t.tabCount({ label: t.tabs.requests, count: view.incoming.length })}
          </h3>
          {answer.error !== null && (
            <p className={styles.error} role="alert">
              {answer.error}
            </p>
          )}
          <div className={styles.nowCard}>
            <div className={styles.nowWho}>
              <PlayerHead nick={first.nick} heads={heads} size={36} />
              <span className={styles.who}>
                <bdi className={styles.nick}>{first.nick}</bdi>
                <span className={styles.hint}>{t.wantsToBeFriends}</span>
              </span>
            </div>
            <div className={styles.actions}>
              {(['accept', 'decline'] as const).map((what) => (
                <Button
                  key={what}
                  size="small"
                  variant={what === 'accept' ? 'primary' : 'secondary'}
                  aria-label={`${t[what]}: ${first.nick}`}
                  aria-disabled={answer.pending || undefined}
                  onClick={() => {
                    if (!answer.pending) void answer.run(() => ipc.friendsAct(what, first.id));
                  }}
                >
                  {t[what]}
                </Button>
              ))}
            </div>
          </div>
          <button type="button" className={styles.link} onClick={onRequests}>
            {t.allRequests({ count: view.incoming.length })}
          </button>
        </section>
      )}
    </div>
  );
}
