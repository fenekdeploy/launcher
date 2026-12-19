// Earn: players are paid for the views of their own videos about the
// launcher. The welcome page "Promise and estimate" until the player joins, the
// rules, then the cabinet "Next step" with the videos (Videos.tsx) and the
// payouts with the window "One form" (Payouts.tsx).
import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import forms from '../../components/forms.module.css';
import { Choice } from '../../components/Choice';
import { HelpTip } from '../../components/HelpTip';
import { Icon, type IconName } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { ProgressBar } from '../../components/ProgressBar';
import { Screen } from '../../components/Screen';
import { Segmented } from '../../components/Segmented';
import { Tag } from '../../components/Tag';
import type {
  EarnCabinet,
  EarnKind,
  EarnLine,
  EarnRules,
  EarnView as View,
  UpdateView,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { PAGE_SCROLL_ID } from '../../lib/pageScroll';
import { isolate, numberLocale, strings } from '../../lib/strings';
import { shortWhen } from '../../lib/time';
import { earnShown, loadEarn, putEarn, useEarn } from './earnStore';
import { KINDS, kindName, oneRate, rateOf, topRate } from './kinds';
import { count, earned, usd } from './money';
import { PayoutDialog, PayoutsPanel } from './Payouts';
import { leastFor, openPayout } from './payoutParts';
import { ChannelsPanel, LinkPanel, NextStep, VideosPanel } from './Videos';
import { UpdateFirst } from './UpdateFirst';
import { countingViews } from './views';
import styles from './Earn.module.css';

interface EarnViewProps {
  /** The launcher account signed in now, if any. */
  account: string | null;
  /** The launcher's own update, offered when the service needs a newer launcher. */
  update: UpdateView;
  appVersion: string;
  onOpenAccounts: () => void;
}

export function EarnView({ account, update, appVersion, onOpenAccounts }: EarnViewProps) {
  const t = strings.earn;
  const { view, loading } = useEarn(account);
  const [page, setPage] = useState<'main' | 'rules'>('main');
  const headingRef = useRef<HTMLHeadingElement>(null);
  // Opening the screen reads the view (the core keeps a fresh answer for 10 min;
  // explicit retry buttons pass `true`).
  useEffect(() => {
    void loadEarn(false);
  }, []);
  const open = (next: 'main' | 'rules') => {
    setPage(next);
    document.getElementById(PAGE_SCROLL_ID)?.scrollTo({ top: 0 });
    requestAnimationFrame(() => headingRef.current?.focus());
  };

  if (view === null) {
    return (
      <Screen title={t.title}>
        <Loading label={t.loading} />
      </Screen>
    );
  }
  if (view.outdated) {
    return <UpdateFirst outdated={view.outdated} update={update} appVersion={appVersion} />;
  }
  const { rules, cabinet } = view;
  if (rules === null) {
    return (
      <Screen title={t.title}>
        <Unreachable loading={loading} />
      </Screen>
    );
  }
  if (!earnShown(view)) {
    return (
      <Screen title={t.title}>
        <Notice tone="info">
          <p>{t.closed}</p>
        </Notice>
      </Screen>
    );
  }
  const joined = cabinet?.joined === true;
  const outdated = joined && (cabinet.acceptedTerms ?? 0) < rules.terms;
  if (page === 'rules') {
    return (
      <RulesPage
        rules={rules}
        cabinet={cabinet}
        headingRef={headingRef}
        onBack={() => {
          open('main');
        }}
        onJoined={() => {
          open('main');
        }}
        onOpenAccounts={onOpenAccounts}
      />
    );
  }
  if (cabinet === null || !joined) {
    return (
      <Welcome
        view={view}
        headingRef={headingRef}
        onStart={() => {
          open('rules');
        }}
        onOpenAccounts={onOpenAccounts}
      />
    );
  }
  return (
    <Cabinet
      rules={rules}
      cabinet={cabinet}
      outdated={outdated}
      headingRef={headingRef}
      onRules={() => {
        open('rules');
      }}
    />
  );
}

function Unreachable({ loading }: { loading: boolean }) {
  const t = strings.earn;
  return (
    <Notice tone="warning">
      <p>{t.unreachable}</p>
      <Button
        size="small"
        disabled={loading}
        onClick={() => {
          void loadEarn(true);
        }}
      >
        {t.retry}
      </Button>
    </Notice>
  );
}

const PRESETS = [5000, 20_000, 100_000] as const;

/** Each platform's price as one line: "YouTube $0.30, YouTube Shorts $0.10, … and Twitch $0.20". */
function rateList(rules: EarnRules): string {
  return new Intl.ListFormat(numberLocale(), { type: 'conjunction' }).format(
    KINDS.map((kind) =>
      isolate(`${kindName(kind)} ${isolate(usd(rateOf(rules, kind), { price: true }))}`),
    ),
  );
}

function Calculator({ rules }: { rules: EarnRules }) {
  const t = strings.earn.welcome;
  const [views, setViews] = useState(20_000);
  const [kind, setKind] = useState<EarnKind>('youtube');
  const id = useId();
  const kindId = useId();
  const preset = PRESETS.find((p) => p === views);
  const rate = rateOf(rules, kind);
  return (
    <div className={styles.calc}>
      <p className={styles.calcTitle}>{t.calcTitle}</p>
      {oneRate(rules) === null && (
        <div className={styles.calcRange}>
          <label htmlFor={kindId} className={styles.muted}>
            {t.calcPlatform}
          </label>
          <select
            id={kindId}
            className={forms.select}
            value={kind}
            onChange={(event) => {
              const next = KINDS.find((k) => k === event.target.value);
              if (next !== undefined) setKind(next);
            }}
          >
            {KINDS.map((value) => (
              <option key={value} value={value}>
                {kindName(value)}
              </option>
            ))}
          </select>
        </div>
      )}
      <div className={styles.calcRange}>
        <label htmlFor={id} className={styles.muted}>
          {t.calcViews}
        </label>
        <input
          id={id}
          type="range"
          min={1000}
          max={200_000}
          step={1000}
          value={views}
          aria-valuetext={count(views)}
          onChange={(event) => {
            setViews(Number(event.currentTarget.value));
          }}
        />
        <div className={styles.rangeEnds} aria-hidden="true">
          <span>{count(1000)}</span>
          <span>{count(200_000)}</span>
        </div>
      </div>
      <Segmented
        label={t.calcPresets}
        options={PRESETS.map((value) => ({ value: String(value), label: count(value) }))}
        value={preset === undefined ? '' : String(preset)}
        fill
        onChange={(value) => {
          setViews(Number(value));
        }}
      />
      <div className={styles.calcSums}>
        <div>
          <p className={styles.small}>{t.calcViewsLabel}</p>
          <p className={styles.sum}>{count(views)}</p>
        </div>
        <div>
          <p className={styles.small}>{t.calcMoney}</p>
          <p className={[styles.sum, styles.accent].join(' ')} aria-live="polite">
            <bdi>{usd(earned(views, rate))}</bdi>
          </p>
        </div>
      </div>
      <p className={styles.small}>{t.calcNote({ rate: isolate(usd(rate, { price: true })) })}</p>
    </div>
  );
}

function Welcome({
  view,
  headingRef,
  onStart,
  onOpenAccounts,
}: {
  view: View;
  headingRef: React.RefObject<HTMLHeadingElement | null>;
  onStart: () => void;
  onOpenAccounts: () => void;
}) {
  const t = strings.earn.welcome;
  const rules = view.rules as EarnRules;
  const one = oneRate(rules);
  const rate = isolate(usd(one ?? topRate(rules), { price: true }));
  const threshold = isolate(usd(rules.thresholdMicro));
  const signedIn = view.cabinet !== null;
  // "No subscribers needed" is the lead's own words, so it is not a promise again.
  const promises: [string, string][] = [
    [t.promiseMoneyHead, t.promiseMoney({ threshold })],
    [t.promiseSimpleHead, t.promiseSimple],
  ];
  const steps: [IconName, string, string][] = [
    ['video', t.step1Head, t.step1],
    ['link', t.step2Head, t.step2],
    ['coins', t.step3Head, t.step3({ days: rules.windowDays })],
  ];
  const faq: [string, string][] = [
    [t.faq1q, t.faq1a],
    [t.faq2q, t.faq2a({ threshold })],
    [t.faq3q, t.faq3a],
  ];
  return (
    <Screen
      title={strings.earn.title}
      headingRef={headingRef}
      className={styles.screen}
      aside={<HelpTip label={strings.earn.title}>{strings.earn.helpTip}</HelpTip>}
    >
      <div className={styles.hero}>
        <div className={styles.heroText}>
          {/* Tags follow the title's words, never a line above it. */}
          <p className={styles.heroTitle}>
            {t.title}{' '}
            <span className={styles.heroTag}>
              {view.cabinet?.tester === true && <Tag>{strings.earn.tester}</Tag>}
            </span>
          </p>
          <p className={styles.lead}>{one === null ? t.leadUpTo({ rate }) : t.lead({ rate })}</p>
          <ul className={styles.promises}>
            {promises.map(([head, text]) => (
              <li key={head}>
                <Icon name="check" size={18} className={styles.accent} />
                <span>
                  <strong>{head}</strong> {text}
                </span>
              </li>
            ))}
          </ul>
          {view.problem === 'signInAgain' && (
            <Notice tone="warning">
              <p>{strings.earn.signInAgain}</p>
            </Notice>
          )}
          {/* Who can take part and who is paid, read before the button, not under it. */}
          <p className={styles.small}>{t.needsAccount}</p>
          <div className={styles.actions}>
            {signedIn ? (
              <Button variant="primary" size="large" onClick={onStart}>
                {t.start}
              </Button>
            ) : (
              <Button variant="primary" size="large" onClick={onOpenAccounts}>
                {strings.earn.signIn}
              </Button>
            )}
            <Button onClick={onStart}>{strings.earn.rules}</Button>
          </div>
        </div>
        <Calculator rules={rules} />
      </div>

      <section className={styles.block} aria-labelledby="earn-how">
        <h3 id="earn-how" className={styles.blockTitle}>
          {t.howTitle}
        </h3>
        <ol className={styles.steps}>
          {steps.map(([icon, head, text], index) => (
            <li key={head} className={styles.step}>
              <span className={styles.stepIcon}>
                <Icon name={icon} />
              </span>
              <p className={styles.stepHead}>
                {count(index + 1)}. {head}
              </p>
              <p className={styles.muted}>{text}</p>
            </li>
          ))}
        </ol>
      </section>

      <section className={styles.block} aria-labelledby="earn-faq">
        <h3 id="earn-faq" className={styles.blockTitle}>
          {t.faqTitle}
        </h3>
        <dl className={styles.faq}>
          {faq.map(([q, a]) => (
            <div key={q}>
              <dt>{q}</dt>
              <dd className={styles.muted}>{a}</dd>
            </div>
          ))}
        </dl>
      </section>
    </Screen>
  );
}

function coinList(rules: EarnRules): string {
  const seen = [...new Set(rules.payouts.map((p) => p.coin))];
  return new Intl.ListFormat(numberLocale(), { type: 'conjunction' }).format(seen);
}

function RulesPage({
  rules,
  cabinet,
  headingRef,
  onBack,
  onJoined,
  onOpenAccounts,
}: {
  rules: EarnRules;
  cabinet: EarnCabinet | null;
  headingRef: React.RefObject<HTMLHeadingElement | null>;
  onBack: () => void;
  onJoined: () => void;
  onOpenAccounts: () => void;
}) {
  const t = strings.earn.rulesPage;
  const one = oneRate(rules);
  const threshold = isolate(usd(rules.thresholdMicro));
  const [adult, setAdult] = useState(cabinet?.adult ?? false);
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  const needsJoin =
    cabinet !== null && (!cabinet.joined || (cabinet.acceptedTerms ?? 0) < rules.terms);
  const join = async () => {
    setBusy(true);
    setRefusal(null);
    const answer = await ipc.earnJoin(rules.terms, adult).catch(() => null);
    setBusy(false);
    if (answer === null) {
      setRefusal(t.joinUnreachable);
      return;
    }
    switch (answer.result) {
      case 'joined':
        putEarn(answer.view);
        onJoined();
        return;
      case 'newTerms':
        putEarn(answer.view);
        setRefusal(t.joinNewTerms);
        return;
      case 'closed':
        setRefusal(t.joinClosed);
        return;
      case 'blocked':
        setRefusal(t.joinBlocked);
        return;
      case 'signedOut':
      case 'signInAgain':
        setRefusal(t.joinSignIn);
        return;
      case 'unreachable':
        setRefusal(t.joinUnreachable);
    }
  };
  const can = [t.can1, t.can2, t.can3, t.can4];
  const cannot = [t.cannot1, t.cannot2, t.cannot3, t.cannot4];
  const musts: [string, string, string][] = [
    [t.must1Head, t.must1, t.must1Sample],
    [t.must2Head, t.must2, t.must2Sample],
    [t.must3Head, t.must3, t.must3Sample({ brand: strings.brand.name })],
  ];
  const pay: [IconName, string, string][] = [
    ['clock', t.pay1Head({ days: rules.windowDays }), t.pay1],
    one === null
      ? ['coins', t.pay2HeadKinds, t.pay2Kinds({ rates: rateList(rules) })]
      : ['coins', t.pay2Head({ rate: isolate(usd(one, { price: true })) }), t.pay2],
    ['shield', t.pay3Head({ days: rules.holdDays }), t.pay3],
    [
      'wallet',
      t.pay4Head({ threshold }),
      rules.payouts.length > 0 ? t.pay4({ coins: coinList(rules) }) : t.pay4None,
    ],
    ['account', t.pay5Head, t.pay5],
    ['refresh', t.pay6Head, t.pay6],
  ];
  return (
    <Screen
      title={strings.earn.rules}
      headingRef={headingRef}
      className={styles.screen}
      onBack={onBack}
      top={
        <button type="button" className={styles.back} onClick={onBack}>
          <Icon name="back" size={18} mirror />
          {strings.earn.title}
        </button>
      }
    >
      <p className={styles.lead}>{t.lead}</p>
      <div className={styles.pair}>
        <Panel title={t.can} icon={<Icon name="check" />}>
          <ul className={styles.marks}>
            {can.map((item) => (
              <li key={item}>
                <Icon name="check" size={18} className={styles.accent} />
                <span>{item}</span>
              </li>
            ))}
          </ul>
        </Panel>
        <Panel title={t.cannot} icon={<Icon name="x" />}>
          <ul className={styles.marks}>
            {cannot.map((item) => (
              <li key={item}>
                <Icon name="x" size={18} className={styles.danger} />
                <span>{item}</span>
              </li>
            ))}
          </ul>
        </Panel>
      </div>

      <section className={styles.block} aria-labelledby="earn-must">
        <h3 id="earn-must" className={styles.blockTitle}>
          {t.mustTitle}
        </h3>
        <ol className={styles.musts}>
          {musts.map(([head, text, sample], index) => (
            <li key={head} className={styles.must}>
              <span className={styles.mustNumber} aria-hidden="true">
                {count(index + 1)}
              </span>
              <p className={styles.stepHead}>{head}</p>
              <p className={styles.muted}>{text}</p>
              <p className={styles.sample}>{sample}</p>
            </li>
          ))}
        </ol>
      </section>

      <section className={styles.block} aria-labelledby="earn-pay">
        <h3 id="earn-pay" className={styles.blockTitle}>
          {t.payTitle}
        </h3>
        <ul className={styles.payList}>
          {pay.map(([icon, head, text]) => (
            <li key={icon} className={styles.payItem}>
              <span className={styles.stepIcon}>
                <Icon name={icon} />
              </span>
              <p className={styles.stepHead}>{head}</p>
              <p className={styles.muted}>{text}</p>
            </li>
          ))}
        </ul>
      </section>

      <Notice tone="warning" live={false}>
        <p>{t.fraud}</p>
      </Notice>

      {cabinet === null ? (
        <div className={styles.actions}>
          <Button variant="primary" onClick={onOpenAccounts}>
            {strings.earn.signIn}
          </Button>
        </div>
      ) : (
        needsJoin && (
          <div className={styles.join}>
            <Choice
              type="checkbox"
              title={t.adult}
              tip={t.adultHint}
              checked={adult}
              onChange={(event) => {
                setAdult(event.currentTarget.checked);
              }}
            />
            {refusal !== null && (
              <Notice tone="danger">
                <p>{refusal}</p>
              </Notice>
            )}
            <div className={styles.actions}>
              <Button
                variant="primary"
                aria-disabled={busy || undefined}
                onClick={() => {
                  if (!busy) void join();
                }}
              >
                {t.agree}
              </Button>
              <span className={styles.small}>{t.version({ version: count(rules.terms) })}</span>
            </div>
          </div>
        )
      )}
    </Screen>
  );
}

function kindLabel(kind: EarnLine['kind']): string {
  const c = strings.earn.cabinet;
  switch (kind) {
    case 'earn':
      return c.kindEarn;
    case 'adjust':
      return c.kindAdjust;
    case 'payout':
      return c.kindPayout;
    case 'refund':
      return c.kindRefund;
    case 'void':
      return c.kindVoid;
  }
}

function signed(micro: number): string {
  return micro > 0 ? `+${usd(micro)}` : usd(micro);
}

function Cabinet({
  rules,
  cabinet,
  outdated,
  headingRef,
  onRules,
}: {
  rules: EarnRules;
  cabinet: EarnCabinet;
  outdated: boolean;
  headingRef: React.RefObject<HTMLHeadingElement | null>;
  onRules: () => void;
}) {
  const t = strings.earn.cabinet;
  const whyId = useId();
  const [paying, setPaying] = useState(false);
  const left = Math.max(0, cabinet.thresholdMicro - cabinet.availableMicro);
  const least = Math.min(...rules.payouts.map((p) => leastFor(p, rules)));
  // Why Withdraw cannot be pressed now, or null when it can.
  const why =
    cabinet.status !== 'active'
      ? null
      : rules.payouts.length === 0
        ? t.withdrawNoCoins
        : openPayout(cabinet) !== undefined
          ? t.withdrawOpen
          : outdated
            ? t.withdrawRules
            : null;
  const canPay = cabinet.status === 'active' && why === null && cabinet.availableMicro >= least;
  const progress = Math.min(
    100,
    Math.floor((cabinet.availableMicro / cabinet.thresholdMicro) * 100),
  );
  const views = countingViews(cabinet);
  return (
    <Screen
      title={strings.earn.title}
      headingRef={headingRef}
      className={styles.screen}
      aside={
        <>
          {cabinet.tester && <Tag>{strings.earn.tester}</Tag>}
          <HelpTip label={strings.earn.title}>{strings.earn.helpTip}</HelpTip>
        </>
      }
      actions={<Button onClick={onRules}>{strings.earn.rules}</Button>}
    >
      <p className={styles.subtitle}>{strings.earn.subtitle}</p>
      {cabinet.status === 'blocked' && (
        <Notice tone="danger">
          <p>{t.blocked}</p>
        </Notice>
      )}
      {outdated && (
        <Notice tone="warning">
          <p>{strings.earn.rulesPage.newTerms}</p>
          <Button size="small" onClick={onRules}>
            {strings.earn.rulesPage.readNew}
          </Button>
        </Notice>
      )}
      <NextStep cabinet={cabinet} />

      <section className={styles.totals} aria-label={t.totals}>
        <div className={[styles.total, styles.balance].join(' ')}>
          <p className={styles.small}>{t.balance}</p>
          <div className={styles.balanceRow}>
            <p className={styles.big}>
              <bdi>{usd(cabinet.balanceMicro)}</bdi>
            </p>
            <Button
              size="small"
              variant={canPay ? 'primary' : 'secondary'}
              disabled={!canPay}
              aria-describedby={why === null ? undefined : whyId}
              onClick={() => {
                setPaying(true);
              }}
            >
              <Icon name="wallet" size={16} />
              {t.withdraw}
            </Button>
          </div>
          <ProgressBar value={progress} label={t.payoutProgress} />
          <p className={styles.small}>
            {left > 0 ? t.toPayout({ left: isolate(usd(left)) }) : t.canWithdraw}
          </p>
          {why !== null && (
            <p id={whyId} className={styles.small}>
              {why}
            </p>
          )}
        </div>
        <div className={styles.total}>
          <p className={styles.small}>{t.pending}</p>
          <p className={styles.big}>
            <bdi>{usd(cabinet.pendingMicro)}</bdi>
          </p>
          <p className={styles.small}>{t.pendingNote({ days: rules.holdDays })}</p>
        </div>
        <div className={styles.total}>
          <p className={styles.small}>{t.views({ days: rules.windowDays })}</p>
          <p className={styles.big}>{count(views)}</p>
          <p className={styles.small}>{views > 0 ? '' : t.viewsNone}</p>
        </div>
        <div className={styles.total}>
          <p className={styles.small}>{t.paid}</p>
          <p className={styles.big}>
            <bdi>{usd(cabinet.paidMicro)}</bdi>
          </p>
          <p className={styles.small}>
            {cabinet.payingMicro > 0
              ? t.paying({ amount: isolate(usd(cabinet.payingMicro)) })
              : cabinet.paidMicro > 0
                ? ''
                : t.paidNone}
          </p>
        </div>
      </section>

      <div className={styles.columns}>
        <div className={styles.column}>
          <VideosPanel cabinet={cabinet} windowDays={rules.windowDays} />
          <Panel title={t.history} count={cabinet.lines.length}>
            {cabinet.lines.length === 0 ? (
              <p className={styles.muted}>{t.historyEmpty}</p>
            ) : (
              <ul className={styles.lines}>
                {cabinet.lines.map((line) => (
                  <li key={line.id} className={styles.line}>
                    <span className={styles.lineWhat}>
                      <span>{kindLabel(line.kind)}</span>
                      {line.reason !== '' && (
                        <span className={styles.small}>
                          <bdi>{line.reason}</bdi>
                        </span>
                      )}
                    </span>
                    <span className={styles.small}>
                      {shortWhen(new Date(line.at * 1000).toISOString())}
                    </span>
                    <span
                      className={[styles.amount, line.amountMicro > 0 && styles.plus]
                        .filter(Boolean)
                        .join(' ')}
                    >
                      <bdi>{signed(line.amountMicro)}</bdi>
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>
        <div className={styles.column}>
          <div
            className={[
              styles.setup,
              (cabinet.channels.length === 0 || cabinet.videos.length === 0) && styles.setupFirst,
            ]
              .filter(Boolean)
              .join(' ')}
          >
            {cabinet.link !== null && <LinkPanel link={cabinet.link} />}
            <ChannelsPanel cabinet={cabinet} />
          </div>
          <PayoutsPanel cabinet={cabinet} />
          <Panel title={t.coins}>
            {rules.payouts.length === 0 ? (
              <p className={styles.muted}>{t.coinsNone}</p>
            ) : (
              <ul className={styles.coins}>
                {rules.payouts.map((payout) => (
                  <li key={payout.id} className={styles.coin}>
                    <span>
                      <strong>{payout.coin}</strong> <bdi>{payout.network}</bdi>
                    </span>
                    <span className={styles.small}>
                      {t.coinFrom({ min: isolate(usd(payout.minMicro)) })}
                      {payout.memo && ` · ${t.coinMemo}`}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
          <Panel title={t.tips}>
            <ul className={styles.marks}>
              {[t.tip1, t.tip2, t.tip3].map((tip) => (
                <li key={tip}>
                  <Icon name="bulb" size={18} className={styles.accent} />
                  <span>{tip}</span>
                </li>
              ))}
            </ul>
          </Panel>
        </div>
      </div>
      {paying && (
        <PayoutDialog
          rules={rules}
          cabinet={cabinet}
          onClose={() => {
            setPaying(false);
          }}
        />
      )}
    </Screen>
  );
}
