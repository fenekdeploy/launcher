import { useEffect, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import dialog from '../../../components/Dialog.module.css';
import { Notice } from '../../../components/Notice';
import { Switch } from '../../../components/Switch';
import type { SaveDatapack, SaveSummary } from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import styles from './Saves.module.css';

const t = strings.details.saves.datapacks;

/**
 * A world's data packs, each with a switch (C): off moves it out of the world's
 * `datapacks` folder and on brings it back, so the game sees it at the next opening.
 */
export function SaveDatapacks({
  instanceId,
  world,
  disabled,
  onClose,
}: {
  instanceId: string;
  world: SaveSummary;
  disabled: boolean;
  onClose: () => void;
}) {
  const [packs, setPacks] = useState<SaveDatapack[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [told, setTold] = useState<string | null>(null);
  const [pending, setPending] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    ipc.saveDatapacks(instanceId, world.folder).then(
      (found) => {
        if (live) setPacks(found);
      },
      (failed: unknown) => {
        if (live) setError(describeIpcError(failed));
      },
    );
    return () => {
      live = false;
    };
  }, [instanceId, world.folder]);

  const turn = (pack: SaveDatapack, on: boolean) => {
    if (disabled || pending !== null) return;
    setPending(pack.file);
    setError(null);
    ipc.saveSetDatapack(instanceId, world.folder, pack.file, on).then(
      () => {
        setPacks((list) => list?.map((p) => (p.file === pack.file ? { ...p, on } : p)) ?? null);
        setTold(on ? t.on({ pack: pack.name }) : t.off({ pack: pack.name }));
        setPending(null);
      },
      (failed: unknown) => {
        setError(describeIpcError(failed));
        setPending(null);
      },
    );
  };

  return (
    <Dialog title={t.title({ name: world.name })} onClose={onClose}>
      {packs === null && error === null && <p role="status">{t.reading}</p>}
      {packs !== null && packs.length === 0 && <p className={dialog.hint}>{t.none}</p>}
      {packs !== null && packs.length > 0 && (
        <>
          <p className={dialog.hint}>{t.hint}</p>
          <ul className={styles.packs}>
            {packs.map((pack) => (
              <li key={pack.file} className={styles.pack}>
                <Switch
                  label={
                    <span className={styles.packName}>
                      <bdi>{pack.name}</bdi>
                      <span className={styles.packKind}>{pack.folder ? t.folder : t.zip}</span>
                    </span>
                  }
                  hint={pack.description ?? undefined}
                  checked={pack.on}
                  pending={disabled || pending !== null}
                  onChange={(on) => {
                    turn(pack, on);
                  }}
                />
              </li>
            ))}
          </ul>
        </>
      )}
      {told !== null && error === null && (
        <p role="status" className={dialog.hint}>
          {told}
        </p>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={dialog.actions}>
        <Button size="small" onClick={onClose}>
          {t.close}
        </Button>
      </div>
    </Dialog>
  );
}
