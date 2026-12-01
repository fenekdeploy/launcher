import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import a11y from '../../components/a11y.module.css';
import type { SyncCloudProvider } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { CloudMark } from './CloudMark';
import styles from './CloudPick.module.css';

const t = strings.sync;

export type CloudPickValue = SyncCloudProvider | 'none';

/** One place for the worlds: a card with its mark, its name, whose account it is and
 * what it gives free. The radio inside keeps it a plain choice for the keyboard. */
function Card({
  value,
  picked,
  name,
  line,
  free,
  onPick,
}: {
  value: CloudPickValue;
  picked: boolean;
  name: string;
  line: string;
  free: string | null;
  onPick: (value: CloudPickValue) => void;
}) {
  return (
    <label className={[styles.card, picked && styles.picked].filter(Boolean).join(' ')}>
      <input
        type="radio"
        name="worldsCloud"
        value={value}
        checked={picked}
        className={a11y.visuallyHidden}
        onChange={() => {
          onPick(value);
        }}
      />
      <span className={styles.mark} aria-hidden="true">
        {value === 'none' ? (
          <Icon name="computer" size={26} />
        ) : (
          <CloudMark provider={value} size={30} />
        )}
      </span>
      <span className={styles.text}>
        <strong className={styles.name}>{name}</strong>
        <span className={styles.line}>{line}</span>
        {free !== null && <span className={styles.free}>{free}</span>}
      </span>
      <span className={styles.tick} aria-hidden="true">
        {picked && <Icon name="check" size={14} />}
      </span>
    </label>
  );
}

/** Settings → Sync: where the worlds are kept: OneDrive, Google Drive or no cloud. */
export function CloudPick({
  pick,
  onPick,
  onConfirm,
  onClose,
}: {
  pick: CloudPickValue;
  onPick: (value: CloudPickValue) => void;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const cloudName = pick === 'google' ? t.pickGoogle : 'OneDrive';
  return (
    <Dialog title={t.pickTitle} wide onClose={onClose}>
      <fieldset className={styles.cards}>
        <legend className={a11y.visuallyHidden}>{t.pickTitle}</legend>
        <Card
          value="onedrive"
          picked={pick === 'onedrive'}
          name="OneDrive"
          line={t.pickOneDriveAccount}
          free={t.pickOneDriveFree}
          onPick={onPick}
        />
        <Card
          value="google"
          picked={pick === 'google'}
          name={t.pickGoogle}
          line={t.pickGoogleAccount}
          free={t.pickGoogleFree}
          onPick={onPick}
        />
        <Card
          value="none"
          picked={pick === 'none'}
          name={t.pickNone}
          line={t.pickNoneHint}
          free={null}
          onPick={onPick}
        />
      </fieldset>
      <p className={styles.private}>
        <Icon name="shield" size={16} />
        <span>{t.pickText}</span>
      </p>
      <div className={dialog.actions}>
        <Button variant="primary" size="small" onClick={onConfirm}>
          {pick === 'none' ? t.done : t.connectTo({ cloud: cloudName })}
        </Button>
        <Button size="small" onClick={onClose}>
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}
