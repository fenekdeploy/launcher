import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { Icon } from '../../components/Icon';
import type { ModsProject, ModsReview, ModsTranslation } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { Segmented } from '../../components/Segmented';
import a11y from '../../components/a11y.module.css';
import { Dialog } from '../../components/Dialog';
import { coveredByDialog } from '../../components/dialogStack';
import { ourPicture, trailerOf, videoOf } from './helpers';
import { ProjectReview } from './ProjectReview';
import { TrailerTile, VideoStrip } from './ProjectTrailer';
import { RichText } from './RichText';
import catalog from './Catalog.module.css';
import styles from './Project.module.css';
import { onPhone } from '../instances/onPhone';

/** A finger goes this far across a picture, in pixels, to turn it. */
const SWIPE = 40;

/** Pictures drawn at most; the core keeps no more. */
const PICTURES = 64;

/** While the catalog translates a description just opened: asked again this often, … */
const TRANSLATION_WAIT_MS = 10_000;
/** … this many times (three minutes), then the page stays untranslated. */
const TRANSLATION_ASKS = 18;

/**
 * The project's translation into the interface's language: the one the page came with,
 * or, while that one is being made, asked for again until it is ready.
 */
function useTranslation(project: ModsProject): {
  translation: ModsTranslation | null;
  waiting: boolean;
  /** It became ready while the page was open. */
  late: boolean;
} {
  const [translation, setTranslation] = useState(project.translation ?? null);
  const [asks, setAsks] = useState(0);
  const [late, setLate] = useState(false);
  const pending = translation?.state === 'pending';
  const waiting = pending && asks < TRANSLATION_ASKS;
  useEffect(() => {
    if (!waiting) return;
    let live = true;
    const timer = window.setTimeout(() => {
      ipc.modsProject(project.id).then(
        (found) => {
          if (!live) return;
          const next = found.translation ?? null;
          setTranslation(next);
          if (next?.state === 'machine') setLate(true);
          setAsks((n) => n + 1);
        },
        () => {
          if (live) setAsks(TRANSLATION_ASKS);
        },
      );
    }, TRANSLATION_WAIT_MS);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [waiting, asks, project.id]);
  return { translation, waiting, late };
}

export interface Picture {
  thumb: string;
  full: string;
  title: string;
  description: string;
}

/** The gallery's pictures the interface may draw: ours only. */
function picturesOf(project: ModsProject): Picture[] {
  const pictures: Picture[] = [];
  for (const picture of project.gallery.slice(0, PICTURES)) {
    const full = ourPicture(picture.url) ?? ourPicture(picture.thumb);
    const thumb = ourPicture(picture.thumb) ?? full;
    if (full === null || thumb === null) continue;
    pictures.push({ thumb, full, title: picture.title, description: picture.description });
  }
  return pictures;
}

/** Our review's pictures, each once: they stand in for the author's gallery where we have
 * a review. */
function reviewPictures(review: ModsReview): Picture[] {
  return review.sections
    .flatMap((section) => section.pictures)
    .slice(0, PICTURES)
    .map((shot) => ({ thumb: shot.thumb, full: shot.full, title: shot.caption, description: '' }));
}

/** One picture at full size, with the previous and next on the arrow keys. */
export function PictureDialog({
  pictures,
  index,
  onIndex,
  onClose,
}: {
  pictures: Picture[];
  index: number;
  onIndex: (index: number) => void;
  onClose: () => void;
}) {
  const t = strings.mods.project;
  const picture = pictures[index];
  const count = pictures.length;
  const step = (by: number) => {
    onIndex((index + by + count) % count);
  };
  const stepRef = useRef(step);
  const figureRef = useRef<HTMLElement>(null);
  const swipe = useRef<number | null>(null);
  useLayoutEffect(() => {
    stepRef.current = step;
  });
  useEffect(() => {
    const listener = (event: KeyboardEvent) => {
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
      // Not under another dialog (a download question).
      if (coveredByDialog(figureRef.current)) return;
      event.preventDefault();
      // The picture after this one is to the right, or to the left right to left.
      const rtl = document.documentElement.dir === 'rtl';
      stepRef.current((event.key === 'ArrowRight') !== rtl ? 1 : -1);
    };
    window.addEventListener('keydown', listener);
    return () => {
      window.removeEventListener('keydown', listener);
    };
  }, []);
  if (picture === undefined) return null;
  const counter = t.picture({ index: index + 1, count });
  return (
    <Dialog title={picture.title === '' ? counter : picture.title} onClose={onClose} wide>
      <figure
        ref={figureRef}
        className={styles.figure}
        data-pad-pages
        onTouchStart={(event) => {
          swipe.current = event.touches.length === 1 ? (event.touches[0]?.clientX ?? null) : null;
        }}
        onTouchEnd={(event) => {
          const from = swipe.current;
          const to = event.changedTouches[0]?.clientX;
          swipe.current = null;
          if (from === null || to === undefined || count < 2 || Math.abs(to - from) < SWIPE) return;
          const rtl = document.documentElement.dir === 'rtl';
          step(to < from !== rtl ? 1 : -1);
        }}
      >
        <div className={styles.stage}>
          <img
            className={styles.fullPicture}
            src={picture.full}
            alt={picture.description || picture.title || counter}
            referrerPolicy="no-referrer"
          />
          {count > 1 && (
            <>
              <button
                type="button"
                className={[styles.turn, styles.turnBack].join(' ')}
                aria-label={t.previousPicture}
                title={t.previousPicture}
                onClick={() => {
                  step(-1);
                }}
              >
                <Icon name="prev" size={20} mirror />
              </button>
              <button
                type="button"
                className={[styles.turn, styles.turnOn].join(' ')}
                aria-label={t.nextPicture}
                title={t.nextPicture}
                onClick={() => {
                  step(1);
                }}
              >
                <Icon name="next" size={20} mirror />
              </button>
            </>
          )}
        </div>
        <figcaption className={styles.caption}>
          {picture.description !== '' && <span dir="auto">{picture.description}</span>}
          {count > 1 && picture.title !== '' && <span aria-live="polite">{counter}</span>}
        </figcaption>
      </figure>
    </Dialog>
  );
}

/**
 * Our review first when the catalog has one, and the author's own text behind a
 * switch; without a review, the author's text alone. The author's text
 * is shortened until the player asks for all of it, and its gallery is a strip of
 * pictures that open at full size.
 */
export function ProjectDescription({
  project,
  review = null,
  onLink,
}: {
  project: ModsProject;
  /** Our released review, when there is one. */
  review?: ModsReview | null;
  onLink: (url: string) => void;
}) {
  const t = strings.mods.project;
  const [view, setView] = useState<'review' | 'author'>('review');
  const showReview = review !== null && view === 'review';
  const headingId = useId();
  const textId = useId();
  const box = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const [whole, setWhole] = useState(false);
  // The text is taller than the shortened box.
  const [long, setLong] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const ours = review === null ? [] : reviewPictures(review);
  const pictures = ours.length > 0 ? ours : picturesOf(project);
  // A phone shows both as rows under the card instead.
  const video = onPhone() ? null : videoOf(project);
  const beside = onPhone() ? null : trailerOf(project);
  // The long review takes the trailer along.
  const trailer = video === null ? beside : null;
  const { translation, waiting, late } = useTranslation(project);
  // A translation ready while the player reads the original does not replace it unasked.
  const [original, setOriginal] = useState<boolean | null>(null);
  const machine = translation?.state === 'machine' ? translation : null;
  const translated = machine !== null && !(original ?? late);
  const body = translated && machine.body.length > 0 ? machine.body : project.body;
  const summary = translated && machine.summary !== '' ? machine.summary : project.summary;

  // Measured against the shortened box after the browser lays it out, and again when
  // pictures in it load; not while it is open, where the box is as tall as the text.
  useEffect(() => {
    const outer = box.current;
    const inner = content.current;
    if (whole || outer === null || inner === null) return;
    let frame = 0;
    const measure = () => {
      if (frame !== 0) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        setLong(inner.offsetHeight > outer.clientHeight + 1);
      });
    };
    measure();
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
    observer?.observe(inner);
    return () => {
      cancelAnimationFrame(frame);
      observer?.disconnect();
    };
  }, [body, whole]);

  return (
    <section className={styles.panel} aria-labelledby={headingId}>
      <div className={styles.panelHead}>
        <h3 id={headingId} className={review === null ? styles.panelTitle : a11y.visuallyHidden}>
          {review === null ? t.description : t.aboutTabs}
        </h3>
        {review !== null && (
          <Segmented
            label={t.aboutTabs}
            compact
            options={[
              { value: 'review', label: t.reviewTab },
              { value: 'author', label: t.authorTab },
            ]}
            value={view}
            onChange={setView}
          />
        )}
        {showReview ? (
          review.lang !== language() &&
          !language().startsWith('en') && (
            <span className={styles.translationNote}>{t.reviewEnglish}</span>
          )
        ) : (
          <span className={styles.translationNote} aria-live="polite">
            {machine !== null ? (
              <>
                {translated
                  ? machine.partial
                    ? t.machinePartial
                    : t.machine
                  : late && t.translated}
                <button
                  type="button"
                  className={catalog.linkButton}
                  aria-controls={textId}
                  onClick={() => {
                    setOriginal(translated);
                  }}
                >
                  {translated ? t.showOriginal : t.showTranslation}
                </button>
              </>
            ) : (
              waiting && t.translating
            )}
          </span>
        )}
      </div>
      {video !== null && <VideoStrip project={project} video={video} trailer={beside} />}
      {showReview ? (
        <>
          {/* The review has its own pictures; the trailer leads it in a strip of its own. */}
          {trailer !== null && (
            <ul className={styles.gallery} aria-label={t.gallery}>
              <TrailerTile project={project} trailer={trailer} />
            </ul>
          )}
          <ProjectReview review={review} />
        </>
      ) : (
        <>
          <div
            ref={box}
            id={textId}
            className={whole ? styles.text : [styles.text, styles.short].join(' ')}
            onFocus={() => {
              // A link further down the shortened text is shown when it takes the focus.
              if (long) setWhole(true);
            }}
          >
            <div ref={content} lang={translated ? machine.lang : undefined}>
              {body.length > 0 ? (
                <RichText nodes={body} onLink={onLink} />
              ) : (
                <p dir="auto">{summary}</p>
              )}
            </div>
          </div>
          {(long || whole) && (
            <button
              type="button"
              className={catalog.linkButton}
              aria-expanded={whole}
              aria-controls={textId}
              onClick={() => {
                setWhole(!whole);
              }}
            >
              {whole ? t.showLess : t.showWhole}
            </button>
          )}
          {(pictures.length > 0 || trailer !== null) && (
            <ul className={styles.gallery} aria-label={t.gallery}>
              {trailer !== null && <TrailerTile project={project} trailer={trailer} />}
              {pictures.map((picture, index) => (
                <li key={picture.full}>
                  <button
                    type="button"
                    className={styles.thumb}
                    aria-label={
                      picture.title === ''
                        ? t.picture({ index: index + 1, count: pictures.length })
                        : t.pictureNamed({
                            index: index + 1,
                            count: pictures.length,
                            title: picture.title,
                          })
                    }
                    onClick={() => {
                      setOpen(index);
                    }}
                  >
                    <img src={picture.thumb} alt="" loading="lazy" referrerPolicy="no-referrer" />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
      {open !== null && (
        <PictureDialog
          pictures={pictures}
          index={open}
          onIndex={setOpen}
          onClose={() => {
            setOpen(null);
          }}
        />
      )}
    </section>
  );
}
