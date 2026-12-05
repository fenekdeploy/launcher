// Earn turned away by the service until the launcher is updated: a picture,
// what changed, the two versions and the update itself.
import { useState } from 'react';
import { Button } from '../../components/Button';
import { InstanceTile } from '../../components/InstanceTile';
import { Screen } from '../../components/Screen';
import type { EarnOutdated, UpdateView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { PhoneUpdate } from '../updates/PhoneUpdate';
import { UpdateDialog } from '../updates/UpdateDialog';
import { inSheet } from '../updates/phase';
import styles from './Earn.module.css';

export function UpdateFirst({
  outdated,
  update,
  appVersion,
}: {
  outdated: EarnOutdated;
  update: UpdateView;
  appVersion: string;
}) {
  const t = strings.earn.updateFirst;
  const [open, setOpen] = useState(false);
  const start = () => {
    // No update known yet (the minimum came before the launcher's own check):
    // the dialog opens on the check it starts.
    if (update.phase === 'idle') void ipc.checkForUpdate().catch(() => undefined);
    setOpen(true);
  };
  const close = () => {
    setOpen(false);
  };
  return (
    <Screen title={strings.earn.title}>
      <section className={styles.updateFirst} aria-labelledby="earn-update-first">
        <InstanceTile
          id="earn-update-first-art"
          size={96}
          look={{ kind: 'art', key: 'emerald', ground: null }}
        />
        <h3 id="earn-update-first" className={styles.updateFirstTitle}>
          {t.title}
        </h3>
        <p className={styles.updateFirstLead}>{t.lead}</p>
        <p className={styles.updateFirstFacts}>
          {t.versions({ mine: appVersion, needed: outdated.minimum })}
        </p>
        <Button variant="primary" onClick={start}>
          {t.update}
        </Button>
      </section>
      {open &&
        (inSheet(update) ? (
          <PhoneUpdate update={update} onClose={close} />
        ) : (
          <UpdateDialog update={update} onClose={close} />
        ))}
    </Screen>
  );
}
