import { useEffect, useRef, useState } from 'react';
import { Icon } from '../../components/Icon';
import type { UpdateView } from '../../lib/contracts';
import { onOpenUpdate } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { PhoneUpdate } from './PhoneUpdate';
import { UpdateDialog } from './UpdateDialog';
import styles from './Updates.module.css';

const t = strings.updates;

/** How long an offer waits on a phone before its sheet opens: on Wi-Fi the download
 * starts at once and the sheet opens when it is ready instead. */
const OFFER_SETTLES_MS = 3000;

/** A phone's sheet: the update while it is offered, downloads or is ready. */
function inSheet(update: UpdateView): boolean {
  return (
    onPhone() &&
    (update.phase === 'available' || update.phase === 'downloading' || update.phase === 'ready')
  );
}

/** In the header while an update is there or needs attention. On a phone its
 * sheet opens by itself once for each version and step in a run; on desktop, mandatory
 * updates also open the dialog automatically once per version when no game is running. */
export function UpdateBadge({ update, inGame = false }: { update: UpdateView; inGame?: boolean }) {
  const [open, setOpen] = useState(false);
  const shown = useRef(new Set<string>());
  const { mandatory, phase, version } = update;

  // Tray menu click ("Update X.Y.Z available") opens the dialog right away.
  useEffect(() => {
    return onOpenUpdate(() => {
      setOpen(true);
    });
  }, []);

  useEffect(() => {
    if (version === null) return;
    if (onPhone()) {
      if (phase !== 'available' && phase !== 'ready') return;
      const key = `${version}:${phase}`;
      if (shown.current.has(key)) return;
      const show = () => {
        shown.current.add(key);
        setOpen(true);
      };
      if (phase === 'ready') {
        show();
        return;
      }
      const timer = window.setTimeout(show, OFFER_SETTLES_MS);
      return () => {
        window.clearTimeout(timer);
      };
    }
    if (!mandatory || inGame) return;
    if (phase !== 'available' && phase !== 'ready' && phase !== 'notice') return;
    const key = `mandatory:${version}:${phase}`;
    if (shown.current.has(key)) return;
    shown.current.add(key);
    setOpen(true);
  }, [inGame, mandatory, phase, version]);

  if (phase === 'idle' || version === null) return null;
  const label = {
    available: t.badge.available({ version }),
    downloading: t.badge.downloading({ version }),
    ready: t.badge.ready({ version }),
    notice: t.badge.available({ version }),
    failed: t.badge.failed,
  }[phase];
  const close = () => {
    setOpen(false);
  };
  return (
    <>
      <button
        type="button"
        className={styles.badge}
        title={label}
        onClick={() => {
          setOpen(true);
        }}
      >
        <Icon name="update" size={18} className={styles.badgeIcon} />
        <span className={styles.badgeLabel}>{label}</span>
        <span className={styles.badgeDot} aria-hidden="true" />
      </button>
      {open &&
        (inSheet(update) ? (
          <PhoneUpdate update={update} onClose={close} />
        ) : (
          <UpdateDialog update={update} onClose={close} />
        ))}
    </>
  );
}
