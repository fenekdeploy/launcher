import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Fact, Facts } from '../../components/Facts';
import { Field } from '../../components/Field';
import forms from '../../components/forms.module.css';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Segmented } from '../../components/Segmented';
import { Switch } from '../../components/Switch';
import { Tag } from '../../components/Tag';
import type { ParentalRules, ParentalView, PlayersMods } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import settings from '../settings/SettingsView.module.css';
import { PinDialog } from './PinDialog';
import { RecoveryDialog } from './RecoveryDialog';
import { DAY_STEPS, LIMIT_STEPS, dayMinuteText, minutesText, useNow } from './time';
import styles from './Parental.module.css';

const t = strings.parental;

const PLAYERS_MODS: readonly PlayersMods[] = ['all', 'friends', 'pin'];

/** The parent's choice about other players' files, in words. */
function playersWord(value: PlayersMods): string {
  if (value === 'friends') return t.playersFriends;
  if (value === 'pin') return t.playersPin;
  return t.playersAll;
}
/** Two hours a day, what a new limit starts from. */
const FIRST_LIMIT = 120;
const FIRST_BEDTIME = { from: 21 * 60 + 30, to: 7 * 60 };

/** A select of minutes a day, 15 min to 8 h. */
function LimitSelect({
  label,
  value,
  disabled,
  onChange,
}: {
  label: string;
  value: number;
  disabled: boolean;
  onChange: (value: number) => void;
}) {
  return (
    <Field label={label}>
      {(props) => (
        <select
          {...props}
          className={[forms.select, settings.narrow].join(' ')}
          value={value}
          disabled={disabled}
          onChange={(event) => {
            onChange(Number(event.target.value));
          }}
        >
          {LIMIT_STEPS.map((step) => (
            <option key={step} value={step}>
              {minutesText(step)}
            </option>
          ))}
        </select>
      )}
    </Field>
  );
}

/** A select of a time of day, every 30 minutes. */
function DaySelect({
  label,
  value,
  disabled,
  onChange,
}: {
  label: string;
  value: number;
  disabled: boolean;
  onChange: (value: number) => void;
}) {
  return (
    <Field label={label}>
      {(props) => (
        <select
          {...props}
          className={[forms.select, settings.short].join(' ')}
          value={value}
          disabled={disabled}
          onChange={(event) => {
            onChange(Number(event.target.value));
          }}
        >
          {DAY_STEPS.map((step) => (
            <option key={step} value={step}>
              {dayMinuteText(step)}
            </option>
          ))}
        </select>
      )}
    </Field>
  );
}

/** Today's limit as one line: "1 h 20 min of 2 h". */
function todayLine(view: ParentalView): string {
  const weekend = [0, 6].includes(new Date().getDay());
  const limit = weekend ? view.rules.weekendMinutes : view.rules.weekdayMinutes;
  const used = minutesText(view.todayMinutes);
  if (limit === null) return `${used} · ${t.noLimit}`;
  return t.todayOf({ used, limit: minutesText(limit + view.extraMinutes) });
}

/**
 * Settings → For parents. Off: one line and "Set a PIN". On: what applies
 * today and "Change", which asks the PIN; then the rules can be changed until "Done".
 */
export function ParentalSettings({
  view,
  familyLink,
}: {
  view: ParentalView;
  /** Opens Microsoft Family Safety, the lock for the whole computer. */
  familyLink: () => void;
}) {
  const [asking, setAsking] = useState<'new' | 'enter' | 'recovery' | null>(null);
  const [triesLeft, setTriesLeft] = useState<number | null>(null);
  const [recovery, setRecovery] = useState<string | null>(null);
  // The recovery code typed for a forgotten PIN, the proof for the new one.
  const [proof, setProof] = useState('');
  const setPin = useCommand((requestId: string, pin: string) =>
    ipc.parentalSetPin({ proof, pin }, requestId),
  );
  const off = useCommand((requestId: string) => ipc.parentalOff({ pin: '' }, requestId));
  const unlock = useCommand((requestId: string, pin: string) =>
    ipc.parentalUnlock({ pin }, requestId),
  );
  const lock = useCommand((requestId: string) => ipc.parentalLock(requestId));
  const save = useCommand((requestId: string, rules: ParentalRules) =>
    ipc.parentalSetRules({ rules }, requestId),
  );
  const now = useNow();
  const unlocked = view.unlockedUntil !== null && Date.parse(view.unlockedUntil) > now;
  // Opened with the PIN, the settings close again as the parent leaves them: another
  // section, another screen, or (on a phone) the app put away, so a child handed the
  // phone or the computer finds them locked, not open for the rest of the ten minutes.
  const lockOnLeave = useRef<() => void>(() => undefined);
  useEffect(() => {
    lockOnLeave.current = unlocked ? () => void lock.run() : () => undefined;
  });
  useEffect(() => {
    const away = () => {
      if (document.visibilityState === 'hidden' && onPhone()) lockOnLeave.current();
    };
    document.addEventListener('visibilitychange', away);
    return () => {
      document.removeEventListener('visibilitychange', away);
      lockOnLeave.current();
    };
  }, []);
  const rules = view.rules;
  const change = (patch: Partial<ParentalRules>) => {
    void save.run({ ...rules, ...patch });
  };
  const busy = save.pending;

  const dialogs = (
    <>
      {asking !== null && (
        <PinDialog
          // A new dialog for each step, so digits typed for one never stay in the next.
          key={asking}
          mode={asking}
          triesLeft={triesLeft}
          waitUntil={view.waitUntil}
          pending={setPin.pending || unlock.pending}
          error={(asking === 'enter' ? unlock.error : setPin.error) ?? null}
          onClose={() => {
            setAsking(null);
            setTriesLeft(null);
            setProof('');
          }}
          onSubmit={(pin) => {
            if (asking === 'recovery') {
              // Checked with the new PIN, which the core takes only with a right code.
              setProof(pin);
              setAsking('new');
              return;
            }
            if (asking === 'new') {
              void setPin.run(pin).then((answer) => {
                if (answer === undefined) return;
                setAsking(null);
                setProof('');
                setRecovery(answer.code);
              });
              return;
            }
            void unlock.run(pin).then((answer) => {
              if (answer === undefined) return;
              if (!answer.ok) {
                setTriesLeft(answer.triesLeft);
                return;
              }
              setTriesLeft(null);
              setAsking(null);
            });
          }}
          onForgot={
            asking === 'enter'
              ? () => {
                  setTriesLeft(null);
                  setAsking('recovery');
                }
              : undefined
          }
        />
      )}
      {recovery !== null && (
        <RecoveryDialog
          code={recovery}
          onClose={() => {
            setRecovery(null);
          }}
        />
      )}
    </>
  );

  if (!view.on) {
    return (
      <Panel>
        <div className={styles.intro}>
          <span className={styles.badge} aria-hidden="true">
            <Icon name="shield" size={20} />
          </span>
          <span className={styles.introText}>
            <strong>
              {t.title} <HelpTip label={t.title}>{t.helpTip}</HelpTip>
            </strong>
            <span className={styles.muted}>{t.offText}</span>
          </span>
          <Button
            variant="primary"
            size="small"
            onClick={() => {
              setAsking('new');
            }}
          >
            <Icon name="key" size={16} />
            {t.setPin}
          </Button>
        </div>
        {dialogs}
      </Panel>
    );
  }

  if (!unlocked) {
    return (
      <Panel
        title={t.title}
        icon={<Icon name="shield" size={18} />}
        help={t.helpTip}
        aside={<Tag tone="success">{t.on}</Tag>}
        asideAtTitle
        action={
          <Button
            size="small"
            onClick={() => {
              setAsking('enter');
            }}
          >
            <Icon name="key" size={16} />
            {t.change}
          </Button>
        }
      >
        <Facts>
          <Fact term={t.today}>{todayLine(view)}</Fact>
          {rules.bedtime !== null && (
            <Fact term={t.bedtimeTitle}>
              <bdi dir="ltr">
                {dayMinuteText(rules.bedtime.from)}–{dayMinuteText(rules.bedtime.to)}
              </bdi>
            </Fact>
          )}
          <Fact term={t.chatTitle}>{rules.safeChat ? t.on : '—'}</Fact>
          {rules.playersMods !== 'all' && (
            <Fact term={t.playersTitle}>{playersWord(rules.playersMods)}</Fact>
          )}
        </Facts>
        {dialogs}
      </Panel>
    );
  }

  return (
    <>
      <Panel title={t.limitTitle} level={3} help={t.limitTip}>
        <Switch
          label={t.limitSwitch}
          checked={rules.weekdayMinutes !== null || rules.weekendMinutes !== null}
          pending={busy}
          onChange={(on) => {
            change(
              on
                ? { weekdayMinutes: FIRST_LIMIT, weekendMinutes: FIRST_LIMIT }
                : { weekdayMinutes: null, weekendMinutes: null },
            );
          }}
        />
        {(rules.weekdayMinutes !== null || rules.weekendMinutes !== null) && (
          <div className={settings.row}>
            <LimitSelect
              label={t.weekdays}
              value={rules.weekdayMinutes ?? FIRST_LIMIT}
              disabled={busy}
              onChange={(value) => {
                change({ weekdayMinutes: value });
              }}
            />
            <LimitSelect
              label={t.weekend}
              value={rules.weekendMinutes ?? FIRST_LIMIT}
              disabled={busy}
              onChange={(value) => {
                change({ weekendMinutes: value });
              }}
            />
          </div>
        )}
      </Panel>
      <Panel title={t.bedtimeTitle} level={3}>
        <Switch
          label={t.bedtimeSwitch}
          checked={rules.bedtime !== null}
          pending={busy}
          onChange={(on) => {
            change({ bedtime: on ? FIRST_BEDTIME : null });
          }}
        />
        {rules.bedtime !== null && (
          <div className={settings.row}>
            <DaySelect
              label={t.from}
              value={rules.bedtime.from}
              disabled={busy}
              onChange={(from) => {
                change({ bedtime: { from, to: rules.bedtime?.to ?? FIRST_BEDTIME.to } });
              }}
            />
            <DaySelect
              label={t.to}
              value={rules.bedtime.to}
              disabled={busy}
              onChange={(to) => {
                change({ bedtime: { from: rules.bedtime?.from ?? FIRST_BEDTIME.from, to } });
              }}
            />
          </div>
        )}
      </Panel>
      <Panel title={t.chatTitle} level={3}>
        <Switch
          label={t.chatSwitch}
          checked={rules.safeChat}
          pending={busy}
          onChange={(on) => {
            change({ safeChat: on });
          }}
        />
      </Panel>
      <Panel title={t.playersTitle} level={3} help={t.playersHelp}>
        <Segmented<PlayersMods>
          label={t.playersLabel}
          options={PLAYERS_MODS.map((value) => ({ value, label: playersWord(value) }))}
          value={rules.playersMods}
          pending={busy}
          onChange={(playersMods) => {
            change({ playersMods });
          }}
        />
      </Panel>
      {save.error !== null && <Notice tone="danger">{save.error}</Notice>}
      <Panel title={t.pinTitle} level={3}>
        <div className={styles.foot}>
          <span className={styles.muted}>
            {t.wholeComputer}{' '}
            <button type="button" className={styles.link} onClick={familyLink}>
              {t.microsoftFamily}
            </button>
          </span>
          <div className={styles.buttons}>
            <Button
              size="small"
              onClick={() => {
                setAsking('new');
              }}
            >
              {t.changePin}
            </Button>
            <Button
              variant="danger"
              size="small"
              aria-busy={off.pending || undefined}
              onClick={() => void off.run()}
            >
              {t.turnOff}
            </Button>
            <Button
              variant="primary"
              size="small"
              aria-busy={lock.pending || undefined}
              onClick={() => void lock.run()}
            >
              <Icon name="check" size={16} />
              {t.done}
            </Button>
          </div>
        </div>
      </Panel>
      {dialogs}
    </>
  );
}
