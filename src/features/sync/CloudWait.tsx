import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import { Logo } from '../../components/Logo';
import type { SyncCloudProvider } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { CloudMark } from './CloudMark';
import { Step } from './CloudMove';
import styles from './CloudMove.module.css';

const t = strings.sync;

/**
 * Settings → Sync: the cloud's sign-in is open in the browser. The launcher and
 * the cloud with a line between them that runs while it waits, and what to do there.
 * It closes by itself once the cloud answers.
 */
export function CloudWait({
  provider,
  onReopen,
  onCancel,
}: {
  provider: SyncCloudProvider;
  onReopen: () => void;
  onCancel: () => void;
}) {
  const cloud = provider === 'google' ? t.pickGoogle : 'OneDrive';
  return (
    <Dialog title={t.waitTitle({ cloud })} onClose={onCancel}>
      <div className={styles.scene} aria-hidden="true">
        <div className={styles.cloud}>
          <span className={styles.mark}>
            <Logo className={styles.logo} />
          </span>
          <strong className={styles.cloudName}>{strings.brand.name}</strong>
        </div>
        <div className={styles.path}>
          <span className={styles.track}>
            <svg className={styles.link} viewBox="0 0 72 2" preserveAspectRatio="none">
              <line x1="0" y1="1" x2="72" y2="1" />
            </svg>
          </span>
        </div>
        <div className={[styles.cloud, styles.to].join(' ')}>
          <span className={styles.mark}>
            <CloudMark provider={provider} size={30} />
          </span>
          <strong className={styles.cloudName}>{cloud}</strong>
        </div>
      </div>
      <ol className={styles.steps} role="status">
        <Step icon="key" state="now">
          {t.waitSignIn({ account: provider === 'google' ? 'Google' : 'Microsoft' })}
        </Step>
        <Step icon="shield" state="todo">
          {t.waitAllow}
        </Step>
      </ol>
      <p className={styles.keeps}>{t.waitClose}</p>
      <div className={dialog.actions}>
        <Button size="small" onClick={onReopen}>
          <Icon name="link" size={16} />
          {t.reopen}
        </Button>
        <Button size="small" onClick={onCancel}>
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}
