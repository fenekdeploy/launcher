import { ErrorLine } from '../../../components/ErrorLine';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Button } from '../../../components/Button';
import { Field } from '../../../components/Field';
import { Icon } from '../../../components/Icon';
import { RefreshButton } from '../../../components/RefreshButton';
import { Notice } from '../../../components/Notice';
import { Screen } from '../../../components/Screen';
import { StateDot } from '../../../components/StateDot';
import forms from '../../../components/forms.module.css';
import type {
  AppSnapshot,
  MonitorCheck,
  MonitorClaim,
  MonitorProblem,
} from '../../../lib/contracts';
import { ipc, monitorProblem } from '../../../lib/ipc';
import { language, numberLocale, strings } from '../../../lib/strings';
import { LauncherSignIn } from '../../accounts/LauncherSignIn';
import { ServerIcon } from '../ServerIcon';
import {
  ADDRESS_MAX_LENGTH,
  LANGS,
  dateOf,
  fieldsProblem,
  formOf,
  hostOf,
  releaseOf,
  AUTO_FAST,
  AUTO_FAST_FOR,
  AUTO_FOR,
  AUTO_SLOW,
  previewOfCheck,
  type Fields,
} from './monitor';
import { Preview } from './Preview';
import { ServerFields } from './ServerFields';
import { useReleases } from './useMonitor';
import styles from './Monitor.module.css';

const m = strings.monitor;
const a = strings.monitor.add;
const s = strings.feed.serverAd;

type Step = 'address' | 'about' | 'proof' | 'done';
const STEPS: readonly Exclude<Step, 'done'>[] = ['address', 'about', 'proof'];
function stepLabel(step: Exclude<Step, 'done'>): string {
  switch (step) {
    case 'address':
      return a.stepAddress;
    case 'about':
      return a.stepAbout;
    case 'proof':
      return a.stepProof;
  }
}

/** The languages a new server starts with: the interface's, if the catalog has it. */
function firstLangs(): Fields['langs'] {
  const current = language();
  const exact = LANGS.find((lang) => lang === current);
  if (exact !== undefined) return [exact];
  const prefix = LANGS.find((lang) => current.startsWith(lang));
  return prefix === undefined ? [] : [prefix];
}

/** The clock, read in handlers and timers only. */
const clock = () => Date.now();
const timeOf = (ms: number) =>
  new Intl.DateTimeFormat(numberLocale(), { hour: '2-digit', minute: '2-digit' }).format(ms);

/** The code's copy button and its «Copied». */
function CopyCode({ code }: { code: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <Button
      variant="secondary"
      size="small"
      onClick={() => {
        void navigator.clipboard
          .writeText(code)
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
      {copied ? a.copied : a.copyCode}
    </Button>
  );
}

/** What the check found: the server's icon and MOTD, as the game's list shows them. */
function Found({ check }: { check: MonitorCheck }) {
  if (!check.up) {
    return (
      <div className={styles.found} role="status">
        <ServerIcon name={check.address} icon={null} size="large" />
        <div className={styles.foundText}>
          <strong>{a.notFound}</strong>
          <span className={styles.muted}>{a.down}</span>
        </div>
        {check.listed !== null && <p className={styles.foundNote}>{a.listed}</p>}
      </div>
    );
  }
  return (
    <div className={styles.found} role="status">
      <ServerIcon name={check.address} icon={check.iconData} size="large" />
      <div className={styles.foundText}>
        <strong>{a.foundServer}</strong>
        {check.motd !== null && (
          <bdi className={styles.motd} dir="auto">
            {check.motd}
          </bdi>
        )}
      </div>
      <div className={styles.foundFacts}>
        <StateDot
          tone="success"
          label={a.upShort({ online: check.online ?? 0, max: check.max ?? 0 })}
        />
        {check.licensed !== null && <span>{check.licensed ? a.licensedShort : a.openShort}</span>}
      </div>
      {check.listed !== null && <p className={styles.foundNote}>{a.listed}</p>}
    </div>
  );
}

/** One step: done steps fold into a line with «Change», later ones show their title. */
function StepBox({
  n,
  step,
  state,
  summary,
  onChange,
  children,
}: {
  n: number;
  step: Exclude<Step, 'done'>;
  state: 'done' | 'now' | 'next';
  summary?: ReactNode;
  onChange?: (() => void) | undefined;
  children?: ReactNode;
}) {
  const title = stepLabel(step);
  return (
    <section
      className={styles.vstep}
      data-state={state}
      aria-current={state === 'now' ? 'step' : undefined}
      aria-label={a.stepOf({ n, title })}
    >
      <header className={styles.vstepHead}>
        <span className={styles.vstepMark} aria-hidden="true">
          {state === 'done' ? <Icon name="check" size={14} /> : n}
        </span>
        <h3>{title}</h3>
        {state === 'done' && <span className={styles.vstepSummary}>{summary}</span>}
        {state === 'done' && onChange !== undefined && (
          <Button
            variant="ghost"
            size="small"
            aria-label={a.changeStep({ title })}
            onClick={onChange}
          >
            {a.change}
          </Button>
        )}
      </header>
      {state === 'now' && <div className={styles.vstepBody}>{children}</div>}
    </section>
  );
}

const TIMELINE = ['address', 'own', 'review', 'live'] as const;

/** What happened to the new server and what comes next. */
function Timeline({ check, method }: { check: MonitorCheck | null; method: 'motd' | 'dns' }) {
  const notes = {
    address: check?.up === true ? a.timelineAddressUp : a.timelineAddressDown,
    own: method === 'motd' ? a.timelineOwnMotd : a.timelineOwnDns,
    review: a.timelineReviewNote,
    live: a.timelineLiveNote,
  };
  const labels = {
    address: a.timelineAddress,
    own: a.timelineOwn,
    review: a.timelineReview,
    live: a.timelineLive,
  };
  return (
    <ol className={styles.timeline}>
      {TIMELINE.map((item, index) => {
        const state = index < 2 ? 'done' : index === 2 ? 'now' : 'next';
        return (
          <li key={item} data-state={state} aria-current={state === 'now' ? 'step' : undefined}>
            <span className={styles.timelineMark} aria-hidden="true">
              {state === 'done' && <Icon name="check" size={14} />}
            </span>
            <span className={styles.timelineText}>
              <strong>{labels[item]}</strong>
              <span>{notes[item]}</span>
            </span>
          </li>
        );
      })}
    </ol>
  );
}

const blankFields = (): Fields => ({
  name: '',
  text: '',
  from: '',
  to: '',
  langs: firstLangs(),
  tags: [],
  modded: false,
});

/**
 * Adding a server for free, "Showcase": steps on the left, and on the right the
 * card players will see, filled as the owner goes. The address is checked at once and
 * shows the server's icon and MOTD; its versions come from its answer; the code that
 * proves it is the player's is looked for by the launcher itself. A new server waits
 * for a moderator; an address already in the catalog goes over to whoever proves it.
 */
export function AddServer({
  snapshot,
  backLabel = a.back,
  initialAddress = '',
  title = a.title,
  intro = a.intro,
  after,
  onBack,
  onMine,
}: {
  snapshot: AppSnapshot;
  /** Where Back goes: the catalog, or the Servers tab when opened from there. */
  backLabel?: string | undefined;
  /** The screen's own name and first line; «My servers» with none yet says its own. */
  title?: string | undefined;
  intro?: string | undefined;
  /** A line under the steps: what happens once the server is sent. */
  after?: string | undefined;
  /** An address to go on with, from an unfinished code in «My servers». */
  initialAddress?: string | undefined;
  onBack: () => void;
  onMine: () => void;
}) {
  const releases = useReleases();
  const [step, setStep] = useState<Step>('address');
  const [address, setAddress] = useState(initialAddress);
  const [check, setCheck] = useState<MonitorCheck | null>(null);
  const [fields, setFields] = useState<Fields>(blankFields);
  const [filledFrom, setFilledFrom] = useState<string | null>(null);
  const [claim, setClaim] = useState<MonitorClaim | null>(null);
  const [method, setMethod] = useState<'motd' | 'dns'>('motd');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<MonitorProblem | null>(null);
  const [claimed, setClaimed] = useState(false);
  // The launcher's own look for the code: since when, when last, whether it gave up.
  const [autoSince, setAutoSince] = useState<number | null>(null);
  const [lastLook, setLastLook] = useState<number | null>(null);
  const [autoStopped, setAutoStopped] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const looking = useRef(false);

  useEffect(() => {
    heading.current?.focus();
  }, [step]);

  const signedIn = snapshot.account.launcherAccount.id !== null;
  // The versions start at the release the server named, else the newest one.
  const newest = releases[0] ?? '';
  const named = filledFrom ?? newest;
  const filled: Fields = {
    ...fields,
    from: fields.from === '' ? named : fields.from,
    to: fields.to === '' ? named : fields.to,
  };

  const run = async (work: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setProblem(null);
    try {
      await work();
    } catch (error) {
      setProblem(monitorProblem(error));
    } finally {
      setBusy(false);
    }
  };

  const onCheck = () =>
    run(async () => {
      setCheck(null);
      const found = await ipc.monitorCheck(address.trim());
      setCheck(found);
      setFilledFrom(found.up ? releaseOf(found.protocol, releases) : null);
    });

  const startLooking = () => {
    setAutoSince(clock());
    setLastLook(null);
    setAutoStopped(false);
  };

  const toProof = () => {
    const wrong = fieldsProblem(filled, releases);
    if (wrong !== null) {
      setProblem(wrong);
      return;
    }
    void run(async () => {
      const asked = check?.address ?? address.trim();
      // The same address keeps its code; the service gives it again anyway.
      setClaim(claim !== null && claim.address === asked ? claim : await ipc.monitorClaim(asked));
      setStep('proof');
      startLooking();
    });
  };

  /** One look for the code; `quiet` when the launcher looks by itself. */
  const look = async (quiet: boolean) => {
    if (claim === null || claim.verified || looking.current) return;
    looking.current = true;
    if (!quiet) {
      setBusy(true);
      setProblem(null);
    }
    try {
      setClaim(await ipc.monitorVerify(claim.id, method));
    } catch (error) {
      const why = monitorProblem(error);
      // Not there yet is what a look by itself expects; too many stop it.
      if (why === 'limit' || why === 'claim' || why === 'signed_out') setAutoStopped(true);
      if (!quiet || why !== 'not_there') setProblem(why);
    } finally {
      looking.current = false;
      setLastLook(clock());
      if (!quiet) setBusy(false);
    }
  };

  useEffect(() => {
    if (step !== 'proof' || claim === null || claim.verified || autoSince === null) return;
    if (autoStopped) return;
    const since = clock() - autoSince;
    if (since >= AUTO_FOR) {
      const timer = window.setTimeout(() => {
        setAutoStopped(true);
      }, 0);
      return () => {
        window.clearTimeout(timer);
      };
    }
    const timer = window.setTimeout(
      () => {
        void look(true);
      },
      since < AUTO_FAST_FOR ? AUTO_FAST : AUTO_SLOW,
    );
    return () => {
      window.clearTimeout(timer);
    };
    // `look` reads the claim and method of this render; the timer starts again with them.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [step, claim, method, autoSince, autoStopped, lastLook]);

  const onSend = () =>
    run(async () => {
      if (claim === null) return;
      const sent = await ipc.monitorSubmit(claim.id, formOf(filled));
      setClaimed(sent.claimed);
      setStep('done');
    });

  const again = () => {
    setStep('address');
    setAddress('');
    setCheck(null);
    setFields(blankFields());
    setFilledFrom(null);
    setClaim(null);
    setClaimed(false);
    setProblem(null);
    setAutoSince(null);
  };

  const back = (
    <button type="button" className={styles.back} onClick={onBack}>
      <Icon name="back" size={18} mirror />
      {backLabel}
    </button>
  );
  const problemLine = problem !== null && (
    <ErrorLine className={styles.error}>{m.problems[problem]}</ErrorLine>
  );
  const at = step === 'done' ? STEPS.length : STEPS.indexOf(step);
  const stateOf = (index: number) => (index < at ? 'done' : index === at ? 'now' : 'next');
  const goTo = (to: Exclude<Step, 'done'>) => () => {
    setProblem(null);
    setStep(to);
  };
  const verifiedNow = claim?.verified === true;

  return (
    <Screen
      title={title}
      headingRef={heading}
      back={back}
      onBack={() => {
        if (busy) return false;
        onBack();
      }}
    >
      {!signedIn ? (
        <div className={styles.page}>
          <Notice tone="info">{a.signIn}</Notice>
          <LauncherSignIn account={snapshot.account.launcherAccount} />
        </div>
      ) : (
        <div className={styles.vitrina}>
          <div className={styles.vitrinaSteps}>
            {step === 'done' ? (
              <div className={styles.card}>
                <div className={styles.doneHead}>
                  <span className={styles.doneMark} aria-hidden="true">
                    <Icon name="check" size={24} />
                  </span>
                  <div>
                    <h3 className={styles.cardTitle} role="status">
                      {claimed ? a.doneClaimedTitle : a.doneTitle({ name: filled.name.trim() })}
                    </h3>
                    <p className={styles.muted}>{claimed ? a.doneClaimed : a.doneText}</p>
                  </div>
                </div>
                {!claimed && <Timeline check={check} method={method} />}
                <div className={forms.actions}>
                  <Button variant="primary" onClick={onMine}>
                    {a.toMine}
                  </Button>
                  <Button onClick={again}>{a.addAnother}</Button>
                </div>
              </div>
            ) : (
              <>
                <p className={styles.intro}>{intro}</p>
                <StepBox
                  n={1}
                  step="address"
                  state={stateOf(0)}
                  onChange={busy ? undefined : goTo('address')}
                  summary={
                    check !== null && (
                      <>
                        <span dir="ltr">{check.address}</span>
                        {' · '}
                        {check.up
                          ? a.summaryUp({ online: check.online ?? 0, max: check.max ?? 0 })
                          : a.summaryDown}
                      </>
                    )
                  }
                >
                  <form
                    className={forms.form}
                    onSubmit={(event) => {
                      event.preventDefault();
                      void onCheck();
                    }}
                  >
                    <Field label={a.address} hint={a.addressHint}>
                      {(props) => (
                        <div className={styles.inputRow}>
                          <input
                            {...props}
                            className={forms.input}
                            value={address}
                            dir="ltr"
                            maxLength={ADDRESS_MAX_LENGTH}
                            autoComplete="off"
                            spellCheck={false}
                            disabled={busy}
                            onChange={(event) => {
                              setAddress(event.target.value.slice(0, ADDRESS_MAX_LENGTH));
                              setCheck(null);
                              setProblem(null);
                            }}
                          />
                          <Button type="submit" disabled={busy || address.trim() === ''}>
                            {busy ? a.checking : a.check}
                          </Button>
                        </div>
                      )}
                    </Field>
                    {check !== null && <Found check={check} />}
                    {problemLine}
                    <div className={forms.actions}>
                      <Button
                        variant="primary"
                        disabled={check === null || busy}
                        onClick={goTo('about')}
                      >
                        {a.next}
                      </Button>
                    </div>
                  </form>
                </StepBox>
                <StepBox
                  n={2}
                  step="about"
                  state={stateOf(1)}
                  onChange={busy || verifiedNow ? undefined : goTo('about')}
                  summary={
                    <>
                      <bdi>{filled.name.trim()}</bdi>
                      {filled.tags.length > 0 &&
                        ` · ${filled.tags.map((tag) => s.tags[tag]).join(', ')}`}
                    </>
                  }
                >
                  <div className={forms.form}>
                    <ServerFields
                      fields={filled}
                      releases={releases}
                      disabled={busy}
                      versionsHint={
                        filledFrom !== null &&
                        fields.from === '' &&
                        fields.to === '' &&
                        filledFrom === filled.to
                          ? a.versionsFilled
                          : undefined
                      }
                      onChange={(change) => {
                        setFields((now) => ({ ...now, ...change }));
                        setProblem(null);
                      }}
                    />
                    {problemLine}
                    <div className={forms.actions}>
                      <Button disabled={busy} onClick={goTo('address')}>
                        {a.previous}
                      </Button>
                      <Button variant="primary" disabled={busy} onClick={toProof}>
                        {a.next}
                      </Button>
                    </div>
                  </div>
                </StepBox>
                <StepBox n={3} step="proof" state={stateOf(2)}>
                  {claim !== null && (
                    <div className={forms.form}>
                      <p>{a.proofIntro}</p>
                      <div className={styles.ways} role="radiogroup" aria-label={a.stepProof}>
                        {(['motd', 'dns'] as const).map((way) => (
                          <label
                            key={way}
                            className={styles.way}
                            data-on={method === way || undefined}
                          >
                            <input
                              type="radio"
                              name="proof-way"
                              value={way}
                              checked={method === way}
                              disabled={busy || verifiedNow}
                              onChange={() => {
                                setMethod(way);
                                setProblem(null);
                                startLooking();
                              }}
                            />
                            <span className={styles.wayHead}>
                              <Icon name={way === 'motd' ? 'console' : 'link'} size={20} />
                              <strong>{way === 'motd' ? a.motd : a.dns}</strong>
                            </span>
                            <span className={styles.muted}>
                              {way === 'motd'
                                ? a.motdWay
                                : a.dnsWay({ host: hostOf(claim.address) })}
                            </span>
                          </label>
                        ))}
                      </div>
                      <div className={styles.code}>
                        <span className={styles.muted}>{a.code}</span>
                        <code dir="ltr">{claim.code}</code>
                        <CopyCode code={claim.code} />
                      </div>
                      <p className={styles.muted}>
                        {a.expires({ date: dateOf(claim.expires, true) })}
                      </p>
                      {verifiedNow ? (
                        <p className={styles.ok} role="status">
                          <Icon name="check" size={16} />
                          {a.verified}
                        </p>
                      ) : (
                        <div className={styles.auto} role="status">
                          <StateDot
                            tone={autoStopped ? 'neutral' : 'busy'}
                            label={
                              autoStopped
                                ? a.autoStopped
                                : autoSince !== null &&
                                    lastLook !== null &&
                                    lastLook - autoSince >= AUTO_FAST_FOR
                                  ? a.autoSlow
                                  : a.autoFast
                            }
                          />
                          {lastLook !== null && (
                            <span className={styles.muted}>
                              {a.lastLook({ time: timeOf(lastLook) })}
                            </span>
                          )}
                          <RefreshButton
                            kind="check"
                            variant="ghost"
                            size="small"
                            label={a.lookNow}
                            onRefresh={() => look(false)}
                          />
                        </div>
                      )}
                      {problemLine}
                      <div className={forms.actions}>
                        <Button disabled={busy} onClick={goTo('about')}>
                          {a.previous}
                        </Button>
                        <Button
                          variant="primary"
                          disabled={busy || !verifiedNow}
                          onClick={() => void onSend()}
                        >
                          {busy && verifiedNow ? a.sending : a.send}
                        </Button>
                      </div>
                    </div>
                  )}
                </StepBox>
                {after !== undefined && <p className={styles.after}>{after}</p>}
              </>
            )}
          </div>
          <Preview
            label={a.previewTitle}
            server={previewOfCheck(address, check)}
            fields={filled}
            named={at >= 1}
            note={a.previewNote}
          />
        </div>
      )}
    </Screen>
  );
}
