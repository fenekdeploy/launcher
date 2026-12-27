import { useState } from 'react';
import { Icon } from '../../../components/Icon';
import { describeIpcError } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { changeFavs, currentFavs, foldersOf, quickSaveOps, rememberFolder, useFavs } from './store';
import { openSave, showToast } from './ui';
import styles from './Favs.module.css';

/**
 * The bookmark of a project: a first press saves it into the folder saved into
 * last and says so with "Change"; a press on a saved one opens its folders and note.
 * A bookmark, not a star: the star means the default account. The same icon in a tile's
 * corner and beside a project's name on its page.
 */
export function Bookmark({ project, title }: { project: string; title: string }) {
  const t = strings.mods.favs;
  const favs = useFavs();
  const folders = foldersOf(favs, project);
  const saved = folders.length > 0;
  const [pending, setPending] = useState(false);
  const name = `⁨${title}⁩`;

  const press = () => {
    if (pending) return;
    if (saved) {
      openSave({ project, title });
      return;
    }
    setPending(true);
    // While the folders are still being read, a new "Favourites" would be made beside them.
    currentFavs()
      .then(async (now) => {
        if (foldersOf(now, project).length > 0) {
          openSave({ project, title });
          return;
        }
        const { ops, folder, folderId } = quickSaveOps(now, project);
        await changeFavs(ops);
        rememberFolder(folderId);
        showToast(t.savedTo({ name: title, folder }), { project, title });
      })
      .catch((e: unknown) => {
        showToast(describeIpcError(e));
      })
      .finally(() => {
        setPending(false);
      });
  };

  return (
    <button
      type="button"
      className={[styles.bookmark, saved && styles.saved].filter(Boolean).join(' ')}
      aria-pressed={saved}
      aria-disabled={pending}
      aria-label={saved ? t.bookmarkSaved({ name }) : t.bookmark({ name })}
      title={saved ? folders.map((f) => f.name).join(', ') : undefined}
      onClick={press}
    >
      <Icon name="bookmark" size={20} className={saved ? styles.filled : undefined} />
    </button>
  );
}
