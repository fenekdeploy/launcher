import { useEffect, useId, useRef, useState } from 'react';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Icon } from '../../components/Icon';
import { RefreshButton } from '../../components/RefreshButton';
import { Notice } from '../../components/Notice';
import a11y from '../../components/a11y.module.css';
import { StatusBadge, type StatusTone } from '../../components/StatusBadge';
import { Switch } from '../../components/Switch';
import forms from '../../components/forms.module.css';
import type {
  LoaderKind,
  LoaderVersion,
  NetworkStatus,
  VersionAvailability,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import type { InstallIconKey } from './icons/art';
import { autoKey } from './icons/installIcon';
import { IconPicks } from './IconPicks';
import styles from './CreateInstance.module.css';
import { LoaderPills } from './LoaderPills';
import { gameLabel, liteloaderWithForge, LWJGL3IFY_GAME } from './loaderLabel';
import { NewSummary } from './NewSummary';
import { PopularPacks } from './PopularPacks';
import { useCreateInstallation } from './useCreateInstallation';
import { VersionPicker } from './VersionPicker';
import { RtxEntry } from './rtx/RtxSetup';
import { defaultName, useNewInstallation } from './useNewInstallation';
import { gameVersionName } from '../../lib/format';

interface CreateInstanceFormProps {
  /** Closes the page; with the new installation's ID after creating one. */
  onDone: (createdId?: string) => void;
  /** When the connection returns, the version list is fetched again. */
  network?: NetworkStatus;
  /** The fixed memory for new installations; null uses the recommendation. */
  fixedHeapMib?: number | null;
  /** The version chosen first, when the catalog has it (the feed's Install). */
  initialVersion?: string | null;
  /** The mod loader chosen first (the command palette's "New installation with …"). */
  initialLoader?: LoaderKind | null | undefined;
  /** Bring in from another launcher. */
  onBringIn?: (() => void) | undefined;
  /** The catalog's modpacks, or one of them by its project ID. */
  onOpenPacks?: ((projectId?: string) => void) | undefined;
  /** An installation by mood instead. */
  onOpenMoods?: (() => void) | undefined;
  /** RTX Remix's installation instead. */
  onOpenRtx?: (() => void) | undefined;
}

const t = strings.createForm;
const tl = strings.loaders;
/** The core accepts 1–64 characters (src-tauri/src/validation.rs). */
const NAME_MAX_LENGTH = 64;

const availabilityTone: Record<VersionAvailability, StatusTone> = {
  available: 'success',
  not_in_catalog: 'danger',
  catalog_unavailable: 'warning',
};

/**
 * The new-installation page (variant 1 «Card and result»): one outlined card
 * with the Minecraft version beside the mod loader, name and picture, and beside it a
 * column of the same height with the installation as the list will show it, what it
 * downloads, its Java and memory, and Create and download. The catalog's modpacks
 * are under them.
 */
export function CreateInstanceForm({
  onDone,
  network = 'online',
  fixedHeapMib = null,
  initialVersion = null,
  initialLoader = null,
  onBringIn,
  onOpenPacks,
  onOpenMoods,
  onOpenRtx,
}: CreateInstanceFormProps) {
  // The name follows the chosen version and loader until the user types one.
  const [typedName, setTypedName] = useState<string | null>(null);
  const [picture, setPicture] = useState<InstallIconKey | null>(null);
  const [launcherSkins, setLauncherSkins] = useState(true);
  const [withLiteloader, setWithLiteloader] = useState(false);
  // lwjgl3ify under Forge on 1.7.10: its newest build when switched on.
  const [withLwjgl3ify, setWithLwjgl3ify] = useState(false);
  const [lwjgl3ifyBuilds, setLwjgl3ifyBuilds] = useState<LoaderVersion[] | null>(null);
  const {
    catalog,
    checking,
    loadCatalog,
    versionId,
    setVersionId,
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
  } = useNewInstallation({ initialVersion, initialLoader, network });
  const create = useCreateInstallation();
  const headingId = useId();
  const headingRef = useRef<HTMLHeadingElement>(null);

  // The page replaces what was on screen: start reading it from its title.
  useEffect(() => {
    headingRef.current?.focus();
  }, []);

  const lwjgl3ifyOffered = loaderKind === 'forge' && versionId === LWJGL3IFY_GAME;
  useEffect(() => {
    if (!lwjgl3ifyOffered || lwjgl3ifyBuilds !== null) return;
    let current = true;
    ipc
      .listLoaderVersions('lwjgl3ify', LWJGL3IFY_GAME)
      .then((builds) => {
        if (current) setLwjgl3ifyBuilds(builds);
      })
      .catch(() => {
        if (current) setLwjgl3ifyBuilds([]);
      });
    return () => {
      current = false;
    };
  }, [lwjgl3ifyOffered, lwjgl3ifyBuilds]);
  const lwjgl3ifyBuild =
    lwjgl3ifyBuilds?.find((b) => b.recommended) ?? lwjgl3ifyBuilds?.[0] ?? null;
  const lwjgl3ifyOn = withLwjgl3ify && lwjgl3ifyOffered && lwjgl3ifyBuild !== null;
  const chosenLoader = lwjgl3ifyOn
    ? { kind: 'lwjgl3ify' as const, version: lwjgl3ifyBuild.id }
    : loader;

  const name = typedName ?? (versionId === '' ? '' : defaultName(versionName, loaderKind));
  const auto = autoKey({
    id: 'new',
    versionId,
    loader: loaderKind === 'none' ? null : { kind: loaderKind },
  });
  const ready = name.trim() !== '' && versionId !== '' && loaderReady && !unsupported;
  // Check again only where it helps: the catalog could not be read or is old (and
  // while it is checked, so the button does not jump away under the pointer).
  const recheck = checking || availability !== 'available' || catalog?.stale === true;

  const submit = async () => {
    if (!ready || create.pending) return;
    // LiteLoader next to Forge, only where it runs there.
    const liteloader =
      !lwjgl3ifyOn && withLiteloader && loaderKind === 'forge' && liteloaderWithForge(versionId);
    const made = await create.run({
      name,
      versionId,
      loader: chosenLoader,
      picture,
      launcherSkins,
      liteloader,
    });
    if (made) onDone(made.id);
  };
  usePhoneBack(
    true,
    () => {
      if (create.pending) return false;
      onDone();
    },
    'subscreen',
  );

  return (
    <section className={styles.page} aria-labelledby={headingId}>
      <header className={styles.header}>
        <button
          type="button"
          className={styles.back}
          aria-label={t.back}
          title={t.back}
          onClick={() => {
            onDone();
          }}
        >
          <Icon name="back" size={18} className={styles.backIcon} />
        </button>
        <h2 id={headingId} ref={headingRef} tabIndex={-1} className={styles.title}>
          {t.title}
        </h2>
        {onBringIn !== undefined && (
          <Button variant="ghost" className={styles.headEnd} onClick={onBringIn}>
            <Icon name="import" size={18} mirror />
            {strings.mods.bringIn.button}
          </Button>
        )}
      </header>
      <form
        className={styles.layout}
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <div className={styles.card}>
          <div className={styles.columns}>
            <fieldset className={styles.group}>
              <legend className={styles.legend}>{t.version}</legend>
              {loaderKind !== 'none' && noneSupported ? (
                <Notice tone="info">{t.noSupported({ loader: tl.names[loaderKind] })}</Notice>
              ) : (
                catalog !== null && (
                  <VersionPicker
                    catalog={catalog}
                    value={versionId}
                    tall
                    allowed={loaderKind === 'none' ? null : loaderGames}
                    note={
                      loaderKind !== 'none' && loaderGames !== null
                        ? tl.gamesHint({ loader: tl.names[loaderKind] })
                        : null
                    }
                    onChange={(version) => {
                      setVersionId(version.id);
                    }}
                  />
                )
              )}
              {/* The list shows what is chosen; the line shows only when it is not ready to
                  play,
                  and is still read out. */}
              <div
                className={
                  versionId === '' || checking || availability !== 'available' || recheck
                    ? styles.chosenRow
                    : a11y.visuallyHidden
                }
              >
                <p role="status" className={styles.chosen}>
                  <span>
                    {versionId === ''
                      ? t.noneSelected
                      : t.selected({
                          // A name with spaces keeps its order right to left.
                          id: versionName === versionId ? versionId : `⁨${versionName}⁩`,
                        })}
                  </span>{' '}
                  <span className={styles.separator} aria-hidden="true">
                    ·
                  </span>{' '}
                  <span>
                    {checking ? (
                      t.availability.checking
                    ) : (
                      <StatusBadge
                        bare
                        tone={availabilityTone[availability]}
                        label={
                          availability === 'available' && selected?.special != null
                            ? t.availability.special
                            : t.availability[availability]
                        }
                      />
                    )}
                  </span>
                </p>
                {recheck && (
                  <RefreshButton
                    size="small"
                    disabled={checking}
                    label={t.refresh}
                    onRefresh={() => loadCatalog(true)}
                  />
                )}
              </div>
              {selected?.special != null && selected.special.note !== null && (
                <Notice tone="warning">{t.noteDetails[selected.special.note]}</Notice>
              )}
              {catalog?.stale === true && <Notice tone="warning">{t.stale}</Notice>}
            </fieldset>
            <div className={styles.column}>
              <LoaderPills value={loaderKind} options={loaderOptions} onChange={chooseLoader} />
              {loaderKind !== 'none' && (
                <div className={styles.stack}>
                  <Field
                    label={tl.version({ loader: tl.names[loaderKind] })}
                    hint={
                      unsupported || loaderVersions?.length === 0
                        ? tl.noVersions({
                            loader: tl.names[loaderKind],
                            version: gameVersionName(versionId),
                          })
                        : undefined
                    }
                  >
                    {(props) => (
                      <select
                        {...props}
                        className={forms.select}
                        value={loaderVersion}
                        disabled={loaderVersions === null || loaderVersions.length === 0}
                        onChange={(event) => {
                          pickLoaderVersion(event.target.value);
                        }}
                      >
                        {loaderVersions === null && (
                          <option value="">{loaderLoading ? tl.loading : ''}</option>
                        )}
                        {loaderVersions?.map((version) => (
                          <option key={version.id} value={version.id}>
                            {version.recommended
                              ? tl.recommended({ label: isolate(version.label) })
                              : version.stable
                                ? isolate(version.label)
                                : tl.unstable({ label: isolate(version.label) })}
                          </option>
                        ))}
                      </select>
                    )}
                  </Field>
                  {lwjgl3ifyOffered && lwjgl3ifyBuilds !== null && lwjgl3ifyBuilds.length > 0 && (
                    <Switch
                      label={tl.withLwjgl3ify}
                      hint={tl.withLwjgl3ifyHint}
                      checked={withLwjgl3ify}
                      onChange={setWithLwjgl3ify}
                    />
                  )}
                  {loaderKind === 'forge' && liteloaderWithForge(versionId) && !lwjgl3ifyOn && (
                    <Switch
                      label={tl.withLiteloader}
                      hint={tl.withLiteloaderHint}
                      checked={withLiteloader}
                      onChange={setWithLiteloader}
                    />
                  )}
                  {shownError !== null && (
                    <>
                      <Notice tone="danger">{shownError}</Notice>
                      <div className={styles.row}>
                        <Button onClick={retryLoader}>
                          <Icon name="refresh" size={16} />
                          {t.retry}
                        </Button>
                      </div>
                    </>
                  )}
                </div>
              )}
              <Field label={t.name}>
                {(props) => (
                  <input
                    {...props}
                    className={forms.input}
                    value={name}
                    maxLength={NAME_MAX_LENGTH}
                    required
                    autoComplete="off"
                    spellCheck={false}
                    // "26.3 Fabric" reads left to right in a right-to-left interface too; a right-to-left name right to left.
                    dir="auto"
                    onChange={(event) => {
                      setTypedName(event.target.value.slice(0, NAME_MAX_LENGTH));
                    }}
                  />
                )}
              </Field>
              <IconPicks auto={auto} value={picture} onChange={setPicture} count={4} />
            </div>
          </div>
        </div>
        <NewSummary
          name={name}
          line={versionId === '' ? '' : gameLabel({ versionId: versionName, loader: chosenLoader })}
          look={{ kind: 'art', key: picture ?? auto, ground: null }}
          versionId={versionId}
          loader={chosenLoader}
          planReady={ready && availability === 'available'}
          planBlocked={
            unsupported ||
            (loaderKind !== 'none' && noneSupported) ||
            (!checking && availability !== 'available')
          }
          fixedHeapMib={fixedHeapMib}
          launcherSkins={launcherSkins}
          onLauncherSkins={setLauncherSkins}
          ready={ready}
          pending={create.pending}
          error={create.error}
        />
      </form>
      {onOpenMoods !== undefined && (
        <p className={styles.moodsEntry}>
          <span>{strings.instances.moods.entry}</span>
          <button type="button" className={styles.moodsLink} onClick={onOpenMoods}>
            <Icon name="sparkles" size={16} />
            {strings.instances.moods.entryOpen}
          </button>
        </p>
      )}
      {onOpenRtx !== undefined && <RtxEntry onOpen={onOpenRtx} />}
      {onOpenPacks !== undefined && (
        <PopularPacks layout="row" title={t.packsTitle} onOpen={onOpenPacks} />
      )}
    </section>
  );
}
