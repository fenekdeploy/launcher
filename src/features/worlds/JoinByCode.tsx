import { useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { WorldsPreview, WorldsRoom } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { Dialog } from '../../components/Dialog';
import { worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';
import { markStep } from '../../lib/onboarding';
import { gameVersionName } from '../../lib/format';

interface Props {
  onClose: () => void;
  onJoined: (room: WorldsRoom) => void;
}

/** Looks at where an invite code leads, then becomes a member there. */
export function JoinByCode({ onClose, onJoined }: Props) {
  const t = strings.worlds.code;
  const [code, setCode] = useState('');
  // The preview with the code it was asked for: an answer for a code the
  // player has since changed is dropped, and the code shown is the one taken.
  const [previewed, setPreviewed] = useState<{ code: string; preview: WorldsPreview } | null>(null);
  const preview = previewed?.preview ?? null;
  const asked = useRef('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const look = () => {
    const wanted = code.trim();
    // Enter in the field sends the form while the button is off.
    if (busy || wanted === '') return;
    asked.current = wanted;
    setBusy(true);
    setError(null);
    setPreviewed(null);
    ipc
      .worldsPreview(wanted)
      .then((found) => {
        if (asked.current === wanted) setPreviewed({ code: wanted, preview: found });
      })
      .catch((e: unknown) => {
        if (asked.current === wanted) setError(worldsErrorText(e));
      })
      .finally(() => {
        setBusy(false);
      });
  };

  const accept = () => {
    if (busy || previewed === null) return;
    setBusy(true);
    setError(null);
    ipc
      .worldsRedeem(previewed.code)
      .then((room) => {
        markStep('world');
        onJoined(room);
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
        setBusy(false);
      });
  };

  return (
    <Dialog title={strings.worlds.joinByCode} onClose={onClose}>
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          look();
        }}
      >
        <Field label={t.label}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              value={code}
              maxLength={512}
              autoComplete="off"
              spellCheck={false}
              onChange={(e) => {
                setCode(e.target.value);
                // A new code waits for its own look.
                asked.current = '';
                setPreviewed(null);
              }}
            />
          )}
        </Field>
        {preview !== null && (
          <p role="status">
            {t.preview({
              name: preview.name,
              owner: preview.ownerNick,
              version: gameVersionName(preview.minecraft),
              members: preview.members,
            })}
          </p>
        )}
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          {preview === null ? (
            <Button type="submit" variant="primary" disabled={busy || code.trim() === ''}>
              {t.look}
            </Button>
          ) : (
            <Button variant="primary" disabled={busy} onClick={accept}>
              {t.accept}
            </Button>
          )}
          <Button onClick={onClose}>{strings.worlds.cancel}</Button>
        </div>
      </form>
    </Dialog>
  );
}
