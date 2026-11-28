import { type RefObject, useEffect, useState } from 'react';
import { Icon } from '../../components/Icon';
import { strings } from '../../lib/strings';
import { motionReduced } from '../../lib/theme';
import styles from './Catalog.module.css';
import { onPageScroll, pageScrollTop, scrollPageTo } from '../../lib/pageScroll';

/** Scrolled this far, the way back up shows. */
const SHOWN_FROM = 600;

/**
 * "Back to top" over the launch bar once the catalog is scrolled down: it scrolls to
 * the top and puts the focus in the search box, so the keyboard starts there too.
 */
export function BackToTop({ target }: { target: RefObject<HTMLElement | null> }) {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    let frame = 0;
    const check = () => {
      frame = 0;
      setShown(pageScrollTop() > SHOWN_FROM);
    };
    const onScroll = () => {
      if (frame === 0) frame = requestAnimationFrame(check);
    };
    check();
    const stop = onPageScroll(onScroll);
    return () => {
      stop();
      cancelAnimationFrame(frame);
    };
  }, []);
  if (!shown) return null;
  return (
    <div className={styles.toTopDock}>
      <button
        type="button"
        className={styles.toTop}
        onClick={() => {
          const still = motionReduced();
          scrollPageTo(0, !still);
          target.current?.focus({ preventScroll: true });
        }}
      >
        <Icon name="up" size={18} />
        {strings.mods.catalog.backToTop}
      </button>
    </div>
  );
}
