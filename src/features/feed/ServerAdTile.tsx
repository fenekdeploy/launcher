import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useId, useRef, useState } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { coveredByDialog } from '../../components/dialogStack';
import { Icon } from '../../components/Icon';
import type { AdSpot, AppSnapshot, ServerAd } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { Avatar, CardMenu, KindChip } from './Card';
import { ASPECT } from './mosaic';
import { countAd, useAdPlay, useAdShown, vanillaOf } from './useAdPlay';
import styles from './Feed.module.css';
import { gameVersionName } from '../../lib/format';

const t = strings.feed;
const s = strings.feed.serverAd;
/** The big tile is one ad at a time: no place in a list. */
const TILE: AdSpot = { surface: 'tile', position: null };

/**
 * An ad for a Minecraft server, shaped like the feed's other cards:
 * the banner or the server's icon as the picture, with the label, players
 * online and Play on it; the text, the server, what it is about (its tags)
 * and its address under it. Play installs the chosen version when no vanilla
 * installation of it is ready, then starts the game straight into the server. The ⋯ menu picks another version the server
 * lets in, copies the address and reports the ad. Views and presses are
 * counted for the anonymous statistics.
 */
export function ServerAdTile({ ad, snapshot }: { ad: ServerAd; snapshot: AppSnapshot }) {
  const play = useAdPlay(ad, snapshot, TILE);
  const { version, error, working, running, inGame, idle, label, hint, copy, copied, report } =
    play;
  const [versions, setVersions] = useState(false);
  const versionsId = useId();
  const versionsRef = useRef<HTMLDivElement>(null);
  const playButton = useRef<HTMLButtonElement>(null);
  const tile = useRef<HTMLElement>(null);
  useAdShown(tile, ad, TILE);

  // The versions open on the chosen one; Escape and a click outside close them.
  useEffect(() => {
    if (!versions) return;
    versionsRef.current?.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus();
    const close = (event: PointerEvent | KeyboardEvent) => {
      if (event instanceof KeyboardEvent) {
        if (event.key !== 'Escape' || coveredByDialog(null)) return;
        setVersions(false);
        playButton.current?.focus();
        return;
      }
      if (event.target instanceof Node && versionsRef.current?.contains(event.target)) return;
      setVersions(false);
    };
    document.addEventListener('pointerdown', close, true);
    document.addEventListener('keydown', close);
    return () => {
      document.removeEventListener('pointerdown', close, true);
      document.removeEventListener('keydown', close);
    };
  }, [versions]);

  const choose = (choice: string) => {
    play.pick(choice);
    setVersions(false);
    playButton.current?.focus();
  };

  const players =
    ad.up === false ? s.downShort : ad.online === null ? null : s.players({ online: ad.online });
  const playersInFull =
    ad.up === false
      ? s.down
      : ad.online === null
        ? null
        : ad.max === null
          ? s.onlineOnly({ online: ad.online })
          : s.online({ online: ad.online, max: ad.max });
  const oldest = ad.versions[ad.versions.length - 1] ?? ad.version;
  const newest = ad.versions[0] ?? ad.version;

  const entries: MenuItem[] = [];
  if (ad.versions.length > 1 && !working) {
    entries.push({
      kind: 'item',
      key: 'version',
      label: s.versionItem({ version: gameVersionName(version) }),
      onSelect: () => {
        countAd(ad, 'versionList', TILE);
        setVersions(true);
      },
    });
  }
  entries.push(
    { kind: 'item', key: 'copy', label: s.copy({ address: ad.address }), onSelect: copy },
    { kind: 'separator', key: 'end' },
    { kind: 'item', key: 'report', label: s.report, onSelect: report },
  );

  return (
    <article ref={tile} className={styles.card} aria-label={`${s.label}: ${ad.name}`}>
      <div
        className={[styles.media, styles.adMedia].join(' ')}
        style={{ aspectRatio: ASPECT.wide }}
      >
        {ad.banner !== null ? (
          <img className={styles.adBanner} src={ad.banner} alt="" />
        ) : ad.icon !== null ? (
          <img className={styles.adIcon} src={ad.icon} alt="" />
        ) : (
          <span className={styles.cover} dir="auto">
            {ad.name}
          </span>
        )}
        <span className={[styles.chip, styles.chipAd, styles.topStart].join(' ')}>{s.label}</span>
        <div className={styles.adBar}>
          {players !== null && (
            <span className={styles.chip} title={playersInFull ?? undefined}>
              {ad.up !== false && <Icon name="users" size={14} />}
              <bdi aria-hidden="true">{players}</bdi>
              <span className={styles.visuallyHidden}>{playersInFull}</span>
            </span>
          )}
          <Button
            ref={playButton}
            variant="primary"
            className={styles.adPlay}
            aria-label={`${label}, ${hint}`}
            title={hint}
            disabled={working || running}
            aria-controls={versions ? versionsId : undefined}
            onClick={() => {
              setVersions(false);
              void play.play();
            }}
          >
            <Icon name="play" size={16} className={styles.filled} />
            <span className={styles.adPlayLabel}>{label}</span>
          </Button>
        </div>
      </div>
      <h3 className={styles.cardTitle} dir="auto">
        {ad.text}
      </h3>
      <p className={styles.meta}>
        <span className={styles.source}>
          <Avatar key={ad.icon ?? ''} src={ad.icon} name={ad.name} square />
          <bdi className={styles.sourceName}>{ad.name}</bdi>
        </span>
        <KindChip tone="outline" label={s.label} />
        <span className={styles.date}>{s.kind}</span>
      </p>
      {ad.tags.length > 0 && (
        <ul className={styles.adTags} aria-label={s.tagsLabel}>
          {ad.tags.map((tag) => (
            <li key={tag} className={[styles.kind, styles.kindOutline].join(' ')}>
              {s.tags[tag]}
            </li>
          ))}
        </ul>
      )}
      <p className={styles.adLine} role={copied ? 'status' : undefined}>
        {copied ? (
          s.copied
        ) : (
          <>
            <span dir="ltr">{ad.address}</span> · <span dir="ltr">{version}</span>
            {ad.licensed === true && ` · ${s.licensedOnly}`}
          </>
        )}
      </p>
      {ad.erid !== null && <p className={styles.adLine}>{s.erid({ erid: ad.erid })}</p>}
      {running && !inGame && idle && (
        <p className={styles.adLine} role="status">
          {t.gameRunning}
        </p>
      )}
      {error !== null && <ErrorLine className={styles.adError}>{error}</ErrorLine>}
      <CardMenu
        label={s.menu({ name: ad.name })}
        entries={entries}
        onOpen={() => {
          countAd(ad, 'menu', TILE);
        }}
      />
      {versions && (
        <div
          ref={versionsRef}
          id={versionsId}
          className={styles.adMenu}
          role="menu"
          aria-label={s.chooseVersion({ name: ad.name })}
        >
          <p className={styles.muted}>
            {s.range({ from: gameVersionName(oldest), to: gameVersionName(newest) })}
          </p>
          {ad.versions.map((choice) => {
            const mark =
              choice === ad.version
                ? s.serverVersion
                : vanillaOf(snapshot, choice)?.health === 'ready'
                  ? s.installedMark
                  : '';
            return (
              <button
                key={choice}
                type="button"
                role="menuitemradio"
                aria-checked={choice === version}
                className={styles.adMenuItem}
                onClick={() => {
                  choose(choice);
                }}
              >
                <span dir="ltr">{choice}</span>
                <span className={styles.muted}>{mark}</span>
              </button>
            );
          })}
        </div>
      )}
    </article>
  );
}
