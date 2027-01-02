import { ErrorLine } from '../../components/ErrorLine';
import { useId, useRef, useState } from 'react';
import { NickBadges } from '../achievements/NickBadges';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import forms from '../../components/forms.module.css';
import type { FriendAction, FriendPerson, FriendsView, SettingsView } from '../../lib/contracts';
import { ipc, skinsProblem } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { Confirm } from '../../components/Confirm';
import { AddFriend } from './AddFriend';
import { useRowFocus } from './focus';
import { openDirect } from './direct';
import styles from './Friends.module.css';
import type { GameForInvites } from './InviteCard';
import { inviteBody } from './invite';
import { PlayerHead, Presence } from './People';
import { matches } from './search';
import { Search } from './Side';
import { useAction } from './useAction';
import { MyNick } from './Welcome';
import { joinCall } from '../voice/useVoice';
import { shownServerAddress } from '../../lib/serverAddress';

const t = strings.friends;
const tv = strings.voice;

/** Remove or Block asked of a friend, and the button that asked. */
interface Question {
  action: 'block' | 'remove';
  person: FriendPerson;
  by: HTMLElement | null;
}

/**
 * The Friends tab: beside a search, each friend (online first) with Message and a ⋯
 * menu of Invite (while the game is on a server), Report skin, Remove and Block after a question,
 * and the blocked list; in the wide pane, add by nick, the player's own nick and the chat settings.
 */
export function FriendsTab({
  view,
  settings,
  game,
  heads,
  addFocus,
  onAddFocused,
  onOpen,
}: {
  view: FriendsView;
  settings: SettingsView;
  game: GameForInvites;
  heads: ReadonlyMap<string, string>;
  /** The sheet's Add a friend asks the nick field for the focus. */
  addFocus: boolean;
  onAddFocused: () => void;
  onOpen: (room: string) => void;
}) {
  const [query, setQuery] = useState('');
  const [notice, setNotice] = useState<string | null>(null);
  // A skin report's trouble, in the Skins screen's words.
  const [reportTrouble, setReportTrouble] = useState<string | null>(null);
  // The question asked, and the button that asked it: the focus goes back to it.
  const [confirming, setConfirming] = useState<Question | null>(null);
  const action = useAction();
  const preferences = useAction();
  const blockedId = useId();
  const friendList = useRef<HTMLUListElement>(null);
  const blockedList = useRef<HTMLUListElement>(null);
  const friendFocus = useRowFocus(friendList, view.friends);
  const blockedFocus = useRowFocus(blockedList, view.blocked);

  const ask = (what: 'block' | 'remove', person: FriendPerson) => {
    if (action.pending) return;
    const by = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setConfirming({ action: what, person, by });
  };
  /** Closes this question, if it is still the one asked. */
  const closeQuestion = (question: Question) => {
    setConfirming((current) => (current === question ? null : current));
    if (question.by?.isConnected === true) question.by.focus();
  };
  const act = async (what: FriendAction, person: FriendPerson) => {
    setNotice(null);
    setReportTrouble(null);
    await action.run(() => ipc.friendsAct(what, person.id));
  };
  // A press while another action runs is ignored; the button keeps the focus.
  const busy = action.pending || undefined;
  /** Reports the skin the friend is seen in: three players' reports hide it until a
   * moderator decides, the first has it checked again. */
  const reportSkin = (person: FriendPerson) => {
    if (action.pending) return;
    setNotice(null);
    setReportTrouble(null);
    ipc.skinsReport('skin', person.nick).then(
      () => {
        setNotice(t.reportSkinSent({ nick: person.nick }));
      },
      (error: unknown) => {
        const problem = skinsProblem(error);
        setReportTrouble(
          problem === 'gone'
            ? t.reportSkinNone({ nick: person.nick })
            : strings.accounts.skins.problems[problem],
        );
      },
    );
  };
  /** Invite (while the game is on a server), Report skin, Remove and Block, in a friend's ⋯
   * menu. */
  const menu = (person: FriendPerson): MenuItem[] => {
    const entries: MenuItem[] = [];
    // A call opens its chat: the strip and what goes wrong show there.
    if (person.online && view.sanction === null) {
      entries.push({
        kind: 'item',
        key: 'call',
        label: tv.call,
        hint: tv.callHint,
        onSelect: () => {
          if (action.pending) return;
          setNotice(null);
          void action
            .run(() => openDirect(view, person.id))
            .then((room) => {
              if (room === null) return;
              onOpen(room);
              void joinCall(room);
            });
        },
      });
    }
    const invite = game.invite;
    if (invite !== null) {
      entries.push({
        kind: 'item',
        key: 'invite',
        label: t.inviteToServer({ server: shownServerAddress(invite.server) }),
        onSelect: () => {
          if (action.pending) return;
          setNotice(null);
          void action
            .run(async () => {
              const room = await openDirect(view, person.id);
              await ipc.friendsSend(room, inviteBody(invite));
            })
            .then((sent) => {
              if (sent !== null) setNotice(t.inviteSent({ nick: person.nick }));
            });
        },
      });
    }
    entries.push(
      {
        kind: 'item',
        key: 'report-skin',
        label: t.reportSkin,
        hint: t.reportSkinHint,
        onSelect: () => {
          reportSkin(person);
        },
      },
      {
        kind: 'item',
        key: 'remove',
        label: t.removeFriend,
        onSelect: () => {
          ask('remove', person);
        },
      },
      {
        kind: 'item',
        key: 'block',
        label: t.block,
        danger: true,
        onSelect: () => {
          ask('block', person);
        },
      },
    );
    return entries;
  };

  const shown = view.friends
    .filter((person) => matches(person.nick, query))
    .sort((a, b) => Number(b.online) - Number(a.online));

  return (
    <div className={styles.split}>
      <div className={styles.side}>
        <Search value={query} onChange={setQuery} />
        {notice !== null && (
          <p className={styles.success} role="status">
            {notice}
          </p>
        )}
        {action.error !== null && <ErrorLine className={styles.error}>{action.error}</ErrorLine>}
        {reportTrouble !== null && <ErrorLine className={styles.error}>{reportTrouble}</ErrorLine>}
        {view.friends.length === 0 ? (
          <p className={styles.muted}>{t.noFriends}</p>
        ) : shown.length === 0 ? (
          <p className={styles.muted}>{t.nothingFound}</p>
        ) : (
          <ul className={styles.people} ref={friendList} {...friendFocus}>
            {shown.map((person) => (
              <li key={person.id} className={styles.personItem}>
                <div className={styles.person}>
                  <PlayerHead nick={person.nick} heads={heads} />
                  <span className={styles.who}>
                    <span className={styles.nick}>
                      {person.nick}
                      <NickBadges badges={person.badges} />
                    </span>
                    <Presence person={person} />
                  </span>
                  <span className={styles.actions}>
                    <button
                      type="button"
                      className={styles.iconButton}
                      aria-label={t.message}
                      title={t.message}
                      aria-disabled={busy}
                      onClick={() => {
                        if (action.pending) return;
                        void action
                          .run(() => openDirect(view, person.id))
                          .then((room) => {
                            if (room !== null) onOpen(room);
                          });
                      }}
                    >
                      <Icon name="chat" size={18} />
                    </button>
                    <MoreMenu
                      label={t.friendActions({ nick: person.nick })}
                      ariaLabel={t.friendActions({ nick: person.nick })}
                      icon={<Icon name="more" size={18} />}
                      caret={false}
                      current={false}
                      buttonClassName={styles.iconButton}
                      entries={menu(person)}
                    />
                  </span>
                </div>
                {confirming !== null && confirming.person.id === person.id && (
                  <Confirm
                    // Another question is a new one: it takes the focus and is read out.
                    key={confirming.action}
                    label={person.nick}
                    text={
                      confirming.action === 'block'
                        ? t.confirmBlock({ nick: person.nick })
                        : t.confirmRemove({ nick: person.nick })
                    }
                    action={confirming.action === 'block' ? t.block : t.remove}
                    cancel={t.cancel}
                    pending={action.pending}
                    onYes={() => {
                      void act(confirming.action, person).then(() => {
                        closeQuestion(confirming);
                      });
                    }}
                    onNo={() => {
                      closeQuestion(confirming);
                    }}
                  />
                )}
              </li>
            ))}
          </ul>
        )}
        {view.blocked.length > 0 && (
          <section className={styles.group} aria-labelledby={blockedId}>
            <h3 id={blockedId} className={styles.subtitle}>
              {t.blocked}
            </h3>
            <p className={styles.muted}>{t.blockedHint}</p>
            <ul className={styles.people} ref={blockedList} {...blockedFocus}>
              {view.blocked.map((person) => (
                <li key={person.id} className={styles.person}>
                  <PlayerHead nick={person.nick} heads={heads} />
                  <span className={styles.who}>
                    <span className={styles.nick}>{person.nick}</span>
                  </span>
                  <span className={styles.actions}>
                    <Button
                      size="small"
                      variant="ghost"
                      aria-disabled={busy}
                      onClick={() => {
                        if (!action.pending) void act('unblock', person);
                      }}
                    >
                      {t.unblock}
                    </Button>
                  </span>
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
      <div className={styles.pane}>
        <AddFriend focusNow={addFocus} onFocused={onAddFocused} />
        {view.me !== null && <MyNick nick={view.me.nick} />}
        <fieldset className={styles.preferences}>
          <legend className={styles.subtitle}>{t.preferences}</legend>
          <label className={forms.choice}>
            <input
              type="checkbox"
              checked={view.visible}
              onChange={(event) => {
                const visible = event.target.checked;
                void preferences.run(() => ipc.friendsSetVisible(visible));
              }}
            />
            {t.showOnline}
          </label>
          <div className={styles.prefGroup}>
            <label className={forms.choice}>
              <input
                type="checkbox"
                checked={settings.friendsShareServer}
                disabled={!settings.writable}
                onChange={(event) => {
                  const on = event.target.checked;
                  void preferences.run(() => ipc.setAppSettings({ friendsShareServer: on }));
                }}
              />
              {t.presence.shareServer}
            </label>
            <p className={styles.prefHint}>{t.presence.shareServerHint}</p>
          </div>
          <label className={forms.choice}>
            <input
              type="checkbox"
              checked={settings.chatSound}
              disabled={!settings.writable}
              onChange={(event) => {
                const on = event.target.checked;
                void preferences.run(() => ipc.setAppSettings({ chatSound: on }));
              }}
            />
            {t.chatSound}
          </label>
          <label className={forms.choice}>
            <input
              type="checkbox"
              checked={settings.chatNotifications}
              disabled={!settings.writable}
              onChange={(event) => {
                const on = event.target.checked;
                void preferences.run(() => ipc.setAppSettings({ chatNotifications: on }));
              }}
            />
            {t.chatNotifications}
          </label>
          {preferences.error !== null && (
            <ErrorLine className={styles.error}>{preferences.error}</ErrorLine>
          )}
        </fieldset>
      </div>
    </div>
  );
}
