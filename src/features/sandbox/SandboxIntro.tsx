import { useId } from 'react';
import { useAppInfo } from '../../app/useAppInfo';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { InstanceTile } from '../../components/InstanceTile';
import type { InstallIconKey } from '../instances/icons/art';
import { strings } from '../../lib/strings';
import styles from './SandboxIntro.module.css';

/** What is closed in: a game's installation or a hosted world's server. */
export type SandboxPlace = 'installation' | 'world';

/**
 * What the mod sandbox does, shown when the player first turns it on: small
 * pictures, gently, since most mods are honest. On Windows also that the first start
 * asks once for permission.
 */
export function SandboxIntro({
  place,
  onYes,
  onNo,
}: {
  place: SandboxPlace;
  onYes: () => void;
  onNo: () => void;
}) {
  const t = strings.sandboxIntro;
  const leadId = useId();
  const { state } = useAppInfo();
  // Only Windows asks for permission and gets its accounts ready on the first start.
  const windows =
    state.status === 'ready' && (state.info as { os?: string } | null)?.os === 'windows';
  const points: { art: InstallIconKey; title: string; text: string }[] = [
    place === 'installation'
      ? { art: 'grass_block', title: t.gameTitle, text: t.gameText }
      : { art: 'nether_portal', title: t.serverTitle, text: t.serverText },
    { art: 'chest', title: t.filesTitle, text: t.filesText },
  ];
  if (windows)
    points.push({
      art: 'clock',
      title: place === 'installation' ? t.firstStartTitle : t.firstOpenTitle,
      text: t.firstText,
    });
  return (
    <Dialog title={t.title} describedBy={leadId} onClose={onNo}>
      <p id={leadId} className={styles.lead}>
        {t.lead}
      </p>
      <ul className={styles.points}>
        {points.map((point) => (
          <li key={point.art} className={styles.point}>
            <InstanceTile
              id={`sandbox-${point.art}`}
              size={56}
              look={{ kind: 'art', key: point.art, ground: null }}
            />
            <span className={styles.text}>
              <strong>{point.title}</strong>
              <span>{point.text}</span>
            </span>
          </li>
        ))}
      </ul>
      <div className={dialog.actions}>
        <Button variant="primary" size="small" onClick={onYes}>
          {t.turnOn}
        </Button>
        <Button size="small" onClick={onNo}>
          {t.notNow}
        </Button>
      </div>
    </Dialog>
  );
}
