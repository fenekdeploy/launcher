import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import type { InstanceSummary, SmoothRecord } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { emoteUrl } from '../friends/emotes';
import { putIn } from './smoothParts';
import styles from './SmoothAutoWindow.module.css';

const t = strings.smooth;

/** The picture of each part of the plan, from the chat's emotes. */
const PART_ART: Record<string, string> = {
  video: 'block_workbench',
  near: 'loot_compass',
  distance: 'loot_spyglass',
  retina: 'block_glow',
  renderer: 'mech_torch',
  entityculling: 'loot_map',
  lithium: 'loot_pick',
  ferritecore: 'loot_star_core',
  c2me: 'block_grass',
};

/** An installation whose "Smooth play" turned itself on and whose window waits. */
function waiting(instance: InstanceSummary): instance is InstanceSummary & {
  smooth: SmoothRecord;
} {
  const record = instance.smooth;
  return (
    record !== null &&
    record.auto === true &&
    record.told !== true &&
    (record.parts ?? []).length > 0 &&
    !instance.busy
  );
}

/**
 * "We made your game smoother": once, after "Smooth play" turned itself on after
 * a slow game, what happened and what it changed, with a way to put it all back.
 */
export function SmoothAutoWindow({ instances }: { instances: InstanceSummary[] }) {
  // Closed after its answer could not be saved: gone until the launcher starts again.
  const [hidden, setHidden] = useState<readonly string[]>([]);
  const instance = instances.find((i) => waiting(i) && !hidden.includes(i.id));
  if (instance === undefined || !waiting(instance)) return null;
  return (
    <Told
      key={instance.id}
      instance={instance}
      onHide={() => {
        setHidden((ids) => [...ids, instance.id]);
      }}
    />
  );
}

function Told({
  instance,
  onHide,
}: {
  instance: InstanceSummary & { smooth: SmoothRecord };
  onHide: () => void;
}) {
  const leadId = useId();
  const id = instance.id;
  const record = instance.smooth;
  const told = useCommand((requestId: string) => ipc.smoothTold({ instanceId: id }, requestId));
  const back = useCommand((requestId: string) => ipc.smoothOff({ instanceId: id }, requestId));
  const pending = told.pending || back.pending;
  const error = told.error ?? back.error;
  const before = record.before ?? null;
  const name = instance.displayName;
  // The number that made it turn on: frames a second when they were few, else the
  // slowest frames of a game that kept stuttering.
  const lead =
    before === null
      ? null
      : record.slow === true
        ? t.auto.lead({ fps: before.fps, name })
        : t.auto.leadLow({ fps: before.low, name });
  const shown = record.need === 'gpu' && record.slow !== true ? 'spare' : record.need;
  const minutes = Math.round((record.trial?.need ?? 600) / 60);
  const scale = instance.retinaScale ?? null;
  // The answer could not be saved: the error has been shown, and closing again lets
  // the window go for this session instead of holding the launcher.
  const close = () => {
    if (pending) return;
    if (error !== null) onHide();
    else void told.run();
  };
  return (
    <Dialog
      title={t.auto.title}
      describedBy={leadId}
      onClose={close}
      initialFocus="dialog"
      help={t.auto.help}
      closable={!pending}
      sheet
    >
      <div className={styles.body}>
        <div className={styles.top}>
          <span className={styles.mascot}>
            <img src={emoteUrl('fenek_cool')} alt="" />
          </span>
          <p id={leadId} className={styles.lead}>
            {lead}
          </p>
        </div>
        <p className={styles.need}>
          {t.need[shown]} <span className={styles.tech}>· {t.needTech[shown]}</span>
        </p>
        <ul className={styles.list}>
          {(record.parts ?? []).map((part) => {
            const item = putIn(part, instance.resolution, scale);
            return (
              <li key={part.name} className={styles.row}>
                <img src={emoteUrl(PART_ART[part.name] ?? 'loot_gem')} alt="" />
                <span className={styles.rowText}>
                  <strong>{item.plain}</strong>
                  {item.tech !== '' && <span>{item.tech}</span>}
                </span>
              </li>
            );
          })}
        </ul>
        <p className={styles.check}>{t.auto.check({ minutes })}</p>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={dialog.actions}>
          <Button variant="primary" size="small" disabled={pending} onClick={close}>
            {t.auto.ok}
          </Button>
          <Button
            size="small"
            disabled={pending}
            onClick={() => {
              void back.run();
            }}
          >
            {t.auto.back}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
