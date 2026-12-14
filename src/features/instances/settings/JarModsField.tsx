import { useEffect, useId, useState } from 'react';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import type { InstanceSummary, JarModsView, SafetyPrompt } from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { ModSafetyDialog } from '../../mods/ModSafetyDialog';
import { loaderVersionLabel } from '../loaderLabel';
import base from './InstanceSettings.module.css';
import styles from './JarModsField.module.css';

const t = strings.instanceSettings;

/**
 * "Jar mods" in an installation's settings: the archives laid over the game's
 * jar in their order. The loader's parts come first and go with it; the player's own
 * are added from a file, moved and removed here, and count from the next start. Saved
 * at once, apart from the form.
 */
export function JarModsField({ instance }: { instance: InstanceSummary }) {
  const titleId = useId();
  const hintId = useId();
  const [view, setView] = useState<JarModsView | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [safetyPrompt, setSafetyPrompt] = useState<SafetyPrompt | null>(null);
  const loader = instance.loader;

  useEffect(() => {
    let live = true;
    ipc
      .instanceJarMods(instance.id)
      .then((next) => {
        if (live) setView(next);
      })
      .catch(() => {
        if (live) setView(null);
      });
    return () => {
      live = false;
    };
  }, [instance.id, loader?.kind, loader?.version]);

  if (view === null || !view.offered) return null;

  const run = async (action: () => Promise<JarModsView | null>) => {
    if (pending) return;
    setPending(true);
    setError(null);
    try {
      const next = await action();
      if (next !== null) {
        if (next.pendingSafety !== undefined) {
          setSafetyPrompt(next.pendingSafety);
        }
        setView(next);
      }
    } catch (problem) {
      setError(describeIpcError(problem));
    } finally {
      setPending(false);
    }
  };

  const count = view.fixed.length + view.own.length;
  return (
    <div className={styles.field} role="group" aria-labelledby={titleId}>
      <div className={base.toggleRow}>
        <span className={base.rowIcon} aria-hidden="true">
          <Icon name="boxes" size={18} />
        </span>
        <span className={base.rowText}>
          <strong id={titleId}>{t.jarMods}</strong>
          <span id={hintId} className={base.hint}>
            {t.jarModsHint}
          </span>
        </span>
        <Button
          className={styles.add}
          aria-disabled={pending || undefined}
          onClick={() => {
            void run(() => ipc.addInstanceJarMod(instance.id, strings.windowTitles.pickJarMod));
          }}
        >
          <Icon name="plus" size={18} />
          {t.jarModsAdd}
        </Button>
      </div>
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {count === 0 ? (
        <p className={[base.hint, styles.inset].join(' ')}>{t.jarModsEmpty}</p>
      ) : (
        <ol className={styles.list} aria-label={t.jarModsList} aria-describedby={hintId}>
          {view.fixed.map((part) => (
            <li key={`${part.kind}:${part.version}`} className={styles.item}>
              <span className={styles.place} aria-hidden="true" />
              <span className={styles.text}>
                <bdi dir="ltr" className={styles.name}>
                  {`${strings.loaders.names[part.kind]} ${loaderVersionLabel(
                    { kind: part.kind, version: part.version },
                    instance.versionId,
                  )}`}
                </bdi>
                <span className={base.hint}>{t.jarModsWithLoader}</span>
              </span>
            </li>
          ))}
          {view.own.map((own, index) => {
            const name = own.known ?? own.name;
            return (
              <li key={own.sha1} className={styles.item}>
                <span className={styles.place} aria-hidden="true" />
                <span className={styles.text} title={own.name}>
                  <bdi dir="auto" className={styles.name}>
                    {name}
                  </bdi>
                  <span className={base.hint}>
                    {own.known === null ? t.jarModsFromFile : t.jarModsKnown}
                  </span>
                </span>
                <span className={styles.actions}>
                  <Button
                    variant="ghost"
                    size="small"
                    aria-label={t.jarModsUp({ name })}
                    title={t.jarModsUp({ name })}
                    disabled={index === 0}
                    aria-disabled={pending || undefined}
                    onClick={() => {
                      void run(() => ipc.moveInstanceJarMod(instance.id, own.sha1, true));
                    }}
                  >
                    <Icon name="up" size={18} />
                  </Button>
                  <Button
                    variant="ghost"
                    size="small"
                    aria-label={t.jarModsDown({ name })}
                    title={t.jarModsDown({ name })}
                    disabled={index === view.own.length - 1}
                    aria-disabled={pending || undefined}
                    onClick={() => {
                      void run(() => ipc.moveInstanceJarMod(instance.id, own.sha1, false));
                    }}
                  >
                    <Icon name="down" size={18} />
                  </Button>
                  <Button
                    variant="ghost"
                    size="small"
                    className={styles.remove}
                    aria-label={t.jarModsRemove({ name })}
                    title={t.jarModsRemove({ name })}
                    aria-disabled={pending || undefined}
                    onClick={() => {
                      void run(() => ipc.removeInstanceJarMod(instance.id, own.sha1));
                    }}
                  >
                    <Icon name="trash" size={18} />
                  </Button>
                </span>
              </li>
            );
          })}
        </ol>
      )}
      {view.own.length > 0 && (
        <p className={[base.hint, styles.inset].join(' ')}>{t.jarModsNext}</p>
      )}
      {safetyPrompt !== null && (
        <ModSafetyDialog
          mode="add"
          prompt={safetyPrompt}
          onClose={() => {
            if (safetyPrompt.token !== '') {
              void ipc.modsSafetyConfirm(safetyPrompt.token, 'cancel').catch(() => undefined);
            }
            setSafetyPrompt(null);
          }}
          onResolve={async (choice) => {
            if (safetyPrompt.token === '') {
              setSafetyPrompt(null);
              return;
            }
            const result = await ipc.modsSafetyConfirm(safetyPrompt.token, choice);
            setSafetyPrompt(null);
            if (result.kind === 'jarMod') {
              setView(result.view);
            }
          }}
        />
      )}
    </div>
  );
}
