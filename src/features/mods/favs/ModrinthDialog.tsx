import { useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Field } from '../../../components/Field';
import { Notice } from '../../../components/Notice';
import forms from '../../../components/forms.module.css';
import type { FavCollection, FavMissing, FavOp } from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { MAX_NAME } from './SaveDialog';
import { changeFavs, newFolderId, rememberFolder } from './store';
import { showToast } from './ui';
import styles from './Favs.module.css';

/** Ops the core takes in one change. */
const OPS_PER_CHANGE = 100;
/** Missing projects listed; the rest are counted. */
const SHOWN_MISSING = 100;
/** A link as players paste it. */
const MAX_LINK = 300;

type Asked = 'idle' | 'pending' | 'done' | { error: string };

/**
 * A folder from a public Modrinth collection (stage 4): the catalog reads the
 * collection by its link and says which of its projects it has; what it lacks can be
 * requested for the catalog one by one, as from "Add to the catalog".
 */
export function ModrinthDialog({
  signedIn,
  onClose,
  onMade,
}: {
  /** Requests need the launcher account. */
  signedIn: boolean;
  onClose: () => void;
  onMade: (id: string) => void;
}) {
  const t = strings.mods.favs;
  const [link, setLink] = useState('');
  const [found, setFound] = useState<FavCollection | null>(null);
  const [name, setName] = useState('');
  const [reading, setReading] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [asked, setAsked] = useState<Record<string, Asked>>({});

  const read = () => {
    if (reading || pending) return;
    setReading(true);
    setError(null);
    ipc
      .modsFavCollection(link.trim())
      .then((collection) => {
        setFound(collection);
        setName(collection.name.slice(0, MAX_NAME) || t.defaultFolder);
        setAsked({});
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setReading(false);
      });
  };

  const make = async () => {
    if (pending || found === null || found.projects.length === 0) return;
    const id = newFolderId();
    const folderName = name.trim() || t.defaultFolder;
    const ops: FavOp[] = [
      { op: 'folder', id, name: folderName, about: '' },
      ...found.projects.map((project) => ({ op: 'add' as const, folder: id, project })),
    ];
    setPending(true);
    setError(null);
    try {
      for (let at = 0; at < ops.length; at += OPS_PER_CHANGE) {
        await changeFavs(ops.slice(at, at + OPS_PER_CHANGE));
      }
      rememberFolder(id);
      showToast(t.saveInstalledDone({ count: found.projects.length, folder: folderName }));
      onClose();
      onMade(id);
    } catch (e: unknown) {
      setError(describeIpcError(e));
      setPending(false);
    }
  };

  const request = (missing: FavMissing) => {
    const now = asked[missing.id] ?? 'idle';
    if (now === 'pending' || now === 'done') return;
    setAsked((all) => ({ ...all, [missing.id]: 'pending' }));
    ipc
      .modsImport(missing.link)
      .then(() => {
        setAsked((all) => ({ ...all, [missing.id]: 'done' }));
      })
      .catch((e: unknown) => {
        setAsked((all) => ({ ...all, [missing.id]: { error: describeIpcError(e) } }));
      });
  };

  const count = found === null ? 0 : found.projects.length + found.missing.length;

  return (
    <Dialog title={t.modrinthTitle} onClose={onClose}>
      <form
        className={forms.form}
        onSubmit={(event) => {
          event.preventDefault();
          if (found === null) read();
          else void make();
        }}
      >
        <p className={styles.lead}>{t.modrinthLead}</p>
        <div className={styles.linkRow}>
          <Field label={t.modrinthLink}>
            {(props) => (
              <input
                {...props}
                className={forms.input}
                dir="ltr"
                inputMode="url"
                autoComplete="off"
                spellCheck={false}
                placeholder="https://modrinth.com/collection/…"
                maxLength={MAX_LINK}
                value={link}
                readOnly={reading || pending}
                onChange={(event) => {
                  setLink(event.target.value);
                  setFound(null);
                }}
              />
            )}
          </Field>
          <Button
            aria-disabled={reading || pending || link.trim() === ''}
            aria-busy={reading || undefined}
            onClick={() => {
              if (link.trim() !== '') read();
            }}
          >
            {t.modrinthFind}
          </Button>
        </div>
        {reading && <p className={styles.lead}>{t.modrinthFinding}</p>}

        {found !== null && (
          <>
            <p className={styles.planTitle}>
              {t.modrinthFound({ found: found.projects.length, count })}
            </p>
            {found.projects.length === 0 ? (
              <Notice tone="info">{t.modrinthNone}</Notice>
            ) : (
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
            )}
            {found.missing.length > 0 && (
              <section className={styles.planPart} aria-label={t.modrinthMissing}>
                <h4 className={styles.planTitle}>
                  {t.modrinthMissing} · {found.missing.length}
                </h4>
                <p className={styles.hint}>{signedIn ? t.modrinthRequestHint : t.modrinthSignIn}</p>
                <ul className={styles.planRows}>
                  {found.missing.slice(0, SHOWN_MISSING).map((missing) => {
                    const state = asked[missing.id] ?? 'idle';
                    return (
                      <li key={missing.id} className={styles.missingRow}>
                        <span className={styles.planName} dir="auto">
                          {missing.title || t.modrinthUnnamed({ id: missing.id })}
                        </span>
                        {state === 'done' ? (
                          <span className={styles.hint}>{t.modrinthRequested}</span>
                        ) : (
                          signedIn && (
                            <button
                              type="button"
                              className={styles.addButton}
                              aria-disabled={state === 'pending'}
                              aria-busy={state === 'pending' || undefined}
                              onClick={() => {
                                request(missing);
                              }}
                            >
                              {t.modrinthRequest}
                            </button>
                          )
                        )}
                        {typeof state === 'object' && (
                          <span className={styles.missingError} role="alert">
                            {state.error}
                          </span>
                        )}
                      </li>
                    );
                  })}
                  {found.missing.length > SHOWN_MISSING && (
                    <li className={styles.hint}>
                      {t.modrinthMore({ count: found.missing.length - SHOWN_MISSING })}
                    </li>
                  )}
                </ul>
              </section>
            )}
          </>
        )}

        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          {found !== null && found.projects.length > 0 && (
            <Button type="submit" variant="primary" aria-disabled={pending}>
              {t.modrinthMake({ count: found.projects.length })}
            </Button>
          )}
          <Button onClick={onClose}>{t.cancel}</Button>
        </div>
      </form>
    </Dialog>
  );
}
