import { useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type { UpdateView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { leaveGuarded } from '../../lib/unsaved';
import { useCommand } from '../../lib/useCommand';
import { openUpdate } from './openUpdate';
import { openUpdateSpace, spaceNumbers } from './updateSpace';
import styles from './Updates.module.css';

const t = strings.updates;

/** Desktop Workbench banner shown when an update is ready to install or mandatory,
 * so the player sees a one-click Restart button without hunting in the rail.
 * Dismissible per version ("Later") while the rail badge stays available; a version put
 * off for want of room says so once more when it is ready. */
export function UpdateReadyBar({
  update,
  inGame = false,
}: {
  update: UpdateView;
  inGame?: boolean;
}) {
  const [dismissed, setDismissed] = useState<string | null>(null);
  const restart = useCommand(() => ipc.restartToUpdate());

  if (onPhone() || inGame || update.version === null) return null;
  const { space } = update;
  const shown = `${update.version} ${space === null ? 'ready' : 'space'}`;
  if (space !== null && dismissed !== shown) {
    return (
      <section className={[styles.readyBar, styles.readyBarMandatory].join(' ')} role="status">
        <div className={styles.readyBarRow}>
          <div className={styles.readyBarLead}>
            <Icon name="update" size={18} className={styles.readyBarIcon} />
            <div className={styles.readyBarText}>
              <strong className={styles.readyBarTitle}>{t.space.barTitle}</strong>
              <span className={styles.readyBarSub}>{spaceNumbers(space)}</span>
            </div>
          </div>
          <div className={styles.readyBarActions}>
            <Button
              variant="primary"
              size="small"
              onClick={() => {
                openUpdateSpace(space);
              }}
            >
              {strings.space.button}
            </Button>
            <Button
              variant="secondary"
              size="small"
              onClick={() => {
                setDismissed(shown);
              }}
            >
              {t.readyBarLater}
            </Button>
          </div>
        </div>
      </section>
    );
  }
  const ready = update.phase === 'ready' && update.misplaced === null;
  const showMandatory =
    update.mandatory &&
    (update.phase === 'available' || update.phase === 'notice' || update.phase === 'ready');
  if (!ready && !showMandatory) return null;
  if (dismissed === shown) return null;

  const title = update.mandatory
    ? t.readyBarMandatory({ version: update.version })
    : t.readyBarTitle({ version: update.version });
  // The title already says a mandatory update is required: no second line repeats it.
  const subtitle = ready
    ? update.restartOnly
      ? t.readyShortRestart
      : t.readyShort
    : update.misplaced !== null
      ? t.misplacedNotice
      : null;

  return (
    <>
      <section
        className={[styles.readyBar, update.mandatory && styles.readyBarMandatory]
          .filter(Boolean)
          .join(' ')}
        role="status"
        aria-label={title}
      >
        <div className={styles.readyBarRow}>
          <div className={styles.readyBarLead}>
            <Icon name="update" size={18} className={styles.readyBarIcon} />
            <div className={styles.readyBarText}>
              <strong className={styles.readyBarTitle}>{title}</strong>
              {subtitle !== null && <span className={styles.readyBarSub}>{subtitle}</span>}
            </div>
          </div>
          <div className={styles.readyBarActions}>
            {ready ? (
              <>
                <Button
                  variant="primary"
                  size="small"
                  disabled={restart.pending}
                  onClick={() => {
                    leaveGuarded(() => void restart.run());
                  }}
                >
                  {restart.pending ? t.installingNow : t.restartNow}
                </Button>
                <Button variant="secondary" size="small" onClick={openUpdate}>
                  {t.readyBarDetails}
                </Button>
              </>
            ) : (
              <Button variant="primary" size="small" onClick={openUpdate}>
                {t.readyBarDetails}
              </Button>
            )}
            <Button
              variant="secondary"
              size="small"
              onClick={() => {
                setDismissed(shown);
              }}
            >
              {t.readyBarLater}
            </Button>
          </div>
        </div>
        {restart.error !== null && <Notice tone="danger">{restart.error}</Notice>}
      </section>
    </>
  );
}
