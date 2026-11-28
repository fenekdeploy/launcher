import { useEffect, useState } from 'react';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import forms from '../../../components/forms.module.css';
import type { FavShared } from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import modsStyles from '../Mods.module.css';
import { saveCopy } from './friends';
import { changeFavs, rememberFolder, useFavs } from './store';
import { showToast } from './ui';
import styles from './Favs.module.css';

/** Projects named in the preview at most. */
const NAMED = 8;
/** What a friend's folder is among the chosen (FavouritesSection's `FRIEND`). */
const FRIEND = 'friend:';

/**
 * A favourites folder found by its code (stage 3): its name, description and
 * first projects as the catalog says them, then "Follow" (it stays the friend's and
 * changes with theirs) or "Save a copy" (it becomes the player's own). Text from the
 * folder is shown as text.
 */
export function CodeFolder({
  shared,
  onDone,
}: {
  shared: FavShared;
  /** The folder to show now: the copy's id, or the friend's as the section names it. */
  onDone: (folder: string) => void;
}) {
  const t = strings.mods.favs;
  const favs = useFavs();
  const [names, setNames] = useState<string[] | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const own = favs.codes.find((c) => c.code === shared.code);
  const following = favs.follows.includes(shared.code);

  useEffect(() => {
    let live = true;
    ipc
      .modsFavCards(shared.projects.slice(0, NAMED), null)
      .then((found) => {
        if (live) setNames(found.cards.map((c) => c.title || c.slug));
      })
      .catch(() => {
        if (live) setNames([]);
      });
    return () => {
      live = false;
    };
  }, [shared.projects]);

  const follow = () => {
    if (pending) return;
    if (favs.follows.length >= 50) {
      setError(t.followsFull);
      return;
    }
    setPending(true);
    setError(null);
    changeFavs([{ op: 'follow', code: shared.code }])
      .then((after) => {
        if (!after.follows.includes(shared.code)) {
          setError(t.followsFull);
          setPending(false);
          return;
        }
        showToast(t.followed({ name: shared.name }));
        onDone(FRIEND + shared.code);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setPending(false);
      });
  };

  const copy = () => {
    if (pending) return;
    if (favs.folders.length >= 50) {
      setError(t.foldersFull);
      return;
    }
    setPending(true);
    setError(null);
    saveCopy(shared)
      .then((id) => {
        rememberFolder(id);
        showToast(t.copySaved({ name: shared.name }));
        onDone(id);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setPending(false);
      });
  };

  return (
    <div className={modsStyles.shareCard}>
      <p>
        <strong>
          <bdi>{t.codeFolder({ name: shared.name })}</bdi>
        </strong>
      </p>
      {shared.about !== '' && (
        <p className={styles.about} dir="auto">
          {shared.about}
        </p>
      )}
      <p className={modsStyles.muted}>
        {t.codeFolderCount({ count: shared.projects.length })}
        {names !== null && names.length > 0 && (
          <>
            {': '}
            <bdi>
              {names.join(', ')}
              {shared.projects.length > names.length && '…'}
            </bdi>
          </>
        )}
      </p>
      {own !== undefined ? (
        <p className={modsStyles.muted}>{t.codeOwn}</p>
      ) : following ? (
        <p className={modsStyles.muted}>{t.codeFollowing}</p>
      ) : (
        <p className={modsStyles.muted}>{t.codeFollowHint}</p>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={forms.actions}>
        {own !== undefined ? (
          <Button
            variant="primary"
            size="small"
            onClick={() => {
              onDone(own.folder);
            }}
          >
            <Icon name="folder" size={16} />
            {t.open}
          </Button>
        ) : following ? (
          <Button
            variant="primary"
            size="small"
            onClick={() => {
              onDone(FRIEND + shared.code);
            }}
          >
            <Icon name="folder" size={16} />
            {t.open}
          </Button>
        ) : (
          <Button variant="primary" size="small" aria-disabled={pending} onClick={follow}>
            <Icon name="users" size={16} />
            {t.codeFollow}
          </Button>
        )}
        {own === undefined && (
          <Button size="small" aria-disabled={pending} onClick={copy}>
            <Icon name="copies" size={16} />
            {t.saveCopy}
          </Button>
        )}
      </div>
    </div>
  );
}
