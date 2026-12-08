import { useEffect, useId, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { coveredByDialog } from '../../components/dialogStack';
import { Notice } from '../../components/Notice';
import { StatusBadge } from '../../components/StatusBadge';
import type { AppSnapshot, FeedProblem, NoteCard, NoteView, OurAction } from '../../lib/contracts';
import { feedProblem, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { NoteBlocks } from './NoteBlocks';
import { OurButton } from './OurButton';
import { pictureAspect } from './mosaic';
import { kindLabel } from './parts';
import { pictureUrl } from './pictureUrl';
import { VersionAction } from './VersionAction';
import { shortDate } from './when';
import styles from './Feed.module.css';
import { gameVersionName } from '../../lib/format';

const t = strings.feed;

/** The shape of the wide pictures minecraft.net puts over its patch notes. */
const HERO_ASPECT = 1170 / 500;

/** A picture's own shape from its size, else `otherwise`. */
function shapeOf(width: number | null, height: number | null, otherwise: number): number {
  const aspect = width !== null && height !== null && height > 0 ? width / height : NaN;
  return Number.isFinite(aspect) && aspect > 0 ? aspect : otherwise;
}

/** Whether a picture fills its frame cut a little, rather than shown whole. */
function fits(aspect: number, frame: number | null): boolean {
  return frame === null || Math.abs(Math.log(aspect / frame)) < Math.log(1.35);
}

interface NotePanelProps {
  /** The card the note was opened from: shown while the note loads. */
  card: NoteCard;
  snapshot: AppSnapshot;
  onClose: () => void;
  /** Opens a link of the note in the browser. */
  onLink: (url: string) => void;
  /** Opens Installations with this installation selected. */
  onOpenInstallations: (instanceId: string | null) => void;
  /** Opens the new-installation form with this game version chosen. */
  onInstallVersion: (versionId: string) => void;
  /** Runs our article's own action, beside its title. */
  onOurAction?: ((id: string, action: OurAction) => void) | undefined;
  /** Plays a video of our article in the launcher's player. */
  onVideo?: ((id: string) => void) | undefined;
}

/**
 * A whole patch note or news article in a dialog in the middle of the
 * window. A machine-translated note can show its original; a
 * version's note has Play or Install for that version.
 */
export function NotePanel({
  card,
  snapshot,
  onClose,
  onLink,
  onOpenInstallations,
  onInstallVersion,
  onOurAction,
  onVideo,
}: NotePanelProps) {
  const titleId = useId();
  const closeRef = useRef<HTMLButtonElement>(null);
  const [original, setOriginal] = useState(false);
  const [loaded, setLoaded] = useState<{ original: boolean; view: NoteView } | null>(null);
  const [failed, setFailed] = useState<{ original: boolean; problem: FeedProblem } | null>(null);
  const view = loaded?.original === original ? loaded.view : null;
  const problem = failed?.original === original ? failed.problem : null;
  const note = view?.note ?? null;
  const shown = note ?? card;
  // The picture's frame keeps its size from the first frame: a version's
  // note gets the wide picture of its article, any other the card's own.
  const frame =
    card.version !== null
      ? HERO_ASPECT
      : pictureUrl(card.image) !== null
        ? pictureAspect(card.imageWidth, card.imageHeight)
        : null;
  // The picture comes once the note has: the whole note's wide one, else the
  // card's own, so no picture is swapped for another in sight.
  const settled = view !== null || problem !== null;
  const hero = pictureUrl(note?.hero ?? null);
  const image = settled ? (hero ?? pictureUrl(shown.image)) : null;
  const imageAspect =
    hero !== null
      ? shapeOf(note?.heroWidth ?? null, note?.heroHeight ?? null, HERO_ASPECT)
      : pictureAspect(shown.imageWidth, shown.imageHeight);
  // Until the note comes the frame stands empty where its picture will be.
  const framed = settled ? image !== null : frame !== null;
  const [drawn, setDrawn] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    ipc
      .feedNote(card.id, original)
      .then((answer) => {
        if (current) setLoaded({ original, view: answer });
      })
      .catch((error: unknown) => {
        if (current) setFailed({ original, problem: feedProblem(error) });
      });
    return () => {
      current = false;
    };
  }, [card.id, original]);

  // Focus moves into the dialog and back to what opened it.
  useEffect(() => {
    const opener = document.activeElement;
    closeRef.current?.focus();
    return () => {
      if (opener instanceof HTMLElement) opener.focus();
    };
  }, []);

  useEffect(() => {
    const listener = (event: KeyboardEvent) => {
      // Escape closes a dialog over the note (a download question) first.
      if (event.key === 'Escape' && !coveredByDialog(null)) onClose();
    };
    window.addEventListener('keydown', listener);
    return () => {
      window.removeEventListener('keydown', listener);
    };
  }, [onClose]);

  // Our article's own button, as its note gives it.
  const ownAction =
    onOurAction !== undefined &&
    card.id.startsWith('l-') &&
    note?.action != null &&
    note.button != null
      ? { action: note.action, label: note.button }
      : null;

  // A translated note, or its original now shown instead.
  const translatable = card.translated || original;

  return createPortal(
    <div
      className={styles.backdrop}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div role="dialog" aria-modal="true" aria-labelledby={titleId} className={styles.dialog}>
        <header className={styles.drawerHead}>
          <div className={styles.drawerTitle}>
            <div className={styles.badges}>
              <StatusBadge tone="neutral" label={kindLabel(shown)} />
              {shown.version !== null && (
                <bdi className={styles.muted}>{gameVersionName(shown.version)}</bdi>
              )}
              <span className={styles.muted}>{shortDate(shown.date)}</span>
            </div>
            <div className={styles.titleRow}>
              <h2 id={titleId}>{shown.title}</h2>
              {ownAction !== null && (
                <div className={styles.titleAction}>
                  <OurButton
                    action={ownAction.action}
                    label={ownAction.label}
                    onPress={() => {
                      onOurAction?.(card.id, ownAction.action);
                    }}
                  />
                </div>
              )}
              {shown.version !== null && (
                <div className={styles.titleAction}>
                  <VersionAction
                    snapshot={snapshot}
                    version={shown.version}
                    variant="primary"
                    onOpenInstallations={onOpenInstallations}
                    onInstallVersion={onInstallVersion}
                  />
                </div>
              )}
            </div>
          </div>
          <Button
            ref={closeRef}
            variant="ghost"
            size="small"
            aria-label={strings.dialogClose}
            title={strings.dialogClose}
            onClick={onClose}
          >
            <Icon name="x" size={18} />
          </Button>
        </header>
        {translatable && (
          <div className={styles.translation}>
            <button
              type="button"
              className={styles.pill}
              aria-pressed={original}
              onClick={() => {
                setOriginal((value) => !value);
              }}
            >
              {t.original}
            </button>
            {!original && (
              <span className={styles.muted}>
                {card.translation === 'machine+ai' ? t.translationProofread : t.translationMachine}
              </span>
            )}
          </div>
        )}
        {view?.stale === true && <Notice tone="warning">{t.noteStale}</Notice>}
        <div className={styles.noteBody} lang={note?.lang ?? undefined}>
          {framed && (
            <div
              className={styles.notePicture}
              style={{ aspectRatio: String(frame ?? imageAspect) }}
            >
              {image !== null && (
                <img
                  src={image}
                  alt=""
                  // A picture far from the frame's shape is shown whole, on the frame's ground.
                  className={fits(imageAspect, frame) ? styles.cover : styles.contain}
                  data-drawn={drawn === image || undefined}
                  onLoad={() => {
                    setDrawn(image);
                  }}
                />
              )}
            </div>
          )}
          {problem !== null && view === null ? (
            <Notice tone="danger">{t.problems[problem]}</Notice>
          ) : note === null ? (
            <p role="status">{t.noteLoading}</p>
          ) : (
            <NoteBlocks
              blocks={note.blocks}
              onLink={onLink}
              onVideo={onVideo}
              videoLabel={t.ours.video}
            />
          )}
        </div>
        {shown.url !== null && (
          <footer className={styles.drawerActions}>
            <Button
              onClick={() => {
                if (shown.url !== null) onLink(shown.url);
              }}
            >
              {t.readOnSite}
            </Button>
          </footer>
        )}
      </div>
    </div>,
    document.body,
  );
}
