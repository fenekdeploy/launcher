import { onPhone } from '../instances/onPhone';
import { useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Confirm } from '../../components/Confirm';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import { Segmented } from '../../components/Segmented';
import fieldStyles from '../../components/Field.module.css';
import { useFocusBack } from '../../components/useFocusBack';
import forms from '../../components/forms.module.css';
import type {
  InstanceSummary,
  MemoryLimits,
  UpdateInstanceSettingsPayload,
} from '../../lib/contracts';
import { ResetButton, SharedTag } from '../../components/ResetButton';
import {
  sharedMemoryFields,
  sharedMemoryText,
  sharedValues,
  sharedWindowText,
  sharingOf,
  type SharedDefaults,
} from '../../lib/sharedSettings';
import resetStyles from '../../components/ResetButton.module.css';
import { useSavePart } from '../../components/useSavePart';
import { useDraft } from '../../lib/useDraft';
import { backendNames } from '../../lib/graphics';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './SettingsView.module.css';
import { localizeError } from '../../lib/strings';
import { recommendationText, useRecommendation } from './memoryLabel';
import { toInt } from '../../lib/format';

interface InstallationFormProps {
  instance: InstanceSummary;
  memory: MemoryLimits;
  /** "Shared for installations": what "Reset" puts back for the memory and the
   * window, which then follow them again. */
  defaults?: SharedDefaults | undefined;
}

const t = strings.details;

/** The longest Minecraft arguments the core takes (`MAX_GAME_ARGUMENTS_CHARS`). */
const GAME_ARGUMENTS_MAX_LENGTH = 4000;

/** What the installation has saved, as the form shows it. */
function savedOf(instance: InstanceSummary) {
  return {
    heap: String(instance.maxHeapMib),
    memoryAuto: instance.memoryAuto,
    width: String(instance.resolution.width),
    height: String(instance.resolution.height),
    fullscreen: instance.fullscreen,
    openConsole: instance.openConsole,
    launcherSkins: instance.launcherSkins,
    shared: !instance.ownGameSettings,
    gameArguments: instance.gameArguments,
    // OpenGL or Vulkan: only for a game that has both.
    graphics: instance.graphics.choice ?? 'game',
    // Zink on an Adreno phone (stage 8): only where the launcher offers it.
    zink: instance.zink === true ? 'zink' : 'usual',
  };
}

/**
 * Memory, window size, graphics (26.2+), fullscreen, Minecraft arguments, Launcher
 * skins and shared game settings of one installation. Saved with the section's bar
 * which sends only what was changed. Keyed by instance id by the parent.
 */
export function InstallationForm({ instance, memory, defaults }: InstallationFormProps) {
  const saved = savedOf(instance);
  const draft = useDraft(saved);
  const values = draft.values;
  // A phone's game: "Smoothest" first, and no Vulkan where the driver cannot.
  const phone = instance.graphics.phone === true;
  const offered = instance.graphics.offered === true || phone;
  const unfit = phone && instance.graphics.phoneUnfit === true;
  const gameLabel = phone ? t.graphicsSmoothest : t.graphicsGame;
  const zinkOffered = instance.zink !== null && instance.zink !== undefined;
  // Picking zink first asks, under the row: the game runs several times slower with it.
  const [askZink, setAskZink] = useState(false);
  // Every value sent is an argument: useCommand keeps a request ID only for
  // a retry with the same ones.
  const save = useCommand((requestId: string, payload: UpdateInstanceSettingsPayload) =>
    ipc.updateInstanceSettings(payload, requestId),
  );
  const bounds = memory.resolution;
  const policy = memory.policy;
  const recommendation = useRecommendation({ instanceId: instance.id });
  // Use goes once the field holds the recommended amount: the focus goes to the field.
  const heapField = useRef<HTMLInputElement>(null);
  const recommended =
    values.memoryAuto || (recommendation !== null && String(recommendation.mib) === values.heap);
  useFocusBack(recommended, heapField);
  // Which of the typed values are the shared ones: the same rule as the core's.
  const shared = defaults === undefined ? null : sharedValues(defaults, policy);
  const sharing = shared === null ? null : sharingOf(values, shared);

  const store = async (): Promise<boolean> => {
    if (!draft.dirty) return true;
    if (save.pending || instance.busy) return false;
    // Only what was changed goes; the memory and the window are always part of the
    // command, and keep what is saved unless they were changed.
    const sent = { ...values };
    const changed = draft.changed;
    const heapChanged = changed('heap') || changed('memoryAuto');
    const result = await save.run({
      instanceId: instance.id,
      maxHeapMib: toInt(sent.memoryAuto ? saved.heap : sent.heap),
      resolution: { width: toInt(sent.width), height: toInt(sent.height) },
      ...(heapChanged ? { memoryAuto: sent.memoryAuto } : {}),
      ...(changed('fullscreen') ? { fullscreen: sent.fullscreen } : {}),
      ...(changed('openConsole') ? { openConsole: sent.openConsole } : {}),
      ...(changed('gameArguments') ? { gameArguments: sent.gameArguments } : {}),
      ...(changed('launcherSkins') ? { launcherSkins: sent.launcherSkins } : {}),
      ...(changed('shared') ? { ownGameSettings: !sent.shared } : {}),
      ...(offered && changed('graphics') ? { graphics: sent.graphics } : {}),
      ...(zinkOffered && changed('zink') ? { zink: sent.zink === 'zink' } : {}),
    });
    if (result === undefined) return false;
    draft.settle(sent);
    return true;
  };
  const { submit } = useSavePart(
    { dirty: draft.dirty, pending: save.pending, error: save.error },
    {
      save: store,
      discard: () => {
        draft.discard();
        save.reset();
      },
    },
  );
  // Saving keeps the fields as they are (a disabled control drops the focus), but they
  // do not change until it is done.
  const edit = (patch: Partial<typeof saved>) => {
    if (save.pending) return;
    draft.set(patch);
  };

  return (
    <form
      className={forms.form}
      aria-label={t.title}
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      {policy?.lowMemory === true && <Notice tone="warning">{t.lowMemory}</Notice>}
      {memory.error !== null && <Notice tone="danger">{localizeError(memory.error)}</Notice>}
      {instance.busy && <Notice tone="info">{t.busy}</Notice>}
      <div className={[styles.row, styles.sizes].join(' ')}>
        <Field
          label={t.memory}
          reset={
            shared !== null &&
            sharing !== null &&
            (sharing.memory ? (
              <SharedTag />
            ) : (
              <ResetButton
                value={sharedMemoryText(shared)}
                disabled={instance.busy}
                pending={save.pending}
                onReset={() => {
                  if (save.pending) return;
                  const back = sharedMemoryFields(shared);
                  if (back.heap === undefined) draft.drop('heap');
                  draft.set(back);
                }}
              />
            ))
          }
          hint={
            policy
              ? t.memoryHint({
                  min: policy.minHeapMib,
                  max: policy.maxHeapMib,
                })
              : undefined
          }
        >
          {(props) => (
            <input
              {...props}
              className={[forms.input, styles.narrow].join(' ')}
              type="number"
              inputMode="numeric"
              min={policy?.minHeapMib}
              max={policy?.maxHeapMib}
              ref={heapField}
              step={256}
              value={values.heap}
              disabled={instance.busy}
              readOnly={save.pending}
              onChange={(event) => {
                edit({ heap: event.target.value, memoryAuto: false });
              }}
            />
          )}
        </Field>
        {/* A phone's game fills the screen: no window size there. */}
        {!onPhone() && (
          <>
            <Field
              label={t.width}
              reset={
                shared !== null &&
                sharing !== null &&
                (sharing.resolution ? (
                  <SharedTag />
                ) : (
                  <ResetButton
                    value={sharedWindowText(shared)}
                    disabled={instance.busy}
                    pending={save.pending}
                    onReset={() => {
                      edit({ width: String(shared.width), height: String(shared.height) });
                    }}
                  />
                ))
              }
            >
              {(props) => (
                <input
                  {...props}
                  className={[forms.input, styles.short].join(' ')}
                  type="number"
                  inputMode="numeric"
                  min={bounds.minWidth}
                  max={bounds.maxWidth}
                  value={values.width}
                  disabled={instance.busy}
                  readOnly={save.pending}
                  onChange={(event) => {
                    edit({ width: event.target.value });
                  }}
                />
              )}
            </Field>
            <Field label={t.height}>
              {(props) => (
                <input
                  {...props}
                  className={[forms.input, styles.short].join(' ')}
                  type="number"
                  inputMode="numeric"
                  min={bounds.minHeight}
                  max={bounds.maxHeight}
                  value={values.height}
                  disabled={instance.busy}
                  readOnly={save.pending}
                  onChange={(event) => {
                    edit({ height: event.target.value });
                  }}
                />
              )}
            </Field>
          </>
        )}
      </div>
      {recommendation !== null && (
        <div className={styles.actions}>
          <span className={styles.hint}>{recommendationText(recommendation)}</span>
          {!recommended && (
            <Button
              size="small"
              disabled={instance.busy}
              aria-disabled={save.pending || undefined}
              onClick={() => {
                edit({ heap: String(recommendation.mib), memoryAuto: false });
              }}
            >
              {strings.memory.use}
            </Button>
          )}
        </div>
      )}
      {!onPhone() && (
        <p className={styles.hint}>
          {t.resolutionHint({
            minWidth: bounds.minWidth,
            maxWidth: bounds.maxWidth,
            minHeight: bounds.minHeight,
            maxHeight: bounds.maxHeight,
          })}
        </p>
      )}
      {offered && (
        <div className={fieldStyles.field}>
          <span className={resetStyles.labelled}>
            <span className={fieldStyles.label} aria-hidden="true">
              {t.graphics}
            </span>
            {values.graphics !== 'game' && (
              <ResetButton
                value={gameLabel}
                disabled={instance.busy}
                pending={save.pending}
                onReset={() => {
                  edit({ graphics: 'game' });
                }}
              />
            )}
          </span>
          <div className={styles.fit}>
            <Segmented
              label={t.graphics}
              options={[
                { value: 'game', label: gameLabel },
                { value: 'opengl', label: backendNames.opengl },
                { value: 'vulkan', label: backendNames.vulkan, disabled: unfit },
              ]}
              value={values.graphics}
              disabled={instance.busy}
              pending={save.pending}
              compact
              onChange={(choice) => {
                edit({ graphics: choice });
              }}
            />
          </div>
          {instance.graphics.byPack === true &&
            values.graphics === (instance.graphics.choice ?? 'game') && (
              <p className={fieldStyles.hint}>{t.graphicsByPack}</p>
            )}
          {unfit && <p className={fieldStyles.hint}>{t.graphicsPhoneUnfit}</p>}
          {!unfit && instance.graphics.last !== undefined && (
            <p className={fieldStyles.hint}>
              {(phone ? t.graphicsNow : t.graphicsLast)({
                backend: backendNames[instance.graphics.last],
              })}
            </p>
          )}
          <p className={fieldStyles.hint}>{t.graphicsShaders}</p>
        </div>
      )}
      {zinkOffered && (
        <div className={fieldStyles.field}>
          <span className={resetStyles.labelled}>
            <span className={fieldStyles.label} aria-hidden="true">
              {t.graphics}
            </span>
            {values.zink !== 'usual' && (
              <ResetButton
                value={t.zinkUsual}
                disabled={instance.busy}
                pending={save.pending}
                onReset={() => {
                  edit({ zink: 'usual' });
                }}
              />
            )}
          </span>
          <div className={styles.fit}>
            <Segmented
              label={t.graphics}
              options={[
                { value: 'usual', label: t.zinkUsual },
                { value: 'zink', label: t.zinkName },
              ]}
              value={values.zink}
              disabled={instance.busy}
              pending={save.pending}
              compact
              onChange={(choice) => {
                if (choice === 'zink') setAskZink(true);
                else edit({ zink: choice });
              }}
            />
          </div>
          {askZink && (
            <Confirm
              label={t.zinkName}
              text={t.zinkAsk}
              action={t.zinkTurnOn}
              actionVariant="primary"
              cancel={t.cancel}
              pending={false}
              onYes={() => {
                setAskZink(false);
                edit({ zink: 'zink' });
              }}
              onNo={() => {
                setAskZink(false);
              }}
            />
          )}
          <p className={fieldStyles.hint}>{t.zinkHint}</p>
        </div>
      )}
      {/* Boxes, not switches: they apply with Save, as the fields do. */}
      <div className={forms.choices}>
        {/* A phone's game fills the screen: no fullscreen or console beside it there. */}
        {!onPhone() && (
          <>
            <Choice
              type="checkbox"
              title={t.fullscreen}
              checked={values.fullscreen}
              disabled={instance.busy}
              onChange={(event) => {
                edit({ fullscreen: event.target.checked });
              }}
            />
            <Choice
              type="checkbox"
              title={t.openConsole}
              checked={values.openConsole}
              disabled={instance.busy}
              onChange={(event) => {
                edit({ openConsole: event.target.checked });
              }}
            />
          </>
        )}
        <Choice
          type="checkbox"
          title={t.launcherSkins}
          tip={t.launcherSkinsHint}
          checked={values.launcherSkins}
          disabled={instance.busy}
          onChange={(event) => {
            edit({ launcherSkins: event.target.checked });
          }}
        />
        {/* Shared game settings: off, the installation's own come back. */}
        <Choice
          type="checkbox"
          title={t.sharedGameSettings}
          checked={values.shared}
          disabled={instance.busy}
          onChange={(event) => {
            edit({ shared: event.target.checked });
          }}
        />
      </div>
      <Field
        label={t.gameArguments}
        hint={t.gameArgumentsHint}
        reset={
          values.gameArguments !== '' && (
            <ResetButton
              value={strings.unsaved.empty}
              disabled={instance.busy}
              pending={save.pending}
              onReset={() => {
                edit({ gameArguments: '' });
              }}
            />
          )
        }
      >
        {(props) => (
          <input
            {...props}
            className={forms.input}
            dir="ltr"
            spellCheck={false}
            maxLength={GAME_ARGUMENTS_MAX_LENGTH}
            value={values.gameArguments}
            disabled={instance.busy}
            readOnly={save.pending}
            onChange={(event) => {
              edit({ gameArguments: event.target.value });
            }}
          />
        )}
      </Field>
      {/* Enter in a field saves the section, as the bar's Save does. */}
      <button type="submit" hidden />
    </form>
  );
}
