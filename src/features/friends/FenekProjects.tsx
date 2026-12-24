import { useEffect, useLayoutEffect, useState } from 'react';
import { MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import buttonStyles from '../../components/Button.module.css';
import { Icon } from '../../components/Icon';
import type {
  FenekAct,
  FenekProject,
  InstanceSummary,
  ModsHit,
  ModsSearchQuery,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { gameLabel } from '../instances/loaderLabel';
import { ProjectIcon } from '../mods/CatalogTile';
import { ourPicture } from '../mods/helpers';
import styles from './Friends.module.css';
import {
  type ActContext,
  type ActDone,
  type ActHands,
  actLook,
  actPick,
  namedInstance,
  runAct,
  shortTitle,
} from './fenekActions';

const t = strings.friends.fenek.act;
const INSTALL: FenekAct = { kind: 'install', value: '' };

/** The project as the catalog lists it, with its picture and words; null when the
 * catalog does not show it (or not to this player), undefined while it is looked up. */
function useHit(
  { kind, slug }: FenekProject,
  onGrow: (() => void) | undefined,
): ModsHit | null | undefined {
  const [hit, setHit] = useState<ModsHit | null>();
  useEffect(() => {
    let live = true;
    const query: ModsSearchQuery = {
      text: slug,
      kind,
      game: null,
      loader: null,
      category: null,
      sort: null,
      offset: 0,
      limit: 20,
    };
    ipc.modsSearch(query).then(
      (page) => {
        if (live) setHit(page.hits.find((h) => h.slug === slug && h.kind === kind) ?? null);
      },
      () => {
        if (live) setHit(null);
      },
    );
    return () => {
      live = false;
    };
  }, [kind, slug]);
  useLayoutEffect(() => {
    if (hit !== undefined) onGrow?.();
    // Once, when the words come.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hit]);
  return hit;
}

type Stage =
  | { step: 'ready' }
  | { step: 'busy' }
  | { step: 'choose'; from: readonly InstanceSummary[] }
  | { step: 'done'; done: ActDone }
  | { step: 'failed'; why: string };

interface Shared {
  /** The installation is the one Play starts, or the one the player named. */
  context: ActContext;
  hands: ActHands;
  /** The catalog's words came and made the card taller. */
  onGrow?: (() => void) | undefined;
}

/** Installing a project from its card: into the player's installation when it fits, else
 * into one they choose of those it fits. */
function useInstall(project: FenekProject, act: FenekAct | null, { context, hands }: Shared) {
  const [stage, setStage] = useState<Stage>({ step: 'ready' });
  const ctx = { ...context, project };

  const into = (instance: InstanceSummary | null) => {
    setStage({ step: 'busy' });
    runAct(INSTALL, { ...ctx, instance }, hands).then(
      (done) => {
        if (done !== null) void ipc.statsFenek('act_done', 'install').catch(() => undefined);
        setStage(done === null ? { step: 'ready' } : { step: 'done', done });
      },
      (e: unknown) => {
        setStage({ step: 'failed', why: describeIpcError(e) });
      },
    );
  };

  const install = () => {
    // A modpack makes its own installation, a map's page tells how to add it.
    if (actPick(INSTALL, ctx) === null) {
      into(context.instance);
      return;
    }
    setStage({ step: 'busy' });
    hands.fitting(project).then(
      (from) => {
        const wanted = act === null ? context.instance : namedInstance(act, from, context.instance);
        const fits = from.find((i) => i.id === wanted?.id);
        if (fits !== undefined) into(fits);
        else if (from.length > 0) setStage({ step: 'choose', from });
        else {
          setStage({
            step: 'failed',
            why: t.installNoneFits({ title: shortTitle(project.title) }),
          });
        }
      },
      (e: unknown) => {
        setStage({ step: 'failed', why: describeIpcError(e) });
      },
    );
  };

  const undo = (back: () => Promise<void>) => {
    setStage({ step: 'busy' });
    back().then(
      () => {
        void ipc.statsFenek('act_undo').catch(() => undefined);
        setStage({ step: 'ready' });
      },
      (e: unknown) => {
        setStage({ step: 'failed', why: describeIpcError(e) });
      },
    );
  };

  return { stage, look: actLook(INSTALL, ctx), install, into, undo };
}

/** The card's Install; the choice of an installation in its place; nothing once it is
 * done. */
function InstallButton({
  small,
  installing: { stage, look, install, into },
}: {
  /** An icon alone, for a row of the list. */
  small: boolean;
  installing: ReturnType<typeof useInstall>;
}) {
  if (stage.step === 'done') return null;
  if (stage.step === 'choose') {
    return (
      <MoreMenu
        label={t.chooseInstallation}
        current={false}
        entries={stage.from.map((instance) => ({
          kind: 'item' as const,
          key: instance.id,
          label: instance.displayName,
          hint: gameLabel(instance),
          current: false,
          onSelect: () => {
            into(instance);
          },
        }))}
        buttonClassName={`${buttonStyles.button ?? ''} ${buttonStyles.primary ?? ''} ${buttonStyles.small ?? ''}`}
      />
    );
  }
  const busy = stage.step === 'busy';
  return (
    <Button
      size="small"
      variant={small ? 'secondary' : 'primary'}
      className={small ? styles.fenekPickAdd : undefined}
      aria-label={look.what}
      title={look.where === '' ? look.what : look.where}
      disabled={busy}
      aria-busy={busy || undefined}
      onClick={install}
    >
      <Icon name="downloads" size={16} />
      {!small && strings.friends.pack.install}
    </Button>
  );
}

/** What the install came to: done with "Undo", or why not. */
function InstallNote({
  installing: { stage, undo },
}: {
  installing: ReturnType<typeof useInstall>;
}) {
  if (stage.step === 'failed') {
    return (
      <p className={styles.fenekCardNote} role="alert" dir="auto">
        {stage.why}
      </p>
    );
  }
  if (stage.step !== 'done') return null;
  const { what, undo: back } = stage.done;
  return (
    <div className={styles.fenekCardNote} role="status">
      <Icon name="check" size={16} className={styles.fenekActDone} />
      <span dir="auto">{what}</span>
      {back !== null && (
        <Button
          size="small"
          variant="ghost"
          onClick={() => {
            undo(back);
          }}
        >
          {t.undo}
        </Button>
      )}
    </div>
  );
}

/** What the project is, in the catalog's own words. */
function aboutOf(hit: ModsHit): string {
  return hit.pitch ?? hit.summaryTranslated ?? hit.summary;
}

function openPage(project: FenekProject, hands: ActHands) {
  void ipc.statsFenek('project').catch(() => undefined);
  hands.openProject(project);
}

/**
 * The one project Fenek offers: its big picture, name without the
 * tagline, what it is, Install and its page. `act` is his offer to install it, with the
 * installation the player named.
 */
export function FenekProjectCard({
  project,
  act,
  ...shared
}: { project: FenekProject; act: FenekAct | null } & Shared) {
  const hit = useHit(project, shared.onGrow);
  const installing = useInstall(project, act, shared);
  const [broken, setBroken] = useState(false);
  const cover = broken ? null : ourPicture(hit?.cover);
  const by = hit?.sources.includes('studio') ? strings.mods.sources.studio : (hit?.author ?? '');
  const title = shortTitle(project.title);
  return (
    <article className={styles.fenekCard} aria-label={title} aria-busy={hit === undefined}>
      {/* The picture's place is kept while it loads, so the chat does not jump. */}
      {(hit === undefined || cover !== null) && (
        <div className={styles.fenekCardCover}>
          {cover !== null && (
            <img
              src={cover}
              alt=""
              onError={() => {
                setBroken(true);
              }}
            />
          )}
        </div>
      )}
      <div className={styles.fenekCardBody}>
        <div className={styles.fenekCardHead}>
          {hit !== undefined && hit !== null && cover === null && (
            <ProjectIcon hit={hit} className={styles.fenekPickIcon} />
          )}
          <div className={styles.fenekPickText}>
            <span className={styles.fenekActWhat} dir="auto">
              {title}
            </span>
            <span className={styles.fenekActWhere}>
              {strings.mods.project.kinds[project.kind]}
              {by !== '' && (
                <>
                  {' · '}
                  <bdi>{by}</bdi>
                </>
              )}
            </span>
          </div>
        </div>
        {hit !== undefined && hit !== null && (
          <p className={styles.fenekCardAbout} dir="auto">
            {aboutOf(hit)}
          </p>
        )}
        <InstallNote installing={installing} />
        <div className={styles.fenekCardButtons}>
          <InstallButton small={false} installing={installing} />
          <Button
            size="small"
            onClick={() => {
              openPage(project, shared.hands);
            }}
          >
            {strings.worlds.details}
          </Button>
        </div>
      </div>
    </article>
  );
}

/** One of the projects Fenek recommends: its icon, name and what it is; the name opens
 * its page. */
function FenekPick({ project, ...shared }: { project: FenekProject } & Shared) {
  const hit = useHit(project, shared.onGrow);
  const installing = useInstall(project, null, shared);
  const { slug, title } = project;
  return (
    <li className={styles.fenekPick}>
      <ProjectIcon
        hit={{ icon: hit?.icon ?? null, slug, title }}
        className={styles.fenekPickIcon}
      />
      <div className={styles.fenekPickText}>
        <button
          type="button"
          className={styles.fenekPickName}
          dir="auto"
          onClick={() => {
            openPage(project, shared.hands);
          }}
        >
          {shortTitle(title)}
        </button>
        {hit !== undefined && hit !== null && (
          <span className={styles.fenekCardAbout} dir="auto">
            {aboutOf(hit)}
          </span>
        )}
        <InstallNote installing={installing} />
      </div>
      <InstallButton small installing={installing} />
    </li>
  );
}

/** What Fenek recommends when the player named nothing: one card, or a list of up to
 * three to choose from. */
export function FenekPicks({
  projects,
  ...shared
}: { projects: readonly FenekProject[] } & Shared) {
  const [only] = projects;
  if (only === undefined) return null;
  if (projects.length === 1) return <FenekProjectCard project={only} act={null} {...shared} />;
  return (
    <ul className={styles.fenekPicks}>
      {projects.map((project) => (
        <FenekPick key={`${project.kind}/${project.slug}`} project={project} {...shared} />
      ))}
    </ul>
  );
}
