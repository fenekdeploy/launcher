import { useEffect, useId, useState, type RefObject } from 'react';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Field } from '../../components/Field';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { SandboxIntro } from '../sandbox/SandboxIntro';
import { InstanceTile } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import { ResetButton, SharedTag } from '../../components/ResetButton';
import resetStyles from '../../components/ResetButton.module.css';
import { Switch } from '../../components/Switch';
import forms from '../../components/forms.module.css';
import { effectivePhoneRenderer, phoneRendererOffered } from './phoneRenderer';
import { PhoneRendererField } from './PhoneRendererField';
import type {
  InstanceLabel,
  InstanceSummary,
  LoaderKind,
  LoaderVersion,
  MemoryLimits,
} from '../../lib/contracts';
import { leaveGuarded, useUnsaved } from '../../lib/unsaved';
import { describeIpcError, ipc } from '../../lib/ipc';
import { hintSeen, markHint } from '../../lib/onboarding';
import { isolate, localizeError, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { useShownError } from '../../lib/useShownError';
import {
  sharedMemoryFields,
  sharedMemoryText,
  sharedValues,
  sharedWindowText,
  sharingOf,
  sharedPhoneResolutionText,
  type SharedDefaults,
} from '../../lib/sharedSettings';
import { recommendationText, useRecommendation } from '../settings/memoryLabel';
import { gameLabel, liteloaderWithForge, loaderVersionLabel, swapLoader } from './loaderLabel';
import { heapLabel } from './settings/heapLabel';
import { MemorySlider } from './settings/MemorySlider';
import { frameSize, percentOf, phoneScreen } from './settings/phoneFrame';
import { ResolutionSlider } from './settings/ResolutionSlider';
import { PictureField } from './settings/PictureField';
import { SettingsSummary } from './settings/SettingsSummary';
import { ShelfFields } from './settings/ShelfFields';
import { JarModsField } from './settings/JarModsField';
import { AdvancedLaunchForm } from '../settings/AdvancedLaunchForm';
import { onPhone } from './onPhone';
import { SettingsUpkeep } from './settings/SettingsUpkeep';
import { useDraftLook } from './settings/useDraftLook';
import styles from './settings/InstanceSettings.module.css';
import { NAME_MAX_LENGTH, type changedValues, useSettingsDraft } from './settings/useSettingsDraft';
import { useInstanceData } from './useInstanceData';
import { gameVersionName } from '../../lib/format';

interface InstanceSettingsProps {
  instance: InstanceSummary;
  memory: MemoryLimits;
  /** An install of this installation waits its turn: a new loader version waits too. */
  queued: boolean;
  headingRef: RefObject<HTMLHeadingElement | null>;
  /** Back to the installation's details. */
  onBack: () => void;
  /** Something runs, so the installation cannot be deleted now. */
  busy?: boolean;
  onOpenBackups?: (() => void) | undefined;
  /** The new-installation page with this one's mod loader chosen. */
  onMakeSimilar?: () => void;
  onDeleted?: (message: string) => void;
  /** The player's labels. */
  labels?: InstanceLabel[];
  /** Groups other installations are in, to choose from. */
  groups?: string[];
  /** "Shared for installations": which values are shared shows beside each group. */
  defaults?: SharedDefaults | undefined;
}

const NO_LABELS: InstanceLabel[] = [];
const NO_GROUPS: string[] = [];

const t = strings.instanceSettings;
const td = strings.details;
const tj = strings.settings.instanceJava;
const tl = strings.loaders;

/** The fields not saved yet, by the names the screen shows them under. */
function changedNames(changed: Record<keyof ReturnType<typeof changedValues>, boolean>): string[] {
  const names: Record<keyof typeof changed, string> = {
    name: td.name,
    icon: t.picture,
    shelf: strings.instances.shelf.group,
    loader: tl.loader,
    heap: t.memory,
    window: t.window,
    phoneResolution: t.phoneResolution,
    phoneRenderer: td.phoneRenderer,
    retina: t.retina,
    openConsole: td.openConsole,
    compat: t.compat,
    java: t.java,
    sandbox: t.sandbox,
    offline: t.offline,
    launcherSkins: td.launcherSkins,
    liteloader: tl.withLiteloader,
    jvmArguments: tj.jvmArguments,
    gameArguments: td.gameArguments,
  };
  return (Object.keys(names) as (keyof typeof changed)[])
    .filter((key) => changed[key])
    .map((key) => names[key]);
}
/** The longest arguments the core takes (`MAX_GAME_ARGUMENTS_CHARS`, `MAX_JVM_ARGUMENTS_CHARS`). */
const ARGUMENTS_MAX_LENGTH = 4000;

function optionLabel(version: LoaderVersion): string {
  return version.recommended
    ? tl.recommended({ label: isolate(version.label) })
    : version.stable
      ? isolate(version.label)
      : tl.unstable({ label: isolate(version.label) });
}

/** The mod loader's versions for the installation's game; null while asked. With
 * Forge or Cleanroom on 1.12.2, also the other's: they trade places; so do
 * Forge and Forge with lwjgl3ify on 1.7.10. */
function useLoaderVersions(instance: InstanceSummary) {
  const [versions, setVersions] = useState<LoaderVersion[] | null>(null);
  const [other, setOther] = useState<LoaderVersion[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const kind = instance.loader?.kind ?? null;
  const swap = kind === null ? null : swapLoader(kind, instance.versionId);
  useEffect(() => {
    if (kind === null) return;
    let live = true;
    ipc
      .listLoaderVersions(kind, instance.versionId)
      .then((found) => {
        if (live) setVersions(found);
      })
      .catch((reason: unknown) => {
        if (live) setError(describeIpcError(reason));
      });
    // The other loader is an offer: without its list the page just leaves it out.
    if (swap !== null) {
      ipc
        .listLoaderVersions(swap, instance.versionId)
        .then((found) => {
          if (live) setOther(found);
        })
        .catch(() => undefined);
    }
    return () => {
      live = false;
    };
  }, [kind, swap, instance.versionId]);
  return { versions, error, other: swap === null || other === null ? null : { kind: swap, other } };
}

/**
 * One installation's settings in place of the list (variant 1 «card and
 * result»): one outlined card with the name and picture, the game and the mod
 * loader's version, memory, the window, Java, Fenek Skins and the arguments; beside
 * it the installation as the list will show it, what changes, and Save; upkeep under
 * them. Every change waits for Save. Keyed by instance id by the parent.
 */
export function InstanceSettings({
  instance,
  memory,
  queued,
  headingRef,
  onBack,
  busy = false,
  onOpenBackups,
  onMakeSimilar = () => undefined,
  onDeleted = () => undefined,
  labels = NO_LABELS,
  groups = NO_GROUPS,
  defaults,
}: InstanceSettingsProps) {
  const titleId = useId();
  // Back asks about changes not saved yet, like leaving any settings screen.
  const back = () => {
    leaveGuarded(onBack);
  };
  usePhoneBack(true, back, 'subscreen');
  const nameHintId = useId();
  const memoryId = useId();
  const memoryHintId = useId();
  const windowId = useId();
  const frameId = useId();
  const frameHintId = useId();
  const javaId = useId();
  const advancedId = useId();
  const {
    draft,
    edit,
    undo,
    save,
    changed,
    count,
    problems,
    invalid,
    pending,
    error,
    saved,
    warnings,
    dismissWarnings,
  } = useSettingsDraft(instance, memory, queued);
  useUnsaved(count > 0, { save: () => save(), discard: undo, what: changedNames(changed) });
  const [tried, setTried] = useState<string | null>(null);
  const [askSandbox, setAskSandbox] = useState(false);
  const look = useDraftLook(instance, draft.icon, tried);
  const { data } = useInstanceData(instance);
  const loaderVersions = useLoaderVersions(instance);
  const recommendation = useRecommendation({ instanceId: instance.id });
  const [advanced, setAdvanced] = useState(
    instance.jvmArguments !== '' ||
      instance.gameArguments !== '' ||
      (phoneRendererOffered(instance) && effectivePhoneRenderer(instance) !== 'auto'),
  );
  const picking = useShownError();
  const folder = useCommand((requestId: string, id: string) =>
    ipc.openInstanceFolder(id, requestId, null),
  );
  const locked = instance.busy;
  const policy = memory.policy;
  const bounds = memory.resolution;
  const loader = instance.loader;
  // Which of the typed values are the shared ones: the same rule as the core's.
  const shared = defaults === undefined ? null : sharedValues(defaults, policy);
  const sharing = shared === null ? null : sharingOf(draft, shared);

  // The installed version stays listed even if its project withdrew it.
  const listed =
    loader === null || loaderVersions.versions === null
      ? null
      : loaderVersions.versions.some((v) => v.id === loader.version)
        ? loaderVersions.versions
        : [
            {
              id: loader.version,
              label: loaderVersionLabel(loader, instance.versionId),
              stable: true,
              recommended: false,
            },
            ...loaderVersions.versions,
          ];
  const newest = listed?.find((v) => v.recommended) ?? listed?.find((v) => v.stable) ?? null;
  // Offered only when it is really newer: listed before the installed one (the
  // list runs newest first). One not listed, or older, is never offered: a
  // newer Forge or a beta would be taken back to the recommended one.
  const at = (id: string) => loaderVersions.versions?.findIndex((v) => v.id === id) ?? -1;
  const newer =
    loader !== null &&
    newest !== null &&
    newest.id !== loader.version &&
    at(loader.version) >= 0 &&
    at(newest.id) >= 0 &&
    at(newest.id) < at(loader.version)
      ? newest
      : null;
  const swap = loaderVersions.other;
  // The game's resolution on a phone: the percent it launches with and its frame.
  const phone = onPhone();
  const autoPercent = memory.phoneResolutionAuto;
  const framePercent = percentOf(draft.phoneResolution, autoPercent);
  const screen = phone ? phoneScreen() : null;
  const frame = screen === null ? null : frameSize(screen, framePercent);
  const draftKind = draft.loaderKind ?? loader?.kind ?? null;
  // Forge and lwjgl3ify on 1.7.10: a switch under Forge, not a second group.
  const lwjgl3ifySwitch =
    loader !== null && swap !== null && (swap.kind === 'lwjgl3ify' || loader.kind === 'lwjgl3ify');
  const shownKind = lwjgl3ifySwitch && draftKind !== null ? draftKind : loader?.kind;
  const shownList = lwjgl3ifySwitch && draftKind !== loader.kind ? swap.other : listed;
  const pickOf = (versions: readonly { id: string; recommended: boolean; stable: boolean }[]) =>
    versions.find((v) => v.recommended)?.id ??
    versions.find((v) => v.stable)?.id ??
    versions[0]?.id;
  const nameOf = (version: string, kind = loader?.kind) =>
    loader === null || kind === undefined
      ? version
      : kind === loader.kind
        ? loaderVersionLabel({ ...loader, version }, instance.versionId)
        : `${tl.names[kind]} ${loaderVersionLabel({ kind, version }, instance.versionId)}`;

  return (
    <section className={styles.page} aria-labelledby={titleId}>
      <header className={styles.header}>
        <button
          type="button"
          className={styles.back}
          aria-label={t.back}
          title={t.back}
          onClick={back}
        >
          <Icon name="back" size={18} mirror />
        </button>
        {/* A phone: the picture steps aside so the title fits whole. */}
        {!phone && <InstanceTile id={instance.id} size={40} look={look} />}
        <span className={styles.headText}>
          <h3 id={titleId} ref={headingRef} tabIndex={-1} className={styles.title}>
            {t.title}
          </h3>
          <span className={styles.muted}>
            <bdi dir="auto">{instance.displayName}</bdi> · <bdi>{gameLabel(instance)}</bdi>
          </span>
        </span>
        <Button
          className={styles.headEnd}
          aria-disabled={folder.pending || undefined}
          aria-label={phone ? td.folder.game : undefined}
          title={phone ? td.folder.game : undefined}
          onClick={() => {
            if (!folder.pending) void folder.run(instance.id);
          }}
        >
          <Icon name="folder" size={18} />
          {!phone && td.folder.game}
        </Button>
      </header>
      {folder.error !== null && <Notice tone="danger">{folder.error}</Notice>}
      <form
        className={styles.layout}
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <fieldset className={styles.card} disabled={locked} aria-busy={pending || undefined}>
          <legend className={styles.visuallyHidden}>{t.title}</legend>
          {locked && <Notice tone="info">{td.busy}</Notice>}
          <div className={styles.columns}>
            <div className={styles.group}>
              <span className={styles.titleRow}>
                <label className={styles.label} htmlFor={`${titleId}-name`}>
                  {td.name}
                </label>
                <HelpTip label={td.name}>{t.nameHint}</HelpTip>
              </span>
              <input
                id={`${titleId}-name`}
                className={forms.input}
                value={draft.name}
                maxLength={NAME_MAX_LENGTH}
                autoComplete="off"
                spellCheck={false}
                dir="auto"
                aria-invalid={problems.name || undefined}
                aria-describedby={problems.name ? nameHintId : undefined}
                readOnly={pending}
                onChange={(event) => {
                  edit({ name: event.target.value.slice(0, NAME_MAX_LENGTH) });
                }}
              />
              {problems.name && (
                <p id={nameHintId} className={styles.problem}>
                  {t.nameProblem}
                </p>
              )}
            </div>
            <PictureField
              instance={instance}
              value={draft.icon}
              onTry={setTried}
              onChange={(icon) => {
                setTried(null);
                edit({ icon });
              }}
            />
          </div>
          <ShelfFields
            group={draft.group}
            labels={draft.labels}
            known={labels}
            groups={groups}
            readOnly={pending}
            onGroup={(group) => {
              edit({ group });
            }}
            onLabels={(next) => {
              edit({ labels: next });
            }}
          />
          <div className={styles.columns}>
            <div className={styles.group}>
              <span className={styles.label}>{t.game}</span>
              <p className={styles.fixed}>
                <bdi dir="ltr">{`Minecraft ${gameVersionName(instance.versionId)}`}</bdi>
                <span className={styles.fixedNote}>{t.gameFixed}</span>
              </p>
              {loader !== null && (
                <>
                  <select
                    className={forms.select}
                    aria-label={tl.version({ loader: tl.names[loader.kind] })}
                    // `kind:version`: version ids never hold a colon (`loader::valid_version`).
                    value={`${draftKind ?? loader.kind}:${draft.loaderVersion ?? loader.version}`}
                    disabled={listed === null}
                    aria-disabled={pending || undefined}
                    onChange={(event) => {
                      const [kind, ...rest] = event.target.value.split(':');
                      edit({ loaderKind: kind as LoaderKind, loaderVersion: rest.join(':') });
                    }}
                  >
                    {listed === null && (
                      <option value={`${loader.kind}:${loader.version}`}>{tl.loading}</option>
                    )}
                    {shownList !== null && shownKind !== undefined && (
                      <optgroup label={tl.names[shownKind]}>
                        {shownList.map((version) => (
                          <option key={version.id} value={`${shownKind}:${version.id}`}>
                            {`${shownKind === 'lwjgl3ify' ? 'lwjgl3ify ' : ''}${
                              shownKind === loader.kind && version.id === loader.version
                                ? t.loaderNow({ label: optionLabel(version) })
                                : optionLabel(version)
                            }`}
                          </option>
                        ))}
                      </optgroup>
                    )}
                    {listed !== null &&
                      swap !== null &&
                      !lwjgl3ifySwitch &&
                      swap.other.length > 0 && (
                        <optgroup label={tl.names[swap.kind]}>
                          {swap.other.map((version) => (
                            <option key={version.id} value={`${swap.kind}:${version.id}`}>
                              {optionLabel(version)}
                            </option>
                          ))}
                        </optgroup>
                      )}
                  </select>
                  {lwjgl3ifySwitch && (
                    <Switch
                      label={tl.withLwjgl3ify}
                      hint={tl.withLwjgl3ifyHint}
                      checked={draftKind === 'lwjgl3ify'}
                      pending={pending}
                      onChange={(on) => {
                        const kind: LoaderKind = on ? 'lwjgl3ify' : 'forge';
                        if (kind === loader.kind) {
                          edit({ loaderKind: kind, loaderVersion: loader.version });
                          return;
                        }
                        const version = pickOf(swap.other);
                        if (version !== undefined)
                          edit({ loaderKind: kind, loaderVersion: version });
                      }}
                    />
                  )}
                  <p className={styles.hintRow}>
                    {newer !== null &&
                      (draft.loaderVersion !== newer.id || draftKind !== loader.kind) && (
                        <button
                          type="button"
                          className={styles.badge}
                          onClick={() => {
                            edit({ loaderKind: loader.kind, loaderVersion: newer.id });
                          }}
                        >
                          {t.loaderNewer({ version: newer.label })}
                        </button>
                      )}
                    <span className={styles.hint}>
                      {swap !== null && !lwjgl3ifySwitch
                        ? tl.swapHint({ loader: tl.names[swap.kind] })
                        : t.loaderHint}
                    </span>
                  </p>
                  {changed.loader &&
                    draft.loaderVersion !== null &&
                    !(lwjgl3ifySwitch && draftKind !== loader.kind) && (
                      <Notice tone="warning">
                        {t.loaderWarning({
                          // Across a swap both sides are named by their loader.
                          from:
                            draftKind !== null && draftKind !== loader.kind
                              ? `${tl.names[loader.kind]} ${loaderVersionLabel(loader, instance.versionId)}`
                              : nameOf(loader.version),
                          to: nameOf(draft.loaderVersion, draftKind ?? loader.kind),
                        })}
                      </Notice>
                    )}
                  {loaderVersions.error !== null && (
                    <Notice tone="danger">{loaderVersions.error}</Notice>
                  )}
                </>
              )}
            </div>
            <div className={styles.group}>
              <div className={styles.labelRow}>
                <span className={resetStyles.labelled}>
                  <label className={styles.label} htmlFor={memoryId}>
                    {t.memory}
                  </label>
                  {recommendation !== null && <HelpTip label={t.memory}>{t.memoryMark}</HelpTip>}
                  {shared !== null &&
                    sharing !== null &&
                    (sharing.memory ? (
                      <SharedTag />
                    ) : (
                      <ResetButton
                        value={sharedMemoryText(shared)}
                        disabled={locked}
                        pending={pending}
                        onReset={() => {
                          edit(sharedMemoryFields(shared));
                        }}
                      />
                    ))}
                </span>
                <strong className={styles.value}>
                  {draft.memoryAuto
                    ? recommendation === null
                      ? ''
                      : heapLabel(recommendation.mib)
                    : Number.isNaN(Number(draft.heap))
                      ? draft.heap
                      : heapLabel(Number(draft.heap))}
                </strong>
              </div>
              <Switch
                className={styles.rowSwitch}
                label={
                  <span className={styles.rowText}>
                    <span className={styles.titleRow}>
                      <strong>{t.memoryAuto}</strong>
                      <HelpTip label={t.memoryAuto}>{t.memoryAutoHint}</HelpTip>
                    </span>
                  </span>
                }
                checked={draft.memoryAuto}
                disabled={locked}
                pending={pending}
                onChange={(on) => {
                  // Turned off: the number starts from what it chose.
                  edit(
                    on || recommendation === null
                      ? { memoryAuto: on }
                      : { memoryAuto: on, heap: String(recommendation.mib) },
                  );
                }}
              />
              <MemorySlider
                id={memoryId}
                value={
                  draft.memoryAuto && recommendation !== null
                    ? String(recommendation.mib)
                    : draft.heap
                }
                policy={policy}
                recommendedMib={recommendation?.mib ?? null}
                disabled={locked || draft.memoryAuto}
                describedBy={memoryHintId}
                onChange={(heap) => {
                  edit({ heap });
                }}
              />
              <p id={memoryHintId} className={styles.hint}>
                {policy !== null && instance.maxHeapMib > policy.maxHeapMib && !changed.heap
                  ? t.memoryOff({ size: heapLabel(instance.maxHeapMib) })
                  : recommendation === null
                    ? policy === null
                      ? ''
                      : td.memoryHint({ min: policy.minHeapMib, max: policy.maxHeapMib })
                    : recommendationText(recommendation)}
              </p>
              {policy?.lowMemory === true && <Notice tone="warning">{td.lowMemory}</Notice>}
              {memory.error !== null && (
                <Notice tone="danger">{localizeError(memory.error)}</Notice>
              )}
            </div>
          </div>
          <div className={[styles.columns, styles.ruled].join(' ')}>
            {/* On a phone the game always fills the screen: its resolution in place of
                the launch window. */}
            {phone ? (
              <div className={styles.group}>
                <div className={styles.labelRow}>
                  <span className={resetStyles.labelled}>
                    <label className={styles.label} htmlFor={frameId}>
                      {t.phoneResolution}
                    </label>
                    {/* Shared for installations: the tag, or "Reset" to it. */}
                    {shared !== null &&
                      sharing !== null &&
                      (sharing.phoneResolution === false ? (
                        <ResetButton
                          value={sharedPhoneResolutionText(shared)}
                          disabled={locked}
                          pending={pending}
                          onReset={() => {
                            edit({ phoneResolution: shared.phoneResolution });
                          }}
                        />
                      ) : (
                        <SharedTag />
                      ))}
                  </span>
                  <strong className={styles.value}>
                    {t.phoneResolutionPercent({ percent: framePercent })}
                  </strong>
                </div>
                <Switch
                  className={styles.rowSwitch}
                  label={
                    <span className={styles.rowText}>
                      <strong>{t.phoneResolutionAuto}</strong>
                      <span className={styles.hint}>{t.phoneResolutionAutoHint}</span>
                    </span>
                  }
                  checked={draft.phoneResolution === 'auto'}
                  disabled={locked}
                  pending={pending}
                  onChange={(on) => {
                    // Turned off: the scale starts from what it chose.
                    edit({ phoneResolution: on ? 'auto' : autoPercent });
                  }}
                />
                <ResolutionSlider
                  id={frameId}
                  value={framePercent}
                  advice={autoPercent}
                  disabled={locked || draft.phoneResolution === 'auto'}
                  describedBy={frameHintId}
                  onChange={(percent) => {
                    edit({ phoneResolution: percent });
                  }}
                />
                <div id={frameHintId}>
                  {frame !== null && screen !== null && (
                    <p className={styles.hint}>
                      <bdi>
                        {t.phoneResolutionPixels({
                          width: frame.width,
                          height: frame.height,
                          screenWidth: screen.width,
                          screenHeight: screen.height,
                        })}
                      </bdi>
                    </p>
                  )}
                  <p className={styles.hint}>{t.phoneResolutionHint}</p>
                </div>
              </div>
            ) : (
              <div role="group" aria-labelledby={windowId} className={styles.group}>
                <span className={resetStyles.labelled}>
                  <span id={windowId} className={styles.label}>
                    {t.window}
                  </span>
                  {shared !== null &&
                    sharing !== null &&
                    (!sharing.resolution ? (
                      <ResetButton
                        value={sharedWindowText(shared)}
                        disabled={locked}
                        pending={pending}
                        onReset={() => {
                          edit({ width: String(shared.width), height: String(shared.height) });
                        }}
                      />
                    ) : (
                      sharing.fullscreen && <SharedTag />
                    ))}
                </span>
                <div className={styles.size}>
                  <input
                    className={[forms.input, styles.number].join(' ')}
                    type="number"
                    inputMode="numeric"
                    aria-label={td.width}
                    min={bounds.minWidth}
                    max={bounds.maxWidth}
                    value={draft.width}
                    aria-invalid={problems.window || undefined}
                    readOnly={pending}
                    onChange={(event) => {
                      edit({ width: event.target.value });
                    }}
                  />
                  <span aria-hidden="true">×</span>
                  <input
                    className={[forms.input, styles.number].join(' ')}
                    type="number"
                    inputMode="numeric"
                    aria-label={td.height}
                    min={bounds.minHeight}
                    max={bounds.maxHeight}
                    value={draft.height}
                    aria-invalid={problems.window || undefined}
                    readOnly={pending}
                    onChange={(event) => {
                      edit({ height: event.target.value });
                    }}
                  />
                  <span className={styles.hint}>{t.pixels}</span>
                </div>
                {problems.window && (
                  <p className={styles.problem}>
                    {t.windowProblem({
                      minWidth: bounds.minWidth,
                      maxWidth: bounds.maxWidth,
                      minHeight: bounds.minHeight,
                      maxHeight: bounds.maxHeight,
                    })}
                  </p>
                )}
                <Choice
                  type="checkbox"
                  title={t.fullscreen}
                  checked={draft.fullscreen}
                  onChange={(event) => {
                    edit({ fullscreen: event.target.checked });
                  }}
                />
                {/* A Mac's Retina or a scaled Windows screen: Smooth play turns it
                    off too. */}
                {instance.retina != null && (
                  <Choice
                    type="checkbox"
                    title={instance.retinaScale == null ? t.retina : t.retinaWindows}
                    tip={instance.retinaScale == null ? t.retinaTip : t.retinaWindowsTip}
                    checked={draft.retina}
                    onChange={(event) => {
                      edit({ retina: event.target.checked });
                    }}
                  />
                )}
                <Choice
                  type="checkbox"
                  title={td.openConsole}
                  checked={draft.openConsole}
                  onChange={(event) => {
                    edit({ openConsole: event.target.checked });
                  }}
                />
                {/* Compatibility mode: only the player turns it on. */}
                {instance.compat !== null && instance.compat !== undefined && (
                  <Choice
                    type="checkbox"
                    title={t.compat}
                    // Turned on by the launcher before the first game (stage 3).
                    hint={
                      instance.compat.by === 'check' && draft.compat ? t.compatChecked : undefined
                    }
                    tip={t.compatHint}
                    checked={draft.compat}
                    onChange={(event) => {
                      edit({ compat: event.target.checked });
                    }}
                  />
                )}
              </div>
            )}
            <div role="radiogroup" aria-labelledby={javaId} className={styles.group}>
              <span id={javaId} className={styles.label}>
                {t.java}
              </span>
              <Choice
                type="radio"
                name={`java-${instance.id}`}
                checked={draft.javaMode === 'managed'}
                title={
                  instance.java === null
                    ? t.javaManagedAny
                    : t.javaManaged({ major: instance.java.major })
                }
                hint={t.javaManagedHint({ version: gameVersionName(instance.versionId) })}
                onChange={() => {
                  edit({ javaMode: 'managed' });
                }}
              />
              <Choice
                type="radio"
                name={`java-${instance.id}`}
                checked={draft.javaMode === 'custom'}
                disabled={instance.java === null && instance.customJava === null}
                title={t.javaCustom}
                hint={
                  instance.java === null && instance.customJava === null
                    ? tj.installFirst
                    : t.javaCustomHint
                }
                onChange={() => {
                  edit({ javaMode: 'custom' });
                }}
              />
              {draft.javaMode === 'custom' && (
                <div className={styles.path}>
                  <input
                    className={forms.input}
                    aria-label={tj.path}
                    placeholder={tj.pathHint}
                    dir="ltr"
                    spellCheck={false}
                    value={draft.javaPath}
                    aria-invalid={problems.javaPath || undefined}
                    readOnly={pending}
                    onChange={(event) => {
                      edit({ javaPath: event.target.value });
                    }}
                  />
                  <Button
                    aria-disabled={pending || undefined}
                    onClick={() => {
                      if (pending) return;
                      picking.clear();
                      void ipc
                        .pickJavaFile(strings.windowTitles.pickJava)
                        .then((picked) => {
                          if (picked !== null) edit({ javaPath: picked });
                        })
                        .catch(picking.catcher);
                    }}
                  >
                    {tj.browse}
                  </Button>
                </div>
              )}
              {picking.error !== null && <Notice tone="danger">{picking.error}</Notice>}
              {instance.javaProvider !== null && instance.java !== null && (
                <p className={styles.hint}>
                  {tj.pendingSwitch({
                    provider: strings.settings.javaProviders[instance.javaProvider],
                  })}
                </p>
              )}
            </div>
          </div>
          <div className={[styles.columns, styles.ruled].join(' ')}>
            {/* The mod sandbox and "No network"; none on a phone. */}
            {instance.sandbox != null && (
              <>
                <div className={styles.toggleRow}>
                  <span className={styles.rowIcon} aria-hidden="true">
                    <Icon name="shield" size={18} />
                  </span>
                  <Switch
                    className={styles.rowSwitch}
                    label={
                      <span className={styles.rowText}>
                        <strong>{t.sandbox}</strong>
                        {instance.sandbox.support === 'none' ? (
                          <span className={styles.hint}>{t.sandboxNone}</span>
                        ) : (
                          !draft.sandbox && <span className={styles.hint}>{t.sandboxOff}</span>
                        )}
                      </span>
                    }
                    checked={draft.sandbox}
                    pending={pending}
                    onChange={(on) => {
                      if (on && !hintSeen('sandbox')) setAskSandbox(true);
                      else edit({ sandbox: on });
                    }}
                  />
                </div>
                <div className={styles.toggleRow}>
                  <span className={styles.rowIcon} aria-hidden="true">
                    <Icon name="offline" size={18} />
                  </span>
                  <Switch
                    className={styles.rowSwitch}
                    label={
                      <span className={styles.rowText}>
                        <span className={styles.titleRow}>
                          <strong>{t.offline}</strong>
                          <HelpTip label={t.offline}>{t.offlineHint}</HelpTip>
                        </span>
                        {(instance.sandbox.support !== 'full' || !draft.sandbox) && (
                          <span className={styles.hint}>
                            {instance.sandbox.support !== 'full'
                              ? t.offlineNone
                              : t.offlineNeedsSandbox}
                          </span>
                        )}
                      </span>
                    }
                    checked={draft.sandbox && draft.offline}
                    disabled={!draft.sandbox || instance.sandbox.support !== 'full'}
                    pending={pending}
                    onChange={(on) => {
                      edit({ offline: on });
                    }}
                  />
                </div>
                {askSandbox && (
                  <SandboxIntro
                    place="installation"
                    onYes={() => {
                      setAskSandbox(false);
                      markHint('sandbox');
                      edit({ sandbox: true });
                    }}
                    onNo={() => {
                      setAskSandbox(false);
                    }}
                  />
                )}
              </>
            )}
            <div className={styles.toggleRow}>
              <span className={styles.rowIcon} aria-hidden="true">
                <Icon name="skins" size={18} />
              </span>
              <Switch
                className={styles.rowSwitch}
                label={
                  <span className={styles.rowText}>
                    <span className={styles.titleRow}>
                      <strong>{td.launcherSkins}</strong>
                      <HelpTip label={td.launcherSkins}>{t.skinsHint}</HelpTip>
                    </span>
                  </span>
                }
                checked={draft.launcherSkins}
                pending={pending}
                onChange={(on) => {
                  edit({ launcherSkins: on });
                }}
              />
            </div>
            {instance.loader?.kind === 'forge' &&
              draftKind === 'forge' &&
              liteloaderWithForge(instance.versionId) && (
                <div className={styles.toggleRow}>
                  <span className={styles.rowIcon} aria-hidden="true">
                    <Icon name="feather" size={18} />
                  </span>
                  <Switch
                    className={styles.rowSwitch}
                    label={
                      <span className={styles.rowText}>
                        <span className={styles.titleRow}>
                          <strong>{strings.loaders.withLiteloader}</strong>
                          <HelpTip label={strings.loaders.withLiteloader}>
                            {strings.loaders.withLiteloaderHint}
                          </HelpTip>
                        </span>
                      </span>
                    }
                    checked={draft.liteloader}
                    pending={pending}
                    onChange={(on) => {
                      edit({ liteloader: on });
                    }}
                  />
                </div>
              )}
            <JarModsField instance={instance} />
            <div className={styles.toggleRow}>
              <span className={styles.rowIcon} aria-hidden="true">
                <Icon name="console" size={18} />
              </span>
              <span className={styles.rowText}>
                <span className={styles.titleRow}>
                  <strong>{t.advanced}</strong>
                  <HelpTip label={t.advanced}>{t.advancedHint}</HelpTip>
                </span>
              </span>
              <button
                type="button"
                className={styles.link}
                aria-expanded={advanced}
                aria-controls={advancedId}
                onClick={() => {
                  setAdvanced(!advanced);
                }}
              >
                {advanced ? t.advancedClose : t.advancedOpen}
                <Icon name="down" size={16} turns />
              </button>
            </div>
          </div>
          {advanced && (
            <div id={advancedId} className={styles.advanced}>
              {phoneRendererOffered(instance) && (
                <PhoneRendererField
                  label={td.phoneRenderer}
                  instance={instance}
                  value={draft.phoneRenderer}
                  disabled={locked}
                  pending={pending}
                  onChange={(choice) => {
                    edit({ phoneRenderer: choice });
                  }}
                />
              )}
              {draft.javaMode === 'managed' && (
                <label className={styles.group}>
                  <span className={styles.label}>{t.javaSource}</span>
                  <select
                    className={forms.select}
                    value={draft.provider}
                    aria-disabled={pending || undefined}
                    onChange={(event) => {
                      edit({ provider: event.target.value === 'temurin' ? 'temurin' : 'mojang' });
                    }}
                  >
                    <option value="mojang">{strings.settings.javaProviders.mojang}</option>
                    <option value="temurin">{strings.settings.javaProviders.temurin}</option>
                  </select>
                </label>
              )}
              <Field label={tj.jvmArguments} hint={tj.jvmHint}>
                {(props) => (
                  <input
                    {...props}
                    className={forms.input}
                    dir="ltr"
                    spellCheck={false}
                    maxLength={ARGUMENTS_MAX_LENGTH}
                    value={draft.jvmArguments}
                    readOnly={pending}
                    onChange={(event) => {
                      edit({ jvmArguments: event.target.value });
                    }}
                  />
                )}
              </Field>
              <Field label={td.gameArguments} hint={td.gameArgumentsHint}>
                {(props) => (
                  <input
                    {...props}
                    className={forms.input}
                    dir="ltr"
                    spellCheck={false}
                    maxLength={ARGUMENTS_MAX_LENGTH}
                    value={draft.gameArguments}
                    readOnly={pending}
                    onChange={(event) => {
                      edit({ gameArguments: event.target.value });
                    }}
                  />
                )}
              </Field>
            </div>
          )}
        </fieldset>
        <SettingsSummary
          instance={instance}
          draft={draft}
          changed={changed}
          count={count}
          look={look}
          data={data}
          invalid={invalid}
          pending={pending}
          error={error}
          saved={saved}
          warnings={warnings}
          autoPercent={autoPercent}
          onAccept={() => {
            void save(true);
          }}
          onDismiss={dismissWarnings}
          onUndo={() => {
            setTried(null);
            undo();
          }}
        />
      </form>
      {/* Kept by the core on this computer only, saved on its own; opened with the
          form's "For the experienced", so the page has one way in. */}
      {!onPhone() && advanced && <AdvancedLaunchForm instance={instance} level={4} startOpen />}
      <SettingsUpkeep
        instance={instance}
        busy={busy}
        onOpenBackups={onOpenBackups}
        onMakeSimilar={onMakeSimilar}
        onDeleted={onDeleted}
      />
    </section>
  );
}
