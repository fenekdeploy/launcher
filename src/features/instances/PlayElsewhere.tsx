import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, WorldTarget } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { gameLabel } from './loaderLabel';

const t = strings.details.playElsewhere;

/**
 * "Play in another installation": a single-player world is copied into another
 * installation and the game starts there. An installation of an older game than the
 * world's cannot be chosen; the original stays where it is.
 */
export function PlayElsewhere({
  instance,
  world,
  instances,
  onClose,
}: {
  instance: InstanceSummary;
  world: string;
  instances: readonly InstanceSummary[];
  onClose: () => void;
}) {
  const bodyId = useId();
  const [targets, setTargets] = useState<WorldTarget[] | null>(null);
  const [readError, setReadError] = useState<string | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const play = useCommand(async (requestId: string, to: string) => {
    const copy = await ipc.worldCopy(instance.id, world, to, requestId);
    await ipc.setAppSettings({ selectedInstanceId: to });
    return ipc.launchWorld(to, copy);
  });

  useEffect(() => {
    let live = true;
    ipc.worldTargets(instance.id, world).then(
      (found) => {
        if (!live) return;
        setTargets(found);
        setChosen(found.find((target) => !target.newer)?.instanceId ?? null);
      },
      (error: unknown) => {
        if (live) setReadError(describeIpcError(error));
      },
    );
    return () => {
      live = false;
    };
  }, [instance.id, world]);

  const rows = (targets ?? []).flatMap((target) => {
    const found = instances.find((i) => i.id === target.instanceId);
    return found === undefined ? [] : [{ target, instance: found }];
  });
  const picked = rows.find((row) => row.target.instanceId === chosen)?.instance;
  // The world's mods come from its loader: another loader, or none, lacks them.
  const lacksMods =
    picked !== undefined &&
    instance.loader !== null &&
    picked.loader?.kind !== instance.loader.kind;

  return (
    <Dialog title={t.title} describedBy={bodyId} closable={!play.pending} onClose={onClose} wide>
      <p id={bodyId} className={dialog.body}>
        {t.body({ name: world })}
      </p>
      {targets === null && readError === null && <p role="status">{t.checking}</p>}
      {readError !== null && <Notice tone="danger">{readError}</Notice>}
      {targets !== null && rows.length === 0 && <p>{t.none}</p>}
      {rows.length > 0 && (
        <fieldset className={forms.choices} disabled={play.pending}>
          <legend className={dialog.hint}>{t.where}</legend>
          {rows.map(({ target, instance: other }) => (
            <Choice
              key={other.id}
              type="radio"
              name={bodyId}
              title={`${other.displayName} · ${gameLabel(other)}`}
              hint={target.newer ? t.newer : undefined}
              checked={chosen === other.id}
              disabled={target.newer}
              onChange={() => {
                setChosen(other.id);
              }}
            />
          ))}
        </fieldset>
      )}
      {lacksMods && <Notice tone="warning">{t.mods}</Notice>}
      {play.error !== null && <Notice tone="danger">{play.error}</Notice>}
      {play.pending && <p role="status">{t.copying}</p>}
      <div className={dialog.actions}>
        <Button
          variant="primary"
          size="small"
          disabled={chosen === null}
          aria-disabled={play.pending || undefined}
          onClick={() => {
            if (play.pending || chosen === null) return;
            void play.run(chosen).then((run) => {
              if (run !== undefined) onClose();
            });
          }}
        >
          {t.play}
        </Button>
        <Button size="small" disabled={play.pending} onClick={onClose}>
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}
