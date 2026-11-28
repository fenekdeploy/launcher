import { useEffect, useRef, useState } from 'react';
import { Icon, type IconName } from '../components/Icon';
import { strings } from '../lib/strings';
import styles from './App.module.css';

/**
 * A screen in the rail that is not there yet (GTA RP): it looks unavailable, and a
 * press says «In development» beside it for a moment. The rail scrolls, so the words
 * stand over it, fixed to where the item is.
 */
export function SoonItem({ icon, label }: { icon: IconName; label: string }) {
  const button = useRef<HTMLButtonElement>(null);
  const [at, setAt] = useState<{ top: number; side: number } | null>(null);
  useEffect(() => {
    if (at === null) return;
    const timer = window.setTimeout(() => {
      setAt(null);
    }, 2000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [at]);
  const soon = strings.nav.soon;
  return (
    <>
      <button
        ref={button}
        type="button"
        className={styles.navItem}
        data-soon=""
        aria-disabled="true"
        title={`${label}: ${soon}`}
        onClick={() => {
          const box = button.current?.getBoundingClientRect();
          if (box === undefined) return;
          const rtl = document.documentElement.dir === 'rtl';
          setAt({
            top: box.top + box.height / 2,
            side: rtl ? window.innerWidth - box.left : box.right,
          });
        }}
      >
        <Icon name={icon} />
        <span className={styles.navLabel}>{label}</span>
      </button>
      <span className={styles.soon} role="status">
        {at !== null && (
          <span
            className={styles.soonBubble}
            style={{ top: at.top, insetInlineStart: at.side + 8 }}
          >
            {soon}
          </span>
        )}
      </span>
    </>
  );
}
