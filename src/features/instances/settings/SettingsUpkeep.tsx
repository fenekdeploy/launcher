import { useId, useState } from 'react';
import { Icon, type IconName } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import type { InstanceSummary } from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { useCommand } from '../../../lib/useCommand';
import { DeleteInstance } from '../DeleteInstance';
import styles from './InstanceSettings.module.css';

const t = strings.instanceSettings;

/**
 * Upkeep under the settings card (variant 1): verify the files, the backups,
 * a similar installation with another game version, and Delete, each with what it does.
 */
export function SettingsUpkeep({
  instance,
  busy,
  onOpenBackups,
  onMakeSimilar,
  onDeleted,
}: {
  instance: InstanceSummary;
  /** Something runs, so the installation cannot be verified or deleted now. */
  busy: boolean;
  onOpenBackups?: (() => void) | undefined;
  onMakeSimilar: () => void;
  onDeleted: (message: string) => void;
}) {
  const headingId = useId();
  const [deleting, setDeleting] = useState(false);
  const repair = useCommand((requestId: string, id: string) => ipc.repairInstance(id, requestId));
  const canVerify = instance.health === 'ready' && !instance.busy;
  return (
    <section className={styles.upkeep} aria-labelledby={headingId}>
      <h4 id={headingId} className={styles.upkeepTitle}>
        {t.upkeep}
      </h4>
      <ul className={styles.upkeepRow}>
        <Action
          icon="wrench"
          title={strings.install.verify}
          hint={t.verifyHint}
          disabled={!canVerify || repair.pending}
          onClick={() => {
            if (canVerify && !repair.pending) void repair.run(instance.id);
          }}
        />
        {onOpenBackups !== undefined && (
          <Action
            icon="copies"
            title={strings.nav.backups}
            hint={t.backupsHint}
            onClick={onOpenBackups}
          />
        )}
        <Action
          icon="import"
          mirror
          title={t.similar}
          hint={t.similarHint}
          onClick={onMakeSimilar}
        />
        <Action
          icon="trash"
          title={strings.deleteInstance.delete}
          hint={t.deleteHint}
          danger
          haspopup
          onClick={() => {
            setDeleting(true);
          }}
        />
      </ul>
      {repair.error !== null && <Notice tone="danger">{repair.error}</Notice>}
      {deleting && (
        <DeleteInstance
          instance={instance}
          busy={busy}
          onDeleted={onDeleted}
          onClose={() => {
            setDeleting(false);
          }}
        />
      )}
    </section>
  );
}

function Action({
  icon,
  title,
  hint,
  mirror = false,
  danger = false,
  haspopup = false,
  disabled = false,
  onClick,
}: {
  icon: IconName;
  title: string;
  hint: string;
  mirror?: boolean;
  danger?: boolean;
  haspopup?: boolean;
  /** It cannot be done now; it keeps the focus (aria-disabled). */
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <li>
      <button
        type="button"
        className={[styles.action, danger ? styles.danger : ''].join(' ')}
        aria-disabled={disabled || undefined}
        aria-haspopup={haspopup ? 'dialog' : undefined}
        onClick={onClick}
      >
        <span className={styles.actionIcon} aria-hidden="true">
          <Icon name={icon} size={18} mirror={mirror} />
        </span>
        <span className={styles.actionText}>
          <strong>{title}</strong>
          <span>{hint}</span>
        </span>
      </button>
    </li>
  );
}
