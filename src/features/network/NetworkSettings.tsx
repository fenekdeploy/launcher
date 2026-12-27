import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { ResetButton } from '../../components/ResetButton';
import { useSavePart } from '../../components/useSavePart';
import { useDraft } from '../../lib/useDraft';
import { useSettingsDefaults } from '../../lib/useSettingsDefaults';
import { ProgressBar } from '../../components/ProgressBar';
import { Switch } from '../../components/Switch';
import { useFocusBack } from '../../components/useFocusBack';
import forms from '../../components/forms.module.css';
import type { AppSnapshot, TrafficSummary, TrafficUsage } from '../../lib/contracts';
import { formatBytes, toInt } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { trafficTotal } from '../../lib/traffic';
import { useCommand } from '../../lib/useCommand';
import styles from './Network.module.css';

const t = strings.metered;
const MIB = 1024 * 1024;
/** How often the count refreshes while the section is open. */
const REFRESH_MS = 5000;
const SOURCES: (keyof TrafficUsage)[] = ['game', 'java', 'loaders', 'metadata', 'mods'];

/** "October 2026" for `2026-10`. */
function monthName(month: string): string {
  const [year, number] = month.split('-').map(Number);
  if (year === undefined || number === undefined) return month;
  return new Date(year, number - 1, 1).toLocaleDateString(numberLocale(), {
    year: 'numeric',
    month: 'long',
  });
}

/**
 * Metered connection settings and the traffic the launcher downloaded: the
 * switch and its limits, then this month by source, with earlier months on a press.
 */
export function NetworkSettings({ snapshot }: { snapshot: AppSnapshot }) {
  const { settings } = snapshot;
  const factory = useSettingsDefaults();
  const draft = useDraft({
    warn: String(settings.meteredWarnMib),
    limit: String(settings.monthlyLimitMib),
  });
  const { warn, limit } = draft.values;
  const toggle = useCommand((requestId: string, metered: boolean) =>
    ipc.setAppSettings({ metered }, requestId),
  );
  // Every value sent is an argument: useCommand keeps a request ID only for
  // a retry with the same ones.
  const update = useCommand(
    (requestId: string, patch: { meteredWarnMib?: number; monthlyLimitMib?: number }) =>
      ipc.setAppSettings(patch, requestId),
  );
  const disabled = !settings.writable;

  // A number the launcher can't take is said under the fields and never sent: one typed is
  // said at once, an emptied one only on Save, as it is on its way to another. An empty
  // monthly limit is no limit.
  const [emptyRefused, setEmptyRefused] = useState(false);
  const errorId = useId();
  const limitText = limit.trim() === '' ? '0' : limit;
  const badWarn = Number.isNaN(toInt(warn)) && (warn.trim() !== '' || emptyRefused);
  const badLimit = Number.isNaN(toInt(limitText));

  // The limits go with the section's bar, only those changed; the switch
  // applies at once.
  const store = async (): Promise<boolean> => {
    if (!draft.dirty) return true;
    if (update.pending || disabled) return false;
    if (Number.isNaN(toInt(warn)) || badLimit) {
      setEmptyRefused(true);
      return false;
    }
    const sent = { ...draft.values };
    const done = await update.run({
      ...(draft.changed('warn') ? { meteredWarnMib: toInt(warn) } : {}),
      ...(draft.changed('limit') ? { monthlyLimitMib: toInt(limitText) } : {}),
    });
    if (done === undefined) return false;
    draft.settle(sent);
    return true;
  };
  const part = useSavePart(
    { dirty: draft.dirty, pending: update.pending, error: update.error },
    {
      save: store,
      discard: () => {
        draft.discard();
        setEmptyRefused(false);
        update.reset();
      },
    },
  );
  // Saving keeps the fields as they are (a disabled control drops the focus), but they
  // do not change until it is done.
  const edit = (patch: Partial<typeof draft.values>) => {
    if (update.pending) return;
    setEmptyRefused(false);
    draft.set(patch);
  };
  const describedBy = (hint: string | undefined, bad: boolean) =>
    [hint, bad ? errorId : undefined].filter(Boolean).join(' ') || undefined;
  const factoryWarn = factory === null ? null : String(factory.meteredWarnMib);
  const factoryLimit = factory === null ? null : String(factory.monthlyLimitMib);

  return (
    <>
      <Panel>
        <Switch
          label={t.toggle}
          hint={t.toggleHint}
          checked={settings.metered}
          disabled={disabled}
          pending={toggle.pending}
          onChange={(metered) => void toggle.run(metered)}
        />
        {toggle.error !== null && <Notice tone="danger">{toggle.error}</Notice>}
        <form
          className={styles.form}
          noValidate
          onSubmit={(event) => {
            event.preventDefault();
            part.submit();
          }}
        >
          <div className={styles.fields}>
            <Field
              label={t.warn}
              hint={t.warnHint}
              reset={
                factoryWarn !== null &&
                warn !== factoryWarn && (
                  <ResetButton
                    value={factoryWarn}
                    disabled={disabled}
                    pending={update.pending}
                    onReset={() => {
                      edit({ warn: factoryWarn });
                    }}
                  />
                )
              }
            >
              {(props) => (
                <input
                  {...props}
                  className={[forms.input, styles.number].join(' ')}
                  type="number"
                  inputMode="numeric"
                  min={0}
                  dir="ltr"
                  value={warn}
                  disabled={disabled}
                  readOnly={update.pending}
                  aria-invalid={badWarn || undefined}
                  aria-describedby={describedBy(props['aria-describedby'], badWarn)}
                  onChange={(event) => {
                    edit({ warn: event.target.value });
                  }}
                />
              )}
            </Field>
            <Field
              label={t.limit}
              hint={t.limitHint}
              reset={
                factoryLimit !== null &&
                limit !== factoryLimit && (
                  <ResetButton
                    value={factoryLimit}
                    disabled={disabled}
                    pending={update.pending}
                    onReset={() => {
                      edit({ limit: factoryLimit });
                    }}
                  />
                )
              }
            >
              {(props) => (
                <input
                  {...props}
                  className={[forms.input, styles.number].join(' ')}
                  type="number"
                  inputMode="numeric"
                  min={0}
                  dir="ltr"
                  value={limit}
                  disabled={disabled}
                  readOnly={update.pending}
                  aria-invalid={badLimit || undefined}
                  aria-describedby={describedBy(props['aria-describedby'], badLimit)}
                  onChange={(event) => {
                    edit({ limit: event.target.value });
                  }}
                />
              )}
            </Field>
          </div>
          {(badWarn || badLimit) && (
            <div id={errorId}>
              <Notice tone="danger">{t.wholeNumber}</Notice>
            </div>
          )}
          {/* Enter in a field saves the section, as the bar's Save does. */}
          <button type="submit" hidden />
        </form>
      </Panel>
      <Traffic limitMib={settings.monthlyLimitMib} />
    </>
  );
}

/** This month's traffic by source, earlier months, and resetting the count. */
function Traffic({ limitMib }: { limitMib: number }) {
  const [traffic, setTraffic] = useState<TrafficSummary | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [earlierShown, setEarlierShown] = useState(false);
  const reset = useCommand((requestId: string) => ipc.resetTraffic(requestId));
  const earlierId = useId();
  // The question replaces Reset the count: the focus comes back to it when it closes.
  const resetButton = useRef<HTMLButtonElement>(null);
  useFocusBack(confirming, resetButton);

  const reload = useCallback(() => {
    ipc
      .getTraffic()
      .then((found) => {
        setTraffic(found);
        setLoadError(null);
      })
      .catch((error: unknown) => {
        setLoadError(describeIpcError(error));
      });
  }, []);
  useEffect(() => {
    reload();
    const timer = setInterval(reload, REFRESH_MS);
    return () => {
      clearInterval(timer);
    };
  }, [reload]);

  const used = traffic === null ? 0 : trafficTotal(traffic.thisMonth);
  const limitBytes = limitMib * MIB;

  return (
    <Panel title={t.usage} level={3} help={t.notCounted}>
      {loadError !== null && <Notice tone="danger">{loadError}</Notice>}
      {traffic !== null && (
        <>
          <p className={styles.used}>
            {limitMib > 0
              ? t.usedOfLimit({ used: formatBytes(used), limit: formatBytes(limitBytes) })
              : t.used({ used: formatBytes(used) })}
          </p>
          {limitMib > 0 && (
            <ProgressBar
              className={used > limitBytes ? styles.over : undefined}
              value={Math.min(used, limitBytes)}
              max={limitBytes}
              label={t.usage}
            />
          )}
          <ul className={styles.sources}>
            {SOURCES.map((source) => (
              <li key={source} className={styles.source}>
                <span>{t.sources[source]}</span>
                {/* Each source's share of the month; its size says the same in words. */}
                <span aria-hidden="true">
                  <ProgressBar
                    value={traffic.thisMonth[source]}
                    max={used > 0 ? used : 1}
                    label={t.sources[source]}
                  />
                </span>
                <span className={styles.size}>{formatBytes(traffic.thisMonth[source])}</span>
              </li>
            ))}
          </ul>
          <div className={styles.actions}>
            {traffic.earlier.length > 0 && (
              <Button
                size="small"
                aria-expanded={earlierShown}
                aria-controls={earlierId}
                onClick={() => {
                  setEarlierShown(!earlierShown);
                }}
              >
                {t.earlier}
              </Button>
            )}
            {!confirming && (
              <Button
                ref={resetButton}
                variant="ghost"
                size="small"
                onClick={() => {
                  setConfirming(true);
                }}
              >
                {t.reset}
              </Button>
            )}
          </div>
          {traffic.earlier.length > 0 && (
            <ul id={earlierId} className={styles.sources} hidden={!earlierShown}>
              {traffic.earlier.map((month) => (
                <li key={month.month} className={styles.month}>
                  <span>{monthName(month.month)}</span>
                  <span className={styles.size}>{formatBytes(month.bytes)}</span>
                </li>
              ))}
            </ul>
          )}
          {confirming && (
            <Confirm
              label={t.reset}
              text={t.confirmReset}
              action={t.reset}
              cancel={t.cancel}
              pending={reset.pending}
              onYes={() => {
                void reset.run().then((found) => {
                  setConfirming(false);
                  if (found) setTraffic(found);
                });
              }}
              onNo={() => {
                setConfirming(false);
              }}
            />
          )}
          {reset.error !== null && <Notice tone="danger">{reset.error}</Notice>}
        </>
      )}
    </Panel>
  );
}
