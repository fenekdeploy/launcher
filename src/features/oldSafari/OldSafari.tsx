import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Logo } from '../../components/Logo';
import { Notice } from '../../components/Notice';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { openAnyway } from './check';
import styles from './OldSafari.module.css';

/** The one window a Mac with an old Safari gets instead of the launcher: why,
 * what macOS may ask, Software Update, and "Open anyway". */
export function OldSafari({ onAnyway }: { onAnyway: () => void }) {
  const t = strings.oldSafari;
  const [version, setVersion] = useState<string | null>(null);
  const [notOpened, setNotOpened] = useState(false);

  useEffect(() => {
    ipc.safariVersion().then(setVersion, () => undefined);
  }, []);

  const update = () => {
    ipc.openSoftwareUpdate().then(
      (opened) => {
        setNotOpened(!opened);
      },
      () => {
        setNotOpened(true);
      },
    );
  };

  return (
    <main className={styles.screen}>
      <section className={styles.card} aria-labelledby="old-safari-title">
        <div className={styles.top}>
          <span className={styles.picture}>
            <Logo />
          </span>
          <h1 id="old-safari-title" className={styles.title}>
            {t.title}
            <HelpTip label={t.title}>
              <strong className={styles.line}>{t.helpTitle}</strong>
              <span className={styles.line}>1. {t.help1}</span>
              <span className={styles.line}>2. {t.help2}</span>
              <span className={styles.line}>3. {t.help3}</span>
              <span className={styles.keep}>{t.helpKeep}</span>
            </HelpTip>
          </h1>
        </div>
        <p className={styles.lead}>{t.lead}</p>
        <p className={styles.password}>
          <Icon name="key" size={18} />
          <span>{t.password}</span>
        </p>
        <p className={styles.facts}>{version === null ? t.needs : t.now({ version })}</p>
        {notOpened && <Notice tone="warning">{t.notOpened}</Notice>}
        <div className={styles.actions}>
          <Button
            variant="ghost"
            onClick={() => {
              openAnyway();
              onAnyway();
            }}
          >
            {t.anyway}
          </Button>
          <Button variant="primary" onClick={update}>
            {t.open}
          </Button>
        </div>
      </section>
    </main>
  );
}
