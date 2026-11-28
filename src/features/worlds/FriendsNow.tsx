import { useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import type { FriendPerson, WorldsRoom } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { PlayerHead, Presence } from '../friends/People';
import { showChat } from '../friends/showChat';
import { useAction } from '../friends/useAction';
import { useFriends } from '../friends/useFriends';
import { sameWorld, worldAskBody, worldOfPresence } from '../friends/worldInvite';
import { isolate } from '../mods/helpers';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import styles from './Worlds.module.css';
import { asked } from './askedWorlds';

/** Friends shown at most; the friends sheet has them all. */
const MAX_SHOWN = 6;

/** In a world first, then in a game, then the rest; by nick within each. */
function rank(person: FriendPerson): number {
  if (person.playing === null) return 2;
  return worldOfPresence(person.playing) === null ? 1 : 0;
}

interface Props {
  /** The player's rooms: a friend in one of them is a press away from it. */
  rooms: WorldsRoom[];
  onOpen: (room: string) => void;
}

/**
 * The friends with the launcher open now (variant 3 of the Worlds board): who plays
 * in which world, a chat with each one press away, and for a friend in a world, that
 * world when it is one of the player's rooms, else a request for an invite to it.
 * Nothing while none is.
 */
export function FriendsNow({ rooms, onOpen }: Props) {
  const t = strings.worlds.friendsNow;
  const view = useFriends();
  const action = useAction();
  // A request sent shows at once; `asked` keeps it while the launcher runs.
  const [, setSent] = useState(0);
  const online =
    view?.signedIn === true
      ? view.friends
          .filter((person) => person.online)
          .sort((a, b) => rank(a) - rank(b) || a.nick.localeCompare(b.nick))
          .slice(0, MAX_SHOWN)
      : [];
  const heads = usePlayerHeads(online.map((person) => person.nick));
  if (online.length === 0) return null;
  return (
    <Panel title={t.title} level={3} count={online.length}>
      {action.error !== null && <Notice tone="danger">{action.error}</Notice>}
      <ul className={styles.friendsNow}>
        {online.map((person) => {
          const world = person.playing === null ? null : worldOfPresence(person.playing);
          const mine = world === null ? undefined : rooms.find((r) => sameWorld(r.name, world));
          const key = `${person.id}/${world ?? ''}`;
          return (
            <li key={person.id} className={styles.friendCard}>
              <PlayerHead nick={person.nick} heads={heads} size={40} />
              <span className={styles.friendText}>
                <bdi className={styles.friendNick}>{person.nick}</bdi>
                <Presence person={person} />
              </span>
              <Button
                size="small"
                aria-label={t.messageNamed({ nick: person.nick })}
                title={strings.friends.message}
                aria-disabled={action.pending || undefined}
                onClick={() => {
                  if (action.pending) return;
                  void action
                    .run(() => ipc.friendsOpenDirect(person.id))
                    .then((room) => {
                      if (room !== null) showChat(room);
                    });
                }}
              >
                <Icon name="chat" size={18} />
              </Button>
              {world !== null && (
                <div className={styles.friendWorld}>
                  {mine !== undefined ? (
                    <Button
                      size="small"
                      variant="ghost"
                      aria-label={t.openNamed({ name: isolate(mine.name) })}
                      onClick={() => {
                        onOpen(mine.id);
                      }}
                    >
                      <Icon name="worlds" size={16} />
                      {t.open}
                    </Button>
                  ) : asked.has(key) ? (
                    <span className={styles.friendAsked} role="status">
                      <Icon name="check" size={16} />
                      {t.asked}
                    </span>
                  ) : (
                    <Button
                      size="small"
                      aria-label={t.askNamed({ nick: person.nick, name: isolate(world) })}
                      aria-disabled={action.pending || undefined}
                      onClick={() => {
                        if (action.pending) return;
                        void action
                          .run(async () => {
                            const chat = await ipc.friendsOpenDirect(person.id);
                            await ipc.friendsSend(chat, worldAskBody(world));
                            return true;
                          })
                          .then((done) => {
                            if (done === null) return;
                            asked.add(key);
                            setSent((n) => n + 1);
                          });
                      }}
                    >
                      <Icon name="send" size={16} />
                      {t.ask}
                    </Button>
                  )}
                </div>
              )}
            </li>
          );
        })}
      </ul>
    </Panel>
  );
}
