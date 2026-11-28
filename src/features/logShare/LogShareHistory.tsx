import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import type { LogShareLink } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { shortWhen } from '../../lib/time';
import { goneOn, shownLink } from './linkText';
import styles from './LogShare.module.css';

/**
 * Settings → Privacy → "Log links": the links this computer made, while they
 * live, each with "Delete now". The delete keys stay in the core.
 */
export function LogShareHistory() {
  const t = strings.logShare;
  const [links, setLinks] = useState<LogShareLink[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    ipc
      .listLogShares()
      .then((found) => {
        if (current) setLinks(found);
      })
      .catch((reason: unknown) => {
        if (current) setError(describeIpcError(reason));
      });
    return () => {
      current = false;
    };
  }, []);

  const remove = (id: string) => {
    if (busy !== null) return;
    setBusy(id);
    setError(null);
    ipc
      .deleteLogShare(id)
      .then(() => {
        setLinks((old) => (old ?? []).filter((l) => l.id !== id));
      })
      .catch((reason: unknown) => {
        setError(describeIpcError(reason));
      })
      .finally(() => {
        setBusy(null);
      });
  };

  return (
    <Panel title={t.historyTitle} level={3} help={t.historyIntro({ days: 30 })}>
      {links !== null && links.length === 0 && <p>{t.historyEmpty}</p>}
      {links !== null && links.length > 0 && (
        <ul className={styles.list}>
          {links.map((link) => (
            <li key={link.id} className={styles.item}>
              <span className={styles.what}>
                <span dir="ltr">{shownLink(link.url)}</span>
                <span className={styles.muted}>
                  {t.historyLine({
                    from: link.instance ?? t.fromConsole,
                    file: link.file,
                    made: shortWhen(link.createdAt),
                    gone: goneOn(link.expiresAt),
                  })}
                </span>
              </span>
              <Button
                size="small"
                variant="ghost"
                onClick={() => {
                  ipc.openLogShare(link.id).catch((reason: unknown) => {
                    setError(describeIpcError(reason));
                  });
                }}
              >
                {t.open}
              </Button>
              <Button
                size="small"
                variant="ghost"
                aria-disabled={busy !== null}
                onClick={() => {
                  remove(link.id);
                }}
              >
                <Icon name="trash" size={16} />
                {t.deleteNow}
              </Button>
            </li>
          ))}
        </ul>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
    </Panel>
  );
}
