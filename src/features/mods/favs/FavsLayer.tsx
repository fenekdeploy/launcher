import { useEffect, useRef, useState } from 'react';
import { Icon } from '../../../components/Icon';
import { strings } from '../../../lib/strings';
import { SaveDialog } from './SaveDialog';
import { closeSave, hideToast, openSave, useFavsUi } from './ui';
import styles from './Favs.module.css';

/** How long the line stays, unless the pointer or the focus is on it. */
const TOAST_MS = 6000;

/**
 * What the favourites show over the catalog: the save dialog and the line that
 * says where a press saved a project, with Change. The line's live region stays the
 * same element, so each new text is read.
 */
export function FavsLayer() {
  const t = strings.mods.favs;
  const { saving, toast } = useFavsUi();
  const [held, setHeld] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (toast === null || held) return;
    const timer = window.setTimeout(hideToast, TOAST_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [toast, held]);

  const release = () => {
    // The focus left the line for good, not to its other button.
    window.requestAnimationFrame(() => {
      if (!box.current?.contains(document.activeElement)) setHeld(false);
    });
  };

  return (
    <>
      <div
        ref={box}
        role="status"
        className={styles.toastPlace}
        onPointerEnter={() => {
          setHeld(true);
        }}
        onPointerLeave={release}
        onFocus={() => {
          setHeld(true);
        }}
        onBlur={release}
      >
        {toast !== null && (
          <div key={toast.key} className={styles.toast}>
            <Icon name="bookmark" size={18} className={styles.filled} />
            <span className={styles.toastText} dir="auto">
              {toast.text}
            </span>
            {toast.change !== null && (
              <button
                type="button"
                className={styles.toastButton}
                onClick={() => {
                  const change = toast.change;
                  hideToast();
                  setHeld(false);
                  if (change !== null) openSave(change);
                }}
              >
                {t.change}
              </button>
            )}
            <button
              type="button"
              className={styles.toastClose}
              aria-label={t.closeToast}
              onClick={() => {
                hideToast();
                setHeld(false);
              }}
            >
              <Icon name="x" size={16} />
            </button>
          </div>
        )}
      </div>
      {saving !== null && <SaveDialog key={saving.project} saving={saving} onClose={closeSave} />}
    </>
  );
}
