import { useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Field } from '../../../components/Field';
import { Notice } from '../../../components/Notice';
import forms from '../../../components/forms.module.css';
import type { SaveSummary } from '../../../lib/contracts';
import { describeIpcError } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';

const t = strings.details.saves.rename;
/** As long as the core keeps a world's name (`saves::NAME_CHARS`). */
export const SAVE_NAME_CHARS = 64;

/**
 * A world's new name (C): the name the game shows, written into its `level.dat`;
 * the folder keeps its own. Waits while something runs.
 */
export function SaveRename({
  world,
  disabled,
  onRename,
  onClose,
}: {
  world: SaveSummary;
  disabled: boolean;
  onRename: (name: string) => Promise<void>;
  onClose: () => void;
}) {
  const [draft, setDraft] = useState(world.name);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const name = draft.trim();
  const ready = name !== '' && name !== world.name && !pending && !disabled;
  return (
    <Dialog title={t.title({ name: world.name })} onClose={onClose}>
      <form
        className={forms.form}
        onSubmit={(event) => {
          event.preventDefault();
          if (!ready) return;
          setPending(true);
          setError(null);
          onRename(name).then(onClose, (failed: unknown) => {
            setPending(false);
            setError(describeIpcError(failed));
          });
        }}
      >
        <Field label={t.label} hint={t.hint}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              value={draft}
              maxLength={SAVE_NAME_CHARS}
              dir="auto"
              autoComplete="off"
              spellCheck={false}
              // Opened on purpose from the menu: typing starts here.
              autoFocus
              onChange={(event) => {
                setDraft(event.target.value.slice(0, SAVE_NAME_CHARS));
              }}
            />
          )}
        </Field>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          <Button type="submit" variant="primary" disabled={!ready}>
            {t.save}
          </Button>
          <Button disabled={pending} onClick={onClose}>
            {t.cancel}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
