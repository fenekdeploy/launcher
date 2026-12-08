import { type ReactNode, useId, useRef, useState } from 'react';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Field } from '../../components/Field';
import forms from '../../components/forms.module.css';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Switch } from '../../components/Switch';
import type {
  InstanceSummary,
  LoaderKind,
  McActProblem,
  McFriend,
  McFriendsAction,
  McFriendsView,
  McPerson,
  McStatus,
} from '../../lib/contracts';
import { ipc, mcActProblem } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import { agoTime } from './chatTime';
import { useRowFocus } from './focus';
import styles from './Friends.module.css';
import { PlayerHead } from './People';
import { Search } from './Side';
import { Spinner } from './Spinner';
import { newestWithGameFriends } from './mcPlay';
import { keepMcFriendsView, useMcFriends } from './useMcFriends';

const t = strings.friends;
/** A Minecraft name: 1 to 16 letters, digits or `_` (the core checks it too). */
const NAME = /^[A-Za-z0-9_]{1,16}$/;

type Group = 'playing' | 'online' | 'offline';

function groupOf(status: McStatus): Group {
  if (status === 'online') return 'online';
  if (status === 'offline') return 'offline';
  return 'playing';
}

function statusText(friend: McFriend, playing: boolean): string {
  if (playing) return t.mc.statusInGame;
  if (friend.status === 'offline') {
    return friend.since === null
      ? t.mc.status.offline
      : t.mc.offlineSince({ ago: agoTime(friend.since) });
  }
  return t.mc.status[friend.status];
}

function actText(problem: McActProblem): string {
  return t.mc.actProblems[problem];
}

/** What "Play together" starts the game with. */
export interface McPlay {
  instances: InstanceSummary[];
  /** A game runs already. */
  running: boolean;
  /** Starts an installation through the launch bar. */
  onPlay: (instanceId: string) => void;
  /** Opens the form of a new installation, with a game when one is given, or bringing
   * one in from another launcher. */
  onCreate: (version?: string | null, loader?: LoaderKind | null, bringIn?: boolean) => void;
}

/**
 * "Play together" under a friend in a world others can join: starts the newest 26.2+
 * installation, or offers to make one. The player joins the world from the game's own
 * friends list.
 */
function PlayTogether({ play }: { play: McPlay }) {
  const newest = newestWithGameFriends(play.instances);
  const counted = () => {
    void ipc.mcFriendsPlayTogether().catch(() => undefined);
  };
  if (play.running) return null;
  if (newest === undefined) {
    return (
      <div className={styles.mcTogether}>
        <Button
          size="small"
          onClick={() => {
            counted();
            play.onCreate();
          }}
        >
          <Icon name="plus" size={16} />
          {t.mc.newForTogether}
        </Button>
        <p className={styles.muted}>{t.mc.noModernInstallation}</p>
      </div>
    );
  }
  return (
    <div className={styles.mcTogether}>
      <Button
        variant="primary"
        size="small"
        title={t.mc.playTogetherHint({ name: newest.displayName })}
        onClick={() => {
          counted();
          play.onPlay(newest.id);
        }}
      >
        <Icon name="play" size={16} />
        {t.mc.playTogether}
      </Button>
    </div>
  );
}

/**
 * The "Minecraft" tab: the friends list of a Microsoft account in Minecraft 26.2 and
 * newer, the same one the game shows. Friends by group on the side; requests, add by
 * Minecraft name and the game's two switches in the pane. `note` goes first on the side,
 * as the word on signing in to the launcher when the sheet is only this list.
 */
export function MinecraftTab({
  onOpenAccounts,
  note,
  play,
}: {
  onOpenAccounts: () => void;
  note?: ReactNode;
  play?: McPlay | undefined;
}) {
  const view = useMcFriends();
  const [query, setQuery] = useState('');
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const heads = usePlayerHeads(
    view === null ? [] : [...view.friends, ...view.incoming, ...view.outgoing].map((p) => p.name),
  );
  const run = async (work: () => Promise<McFriendsView | null>): Promise<boolean> => {
    if (pending) return false;
    setPending(true);
    setError(null);
    try {
      const next = await work();
      if (next !== null) keepMcFriendsView(next);
      return true;
    } catch (e) {
      setError(actText(mcActProblem(e)));
      return false;
    } finally {
      setPending(false);
    }
  };
  const act = (action: McFriendsAction, target: string) =>
    run(() => ipc.mcFriendsAct(action, target));

  if (view === null || (view.shown === 'loading' && view.problem === null)) {
    return (
      <>
        {note}
        <Spinner label={t.mc.loading} />
      </>
    );
  }
  if (view.shown === 'off') {
    return <Notice tone="info">{t.mc.off}</Notice>;
  }
  if (view.shown === 'noAccount') {
    return (
      <div className={styles.mcEmpty}>
        <p className={styles.muted}>{t.mc.noAccount}</p>
        <Button variant="primary" onClick={onOpenAccounts}>
          {t.mc.openAccounts}
        </Button>
      </div>
    );
  }
  const busy = pending || undefined;
  const problem =
    view.problem === null ? null : (
      <Notice tone="warning">
        {t.mc.problems[view.problem]}
        {view.problem === 'signIn' && (
          <>
            {' '}
            <Button size="small" variant="ghost" onClick={onOpenAccounts}>
              {t.mc.openAccounts}
            </Button>
          </>
        )}
      </Notice>
    );
  const prefs = view.prefs;
  const switches = prefs !== null && (
    <section className={styles.group} aria-label={t.mc.likeGame}>
      <h3 className={styles.subtitle}>{t.mc.likeGame}</h3>
      <Switch
        label={t.mc.listSwitch}
        checked={prefs.friends}
        pending={pending}
        disabled={view.shown === 'playing'}
        onChange={(on) => {
          void run(() => ipc.mcFriendsSetPrefs(on, prefs.acceptInvites));
        }}
      />
      <Switch
        label={t.mc.acceptSwitch}
        checked={prefs.acceptInvites}
        pending={pending}
        disabled={view.shown === 'playing' || !prefs.friends}
        onChange={(on) => {
          void run(() => ipc.mcFriendsSetPrefs(prefs.friends, on));
        }}
      />
      <p className={styles.muted}>{t.mc.sameList}</p>
    </section>
  );
  const account = (
    <AccountLine
      view={view}
      busy={pending}
      onChoose={(id) => {
        void run(() => ipc.mcFriendsChoose(id));
      }}
    />
  );

  if (view.shown === 'listOff') {
    return (
      <div className={styles.split}>
        <div className={styles.side}>
          {note}
          {problem}
          <p className={styles.muted}>{t.mc.listOff}</p>
          <span>
            <Button
              variant="primary"
              aria-disabled={busy}
              onClick={() => {
                void run(() => ipc.mcFriendsSetPrefs(true, prefs?.acceptInvites ?? true));
              }}
            >
              {t.mc.turnOn}
            </Button>
          </span>
          {error !== null && (
            <p className={styles.error} role="alert">
              {error}
            </p>
          )}
        </div>
        <div className={styles.pane}>
          {account}
          {switches}
        </div>
      </div>
    );
  }

  const playing = view.shown === 'playing';
  const needle = query.trim().toLowerCase();
  const shown = view.friends.filter((f) => needle === '' || f.name.toLowerCase().includes(needle));
  return (
    <div className={styles.split}>
      <div className={styles.side}>
        {note}
        {problem}
        {playing && <Notice tone="info">{t.mc.playing}</Notice>}
        {error !== null && (
          <p className={styles.error} role="alert">
            {error}
          </p>
        )}
        {view.friends.length > 0 && <Search value={query} onChange={setQuery} />}
        {view.friends.length === 0 ? (
          <p className={styles.muted}>{t.mc.noFriends}</p>
        ) : shown.length === 0 ? (
          <p className={styles.muted}>{t.nothingFound}</p>
        ) : (
          (['playing', 'online', 'offline'] as const).map((group) => {
            const people = shown.filter((f) => (playing ? 'offline' : groupOf(f.status)) === group);
            if (people.length === 0) return null;
            return (
              <FriendGroup
                key={group}
                title={t.mc.groups[group]({ count: people.length })}
                people={people}
                playing={playing}
                together={play === undefined ? null : <PlayTogether play={play} />}
                heads={heads}
                busy={pending}
                confirming={confirming}
                onConfirm={setConfirming}
                onRemove={(friend) => {
                  void act('remove', friend.id).then(() => {
                    setConfirming(null);
                  });
                }}
              />
            );
          })
        )}
      </div>
      <div className={styles.pane}>
        {account}
        <Requests view={view} heads={heads} busy={pending || playing} onAct={act} />
        <AddByName busy={pending || playing} onAdd={(name) => act('request', name)} />
        {switches}
      </div>
    </div>
  );
}

/** "Friends of the Microsoft account" and its name; a picker when several are saved. */
function AccountLine({
  view,
  busy,
  onChoose,
}: {
  view: McFriendsView;
  busy: boolean;
  onChoose: (id: string) => void;
}) {
  const account = view.account;
  const heads = usePlayerHeads(account === null ? [] : [account.name]);
  if (account === null) return null;
  return (
    <div className={styles.mcAccount}>
      <span className={styles.muted}>{t.mc.accountOf}</span>
      <PlayerHead nick={account.name} heads={heads} size={20} />
      {view.accounts.length > 1 ? (
        <MoreMenu
          label={account.name}
          ariaLabel={t.mc.chooseAccount({ name: account.name })}
          caret
          current={false}
          buttonClassName={styles.mcAccountButton}
          entries={view.accounts.map((a): MenuItem => ({
            kind: 'item',
            key: a.id,
            label: a.name,
            current: a.id === account.id,
            onSelect: () => {
              if (!busy && a.id !== account.id) onChoose(a.id);
            },
          }))}
        />
      ) : (
        <bdi className={styles.nick} dir="ltr">
          {account.name}
        </bdi>
      )}
    </div>
  );
}

function FriendGroup({
  title,
  people,
  playing,
  together,
  heads,
  busy,
  confirming,
  onConfirm,
  onRemove,
}: {
  title: string;
  people: McFriend[];
  playing: boolean;
  /** "Play together", under a friend in a world others can join. */
  together: ReactNode;
  heads: ReadonlyMap<string, string>;
  busy: boolean;
  confirming: string | null;
  onConfirm: (id: string | null) => void;
  onRemove: (friend: McFriend) => void;
}) {
  const id = useId();
  const list = useRef<HTMLUListElement>(null);
  const focus = useRowFocus(list, people);
  return (
    <section className={styles.group} aria-labelledby={id}>
      <h3 id={id} className={styles.subtitle}>
        {title}
      </h3>
      <ul className={styles.people} ref={list} {...focus}>
        {people.map((friend) => (
          <li key={friend.id} className={styles.personItem}>
            <div className={styles.person}>
              <PlayerHead nick={friend.name} heads={heads} />
              <span className={styles.who}>
                <bdi className={styles.nick} dir="ltr">
                  {friend.name}
                </bdi>
                <span
                  className={styles.presence}
                  data-online={!playing && friend.status !== 'offline' ? 'true' : undefined}
                >
                  <span className={styles.dot} aria-hidden="true" />
                  <span className={styles.presenceText}>{statusText(friend, playing)}</span>
                </span>
              </span>
              <span className={styles.actions}>
                <MoreMenu
                  label={t.mc.actions({ name: friend.name })}
                  ariaLabel={t.mc.actions({ name: friend.name })}
                  icon={<Icon name="more" size={18} />}
                  caret={false}
                  current={false}
                  buttonClassName={styles.iconButton}
                  entries={[
                    {
                      kind: 'item',
                      key: 'copy',
                      label: t.mc.copyName,
                      onSelect: () => {
                        void navigator.clipboard.writeText(friend.name).catch(() => undefined);
                      },
                    },
                    ...(playing
                      ? []
                      : [
                          {
                            kind: 'item' as const,
                            key: 'remove',
                            label: t.mc.remove,
                            danger: true,
                            onSelect: () => {
                              onConfirm(friend.id);
                            },
                          },
                        ]),
                  ]}
                />
              </span>
            </div>
            {!playing && friend.status === 'playingHostedServer' && together}
            {confirming === friend.id && (
              <Confirm
                label={friend.name}
                text={t.mc.confirmRemove({ name: friend.name })}
                action={t.mc.remove}
                cancel={t.cancel}
                pending={busy}
                onYes={() => {
                  onRemove(friend);
                }}
                onNo={() => {
                  onConfirm(null);
                }}
              />
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}

function Requests({
  view,
  heads,
  busy,
  onAct,
}: {
  view: McFriendsView;
  heads: ReadonlyMap<string, string>;
  busy: boolean;
  onAct: (action: McFriendsAction, target: string) => Promise<boolean>;
}) {
  const id = useId();
  const people: { person: McPerson; incoming: boolean }[] = [
    ...view.incoming.map((person) => ({ person, incoming: true })),
    ...view.outgoing.map((person) => ({ person, incoming: false })),
  ];
  if (people.length === 0) return null;
  const off = busy || undefined;
  return (
    <section className={styles.group} aria-labelledby={id}>
      <h3 id={id} className={styles.subtitle}>
        {t.mc.requests({ count: people.length })}
      </h3>
      <ul className={styles.people}>
        {people.map(({ person, incoming }) => (
          <li key={person.id} className={styles.person}>
            <PlayerHead nick={person.name} heads={heads} />
            <span className={styles.who}>
              <bdi className={styles.nick} dir="ltr">
                {person.name}
              </bdi>
              <span className={styles.hint}>{incoming ? t.mc.wantsFriends : t.mc.waiting}</span>
            </span>
            <span className={styles.actions}>
              {incoming ? (
                <>
                  <Button
                    size="small"
                    variant="primary"
                    aria-disabled={off}
                    onClick={() => {
                      if (!busy) void onAct('accept', person.id);
                    }}
                  >
                    {t.accept}
                  </Button>
                  <Button
                    size="small"
                    variant="ghost"
                    aria-disabled={off}
                    onClick={() => {
                      if (!busy) void onAct('decline', person.id);
                    }}
                  >
                    {t.decline}
                  </Button>
                </>
              ) : (
                <Button
                  size="small"
                  variant="ghost"
                  aria-disabled={off}
                  onClick={() => {
                    if (!busy) void onAct('cancel', person.id);
                  }}
                >
                  {t.cancel}
                </Button>
              )}
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function AddByName({ busy, onAdd }: { busy: boolean; onAdd: (name: string) => Promise<boolean> }) {
  const [name, setName] = useState('');
  const [sent, setSent] = useState<string | null>(null);
  const wanted = name.trim();
  const valid = NAME.test(wanted);
  return (
    <form
      className={styles.addFriend}
      onSubmit={(event) => {
        event.preventDefault();
        if (!valid || busy) return;
        setSent(null);
        void onAdd(wanted).then((done) => {
          if (!done) return;
          setSent(t.mc.sent({ name: wanted }));
          setName('');
        });
      }}
    >
      <Field label={t.mc.addLabel} hint={t.mc.addHint}>
        {(props) => (
          <div className={styles.inline}>
            <input
              {...props}
              className={forms.input}
              value={name}
              maxLength={16}
              autoComplete="off"
              spellCheck={false}
              dir="ltr"
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
            <Button type="submit" disabled={!valid} aria-disabled={busy || undefined}>
              {t.mc.add}
            </Button>
          </div>
        )}
      </Field>
      {sent !== null && (
        <p className={styles.muted} role="status">
          {sent}
        </p>
      )}
    </form>
  );
}
