import { useCallback, useEffect, useRef, useState } from 'react';
import type {
  CatalogView,
  LoaderChoice,
  LoaderKind,
  LoaderVersion,
  NetworkStatus,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useReturns } from '../../lib/useReturns';
import { loadersFor } from './loaderLabel';

const tl = strings.loaders;

/** The default name: the version, and the loader when there is one. */
export function defaultName(versionId: string, kind: LoaderKind | 'none'): string {
  return kind === 'none' ? versionId : `${versionId} ${tl.names[kind]}`;
}

/** The version list read last this run: a page opened again starts with it while it asks
 * anew, so its fields and Play are there at once. */
let lastCatalog: CatalogView | null = null;

/** Forgets the version list read this run (tests start afresh). */
export function forgetVersionList() {
  lastCatalog = null;
}

/** The version to preselect: the one asked for, else the latest release. */
function firstVersion(view: CatalogView, wanted: string | null): string {
  const initial =
    view.versions.find((v) => wanted !== null && v.id === wanted) ??
    view.versions.find((v) => v.id === view.latestRelease) ??
    view.versions[0];
  return initial?.id ?? '';
}

interface Options {
  /** The version chosen first, when the catalog has it; else the latest release. */
  initialVersion: string | null;
  /** The mod loader chosen first. */
  initialLoader: LoaderKind | null;
  /** When the connection returns, the version list is fetched again. */
  network: NetworkStatus;
}

/**
 * What a new installation is made of, for the new-installation page and the empty
 * Installations screen: the version catalog and the chosen version, the mod loader
 * with the game versions it supports and its own versions, and what failed
 * fetching them.
 */
export function useNewInstallation({ initialVersion, initialLoader, network }: Options) {
  const [versionId, setVersionId] = useState(() =>
    lastCatalog === null ? '' : firstVersion(lastCatalog, initialVersion),
  );
  const [catalog, setCatalog] = useState<CatalogView | null>(lastCatalog);
  const [asking, setAsking] = useState(lastCatalog === null);
  // Mod loader: the game versions each loader supports, its versions
  // per game version (by `kind:game`), and the user's pick among them.
  const [loaderKind, setLoaderKind] = useState<LoaderKind | 'none'>(initialLoader ?? 'none');
  const [gamesByKind, setGamesByKind] = useState<Partial<Record<LoaderKind, ReadonlySet<string>>>>(
    {},
  );
  const [versionsByKey, setVersionsByKey] = useState<Record<string, LoaderVersion[]>>({});
  const [pickedByKey, setPickedByKey] = useState<Record<string, string>>({});
  const [loaderError, setLoaderError] = useState<{ key: string; message: string } | null>(null);
  // Bumped by Try again: the loader requests run again for what is not cached, as they do
  // when the internet returns.
  const [loaderAttempt, setLoaderAttempt] = useState(0);

  const loaderKey = loaderKind === 'none' ? '' : `${loaderKind}:${versionId}`;
  const loaderGames = loaderKind === 'none' ? null : (gamesByKind[loaderKind] ?? null);
  const loaderVersions = loaderKey === '' ? null : (versionsByKey[loaderKey] ?? null);
  const preferred =
    loaderVersions?.find((v) => v.recommended) ??
    loaderVersions?.find((v) => v.stable) ??
    loaderVersions?.[0];
  const loaderVersion = pickedByKey[loaderKey] ?? preferred?.id ?? '';
  const loader: LoaderChoice | null =
    loaderKind === 'none' || loaderVersion === ''
      ? null
      : { kind: loaderKind, version: loaderVersion };
  // A version of the launcher's own list is shown by its name; an
  // earlier build by its id, which tells it from the build Mojang kept.
  const special = catalog?.versions.find((version) => version.id === versionId)?.special;
  const versionName =
    special == null || special.variant === 'first-build' ? versionId : special.name;
  const shownError =
    loaderError !== null && (loaderError.key === loaderKey || loaderError.key === loaderKind)
      ? loaderError.message
      : null;
  // The chosen game version is one the loader does not support, or none is.
  const unsupported = loaderGames !== null && versionId !== '' && !loaderGames.has(versionId);
  const noneSupported =
    loaderGames !== null &&
    catalog !== null &&
    !catalog.versions.some((version) => loaderGames.has(version.id));

  // The backend reports catalog outages inside the view; a rejection only means
  // the core did not answer, which the availability badge shows as unreachable.
  // Only the latest request's answer counts: Check again, the connection's return
  // and the first load can finish in any order.
  const catalogAsked = useRef(0);
  // Whether the player chose a version: a list that arrives later keeps it.
  const picked = useRef(false);
  const pickVersion = useCallback((id: string) => {
    picked.current = true;
    setVersionId(id);
  }, []);
  // Back online: the version list is checked again, and the badge says so until that
  // answer, whatever an earlier request brings meanwhile.
  const returns = useReturns(network);
  const [answeredReturn, setAnsweredReturn] = useState(0);
  const checking = asking || answeredReturn < returns;
  const fetchCatalog = useCallback(
    (refresh: boolean, after: number) => {
      const asked = ++catalogAsked.current;
      return ipc
        .listSupportedVersions(refresh)
        .then((view) => {
          lastCatalog = view;
          if (asked !== catalogAsked.current) return;
          setCatalog(view);
          // Preselect the version asked for, else the latest release.
          const initial = firstVersion(view, initialVersion);
          // The version asked for wins over one preselected from the list read
          // before, until the player picks one themselves.
          const wantedHere = initialVersion !== null && initial === initialVersion;
          if (initial !== '') {
            setVersionId((current) =>
              current === '' || (wantedHere && !picked.current) ? initial : current,
            );
          }
        })
        .catch(() => {
          // The list read before stays: only the badge says the core did not answer.
          if (asked === catalogAsked.current) setCatalog(lastCatalog);
        })
        .finally(() => {
          if (asked !== catalogAsked.current) return;
          setAsking(false);
          setAnsweredReturn((answered) => Math.max(answered, after));
        });
    },
    [initialVersion],
  );

  useEffect(() => {
    void fetchCatalog(false, 0);
  }, [fetchCatalog]);

  const loadCatalog = (refresh: boolean) => {
    setAsking(true);
    return fetchCatalog(refresh, returns);
  };

  useEffect(() => {
    if (returns > 0) void fetchCatalog(true, returns);
  }, [returns, fetchCatalog]);

  /** Moves the selection to the newest supported release when needed. */
  const keepSupported = useCallback(
    (allowed: ReadonlySet<string>) => {
      setVersionId((selectedId) => {
        if (allowed.has(selectedId) || catalog === null) return selectedId;
        const fallback =
          catalog.versions.find((v) => v.versionType === 'release' && allowed.has(v.id)) ??
          catalog.versions.find((v) => allowed.has(v.id));
        return fallback?.id ?? selectedId;
      });
    },
    [catalog],
  );

  // The game versions the chosen loader supports, fetched once per loader.
  useEffect(() => {
    if (loaderKind === 'none' || gamesByKind[loaderKind] !== undefined) return;
    let current = true;
    ipc
      .listLoaderGameVersions(loaderKind)
      .then((games) => {
        if (!current) return;
        const allowed = new Set(games);
        setGamesByKind((known) => ({ ...known, [loaderKind]: allowed }));
        setLoaderError((error) => (error?.key === loaderKind ? null : error));
        keepSupported(allowed);
      })
      .catch((error: unknown) => {
        if (current) setLoaderError({ key: loaderKind, message: describeIpcError(error) });
      });
    return () => {
      current = false;
    };
  }, [loaderKind, gamesByKind, keepSupported, loaderAttempt, returns]);

  // The loader's list can arrive before the catalog (a loader chosen from the
  // command palette): the selection moves once both are there.
  const [catalogSeen, setCatalogSeen] = useState<CatalogView | null>(null);
  if (catalog !== catalogSeen) {
    setCatalogSeen(catalog);
    if (catalog !== null && loaderGames !== null) keepSupported(loaderGames);
  }

  // The loader's versions for the chosen game version, fetched once each.
  useEffect(() => {
    if (
      loaderKind === 'none' ||
      versionId === '' ||
      loaderGames?.has(versionId) !== true ||
      versionsByKey[loaderKey] !== undefined
    ) {
      return;
    }
    let current = true;
    ipc
      .listLoaderVersions(loaderKind, versionId)
      .then((versions) => {
        if (!current) return;
        setVersionsByKey((known) => ({ ...known, [loaderKey]: versions }));
        setLoaderError((error) => (error?.key === loaderKey ? null : error));
      })
      .catch((error: unknown) => {
        if (current) setLoaderError({ key: loaderKey, message: describeIpcError(error) });
      });
    return () => {
      current = false;
    };
  }, [loaderKind, versionId, loaderGames, loaderKey, versionsByKey, loaderAttempt, returns]);

  /** Asks again for what failed; nothing failed is cached, so it is fetched anew. */
  const retryLoader = () => {
    setLoaderError(null);
    setLoaderAttempt((attempt) => attempt + 1);
  };

  /** Another loader; the version moves to one it supports when that is known. */
  const chooseLoader = (kind: LoaderKind | 'none') => {
    setLoaderKind(kind);
    const known = kind === 'none' ? undefined : gamesByKind[kind];
    if (known !== undefined) keepSupported(known);
  };

  const pickLoaderVersion = (picked: string) => {
    setPickedByKey((known) => ({ ...known, [loaderKey]: picked }));
  };

  const selected = catalog?.versions.find((version) => version.id === versionId);
  const availability = selected?.availability ?? 'catalog_unavailable';
  const loaderReady = loaderKind === 'none' || loader !== null;
  // The row offers what has builds for the chosen version.
  const labymodGames =
    catalog?.labymodGames !== undefined ? new Set(catalog.labymodGames) : undefined;
  const loaderOptions = loadersFor(selected, loaderKind, labymodGames);
  const loaderLoading =
    loaderKind !== 'none' && loaderVersions === null && shownError === null && !unsupported;

  return {
    catalog,
    checking,
    loadCatalog,
    versionId,
    setVersionId: pickVersion,
    versionName,
    selected,
    availability,
    loaderKind,
    loaderOptions,
    chooseLoader,
    loaderGames,
    loaderVersions,
    loaderVersion,
    pickLoaderVersion,
    loader,
    loaderReady,
    loaderLoading,
    shownError,
    unsupported,
    noneSupported,
    retryLoader,
  };
}
