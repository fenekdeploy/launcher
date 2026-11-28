// Earn, stage 3: payouts in coins. The window "One form" (one form: the
// coin and network, how much, the wallet's address and, where the network has one,
// a memo, then what leaves the balance and what arrives) and the cabinet's list of
// payouts with their state, cancelling one that waits, and its transaction once a
// person sent it.
import { useId, useState, type SyntheticEvent } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Fact, Facts } from '../../components/Facts';
import forms from '../../components/forms.module.css';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { PickList } from '../../components/PickList';
import { Tag, type TagTone } from '../../components/Tag';
import type {
  EarnCabinet,
  EarnPayout,
  EarnPayoutDone,
  EarnRules,
  EarnWithdrawal,
  EarnWithdrawalState,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { shortWhen } from '../../lib/time';
import { putEarn } from './earnStore';
import { usd } from './money';
import { leastFor, parseDollars } from './payoutParts';
import styles from './Earn.module.css';

/** The longest address and memo the core sends. */
const MAX_ADDRESS = 100;
const MAX_MEMO = 64;
/** Coins that hold the dollar's price: what arrives is the dollars less the fee. */
const STABLE = new Set(['USDT', 'USDC']);

const TONES: Record<EarnWithdrawalState, TagTone> = {
  waiting: 'outline',
  sending: 'warning',
  sent: 'success',
  refused: 'neutral',
  cancelled: 'neutral',
};

/** Dollars to put in the field: cents, cut down, with a point. */
function typed(micro: number): string {
  const cents = Math.trunc(micro / 10_000);
  return `${String(Math.trunc(cents / 100))}.${String(cents % 100).padStart(2, '0')}`;
}

/** The interface's own words for what went wrong; null when it worked. */
function problemText(
  done: EarnPayoutDone,
  payout: EarnPayout | undefined,
  available: number,
  least: number,
): string | null {
  const p = strings.earn.payout.problem;
  switch (done.result) {
    case 'done':
      return null;
    case 'address':
      return p.address({ network: isolate(payout?.network ?? '') });
    case 'belowMinimum':
      return p.belowMinimum({ min: isolate(usd(least)) });
    case 'short':
      return p.short({ available: isolate(usd(available)) });
    case 'signedOut':
    case 'signInAgain':
      return strings.earn.signInAgain;
    default:
      return p[done.result];
  }
}

/** "One form": everything about one payout on one form. */
export function PayoutDialog({
  rules,
  cabinet,
  onClose,
}: {
  rules: EarnRules;
  cabinet: EarnCabinet;
  onClose: () => void;
}) {
  const t = strings.earn.payout;
  const hintId = useId();
  const coinLabel = useId();
  const problemId = useId();
  const [rail, setRail] = useState(rules.payouts[0]?.id ?? '');
  const [amount, setAmount] = useState(() => typed(cabinet.availableMicro));
  const [address, setAddress] = useState('');
  const [memo, setMemo] = useState('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const payout = rules.payouts.find((p) => p.id === rail);
  const least = payout === undefined ? rules.thresholdMicro : leastFor(payout, rules);
  const micro = parseDollars(amount);
  const fee = payout?.feeMicro ?? 0;
  const arrives = micro === null ? 0 : Math.max(0, micro - fee);
  const coin = payout?.coin ?? '';
  // What is wrong before anything is sent; the service checks it all again.
  const early =
    micro === null
      ? t.problem.amount
      : micro < least || micro <= fee
        ? t.problem.belowMinimum({ min: isolate(usd(least)) })
        : micro > cabinet.availableMicro
          ? t.problem.short({ available: isolate(usd(cabinet.availableMicro)) })
          : null;
  const ready = payout !== undefined && early === null && address.trim() !== '' && !busy;

  const submit = async (event: SyntheticEvent) => {
    event.preventDefault();
    if (!ready || micro === null) {
      if (early !== null && amount.trim() !== '') setProblem(early);
      return;
    }
    setBusy(true);
    setProblem(null);
    let done: EarnPayoutDone;
    try {
      done = await ipc.earnPayout(rail, address.trim(), memo.trim(), micro);
    } catch {
      done = { result: 'unreachable' };
    }
    setBusy(false);
    if (done.result === 'done') {
      putEarn(done.view);
      onClose();
      return;
    }
    setProblem(problemText(done, payout, cabinet.availableMicro, least));
  };

  return (
    <Dialog title={t.title} describedBy={hintId} onClose={onClose} closable={!busy}>
      <form
        className={styles.payoutForm}
        onSubmit={(event) => {
          void submit(event);
        }}
      >
        <p id={hintId} className={dialog.hint}>
          {t.hint({ available: isolate(usd(cabinet.availableMicro)) })}
        </p>
        <div className={styles.payoutField}>
          <span id={coinLabel} className={styles.addLabel}>
            {t.coin}
          </span>
          <PickList
            labelledBy={coinLabel}
            value={rail}
            disabled={busy}
            options={rules.payouts.map((p) => ({
              value: p.id,
              label: (
                <>
                  <strong>{p.coin}</strong> <bdi>{p.network}</bdi>
                </>
              ),
              text: `${p.coin} ${p.network}`,
            }))}
            onChange={(value) => {
              setRail(value);
              setMemo('');
              setProblem(null);
            }}
          />
        </div>
        <PayoutInput
          label={t.amount}
          value={amount}
          disabled={busy}
          inputMode="decimal"
          maxLength={12}
          invalid={problem !== null && early !== null}
          problemId={problemId}
          onChange={(value) => {
            setAmount(value);
            setProblem(null);
          }}
          after={
            <Button
              disabled={busy}
              onClick={() => {
                setAmount(typed(cabinet.availableMicro));
                setProblem(null);
              }}
            >
              {t.all}
            </Button>
          }
        />
        <PayoutInput
          label={t.address}
          value={address}
          disabled={busy}
          mono
          maxLength={MAX_ADDRESS}
          hint={
            <>
              {t.addressHint({ network: isolate(payout?.network ?? '') })}
              {cabinet.adult === false && ` ${t.parentHint}`}
            </>
          }
          onChange={(value) => {
            setAddress(value);
            setProblem(null);
          }}
        />
        {payout?.memo === true && (
          <PayoutInput
            label={t.memo}
            value={memo}
            disabled={busy}
            mono
            maxLength={MAX_MEMO}
            hint={t.memoHint}
            onChange={(value) => {
              setMemo(value);
              setProblem(null);
            }}
          />
        )}
        <div className={styles.payoutSum}>
          <Facts>
            <Fact term={t.total}>
              <bdi>{usd(micro ?? 0)}</bdi>
            </Fact>
            <Fact term={t.fee}>
              <bdi>{usd(-fee)}</bdi>
            </Fact>
            <Fact term={<strong>{t.arrives}</strong>}>
              <strong className={styles.accent}>
                {(STABLE.has(coin) ? t.arrivesStable : t.arrivesRate)({
                  amount: isolate(usd(arrives)),
                  coin,
                })}
              </strong>
            </Fact>
            <Fact term={t.when}>{t.whenText}</Fact>
          </Facts>
        </div>
        {problem !== null && (
          <Notice tone="warning">
            <p id={problemId}>{problem}</p>
          </Notice>
        )}
        <div className={[dialog.actions, styles.payoutActions].join(' ')}>
          <Button disabled={busy} onClick={onClose}>
            {t.cancel}
          </Button>
          <Button
            type="submit"
            variant="primary"
            aria-disabled={!ready || undefined}
            aria-describedby={problem === null ? undefined : problemId}
          >
            <Icon name="wallet" size={16} />
            {busy ? t.sending : t.send({ amount: isolate(usd(micro ?? 0)) })}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** One text field of the form, labelled, with its hint and an optional button after. */
function PayoutInput({
  label,
  value,
  disabled,
  hint,
  mono = false,
  maxLength,
  inputMode,
  invalid = false,
  problemId,
  after,
  onChange,
}: {
  label: string;
  value: string;
  disabled: boolean;
  hint?: React.ReactNode;
  mono?: boolean;
  maxLength: number;
  inputMode?: 'decimal';
  invalid?: boolean;
  problemId?: string;
  after?: React.ReactNode;
  onChange: (value: string) => void;
}) {
  const id = useId();
  const hintId = useId();
  const described = [hint === undefined ? null : hintId, invalid ? problemId : null]
    .filter(Boolean)
    .join(' ');
  return (
    <div className={styles.payoutField}>
      <label htmlFor={id} className={styles.addLabel}>
        {label}
      </label>
      <div className={styles.addRow}>
        <input
          id={id}
          className={[forms.input, mono && styles.mono].filter(Boolean).join(' ')}
          value={value}
          disabled={disabled}
          dir="ltr"
          spellCheck={false}
          autoComplete="off"
          autoCapitalize="off"
          maxLength={maxLength}
          inputMode={inputMode}
          aria-invalid={invalid || undefined}
          aria-describedby={described === '' ? undefined : described}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
        {after}
      </div>
      {hint !== undefined && (
        <p id={hintId} className={styles.small}>
          {hint}
        </p>
      )}
    </div>
  );
}

function when(at: number): string {
  return shortWhen(new Date(at * 1000).toISOString(), { time: 'always' });
}

/** An address shortened for the list: its start and end. */
function short(address: string): string {
  return address.length <= 16 ? address : `${address.slice(0, 8)}…${address.slice(-6)}`;
}

function PayoutRow({
  payout,
  busy,
  onCancel,
}: {
  payout: EarnWithdrawal;
  busy: boolean;
  onCancel: (id: number) => void;
}) {
  const t = strings.earn.payouts;
  return (
    <li className={styles.video}>
      <div className={styles.videoHead}>
        <span className={styles.videoTitle}>
          <bdi>{usd(payout.amountMicro)}</bdi>{' '}
          {payout.coin !== null && (
            <span className={styles.small}>
              {payout.coin} <bdi>{payout.network}</bdi>
            </span>
          )}
        </span>
        <Tag tone={TONES[payout.state]}>{t[payout.state]}</Tag>
      </div>
      <p className={styles.small}>
        {when(payout.done ?? payout.asked)}
        {payout.address !== '' && (
          <span title={payout.address}>
            {' · '}
            {t.to({ address: isolate(short(payout.address)) })}
          </span>
        )}
        {payout.feeMicro > 0 && ` · ${t.fee({ fee: isolate(usd(payout.feeMicro)) })}`}
      </p>
      {payout.state === 'sent' && payout.coinAmount !== null && (
        <p className={styles.small}>
          {t.sentAmount({ amount: isolate(payout.coinAmount), coin: payout.coin ?? '' })}
        </p>
      )}
      {payout.state === 'waiting' && <p className={styles.muted}>{t.waitingNote}</p>}
      {payout.state === 'sending' && <p className={styles.muted}>{t.sendingNote}</p>}
      {payout.state === 'refused' && (
        <p className={styles.muted}>{t.refusedNote({ note: isolate(payout.note) })}</p>
      )}
      {(payout.state === 'waiting' || payout.txUrl !== null) && (
        <div className={styles.actions}>
          {payout.state === 'waiting' && (
            <Button
              size="small"
              disabled={busy}
              onClick={() => {
                onCancel(payout.id);
              }}
            >
              <Icon name="x" size={16} />
              {t.cancel}
            </Button>
          )}
          {payout.txUrl !== null && (
            <Button
              size="small"
              variant="ghost"
              onClick={() => {
                if (payout.txUrl !== null) void ipc.earnOpenTx(payout.txUrl).catch(() => undefined);
              }}
            >
              <Icon name="link" size={16} />
              {t.tx}
            </Button>
          )}
        </div>
      )}
    </li>
  );
}

/** The payouts the player asked for, newest first. */
export function PayoutsPanel({ cabinet }: { cabinet: EarnCabinet }) {
  const t = strings.earn.payouts;
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<string | null>(null);
  const cancel = async (id: number) => {
    setBusy(true);
    setSaid(null);
    let done: EarnPayoutDone;
    try {
      done = await ipc.earnCancelPayout(id);
    } catch {
      done = { result: 'unreachable' };
    }
    setBusy(false);
    if (done.result === 'done') putEarn(done.view);
    else setSaid(problemText(done, undefined, cabinet.availableMicro, cabinet.thresholdMicro));
  };
  return (
    <Panel title={t.title} count={cabinet.payouts.length}>
      {said !== null && (
        <Notice tone="warning">
          <p>{said}</p>
        </Notice>
      )}
      {cabinet.payouts.length === 0 ? (
        <p className={styles.muted}>{t.empty}</p>
      ) : (
        <ul className={styles.videos}>
          {cabinet.payouts.map((payout) => (
            <PayoutRow
              key={payout.id}
              payout={payout}
              busy={busy}
              onCancel={(id) => {
                void cancel(id);
              }}
            />
          ))}
        </ul>
      )}
    </Panel>
  );
}
