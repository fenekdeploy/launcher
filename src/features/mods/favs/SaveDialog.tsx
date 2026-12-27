import { useId, useMemo, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Field } from '../../../components/Field';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { Tag } from '../../../components/Tag';
import forms from '../../../components/forms.module.css';
import type { FavOp } from '../../../lib/contracts';
import { describeIpcError } from '../../../lib/ipc';
import { numberLocale, strings } from '../../../lib/strings';
import { changeFavs, newFolderId, rememberFolder, useFavs } from './store';
import { type Saving, showToast } from './ui';
import styles from './Favs.module.css';

/** Folders a player keeps at most, and projects in one (the catalog's bounds). */
export const MAX_FOLDERS = 50;
export const MAX_ITEMS = 500;
export const MAX_NAME = 40;
export const MAX_TEXT = 200;

interface NewFolder {
  id: string;
  name: string;
}

/**
 * A saved project's folders and note: each folder with a box and its count, a
 * new folder made in place, the note for oneself. Done applies it all at once; closing
 * leaves everything as it was.
 */
export function SaveDialog({ saving, onClose }: { saving: Saving; onClose: () => void }) {
  const t = strings.mods.favs;
  const favs = useFavs();
  const newId = useId();
  const { project, title } = saving;
  const [chosen, setChosen] = useState<Set<string>>(
    () => new Set(favs.folders.filter((f) => f.projects.includes(project)).map((f) => f.id)),
  );
  const [made, setMade] = useState<NewFolder[]>([]);
  const [naming, setNaming] = useState<string | null>(null);
  const [note, setNote] = useState(() => favs.notes[project] ?? '');
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const nameBox = useRef<HTMLInputElement>(null);
  const newButton = useRef<HTMLButtonElement>(null);

  const rows = useMemo(
    () => [
      ...favs.folders.map((f) => ({
        id: f.id,
        name: f.name,
        count: f.projects.length,
        // A full folder takes nothing more; one holding the project already keeps it.
        closed: f.projects.length >= MAX_ITEMS && !f.projects.includes(project),
      })),
      ...made.map((f) => ({ id: f.id, name: f.name, count: 0, closed: false })),
    ],
    [favs.folders, made, project],
  );
  const full = rows.length >= MAX_FOLDERS;

  const toggle = (id: string) => {
    setChosen((before) => {
      const next = new Set(before);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const addFolder = () => {
    const name = (naming ?? '').trim();
    if (name === '') {
      setError(t.nameEmpty);
      nameBox.current?.focus();
      return;
    }
    const id = newFolderId();
    setMade((before) => [...before, { id, name }]);
    setChosen((before) => new Set(before).add(id));
    setNaming(null);
    setError(null);
    // The button comes back where the field was.
    window.requestAnimationFrame(() => newButton.current?.focus());
  };

  const done = () => {
    if (pending) return;
    const ops: FavOp[] = made.map((f) => ({ op: 'folder', id: f.id, name: f.name, about: '' }));
    for (const row of rows) {
      const was = favs.folders.find((f) => f.id === row.id)?.projects.includes(project) ?? false;
      const now = chosen.has(row.id);
      if (now && !was) ops.push({ op: 'add', folder: row.id, project });
      if (!now && was) ops.push({ op: 'remove', folder: row.id, project });
    }
    const cleanNote = note.trim();
    if (chosen.size > 0 && cleanNote !== (favs.notes[project] ?? '')) {
      ops.push({ op: 'note', project, note: cleanNote });
    }
    if (ops.length === 0) {
      onClose();
      return;
    }
    setPending(true);
    setError(null);
    changeFavs(ops)
      .then(() => {
        const into = rows.filter((r) => chosen.has(r.id));
        const last = into[into.length - 1];
        if (last !== undefined) rememberFolder(last.id);
        if (into.length === 0) showToast(t.removed({ name: title }));
        else if (into.length === 1 && last !== undefined)
          showToast(t.savedTo({ name: title, folder: last.name }));
        else showToast(t.savedToMany({ name: title, count: into.length }));
        onClose();
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setPending(false);
      });
  };

  return (
    <Dialog title={t.saveTitle({ name: title })} onClose={onClose}>
      <div className={forms.form}>
        {rows.length > 0 && (
          <ul className={styles.folderChoices} aria-label={t.folders}>
            {rows.map((row) => (
              <li key={row.id}>
                <label className={styles.folderChoice}>
                  <input
                    type="checkbox"
                    checked={chosen.has(row.id)}
                    disabled={row.closed}
                    onChange={() => {
                      toggle(row.id);
                    }}
                  />
                  <span className={styles.folderChoiceName} dir="auto">
                    {row.name}
                  </span>
                  <span className={styles.folderChoiceEnd}>
                    {row.closed && <Tag tone="neutral">{t.folderFull}</Tag>}
                    <span className={styles.count}>
                      <span aria-hidden="true">{row.count.toLocaleString(numberLocale())}</span>
                      <span className={styles.visuallyHidden}>
                        {t.inFolder({ count: row.count })}
                      </span>
                    </span>
                  </span>
                </label>
              </li>
            ))}
          </ul>
        )}
        {naming === null ? (
          <button
            ref={newButton}
            type="button"
            className={styles.linkButton}
            aria-disabled={full}
            onClick={() => {
              if (full) {
                setError(t.foldersFull);
                return;
              }
              setNaming('');
              window.requestAnimationFrame(() => nameBox.current?.focus());
            }}
          >
            <Icon name="plus" size={18} />
            {t.newFolder}
          </button>
        ) : (
          <div className={styles.newFolder}>
            <label className={styles.visuallyHidden} htmlFor={newId}>
              {t.folderName}
            </label>
            <input
              ref={nameBox}
              id={newId}
              className={forms.input}
              dir="auto"
              maxLength={MAX_NAME}
              value={naming}
              placeholder={t.folderName}
              onChange={(event) => {
                setNaming(event.target.value);
              }}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  addFolder();
                }
                if (event.key === 'Escape') {
                  // The field closes, not the dialog.
                  event.preventDefault();
                  setNaming(null);
                  window.requestAnimationFrame(() => newButton.current?.focus());
                }
              }}
            />
            <Button size="small" onClick={addFolder}>
              {t.create}
            </Button>
          </div>
        )}
        <Field label={t.note}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              dir="auto"
              maxLength={MAX_TEXT}
              value={note}
              placeholder={t.notePlaceholder}
              readOnly={pending}
              onChange={(event) => {
                setNote(event.target.value);
              }}
            />
          )}
        </Field>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          <Button variant="primary" aria-disabled={pending} onClick={done}>
            {t.done}
          </Button>
          <Button onClick={onClose}>{t.cancel}</Button>
        </div>
      </div>
    </Dialog>
  );
}
