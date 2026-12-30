import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { AccountSummary, PhoneLogin, Qr } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { localizeError, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './PhoneSignIn.module.css';
import { WaysNotice } from './SignInWays';
import { type Ways, deadEnd, useWays } from './useWays';

const p = strings.phoneSignIn;

/** What the window shows of a page: its host and path, without `https://`. */
function pageName(uri: string): string {
  try {
    const url = new URL(uri);
    return (url.host + url.pathname).replace(/\/$/, '');
  } catch {
    return uri;
  }
}

/** `m:ss`, in Latin digits like the code itself. */
function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${String(Math.floor(s / 60))}:${String(s % 60).padStart(2, '0')}`;
}

/** What a code window shows: the code, its page, its QR code and when it ends. */
export interface ShownCode {
  userCode: string;
  verificationUri: string;
  qr: Qr | null;
  /** RFC 3339. */
  expiresAt: string;
}

interface CodeWindowProps {
  title: string;
  qrLabel: string;
  steps: readonly [string, string, string];
  getting: string;
  /** Null while the code is being asked for. */
  code: ShownCode | null;
  /** Why asking for a code failed. */
  startError: string | null;
  /** Why the sign-in ended, in words. */
  failed: string | null;
  asking: boolean;
  /** Why it ended and what gets past it, in place of the dead code. */
  ended?: Ways | null;
  onNewCode: () => void;
  onClose: () => void;
}

/**
 * A sign-in from another device: a QR code of the page where the code is
 * typed, the code, how long it lasts, and a warning against codes sent by others. The
 * code stays in this window: it is not copied, shared or stored.
 */
export function CodeWindow({
  title,
  qrLabel,
  steps,
  getting,
  code,
  startError,
  failed,
  asking,
  ended = null,
  onNewCode,
  onClose,
}: CodeWindowProps) {
  const leadId = useId();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, []);
  const left = code === null ? 0 : (Date.parse(code.expiresAt) - now) / 1000;
  const expired = code !== null && left <= 0;
  const dead = expired || failed !== null;
  const page = code === null ? '' : pageName(code.verificationUri);
  return (
    <Dialog title={title} describedBy={leadId} onClose={onClose}>
      {ended !== null ? (
        <WaysNotice {...ended} buttons={null} />
      ) : code === null ? (
        startError === null ? (
          <Loading label={getting} />
        ) : (
          <WaysNotice
            title={strings.signInWays.offlineTitle}
            text={startError}
            buttons={null}
            failed={null}
          />
        )
      ) : (
        <div className={styles.body}>
          <div className={styles.top}>
            {code.qr !== null && (
              <svg
                className={[styles.qr, dead ? styles.dead : ''].join(' ')}
                viewBox={`0 0 ${String(code.qr.size)} ${String(code.qr.size)}`}
                role="img"
                aria-label={qrLabel}
                shapeRendering="crispEdges"
              >
                <rect className={styles.light} width={code.qr.size} height={code.qr.size} />
                <path className={styles.dark} d={code.qr.path} />
              </svg>
            )}
            {code.qr !== null && (
              <ol className={styles.steps} id={leadId}>
                {steps.map((step) => (
                  <li key={step}>{step}</li>
                ))}
              </ol>
            )}
          </div>
          <div className={styles.code}>
            <p className={styles.hint} id={code.qr === null ? leadId : undefined}>
              {(code.qr === null ? p.noQr : p.orType)({ page })}
            </p>
            <p className={[styles.value, dead ? styles.dead : ''].join(' ')} dir="ltr">
              {code.userCode}
            </p>
          </div>
          <p className={styles.warning}>
            <Icon name="shield" size={16} />
            {p.warning}
          </p>
          {dead ? (
            <Notice tone="warning">
              <p>{failed ?? p.expired}</p>
            </Notice>
          ) : (
            <p className={styles.hint} role="timer" aria-live="off">
              {p.timeLeft({ time: clock(left) })}
            </p>
          )}
        </div>
      )}
      <div className={forms.actions}>
        {ended?.buttons}
        {code === null && startError !== null && (
          <Button variant="primary" disabled={asking} onClick={onNewCode}>
            {strings.signInWays.retry}
          </Button>
        )}
        {ended === null && code !== null && dead && (
          <Button variant="primary" disabled={asking} onClick={onNewCode}>
            {p.newCode}
          </Button>
        )}
        <Button onClick={onClose}>{p.cancel}</Button>
      </div>
    </Dialog>
  );
}

/**
 * Microsoft sign-in from another device: a QR code of Microsoft's own page
 * and the code to type there. It starts only from a press in this window. Closing it
 * cancels the sign-in.
 */
export function PhoneSignIn({
  account,
  onClose,
}: {
  account: AccountSummary;
  onClose: () => void;
}) {
  const start = useCommand((requestId: string) => ipc.beginPhoneLogin(requestId));
  const cancel = useCommand((requestId: string, operationId: string) =>
    ipc.cancelLogin(operationId, requestId),
  );
  const [phone, setPhone] = useState<PhoneLogin | null>(null);
  const asked = useRef(false);

  const ask = () => {
    if (start.pending) return;
    void start.run().then((shown) => {
      if (shown !== undefined) setPhone(shown);
    });
  };
  useEffect(() => {
    // Once per opening (StrictMode runs effects twice; the core returns the same code).
    if (asked.current) return;
    asked.current = true;
    ask();
  });

  const running = phone !== null && account.loginOperationId === phone.operationId;
  // The status may reach this window after the code does: an attempt counts as ended
  // only once it was seen running.
  const [seen, setSeen] = useState<string | null>(null);
  if (running && seen !== phone.operationId) setSeen(phone.operationId);
  const ended = phone !== null && seen === phone.operationId && !running;
  // It ended with no error: an account was added or renewed, so the window is done. So it
  // is when only the nick is left: that has a window of its own.
  const done = ended && (account.loginError === null || account.nickSetup !== null);
  useEffect(() => {
    if (done) onClose();
  }, [done, onClose]);

  const failed = ended ? account.loginError : running ? account.loginPhoneError : null;
  const again = () => {
    setPhone(null);
    ask();
  };
  const ways = useWays(deadEnd(failed), again, undefined, 'normal');
  const close = () => {
    if (running && !cancel.pending) void cancel.run(phone.operationId);
    onClose();
  };
  return (
    <CodeWindow
      title={p.title}
      qrLabel={p.qrLabel}
      steps={[p.step1, p.step2, p.step3]}
      getting={p.getting}
      code={phone}
      startError={start.error}
      failed={failed === null ? null : localizeError(failed)}
      asking={start.pending}
      ended={ways}
      onNewCode={again}
      onClose={close}
    />
  );
}
