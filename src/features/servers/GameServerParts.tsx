import { ErrorLine } from '../../components/ErrorLine';
import { useId, useState, type PointerEvent, type SyntheticEvent } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import forms from '../../components/forms.module.css';
import { validServerAddress } from '../../lib/serverAddress';
import { strings } from '../../lib/strings';
import { NAME_MAX, type GameEdit } from './gameServers';
import styles from './Servers.module.css';

const t = strings.servers;

/** A row while one is dragged: the dragged one, or where it would land. */
export type RowDrag = 'moving' | 'before' | 'after';

/** The handle of a row of the game's list (stage 4), for the pointer only. */
export function Grip({
  onPointerDown,
}: {
  onPointerDown: (event: PointerEvent<HTMLSpanElement>) => void;
}) {
  return (
    <span
      className={styles.grip}
      aria-hidden="true"
      title={t.gameMove}
      onPointerDown={onPointerDown}
    >
      <svg width="12" height="16" viewBox="0 0 12 16" aria-hidden="true">
        {[3, 9].flatMap((x) =>
          [3, 8, 13].map((y) => (
            <circle key={`${String(x)}-${String(y)}`} cx={x} cy={y} r="1.4" fill="currentColor" />
          )),
        )}
      </svg>
    </span>
  );
}

/**
 * A server added to the game's list by its address (stage 4), in place of the
 * card. The address is checked here as the core checks it; the core checks it again.
 */
export function GameAddForm({
  onAdd,
  onDone,
  onCancel,
  note,
}: {
  onAdd: (name: string, address: string) => Promise<GameEdit>;
  onDone: (address: string) => void;
  onCancel: () => void;
  /** Where the server appears. */
  note: string;
}) {
  const [address, setAddress] = useState('');
  const [name, setName] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  const errorId = useId();
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    const wanted = address.trim();
    if (!validServerAddress(wanted)) {
      setError(t.gameAddBad);
      return;
    }
    setError(null);
    setWorking(true);
    void onAdd(name, wanted).then((done) => {
      setWorking(false);
      if (done === 'changed' || done === 'same') onDone(wanted);
      else setError(done === 'full' ? t.gameAddFull : t.gameFailed);
    });
  };
  return (
    <aside className={styles.card} aria-label={t.gameAddTitle}>
      <form className={styles.addForm} onSubmit={submit} noValidate>
        <h3>{t.gameAddTitle}</h3>
        <Field label={t.gameAddAddress}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              dir="ltr"
              value={address}
              maxLength={512}
              autoComplete="off"
              spellCheck={false}
              autoFocus
              aria-invalid={error === t.gameAddBad || undefined}
              aria-errormessage={error === null ? undefined : errorId}
              placeholder="play.example.com"
              onChange={(event) => {
                setAddress(event.target.value);
              }}
            />
          )}
        </Field>
        {error !== null && (
          <ErrorLine id={errorId} className={styles.error}>
            {error}
          </ErrorLine>
        )}
        <Field label={t.gameAddName} hint={t.gameAddNameHint}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              dir="auto"
              value={name}
              maxLength={NAME_MAX}
              autoComplete="off"
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
          )}
        </Field>
        <p className={styles.note}>{note}</p>
        <div className={styles.formActions}>
          <Button type="submit" variant="primary" disabled={working}>
            {t.gameAddSubmit}
          </Button>
          <Button type="button" variant="secondary" onClick={onCancel}>
            {t.gameCancel}
          </Button>
        </div>
      </form>
    </aside>
  );
}
