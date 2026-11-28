import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, ModLink, ModsFix, ModsLinks } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { AddDialog } from './AddDialog';
import { ProjectIcon } from './CatalogTile';
import { isolate } from './helpers';
import styles from './LinksDialog.module.css';

/** More than this many on one side: the first ones and "and N more". */
const SHOWN = 8;
/** How far the chain is walked; a mod already on the path is gone back to. */
const MAX_PATH = 32;

/** What a file of the installed list goes by. */
export interface LinksLook {
  title: string;
  icon: string | null;
}

interface Step {
  path: string;
  title: string;
}

type Side = 'needs' | 'neededBy';

/** Where a line goes, in the graph's own pixels. */
interface Line {
  key: string;
  d: string;
  state: ModLink['state'] | 'more';
}

const count = (step: 'open' | 'step' | 'more' | 'turn_on' | 'add') => {
  void ipc.statsLinks(step).catch(() => undefined);
};

/** An SVG cubic curve through four points. */
function path(...points: [number, number][]): string {
  const [start, ...rest] = points.map(([x, y]) => `${String(x)} ${String(y)}`);
  return `M ${start ?? ''} C ${rest.join(', ')}`;
}

/** A curve from a neighbour to the mod: across when they stand side by side, else down. */
function lineBetween(box: DOMRect, from: DOMRect, to: DOMRect): string {
  const x = (r: DOMRect) => r.left - box.left;
  const y = (r: DOMRect) => r.top - box.top;
  const midY = (r: DOMRect) => y(r) + r.height / 2;
  const midX = (r: DOMRect) => x(r) + r.width / 2;
  if (from.right <= to.left || from.left >= to.right) {
    const before = from.right <= to.left;
    const x1 = before ? x(from) + from.width : x(from);
    const x2 = before ? x(to) : x(to) + to.width;
    const y1 = midY(from);
    const y2 = midY(to);
    const bend = (x1 + x2) / 2;
    return path([x1, y1], [bend, y1], [bend, y2], [x2, y2]);
  }
  // Stacked (a phone): from middle to middle, behind the cards.
  const x1 = midX(from);
  const x2 = midX(to);
  const y1 = midY(from);
  const y2 = midY(to);
  const bend = (y1 + y2) / 2;
  return path([x1, y1], [x1, bend], [x2, bend], [x2, y2]);
}

/**
 * A mod's links: the mod in the middle, what it needs on the start side, what
 * needs it on the end side, a line to each. A neighbour opens its own links, and the
 * path above goes back. A neighbour turned off can be turned on, a missing one added from
 * the catalog. It only reads: every change goes through the commands of the list.
 */
export function LinksDialog({
  instance,
  start,
  look,
  waiting,
  onChanged,
  onClose,
}: {
  instance: InstanceSummary;
  start: Step;
  /** The title and icon a file of the list goes by. */
  look: (path: string) => LinksLook | null;
  /** Something else holds the installation: nothing changes from here. */
  waiting: boolean;
  /** Something was turned on or added: the list reads the folder again. */
  onChanged: () => void;
  onClose: () => void;
}) {
  const t = strings.mods.links;
  const [trail, setTrail] = useState<Step[]>([start]);
  const [asked, setAsked] = useState(0);
  const [got, setGot] = useState<{ path: string; links: ModsLinks } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [fix, setFix] = useState<ModsFix | null>(null);
  const [noFix, setNoFix] = useState<string | null>(null);
  const [opened, setOpened] = useState<Side | null>(null);
  const [query, setQuery] = useState('');
  const here = trail[trail.length - 1] ?? start;
  // Read again after a change here: the old answer stays until the new one comes.
  const links = got?.path === here.path ? got.links : null;

  useEffect(() => {
    count('open');
  }, []);

  useEffect(() => {
    let live = true;
    ipc
      .modsLinks(instance.id, here.path)
      .then((found) => {
        if (!live) return;
        setError(null);
        setGot({ path: here.path, links: found });
      })
      .catch((e: unknown) => {
        if (live) setError(describeIpcError(e));
      });
    return () => {
      live = false;
    };
  }, [instance.id, here.path, asked]);

  const nameOf = (link: ModLink) =>
    (link.path !== null ? look(link.path)?.title : undefined) ?? link.name;
  const iconOf = (link: ModLink) => (link.path !== null ? (look(link.path)?.icon ?? null) : null);
  const hereLook = look(here.path);

  const walk = (link: ModLink) => {
    if (link.path === null) return;
    const path = link.path;
    const at = trail.findIndex((s) => s.path === path);
    setOpened(null);
    setQuery('');
    setNoFix(null);
    if (at >= 0) {
      setTrail(trail.slice(0, at + 1));
      return;
    }
    count('step');
    setTrail([...trail, { path, title: nameOf(link) }].slice(-MAX_PATH));
  };

  const turnOn = (link: ModLink) => {
    if (link.path === null || busy !== null || waiting) return;
    const path = link.path;
    count('turn_on');
    setBusy(path);
    ipc
      .modsSetEnabled(instance.id, path, true)
      .then(() => {
        onChanged();
        setAsked((n) => n + 1);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setBusy(null);
      });
  };

  const add = (link: ModLink) => {
    if (busy !== null || waiting) return;
    const tag = `add ${link.modId}`;
    count('add');
    setBusy(tag);
    setNoFix(null);
    ipc
      .modsFix(instance.id, link.modId)
      .then((found) => {
        if (found === null) setNoFix(link.modId);
        else setFix(found);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setBusy(null);
      });
  };

  // The lines follow the cards: measured after each layout and when the size changes.
  const graph = useRef<HTMLDivElement>(null);
  const center = useRef<HTMLDivElement>(null);
  const cards = useRef(new Map<string, HTMLElement>());
  const [lines, setLines] = useState<Line[]>([]);
  const measure = useCallback(() => {
    const box = graph.current?.getBoundingClientRect();
    const middle = center.current?.getBoundingClientRect();
    if (box === undefined || middle === undefined) return;
    const next: Line[] = [];
    for (const [cardKey, element] of cards.current) {
      const state = (element.dataset['state'] ?? 'on') as Line['state'];
      next.push({
        key: cardKey,
        d: lineBetween(box, element.getBoundingClientRect(), middle),
        state,
      });
    }
    setLines((old) =>
      old.length === next.length && old.every((l, i) => l.d === next[i]?.d && l.key === next[i].key)
        ? old
        : next,
    );
  }, []);
  useLayoutEffect(measure);
  useEffect(() => {
    const element = graph.current;
    if (element === null || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [measure, links]);

  const cardRef = (cardKey: string) => (element: HTMLElement | null) => {
    if (element === null) cards.current.delete(cardKey);
    else cards.current.set(cardKey, element);
  };

  const card = (side: Side, link: ModLink, index: number, inList = false): ReactNode => {
    const name = nameOf(link);
    const cardKey = `${side} ${link.path ?? link.modId} ${String(index)}`;
    const note =
      link.state === 'off'
        ? t.off
        : link.state === 'missing'
          ? t.missing
          : link.state === 'wrong'
            ? link.wanted !== null && link.have !== null
              ? t.wrong({ wanted: isolate(link.wanted), have: isolate(link.have) })
              : t.wrongShort
            : null;
    const body = (
      <>
        <ProjectIcon
          hit={{ icon: iconOf(link), title: name, slug: link.modId }}
          className={styles.icon}
        />
        <span className={styles.cardText}>
          <bdi className={styles.cardName}>{name}</bdi>
          {note !== null && <span className={styles.note}>{note}</span>}
        </span>
      </>
    );
    const classes = [styles.card, styles[link.state], inList && styles.inList]
      .filter(Boolean)
      .join(' ');
    return (
      <li key={cardKey} className={styles.cardRow}>
        {link.path !== null ? (
          <button
            ref={inList ? undefined : cardRef(cardKey)}
            type="button"
            className={classes}
            data-state={link.state}
            title={t.open({ name: isolate(name) })}
            onClick={() => {
              walk(link);
            }}
          >
            {body}
          </button>
        ) : (
          <div
            ref={inList ? undefined : cardRef(cardKey)}
            className={classes}
            data-state={link.state}
          >
            {body}
          </div>
        )}
        {link.state === 'off' && (
          <Button
            size="small"
            disabled={waiting}
            aria-disabled={busy !== null || undefined}
            aria-busy={busy === link.path || undefined}
            onClick={() => {
              turnOn(link);
            }}
          >
            {t.turnOn}
          </Button>
        )}
        {(link.state === 'missing' || link.state === 'wrong') && (
          <Button
            size="small"
            disabled={waiting}
            aria-disabled={busy !== null || undefined}
            aria-busy={busy === `add ${link.modId}` || undefined}
            onClick={() => {
              add(link);
            }}
          >
            {link.state === 'missing' ? t.add : t.update}
          </Button>
        )}
        {noFix === link.modId && <p className={styles.note}>{t.notInCatalog}</p>}
      </li>
    );
  };

  const column = (side: Side, list: ModLink[]): ReactNode => {
    const heading = side === 'needs' ? t.needs : t.neededBy;
    const empty =
      side === 'needs' ? (links?.read === false ? t.unread : t.needsNothing) : t.neededByNobody;
    if (opened === side) {
      const wanted = query.trim().toLocaleLowerCase();
      const found = list.filter(
        (link) =>
          wanted === '' ||
          nameOf(link).toLocaleLowerCase().includes(wanted) ||
          link.modId.includes(wanted),
      );
      return (
        <div className={styles.side}>
          <h3 className={styles.heading}>{t.headingCount({ heading, count: list.length })}</h3>
          <div ref={cardRef(`${side} list`)} className={styles.listBox} data-state="more">
            <input
              className={forms.input}
              type="search"
              value={query}
              maxLength={64}
              aria-label={t.search}
              placeholder={t.search}
              onChange={(event) => {
                setQuery(event.target.value);
              }}
            />
            <ul className={styles.list}>{found.map((link, i) => card(side, link, i, true))}</ul>
            {found.length === 0 && <p className={styles.empty}>{t.nothingFound}</p>}
          </div>
        </div>
      );
    }
    const shown = list.length > SHOWN ? list.slice(0, SHOWN - 1) : list;
    const more = list.length - shown.length;
    return (
      <div className={styles.side}>
        <h3 className={styles.heading}>
          {list.length > SHOWN ? t.headingCount({ heading, count: list.length }) : heading}
        </h3>
        {list.length === 0 ? (
          <p className={styles.empty}>{empty}</p>
        ) : (
          <ul className={styles.cards}>
            {shown.map((link, i) => card(side, link, i))}
            {more > 0 && (
              <li className={styles.cardRow}>
                <button
                  ref={cardRef(`${side} more`)}
                  type="button"
                  className={[styles.card, styles.more].join(' ')}
                  data-state="more"
                  onClick={() => {
                    count('more');
                    setQuery('');
                    setOpened(side);
                  }}
                >
                  {t.more({ count: more })}
                </button>
              </li>
            )}
          </ul>
        )}
      </div>
    );
  };

  return (
    <>
      <Dialog title={t.title({ name: start.title })} onClose={onClose} wide>
        {trail.length > 1 && (
          <nav aria-label={t.path}>
            <ol className={styles.path}>
              {trail.map((step, i) => (
                <li key={`${step.path} ${String(i)}`}>
                  {i < trail.length - 1 ? (
                    <button
                      type="button"
                      className={styles.crumb}
                      onClick={() => {
                        setOpened(null);
                        setNoFix(null);
                        setTrail(trail.slice(0, i + 1));
                      }}
                    >
                      <bdi>{step.title}</bdi>
                    </button>
                  ) : (
                    <bdi aria-current="page">{step.title}</bdi>
                  )}
                </li>
              ))}
            </ol>
          </nav>
        )}
        {error !== null && <Notice tone="danger">{error}</Notice>}
        {links === null ? (
          error === null && <Loading label={t.loading} />
        ) : (
          <div ref={graph} className={styles.graph}>
            <svg className={styles.lines} aria-hidden="true" focusable="false">
              {lines.map((line) => (
                <path key={line.key} d={line.d} className={styles[`line_${line.state}`]} />
              ))}
            </svg>
            {column('needs', links.needs)}
            <div ref={center} className={styles.center}>
              <ProjectIcon
                hit={{
                  icon: hereLook?.icon ?? null,
                  title: hereLook?.title ?? here.title,
                  slug: here.title,
                }}
                className={styles.centerIcon}
              />
              <bdi className={styles.centerName}>{hereLook?.title ?? here.title}</bdi>
            </div>
            {column('neededBy', links.neededBy)}
          </div>
        )}
        <div className={forms.actions}>
          <Button variant="primary" onClick={onClose}>
            {t.close}
          </Button>
        </div>
      </Dialog>
      {fix !== null && (
        <AddDialog
          key={fix.versionId}
          target={{
            instance,
            versionId: fix.versionId,
            title: fix.title,
            kind: 'mod',
            replaces: fix.replaces,
            world: null,
          }}
          onDone={() => {
            onChanged();
            setAsked((n) => n + 1);
          }}
          onClose={() => {
            setFix(null);
          }}
        />
      )}
    </>
  );
}
