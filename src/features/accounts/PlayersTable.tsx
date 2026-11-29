import { type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { SkinHead } from '../../components/SkinHead';
import { StatusBadge, type StatusTone } from '../../components/StatusBadge';
import a11y from '../../components/a11y.module.css';
import forms from '../../components/forms.module.css';
import type {
  AccountState,
  AppSnapshot,
  ExternalLink,
  MicrosoftAccount,
  NickSetup,
  ProfileRef,
} from '../../lib/contracts';
import { focusLost } from '../../lib/focus';
import { ipc } from '../../lib/ipc';
import { localizeError, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { useShownError } from '../../lib/useShownError';
import styles from './Accounts.module.css';
import { openNick } from './nickOpen';
import { lookup, playerLabel, sameProfile } from './players';

const a = strings.accounts;
const t = strings.accountView;

const tones: Record<AccountState, StatusTone> = {
  signed_out: 'neutral',
  signing_in: 'neutral',
  refreshing: 'neutral',
  verified_access: 'success',
  no_access: 'warning',
  profile_setup_required: 'warning',
  reauth_required: 'warning',
  service_unavailable: 'warning',
  app_not_approved: 'danger',
  restricted: 'danger',
  protocol_error: 'danger',
  sign_out_pending: 'danger',
};

/** Official pages that help with a given state. Opened by Rust via an allowlist. */
/** The account help links; the public mirror's page is linked where it serves files. */
type AccountLink = Exclude<ExternalLink, 'public_mirror' | 'discord'>;

const helpLinks: Partial<Record<AccountState, AccountLink[]>> = {
  no_access: ['buy_minecraft', 'minecraft_help'],
  profile_setup_required: ['xbox_profile'],
  restricted: ['family_settings', 'xbox_profile'],
  app_not_approved: ['minecraft_help'],
};

/** States in which checking the account again can tell something new. */
const checkable: ReadonlySet<AccountState> = new Set<AccountState>([
  'verified_access',
  'no_access',
  'profile_setup_required',
  'service_unavailable',
  'app_not_approved',
  'restricted',
  'protocol_error',
]);

/** Links to official pages, opened by the core. */
export function Links({ links, label }: { links: readonly AccountLink[]; label?: string }) {
  const opening = useShownError();
  if (links.length === 0) return null;
  return (
    <>
      <ul className={styles.links} aria-label={label}>
        {links.map((link) => (
          <li key={link}>
            <button
              type="button"
              className={styles.link}
              onClick={() => {
                opening.clear();
                void ipc.openExternal(link).catch(opening.catcher);
              }}
            >
              {t.links[link]}
            </button>
          </li>
        ))}
      </ul>
      {opening.error !== null && <Notice tone="danger">{opening.error}</Notice>}
    </>
  );
}

/** The ⋯ of a row or a card: a menu button that shows only its icon. */
export function RowMenu({ label, entries }: { label: string; entries: readonly MenuItem[] }) {
  if (entries.length === 0) return <span />;
  return (
    <MoreMenu
      label={label}
      ariaLabel={label}
      icon={<Icon name="more" size={18} />}
      caret={false}
      current={false}
      buttonClassName={styles.menuButton}
      entries={entries}
    />
  );
}

/** How many installations play as `ref`: their own choice, or the default when they name
 * no one. */
function installsOf(snapshot: AppSnapshot, ref: ProfileRef): number {
  const isDefault = sameProfile(snapshot.account.defaultProfile, ref);
  return snapshot.instances.filter((instance) =>
    instance.profile === null ? isDefault : sameProfile(instance.profile, ref),
  ).length;
}

interface RowProps {
  head: ReactNode;
  name: string;
  kind: string;
  game: string;
  installs: number;
  group: string;
  isDefault: boolean;
  onDefault: () => void;
  menu: ReactNode;
  extra?: ReactNode;
}

/** One player: head, nick and kind, what it plays, its installations, the default radio
 * and its ⋯; a line under it for what is wrong or a question. */
function Row({
  head,
  name,
  kind,
  game,
  installs,
  group,
  isDefault,
  onDefault,
  menu,
  extra,
}: RowProps) {
  const count = a.installs({ count: installs });
  return (
    <li className={styles.row}>
      {head}
      <div className={styles.who}>
        <div className={styles.nameLine}>
          <strong className={styles.name} dir="ltr">
            {name}
          </strong>
          <span className={styles.kind}>{kind}</span>
        </div>
        <span className={[styles.meta, styles.narrow].join(' ')}>
          {game} · {count}
        </span>
      </div>
      <span className={[styles.cell, styles.wide].join(' ')}>{game}</span>
      <span className={[styles.cell, styles.count, styles.wide].join(' ')}>
        <span aria-hidden="true">{installs === 0 ? '—' : installs}</span>
        <span className={a11y.visuallyHidden}>{count}</span>
      </span>
      <input
        type="radio"
        name={group}
        className={styles.radio}
        checked={isDefault}
        aria-label={a.defaultFor({ name })}
        onChange={onDefault}
      />
      {menu}
      {extra !== undefined && extra !== null && extra !== false && (
        <div className={styles.extra}>{extra}</div>
      )}
    </li>
  );
}

interface MicrosoftRowProps {
  account: MicrosoftAccount;
  head: string | null;
  installs: number;
  group: string;
  isDefault: boolean;
  canSignIn: boolean;
  busy: boolean;
  onSignIn: () => void;
  /** Sign-in from a phone; absent where it is not offered. */
  onPhone?: (() => void) | undefined;
  onDefault: () => void;
}

/** A Microsoft account: its state and the one thing that helps with it. */
function MicrosoftRow({
  account,
  head,
  installs,
  group,
  isDefault,
  canSignIn,
  busy,
  onSignIn,
  onPhone,
  onDefault,
}: MicrosoftRowProps) {
  const signOut = useCommand((requestId: string, id: string) => ipc.signOut(id, requestId));
  const check = useCommand((requestId: string, id: string) => ipc.verifyAccount(id, requestId));
  const opening = useShownError();
  const [asking, setAsking] = useState(false);
  const state = account.state;
  const name = account.profileName;
  // A failed check also lands on the account: say it once, as the account says it.
  const said =
    account.error !== null && state !== 'verified_access' ? localizeError(account.error) : null;
  const error = signOut.error ?? (check.error === said ? null : check.error);
  const signIn = state === 'reauth_required' && canSignIn;
  const waiting = busy || signOut.pending || check.pending;
  const open = (link: ExternalLink) => {
    opening.clear();
    void ipc.openExternal(link).catch(opening.catcher);
  };
  const entries: MenuItem[] = [];
  if (checkable.has(state)) {
    entries.push({
      kind: 'item',
      key: 'check',
      label: a.checkAccess,
      hint: a.checkAccessHint,
      onSelect: () => void check.run(account.profileId),
    });
  }
  if (state === 'verified_access') {
    entries.push({
      kind: 'item',
      key: 'nick',
      label: strings.accounts.nick.menuChange,
      onSelect: () => {
        openNick(account.profileId, head);
      },
    });
  }
  entries.push(
    {
      kind: 'item',
      key: 'skin',
      label: t.links.minecraft_skin,
      hint: a.accountSkinHint,
      onSelect: () => {
        open('minecraft_skin');
      },
    },
    {
      kind: 'item',
      key: 'xbox',
      label: t.links.xbox_profile,
      onSelect: () => {
        open('xbox_profile');
      },
    },
    {
      kind: 'item',
      key: 'family',
      label: t.links.family_settings,
      onSelect: () => {
        open('family_settings');
      },
    },
    { kind: 'separator', key: 'sep' },
    {
      kind: 'item',
      key: 'remove',
      label: a.removeFromLauncher,
      danger: true,
      onSelect: () => {
        setAsking(true);
      },
    },
  );
  const problem = state !== 'verified_access';
  const family = account.family ?? null;
  const familyOff = family !== null && (family.multiplayer || family.chat);
  const extra = asking ? (
    <Confirm
      label={a.removeQuestion({ name })}
      action={a.removeAction}
      cancel={a.launcherCancel}
      pending={signOut.pending}
      onYes={() => {
        void signOut.run(account.profileId).then(() => {
          setAsking(false);
        });
      }}
      onNo={() => {
        setAsking(false);
      }}
    >
      <strong>{a.removeQuestion({ name })}</strong>
      <p className={styles.hint}>{a.removeExplain}</p>
    </Confirm>
  ) : (
    (problem || familyOff || error !== null || opening.error !== null || check.pending) && (
      <>
        {!problem && familyOff && (
          // A child account: said before the game greys the button out.
          <div className={styles.family}>
            <Icon name="users" size={16} />
            <span>
              {family.multiplayer ? strings.parental.multiplayerOff : strings.parental.chatOff}
            </span>
            <Button
              variant="ghost"
              size="small"
              onClick={() => {
                open('family_settings');
              }}
            >
              {strings.parental.howToTurnOn}
            </Button>
          </div>
        )}
        {problem && (
          <div className={styles.problem}>
            <StatusBadge tone={tones[state]} label={t.stateTitle[state]} />
            {signIn && (
              <Button variant="primary" size="small" disabled={waiting} onClick={onSignIn}>
                {t.signInAgain}
              </Button>
            )}
            {signIn && onPhone !== undefined && (
              <Button size="small" disabled={waiting} onClick={onPhone}>
                <Icon name="phone" size={16} />
                {strings.phoneSignIn.pendingPhone}
              </Button>
            )}
            {state !== 'refreshing' && state !== 'reauth_required' && checkable.has(state) && (
              <Button
                size="small"
                disabled={waiting}
                onClick={() => void check.run(account.profileId)}
              >
                {t.checkAgain}
              </Button>
            )}
          </div>
        )}
        {problem && (
          <p className={styles.hint} role={state === 'refreshing' ? 'status' : undefined}>
            {said ?? t.stateHint[state as keyof typeof t.stateHint]}
          </p>
        )}
        {problem && <Links links={helpLinks[state] ?? []} />}
        {error !== null && <Notice tone="danger">{error}</Notice>}
        {opening.error !== null && <Notice tone="danger">{opening.error}</Notice>}
      </>
    )
  );
  return (
    <Row
      head={<SkinHead texture={null} head={head} size={40} />}
      name={name}
      kind={a.kindMicrosoft}
      game={a.gameFull}
      installs={installs}
      group={group}
      isDefault={isDefault}
      onDefault={onDefault}
      menu={<RowMenu label={a.rowActions({ name })} entries={entries} />}
      extra={extra}
    />
  );
}

/** The account just signed in that owns Minecraft but cannot play yet: no nick,
 * or first no Xbox profile, which is made once at xbox.com (the launcher checks again
 * when its window is back, NickWindow). */
function SetupRow({ setup }: { setup: NickSetup }) {
  const n = strings.accounts.nick;
  const opening = useShownError();
  return (
    <li className={[styles.row, styles.pendingRow].join(' ')}>
      <SkinHead texture={null} size={40} className={styles.faded} />
      <div className={styles.pendingText}>
        <strong>{n.rowTitle}</strong>
        {setup === 'xbox' && <span className={styles.hint}>{n.rowXbox}</span>}
        <div className={forms.actions}>
          {setup === 'nick' ? (
            <Button
              variant="primary"
              size="small"
              onClick={() => {
                openNick(null);
              }}
            >
              {n.rowPick}
            </Button>
          ) : (
            <Button
              variant="primary"
              size="small"
              onClick={() => {
                opening.clear();
                void ipc.openExternal('xbox_profile').catch(opening.catcher);
              }}
            >
              {n.xboxButton}
            </Button>
          )}
        </div>
        {opening.error !== null && <Notice tone="danger">{opening.error}</Notice>}
      </div>
    </li>
  );
}

/** A name without an account, removed after a question in its row. */
function NameRow({
  id,
  name,
  game,
  installs,
  group,
  isDefault,
  onDefault,
}: {
  id: string;
  name: string;
  game: string;
  installs: number;
  group: string;
  isDefault: boolean;
  onDefault: () => void;
}) {
  const remove = useCommand((requestId: string, profile: string) =>
    ipc.removeNoTokenProfile(profile, requestId),
  );
  const [asking, setAsking] = useState(false);
  return (
    <Row
      head={<SkinHead texture={null} size={40} />}
      name={name}
      kind={a.kindName}
      game={game}
      installs={installs}
      group={group}
      isDefault={isDefault}
      onDefault={onDefault}
      menu={
        <RowMenu
          label={a.rowActions({ name })}
          entries={[
            {
              kind: 'item',
              key: 'remove',
              label: a.removeName,
              danger: true,
              onSelect: () => {
                setAsking(true);
              },
            },
          ]}
        />
      }
      extra={
        (asking || remove.error !== null) && (
          <>
            {asking && (
              <Confirm
                label={a.removeNameQuestion({ name })}
                text={a.removeNameQuestion({ name })}
                action={a.removeAction}
                cancel={a.launcherCancel}
                pending={remove.pending}
                onYes={() => {
                  void remove.run(id).then(() => {
                    setAsking(false);
                  });
                }}
                onNo={() => {
                  setAsking(false);
                }}
              />
            )}
            {remove.error !== null && <Notice tone="danger">{remove.error}</Notice>}
          </>
        )
      }
    />
  );
}

/** A new name without an account, typed in place at the table's end. */
function NewName({ mode, onClose }: { mode: string; onClose: () => void }) {
  const [name, setName] = useState('');
  const add = useCommand((requestId: string, profileName: string) =>
    ipc.addNoTokenProfile(profileName, requestId),
  );
  const input = useRef<HTMLInputElement>(null);
  const inputId = useId();
  const errorId = useId();
  const hintId = useId();
  useEffect(() => {
    input.current?.focus();
  }, []);
  return (
    <li className={[styles.row, styles.pendingRow].join(' ')}>
      <SkinHead texture={null} size={40} className={styles.faded} />
      <form
        className={styles.nameForm}
        aria-label={a.addName}
        onSubmit={(event) => {
          event.preventDefault();
          if (add.pending) return;
          void add.run(name.trim()).then((added) => {
            if (added !== undefined) onClose();
          });
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape' && !add.pending) {
            event.preventDefault();
            onClose();
          }
        }}
      >
        <label className={styles.label} htmlFor={inputId}>
          {a.nameLabel}
          <span className={styles.kind}> · {a.newNameAs({ mode })}</span>
        </label>
        <div className={styles.nameFields}>
          <input
            ref={input}
            id={inputId}
            className={[forms.input, styles.nameInput].join(' ')}
            dir="ltr"
            maxLength={16}
            spellCheck={false}
            autoComplete="off"
            placeholder={a.namePlaceholder}
            aria-invalid={add.error !== null || undefined}
            aria-describedby={[add.error !== null ? errorId : '', hintId].join(' ').trim()}
            readOnly={add.pending}
            value={name}
            onChange={(event) => {
              setName(event.target.value);
              add.reset();
            }}
          />
          <Button
            type="submit"
            variant="primary"
            aria-disabled={add.pending || name.trim() === '' || undefined}
          >
            {a.addProfile}
          </Button>
          <Button onClick={onClose}>{a.launcherCancel}</Button>
        </div>
        {add.error !== null && (
          <p id={errorId} className={styles.error} role="alert">
            {add.error}
          </p>
        )}
        <p id={hintId} className={styles.hint}>
          {a.nameHint} {a.nameKeys}
        </p>
      </form>
    </li>
  );
}

export interface PlayersTableProps {
  snapshot: AppSnapshot;
  heads: ReadonlyMap<string, string>;
  launcherTexture: string | null;
  configured: boolean;
  /** A new name is being typed at the table's end. */
  naming: boolean;
  onNamingEnd: () => void;
  onSignIn: () => void;
  /** Sign-in from a phone; absent where it is not offered. */
  onPhone?: (() => void) | undefined;
  signInPending: boolean;
  onCancelSignIn: () => void;
  cancelPending: boolean;
  onOpenSkins: (() => void) | undefined;
  onEditNick: () => void;
  onLauncherSignOut: () => void;
}

/** Everyone who can play here, in one table (concept A, variant 1 of): the default
 * is a radio in each row, the rest in each row's ⋯. */
export function PlayersTable({
  snapshot,
  heads,
  launcherTexture,
  configured,
  naming,
  onNamingEnd,
  onSignIn,
  signInPending,
  onCancelSignIn,
  cancelPending,
  onOpenSkins,
  onEditNick,
  onLauncherSignOut,
  onPhone,
}: PlayersTableProps) {
  const { account, settings } = snapshot;
  const group = useId();
  const list = useRef<HTMLUListElement>(null);
  const setDefault = useCommand((requestId: string, profile: ProfileRef | null) =>
    ipc.setDefaultProfile(profile, requestId),
  );
  const signingIn = account.loginOperationId !== null;
  const stuck = useStuck(account.loginOperationId);
  const allowed = account.fullGameAllowed;
  const own = account.launcherAccount;
  const ownIn = own.id !== null && own.nick !== null;
  const isDefault = (ref: ProfileRef) => sameProfile(account.defaultProfile, ref);
  const choose = (ref: ProfileRef) => {
    if (!setDefault.pending && !isDefault(ref)) void setDefault.run(ref);
  };
  const modeOf = (offline: boolean) => (offline && allowed ? a.modeOffline : a.modeDemo);

  // A row that had the focus went (removed, or the new name added): the focus goes to
  // the chosen radio, or the first, instead of the page.
  const rowsKey = [
    ...account.accounts.map((item) => item.profileId),
    ownIn ? own.id : '',
    ...account.notokenProfiles.map((profile) => profile.id),
    naming ? 'naming' : '',
    signingIn ? 'signing' : '',
  ].join('|');
  const last = useRef(rowsKey);
  useLayoutEffect(() => {
    if (last.current === rowsKey) return;
    last.current = rowsKey;
    if (!focusLost()) return;
    const radios = list.current?.querySelectorAll<HTMLInputElement>('input[type="radio"]');
    const target = [...(radios ?? [])].find((radio) => radio.checked) ?? radios?.[0];
    target?.focus();
  });

  const count = account.accounts.length + (ownIn ? 1 : 0) + account.notokenProfiles.length;
  const chosen = lookup(account, account.defaultProfile);

  return (
    <Panel
      title={a.whoPlays}
      level={3}
      count={count}
      // Who starts by default, from the heading's "?": the column head is hidden from
      // screen readers, so the explanation is not there.
      help={chosen === null ? a.defaultNoneNote : a.defaultNote({ name: playerLabel(chosen) })}
    >
      <div className={styles.table}>
        <ul className={styles.rows} ref={list}>
          <li className={[styles.row, styles.cols].join(' ')} aria-hidden="true">
            <span />
            <span>{a.colPlayer}</span>
            <span className={styles.wide}>{a.colGame}</span>
            <span className={styles.wide}>{a.colInstalls}</span>
            <span className={styles.center}>{a.colDefault}</span>
            <span />
          </li>
          {account.accounts.map((item) => (
            <MicrosoftRow
              key={item.profileId}
              account={item}
              head={heads.get(item.profileId) ?? null}
              installs={installsOf(snapshot, { kind: 'microsoft', id: item.profileId })}
              group={group}
              isDefault={isDefault({ kind: 'microsoft', id: item.profileId })}
              canSignIn={configured && !signingIn}
              busy={signInPending || cancelPending}
              onSignIn={onSignIn}
              onPhone={onPhone}
              onDefault={() => {
                choose({ kind: 'microsoft', id: item.profileId });
              }}
            />
          ))}
          {ownIn && own.id !== null && own.nick !== null && (
            <Row
              head={<SkinHead texture={launcherTexture} size={40} />}
              name={own.nick}
              kind={a.kindLauncher}
              game={modeOf(settings.launcherAccountOffline)}
              installs={installsOf(snapshot, { kind: 'launcher', id: own.id })}
              group={group}
              isDefault={isDefault({ kind: 'launcher', id: own.id })}
              onDefault={() => {
                if (own.id !== null) choose({ kind: 'launcher', id: own.id });
              }}
              menu={
                <RowMenu
                  label={a.rowActions({ name: own.nick })}
                  entries={[
                    ...(own.needsSignIn
                      ? []
                      : ([
                          {
                            kind: 'item',
                            key: 'nick',
                            label: a.launcherChangeNick,
                            onSelect: onEditNick,
                          },
                        ] as MenuItem[])),
                    ...(onOpenSkins === undefined
                      ? []
                      : ([
                          {
                            kind: 'item',
                            key: 'skin',
                            label: a.launcherSkin,
                            onSelect: onOpenSkins,
                          },
                        ] as MenuItem[])),
                    { kind: 'separator', key: 'sep' },
                    {
                      kind: 'item',
                      key: 'out',
                      label: a.launcherSignOut,
                      hint: a.signOutMenuHint,
                      onSelect: onLauncherSignOut,
                    },
                  ]}
                />
              }
            />
          )}
          {account.notokenProfiles.map((profile) => (
            <NameRow
              key={profile.id}
              id={profile.id}
              name={profile.name}
              game={modeOf(settings.notokenOffline)}
              installs={installsOf(snapshot, { kind: 'notoken', id: profile.id })}
              group={group}
              isDefault={isDefault({ kind: 'notoken', id: profile.id })}
              onDefault={() => {
                choose({ kind: 'notoken', id: profile.id });
              }}
            />
          ))}
          {!signingIn && account.nickSetup !== null && <SetupRow setup={account.nickSetup} />}
          {signingIn && (
            <li className={[styles.row, styles.pendingRow].join(' ')}>
              <span className={styles.ghostHead} aria-hidden="true" />
              <div className={styles.pendingText}>
                <strong>{a.signingInTitle}</strong>
                <span className={styles.hint} role="status">
                  {stuck && onPhone !== undefined ? strings.phoneSignIn.browserStuck : t.waiting}
                </span>
                <div className={forms.actions}>
                  {onPhone !== undefined && (
                    <Button size="small" onClick={onPhone}>
                      <Icon name="phone" size={16} />
                      {strings.phoneSignIn.pendingPhone}
                    </Button>
                  )}
                  <Button
                    size="small"
                    aria-disabled={cancelPending || undefined}
                    onClick={onCancelSignIn}
                  >
                    {t.cancel}
                  </Button>
                </div>
              </div>
            </li>
          )}
          {naming && <NewName mode={modeOf(settings.notokenOffline)} onClose={onNamingEnd} />}
        </ul>
      </div>
      {setDefault.error !== null && <Notice tone="danger">{setDefault.error}</Notice>}
    </Panel>
  );
}

/** How long a browser sign-in waits before the row offers the phone more plainly. */
const STUCK_AFTER_MS = 60_000;

/** True once the sign-in `operationId` has waited a minute. */
function useStuck(operationId: string | null): boolean {
  const [stuckFor, setStuckFor] = useState<string | null>(null);
  useEffect(() => {
    if (operationId === null) return undefined;
    const timer = window.setTimeout(() => {
      setStuckFor(operationId);
    }, STUCK_AFTER_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [operationId]);
  return operationId !== null && stuckFor === operationId;
}
