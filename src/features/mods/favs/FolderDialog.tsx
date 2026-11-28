import { useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Field } from '../../../components/Field';
import { Notice } from '../../../components/Notice';
import forms from '../../../components/forms.module.css';
import type { FavFolder } from '../../../lib/contracts';
import { describeIpcError } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { MAX_NAME, MAX_TEXT } from './SaveDialog';
import { changeFavs, newFolderId } from './store';

/** A new folder, or a folder's name and description changed. */
export function FolderDialog({
  folder,
  onClose,
  onMade,
}: {
  /** None for a new folder. */
  folder: FavFolder | null;
  onClose: () => void;
  onMade?: (id: string) => void;
}) {
  const t = strings.mods.favs;
  const [name, setName] = useState(folder?.name ?? '');
  const [about, setAbout] = useState(folder?.about ?? '');
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);

  const save = () => {
    if (pending) return;
    const clean = name.trim();
    if (clean === '') {
      setError(t.nameEmpty);
      return;
    }
    const id = folder?.id ?? newFolderId();
    setPending(true);
    setError(null);
    changeFavs([{ op: 'folder', id, name: clean, about: about.trim() }])
      .then(() => {
        onClose();
        if (folder === null) onMade?.(id);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setPending(false);
      });
  };

  return (
    <Dialog title={folder === null ? t.folderTitleNew : t.folderTitleRename} onClose={onClose}>
      <form
        className={forms.form}
        onSubmit={(event) => {
          event.preventDefault();
          save();
        }}
      >
        <Field label={t.folderName}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              dir="auto"
              maxLength={MAX_NAME}
              value={name}
              readOnly={pending}
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label={t.folderAbout}>
          {(props) => (
            <textarea
              {...props}
              className={forms.input}
              dir="auto"
              rows={2}
              maxLength={MAX_TEXT}
              value={about}
              readOnly={pending}
              onChange={(event) => {
                // One line: the catalog keeps no line breaks.
                setAbout(event.target.value.replace(/[\r\n]+/g, ' '));
              }}
            />
          )}
        </Field>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          <Button type="submit" variant="primary" aria-disabled={pending}>
            {folder === null ? t.create : t.save}
          </Button>
          <Button onClick={onClose}>{t.cancel}</Button>
        </div>
      </form>
    </Dialog>
  );
}

/** Deleting a folder: its projects stay in the catalog and in the other folders. */
export function DeleteFolderDialog({
  folder,
  onClose,
}: {
  folder: FavFolder;
  onClose: () => void;
}) {
  const t = strings.mods.favs;
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <Dialog title={t.deleteTitle({ name: folder.name })} onClose={onClose}>
      <div className={forms.form}>
        <p>{t.deleteText}</p>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          <Button
            variant="danger"
            aria-disabled={pending}
            onClick={() => {
              if (pending) return;
              setPending(true);
              changeFavs([{ op: 'drop', id: folder.id }])
                .then(onClose)
                .catch((e: unknown) => {
                  setError(describeIpcError(e));
                  setPending(false);
                });
            }}
          >
            {t.delete}
          </Button>
          <Button onClick={onClose}>{t.cancel}</Button>
        </div>
      </div>
    </Dialog>
  );
}
