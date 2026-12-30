import { useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import forms from '../../components/forms.module.css';
import { onPhone } from '../instances/onPhone';
import { Notice } from '../../components/Notice';
import { numberLocale, strings } from '../../lib/strings';
import { recoveryReady, useNow } from './time';
import styles from './Parental.module.css';

const t = strings.parental;

/** 4 to 6 digits, nothing else. */
export const PIN = /^[0-9]{4,6}$/;

/** Keeps only digits, at most six. */
function digits(value: string): string {
  return value.replace(/[^0-9]/g, '').slice(0, 6);
}

/** A field for a PIN: hidden digits, the phone's number pad. */
function PinInput({
  label,
  value,
  onChange,
  inputRef,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  inputRef?: React.Ref<HTMLInputElement>;
}) {
  const id = useId();
  return (
    <div className={styles.pinField}>
      <label htmlFor={id}>{label}</label>
      <span className={styles.pinBox}>
        {onPhone() && (
          <span className={styles.cells} dir="ltr" aria-hidden="true">
            {[0, 1, 2, 3, 4, 5].map((at) => (
              <span
                key={at}
                className={styles.cell}
                data-extra={at > 3 || undefined}
                data-filled={at < value.length || undefined}
                data-next={at === Math.min(value.length, 5) || undefined}
              />
            ))}
          </span>
        )}
        <input
          ref={inputRef}
          id={id}
          className={[forms.input, styles.pin].join(' ')}
          type="password"
          inputMode="numeric"
          autoComplete="off"
          maxLength={6}
          dir="ltr"
          value={value}
          onChange={(event) => {
            onChange(digits(event.target.value));
          }}
        />
      </span>
    </div>
  );
}

/** A recovery code: letters and digits in groups, as it was written down. */
function RecoveryInput({
  value,
  onChange,
  inputRef,
}: {
  value: string;
  onChange: (value: string) => void;
  inputRef?: React.Ref<HTMLInputElement>;
}) {
  const id = useId();
  return (
    <div className={styles.pinField}>
      <label htmlFor={id}>{t.recoveryEnter}</label>
      <input
        ref={inputRef}
        id={id}
        className={forms.input}
        autoComplete="off"
        spellCheck={false}
        maxLength={24}
        dir="ltr"
        value={value}
        onChange={(event) => {
          onChange(event.target.value.toUpperCase().replace(/[^A-Z0-9 -]/g, ''));
        }}
      />
    </div>
  );
}

/**
 * The parent's PIN: a new one typed twice, the one set asked before a rule
 * changes, or the recovery code when it was forgotten. Wrong tries count down; past
 * five the core makes the next one wait.
 */
export function PinDialog({
  mode,
  triesLeft = null,
  waitUntil = null,
  error = null,
  pending = false,
  onSubmit,
  onForgot,
  onClose,
}: {
  mode: 'new' | 'enter' | 'recovery';
  /** Tries before the wait, after a wrong PIN. */
  triesLeft?: number | null;
  waitUntil?: string | null;
  error?: string | null;
  pending?: boolean;
  onSubmit: (pin: string) => void;
  onForgot?: (() => void) | undefined;
  onClose: () => void;
}) {
  const [pin, setPin] = useState('');
  const [again, setAgain] = useState('');
  const [mismatch, setMismatch] = useState(false);
  const first = useRef<HTMLInputElement>(null);
  const [code, setCode] = useState('');
  const now = useNow();
  const waiting = waitUntil !== null && Date.parse(waitUntil) > now;
  const typed =
    mode === 'recovery'
      ? recoveryReady(code)
      : PIN.test(pin) && (mode === 'enter' || again.length > 0);
  const ready = typed && !waiting && !pending;

  return (
    <Dialog
      title={
        mode === 'new' ? t.pinNewTitle : mode === 'recovery' ? t.recoveryTitle : t.pinEnterTitle
      }
      initialFocus={first}
      closable={!pending}
      onClose={onClose}
    >
      <form
        className={styles.pinForm}
        onSubmit={(event) => {
          event.preventDefault();
          if (!ready) return;
          if (mode === 'recovery') {
            onSubmit(code);
            return;
          }
          if (mode === 'new' && pin !== again) {
            setMismatch(true);
            return;
          }
          onSubmit(pin);
        }}
      >
        {mode === 'recovery' ? (
          <RecoveryInput inputRef={first} value={code} onChange={setCode} />
        ) : (
          <PinInput
            inputRef={first}
            label={mode === 'new' ? t.pinNew : t.pin}
            value={pin}
            onChange={(value) => {
              setPin(value);
              setMismatch(false);
            }}
          />
        )}
        {mode === 'new' && (
          <PinInput
            label={t.pinAgain}
            value={again}
            onChange={(value) => {
              setAgain(value);
              setMismatch(false);
            }}
          />
        )}
        {mismatch && <Notice tone="danger">{t.mismatch}</Notice>}
        {waiting ? (
          <Notice tone="warning">
            {t.wait({
              time: new Date(waitUntil).toLocaleTimeString(numberLocale(), {
                hour: '2-digit',
                minute: '2-digit',
              }),
            })}
          </Notice>
        ) : (
          triesLeft !== null && <Notice tone="danger">{t.wrong({ left: triesLeft })}</Notice>
        )}
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={dialog.actions}>
          {onForgot !== undefined && (
            <Button variant="ghost" size="small" className={styles.forgot} onClick={onForgot}>
              {t.forgot}
            </Button>
          )}
          <Button variant="primary" size="small" type="submit" aria-disabled={!ready || undefined}>
            {mode === 'enter' ? t.done : t.next}
          </Button>
          <Button size="small" disabled={pending} onClick={onClose}>
            {t.cancel}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
