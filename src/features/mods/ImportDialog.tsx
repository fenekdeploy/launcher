import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Icon } from '../../components/Icon';
import { ArtPicture, InstanceTile } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import { Tag } from '../../components/Tag';
import forms from '../../components/forms.module.css';
import a11y from '../../components/a11y.module.css';
import type {
  InstanceSummary,
  LoaderKind,
  ModsImportBatch,
  ModsImportCheck,
  ModsImportFound,
  ModsImportPlace,
  ModsImportReport,
  ModsProgress,
} from '../../lib/contracts';
import { useFileDrop } from '../../lib/fileDrop';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc, isLauncherError, onModsProgress } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { gameLabel, MOD_LOADER_KINDS } from '../instances/loaderLabel';
import { Dialog } from '../../components/Dialog';
import type { InstallIconKey } from '../instances/icons/art';
import own from './ImportDialog.module.css';
import { ManyList, ManyQueue, ManyResults } from './ImportMany';
import { CatalogReport } from './ImportReport';
import { LAUNCHER_NAMES, useImportReport } from './bringInReport';
import { nameOf, rowsOf, type Row } from './importRows';
import { onPhone } from '../instances/onPhone';
import { fitTicks, isPhoneLauncher } from './phoneMove';
import move from './PhoneMove.module.css';

type Stage =
  | { step: 'choose' }
  | { step: 'reading' }
  // A move from another phone launcher: what Android's window asks, and the
  // window again after another folder was chosen.
  | { step: 'access'; place: ModsImportPlace }
  | { step: 'wrong'; place: ModsImportPlace }
  | { step: 'review'; found: ModsImportFound }
  | { step: 'creating'; found: ModsImportFound }
  | { step: 'copying'; found: ModsImportFound; instance: InstanceSummary }
  | { step: 'stopped'; found: ModsImportFound; instance: InstanceSummary }
  | { step: 'done'; found: ModsImportFound; instance: InstanceSummary; report: ModsImportReport }
  // Many builds of one launcher: checked, copied one after another, the result.
  | { step: 'list' }
  | { step: 'queue' }
  | { step: 'results' };

/** Which of the three steps a stage belongs to. */
function stepOf(stage: Stage): 0 | 1 | 2 {
  switch (stage.step) {
    case 'choose':
    case 'reading':
    case 'access':
    case 'wrong':
      return 0;
    case 'review':
    case 'creating':
    case 'list':
      return 1;
    default:
      return 2;
  }
}

/** The crafting grid of the first step: what moves over, round the arrow in. */
const GRID: readonly (InstallIconKey | null)[] = [
  'chest',
  'grass_block',
  'crafting_table',
  'cherry_leaves',
  null,
  'bookshelf',
  'map',
  'diamond_ore',
  'piston',
];

/** The bench while files are copied: what is in place, a cell at a time. */
const BENCH: readonly InstallIconKey[] = [
  'chest',
  'grass_block',
  'crafting_table',
  'cherry_leaves',
  'bookshelf',
  'map',
  'diamond_ore',
  'piston',
  'barrel',
];

const LAUNCHERS: Record<ModsImportPlace['launcher'], string> = {
  minecraft: 'Minecraft Launcher',
  prism: 'Prism Launcher',
  multimc: 'MultiMC',
  tlauncher: 'TLauncher',
  atlauncher: 'ATLauncher',
  gdlauncher: 'GDLauncher',
  curseforge: 'CurseForge',
  modrinth: 'Modrinth App',
  hmcl: 'HMCL',
  pcl: 'PCL',
  lunar: 'Lunar Client',
  feather: 'Feather Client',
  labymod: 'LabyMod',
  badlion: 'Badlion Client',
  pojav: 'PojavLauncher',
  amethyst: 'Amethyst',
  zalith: 'Zalith Launcher',
  fcl: 'Fold Craft Launcher',
};

/** The launchers named on the first step: the most used, then the rest in one tag. */
const FITS_FIRST: ModsImportPlace['launcher'][] = [
  'minecraft',
  'prism',
  'tlauncher',
  'curseforge',
  'modrinth',
  'hmcl',
  'lunar',
];
const FITS_SHOWN = FITS_FIRST.map((l) => LAUNCHERS[l]);
const FITS_MORE = (Object.keys(LAUNCHERS) as ModsImportPlace['launcher'][])
  .filter((l) => !FITS_FIRST.includes(l) && !isPhoneLauncher(l))
  .map((l) => LAUNCHERS[l]);

const PLACE_ART: Record<ModsImportPlace['launcher'], InstallIconKey> = {
  minecraft: 'grass_block',
  prism: 'chest',
  multimc: 'barrel',
  tlauncher: 'crafting_table',
  atlauncher: 'anvil',
  gdlauncher: 'furnace',
  curseforge: 'ender_chest',
  modrinth: 'emerald_ore',
  hmcl: 'bookshelf',
  pcl: 'piston',
  lunar: 'ender_eye',
  feather: 'elytra',
  labymod: 'diamond_helmet',
  badlion: 'sword',
  pojav: 'chest',
  amethyst: 'diamond_ore',
  zalith: 'chest',
  fcl: 'barrel',
};

/** The other launchers found last time, so the first step does not change size as it opens. */
let placesSeen: ModsImportPlace[] = [];

/** What came over, once the installation is made: the report with its buttons. */
function DoneReport({
  instance,
  format,
  copied,
}: {
  instance: InstanceSummary;
  format: ModsImportFound['format'];
  copied: number;
}) {
  const t = strings.mods.bringIn;
  const { check, loaded, reload } = useImportReport(instance.id, 0);
  return (
    <>
      <p className={own.doneLine} role="status">
        <Icon name="check" size={18} />
        <span>{t.done({ count: copied })}</span>
      </p>
      {/* Offline or unanswered: the line above is the whole result, as before. */}
      {(!loaded || check !== null) && (
        <div className={own.reportFill}>
          <CatalogReport
            check={check}
            launcher={LAUNCHER_NAMES[format]}
            instance={instance}
            startOpen
            onChanged={reload}
          />
        </div>
      )}
    </>
  );
}

/**
 * Bringing in an installation from another launcher (Prism Launcher,
 * MultiMC, TLauncher, ATLauncher, GDLauncher, CurseForge, Modrinth) or a folder of
 * mods (stage 5): pick or drop it, or a launcher's folder of many
 * builds, check the version and loader, and the files are copied into new
 * installations. One window size for every step, so nothing moves between them.
 */
export function ImportDialog({
  existing = [],
  onClose,
  onDone,
  onPlay,
  moveFrom,
}: {
  /** Opens on Android's window for this phone launcher (the home card). */
  moveFrom?: ModsImportPlace | undefined;
  /** The installations here, to mark builds brought in before. */
  existing?: readonly InstanceSummary[];
  onClose: () => void;
  /** The new installation, once its files are in. */
  onDone: (instanceId: string) => void;
  /** Plays the new installation, as Play on the launch bar does. */
  onPlay?: ((instanceId: string) => void) | undefined;
}) {
  const t = strings.mods.bringIn;
  const tp = t.phone;
  const [stage, setStage] = useState<Stage>(
    moveFrom === undefined ? { step: 'choose' } : { step: 'access', place: moveFrom },
  );
  // The phone's free space, for a move from another phone launcher.
  const [free, setFree] = useState<number | null>(null);
  // Builds left unticked because the phone has no room for them.
  const [cut, setCut] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [progress, setProgress] = useState<ModsProgress | null>(null);
  const [name, setName] = useState('');
  const [game, setGame] = useState('');
  const [loader, setLoader] = useState<LoaderKind | 'none'>('none');
  const [games, setGames] = useState<string[]>([]);
  const [places, setPlaces] = useState<ModsImportPlace[]>(placesSeen);
  const [rows, setRows] = useState<Row[]>([]);
  const [from, setFrom] = useState('');
  const [skipped, setSkipped] = useState(0);
  // The installation the queue copies into now, and whether Stop was pressed.
  const [current, setCurrent] = useState<string | null>(null);
  const halt = useRef(false);
  // What the catalog knows of the source, before the copy: null while it is read,
  // 'failed' offline.
  const [check, setCheck] = useState<{
    key: number;
    found: ModsImportCheck | null | 'failed';
  } | null>(null);
  const checks = useRef(0);

  useEffect(() => {
    let live = true;
    void ipc
      .modsImportPlaces()
      .then((found) => {
        placesSeen = Array.isArray(found) ? found : [];
        if (live) setPlaces(placesSeen);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    void ipc
      .listSupportedVersions(false)
      .then((catalog) => {
        setGames(
          catalog.versions
            .filter((v) => v.versionType === 'release' && v.special == null)
            .map((v) => v.id),
        );
      })
      .catch(() => undefined);
  }, []);

  const instanceId =
    stage.step === 'copying' || stage.step === 'stopped' || stage.step === 'done'
      ? stage.instance.id
      : current;
  useEffect(
    () =>
      onModsProgress((p) => {
        if (p.instanceId === instanceId) setProgress(p);
      }),
    [instanceId],
  );

  // The review step asks what the catalog knows, again when the version or loader changes
  // (a mod's other file is chosen for them).
  const reviewKey = stage.step === 'review' ? stage.found.key : null;
  useEffect(() => {
    if (reviewKey === null) return;
    const mine = ++checks.current;
    void ipc
      .modsImportCheck(
        reviewKey,
        true,
        game === '' ? null : game,
        loader === 'none' ? null : loader,
      )
      .then((found) => {
        if (mine !== checks.current) return;
        // eslint-disable-next-line @typescript-eslint/no-unnecessary-condition -- an old core answers nothing
        setCheck({ key: reviewKey, found: found ?? 'failed' });
      })
      .catch(() => {
        if (mine === checks.current) setCheck({ key: reviewKey, found: 'failed' });
      });
  }, [reviewKey, game, loader]);

  // Each build of many gets its count, one after another: only what the catalog knows.
  const counting = useRef(0);
  const countBuilds = (keys: number[]) => {
    const mine = ++counting.current;
    void (async () => {
      for (const key of keys) {
        if (mine !== counting.current) return;
        try {
          const found = await ipc.modsImportCheck(key, false, null, null);
          const catalog = { known: found.known, total: found.total };
          setRows((all) => all.map((r) => (r.found.key === key ? { ...r, catalog } : r)));
        } catch {
          // Offline: the builds keep their counts of mods.
          return;
        }
      }
    })();
  };

  const read = (reading: Promise<ModsImportBatch | null>, launcher?: string) => {
    setError(null);
    setStage({ step: 'reading' });
    reading
      .then((batch) => {
        const found = batch?.found[0];
        if (batch === null || found === undefined) {
          setStage({ step: 'choose' });
          return;
        }
        // An older core and the tests' answers send none.
        setFree(batch.freeBytes ?? null);
        if (batch.found.length > 1) {
          const fitted = fitTicks(rowsOf(batch.found, existing), batch.freeBytes ?? null);
          const listed = fitted.rows;
          setCut(fitted.cut);
          setRows(listed);
          countBuilds(listed.map((r) => r.found.key));
          setFrom(
            launcher ??
              (found.format === 'prism' || found.format === 'folder'
                ? t.manyFrom
                : found.format === 'mrpack'
                  ? 'Modrinth'
                  : LAUNCHERS[found.format]),
          );
          setSkipped(batch.skipped);
          setStage({ step: 'list' });
          return;
        }
        counting.current += 1;
        setCheck(null);
        setName(nameOf(found));
        setGame(found.game ?? '');
        setLoader(found.loader ?? 'none');
        setStage({ step: 'review', found });
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'choose' });
      });
  };

  /** Android's window on a phone launcher's folder, then its builds. */
  const movePhone = (place: ModsImportPlace) => {
    setError(null);
    setStage({ step: 'reading' });
    ipc
      .modsImportPhone(place.key)
      .then((batch) => {
        if (batch === null) {
          setStage({ step: 'wrong', place });
          return;
        }
        read(Promise.resolve(batch), LAUNCHERS[place.launcher]);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'access', place });
      });
  };

  const pick = (folder: boolean) => {
    read(ipc.modsImportPick(folder, folder ? t.pickFolderTitle : t.pickZipTitle));
  };

  const zone = useRef<HTMLDivElement>(null);
  const over = useFileDrop(zone, {
    enabled: stage.step === 'choose',
    onDrop: () => {
      read(ipc.modsImportDropped());
    },
  });
  const takes = over !== null && over.items === 1 && over.folders + over.zips === 1;

  const copy = (found: ModsImportFound, instance: InstanceSummary) => {
    setError(null);
    setStage({ step: 'copying', found, instance });
    ipc
      .modsImportApply(instance.id)
      .then((report) => {
        setStage({ step: 'done', found, instance, report });
        onDone(instance.id);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'stopped', found, instance });
      });
  };

  const create = (found: ModsImportFound) => {
    setError(null);
    setStage({ step: 'creating', found });
    ipc
      .modsImportCreate({
        key: found.key,
        displayName: name.trim(),
        gameVersion: game,
        loader: loader === 'none' ? null : loader,
      })
      .then((instance) => {
        setProgress(null);
        copy(found, instance);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'review', found });
      });
  };

  const patch = (key: number, change: Partial<Row>) => {
    setRows((all) => all.map((r) => (r.found.key === key ? { ...r, ...change } : r)));
  };

  /** Brings in the builds `keys` one after another; Stop ends the queue after the one copying. */
  const bringMany = async (keys: number[]) => {
    const queue = rows.filter((r) => keys.includes(r.found.key));
    halt.current = false;
    // Stop is pressed while the queue waits on the core.
    const halted = () => halt.current;
    setError(null);
    setRows((all) =>
      all.map((r) => (keys.includes(r.found.key) ? { ...r, state: 'waiting', error: null } : r)),
    );
    setStage({ step: 'queue' });
    let last: string | null = null;
    for (const row of queue) {
      const key = row.found.key;
      if (halted()) {
        patch(key, { state: 'halt' });
        continue;
      }
      patch(key, { state: 'now' });
      setProgress(null);
      try {
        const instance =
          row.instance ??
          (await ipc.modsImportCreate({
            key,
            displayName: row.found.name,
            gameVersion: row.game,
            loader: row.found.loader,
          }));
        patch(key, { instance });
        if (halted()) {
          patch(key, { state: 'halt' });
          continue;
        }
        setCurrent(instance.id);
        await ipc.modsImportApply(instance.id);
        patch(key, { state: 'done' });
        last = instance.id;
      } catch (e: unknown) {
        const stopped = halted() || (isLauncherError(e) && e.code === 'OPERATION_CANCELLED');
        patch(key, {
          state: stopped ? 'halt' : 'failed',
          error: stopped ? null : describeIpcError(e),
        });
        if (stopped) halt.current = true;
      }
      setCurrent(null);
    }
    if (last !== null) onDone(last);
    setStage({ step: 'results' });
  };

  const busy =
    stage.step === 'reading' ||
    stage.step === 'creating' ||
    stage.step === 'copying' ||
    stage.step === 'queue';
  const close = () => {
    if (!busy) onClose();
  };
  // The version found stays choosable even when the list lacks it.
  const gameOptions = game !== '' && !games.includes(game) ? [game, ...games] : games;
  const at = stepOf(stage);
  const phone = onPhone();
  const found = 'found' in stage ? stage.found : null;
  const instance = 'instance' in stage ? stage.instance : null;
  // How far the copy is: the last count the core sent for this installation.
  const shown = progress !== null && progress.totalFiles > 0 ? progress : null;
  const filled =
    shown === null
      ? 0
      : Math.min(BENCH.length, Math.floor((shown.files / shown.totalFiles) * BENCH.length));

  const steps = [t.stepChoose, t.stepReview, t.stepCopy];
  const many = stage.step === 'list' || stage.step === 'queue' || stage.step === 'results';
  const picked = rows.filter((r) => r.on);
  const run = rows.filter((r) => r.state !== 'idle');
  const now = run.findIndex((r) => r.state === 'now');
  const left = run.filter((r) => r.state === 'failed' || r.state === 'halt');

  return (
    <Dialog title={t.title} onClose={close}>
      <div
        className={own.frame}
        data-places={places.length > 0 || undefined}
        data-many={many || found !== null || undefined}
      >
        <ol className={own.steps} aria-label={t.steps}>
          {steps.map((label, i) => (
            <li
              key={label}
              data-past={i < at || undefined}
              aria-current={i === at ? 'step' : undefined}
            >
              <span className={own.stepBar} aria-hidden="true" />
              {label}
            </li>
          ))}
        </ol>

        {(stage.step === 'access' || stage.step === 'wrong') && (
          <>
            <div className={own.body}>
              <div className={own.srcLine}>
                <InstanceTile
                  id=""
                  size={32}
                  look={{ kind: 'art', key: PLACE_ART[stage.place.launcher], ground: null }}
                />
                <span className={own.who}>
                  <strong>
                    <bdi>{LAUNCHERS[stage.place.launcher]}</bdi>
                  </strong>
                  <span className={own.muted}>{tp.onPhone}</span>
                </span>
              </div>
              {stage.step === 'wrong' ? (
                <Notice tone="warning">
                  <strong>{tp.wrongTitle}.</strong>{' '}
                  {tp.wrongText({ launcher: isolate(LAUNCHERS[stage.place.launcher]) })}
                </Notice>
              ) : (
                <>
                  <p className={own.say}>{tp.hintTitle}</p>
                  <p className={move.lead}>
                    {tp.hintLead({ launcher: isolate(LAUNCHERS[stage.place.launcher]) })}
                  </p>
                </>
              )}
              <ol className={move.steps}>
                {[tp.use, tp.allow].map((label, i) => (
                  <li key={label}>
                    <span className={move.number} aria-hidden="true">
                      {i + 1}
                    </span>
                    <span className={move.sys}>{label}</span>
                  </li>
                ))}
              </ol>
              {error !== null && <Notice tone="danger">{error}</Notice>}
            </div>
            <div className={own.foot}>
              <p className={own.safe}>
                <Icon name="shield" size={16} />
                <span>{tp.hintSafe({ launcher: isolate(LAUNCHERS[stage.place.launcher]) })}</span>
              </p>
              <span className={own.go}>
                <Button
                  variant="primary"
                  onClick={() => {
                    movePhone(stage.place);
                  }}
                >
                  {stage.step === 'wrong' ? tp.again : tp.next}
                </Button>
                <Button variant="ghost" onClick={onClose}>
                  {t.cancel}
                </Button>
              </span>
            </div>
          </>
        )}

        {at === 0 && stage.step !== 'access' && stage.step !== 'wrong' && (
          <>
            <div className={own.body}>
              <div ref={zone} className={own.zone} data-over={over !== null}>
                <div className={own.craft} aria-hidden="true">
                  {GRID.map((key, i) =>
                    key === null ? (
                      <span key={i} className={[own.cell, own.middle].join(' ')}>
                        <Icon name="downloads" size={22} />
                      </span>
                    ) : (
                      <span key={key} className={own.cell}>
                        <ArtPicture look={{ kind: 'art', key, ground: null }} />
                      </span>
                    ),
                  )}
                </div>
                {stage.step === 'reading' ? (
                  <p role="status" className={own.say}>
                    {t.reading}
                  </p>
                ) : (
                  <p className={own.say}>
                    {phone
                      ? tp.zone
                      : over === null
                        ? t.dropHere
                        : takes
                          ? t.dropRelease
                          : t.dropOne}
                  </p>
                )}
                {/* Kept in place while hidden, so nothing moves when a drag comes over. */}
                <div className={own.picks} data-away={stage.step === 'reading' || over !== null}>
                  {!phone && <span className={own.or}>{t.dropOr}</span>}
                  <Button
                    variant="primary"
                    onClick={() => {
                      pick(true);
                    }}
                  >
                    <Icon name="folder" size={18} />
                    {t.pickFolder}
                  </Button>
                  <Button
                    onClick={() => {
                      pick(false);
                    }}
                  >
                    <Icon name="upload" size={18} />
                    {t.pickZip}
                  </Button>
                </div>
              </div>
              {places.length > 0 ? (
                <section className={own.places} aria-label={t.foundHere}>
                  <p className={own.cap}>{phone ? tp.foundHere : t.foundHere}</p>
                  <ul className={own.placeList}>
                    {places.map((place) => (
                      <li key={place.key} className={own.place}>
                        <InstanceTile
                          id=""
                          size={32}
                          look={{
                            kind: 'art',
                            key: PLACE_ART[place.launcher],
                            ground: null,
                          }}
                        />
                        <span className={own.who}>
                          <strong>
                            <bdi>{LAUNCHERS[place.launcher]}</bdi>
                          </strong>
                          <span className={own.small}>
                            {isPhoneLauncher(place.launcher)
                              ? tp.needAllow
                              : t.packs({ count: place.count })}
                          </span>
                        </span>
                        {isPhoneLauncher(place.launcher) ? (
                          <Button
                            size="small"
                            variant="primary"
                            disabled={stage.step === 'reading'}
                            onClick={() => {
                              setError(null);
                              setStage({ step: 'access', place });
                            }}
                          >
                            {tp.go}
                          </Button>
                        ) : (
                          <Button
                            size="small"
                            variant="ghost"
                            disabled={stage.step === 'reading'}
                            onClick={() => {
                              read(ipc.modsImportPlace(place.key), LAUNCHERS[place.launcher]);
                            }}
                          >
                            {t.show}
                          </Button>
                        )}
                      </li>
                    ))}
                  </ul>
                </section>
              ) : (
                <div className={own.fits}>
                  <span className={own.label}>{t.fits}</span>
                  {FITS_SHOWN.map((name) => (
                    <Tag key={name}>
                      <bdi>{name}</bdi>
                    </Tag>
                  ))}
                  <Tag>
                    <bdi>{t.gameFolder}</bdi>
                  </Tag>
                  {/* The rest in one tag, named in full on hover and to a screen reader. */}
                  <span title={FITS_MORE.join(', ')}>
                    <Tag>{t.fitsMore({ count: FITS_MORE.length })}</Tag>
                    <span className={a11y.visuallyHidden}>: {FITS_MORE.join(', ')}</span>
                  </span>
                </div>
              )}
              {error !== null && <Notice tone="danger">{error}</Notice>}
            </div>
            <div className={own.foot}>
              <p className={own.safe}>
                <Icon name="shield" size={16} />
                <span>{t.untouched}</span>
              </p>
              <Button variant="ghost" onClick={onClose} disabled={stage.step === 'reading'}>
                {t.cancel}
              </Button>
            </div>
          </>
        )}

        {stage.step === 'list' && (
          <>
            <div className={[own.body, own.fill].join(' ')}>
              <ManyList rows={rows} from={from} skipped={skipped} games={games} onRows={setRows} />
              {free !== null && cut && <Notice tone="warning">{tp.short}</Notice>}
              {free !== null && (
                <p className={own.muted}>
                  {tp.free({
                    need: formatBytes(picked.reduce((sum, r) => sum + r.found.bytes, 0)),
                    free: formatBytes(free),
                  })}
                </p>
              )}
              {error !== null && <Notice tone="danger">{error}</Notice>}
            </div>
            <div className={own.foot}>
              <span className={own.go}>
                <Button
                  variant="primary"
                  disabled={picked.length === 0 || picked.some((r) => r.game === '')}
                  onClick={() => {
                    void bringMany(picked.map((r) => r.found.key));
                  }}
                >
                  {t.bring({ count: picked.length })}
                </Button>
                <Button
                  variant="ghost"
                  onClick={() => {
                    setStage({ step: 'choose' });
                  }}
                >
                  {t.another}
                </Button>
              </span>
              {free === null && (
                <span className={own.total}>
                  <bdi>{formatBytes(picked.reduce((sum, r) => sum + r.found.bytes, 0))}</bdi>
                </span>
              )}
            </div>
          </>
        )}

        {stage.step === 'queue' && (
          <>
            <div className={[own.body, own.fill].join(' ')}>
              <div className={own.work}>
                <div className={own.bench} aria-hidden="true">
                  <div className={own.craft}>
                    {BENCH.map((key, i) => (
                      <span key={key} className={own.cell} data-on={i < filled || undefined}>
                        {i < filled && <ArtPicture look={{ kind: 'art', key, ground: null }} />}
                      </span>
                    ))}
                  </div>
                  <Icon name="next" size={24} className={own.to} />
                  <span className={own.slot} />
                </div>
                <div className={own.meter} role="status">
                  <p className={own.meterHead}>
                    <strong className={own.queueHead}>
                      {t.queue({ at: Math.max(now, 0) + 1, total: run.length })}
                      {now >= 0 && (
                        <>
                          : <bdi>{run[now]?.found.name}</bdi>
                        </>
                      )}
                    </strong>
                    {shown !== null && (
                      <span className={own.count}>
                        {t.copied({ files: shown.files, total: shown.totalFiles })}
                      </span>
                    )}
                  </p>
                  <ProgressBar
                    value={shown === null ? null : shown.files}
                    max={shown?.totalFiles}
                    label={t.copying}
                  />
                  <p className={own.muted}>
                    {shown !== null && shown.totalBytes > 0
                      ? t.copiedBytes({
                          bytes: isolate(formatBytes(shown.bytes)),
                          total: isolate(formatBytes(shown.totalBytes)),
                        })
                      : t.creating}
                  </p>
                </div>
              </div>
              <ManyQueue rows={run} />
            </div>
            <div className={own.foot}>
              <Button
                onClick={() => {
                  halt.current = true;
                  if (current !== null) void ipc.modsCancel(current).catch(() => undefined);
                }}
              >
                <Icon name="stop" size={18} />
                {t.stop}
              </Button>
            </div>
          </>
        )}

        {stage.step === 'results' && (
          <>
            <div className={[own.body, own.fill].join(' ')}>
              <ManyResults
                rows={run}
                onPlay={
                  onPlay === undefined
                    ? undefined
                    : (id) => {
                        onClose();
                        onPlay(id);
                      }
                }
                onRetry={(key) => {
                  void bringMany([key]);
                }}
              />
            </div>
            <div className={own.foot}>
              <span className={own.go}>
                <Button variant="primary" onClick={onClose}>
                  {t.openAll}
                </Button>
                {left.length > 1 && (
                  <Button
                    onClick={() => {
                      void bringMany(left.map((r) => r.found.key));
                    }}
                  >
                    <Icon name="refresh" size={18} />
                    {t.rest}
                  </Button>
                )}
              </span>
            </div>
          </>
        )}

        {found !== null && (
          <div className={[own.body, own.fill].join(' ')}>
            <div className={own.source}>
              {stage.step === 'done' && instance !== null ? (
                <InstanceTile id={instance.id} size={56} />
              ) : (
                <InstanceTile
                  id=""
                  size={56}
                  look={{
                    kind: 'art',
                    key:
                      found.format === 'folder'
                        ? 'bookshelf'
                        : found.format === 'mrpack'
                          ? 'emerald_ore'
                          : PLACE_ART[found.format],
                    ground: null,
                  }}
                />
              )}
              <div className={own.who}>
                <strong>
                  <bdi>{instance?.displayName ?? nameOf(found)}</bdi>
                </strong>
                {stage.step === 'done' && instance !== null ? (
                  <span className={own.line}>
                    <Tag tone="success">{t.ready}</Tag>
                    <span className={own.muted}>
                      <bdi>{gameLabel(instance)}</bdi>
                    </span>
                  </span>
                ) : (
                  <span className={own.muted}>{t.formats[found.format]}</span>
                )}
              </div>
              {stage.step !== 'done' && (
                <ul className={own.facts}>
                  <li>{t.mods({ count: found.mods })}</li>
                  <li>{t.files({ count: found.files })}</li>
                  <li>
                    <bdi>{formatBytes(found.bytes)}</bdi>
                  </li>
                </ul>
              )}
            </div>

            {(stage.step === 'review' || stage.step === 'creating') && (
              <>
                <Field label={t.name}>
                  {(props) => (
                    <input
                      {...props}
                      className={forms.input}
                      value={name}
                      maxLength={64}
                      readOnly={stage.step === 'creating'}
                      onChange={(event) => {
                        setName(event.target.value);
                      }}
                    />
                  )}
                </Field>
                <div className={own.two}>
                  <Field label={t.game}>
                    {(props) => (
                      <select
                        {...props}
                        className={forms.select}
                        value={game}
                        onChange={(event) => {
                          setGame(event.target.value);
                        }}
                      >
                        {game === '' && <option value="">—</option>}
                        {gameOptions.map((g) => (
                          <option key={g} value={g}>
                            {g}
                          </option>
                        ))}
                      </select>
                    )}
                  </Field>
                  <Field label={t.loader}>
                    {(props) => (
                      <select
                        {...props}
                        className={forms.select}
                        value={loader}
                        onChange={(event) => {
                          setLoader(event.target.value as LoaderKind | 'none');
                        }}
                      >
                        <option value="none">{t.noLoader}</option>
                        {MOD_LOADER_KINDS.map((kind) => (
                          <option key={kind} value={kind}>
                            {strings.loaders.names[kind]}
                          </option>
                        ))}
                      </select>
                    )}
                  </Field>
                </div>
                {found.game === null ? (
                  <p className={own.note} data-tone="warning">
                    <Icon name="warn" size={16} />
                    <span>{t.noGame}</span>
                  </p>
                ) : (
                  found.guessed && (
                    <p className={own.note}>
                      <Icon name="info" size={16} />
                      <span>{t.guessed}</span>
                    </p>
                  )
                )}
                {check?.found !== 'failed' ? (
                  <div className={own.reportFill}>
                    <CatalogReport
                      check={check?.key === found.key ? check.found : null}
                      launcher={LAUNCHER_NAMES[found.format]}
                    />
                  </div>
                ) : (
                  found.leftOut > 0 && (
                    <p className={own.note}>
                      <Icon name="info" size={16} />
                      <span>{t.leftOut({ count: found.leftOut })}</span>
                    </p>
                  )
                )}
                {error !== null && <Notice tone="danger">{error}</Notice>}
              </>
            )}

            {stage.step === 'done' && (
              <DoneReport
                instance={stage.instance}
                format={found.format}
                copied={stage.report.files + stage.report.kept}
              />
            )}
            {(stage.step === 'copying' || stage.step === 'stopped') && (
              <div className={own.work} data-stopped={stage.step === 'stopped' || undefined}>
                <div className={own.bench} aria-hidden="true">
                  <div className={own.craft}>
                    {BENCH.map((key, i) => (
                      <span key={key} className={own.cell} data-on={i < filled || undefined}>
                        {i < filled && <ArtPicture look={{ kind: 'art', key, ground: null }} />}
                      </span>
                    ))}
                  </div>
                  <Icon name="next" size={24} className={own.to} />
                  <span className={own.slot} />
                </div>
                <div className={own.meter} role="status">
                  <p className={own.meterHead}>
                    <strong>
                      {stage.step === 'stopped'
                        ? t.halted
                        : shown?.phase === 'downloading'
                          ? t.downloading
                          : t.copying}
                    </strong>
                    {shown !== null && (
                      <span className={own.count}>
                        {t.copied({ files: shown.files, total: shown.totalFiles })}
                      </span>
                    )}
                  </p>
                  <ProgressBar
                    value={shown === null ? null : shown.files}
                    max={shown?.totalFiles}
                    label={shown?.phase === 'downloading' ? t.downloading : t.copying}
                  />
                  <p className={own.muted}>
                    {stage.step === 'stopped'
                      ? (error ?? t.stopped)
                      : shown !== null && shown.totalBytes > 0
                        ? t.copiedBytes({
                            bytes: isolate(formatBytes(shown.bytes)),
                            total: isolate(formatBytes(shown.totalBytes)),
                          })
                        : t.creating}
                  </p>
                </div>
              </div>
            )}
          </div>
        )}

        {(stage.step === 'review' || stage.step === 'creating') && (
          <div className={own.foot}>
            <span className={own.go}>
              <Button
                variant="primary"
                aria-disabled={stage.step === 'creating' || undefined}
                disabled={name.trim() === '' || game === ''}
                onClick={() => {
                  if (stage.step === 'review') create(stage.found);
                }}
              >
                {t.create}
              </Button>
              <Button
                variant="ghost"
                disabled={stage.step === 'creating'}
                onClick={() => {
                  setError(null);
                  setStage({ step: 'choose' });
                }}
              >
                {t.another}
              </Button>
            </span>
          </div>
        )}
        {stage.step === 'copying' && (
          <div className={own.foot}>
            <Button
              onClick={() => {
                void ipc.modsCancel(stage.instance.id).catch(() => undefined);
              }}
            >
              <Icon name="stop" size={18} />
              {t.stop}
            </Button>
          </div>
        )}
        {stage.step === 'stopped' && (
          <div className={own.foot}>
            <span className={own.go}>
              <Button
                variant="primary"
                onClick={() => {
                  copy(stage.found, stage.instance);
                }}
              >
                <Icon name="refresh" size={18} />
                {t.resume}
              </Button>
              <Button variant="ghost" onClick={onClose}>
                {t.close}
              </Button>
            </span>
          </div>
        )}
        {stage.step === 'done' && (
          <div className={own.foot}>
            <span className={own.go}>
              {onPlay !== undefined && (
                <Button
                  variant="primary"
                  onClick={() => {
                    onClose();
                    onPlay(stage.instance.id);
                  }}
                >
                  <Icon name="play" size={18} />
                  {t.play}
                </Button>
              )}
              <Button variant={onPlay === undefined ? 'primary' : 'secondary'} onClick={onClose}>
                {t.open}
              </Button>
            </span>
          </div>
        )}
      </div>
    </Dialog>
  );
}
