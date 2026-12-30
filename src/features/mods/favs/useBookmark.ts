import { useState } from 'react';
import { describeIpcError } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { changeFavs, currentFavs, foldersOf, quickSaveOps, rememberFolder, useFavs } from './store';
import { openSave, showToast } from './ui';

/** What a bookmark's press does, for a button of another shape too. */
export function useBookmark(project: string, title: string) {
  const t = strings.mods.favs;
  const favs = useFavs();
  const folders = foldersOf(favs, project);
  const saved = folders.length > 0;
  const [pending, setPending] = useState(false);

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

  return { folders, saved, pending, press };
}
