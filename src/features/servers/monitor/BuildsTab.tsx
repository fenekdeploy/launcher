import { ErrorLine } from '../../../components/ErrorLine';
import { useEffect, useState } from 'react';
import { Button } from '../../../components/Button';
import { Confirm } from '../../../components/Confirm';
import { Dialog } from '../../../components/Dialog';
import dialog from '../../../components/Dialog.module.css';
import { Field } from '../../../components/Field';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { Segmented } from '../../../components/Segmented';
import { Switch } from '../../../components/Switch';
import { Tag } from '../../../components/Tag';
import forms from '../../../components/forms.module.css';
import type {
  BuildForm,
  JoinRules,
  ModsHit,
  ModsKind,
  MonitorProblem,
  MyBuild,
  MyServer,
} from '../../../lib/contracts';
import { ipc, monitorProblem } from '../../../lib/ipc';
import { playPageUrl } from '../../../lib/serverShare';
import { language, strings } from '../../../lib/strings';
import { type BuildFacts, useBuildFacts } from './buildFacts';
import { missingMods } from './modsCheck';
import { CopyLine } from './CopyLine';
import { ServerSource, type Uploaded } from './FenekLink';
import { ServerQr } from './ServerQr';
import { useReleases } from './useMonitor';
import styles from './Monitor.module.css';
import own from './BuildsTab.module.css';

const m = strings.monitor;
const t = strings.monitor.mine.builds;

/** As shared/server-builds.json has them. */
const MAX_BUILDS = 4;
const NAME_MAX = 24;
const MAX_BANNED = 50;
/** Missing mods named under a build at most; the rest are counted. */
const MODS_SHOWN = 12;
const LISTING: readonly Loader[] = ['forge', 'neoforge'];
const LOADERS = { fabric: 'Fabric', quilt: 'Quilt', forge: 'Forge', neoforge: 'NeoForge' } as const;
type Loader = BuildForm['loader'];
const isLoader = (loader: string): loader is Loader => Object.hasOwn(LOADERS, loader);
const CODE = /^[23456789ABCDEFGHJKMNPQRSTUVWXYZ]{8}$/;

/** A share code as typed, as the catalog keeps it; null when it is not one. */
function codeOf(typed: string): string | null {
  const code = typed.replace(/[\s-]/g, '').toUpperCase();
  return typed.length <= 32 && CODE.test(code) ? code : null;
}

/** `K7QM3XRP` as players see it: `K7QM-3XRP`. */
const shownCode = (code: string) => [code.slice(0, 4), code.slice(4)].join('-');

const formOf = (b: BuildForm): BuildForm => ({
  n: b.n,
  name: b.name,
  kind: b.kind,
  source: b.source,
  version: b.version,
  game: b.game,
  loader: b.loader,
  weak: b.weak,
  main: b.main,
});

/** What the catalog says of a build's source: the pack's title and icon, and the
 * number of the version kept. */
interface Pack {
  title: string;
  icon: string | null;
  pinned: string | null;
}

const packs = new Map<string, Promise<Pack>>();

function packOf(build: BuildForm): Promise<Pack> {
  const key = `${build.kind}:${build.source}:${build.version ?? ''}`;
  let found = packs.get(key);
  if (found === undefined) {
    found = (async () => {
      const project =
        build.kind === 'pack' ? build.source : (await ipc.modsShared(build.source)).project;
      const [card, pinned] = await Promise.all([
        ipc.modsProject(project),
        build.version === null ? null : ipc.modsVersion(build.version).then((v) => v.number),
      ]);
      return { title: card.title, icon: card.icon, pinned };
    })();
    // A failed look is asked again next time.
    found.catch(() => packs.delete(key));
    packs.set(key, found);
  }
  return found;
}

/**
 * The answer to `ask` for `key`, asked `delay` ms after the key last changed:
 * undefined while it is asked, null when it failed or there is no key. `key`
 * names everything `ask` depends on.
 */
function useAnswer<T>(key: string | null, ask: () => Promise<T>, delay = 0): T | null | undefined {
  const [answer, setAnswer] = useState<{ key: string; value: T | null } | null>(null);
  useEffect(() => {
    if (key === null) return;
    let live = true;
    const timer = window.setTimeout(() => {
      ask()
        .then((value) => {
          if (live) setAnswer({ key, value });
        })
        .catch(() => {
          if (live) setAnswer({ key, value: null });
        });
    }, delay);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  if (key === null) return null;
  return answer?.key === key ? answer.value : undefined;
}

function usePack(build: BuildForm | null): Pack | null {
  const key = build === null ? null : `${build.kind}:${build.source}:${build.version ?? ''}`;
  return (
    useAnswer(key, () => (build === null ? Promise.reject(new Error()) : packOf(build))) ?? null
  );
}

/** A banned project's title, once the catalog says it; its slug till then. */
function useTitles(slugs: readonly string[]): Record<string, string> {
  const [titles, setTitles] = useState<Record<string, string>>({});
  const key = slugs.join(' ');
  useEffect(() => {
    let live = true;
    for (const slug of key === '' ? [] : key.split(' ')) {
      ipc
        .modsProject(slug)
        .then((card) => {
          if (live) setTitles((was) => ({ ...was, [slug]: card.title }));
        })
        .catch(() => undefined);
    }
    return () => {
      live = false;
    };
  }, [key]);
  return titles;
}

/** A search of the mods catalog that offers up to six projects to pick. */
function CatalogSearch({
  kind,
  game,
  loader,
  label,
  disabled,
  onPick,
}: {
  kind: ModsKind;
  game: string | null;
  loader: string | null;
  label: string;
  disabled: boolean;
  onPick: (hit: ModsHit) => void;
}) {
  const [text, setText] = useState('');
  const asked = text.trim().slice(0, 100);
  const hits = useAnswer(
    asked.length < 2 ? null : JSON.stringify([asked, kind, game, loader]),
    () =>
      ipc
        .modsSearch({
          text: asked,
          kind,
          game,
          loader,
          category: null,
          sort: null,
          offset: 0,
          limit: 6,
        })
        .then((page) => page.hits.slice(0, 6)),
    300,
  );
  return (
    <div className={own.search}>
      <input
        type="search"
        className={forms.input}
        value={text}
        placeholder={label}
        aria-label={label}
        maxLength={100}
        disabled={disabled}
        onChange={(event) => {
          setText(event.target.value);
        }}
      />
      {asked.length >= 2 &&
        (hits === undefined ? (
          <p className={own.note} role="status">
            {t.searching}
          </p>
        ) : hits === null || hits.length === 0 ? (
          <p className={own.note} role="status">
            {t.nothing}
          </p>
        ) : (
          <ul className={own.hits}>
            {hits.map((hit) => (
              <li key={hit.id}>
                <button
                  type="button"
                  className={own.hit}
                  disabled={disabled}
                  onClick={() => {
                    onPick(hit);
                    setText('');
                  }}
                >
                  {hit.icon !== null ? (
                    <img className={own.hitIcon} src={hit.icon} alt="" />
                  ) : (
                    <span className={own.hitIcon} aria-hidden="true">
                      <Icon name="boxes" size={16} />
                    </span>
                  )}
                  <bdi className={own.hitTitle}>{hit.title}</bdi>
                </button>
              </li>
            ))}
          </ul>
        ))}
    </div>
  );
}

/** A build's picture: its own, the pack's icon, or a box. */
function BuildPicture({ picture, pack }: { picture: string | null; pack: Pack | null }) {
  const src = picture ?? pack?.icon ?? null;
  return src !== null ? (
    <img className={own.picture} src={src} alt="" />
  ) : (
    <span className={own.picture} aria-hidden="true">
      <Icon name="boxes" size={18} />
    </span>
  );
}

function BuildRow({
  build,
  linkCode,
  onEdit,
}: {
  build: MyBuild;
  /** The code of the pack Fenek Link makes, if any. */
  linkCode: string | null;
  onEdit: () => void;
}) {
  const pack = usePack(build);
  const fromServer = build.kind === 'code' && build.source === linkCode;
  const from = fromServer
    ? t.link.row
    : build.kind === 'pack'
      ? t.fromCatalog({ title: pack?.title ?? build.source })
      : t.fromCode({ code: shownCode(build.source) });
  const version = build.version === null ? t.latest : t.pinned({ version: pack?.pinned ?? '…' });
  return (
    <li className={own.row}>
      <BuildPicture picture={build.picture} pack={pack} />
      <div className={own.text}>
        <span className={own.name}>
          <bdi>{build.name}</bdi>
          {build.main && <Tag tone="success">{t.main}</Tag>}
          {build.weak && <Tag tone="neutral">{t.weak}</Tag>}
          {(build.waiting || build.pictureWaiting !== null) && (
            <Tag tone="warning">{t.waiting}</Tag>
          )}
        </span>
        <span className={own.note}>
          <bdi>{from}</bdi>
          {fromServer ? '' : ` · ${version}`}
        </span>
      </div>
      <Button variant="secondary" size="small" onClick={onEdit}>
        <Icon name="edit" size={16} />
        {t.edit}
      </Button>
    </li>
  );
}

/** What the catalog has for the source chosen in the dialog. */
interface Found {
  title: string;
  project: string;
  /** The game versions and loaders the pack has. */
  games: string[];
  loaders: Loader[];
  /** A code's version: the pack as shared now. */
  shared: { id: string; number: string } | null;
}

async function find(kind: 'pack' | 'code', source: string): Promise<Found> {
  if (kind === 'code') {
    const share = await ipc.modsShared(source);
    const version = await ipc.modsVersion(share.version);
    return {
      title: share.title,
      project: share.project,
      games: version.games,
      loaders: version.loaders.filter(isLoader),
      shared: { id: version.id, number: version.number },
    };
  }
  const [card, page] = await Promise.all([
    ipc.modsProject(source),
    ipc.modsVersionsPage(source, { game: null, loader: null, channel: null, offset: 0, limit: 1 }),
  ]);
  return {
    title: card.title,
    project: card.id,
    games: page.games,
    loaders: page.loaders.filter(isLoader),
    shared: null,
  };
}

/** The newest version of a pack for one game version and loader, or null. */
async function newestOf(
  found: Found,
  game: string,
  loader: Loader,
): Promise<{ id: string; number: string } | null> {
  if (found.shared !== null)
    return found.games.includes(game) && found.loaders.includes(loader) ? found.shared : null;
  const first = (await ipc.modsVersions(found.project, game, loader))[0];
  return first === undefined ? null : { id: first.id, number: first.number };
}

/** Adding or changing one build; its picture once it is saved. */
function BuildDialog({
  server,
  build,
  n,
  fixed,
  busy,
  saveProblem,
  onSave,
  onRemove,
  onClose,
  onChanged,
}: {
  server: MyServer;
  /** The build as it is, or null for a new one. */
  build: MyBuild | null;
  n: number;
  /** The game version and loader the other builds have. */
  fixed: { game: string; loader: Loader } | null;
  busy: boolean;
  /** Why the last save did not happen. */
  saveProblem: MonitorProblem | null;
  onSave: (form: BuildForm) => void;
  onRemove: () => void;
  onClose: () => void;
  onChanged: () => void;
}) {
  const releases = useReleases();
  const [name, setName] = useState(build?.name ?? '');
  // A code build of the pack Fenek Link makes is "From the server".
  const linkCode = server.link.pack?.code ?? null;
  const [kind, setKind] = useState<'pack' | 'code' | 'server'>(
    build?.kind === 'code' && build.source === linkCode ? 'server' : (build?.kind ?? 'pack'),
  );
  const [pack, setPack] = useState(build?.kind === 'pack' ? build.source : '');
  const [typed, setTyped] = useState(build?.kind === 'code' ? shownCode(build.source) : '');
  const [game, setGame] = useState(fixed?.game ?? build?.game ?? '');
  const [loader, setLoader] = useState<Loader | ''>(fixed?.loader ?? build?.loader ?? '');
  const [pinned, setPinned] = useState(build?.version != null);
  const [weak, setWeak] = useState(build?.weak ?? false);
  const [main, setMain] = useState(build?.main ?? fixed === null);
  const [asking, setAsking] = useState(false);
  const [picturing, setPicturing] = useState(false);
  const [problem, setProblem] = useState<MonitorProblem | null>(null);
  const [uploaded, setUploaded] = useState<Uploaded | null>(null);
  const code = codeOf(typed);
  const fromServer = uploaded?.code ?? linkCode;
  const source = kind === 'pack' ? pack : kind === 'server' ? (fromServer ?? '') : (code ?? '');
  // The catalog is asked about a server's pack as about any code.
  const asked = kind === 'server' ? 'code' : kind;

  // The source chosen: its title, the versions and loaders it has; undefined
  // while it is asked.
  const found = useAnswer(source === '' ? null : `${asked}:${source}`, () => find(asked, source));
  // The first build takes the pack's newest game version and loader till the
  // owner picks others; the rest take the first's.
  const games = found ? found.games.filter((g) => releases.includes(g)) : [];
  const loaders = found?.loaders ?? [];
  const gameNow = fixed?.game ?? (games.includes(game) ? game : (games[0] ?? game));
  const loaderNow: Loader | '' =
    fixed?.loader ?? (loader !== '' && loaders.includes(loader) ? loader : (loaders[0] ?? loader));
  const newest = useAnswer(
    found && gameNow !== '' && loaderNow !== ''
      ? JSON.stringify([asked, source, gameNow, loaderNow])
      : null,
    () => (found && loaderNow !== '' ? newestOf(found, gameNow, loaderNow) : Promise.resolve(null)),
  );

  // The version a build stays on stays, while its source does; else the newest.
  const same = build !== null && build.kind === asked && build.source === source;
  const keptVersion = same && build.version !== null ? build.version : null;
  const keptPack = usePack(build);
  const pinNumber = keptVersion !== null ? keptPack?.pinned : newest?.number;
  // A server's pack follows the server: never pinned.
  const version = !pinned || kind === 'server' ? null : (keptVersion ?? newest?.id ?? null);
  const trimmed = name.trim();
  const ready =
    trimmed !== '' &&
    trimmed.length <= NAME_MAX &&
    found != null &&
    newest != null &&
    gameNow !== '' &&
    loaderNow !== '' &&
    (!pinned || kind === 'server' || version !== null);

  const picture = async (work: () => Promise<unknown>) => {
    setPicturing(true);
    setProblem(null);
    try {
      const done = await work();
      if (done !== null) onChanged();
    } catch (error) {
      setProblem(monitorProblem(error));
    } finally {
      setPicturing(false);
    }
  };

  const title = build === null ? t.newTitle : t.editTitle({ name: build.name });
  return (
    <Dialog title={title} wide onClose={onClose}>
      <div className={own.dialog}>
        <div className={own.nameField}>
          <Field label={t.name} hint={t.nameHint}>
            {(props) => (
              <input
                {...props}
                className={forms.input}
                value={name}
                maxLength={NAME_MAX}
                disabled={busy}
                onChange={(event) => {
                  setName(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        <h3 className={own.sub}>{t.source}</h3>
        <Segmented
          label={t.source}
          options={[
            { value: 'pack', label: t.catalog },
            { value: 'code', label: t.code },
            { value: 'server', label: t.link.source },
          ]}
          value={kind}
          disabled={busy}
          onChange={setKind}
        />
        {kind === 'server' ? (
          <ServerSource
            server={server}
            uploaded={uploaded}
            onUploaded={setUploaded}
            onChanged={onChanged}
          />
        ) : kind === 'pack' ? (
          <CatalogSearch
            kind="modpack"
            game={fixed?.game ?? null}
            loader={fixed?.loader ?? null}
            label={t.find}
            disabled={busy}
            onPick={(hit) => {
              setPack(hit.slug);
              if (name.trim() === '') setName(hit.title.slice(0, NAME_MAX).trim());
            }}
          />
        ) : (
          <Field label={t.code} hint={t.codeHint}>
            {(props) => (
              <input
                {...props}
                className={[forms.input, own.codeInput].join(' ')}
                value={typed}
                dir="ltr"
                maxLength={32}
                spellCheck={false}
                autoComplete="off"
                disabled={busy}
                onChange={(event) => {
                  setTyped(event.target.value);
                }}
              />
            )}
          </Field>
        )}
        <div role="status" className={own.found}>
          {source === '' ? null : found === undefined ? (
            <span className={own.note}>{t.looking}</span>
          ) : found === null ? (
            <span className={own.bad}>{kind === 'pack' ? t.nothing : t.unknownCode}</span>
          ) : (
            <>
              <span className={own.ok}>
                <Icon name="check" size={16} />
                <bdi>{found.title}</bdi>
              </span>
              {newest === null && gameNow !== '' && loaderNow !== '' && (
                <span className={own.bad}>
                  {t.noFit({ game: gameNow, loader: LOADERS[loaderNow] })}
                </span>
              )}
            </>
          )}
        </div>
        {fixed === null && found != null && (
          <div className={own.pair}>
            <Field label={t.game}>
              {(props) => (
                <select
                  {...props}
                  className={forms.select}
                  value={gameNow}
                  disabled={busy}
                  onChange={(event) => {
                    setGame(event.target.value);
                  }}
                >
                  {!games.includes(gameNow) && gameNow !== '' && (
                    <option value={gameNow}>{gameNow}</option>
                  )}
                  {games.map((g) => (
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
                  value={loaderNow}
                  disabled={busy}
                  onChange={(event) => {
                    if (isLoader(event.target.value)) setLoader(event.target.value);
                  }}
                >
                  {loaders.map((l) => (
                    <option key={l} value={l}>
                      {LOADERS[l]}
                    </option>
                  ))}
                </select>
              )}
            </Field>
          </div>
        )}
        {kind !== 'server' && <h3 className={own.sub}>{t.version}</h3>}
        {kind !== 'server' && (
          <Segmented
            label={t.version}
            options={[
              { value: 'latest', label: t.versionLatest },
              {
                value: 'pinned',
                label: t.versionPin({ version: pinNumber ?? '…' }),
                disabled: pinNumber == null,
              },
            ]}
            value={pinned ? 'pinned' : 'latest'}
            disabled={busy}
            onChange={(value) => {
              setPinned(value === 'pinned');
            }}
          />
        )}
        {pinned && kind !== 'server' && <p className={own.note}>{t.versionPinHint}</p>}
        <div className={own.switches}>
          <Switch label={t.weakSwitch} checked={weak} disabled={busy} onChange={setWeak} />
          <Switch
            label={t.mainSwitch}
            hint={t.mainHint}
            checked={main}
            disabled={busy}
            onChange={setMain}
          />
        </div>
        <h3 className={own.sub}>{t.picture}</h3>
        {build === null ? (
          <p className={own.note}>{t.pictureLater}</p>
        ) : (
          <div className={own.pictureBox}>
            <BuildPicture picture={build.picture} pack={keptPack} />
            {build.pictureWaiting !== null && (
              <>
                <img className={own.picture} src={build.pictureWaiting} alt="" />
                <span className={own.note}>{t.pictureWaiting}</span>
              </>
            )}
            <p className={own.note}>{t.pictureHint}</p>
            <div className={forms.actions}>
              <Button
                variant="secondary"
                size="small"
                disabled={busy || picturing}
                onClick={() =>
                  void picture(() => ipc.monitorBuildPicturePick(server.id, n, t.pictureTitle))
                }
              >
                <Icon name="image" size={16} />
                {t.pickPicture}
              </Button>
              {(build.picture !== null || build.pictureWaiting !== null) && (
                <Button
                  variant="ghost"
                  size="small"
                  disabled={busy || picturing}
                  onClick={() => void picture(() => ipc.monitorBuildPictureRemove(server.id, n))}
                >
                  {t.removePicture}
                </Button>
              )}
            </div>
          </div>
        )}
        {(problem ?? saveProblem) !== null && (
          <ErrorLine className={styles.error}>
            {m.problems[problem ?? saveProblem ?? 'server']}
          </ErrorLine>
        )}
        {asking && build !== null ? (
          <Confirm
            label={t.removeTitle}
            action={t.removeConfirm}
            cancel={t.cancel}
            pending={busy}
            onYes={onRemove}
            onNo={() => {
              setAsking(false);
            }}
          >
            <p>
              <strong>{t.removeTitle}</strong>
            </p>
            <p>{t.removeText}</p>
          </Confirm>
        ) : (
          <div className={own.end}>
            <div className={dialog.actions}>
              <Button
                variant="primary"
                disabled={busy || !ready}
                onClick={() => {
                  if (!ready) return;
                  onSave({
                    n,
                    name: trimmed,
                    kind: asked,
                    source,
                    version,
                    game: gameNow,
                    loader: loaderNow,
                    weak,
                    main,
                  });
                }}
              >
                {t.save}
              </Button>
              <Button variant="secondary" disabled={busy} onClick={onClose}>
                {t.cancel}
              </Button>
            </div>
            {build !== null && (
              <Button
                variant="ghost"
                size="small"
                disabled={busy}
                onClick={() => {
                  setAsking(true);
                }}
              >
                <Icon name="trash" size={16} />
                {t.remove}
              </Button>
            )}
          </div>
        )}
      </div>
    </Dialog>
  );
}

/**
 * "Builds and joining": the builds a server gives players, up to four, from the
 * mods catalog or a share code, and the rules for all of them. Each change sends the
 * whole set; a new build, name or code waits on a moderator.
 */
/**
 * "How players join": the link, the site's page and the launch options that
 * join the server with its main build, to put where its players are.
 */
function JoinLines({ id, short, main }: { id: string; short: string | null; main: number }) {
  // The page goes by the server's short name when it has one (fenek.to/play/lesnoe).
  const page = playPageUrl(short ?? id, language());
  return (
    <>
      <ul className={own.copyLines}>
        <CopyLine label={t.joinLink} value={`fenek://play/${id}`} />
        <CopyLine label={t.joinPage} value={page} />
        <CopyLine label={t.joinArgs} value={`--play ${id} --build ${String(main)}`} />
      </ul>
      <div>
        <ServerQr link={`${page}?from=qr`} shown={page.replace(/^https:\/\//, '')} />
      </div>
    </>
  );
}

/**
 * The server's mods each Forge or NeoForge build lacks (stage 5), from the
 * list the service last asked the server for and the mod IDs the catalog read
 * from the build.
 */
function ModsCheck({ server, facts }: { server: MyServer; facts: BuildFacts }) {
  const listing = server.builds.filter((b) => LISTING.includes(b.loader));
  const listed = server.serverMods;
  if (listing.length === 0) return null;
  if (listed === null) return <p className={own.note}>{t.modsLater}</p>;
  if (listed.mods === null) return <p className={own.note}>{t.modsUnlisted}</p>;
  const mods = listed.mods;
  return (
    <>
      <ul className={own.checks}>
        {listing.map((b) => {
          const ids = facts[b.n]?.modIds ?? null;
          const missing = ids === null ? null : missingMods(mods, ids);
          return (
            <li key={b.n} className={own.checkRow}>
              <span className={own.checkName}>
                <Icon
                  name={missing === null ? 'clock' : missing.length === 0 ? 'check' : 'warn'}
                  size={16}
                />
                <bdi>{b.name}</bdi>
                <span className={own.note}>
                  {missing === null
                    ? t.modsReading
                    : missing.length === 0
                      ? t.modsAll
                      : t.modsMissing({ count: missing.length })}
                </span>
              </span>
              {missing !== null && missing.length > 0 && (
                <p className={own.missing}>
                  {missing.slice(0, MODS_SHOWN).map((id) => (
                    <code key={id} dir="ltr">
                      {id}
                    </code>
                  ))}
                  {missing.length > MODS_SHOWN && (
                    <span className={own.note}>
                      {t.modsMore({ count: missing.length - MODS_SHOWN })}
                    </span>
                  )}
                </p>
              )}
            </li>
          );
        })}
      </ul>
      {listed.truncated && <p className={own.note}>{t.modsTruncated}</p>}
    </>
  );
}

export function BuildsTab({ server, onSaved }: { server: MyServer; onSaved: () => void }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<MonitorProblem | null>(null);
  const [saved, setSaved] = useState<'saved' | 'waiting' | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  const builds = server.builds;
  const rules = server.join;
  const titles = useTitles(rules.banned);
  const first = builds.find((b) => b.main) ?? builds[0];
  const free = [1, 2, 3, 4].find((n) => !builds.some((b) => b.n === n));
  const comparing =
    rules.check &&
    server.serverMods?.mods != null &&
    builds.some((b) => LISTING.includes(b.loader));
  const facts = useBuildFacts(server.id, comparing ? builds : []);

  const save = async (next: BuildForm[], join: JoinRules): Promise<boolean> => {
    setBusy(true);
    setProblem(null);
    setSaved(null);
    try {
      const { waiting } = await ipc.monitorBuildsSave(server.id, next.map(formOf), join);
      setSaved(waiting.some((w) => w.startsWith('build')) ? 'waiting' : 'saved');
      onSaved();
      return true;
    } catch (error) {
      setProblem(monitorProblem(error));
      return false;
    } finally {
      setBusy(false);
    }
  };
  const forms_ = builds.map(formOf);
  const others = (n: number) => forms_.filter((b) => b.n !== n);
  const fixedFor = (n: number) => {
    const rest = others(n);
    const one = rest.find((b) => b.main) ?? rest[0];
    return one === undefined ? null : { game: one.game, loader: one.loader };
  };
  const editingBuild = editing === null ? null : (builds.find((b) => b.n === editing) ?? null);

  return (
    <div className={own.owner}>
      <section className={own.part}>
        <h4 className={styles.subTitle}>
          {t.title} <span className={own.count}>{t.count({ count: builds.length })}</span>
        </h4>
        {first !== undefined ? (
          <p className={own.note}>
            {t.sameGame({ game: first.game, loader: LOADERS[first.loader] })}
          </p>
        ) : (
          <p className={own.note}>{t.none}</p>
        )}
        <ul className={own.list}>
          {builds.map((b) => (
            <BuildRow
              key={b.n}
              build={b}
              linkCode={server.link.pack?.code ?? null}
              onEdit={() => {
                setEditing(b.n);
              }}
            />
          ))}
          {free !== undefined && builds.length < MAX_BUILDS && (
            <li>
              <button
                type="button"
                className={own.addRow}
                disabled={busy}
                onClick={() => {
                  setEditing(free);
                }}
              >
                <Icon name="plus" size={16} />
                <span>
                  <strong>{t.add}</strong> <span className={own.note}>{t.addNote}</span>
                </span>
              </button>
            </li>
          )}
        </ul>
        <p className={own.note}>{t.saveNote}</p>
      </section>
      {first !== undefined && (
        <section className={own.part}>
          <h4 className={styles.subTitle}>{t.join}</h4>
          <JoinLines id={server.id} short={server.short} main={first.n} />
        </section>
      )}
      <section className={own.part}>
        <h4 className={styles.subTitle}>{t.rules}</h4>
        <Switch
          label={t.now}
          checked={rules.now}
          pending={busy}
          onChange={(now) => void save(forms_, { ...rules, now })}
        />
        <Switch
          label={t.check}
          hint={t.checkHint}
          checked={rules.check}
          pending={busy}
          onChange={(check) => void save(forms_, { ...rules, check })}
        />
        {rules.check && <ModsCheck server={server} facts={facts} />}
      </section>
      <section className={own.part}>
        <h4 className={styles.subTitle}>{t.banned}</h4>
        <p className={own.note}>{t.bannedHint}</p>
        {rules.banned.length > 0 && (
          <ul className={own.chips}>
            {rules.banned.map((slug) => (
              <li key={slug} className={own.chip}>
                <bdi>{titles[slug] ?? slug}</bdi>
                <button
                  type="button"
                  className={own.chipX}
                  disabled={busy}
                  aria-label={t.bannedRemove({ name: titles[slug] ?? slug })}
                  title={t.bannedRemove({ name: titles[slug] ?? slug })}
                  onClick={() =>
                    void save(forms_, {
                      ...rules,
                      banned: rules.banned.filter((one) => one !== slug),
                    })
                  }
                >
                  <Icon name="x" size={14} />
                </button>
              </li>
            ))}
          </ul>
        )}
        {rules.banned.length < MAX_BANNED && (
          <CatalogSearch
            kind="mod"
            game={first?.game ?? null}
            loader={first?.loader ?? null}
            label={t.bannedFind}
            disabled={busy}
            onPick={(hit) => {
              if (rules.banned.includes(hit.slug)) return;
              void save(forms_, { ...rules, banned: [...rules.banned, hit.slug] });
            }}
          />
        )}
      </section>
      {problem !== null && editing === null && (
        <ErrorLine className={styles.error}>{m.problems[problem]}</ErrorLine>
      )}
      {saved !== null && (
        <Notice tone="info" live>
          {saved === 'waiting' ? t.savedWaiting : t.saved}
        </Notice>
      )}
      {editing !== null && (
        <BuildDialog
          key={editing}
          server={server}
          build={editingBuild}
          n={editing}
          fixed={fixedFor(editing)}
          busy={busy}
          saveProblem={problem}
          onClose={() => {
            setEditing(null);
            setProblem(null);
          }}
          onChanged={onSaved}
          onSave={(form) => {
            const rest = others(form.n).map((b) => (form.main ? { ...b, main: false } : b));
            void save([...rest, form], rules).then((done) => {
              if (done) setEditing(null);
            });
          }}
          onRemove={() => {
            void save(others(editing), rules).then((done) => {
              if (done) setEditing(null);
            });
          }}
        />
      )}
    </div>
  );
}
