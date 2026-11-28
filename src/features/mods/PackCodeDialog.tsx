import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { ContentPack } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { readShareCode } from '../../lib/siteLinks';
import { strings } from '../../lib/strings';
import styles from './Mods.module.css';

/** The longest text the code field keeps. */
const MAX_FIELD = 120;

/**
 * The code an installation's pack was shared by, for one installed by a code before
 * installations kept it: only a code that leads to this same pack is taken, and
 * the pack's updates come by it from then on.
 */
export function PackCodeDialog({
  instanceId,
  title,
  onClose,
  onSaved,
}: {
  instanceId: string;
  title: string;
  onClose: () => void;
  onSaved: (pack: ContentPack) => void;
}) {
  const t = strings.mods.content;
  const fieldId = useId();
  const hintId = useId();
  const problemId = useId();
  const [text, setText] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const code = readShareCode(text);
  const typed = text.trim() !== '' && code === null;

  const save = () => {
    if (code === null || saving) return;
    setSaving(true);
    setError(null);
    ipc
      .modsPackCode(instanceId, code)
      .then((pack) => {
        setSaved(true);
        onSaved(pack);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setSaving(false);
      });
  };

  return (
    <Dialog title={t.packCodeTitle({ title })} describedBy={hintId} onClose={onClose}>
      <p id={hintId} className={styles.muted}>
        {t.packCodeHint}
      </p>
      {saved ? (
        <Notice tone="info">{t.packCodeSaved}</Notice>
      ) : (
        <form
          className={styles.shareFind}
          onSubmit={(event) => {
            event.preventDefault();
            save();
          }}
        >
          <label htmlFor={fieldId}>{strings.mods.code.label}</label>
          <input
            id={fieldId}
            className={[forms.input, styles.shareInput].join(' ')}
            value={text}
            dir="ltr"
            spellCheck={false}
            autoComplete="off"
            autoCapitalize="characters"
            placeholder="K7QM-3XRP"
            aria-invalid={typed || undefined}
            aria-describedby={error === null ? undefined : problemId}
            onChange={(event) => {
              setText(event.currentTarget.value.slice(0, MAX_FIELD));
            }}
          />
          <Button
            type="submit"
            variant="primary"
            size="small"
            disabled={code === null}
            aria-disabled={saving || undefined}
            aria-busy={saving || undefined}
          >
            {t.packCodeSave}
          </Button>
        </form>
      )}
      {error !== null && (
        <div id={problemId}>
          <Notice tone="danger">{error}</Notice>
        </div>
      )}
      <div className={forms.actions}>
        <Button onClick={onClose}>{saved ? strings.mods.code.close : t.cancel}</Button>
      </div>
    </Dialog>
  );
}
