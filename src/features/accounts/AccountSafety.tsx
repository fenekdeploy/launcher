import { useCallback, useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Fact, Facts } from '../../components/Facts';
import { Field } from '../../components/Field';
import { Icon, type IconName } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import a11y from '../../components/a11y.module.css';
import forms from '../../components/forms.module.css';
import type {
  AccountDevice,
  AccountRecoveryAsk,
  AccountSafetyView,
  LauncherAccountProblem,
  LauncherAccountView,
} from '../../lib/contracts';
import { accountProblem, ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { numberLocale, strings } from '../../lib/strings';
import { ConfirmEmail } from './ConfirmEmail';
import { RowMenu } from './PlayersTable';
import { pageLook } from './pageLook';
import { wrapLines } from './wrapLines';
import styles from './AccountSafety.module.css';

const t = strings.accountSafety;

const day = (at: string) =>
  new Date(at).toLocaleDateString(numberLocale(), { day: 'numeric', month: 'long' });

const dayAndTime = (at: string) =>
  new Intl.DateTimeFormat(numberLocale(), {
    day: 'numeric',
    month: 'long',
    hour: 'numeric',
    minute: '2-digit',
  }).format(new Date(at));

/** A country's name in the interface's language; `XX` and unknown codes as they are. */
function countryName(code: string): string {
  if (code === 'XX') return strings.phoneSignIn.confirm.unknownCountry;
  try {
    return new Intl.DisplayNames([numberLocale()], { type: 'region' }).of(code) ?? code;
  } catch {
    return code;
  }
}

const problemText = (e: unknown) => strings.accounts.launcherProblems[accountProblem(e)];

/** One way back into the account: what it is, where it stands, and its buttons. */
function Way({
  icon,
  name,
  state,
  children,
}: {
  icon: IconName;
  name: string;
  state: string;
  children?: React.ReactNode;
}) {
  return (
    <li className={styles.way}>
      <span className={styles.icon} aria-hidden="true">
        <Icon name={icon} size={18} />
      </span>
      <span className={styles.text}>
        <strong>{name}</strong>
        <span className={styles.state}>{state}</span>
      </span>
      {children !== undefined && <span className={styles.actions}>{children}</span>}
      {children !== undefined && <Icon name="next" size={18} mirror className={styles.go} />}
    </li>
  );
}

/**
 * "Account protection", from the launcher account's ⋯: 2FA, passkeys,
 * connected sign-in methods, the grown-up's email, the recovery code, and known
 * devices that can bring the account back.
 */
export function AccountSafetyDialog({
  nick,
  onClose,
}: {
  nick: string | null;
  onClose: () => void;
}) {
  const [view, setView] = useState<AccountSafetyView | null>(null);
  const [problem, setProblem] = useState<LauncherAccountProblem | null>(null);
  /** Why the last read did not work; the next one that does clears it, not `problem`. */
  const [readProblem, setReadProblem] = useState<LauncherAccountProblem | null>(null);
  const [adding, setAdding] = useState(false);
  const [email, setEmail] = useState('');
  const [sent, setSent] = useState<string | null>(null);
  const [code, setCode] = useState<string | null>(null);
  /** A change that waits for the account's password: a code, or removing the grown-up. */
  const [asking, setAsking] = useState<'code' | 'remove' | null>(null);
  const [password, setPassword] = useState('');

  // Only the latest answer counts: a slow read never covers a later change.
  const latest = useRef(0);
  const load = useCallback(() => {
    const ask = ++latest.current;
    ipc.accountSafety().then(
      (next) => {
        if (ask !== latest.current) return;
        setView(next);
        setReadProblem(null);
      },
      (e: unknown) => {
        if (ask === latest.current) setReadProblem(accountProblem(e));
      },
    );
  }, []);
  const changed = useCallback((next: AccountSafetyView) => {
    latest.current += 1;
    setView(next);
    setReadProblem(null);
  }, []);

  useEffect(() => {
    load();
    window.addEventListener('focus', load);
    return () => {
      window.removeEventListener('focus', load);
    };
  }, [load]);

  const openSecurity = (section: 'security' | 'totp' | 'passkeys' | 'protection' | 'social') => {
    setProblem(null);
    ipc.accountSafetyOpenSecurity(section, pageLook()).catch((e: unknown) => {
      setProblem(accountProblem(e));
    });
  };

  const act = (run: () => Promise<AccountSafetyView>) => {
    setProblem(null);
    run().then(changed, (e: unknown) => {
      setProblem(accountProblem(e));
    });
  };

  const ask = (what: 'code' | 'remove') => {
    if (view !== null && !view.hasPassword) {
      openSecurity('protection');
      return;
    }
    setProblem(null);
    setPassword('');
    setAdding(false);
    setAsking(what);
  };

  /** The account's password, asked for every change to its ways back. */
  // One request at a time: a second press while one is on its way would make
  // a second code that revokes the first, or send the letter twice.
  const [pending, setPending] = useState(false);
  const once = (run: () => Promise<unknown>) => {
    if (pending) return;
    setPending(true);
    void run().finally(() => {
      setPending(false);
    });
  };

  const passwordField = (
    <Field label={t.password}>
      {(props) => (
        <input
          {...props}
          className={forms.input}
          type="password"
          autoComplete="current-password"
          maxLength={1024}
          value={password}
          onChange={(event) => {
            setPassword(event.target.value);
          }}
        />
      )}
    </Field>
  );

  const confirmForm = (what: 'code' | 'remove') => (
    <li className={styles.inline}>
      <form
        className={styles.adultForm}
        onSubmit={(event) => {
          event.preventDefault();
          if (password === '') return;
          setProblem(null);
          const typed = password;
          if (what === 'code') {
            once(() =>
              ipc.accountSafetyNewCode(typed).then(
                (next) => {
                  setAsking(null);
                  setPassword('');
                  setCode(next);
                },
                (e: unknown) => {
                  setProblem(accountProblem(e));
                },
              ),
            );
          } else {
            once(() =>
              ipc.accountSafetyRemoveAdult(typed).then(
                (next) => {
                  setAsking(null);
                  setPassword('');
                  changed(next);
                },
                (e: unknown) => {
                  setProblem(accountProblem(e));
                },
              ),
            );
          }
        }}
      >
        {passwordField}
        <Button type="submit" variant="primary" size="small" disabled={pending}>
          {what === 'code' ? t.codeGet : t.adultRemove}
        </Button>
      </form>
    </li>
  );

  if (code !== null) {
    return (
      <RecoveryCodeDialog
        code={code}
        nick={nick}
        onClose={() => {
          setCode(null);
          setProblem(null);
          load();
        }}
      />
    );
  }

  const shown = problem ?? readProblem;
  const adult = view?.adultEmail ?? null;
  const totp = view?.totp ?? { enabled: false, added: null, backupCodesLeft: 0 };
  const passkeys = view?.passkeys ?? [];
  const google = view?.social.find((s) => s.provider === 'google') ?? null;
  const discord = view?.social.find((s) => s.provider === 'discord') ?? null;

  return (
    <Dialog title={t.title} help={t.help} onClose={onClose} initialFocus="dialog">
      {view === null && shown === null && <p role="status">{strings.accounts.launcherWaiting}</p>}
      {view !== null && (
        <ul className={styles.ways}>
          <Way
            icon="shield"
            name={t.totp}
            state={totp.enabled ? t.totpOn({ count: totp.backupCodesLeft }) : t.totpOff}
          >
            <Button
              size="small"
              onClick={() => {
                openSecurity('totp');
              }}
            >
              {totp.enabled ? t.manage : t.setUp}
            </Button>
          </Way>
          <Way
            icon="key"
            name={t.passkeys}
            state={
              passkeys.length > 0 ? t.passkeysCount({ count: passkeys.length }) : t.passkeysNone
            }
          >
            <Button
              size="small"
              onClick={() => {
                openSecurity('passkeys');
              }}
            >
              {passkeys.length > 0 ? t.manage : t.adultAdd}
            </Button>
          </Way>
          <Way
            icon="link"
            name={t.google}
            state={google !== null ? google.maskedEmail : t.googleOff}
          >
            <Button
              size="small"
              onClick={() => {
                openSecurity('social');
              }}
            >
              {google !== null ? t.manage : t.connect}
            </Button>
          </Way>
          <Way
            icon="link"
            name={t.discord}
            state={discord !== null ? discord.maskedEmail : t.googleOff}
          >
            <Button
              size="small"
              onClick={() => {
                openSecurity('social');
              }}
            >
              {discord !== null ? t.manage : t.connect}
            </Button>
          </Way>
          <Way
            icon="users"
            name={t.adult}
            state={
              adult === null
                ? t.adultNone
                : adult.leaves !== null
                  ? t.adultLeaving({ email: adult.masked, date: day(adult.leaves) })
                  : adult.confirmed
                    ? adult.masked
                    : t.adultWaiting({ email: adult.masked })
            }
          >
            {adult === null
              ? !adding && (
                  <Button
                    size="small"
                    onClick={() => {
                      if (!view.hasPassword) {
                        openSecurity('protection');
                        return;
                      }
                      setAsking(null);
                      setPassword('');
                      setAdding(true);
                    }}
                  >
                    {t.adultAdd}
                  </Button>
                )
              : adult.leaves === null &&
                asking !== 'remove' && (
                  <RowMenu
                    label={t.more({ name: t.adult })}
                    entries={[
                      {
                        kind: 'item',
                        key: 'remove',
                        label: t.adultRemove,
                        hint: t.adultRemoveHint,
                        danger: true,
                        onSelect: () => {
                          ask('remove');
                        },
                      },
                    ]}
                  />
                )}
          </Way>
          {asking === 'remove' && adult !== null && confirmForm('remove')}
          {adult === null && adding && (
            <li className={styles.inline}>
              <form
                className={[styles.adultForm, styles.stacked].join(' ')}
                onSubmit={(event) => {
                  event.preventDefault();
                  const typed = email.trim();
                  if (typed === '' || password === '') return;
                  setProblem(null);
                  once(() =>
                    ipc.accountSafetyAdultEmail(typed, password).then(
                      (next) => {
                        changed(next);
                        setAdding(false);
                        setPassword('');
                        setSent(next.adultEmail?.masked ?? typed);
                      },
                      (e: unknown) => {
                        setProblem(accountProblem(e));
                      },
                    ),
                  );
                }}
              >
                <Field label={t.adultField}>
                  {(props) => (
                    <input
                      {...props}
                      className={forms.input}
                      type="email"
                      dir="ltr"
                      autoComplete="off"
                      spellCheck={false}
                      maxLength={254}
                      value={email}
                      onChange={(event) => {
                        setEmail(event.target.value);
                      }}
                    />
                  )}
                </Field>
                {passwordField}
                <Button type="submit" variant="primary" size="small" disabled={pending}>
                  {t.adultSend}
                </Button>
              </form>
            </li>
          )}
          <Way
            icon="key"
            name={t.code}
            state={view.codeMade === null ? t.codeNone : t.codeMade({ date: day(view.codeMade) })}
          >
            {asking === 'code' ? undefined : view.codeMade === null ? (
              <Button
                size="small"
                onClick={() => {
                  ask('code');
                }}
              >
                {t.codeGet}
              </Button>
            ) : (
              <RowMenu
                label={t.more({ name: t.code })}
                entries={[
                  {
                    kind: 'item',
                    key: 'new',
                    label: t.codeNew,
                    hint: t.codeNewHint,
                    onSelect: () => {
                      ask('code');
                    },
                  },
                ]}
              />
            )}
          </Way>
          {asking === 'code' && confirmForm('code')}
          <Way
            icon="computer"
            name={t.devices}
            state={t.devicesCount({ count: view.devices.length })}
          />
          {view.devices.length > 0 && (
            <li className={styles.inline}>
              <ul className={styles.devices}>
                {view.devices.map((device) => (
                  <DeviceRow
                    key={device.id}
                    device={device}
                    onForget={() => {
                      act(() => ipc.accountSafetyForgetDevice(device.id));
                    }}
                  />
                ))}
              </ul>
            </li>
          )}
        </ul>
      )}
      {sent !== null && <p role="status">{t.adultSent({ email: sent })}</p>}
      {shown === 'email_not_confirmed' ? (
        <ConfirmEmail
          onConfirmed={() => {
            setProblem(null);
            load();
          }}
        />
      ) : (
        shown !== null && <Notice tone="warning">{strings.accounts.launcherProblems[shown]}</Notice>
      )}
    </Dialog>
  );
}

/** A device that can bring the account back: what it calls itself and when it was used. */
function DeviceRow({ device, onForget }: { device: AccountDevice; onForget: () => void }) {
  const name = device.name === '' ? t.devices : device.name;
  return (
    <li className={styles.device}>
      <Icon name={device.kind === 'phone' ? 'phone' : 'computer'} size={16} />
      <span className={styles.text}>
        <span>
          <bdi dir="auto">{name}</bdi>
        </span>
        <span className={styles.state}>
          {device.current
            ? t.thisDevice
            : device.lastUsed !== null && t.lastUsed({ date: day(device.lastUsed) })}
        </span>
      </span>
      {!device.current && (
        <RowMenu
          label={t.more({ name })}
          entries={[
            {
              kind: 'item',
              key: 'forget',
              label: t.forget,
              hint: t.forgetHint,
              danger: true,
              onSelect: onForget,
            },
          ]}
        />
      )}
    </li>
  );
}

/** "Sign out of Steve?": on a school or shared computer, the player has it
 * forget this device, so nobody using it later can get the account back from it. Its
 * own computer by default: signing out at home stays one press. */
export function SignOutDialog({
  nick,
  pending,
  onSignOut,
  onClose,
}: {
  nick: string;
  pending: boolean;
  onSignOut: (forget: boolean) => void;
  onClose: () => void;
}) {
  const [shared, setShared] = useState(false);
  const phone = onPhone();
  const place = (value: boolean, icon: IconName, title: string, hint: string) => (
    <label className={styles.place}>
      <input
        type="radio"
        name="sign-out-place"
        checked={shared === value}
        onChange={() => {
          setShared(value);
        }}
      />
      <span className={styles.placeArt} aria-hidden="true">
        <Icon name={icon} size={24} />
      </span>
      <span className={styles.placeWords}>
        <strong>{title}</strong>
        <span>{hint}</span>
      </span>
    </label>
  );
  return (
    <Dialog title={t.signOutTitle({ nick })} onClose={onClose}>
      <fieldset className={styles.places}>
        <legend className={a11y.visuallyHidden}>{t.signOutTitle({ nick })}</legend>
        {place(false, 'house', phone ? t.signOutMinePhone : t.signOutMine, t.signOutMineHint)}
        {place(true, 'users', phone ? t.signOutSharedPhone : t.signOutShared, t.signOutSharedHint)}
      </fieldset>
      <div className={forms.actions}>
        <Button
          variant="primary"
          disabled={pending}
          onClick={() => {
            onSignOut(shared);
          }}
        >
          {strings.accounts.launcherSignOut}
        </Button>
        <Button onClick={onClose}>{strings.accounts.launcherCancel}</Button>
      </div>
    </Dialog>
  );
}

/** How often a signed-in launcher asks again whether a recovery waits. */
const RECOVERY_CHECK_MS = 30 * 60 * 1000;

/** Watches for a recovery of the signed-in account waiting to finish, anywhere
 * in the launcher: the owner hears of it at once, not only in "Account protection". */
export function RecoveryWatch({ account }: { account: LauncherAccountView }) {
  /** The waiting recovery with the account it was read for: never shown for another. */
  const [found, setFound] = useState<{ of: string; ask: AccountRecoveryAsk | null } | null>(null);
  const [seen, setSeen] = useState<string | null>(null);
  const live = account.id !== null && !account.needsSignIn ? account.id : null;
  useEffect(() => {
    if (live === null) return;
    let gone = false;
    const check = () => {
      ipc.accountSafety().then(
        (next) => {
          if (!gone) setFound({ of: live, ask: next.recovery });
        },
        () => undefined,
      );
    };
    check();
    const timer = window.setInterval(check, RECOVERY_CHECK_MS);
    return () => {
      gone = true;
      window.clearInterval(timer);
    };
  }, [live]);
  const ask = found !== null && found.of === live ? found.ask : null;
  if (live === null || ask === null || ask.id === seen) return null;
  return (
    <RecoveryAsk
      key={ask.id}
      ask={ask}
      onClose={() => {
        setSeen(ask.id);
      }}
    />
  );
}

/** "Someone's trying to recover your account": a recovery from a known device
 * waits to finish, and the owner, still signed in here, can stop it. Opens by itself, so
 * a stray Enter answers nothing. */
export function RecoveryAsk({ ask, onClose }: { ask: AccountRecoveryAsk; onClose: () => void }) {
  const [stopped, setStopped] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  return (
    <Dialog title={t.askTitle} onClose={onClose} initialFocus="dialog">
      <div className={styles.askArt} aria-hidden="true">
        <Icon name="shield" size={40} />
      </div>
      {stopped ? (
        <p role="status">{t.askStopped}</p>
      ) : (
        <>
          <p>{t.askLead}</p>
          <Facts>
            <Fact term={t.askFrom}>{countryName(ask.country)}</Fact>
            {ask.device !== '' && (
              <Fact term={t.askDevice} dir="auto">
                {ask.device}
              </Fact>
            )}
            <Fact term={t.askEnds}>{dayAndTime(ask.ends)}</Fact>
          </Facts>
        </>
      )}
      {problem !== null && <Notice tone="warning">{problem}</Notice>}
      {!stopped && (
        <div className={forms.actions}>
          <Button
            variant="primary"
            onClick={() => {
              setProblem(null);
              ipc.accountSafetyStopRecovery(ask.id).then(
                () => {
                  setStopped(true);
                },
                (e: unknown) => {
                  setProblem(problemText(e));
                },
              );
            }}
          >
            {t.askStop}
          </Button>
          <Button onClick={onClose}>{t.askMine}</Button>
        </div>
      )}
    </Dialog>
  );
}

/** Width of the saved picture and its side margin, in pixels. */
const PICTURE_WIDTH = 960;
const PICTURE_MARGIN = 64;

/** Lines of `text` that fit `width` in the canvas's current font. */
function wrap(ctx: CanvasRenderingContext2D, text: string, width: number): string[] {
  return wrapLines((part) => ctx.measureText(part).width, text, width);
}

/** The recovery code as a picture to keep or print: who it is for, the code
 * and the warning, dark on white whatever the theme. A PNG as base64, without `data:`. */
function codePicture(code: string, nick: string | null): string {
  const canvas = document.createElement('canvas');
  const ctx = canvas.getContext('2d');
  if (ctx === null) throw new Error('no canvas');
  const sans = 'system-ui, sans-serif';
  const inner = PICTURE_WIDTH - PICTURE_MARGIN * 2;
  const rtl = document.documentElement.dir === 'rtl';
  ctx.font = `28px ${sans}`;
  const warning = wrap(ctx, t.codeWarning, inner);
  const height = PICTURE_MARGIN * 2 + 48 + (nick === null ? 0 : 44) + 140 + warning.length * 40;
  canvas.width = PICTURE_WIDTH;
  canvas.height = height;
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = '#1b1b1f';
  ctx.textBaseline = 'top';
  ctx.direction = rtl ? 'rtl' : 'ltr';
  ctx.textAlign = 'start';
  const x = rtl ? PICTURE_WIDTH - PICTURE_MARGIN : PICTURE_MARGIN;
  let y = PICTURE_MARGIN;
  ctx.font = `600 36px ${sans}`;
  ctx.fillText(t.codePictureTitle, x, y);
  y += 48;
  if (nick !== null) {
    ctx.font = `28px ${sans}`;
    ctx.fillText(t.codePictureNick({ nick }), x, y);
    y += 44;
  }
  y += 24;
  ctx.direction = 'ltr';
  ctx.textAlign = 'center';
  ctx.font = '600 56px ui-monospace, monospace';
  ctx.fillText(code, PICTURE_WIDTH / 2, y);
  y += 116;
  ctx.direction = rtl ? 'rtl' : 'ltr';
  ctx.textAlign = 'start';
  ctx.font = `28px ${sans}`;
  ctx.fillStyle = '#5b5b66';
  for (const line of warning) {
    ctx.fillText(line, x, y);
    y += 40;
  }
  const url = canvas.toDataURL('image/png');
  return url.slice(url.indexOf(',') + 1);
}

/** The recovery code, shown once: in groups of four, to save or print. */
export function RecoveryCodeDialog({
  code,
  nick,
  onClose,
}: {
  code: string;
  nick: string | null;
  onClose: () => void;
}) {
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const save = async () => {
    setSaving(true);
    setProblem(null);
    try {
      const name = await ipc.accountSafetySaveCode(
        codePicture(code, nick),
        strings.windowTitles.saveRecoveryCode,
        onPhone(),
      );
      if (name !== null) setSaved(t.codeSaved({ name }));
    } catch (e) {
      setProblem(problemText(e));
    } finally {
      setSaving(false);
    }
  };
  return (
    <Dialog title={t.codeTitle} onClose={onClose} closable={false}>
      <p>{t.codeLead}</p>
      <p className={styles.code} dir="ltr" translate="no">
        {code}
      </p>
      <p className={styles.tip}>
        <Icon name="shield" size={16} />
        {t.codeWarning}
      </p>
      <p>{t.codeTip}</p>
      {saved !== null && <p role="status">{saved}</p>}
      {problem !== null && <Notice tone="warning">{problem}</Notice>}
      <div className={forms.actions}>
        <Button variant="primary" onClick={onClose}>
          {t.codeDone}
        </Button>
        <Button disabled={saving} onClick={() => void save()}>
          <Icon name="image" size={16} />
          {t.codeSavePicture}
        </Button>
      </div>
    </Dialog>
  );
}
