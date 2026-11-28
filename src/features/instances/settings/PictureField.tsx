import { useId, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import dialog from '../../../components/Dialog.module.css';
import { Icon } from '../../../components/Icon';
import type { IconChoice, InstanceSummary } from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { IconPicks } from '../IconPicks';
import type { InstallIconKey } from '../icons/art';
import { ColourPicker } from '../icons/ColourPicker';
import { GROUNDS, autoKey, isInstallIconKey } from '../icons/installIcon';
import iconStyles from '../icons/InstanceIconForm.module.css';
import { PICTURE_FILE_BYTES, dataUrlBlob, squarePng } from '../icons/squarePicture';
import styles from './InstanceSettings.module.css';

const t = strings.instanceSettings;
const ti = strings.installIcons;
const groundNames = () => [
  ti.grounds.g0,
  ti.grounds.g1,
  ti.grounds.g2,
  ti.grounds.g3,
  ti.grounds.g4,
  ti.grounds.g5,
];
/** The most world pictures offered at once. */
const WORLDS_SHOWN = 24;

interface WorldPicture {
  save: string;
  icon: string;
}

/**
 * The installation's picture on the settings card (variant 1): the launcher's
 * own and a row of pixel pictures, the six grounds and any colour, the player's own
 * picture and a world's. Nothing is saved before Save.
 */
export function PictureField({
  instance,
  value,
  onChange,
  onTry,
}: {
  instance: InstanceSummary;
  /** The draft's picture; null keeps the one it has. */
  value: IconChoice | null;
  onChange: (icon: IconChoice) => void;
  /** A colour tried on in the panel, shown in the summary's preview. */
  onTry: (colour: string | null) => void;
}) {
  const groundId = useId();
  const fileInput = useRef<HTMLInputElement>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [worlds, setWorlds] = useState<WorldPicture[] | null>(null);
  const saved = instance.icon;
  // What the picture is with the draft: a pixel picture, the launcher's own, or a picture.
  const effective: IconChoice | { kind: 'saved-picture' } =
    value ??
    (saved === null ? { kind: 'auto' } : saved.kind === 'art' ? saved : { kind: 'saved-picture' });
  const auto = autoKey(instance);
  const artKey = effective.kind === 'art' && isInstallIconKey(effective.key) ? effective.key : null;
  const ground = effective.kind === 'art' ? effective.ground : null;
  const picked: InstallIconKey | null | undefined =
    effective.kind === 'auto' ? null : (artKey ?? undefined);

  const chooseArt = (key: InstallIconKey, on: string) => {
    setProblem(null);
    onChange({ kind: 'art', key, ground: on });
  };

  const takePicture = async (blob: Blob) => {
    const png = await squarePng(blob);
    if (png === null) {
      setProblem(ti.unreadable);
      return;
    }
    setProblem(null);
    onChange({ kind: 'picture', png });
  };

  const openWorlds = async () => {
    const all = await ipc.worldsImportable().catch(() => []);
    const mine = all.find((w) => w.instanceId === instance.id);
    const found: WorldPicture[] = [];
    mine?.saves.forEach((save, i) => {
      const picture = mine.icons?.[i];
      if (typeof picture === 'string' && picture.startsWith('data:image/png;base64,')) {
        found.push({ save, icon: picture });
      }
    });
    setWorlds(found.slice(0, WORLDS_SHOWN));
  };

  return (
    <div className={styles.picture}>
      <IconPicks
        auto={auto}
        value={picked}
        count={4}
        ground={ground}
        onChange={(key) => {
          if (key === null) {
            setProblem(null);
            onChange({ kind: 'auto' });
          } else {
            chooseArt(key, ground ?? GROUNDS[0]);
          }
        }}
      />
      <div role="group" aria-labelledby={groundId} className={iconStyles.grounds}>
        <span id={groundId} className={styles.smallLabel}>
          {t.ground}
        </span>
        {GROUNDS.map((colour, i) => {
          const groundLabel = groundNames()[i];
          return (
            <button
              key={colour}
              type="button"
              className={[iconStyles.swatch, styles.swatch].join(' ')}
              style={{ background: colour }}
              title={groundLabel}
              aria-label={groundLabel}
              aria-pressed={ground === colour}
              onClick={() => {
                chooseArt(artKey ?? auto, colour);
              }}
            />
          );
        })}
        <ColourPicker
          value={ground}
          pressed={ground !== null && !(GROUNDS as readonly string[]).includes(ground)}
          onTry={onTry}
          onChoose={(colour) => {
            onTry(null);
            chooseArt(artKey ?? auto, colour);
          }}
        />
        {/* Beside the palette, as icons; their names come under the pointer. */}
        <button
          type="button"
          className={iconStyles.paletteButton}
          aria-label={t.ownPicture}
          title={`${t.ownPicture}. ${ti.ownHint}`}
          onClick={() => {
            fileInput.current?.click();
          }}
        >
          <Icon name="upload" size={18} />
        </button>
        <button
          type="button"
          className={iconStyles.paletteButton}
          aria-label={t.worldsTitle}
          title={t.worldsTitle}
          aria-haspopup="dialog"
          onClick={() => void openWorlds()}
        >
          <Icon name="worlds" size={18} />
        </button>
      </div>
      <input
        ref={fileInput}
        type="file"
        hidden
        accept="image/png,image/jpeg,image/webp,image/gif"
        onChange={(event) => {
          const file = event.currentTarget.files?.[0];
          event.currentTarget.value = '';
          if (file === undefined) return;
          if (file.size > PICTURE_FILE_BYTES) {
            setProblem(ti.tooBig);
            return;
          }
          void takePicture(file);
        }}
      />
      {problem !== null && (
        <p className={styles.problem} role="alert">
          {problem}
        </p>
      )}
      {worlds !== null && (
        <Dialog
          title={t.worldsTitle}
          onClose={() => {
            setWorlds(null);
          }}
        >
          {worlds.length === 0 ? (
            <p className={iconStyles.hint}>{ti.noWorlds}</p>
          ) : (
            <ul className={iconStyles.worlds} aria-label={ti.worlds}>
              {worlds.map((w) => (
                <li key={w.save}>
                  <button
                    type="button"
                    className={iconStyles.world}
                    onClick={() => {
                      setWorlds(null);
                      const blob = dataUrlBlob(w.icon);
                      if (blob === null) setProblem(ti.unreadable);
                      else void takePicture(blob);
                    }}
                  >
                    <img src={w.icon} alt="" className={iconStyles.worldPicture} />
                    <span className={iconStyles.worldName} dir="auto">
                      {w.save}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
          <div className={dialog.actions}>
            <Button
              size="small"
              onClick={() => {
                setWorlds(null);
              }}
            >
              {t.close}
            </Button>
          </div>
        </Dialog>
      )}
    </div>
  );
}
