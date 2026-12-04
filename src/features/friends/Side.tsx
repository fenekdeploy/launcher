import { useId } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import forms from '../../components/forms.module.css';
import type { FriendPerson, FriendsView } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { openDirect } from './direct';
import styles from './Friends.module.css';
import { PlayerHead, Presence } from './People';
import { matches } from './search';
import { useAction } from './useAction';
import { friendStatus, presenceText } from './useFriends';

const t = strings.friends;
const n = strings.worlds.friendsNow;
/** Faces in the row of friends online; the conversation pane has them all. */
const MAX_FACES = 5;

/** The search over the open tab's list. */
export function Search({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  return (
    <div className={styles.search}>
      <Icon name="search" size={16} />
      <input
        type="search"
        className={forms.input}
        aria-label={t.search}
        placeholder={t.search}
        value={value}
        maxLength={64}
        autoComplete="off"
        spellCheck={false}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
    </div>
  );
}

/** A chat with a friend, opened from a row outside the chat list. */
function useOpenChat(view: FriendsView, onOpen: (room: string) => void) {
  const action = useAction();
  const open = (person: FriendPerson) => {
    if (action.pending) return;
    void action
      .run(() => openDirect(view, person.id))
      .then((room) => {
        if (room !== null) onOpen(room);
      });
  };
  return { action, open };
}

/** The faces of friends online now, each a press from a chat with them. */
export function OnlineFaces({
  view,
  heads,
  onOpen,
}: {
  view: FriendsView;
  heads: ReadonlyMap<string, string>;
  onOpen: (room: string) => void;
}) {
  const { action, open } = useOpenChat(view, onOpen);
  const labelId = useId();
  const online = view.friends
    .filter((person) => person.online)
    .sort(
      (a, b) =>
        Number(a.playing === null) - Number(b.playing === null) || a.nick.localeCompare(b.nick),
    );
  if (online.length === 0) return null;
  return (
    <div className={styles.faces}>
      <h3 id={labelId} className={styles.listLabel}>
        {t.onlineCount({ count: online.length })}
      </h3>
      <ul className={styles.faceRow} aria-labelledby={labelId}>
        {online.slice(0, MAX_FACES).map((person) => {
          const status = friendStatus(person);
          const info = presenceText(person);
          return (
            <li key={person.id}>
              <button
                type="button"
                className={styles.face}
                aria-label={n.messageNamed({ nick: person.nick })}
                title={`${person.nick}: ${info}`}
                aria-disabled={action.pending || undefined}
                onClick={() => {
                  open(person);
                }}
              >
                <span className={styles.faceHead}>
                  <PlayerHead nick={person.nick} heads={heads} size={36} />
                  <span className={styles.faceDot} data-status={status} aria-hidden="true" />
                </span>
                <bdi className={styles.faceNick}>{person.nick}</bdi>
              </button>
            </li>
          );
        })}
      </ul>
      {action.error !== null && (
        <p className={styles.error} role="alert">
          {action.error}
        </p>
      )}
    </div>
  );
}

/** Friends with no chat of two yet, each with Message. */
export function QuietFriends({
  view,
  heads,
  query,
  onOpen,
}: {
  view: FriendsView;
  heads: ReadonlyMap<string, string>;
  query: string;
  onOpen: (room: string) => void;
}) {
  const { action, open } = useOpenChat(view, onOpen);
  const labelId = useId();
  const talked = new Set(
    view.rooms
      .filter((room) => room.kind === 'direct')
      .flatMap((room) => room.members.map((member) => member.id)),
  );
  const quiet = view.friends.filter(
    (person) => !talked.has(person.id) && matches(person.nick, query),
  );
  if (quiet.length === 0) return null;
  return (
    <section aria-labelledby={labelId}>
      <h3 id={labelId} className={styles.listLabel}>
        {t.noChatYet}
      </h3>
      <ul className={styles.people}>
        {quiet.map((person) => (
          <li key={person.id} className={styles.person}>
            <PlayerHead nick={person.nick} heads={heads} />
            <span className={styles.who}>
              <bdi className={styles.nick}>{person.nick}</bdi>
              <Presence person={person} />
            </span>
            <Button
              size="small"
              variant="ghost"
              aria-label={n.messageNamed({ nick: person.nick })}
              aria-disabled={action.pending || undefined}
              onClick={() => {
                open(person);
              }}
            >
              {t.message}
            </Button>
          </li>
        ))}
      </ul>
      {action.error !== null && (
        <p className={styles.error} role="alert">
          {action.error}
        </p>
      )}
    </section>
  );
}
