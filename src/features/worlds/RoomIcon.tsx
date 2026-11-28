import { useCallback, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { InstanceTile, type InstanceTileSize } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import type { WorldsRoom, WorldsRoomIcon } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import type { InstallIconKey } from '../instances/icons/art';
import { ColourPicker } from '../instances/icons/ColourPicker';
import { GROUNDS, iconName, installIconKeys } from '../instances/icons/installIcon';
import pickers from '../instances/icons/InstanceIconForm.module.css';
import { GROUND, drawable, ownKey, roomLook } from './roomLook';
import { worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';

const t = strings.installIcons;
const m = strings.worlds.manage;
const groundNames = () => [
  t.grounds.g0,
  t.grounds.g1,
  t.grounds.g2,
  t.grounds.g3,
  t.grounds.g4,
  t.grounds.g5,
];

/** The picture standing for a room, as installations have theirs. Decorative. */
export function RoomTile({
  room,
  size = 40,
  className,
}: {
  room: Pick<WorldsRoom, 'id' | 'minecraft' | 'icon'>;
  size?: InstanceTileSize;
  className?: string | undefined;
}) {
  return (
    <InstanceTile id={`room:${room.id}`} size={size} look={roomLook(room)} className={className} />
  );
}

/**
 * A room's picture for every member (its managers choose): one of the launcher's pixel
 * pictures on one of the six grounds or any colour, or the launcher's own choice again.
 * Saved with Save, as the room's name is.
 */
export function RoomIconDialog({
  room,
  onClose,
  onSaved,
}: {
  room: WorldsRoom;
  onClose: () => void;
  onSaved: () => void;
}) {
  const picturesId = useId();
  const groundId = useId();
  const chosen = drawable(room.icon);
  const [key, setKey] = useState<InstallIconKey>(
    chosen === null ? ownKey(room) : (chosen.key as InstallIconKey),
  );
  const [ground, setGround] = useState<string>(chosen?.ground ?? GROUNDS[0]);
  // The colour being picked, shown before it is chosen.
  const [draft, setDraft] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const shown = draft ?? ground;

  const tryColour = useCallback((colour: string | null) => {
    setDraft(colour);
  }, []);

  const save = (icon: WorldsRoomIcon | null) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    ipc
      .worldsSetIcon(room.id, room.revision, icon)
      .then(() => {
        onSaved();
        onClose();
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
        setBusy(false);
      });
  };

  return (
    <Dialog title={m.iconTitle} onClose={onClose} wide>
      <div className={pickers.form} aria-busy={busy || undefined}>
        <div className={pickers.current}>
          <InstanceTile
            id={`room:${room.id}`}
            size={56}
            look={{ kind: 'art', key, ground: shown }}
          />
          <p className={pickers.now}>{t.now({ name: iconName(key) })}</p>
        </div>
        <div role="group" aria-labelledby={picturesId} className={pickers.block}>
          <span id={picturesId} className={pickers.label}>
            {t.pictures}
          </span>
          <div className={[pickers.picks, styles.iconPicks].join(' ')}>
            {installIconKeys().map((each) => (
              <button
                key={each}
                type="button"
                className={pickers.pick}
                title={iconName(each)}
                aria-label={iconName(each)}
                aria-pressed={each === key}
                onClick={() => {
                  setKey(each);
                }}
              >
                <InstanceTile
                  id={`room:${room.id}`}
                  size={40}
                  look={{ kind: 'art', key: each, ground: shown }}
                />
              </button>
            ))}
          </div>
        </div>
        <div role="group" aria-labelledby={groundId} className={pickers.grounds}>
          <span id={groundId} className={pickers.label}>
            {t.ground}
          </span>
          {GROUNDS.map((colour, i) => {
            const groundLabel = groundNames()[i];
            return (
              <button
                key={colour}
                type="button"
                className={pickers.swatch}
                style={{ background: colour }}
                title={groundLabel}
                aria-label={groundLabel}
                aria-pressed={ground === colour}
                onClick={() => {
                  setDraft(null);
                  setGround(colour);
                }}
              />
            );
          })}
          <ColourPicker
            value={ground}
            pressed={!(GROUNDS as readonly string[]).includes(ground)}
            disabled={busy}
            onTry={tryColour}
            onChoose={(colour) => {
              setDraft(null);
              setGround(colour.toLowerCase());
            }}
          />
        </div>
        <p className={pickers.hint}>{m.iconHint}</p>
        {error !== null && <Notice tone="danger">{error}</Notice>}
      </div>
      <div className={dialog.actions}>
        <Button
          variant="ghost"
          disabled={busy || chosen === null}
          onClick={() => {
            save(null);
          }}
        >
          {t.auto}
        </Button>
        <span className={styles.grow} />
        <Button onClick={onClose}>{strings.worlds.cancel}</Button>
        <Button
          variant="primary"
          aria-busy={busy || undefined}
          onClick={() => {
            if (GROUND.test(ground)) save({ key, ground });
          }}
        >
          {m.save}
        </Button>
      </div>
    </Dialog>
  );
}
