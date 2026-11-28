import { useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Segmented } from '../../components/Segmented';
import { strings } from '../../lib/strings';
import { PIN } from './PinDialog';
import forms from '../../components/forms.module.css';
import styles from './Parental.module.css';

const t = strings.parental;
const STEPS = [15, 30, 60] as const;
type Step = (typeof STEPS)[number];

/** "More time": the parent picks +15, +30 or +60 minutes and gives the PIN. */
export function MoreTimeDialog({
  pending = false,
  error = null,
  onGive,
  onClose,
}: {
  pending?: boolean;
  error?: React.ReactNode;
  onGive: (minutes: Step, pin: string) => void;
  onClose: () => void;
}) {
  const [minutes, setMinutes] = useState<Step>(30);
  const [pin, setPin] = useState('');
  const field = useRef<HTMLInputElement>(null);
  const ready = PIN.test(pin) && !pending;
  return (
    <Dialog title={t.moreTitle} initialFocus={field} closable={!pending} onClose={onClose}>
      <form
        className={styles.pinForm}
        onSubmit={(event) => {
          event.preventDefault();
          if (ready) onGive(minutes, pin);
        }}
      >
        <Segmented
          label={t.moreTitle}
          fill
          options={STEPS.map((value) => ({
            value: String(value),
            label: t.plus({ minutes: value }),
          }))}
          value={String(minutes)}
          onChange={(value) => {
            setMinutes(Number(value) as Step);
          }}
        />
        <div className={styles.pinField}>
          <label htmlFor="more-time-pin">{t.pin}</label>
          <input
            ref={field}
            id="more-time-pin"
            className={[forms.input, styles.pin].join(' ')}
            type="password"
            inputMode="numeric"
            autoComplete="off"
            maxLength={6}
            dir="ltr"
            value={pin}
            onChange={(event) => {
              setPin(event.target.value.replace(/[^0-9]/g, '').slice(0, 6));
            }}
          />
        </div>
        {error}
        <div className={dialog.actions}>
          <Button variant="primary" size="small" type="submit" aria-disabled={!ready || undefined}>
            {t.give}
          </Button>
          <Button size="small" disabled={pending} onClick={onClose}>
            {t.cancel}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
