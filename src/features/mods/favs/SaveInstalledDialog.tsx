import { useId, useState } from 'react';
import { Button } from '../../../components/Button';
import { Choice } from '../../../components/Choice';
import { Dialog } from '../../../components/Dialog';
import { InstanceTile } from '../../../components/InstanceTile';
import iconStyles from '../../instances/icons/InstanceIconForm.module.css';
import { Notice } from '../../../components/Notice';
import forms from '../../../components/forms.module.css';
import type { FavOp } from '../../../lib/contracts';
import { describeIpcError } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { MAX_FOLDERS, MAX_ITEMS, MAX_NAME } from './SaveDialog';
import { changeFavs, newFolderId, rememberFolder, useFavs } from './store';
import { showToast } from './ui';
import styles from './Favs.module.css';

/** Ops the core takes in one change. */
const OPS_PER_CHANGE = 100;

/**
 * "Save to a folder" of an installation: the catalog projects it holds go into
 * a new folder named after it, or into one the player has; files not from the catalog
 * stay out.
 */
export function SaveInstalledDialog({
  name,
  projects,
  onClose,
}: {
  /** The installation's name, for the new folder. */
  name: string;
  /** Catalog ids of what the installation holds. */
  projects: string[];
  onClose: () => void;
}) {
  const t = strings.mods.favs;
  const favs = useFavs();
  const group = useId();
  const unique = [...new Set(projects)];
  const full = favs.folders.length >= MAX_FOLDERS;
  const [into, setInto] = useState<string | null>(() =>
    full ? (favs.folders[0]?.id ?? null) : null,
  );
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const folderName = name.trim().slice(0, MAX_NAME) || t.defaultFolder;

  const save = async () => {
    if (pending || unique.length === 0) return;
    const target = into === null ? null : favs.folders.find((f) => f.id === into);
    if (into !== null && target === undefined) return;
    const id = target?.id ?? newFolderId();
    const have = new Set(target?.projects ?? []);
    const adding = unique.filter((p) => !have.has(p)).slice(0, MAX_ITEMS - have.size);
    const ops: FavOp[] = [
      ...(target === undefined || target === null
        ? [{ op: 'folder' as const, id, name: folderName, about: '' }]
        : []),
      ...adding.map((project) => ({ op: 'add' as const, folder: id, project })),
    ];
    setPending(true);
    setError(null);
    try {
      for (let at = 0; at < ops.length; at += OPS_PER_CHANGE) {
        await changeFavs(ops.slice(at, at + OPS_PER_CHANGE));
      }
      rememberFolder(id);
      showToast(t.saveInstalledDone({ count: adding.length, folder: target?.name ?? folderName }));
      onClose();
    } catch (e: unknown) {
      setError(describeIpcError(e));
      setPending(false);
    }
  };

  return (
    <Dialog title={t.saveInstalledTitle({ name })} onClose={onClose}>
      <div className={forms.form}>
        {unique.length === 0 ? (
          <div className={iconStyles.none}>
            <InstanceTile id="" size={56} look={{ kind: 'art', key: 'chest', ground: null }} />
            <p>{t.saveInstalledNone}</p>
          </div>
        ) : (
          <>
            <p className={styles.lead}>{t.saveInstalledText({ count: unique.length })}</p>
            <fieldset className={styles.intoFolders}>
              <legend className={styles.planTitle}>{t.saveInstalledInto}</legend>
              {!full && (
                <Choice
                  type="radio"
                  name={group}
                  checked={into === null}
                  disabled={pending}
                  title={t.saveInstalledNew({ name: folderName })}
                  onChange={() => {
                    setInto(null);
                  }}
                />
              )}
              {favs.folders.map((folder) => (
                <Choice
                  key={folder.id}
                  type="radio"
                  name={group}
                  checked={into === folder.id}
                  disabled={pending}
                  title={<bdi>{folder.name}</bdi>}
                  hint={t.inFolder({ count: folder.projects.length })}
                  onChange={() => {
                    setInto(folder.id);
                  }}
                />
              ))}
            </fieldset>
            {full && <Notice tone="info">{t.foldersFull}</Notice>}
          </>
        )}
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          {unique.length > 0 && (
            <Button
              variant="primary"
              aria-disabled={pending}
              onClick={() => {
                void save();
              }}
            >
              {t.save}
            </Button>
          )}
          <Button onClick={onClose}>{t.cancel}</Button>
        </div>
      </div>
    </Dialog>
  );
}
