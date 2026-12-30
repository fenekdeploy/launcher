import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Icon } from '../../components/Icon';
import { ArtPicture, InstanceTile } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import { Tag } from '../../components/Tag';
import forms from '../../components/forms.module.css';
import type {
  InstanceSummary,
  LoaderKind,
  ModsImportBatch,
  ModsImportCheck,
  ModsImportFound,
  ModsImportPlace,
} from '../../lib/contracts';
import { useFileDrop } from '../../lib/fileDrop';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc, isLauncherError } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { MOD_LOADER_KINDS } from '../instances/loaderLabel';
import { Dialog } from '../../components/Dialog';
import type { InstallIconKey } from '../instances/icons/art';
import own from './ImportDialog.module.css';
import { ManyList } from './ImportMany';
import { CatalogReport } from './ImportReport';
import { LAUNCHER_NAMES } from './bringInReport';
import { nameOf, rowsOf, type Row } from './importRows';
import { askOpened } from '../files/askOpened';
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
  // Many builds of one launcher: checked, then queued together into Downloads.
  | { step: 'list' }
  | { step: 'creatingMany' };

/** Which of the steps a stage belongs to. */
function stepOf(stage: Stage): 0 | 1 | 2 {
  switch (stage.step) {
    case 'choose':
    case 'reading':
    case 'access':
    case 'wrong':
      return 0;
    default:
      return 1;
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

/**
 * Bringing in an installation from another launcher (Prism Launcher,
 * MultiMC, TLauncher, ATLauncher, GDLauncher, CurseForge, Modrinth) or a folder of
 * mods (stage 5): pick or drop it, or a launcher's folder of many
 * builds, check the version and loader, and queue them into Downloads (copying +
 * Minecraft/loader/Java). One window size for every step, so nothing moves between them.
 */
export function ImportDialog({
  existing = [],
  onClose,
  onDone,
  moveFrom,
}: {
  /** Opens on Android's window for this phone launcher (the home card). */
  moveFrom?: ModsImportPlace | undefined;
  /** The installations here, to mark builds brought in before. */
  existing?: readonly InstanceSummary[];
  onClose: () => void;
  /** The new installation, once queued into Downloads. */
  onDone: (instanceId: string) => void;
  /** Kept for caller compatibility; play starts from the installation once Downloads finishes. */
  onPlay?: ((instanceId: string) => void) | undefined;
}) {
  const t = strings.mods.bringIn;
  const tp = t.phone;
  const [stage, setStage] = useState<Stage>(
    moveFrom === undefined ? { step: 'choose' } : { step: 'access', place: moveFrom },
  );
  // The phone's free space, for a move from another phone launcher.
  const [free, setFree] = useState<number | null>(null);
  const [allFits, setAllFits] = useState(false);
  // Builds left unticked because the phone has no room for them.
  const [cut, setCut] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // What was picked is nothing to bring in: said calmly, as it is no error to report.
  const [nothing, setNothing] = useState<string | null>(null);
  const [name, setName] = useState('');
  const [game, setGame] = useState('');
  const [loader, setLoader] = useState<LoaderKind | 'none'>('none');
  const [games, setGames] = useState<string[]>([]);
  const [places, setPlaces] = useState<ModsImportPlace[]>(placesSeen);
  const [rows, setRows] = useState<Row[]>([]);
  const [from, setFrom] = useState('');
  const [skipped, setSkipped] = useState(0);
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
    setNothing(null);
    setStage({ step: 'reading' });
    reading
      .then((batch) => {
        if (batch?.handed === true) {
          // A world, a mod or a pack: the "Open file" sheet asks where it goes.
          onClose();
          askOpened();
          return;
        }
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
        if (isLauncherError(e) && e.code === 'INVALID_INPUT') setNothing(describeIpcError(e));
        else setError(describeIpcError(e));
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
    read(ipc.modsImportPick(folder, folder ? t.pickFolderTitle : t.pickZipTitle, true));
  };

  const zone = useRef<HTMLDivElement>(null);
  const over = useFileDrop(zone, {
    enabled: stage.step === 'choose',
    onDrop: () => {
      read(ipc.modsImportDropped());
    },
  });
  const takes = over !== null && over.items === 1 && over.folders + over.zips === 1;

  const create = (found: ModsImportFound) => {
    setError(null);
    setStage({ step: 'creating', found });
    ipc
      .modsEnqueueImport([
        {
          key: found.key,
          displayName: name.trim(),
          gameVersion: game,
          loader: loader === 'none' ? null : loader,
        },
      ])
      .then((queued) => {
        const first = queued.instances[0];
        if (first !== undefined) onDone(first.id);
        onClose();
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'review', found });
      });
  };

  /** Queues all selected builds into InstallService / Downloads in order and closes. */
  const bringMany = (keys: number[]) => {
    const queue = rows.filter((r) => keys.includes(r.found.key));
    if (queue.length === 0) return;
    setError(null);
    setStage({ step: 'creatingMany' });
    ipc
      .modsEnqueueImport(
        queue.map((row) => ({
          key: row.found.key,
          displayName: row.found.name,
          gameVersion: row.game,
          loader: row.found.loader,
        })),
      )
      .then((queued) => {
        const last = queued.instances.at(-1);
        if (queued.error === null) {
          if (last !== undefined) onDone(last.id);
          onClose();
          return;
        }
        // Some are in and one failed: those in are marked and unchecked, the rest
        // stay checked to try again.
        const made = new Map(
          queue
            .filter((row) => !queued.left.includes(row.found.key))
            .map((row, i) => [row.found.key, queued.instances[i] ?? null]),
        );
        setRows((all) =>
          all.map((row) =>
            made.has(row.found.key)
              ? { ...row, on: false, state: 'done', instance: made.get(row.found.key) ?? null }
              : row,
          ),
        );
        setError(describeIpcError(queued.error));
        setStage({ step: 'list' });
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'list' });
      });
  };

  const busy =
    stage.step === 'reading' || stage.step === 'creating' || stage.step === 'creatingMany';
  const close = () => {
    if (!busy) onClose();
  };
  // The version found stays choosable even when the list lacks it.
  const gameOptions = game !== '' && !games.includes(game) ? [game, ...games] : games;
  const at = stepOf(stage);
  const phone = onPhone();
  const found = 'found' in stage ? stage.found : null;

  const steps = [t.stepChoose, t.stepReview, t.stepCopy];
  const many = stage.step === 'list' || stage.step === 'creatingMany';
  const picked = rows.filter((r) => r.on);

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
                  {/* The rest folds into one button that opens the whole list in place. */}
                  {allFits &&
                    FITS_MORE.map((name) => (
                      <Tag key={name}>
                        <bdi>{name}</bdi>
                      </Tag>
                    ))}
                  <button
                    type="button"
                    className={own.fitsToggle}
                    aria-expanded={allFits}
                    onClick={() => {
                      setAllFits(!allFits);
                    }}
                  >
                    {allFits ? t.fitsLess : t.fitsMore({ count: FITS_MORE.length })}
                    <Icon name="chev" size={14} turns />
                  </button>
                </div>
              )}
              {nothing !== null && <Notice tone="info">{nothing}</Notice>}
              {error !== null && <Notice tone="danger">{error}</Notice>}
            </div>
            <div className={own.foot}>
              <p className={own.safe}>
                <Icon name="shield" size={16} />
                <span>{t.untouched}</span>
              </p>
              <Button
                variant="ghost"
                data-closes
                onClick={onClose}
                disabled={stage.step === 'reading'}
              >
                {t.cancel}
              </Button>
            </div>
          </>
        )}

        {(stage.step === 'list' || stage.step === 'creatingMany') && (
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
            </div>
            <div className={own.foot}>
              {error !== null && (
                <div className={own.footError}>
                  <Notice tone="danger">{error}</Notice>
                </div>
              )}
              <span className={own.go}>
                <Button
                  variant="primary"
                  aria-disabled={stage.step === 'creatingMany' || undefined}
                  disabled={
                    picked.length === 0 ||
                    picked.some((r) => r.game === '') ||
                    stage.step === 'creatingMany'
                  }
                  onClick={() => {
                    if (stage.step === 'list') bringMany(picked.map((r) => r.found.key));
                  }}
                >
                  {stage.step === 'creatingMany' ? t.creating : t.bring({ count: picked.length })}
                </Button>
                <Button
                  variant="ghost"
                  disabled={stage.step === 'creatingMany'}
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

        {found !== null && (
          <div className={[own.body, own.fill].join(' ')}>
            <div className={own.source}>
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
              <div className={own.who}>
                <strong>
                  <bdi>{nameOf(found)}</bdi>
                </strong>
                <span className={own.muted}>{t.formats[found.format]}</span>
              </div>
              <ul className={own.facts}>
                <li>{t.mods({ count: found.mods })}</li>
                <li>{t.files({ count: found.files })}</li>
                <li>
                  <bdi>{formatBytes(found.bytes)}</bdi>
                </li>
              </ul>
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
      </div>
    </Dialog>
  );
}
