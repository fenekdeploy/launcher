import { useCallback, useId, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import { InstanceTile } from '../../../components/InstanceTile';
import { Notice } from '../../../components/Notice';
import { Panel } from '../../../components/Panel';
import type { IconChoice, InstanceSummary } from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { useCommand } from '../../../lib/useCommand';
import type { InstallIconKey } from './art';
import { ColourPicker } from './ColourPicker';
import { useIconSource } from './iconSources';
import {
  GROUNDS,
  autoKey,
  iconName,
  installIconKeys,
  lookOf,
  type IconSource,
} from './installIcon';
import { PICTURE_FILE_BYTES, dataUrlBlob, squarePng } from './squarePicture';
import styles from './InstanceIconForm.module.css';

const t = strings.installIcons;
const groundNames = () => [
  t.grounds.g0,
  t.grounds.g1,
  t.grounds.g2,
  t.grounds.g3,
  t.grounds.g4,
  t.grounds.g5,
];
/** The most world pictures offered at once. */
const WORLDS_SHOWN = 24;

interface WorldPicture {
  save: string;
  icon: string;
}

/**
 * The picture an installation shows: one of the launcher's pixel pictures
 * on a ground of the six or any colour, the player's own picture cut to a square,
 * a picture of one of its worlds, or the launcher's own choice again. Each choice
 * is saved at once. Keyed by instance id by the parent.
 */
export function InstanceIconForm({ instance }: { instance: InstanceSummary }) {
  const headingId = useId();
  const picturesId = useId();
  const groundId = useId();
  const hintId = useId();
  const fileInput = useRef<HTMLInputElement>(null);
  const shared = useIconSource(instance.id);
  const source: IconSource = shared ?? {
    id: instance.id,
    versionId: instance.versionId,
    loader: instance.loader,
    icon: instance.icon ?? null,
    pack: null,
    packProject: null,
    picture: null,
  };
  const icon = instance.icon ?? null;
  const look = lookOf(source);
  const chosenKey: InstallIconKey = look.kind === 'art' ? look.key : autoKey(source);
  const ground = icon?.kind === 'art' ? icon.ground : null;
  // The colour being picked, shown before it is saved.
  const [draft, setDraft] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [worlds, setWorlds] = useState<WorldPicture[] | null>(null);
  const save = useCommand((requestId: string, choice: IconChoice) =>
    ipc.setInstanceIcon({ instanceId: instance.id, icon: choice }, requestId),
  );

  const choose = (choice: IconChoice) => {
    if (save.pending) return;
    setProblem(null);
    setDraft(null);
    void save.run(choice);
  };
  const chooseArt = (key: InstallIconKey, on: string) => {
    choose({ kind: 'art', key, ground: on });
  };

  const tryColour = useCallback((colour: string | null) => {
    setDraft(colour);
  }, []);

  const takePicture = async (blob: Blob) => {
    const png = await squarePng(blob);
    if (png === null) {
      setProblem(t.unreadable);
      return;
    }
    choose({ kind: 'picture', png });
  };

  const openWorlds = async () => {
    if (worlds !== null) {
      setWorlds(null);
      return;
    }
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

  const shownGround = draft ?? ground;
  const preview =
    draft !== null ? { kind: 'art' as const, key: chosenKey, ground: draft } : undefined;
  const now =
    icon?.kind === 'picture' && look.kind === 'image'
      ? t.nowPicture
      : icon?.kind === 'art'
        ? t.now({ name: iconName(chosenKey) })
        : look.kind === 'image'
          ? t.nowPack
          : t.nowAuto({ name: iconName(chosenKey) });

  return (
    <Panel title={t.title} level={4} headingId={headingId}>
      <div className={styles.form} aria-busy={save.pending || undefined}>
        <div className={styles.current}>
          <InstanceTile id={instance.id} size={56} look={preview} />
          <p className={styles.now}>{now}</p>
        </div>
        <div role="group" aria-labelledby={picturesId} className={styles.block}>
          <span id={picturesId} className={styles.label}>
            {t.pictures}
          </span>
          <div className={styles.picks}>
            {installIconKeys().map((key) => (
              <button
                key={key}
                type="button"
                className={styles.pick}
                title={iconName(key)}
                aria-label={iconName(key)}
                aria-pressed={icon?.kind === 'art' && icon.key === key}
                onClick={() => {
                  chooseArt(key, shownGround ?? GROUNDS[0]);
                }}
              >
                <InstanceTile
                  id={instance.id}
                  size={40}
                  look={{ kind: 'art', key, ground: shownGround }}
                />
              </button>
            ))}
          </div>
        </div>
        <div role="group" aria-labelledby={groundId} className={styles.grounds}>
          <span id={groundId} className={styles.label}>
            {t.ground}
          </span>
          {GROUNDS.map((colour, i) => {
            const groundLabel = groundNames()[i];
            return (
              <button
                key={colour}
                type="button"
                className={styles.swatch}
                style={{ background: colour }}
                title={groundLabel}
                aria-label={groundLabel}
                aria-pressed={ground === colour}
                onClick={() => {
                  chooseArt(chosenKey, colour);
                }}
              />
            );
          })}
          <ColourPicker
            value={ground}
            pressed={ground !== null && !(GROUNDS as readonly string[]).includes(ground)}
            disabled={save.pending}
            onTry={tryColour}
            onChoose={(colour) => {
              chooseArt(chosenKey, colour);
            }}
          />
        </div>
        <div className={styles.actions}>
          <Button
            aria-describedby={hintId}
            onClick={() => {
              fileInput.current?.click();
            }}
          >
            <Icon name="upload" size={18} />
            {t.own}
          </Button>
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
                setProblem(t.tooBig);
                return;
              }
              void takePicture(file);
            }}
          />
          <Button aria-expanded={worlds !== null} onClick={() => void openWorlds()}>
            <Icon name="worlds" size={18} />
            {t.world}
          </Button>
          <Button
            variant="ghost"
            onClick={() => {
              choose({ kind: 'auto' });
            }}
          >
            <Icon name="refresh" size={18} />
            {t.auto}
          </Button>
        </div>
        <p id={hintId} className={styles.hint}>
          {t.ownHint}
        </p>
        {worlds !== null &&
          (worlds.length === 0 ? (
            <p className={styles.hint}>{t.noWorlds}</p>
          ) : (
            <ul className={styles.worlds} aria-label={t.worlds}>
              {worlds.map((w) => (
                <li key={w.save}>
                  <button
                    type="button"
                    className={styles.world}
                    onClick={() => {
                      const blob = dataUrlBlob(w.icon);
                      if (blob === null) setProblem(t.unreadable);
                      else void takePicture(blob);
                    }}
                  >
                    <img src={w.icon} alt="" className={styles.worldPicture} />
                    <span className={styles.worldName} dir="auto">
                      {w.save}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          ))}
        {(problem ?? save.error) !== null && <Notice tone="danger">{problem ?? save.error}</Notice>}
      </div>
    </Panel>
  );
}
