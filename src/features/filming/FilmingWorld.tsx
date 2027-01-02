// "Create a filming world": one window for every Studio mod that has scenes to film.
// It makes an installation with the mod and a world where the scenes are ready.
import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import { ErrorLine } from '../../components/ErrorLine';
import { Loading } from '../../components/Loading';
import { LoadFailed } from '../../components/LoadFailed';
import { ProgressBar } from '../../components/ProgressBar';
import type { AppSnapshot, FilmedMod, FilmingPlace } from '../../lib/contracts';
import { progressPercent } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { appStore } from '../../lib/store';
import { strings } from '../../lib/strings';
import s from './FilmingWorld.module.css';
import { mixed, offered, SHOWN } from './places';

const LOADERS = { fabric: 'Fabric', neoforge: 'NeoForge' } as const;

interface Props {
  slug: string;
  snapshot: AppSnapshot;
  /** Starts the world; refused when it can't. */
  onPlay: (instanceId: string, world: string) => Promise<void>;
  onClose: () => void;
}

interface Made {
  instanceId: string;
  operationId: string;
  place: FilmingPlace;
  world: string;
}

const landName = (land: string): string =>
  (strings.filming.lands as Readonly<Record<string, string>>)[land] ?? '';

export function FilmingWorld({ slug, snapshot, onPlay, onClose }: Props) {
  const t = strings.filming;
  const [mod, setMod] = useState<FilmedMod | null>(null);
  const [icon, setIcon] = useState<string | null>(null);
  const [order, setOrder] = useState<FilmingPlace[]>([]);
  const [at, setAt] = useState(0);
  const [picked, setPicked] = useState<string | null>(null);
  const [pictures, setPictures] = useState<Readonly<Record<string, string>>>({});
  const [sending, setSending] = useState(false);
  const [made, setMade] = useState<Made | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [missing, setMissing] = useState(false);
  const [tries, setTries] = useState(0);
  const asked = useRef(new Set<string>());
  const [blank, setBlank] = useState<ReadonlySet<string>>(new Set());
  const [starting, setStarting] = useState(false);
  // "Cancel" pressed while the installation was still being made.
  const stopped = useRef(false);

  useEffect(() => {
    let on = true;
    ipc
      .filmingWorlds(slug)
      .then((found) => {
        if (!on) return;
        const places = mixed(found.places.filter((p) => landName(p.land) !== ''));
        setMod(found);
        setOrder(places);
        // People mostly take what is chosen already, so that is a random place.
        setPicked(places[Math.floor(Math.random() * Math.min(SHOWN, places.length))]?.id ?? null);
      })
      .catch(() => {
        if (on) setMissing(true);
      });
    return () => {
      on = false;
    };
  }, [slug, tries]);

  useEffect(() => {
    let on = true;
    ipc
      .modsProject(slug)
      .then((project) => {
        if (on) setIcon(project.icon);
      })
      .catch(() => undefined);
    return () => {
      on = false;
    };
  }, [slug]);

  const shown = offered(order, at);
  useEffect(() => {
    for (const { id } of offered(order, at)) {
      if (asked.current.has(id)) continue;
      asked.current.add(id);
      ipc
        .filmingPicture(slug, id)
        .then((picture) => {
          setPictures((had) => ({ ...had, [id]: picture }));
        })
        // The place stands without its picture; the next look asks again.
        .catch(() => {
          asked.current.delete(id);
          setBlank((had) => new Set(had).add(id));
        });
    }
  }, [slug, order, at]);

  const create = async () => {
    const place = order.find((p) => p.id === picked);
    if (mod === null || place === undefined) return;
    setSending(true);
    setError(null);
    const world = landName(place.land);
    try {
      const { instance, operation } = await ipc.filmingCreate({
        slug,
        place: place.id,
        displayName: t.installation({ mod: mod.title }),
        worldName: world,
      });
      if (stopped.current) {
        ipc.cancelOperation(operation.operationId).catch(() => undefined);
        appStore.refresh();
        return;
      }
      setMade({ instanceId: instance.id, operationId: operation.operationId, place, world });
      appStore.refresh();
    } catch (e) {
      setError(describeIpcError(e));
    } finally {
      setSending(false);
    }
  };

  const instance = snapshot.instances.find((i) => i.id === made?.instanceId);
  const ended = snapshot.recentOperations.find((r) => r.operationId === made?.operationId);
  const ready = made !== null && ended?.outcome === 'succeeded' && instance?.health === 'ready';
  const failed = made !== null && ended !== undefined && ended.outcome !== 'succeeded';
  const making = sending || (made !== null && !ready && !failed);
  const progress = snapshot.operationProgress;
  const percent =
    progress !== null && progress.instanceId === made?.instanceId
      ? progressPercent(progress)
      : null;
  const place = made?.place ?? order.find((p) => p.id === picked);
  const picture = place === undefined ? undefined : pictures[place.id];
  const problem =
    error ?? (failed ? (ended.error === null ? t.failed : describeIpcError(ended.error)) : null);

  const play = async () => {
    if (made === null) return;
    setStarting(true);
    setError(null);
    try {
      await onPlay(made.instanceId, made.world);
    } catch (e) {
      setError(describeIpcError(e));
      setStarting(false);
    }
  };

  const cancel = () => {
    stopped.current = true;
    if (made !== null && making) ipc.cancelOperation(made.operationId).catch(() => undefined);
    onClose();
  };

  if (missing)
    return (
      <Dialog title={t.title} onClose={onClose} initialFocus="dialog">
        <div className={s.failed}>
          <LoadFailed
            network={snapshot.network}
            text={t.noPlaces}
            report={{ category: 'mods' }}
            onRetry={() => {
              setMissing(false);
              setTries((n) => n + 1);
            }}
          />
        </div>
        <div className={dialog.actions}>
          <Button data-closes="" onClick={onClose}>
            {t.close}
          </Button>
        </div>
      </Dialog>
    );

  return (
    <Dialog title={ready ? t.ready : t.title} onClose={onClose} initialFocus="dialog">
      <div className={s.body}>
        <p>{ready ? t.readyText : t.text}</p>
        <div className={s.picture}>
          {picture !== undefined ? (
            <img src={picture} alt="" />
          ) : place !== undefined && blank.has(place.id) ? (
            <span className={s.blank}>
              <Icon name="image" size={32} />
            </span>
          ) : (
            <Loading className={s.waiting} label={mod === null ? t.finding : t.picture} />
          )}
        </div>
        {made === null && !sending && (mod === null || order.length > 1) && (
          <fieldset className={s.worlds} aria-label={t.worlds}>
            <div className={s.head}>
              <strong>{t.worlds}</strong>
              {order.length > SHOWN && (
                <Button
                  variant="ghost"
                  size="small"
                  onClick={() => {
                    const next = (at + SHOWN) % order.length;
                    setAt(next);
                    setPicked(order[next]?.id ?? null);
                  }}
                >
                  <Icon name="refresh" size={16} />
                  {t.others}
                </Button>
              )}
            </div>
            {mod === null &&
              [0, 1, 2].map((n) => (
                <span key={n} className={s.world} aria-hidden="true">
                  <span className={s.small} />
                  <span className={s.soon}>{'\u00a0'}</span>
                </span>
              ))}
            {shown.map((w) => (
              <label key={w.id} className={s.world}>
                <input
                  type="radio"
                  name="filming-world"
                  checked={w.id === picked}
                  onChange={() => {
                    setPicked(w.id);
                  }}
                />
                <span className={s.small}>
                  {pictures[w.id] !== undefined && <img src={pictures[w.id]} alt="" />}
                </span>
                {landName(w.land)}
              </label>
            ))}
          </fieldset>
        )}
        {mod === null ? (
          <div className={s.mod} aria-hidden="true">
            <span>
              <span className={s.soon}>{'\u00a0'}</span>
              <span className={`${s.muted ?? ''} ${s.soon ?? ''}`}>{'\u00a0'}</span>
            </span>
          </div>
        ) : (
          <div className={s.mod}>
            {icon !== null && <img src={icon} alt="" width="40" height="40" />}
            <span>
              <bdi>{ready ? t.installation({ mod: mod.title }) : mod.title}</bdi>
              <span className={s.muted}>
                {ready
                  ? t.place({ name: made.world })
                  : t.facts({ scenes: mod.scenes, game: mod.game, loader: LOADERS[mod.loader] })}
              </span>
            </span>
          </div>
        )}
        {making && (
          <div role="status">
            <p className={s.muted}>{t.making}</p>
            <ProgressBar value={percent} label={t.making} />
          </div>
        )}
        {problem !== null && <ErrorLine>{problem}</ErrorLine>}
      </div>
      <div className={dialog.actions}>
        {made === null && !sending && (
          <Button
            variant="primary"
            disabled={picked === null}
            onClick={() => {
              void create();
            }}
          >
            {t.create}
          </Button>
        )}
        {ready && (
          <Button
            variant="primary"
            disabled={starting}
            onClick={() => {
              void play();
            }}
          >
            {t.play}
          </Button>
        )}
        <Button data-closes="" onClick={ready || failed ? onClose : cancel}>
          {ready || failed ? t.close : t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}
