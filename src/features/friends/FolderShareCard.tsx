import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { FavShared } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import styles from './Friends.module.css';

type Read = { state: 'loading' } | { state: 'failed' } | { state: 'gone' } | FavShared;

/**
 * A favourites folder a friend shared by its code (stage 3): its name and count
 * as the catalog says them, never as the message does (it holds the code alone), and
 * for the friend «Open», which opens the code in Mods. Following or saving a copy
 * stays a press there.
 */
export function FolderShareCard({
  code,
  from,
  mine,
  onOpen,
}: {
  code: string;
  from: string;
  mine: boolean;
  onOpen?: ((code: string) => void) | undefined;
}) {
  const t = strings.friends.favFolder;
  const [tries, setTries] = useState(0);
  const [got, setGot] = useState<{ key: string; read: Read } | null>(null);
  const key = `${code} ${String(tries)}`;
  useEffect(() => {
    let live = true;
    ipc
      .modsFavShared(code)
      .then((folder) => {
        if (live) setGot({ key, read: folder });
      })
      .catch((e: unknown) => {
        // The catalog's "no such folder" is an invalid-input error; anything else failed.
        const gone =
          typeof e === 'object' && e !== null && (e as { code?: unknown }).code === 'INVALID_INPUT';
        if (live) setGot({ key, read: { state: gone ? 'gone' : 'failed' } });
      });
    return () => {
      live = false;
    };
  }, [code, key]);
  const read: Read = got?.key === key ? got.read : { state: 'loading' };
  const title = mine ? t.youShared : t.shared({ nick: from });
  if (!('name' in read)) {
    return (
      <div className={styles.card}>
        <p className={styles.cardTitle}>{title}</p>
        {read.state === 'failed' ? (
          <div className={styles.inline}>
            <p className={styles.muted}>{strings.friends.projectFailed}</p>
            <Button
              size="small"
              variant="ghost"
              onClick={() => {
                setTries((n) => n + 1);
              }}
            >
              {strings.servers.retry}
            </Button>
          </div>
        ) : (
          <p className={styles.muted}>
            {read.state === 'loading' ? strings.friends.projectLoading : t.gone}
          </p>
        )}
      </div>
    );
  }
  return (
    <div className={[styles.card, styles.serverCard].join(' ')}>
      <p className={styles.cardTitle}>{title}</p>
      <div className={styles.serverHead}>
        <span className={styles.folderIcon} aria-hidden="true">
          <Icon name="bookmark" size={20} />
        </span>
        <span className={styles.serverName}>
          <bdi>{read.name}</bdi>
          <span className={styles.serverAddress}>{t.count({ count: read.projects.length })}</span>
        </span>
      </div>
      {!mine && onOpen !== undefined && (
        <div className={styles.inline}>
          <Button
            size="small"
            variant="secondary"
            onClick={() => {
              onOpen(code);
            }}
          >
            <Icon name="folder" size={16} />
            {t.open}
          </Button>
        </div>
      )}
    </div>
  );
}
