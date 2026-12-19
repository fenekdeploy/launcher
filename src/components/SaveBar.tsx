import { useEffect, useState } from 'react';
import { keepFocusedInView } from './keepFocusedInView';
import { Button } from './Button';
import { strings } from '../lib/strings';
import styles from './SaveBar.module.css';

/** How long "Saved" stays once the bar's work is done. */
const SAVED_MS = 2000;

interface SaveBarProps {
  /** Something differs from what is saved: the bar shows. */
  dirty: boolean;
  /** Save is under way: the buttons wait but keep the focus. */
  pending: boolean;
  /** Why the last Save failed; the field it names is marked by its form. */
  error: string | null;
  /** Saving cannot happen now (the installation is busy, settings are read only). */
  disabled?: boolean | undefined;
  onSave: () => void;
  onDiscard: () => void;
}

/**
 * One Save for a settings section: it sticks to the bottom of the section once
 * something is changed, says that it is not saved, and offers Discard and Save. After
 * a save it says "Saved" for a moment and goes.
 */
export function SaveBar({ dirty, pending, error, disabled, onSave, onDiscard }: SaveBarProps) {
  const t = strings.unsaved;
  // «Saved» shows from the moment a save ends with nothing left to save.
  const [saved, setSaved] = useState(false);
  const [wasPending, setWasPending] = useState(pending);
  if (wasPending !== pending) {
    setWasPending(pending);
    if (!pending && !dirty && error === null) setSaved(true);
  }
  if (saved && dirty) setSaved(false);
  useEffect(() => {
    if (!saved) return;
    const timer = setTimeout(() => {
      setSaved(false);
    }, SAVED_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [saved]);

  const shown = dirty || saved;
  // The bar comes over the bottom of the screen: the field just changed stays above it,
  // also when the keyboard or a turn of the phone makes the screen lower.
  useEffect(() => {
    if (!dirty) return;
    return keepFocusedInView();
  }, [dirty]);
  return (
    <div
      className={[styles.bar, !shown && styles.hidden].filter(Boolean).join(' ')}
      data-save-bar={shown ? '' : undefined}
    >
      {/* The same live region before and after: each line is read out when it comes. */}
      <p role="status" className={styles.text}>
        {dirty ? t.notSaved : saved ? t.saved : ''}
      </p>
      {error !== null && dirty && (
        <p role="alert" className={styles.error}>
          {error}
        </p>
      )}
      {dirty && (
        <div className={styles.actions}>
          <Button
            size="small"
            aria-disabled={pending || undefined}
            onClick={() => {
              if (!pending) onDiscard();
            }}
          >
            {t.cancel}
          </Button>
          <Button
            variant="primary"
            size="small"
            disabled={disabled}
            aria-disabled={pending || undefined}
            onClick={() => {
              if (!pending) onSave();
            }}
          >
            {t.save}
          </Button>
        </div>
      )}
    </div>
  );
}
