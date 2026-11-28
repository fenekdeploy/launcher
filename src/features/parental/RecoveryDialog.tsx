import { useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import { strings } from '../../lib/strings';
import styles from './Parental.module.css';

const t = strings.parental;

/** The recovery code, shown once right after a PIN is set. */
export function RecoveryDialog({ code, onClose }: { code: string; onClose: () => void }) {
  const [copied, setCopied] = useState(false);
  const done = useRef<HTMLButtonElement>(null);
  return (
    <Dialog title={t.recoveryTitle} initialFocus={done} onClose={onClose}>
      <p className={dialog.body}>{t.recoveryText}</p>
      <p className={styles.code} dir="ltr">
        {code}
      </p>
      <div className={dialog.actions}>
        <Button variant="primary" size="small" ref={done} onClick={onClose}>
          {t.recoverySaved}
        </Button>
        <Button
          size="small"
          onClick={() => {
            void navigator.clipboard.writeText(code).then(() => {
              setCopied(true);
            });
          }}
        >
          <Icon name={copied ? 'check' : 'copy'} size={16} />
          {copied ? t.copied : t.copy}
        </Button>
      </div>
    </Dialog>
  );
}
