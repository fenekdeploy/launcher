import { useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type { UpdateView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { UpdateDialog } from './UpdateDialog';
import styles from './Updates.module.css';

const t = strings.updates;

/** Desktop Workbench banner shown when an update is ready to install or mandatory,
 * so the player sees a one-click Restart button without hunting in the rail.
 * Dismissible per version ("Later") while the rail badge stays available. */
export function UpdateReadyBar({
  update,
  inGame = false,
}: {
  update: UpdateView;
  inGame?: boolean;
}) {
  const [dismissedVersion, setDismissedVersion] = useState<string | null>(null);
  const [detailsOpen, setDetailsOpen] = useState(false);
  const restart = useCommand(() => ipc.restartToUpdate());

  if (onPhone() || inGame || update.version === null) return null;
  const ready = update.phase === 'ready' && update.misplaced === null;
  const showMandatory =
    update.mandatory &&
    (update.phase === 'available' || update.phase === 'notice' || update.phase === 'ready');
  if (!ready && !showMandatory) return null;
  if (dismissedVersion === update.version) return null;

  const title = update.mandatory
    ? t.readyBarMandatory({ version: update.version })
    : t.readyBarTitle({ version: update.version });
  // The title already says a mandatory update is required: no second line repeats it.
  const subtitle = ready ? t.readyShort : update.misplaced !== null ? t.misplacedNotice : null;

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
                  onClick={() => void restart.run()}
                >
                  {restart.pending ? t.installingNow : t.restartNow}
                </Button>
                <Button
                  variant="secondary"
                  size="small"
                  onClick={() => {
                    setDetailsOpen(true);
                  }}
                >
                  {t.readyBarDetails}
                </Button>
              </>
            ) : (
              <Button
                variant="primary"
                size="small"
                onClick={() => {
                  setDetailsOpen(true);
                }}
              >
                {t.readyBarDetails}
              </Button>
            )}
            <Button
              variant="secondary"
              size="small"
              onClick={() => {
                setDismissedVersion(update.version);
              }}
            >
              {t.readyBarLater}
            </Button>
          </div>
        </div>
        {restart.error !== null && <Notice tone="danger">{restart.error}</Notice>}
      </section>
      {detailsOpen && (
        <UpdateDialog
          update={update}
          onClose={() => {
            setDetailsOpen(false);
          }}
        />
      )}
    </>
  );
}
