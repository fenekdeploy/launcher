import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import forms from '../../components/forms.module.css';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { SkinHead } from '../../components/SkinHead';
import type { NickCheck, NickProblem, NickView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import styles from './Nick.module.css';
import { NICK_MAX, NICK_RULE, nickChars, nickDate, nickProblem, nickProblemText } from './nick';

/** How long typing rests before Minecraft is asked about the nick. */
const CHECK_AFTER_MS = 500;

interface Props {
  /** A saved account changes its nick; null makes the nick of the account just signed in. */
  profileId: string | null;
  /** The head beside the field, as the core cut it; the plain one without. */
  head?: string | null;
  /** Closed, with the nick made or changed or without. */
  onClose: () => void;
}

type Line =
  | { kind: 'none' }
  | { kind: 'rule' }
  | { kind: 'checking' }
  | { kind: 'same' }
  | { kind: 'checked'; check: NickCheck }
  | { kind: 'problem'; problem: NickProblem };

/**
 * "Choose a nick" and "Change nick": one field that says while typing whether
 * Minecraft has the nick free, "Suggest" for three free nicks made of words, and the
 * one button that makes it, live only for the free nick in the field. A change says when
 * the next one is allowed, that friends and servers see it, and the account's earlier
 * nicks kept on this device.
 */
export function NickDialog({ profileId, head = null, onClose }: Props) {
  const n = strings.accounts.nick;
  const [view, setView] = useState<NickView | null>(null);
  const [failed, setFailed] = useState<NickProblem | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [name, setName] = useState('');
  const [suggested, setSuggested] = useState<readonly string[]>([]);
  const [fromSuggestion, setFromSuggestion] = useState(false);
  const [suggesting, setSuggesting] = useState(false);
  const [suggestNone, setSuggestNone] = useState(false);
  const [checks, setChecks] = useState<ReadonlyMap<string, NickCheck>>(new Map());
  const [asked, setAsked] = useState<string | null>(null);
  const [lineProblem, setLineProblem] = useState<NickProblem | null>(null);
  const [sending, setSending] = useState(false);
  const [sendProblem, setSendProblem] = useState<NickProblem | null>(null);
  const sent = useRef(false);
  const fieldId = useId();
  const lineId = useId();
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let live = true;
    ipc
      .nickView(profileId)
      .then((next) => {
        if (!live) return;
        setView(next);
        setFailed(null);
      })
      .catch((e: unknown) => {
        if (live) setFailed(nickProblem(e));
      });
    return () => {
      live = false;
    };
  }, [profileId, attempt]);

  const changing = view !== null && view.current !== null;
  const locked = changing && !view.changeAllowed;
  const same = changing && name.toLowerCase() === view.current?.toLowerCase();
  const fits = NICK_RULE.test(name);

  // Minecraft is asked once typing rests, only for a nick that fits its rule.
  useEffect(() => {
    if (!fits || same || checks.has(name) || view === null || locked) return undefined;
    const timer = window.setTimeout(() => {
      setAsked(name);
      ipc
        .nickCheck(profileId, name)
        .then((check) => {
          setChecks((known) => new Map(known).set(check.name, check));
          setLineProblem(null);
        })
        .catch((e: unknown) => {
          setLineProblem(nickProblem(e));
        })
        .finally(() => {
          setAsked((now) => (now === name ? null : now));
        });
    }, CHECK_AFTER_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [name, fits, same, checks, view, locked, profileId]);

  const check = checks.get(name);
  const line: Line =
    name === ''
      ? { kind: 'none' }
      : !fits
        ? { kind: 'rule' }
        : same
          ? { kind: 'same' }
          : check !== undefined
            ? { kind: 'checked', check }
            : lineProblem !== null && asked === null
              ? { kind: 'problem', problem: lineProblem }
              : { kind: 'checking' };
  const free = line.kind === 'checked' && line.check.status === 'available';

  const suggest = () => {
    if (suggesting) return;
    setSuggesting(true);
    setSuggestNone(false);
    ipc
      .nickSuggest(profileId)
      .then((names) => {
        setSuggested(names);
        setSuggestNone(names.length === 0);
        setChecks((known) => {
          const next = new Map(known);
          for (const one of names) {
            next.set(one, { name: one, status: 'available', personal: false });
          }
          return next;
        });
      })
      .catch((e: unknown) => {
        setLineProblem(nickProblem(e));
      })
      .finally(() => {
        setSuggesting(false);
      });
  };

  const send = () => {
    // Made once: a second press sends nothing while the first is on its way.
    if (!free || sending || sent.current || view === null) return;
    sent.current = true;
    setSending(true);
    setSendProblem(null);
    const made =
      view.profileId === null
        ? ipc.nickCreate(name, fromSuggestion)
        : ipc.nickChange(view.profileId, name, fromSuggestion);
    made
      .then(() => {
        onClose();
      })
      .catch((e: unknown) => {
        sent.current = false;
        const problem = nickProblem(e);
        setSendProblem(problem);
        // Taken meanwhile, or refused: the field says so too, and the button waits.
        if (problem === 'taken' || problem === 'not_allowed') {
          setChecks((known) =>
            new Map(known).set(name, {
              name,
              status: problem === 'taken' ? 'taken' : 'not_allowed',
              personal: false,
            }),
          );
        }
      })
      .finally(() => {
        setSending(false);
      });
  };

  const title = changing ? n.titleChange : n.titleCreate;
  return (
    <Dialog
      title={view === null && profileId !== null ? n.titleChange : title}
      closable={!sending}
      onClose={() => {
        if (!sending) onClose();
      }}
      initialFocus={input}
    >
      {view === null ? (
        failed === null ? (
          <p className={dialog.hint} role="status">
            {n.loading}
          </p>
        ) : (
          <>
            <Notice tone="danger">{nickProblemText(failed)}</Notice>
            <div className={dialog.actions}>
              <Button
                size="small"
                onClick={() => {
                  setAttempt((a) => a + 1);
                }}
              >
                {n.retry}
              </Button>
              <Button
                size="small"
                onClick={() => {
                  onClose();
                }}
              >
                {n.cancel}
              </Button>
            </div>
          </>
        )
      ) : (
        <form
          className={styles.form}
          onSubmit={(event) => {
            event.preventDefault();
            send();
          }}
        >
          {changing && view.current !== null && (
            <p className={styles.now} dir="auto">
              {n.now({ name: view.current })}
            </p>
          )}
          {locked && (
            <Notice tone="info">
              {view.nextChange === null
                ? n.notNow
                : n.nextChange({ date: nickDate(view.nextChange) })}
            </Notice>
          )}
          {locked && view.earlier.length > 0 && (
            <p className={styles.quiet} dir="auto">
              {n.earlier}: <span dir="ltr">{view.earlier.join(', ')}</span>
            </p>
          )}
          {!locked && (
            <div className={styles.field}>
              <SkinHead texture={null} head={head} size={44} className={styles.head} />
              <div className={styles.entry}>
                <label className={styles.label} htmlFor={fieldId}>
                  {n.label}
                </label>
                <input
                  ref={input}
                  id={fieldId}
                  className={[forms.input, styles.input].join(' ')}
                  dir="ltr"
                  maxLength={NICK_MAX}
                  spellCheck={false}
                  autoComplete="off"
                  autoCapitalize="off"
                  placeholder={n.placeholder}
                  aria-describedby={lineId}
                  aria-invalid={
                    line.kind === 'rule' || (line.kind === 'checked' && !free) || undefined
                  }
                  readOnly={sending}
                  value={name}
                  onChange={(event) => {
                    setName(nickChars(event.target.value));
                    setFromSuggestion(false);
                    setSendProblem(null);
                  }}
                />
                <StatusLine id={lineId} line={line} />
                {line.kind === 'checked' && line.check.personal && (
                  <p className={styles.quiet}>{n.personal}</p>
                )}
              </div>
            </div>
          )}
          {!locked && (
            <div className={styles.ideas}>
              <Button
                variant="ghost"
                size="small"
                aria-disabled={suggesting || sending || undefined}
                onClick={suggest}
              >
                <Icon name="die" size={16} />
                {n.suggest}
              </Button>
              {suggesting && (
                <span className={styles.quiet} role="status">
                  {n.suggesting}
                </span>
              )}
              {!suggesting && suggestNone && (
                <span className={styles.quiet} role="status">
                  {n.suggestNone}
                </span>
              )}
              {!suggesting && suggested.length > 0 && (
                <ul className={styles.chips} aria-label={n.suggestions}>
                  {suggested.map((one) => (
                    <li key={one}>
                      <button
                        type="button"
                        className={styles.chip}
                        dir="ltr"
                        aria-pressed={name === one}
                        disabled={sending}
                        onClick={() => {
                          setName(one);
                          setFromSuggestion(true);
                          setSendProblem(null);
                        }}
                      >
                        {one}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
          {changing && !locked && view.earlier.length > 0 && (
            <div className={styles.ideas}>
              <span className={styles.quiet}>{n.earlier}</span>
              <ul className={styles.chips} aria-label={n.earlier}>
                {view.earlier.map((one) => (
                  <li key={one}>
                    <button
                      type="button"
                      className={styles.chip}
                      dir="ltr"
                      aria-pressed={name === one}
                      disabled={sending}
                      onClick={() => {
                        setName(one);
                        setFromSuggestion(false);
                        setSendProblem(null);
                      }}
                    >
                      {one}
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          )}
          {sendProblem !== null && <Notice tone="danger">{nickProblemText(sendProblem)}</Notice>}
          {!locked && <p className={styles.quiet}>{changing ? n.seen : n.once}</p>}
          <div className={dialog.actions}>
            {!locked && (
              <Button
                type="submit"
                variant="primary"
                size="small"
                // Greyed until Minecraft said the nick in the field is free: made once.
                disabled={!free}
                aria-disabled={sending || undefined}
              >
                {changing ? n.change : n.create}
              </Button>
            )}
            {!locked && (
              <Button
                size="small"
                aria-disabled={sending || undefined}
                onClick={() => {
                  if (!sending) onClose();
                }}
              >
                {changing ? n.cancel : n.later}
              </Button>
            )}
          </div>
        </form>
      )}
    </Dialog>
  );
}

/** The one line under the field: the rule, "Checking…" or what Minecraft said. */
function StatusLine({ id, line }: { id: string; line: Line }) {
  const n = strings.accounts.nick;
  if (line.kind === 'none') {
    return (
      <p id={id} className={styles.line}>
        {n.rule}
      </p>
    );
  }
  const [tone, icon, text]: [string, 'check' | 'x' | 'warn' | null, string] =
    line.kind === 'rule'
      ? ['bad', 'warn', n.rule]
      : line.kind === 'checking'
        ? ['', null, n.checking]
        : line.kind === 'same'
          ? ['', null, n.same]
          : line.kind === 'problem'
            ? ['bad', 'warn', nickProblemText(line.problem)]
            : line.check.status === 'available'
              ? ['good', 'check', n.available]
              : line.check.status === 'taken'
                ? ['bad', 'x', n.taken]
                : ['bad', 'x', n.notAllowed];
  return (
    <p
      id={id}
      className={[styles.line, tone && styles[tone]].filter(Boolean).join(' ')}
      role="status"
    >
      {icon !== null && <Icon name={icon} size={16} />}
      {text}
    </p>
  );
}
