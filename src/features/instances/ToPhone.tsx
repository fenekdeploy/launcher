import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import forms from '../../components/forms.module.css';
import type { GiveCode, GiveEvent, InstanceSummary } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc, onTransferGive } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { RememberedPhones } from './FromComputer';
import styles from './ToPhone.module.css';

const t = strings.toPhone;

/** `m:ss`, in Latin digits. */
function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${String(Math.floor(s / 60))}:${String(s % 60).padStart(2, '0')}`;
}

/** How a code ended, in words; null while it is alive. */
function ending(phase: GiveEvent['phase'], name: string): string | null {
  switch (phase) {
    case 'done':
      return t.done({ name });
    case 'declined':
      return t.declined;
    case 'expired':
      return t.expired;
    case 'dropped':
      return t.dropped;
    case 'wrong_secrets':
      return t.wrongSecrets;
    default:
      return null;
  }
}

/**
 * "To the phone": a QR code for the phone's camera, then "Give to the phone
 * …?" when a phone came with it, then the bar. The code stays in this window: it is
 * not copied, shared or stored. Closing the window ends the code and a transfer.
 */
export function ToPhone({ instance, onClose }: { instance: InstanceSummary; onClose: () => void }) {
  const leadId = useId();
  const [code, setCode] = useState<GiveCode | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [event, setEvent] = useState<GiveEvent | null>(null);
  const [phone, setPhone] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const [now, setNow] = useState(() => Date.now());
  const closed = useRef(false);

  useEffect(
    () =>
      onTransferGive((next) => {
        if (next.phase === 'asking') setPhone(next.phone);
        setEvent(next);
      }),
    [],
  );

  useEffect(() => {
    let live = true;
    ipc
      .transferGiveStart(instance.id)
      .then((shown) => {
        if (live) setCode(shown);
      })
      .catch((e: unknown) => {
        if (live) setError(describeIpcError(e));
      });
    return () => {
      live = false;
    };
  }, [instance.id, round]);

  useEffect(() => {
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, []);

  const close = () => {
    if (!closed.current) {
      closed.current = true;
      void ipc.transferGiveStop().catch(() => undefined);
    }
    onClose();
  };

  const phase = event?.phase ?? 'waiting';
  const ended = ending(phase, isolate(instance.displayName));
  const left = code === null ? 0 : (Date.parse(code.expiresAt) - now) / 1000;
  const waiting = code !== null && phase === 'waiting' && left > 0;
  const answer = (give: boolean) => {
    // The question goes at once; the next event says what came of it.
    setEvent({ phase: give ? 'sending' : 'declined', phone: null, bytes: 0, totalBytes: 0 });
    void ipc.transferGiveAnswer(give).catch(() => undefined);
  };

  if (phase === 'asking') {
    return (
      <Dialog
        title={t.askTitle}
        describedBy={leadId}
        onClose={() => {
          answer(false);
        }}
      >
        <p id={leadId}>
          {t.ask({ phone: isolate(phone ?? ''), name: isolate(instance.displayName) })}
        </p>
        <div className={forms.actions}>
          <Button
            variant="primary"
            onClick={() => {
              answer(true);
            }}
          >
            {t.give}
          </Button>
          <Button
            onClick={() => {
              answer(false);
            }}
          >
            {t.no}
          </Button>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      title={t.title({ name: isolate(instance.displayName) })}
      describedBy={leadId}
      onClose={close}
    >
      {phase === 'sending' ? (
        <div role="status" className={styles.body} id={leadId}>
          <p>
            {t.sending({
              done: formatBytes(event?.bytes ?? 0),
              total: formatBytes(event?.totalBytes ?? 0),
            })}
          </p>
          <ProgressBar
            value={event === null || event.totalBytes === 0 ? null : event.bytes}
            max={event?.totalBytes ?? 0}
            label={t.action}
          />
        </div>
      ) : ended !== null ? (
        <Notice tone={phase === 'done' ? 'info' : 'warning'}>
          <p id={leadId}>{ended}</p>
        </Notice>
      ) : code === null ? (
        error === null ? (
          <Loading label={t.preparing} />
        ) : (
          <Notice tone="danger">
            <p id={leadId}>{error}</p>
          </Notice>
        )
      ) : (
        <div className={styles.body}>
          <div className={styles.top}>
            <svg
              className={[styles.qr, waiting ? '' : styles.dead].join(' ')}
              viewBox={`0 0 ${String(code.qr.size)} ${String(code.qr.size)}`}
              role="img"
              aria-label={t.qrLabel}
              shapeRendering="crispEdges"
            >
              <rect className={styles.light} width={code.qr.size} height={code.qr.size} />
              <path className={styles.dark} d={code.qr.path} />
            </svg>
            <ol className={styles.steps} id={leadId}>
              <li>{t.step1}</li>
              <li>{t.step2}</li>
              <li>{t.step3}</li>
            </ol>
          </div>
          <p className={styles.note}>
            <Icon name="info" size={16} />
            {t.sameWifi}
          </p>
          <RememberedPhones instanceId={instance.id} round={round} />
          {left <= 0 && (
            <Notice tone="warning">
              <p>{t.expired}</p>
            </Notice>
          )}
        </div>
      )}
      <div className={forms.actions}>
        {phase === 'sending' ? (
          <Button onClick={close}>{t.stop}</Button>
        ) : (
          <>
            {((ended !== null && phase !== 'done') ||
              error !== null ||
              (code !== null && left <= 0)) && (
              <Button
                variant="primary"
                onClick={() => {
                  setCode(null);
                  setError(null);
                  setEvent(null);
                  setPhone(null);
                  setRound((n) => n + 1);
                }}
              >
                {t.newCode}
              </Button>
            )}
            <Button onClick={close}>{t.close}</Button>
          </>
        )}
        {phase !== 'sending' && ended === null && code !== null && left > 0 && (
          // In the far corner, level with the buttons.
          <p className={[styles.hint, styles.timer].join(' ')} role="timer" aria-live="off">
            {t.timeLeft({ time: clock(left) })}
          </p>
        )}
      </div>
    </Dialog>
  );
}
