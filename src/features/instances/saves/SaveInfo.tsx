import { useEffect, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import dialog from '../../../components/Dialog.module.css';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import type { SaveDetails, SaveSummary } from '../../../lib/contracts';
import { formatBytes } from '../../../lib/format';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { useSaveMap } from '../../worlds/useSaveMap';
import { Fact } from '../InstanceOverview';
import { WorldAdvancements } from '../WorldAdvancements';
import { WorldQuests } from '../WorldQuests';
import { SaveIcon } from './SaveRow';
import { SaveRules } from './SaveRules';
import { playedText, whenText } from './saveLine';
import styles from './Saves.module.css';

const t = strings.details.saves;

/**
 * A world's details: its seed with "Copy", mode, version, time played, last
 * played and size, read from its `level.dat` when opened; its difficulty and cheats to
 * change (shown as facts where the launcher does not change them); and its
 * advancements and quests.
 */
export function SaveInfo({
  instanceId,
  world,
  quickPlay,
  disabled,
  onPlay,
  onClose,
  onChanged,
}: {
  instanceId: string;
  world: SaveSummary;
  quickPlay: boolean;
  disabled: boolean;
  onPlay: () => void;
  onClose: () => void;
  /** The world's files changed (its rules): the list reads them again. */
  onChanged: () => void;
}) {
  const [details, setDetails] = useState<SaveDetails | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    let live = true;
    ipc.saveDetails(instanceId, world.folder).then(
      (found) => {
        if (live) setDetails(found);
      },
      (failed: unknown) => {
        if (live) setError(describeIpcError(failed));
      },
    );
    return () => {
      live = false;
    };
  }, [instanceId, world.folder]);

  const mapBox = useRef<HTMLDivElement>(null);
  const map = useSaveMap({ kind: 'save', instanceId, save: world.folder }, mapBox);
  const withMap = world.playedTicks !== 0 && map !== null;

  const shown = details ?? world;
  const unknown = t.info.unknown;
  return (
    <Dialog title={shown.name} onClose={onClose} wide>
      <div className={styles.infoHead}>
        <SaveIcon icon={shown.icon} large />
        {details?.bytes != null && (
          <span className={styles.line}>{formatBytes(details.bytes)}</span>
        )}
      </div>
      {details === null && error === null && <p role="status">{t.info.reading}</p>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={styles.infoWrap}>
        <div className={[styles.infoBody, withMap ? styles.withMap : ''].join(' ')}>
          {withMap && (
            <figure className={styles.map}>
              <div ref={mapBox} className={styles.mapBox}>
                {map !== undefined && (
                  <img
                    className={styles.mapPicture}
                    src={map}
                    alt={t.map.alt({ name: shown.name })}
                  />
                )}
              </div>
              <figcaption className={styles.mapCaption}>{t.map.title}</figcaption>
            </figure>
          )}
          {details !== null && (
            <ul className={styles.facts}>
              {details.seed !== null && (
                <li className={styles.seed}>
                  <ul className={styles.factList}>
                    <Fact
                      icon="die"
                      term={t.info.seed}
                      title={
                        <span dir="ltr" className={styles.code}>
                          {details.seed}
                        </span>
                      }
                    />
                  </ul>
                  <Button
                    size="small"
                    onClick={() => {
                      const seed = details.seed ?? '';
                      void navigator.clipboard.writeText(seed).then(
                        () => {
                          setCopied(true);
                        },
                        () => undefined,
                      );
                    }}
                  >
                    <Icon name={copied ? 'check' : 'copy'} size={16} />
                    {copied ? t.info.seedCopied : t.info.copySeed}
                  </Button>
                </li>
              )}
              <Fact
                icon="sword"
                term={t.info.mode}
                title={details.mode === null ? unknown : t.modes[details.mode]}
              />
              {!details.rules && (
                <>
                  <Fact
                    icon="gauge"
                    term={t.info.difficulty}
                    title={
                      details.difficulty === null ? unknown : t.difficulties[details.difficulty]
                    }
                  />
                  <Fact
                    icon="console"
                    term={t.info.cheats}
                    title={
                      details.cheats === null
                        ? unknown
                        : details.cheats
                          ? t.info.cheatsOn
                          : t.info.cheatsOff
                    }
                  />
                </>
              )}
              <Fact
                icon="cube"
                term={t.info.version}
                title={<bdi dir="ltr">{details.version ?? unknown}</bdi>}
              />
              <Fact
                icon="clock"
                term={t.info.played}
                title={details.playedTicks === null ? unknown : playedText(details.playedTicks)}
              />
              <Fact
                icon="pin"
                term={t.info.last}
                title={details.lastPlayed === null ? unknown : whenText(details.lastPlayed)}
              />
            </ul>
          )}
        </div>
      </div>
      {details?.rules != null && (
        <SaveRules
          instanceId={instanceId}
          save={world.folder}
          initial={details.rules}
          disabled={disabled}
          onChange={(rules) => {
            setDetails((d) =>
              d === null
                ? d
                : {
                    ...d,
                    mode: rules.hardcore ? 'hardcore' : (rules.mode ?? d.mode),
                    difficulty: rules.hardcore ? 'hard' : rules.difficulty,
                    cheats: rules.cheats ?? d.cheats,
                  },
            );
            onChanged();
          }}
        />
      )}
      {details !== null && (
        <>
          <WorldAdvancements instanceId={instanceId} world={world.folder} worldName={shown.name} />
          <WorldQuests instanceId={instanceId} world={world.folder} worldName={shown.name} />
        </>
      )}
      <div className={dialog.actions}>
        {quickPlay && (
          <Button
            variant="primary"
            size="small"
            title={disabled ? t.busy : undefined}
            aria-disabled={disabled || undefined}
            onClick={() => {
              if (!disabled) onPlay();
            }}
          >
            <Icon name="play" size={16} />
            {t.play}
          </Button>
        )}
        <Button size="small" onClick={onClose}>
          {t.info.close}
        </Button>
      </div>
    </Dialog>
  );
}
