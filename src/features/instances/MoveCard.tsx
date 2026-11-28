import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import type { AppSnapshot, ModsImportPlace } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { isPhoneLauncher, PHONE_NAMES } from '../mods/phoneMove';
import { onPhone } from './onPhone';
import styles from './MoveCard.module.css';

/** The phone launcher found when the card last looked, so it does not blink in again. */
let seen: ModsImportPlace | null = null;

/**
 * The home card for another phone launcher installed on this phone: its builds
 * can move here. Gone for good with its close button, or once a move is done.
 */
export function MoveCard({
  snapshot,
  onGo,
}: {
  snapshot: AppSnapshot;
  onGo: (place: ModsImportPlace) => void;
}) {
  const t = strings.mods.bringIn.phone;
  const [place, setPlace] = useState<ModsImportPlace | null>(seen);
  const onboarding = snapshot.settings.onboarding;
  const hidden = onboarding.hintsSeen.includes('phone_move');
  const wanted = onPhone() && !hidden && snapshot.settings.writable;
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    void ipc
      .modsImportPlaces()
      .then((found) => {
        seen = (Array.isArray(found) ? found : []).find((p) => isPhoneLauncher(p.launcher)) ?? null;
        if (live) setPlace(seen);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [wanted]);
  const hide = useCommand((requestId: string) =>
    ipc.setAppSettings({ onboarding: { hintSeen: 'phone_move' } }, requestId),
  );
  if (!wanted || place === null) return null;
  const launcher = isolate(PHONE_NAMES[place.launcher] ?? place.launcher);
  return (
    <section className={styles.card} aria-label={t.cardTitle({ launcher })}>
      <InstanceTile id="" size={56} look={{ kind: 'art', key: 'chest', ground: null }} />
      <span className={styles.text}>
        <strong>{t.cardTitle({ launcher })}</strong>
        <span>{t.cardText({ launcher })}</span>
      </span>
      <button
        type="button"
        className={styles.close}
        aria-label={t.hide}
        title={t.hide}
        aria-disabled={hide.pending || undefined}
        onClick={() => {
          if (!hide.pending) void hide.run();
        }}
      >
        <Icon name="x" size={16} />
      </button>
      <Button
        variant="primary"
        className={styles.go}
        onClick={() => {
          onGo(place);
        }}
      >
        <Icon name="import" size={18} />
        {t.go}
      </Button>
    </section>
  );
}
