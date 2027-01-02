import { useState } from 'react';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import type { ModsProject, ModsTrailer } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { ourPicture } from './helpers';
import styles from './Project.module.css';

/** A trailer's own file: only the catalog's R2 host, which the window's rules allow. */
const OWN_FILES = 'https://cdn-mods.lapi.sh/farm/';

function ownFile(url: string | null): url is string {
  return url?.startsWith(OWN_FILES) === true && /^[0-9a-f]{64}$/.test(url.slice(OWN_FILES.length));
}

/** Plays it: YouTube's video in the feed's player, else our own file in a window. */
function usePlay(project: ModsProject, trailer: ModsTrailer, wide = false) {
  const [own, setOwn] = useState<string | null>(null);
  const play = () => {
    if (trailer.youtube !== null) {
      void ipc.feedPlay('yt', trailer.youtube, project.title).catch(() => {
        // The player could not open: our own file plays here instead, when we have it.
        if (ownFile(trailer.file)) setOwn(trailer.file);
      });
    } else if (ownFile(trailer.file)) {
      setOwn(trailer.file);
    }
  };
  const dialog =
    own === null ? null : (
      <Dialog
        title={`${project.title} · ${wide ? strings.mods.project.videoReview : strings.mods.project.trailer}`}
        onClose={() => {
          setOwn(null);
        }}
        screen
        full
      >
        <video
          className={wide ? styles.trailerVideoWide : styles.trailerVideo}
          src={own}
          controls
          autoPlay
          playsInline
        />
      </Dialog>
    );
  return { play, dialog };
}

function Poster({ trailer }: { trailer: ModsTrailer }) {
  // Only the catalog's own pictures are drawn.
  const poster = ourPicture(trailer.poster);
  return (
    <>
      {poster !== null && <img src={poster} alt="" loading="lazy" referrerPolicy="no-referrer" />}
      <span className={styles.trailerPlay} aria-hidden="true">
        <Icon name="play" size={22} />
      </span>
    </>
  );
}

/** The first tile of the description's picture strip on a computer (variant A the owner chose,
 * 2026-12-18). */
export function TrailerTile({ project, trailer }: { project: ModsProject; trailer: ModsTrailer }) {
  const { play, dialog } = usePlay(project, trailer);
  return (
    <li className={styles.trailerTile}>
      <button
        type="button"
        className={[styles.thumb, styles.trailerShot].join(' ')}
        aria-label={strings.mods.project.trailerPlay}
        onClick={play}
      >
        <Poster trailer={trailer} />
      </button>
      {dialog}
    </li>
  );
}

/** A row under the project's card on a phone. */
export function TrailerRow({ project, trailer }: { project: ModsProject; trailer: ModsTrailer }) {
  const { play, dialog } = usePlay(project, trailer);
  return (
    <>
      <button type="button" className={styles.trailerRow} onClick={play}>
        <span className={styles.trailerRowShot}>
          <Poster trailer={trailer} />
        </span>
        <span className={styles.trailerRowWords}>{strings.mods.project.trailer}</span>
      </button>
      {dialog}
    </>
  );
}

/** "Watch, 5 minutes", or the plain words where the length is not known. */
function watchWords(video: ModsTrailer): string {
  const t = strings.mods.project;
  return video.seconds === null
    ? t.videoReview
    : t.videoWatch({ count: Math.max(1, Math.round(video.seconds / 60)) });
}

/** The project's videos over the written review: the long one first, the short trailer beside
 * it, each named, since they stand together. */
export function VideoStrip({
  project,
  video,
  trailer,
}: {
  project: ModsProject;
  video: ModsTrailer;
  trailer: ModsTrailer | null;
}) {
  return (
    <ul className={styles.gallery}>
      <NamedTile project={project} video={video} wide />
      {trailer !== null && <NamedTile project={project} video={trailer} wide={false} />}
    </ul>
  );
}

function NamedTile({
  project,
  video,
  wide,
}: {
  project: ModsProject;
  video: ModsTrailer;
  wide: boolean;
}) {
  const t = strings.mods.project;
  const { play, dialog } = usePlay(project, video, wide);
  return (
    <li>
      <button type="button" className={styles.videoTile} onClick={play}>
        <span className={[styles.thumb, styles.trailerShot].join(' ')}>
          <Poster trailer={video} />
        </span>
        <span className={styles.videoWords}>
          <strong>{wide ? t.videoReview : t.trailer}</strong>
          {wide && video.seconds !== null && <span>{watchWords(video)}</span>}
        </span>
      </button>
      {dialog}
    </li>
  );
}

/** The long one as a row under the project's card on a phone. */
export function VideoReviewRow({ project, video }: { project: ModsProject; video: ModsTrailer }) {
  const { play, dialog } = usePlay(project, video, true);
  return (
    <>
      <button type="button" className={styles.trailerRow} onClick={play}>
        <span className={[styles.trailerRowShot, styles.trailerRowWide].join(' ')}>
          <Poster trailer={video} />
        </span>
        <span className={styles.videoWords}>
          <strong>{strings.mods.project.videoReview}</strong>
          {video.seconds !== null && <span>{watchWords(video)}</span>}
        </span>
      </button>
      {dialog}
    </>
  );
}
