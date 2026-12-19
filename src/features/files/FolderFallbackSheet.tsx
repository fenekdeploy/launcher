import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type { FolderFallback, GameFolder, SafetyPrompt } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { ModSafetyDialog } from '../mods/ModSafetyDialog';
import { onFolderFallback } from './folderFallback';
import styles from './FolderFallbackSheet.module.css';

function titleForFolder(folder: GameFolder | null): string {
  const titles = strings.phoneFiles.folderFallback.titles;
  switch (folder) {
    case null:
      return titles.game;
    case 'mods':
      return titles.mods;
    case 'saves':
      return titles.saves;
    case 'resourcepacks':
      return titles.resourcepacks;
    case 'shaderpacks':
      return titles.shaderpacks;
    case 'logs':
      return titles.logs;
    case 'screenshots':
      return titles.screenshots;
    case 'config':
      return titles.config;
    case 'crash-reports':
      return titles.crashReports;
  }
}

/**
 * Guided bottom-sheet shown only on Android when the device's firmware refuses to open
 * the system file manager directly into our SAF DocumentsProvider.
 */
export function FolderFallbackSheet() {
  const [fallback, setFallback] = useState<FolderFallback | null>(null);
  const [retrying, setRetrying] = useState(false);
  const [addingMod, setAddingMod] = useState(false);
  const [addedModName, setAddedModName] = useState<string | null>(null);
  const [safetyPrompt, setSafetyPrompt] = useState<SafetyPrompt | null>(null);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The manual way, opened by hand; null leaves it to the folder (see below).
  const [manual, setManual] = useState<boolean | null>(null);
  const eventSeq = useRef(0);
  const copyTimer = useRef<number | null>(null);
  const introId = useId();

  useEffect(() => {
    return onFolderFallback((next) => {
      eventSeq.current += 1;
      setFallback(next);
      setRetrying(false);
      setAddingMod(false);
      setAddedModName(null);
      setSafetyPrompt(null);
      setCopied(false);
      setError(null);
      setManual(null);
    });
  }, []);

  useEffect(() => {
    return () => {
      if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
    };
  }, []);

  if (fallback === null) return null;

  const t = strings.phoneFiles.folderFallback;
  const title = titleForFolder(fallback.folder);
  const showAddMod = fallback.folder === 'mods' && fallback.instanceId !== null;
  // Where a file can be added here, that comes first and the manual way waits behind a
  // button; elsewhere the manual way is the way, so it is open.
  const manualOpen = manual ?? !showAddMod;
  const busy = retrying || addingMod;
  const pathText =
    fallback.subpath !== ''
      ? `${t.appName} / ${fallback.targetName} / ${fallback.subpath}`
      : `${t.appName} / ${fallback.targetName}`;

  const close = () => {
    if (busy) return;
    setFallback(null);
  };

  const retry = async () => {
    if (busy) return;
    setRetrying(true);
    setError(null);
    const before = eventSeq.current;
    try {
      if (fallback.instanceId !== null) {
        await ipc.openInstanceFolder(fallback.instanceId, undefined, fallback.folder);
      } else if (fallback.worldId !== null) {
        await ipc.worldsOpenFolder(fallback.worldId);
      }
      // If the file manager opened directly, no new fallback event fired: close the sheet.
      if (eventSeq.current === before) {
        setFallback(null);
      }
    } catch (e: unknown) {
      setError(describeIpcError(e));
    } finally {
      setRetrying(false);
    }
  };

  const addMod = async () => {
    if (busy || fallback.instanceId === null) return;
    setAddingMod(true);
    setError(null);
    setAddedModName(null);
    try {
      const picked = await ipc.phonePickGameFile(fallback.instanceId, 'mods', t.pickModTitle);
      if (picked !== null) {
        if (picked.pending !== undefined) {
          setSafetyPrompt(picked.pending);
        } else if (picked.added !== undefined) {
          setAddedModName(picked.added);
        }
      }
    } catch (e: unknown) {
      setError(describeIpcError(e));
    } finally {
      setAddingMod(false);
    }
  };

  const copyPath = async () => {
    try {
      await navigator.clipboard.writeText(pathText);
      setCopied(true);
      if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
      copyTimer.current = window.setTimeout(() => {
        setCopied(false);
      }, 2000);
    } catch {
      // Ignore clipboard denials on restricted WebViews.
    }
  };

  return (
    <>
      <Dialog title={title} onClose={close} describedBy={introId} closable={!busy} sheet>
        <p className={styles.subtitle}>
          <span className={styles.icon} aria-hidden="true">
            <Icon name="folder" />
          </span>
          <bdi>{fallback.targetName}</bdi>
        </p>

        <p id={introId} className={styles.intro}>
          {t.introShort}
        </p>

        <div className={styles.pathBox}>
          <p className={styles.pathLabel}>{t.pathLabel}</p>
          <div className={styles.crumbs} aria-label={pathText}>
            <span className={styles.crumb}>{t.filesApp}</span>
            <span className={styles.crumbPair}>
              <span className={styles.sep} aria-hidden="true">
                ›
              </span>
              <span className={[styles.crumb, styles.crumbAccent].filter(Boolean).join(' ')}>
                {t.appName}
              </span>
            </span>
            <span className={styles.crumbPair}>
              <span className={styles.sep} aria-hidden="true">
                ›
              </span>
              <span className={styles.crumb}>
                <bdi>{fallback.targetName}</bdi>
              </span>
            </span>
            {fallback.subpath !== '' && (
              <span className={styles.crumbPair}>
                <span className={styles.sep} aria-hidden="true">
                  ›
                </span>
                <span className={styles.crumb}>
                  <bdi>{fallback.subpath}</bdi>
                </span>
              </span>
            )}
          </div>
        </div>

        {addedModName !== null && <Notice tone="info">{t.modAdded({ name: addedModName })}</Notice>}
        {error !== null && <Notice tone="danger">{error}</Notice>}

        <div className={styles.actions}>
          {showAddMod ? (
            <Button
              variant="primary"
              className={styles.primaryAction}
              disabled={busy}
              onClick={() => {
                void addMod();
              }}
            >
              {addingMod ? t.addingMod : t.addMod}
            </Button>
          ) : (
            <Button
              variant="primary"
              className={styles.primaryAction}
              disabled={busy}
              onClick={() => {
                void retry();
              }}
            >
              {retrying ? t.retrying : t.retryFull}
            </Button>
          )}

          <div className={styles.secondaryRow}>
            {showAddMod ? (
              <Button
                variant="secondary"
                className={styles.secondaryAction}
                disabled={busy}
                onClick={() => {
                  void retry();
                }}
              >
                {retrying ? t.retrying : t.retry}
              </Button>
            ) : (
              <Button
                variant="secondary"
                className={styles.secondaryAction}
                disabled={busy}
                onClick={() => {
                  void copyPath();
                }}
              >
                {copied ? t.copied : t.copyPath}
              </Button>
            )}
          </div>
        </div>
        <Button
          variant="ghost"
          size="small"
          aria-expanded={manualOpen}
          onClick={() => {
            setManual(!manualOpen);
          }}
        >
          {t.howManual}
        </Button>
        {manualOpen && (
          <>
            <ol className={styles.steps}>
              <li className={styles.step}>
                <span className={styles.stepNum} aria-hidden="true">
                  1
                </span>
                <span>{t.step1}</span>
              </li>
              <li className={styles.step}>
                <span className={styles.stepNum} aria-hidden="true">
                  2
                </span>
                <span>{t.step2}</span>
              </li>
              <li className={styles.step}>
                <span className={styles.stepNum} aria-hidden="true">
                  3
                </span>
                <span>
                  {fallback.subpath !== ''
                    ? t.step3Sub({ target: fallback.targetName, subpath: fallback.subpath })
                    : t.step3Root({ target: fallback.targetName })}
                </span>
              </li>
            </ol>
          </>
        )}
      </Dialog>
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
            if (result.kind === 'phoneFile') {
              setAddedModName(result.name);
            }
          }}
        />
      )}
    </>
  );
}
