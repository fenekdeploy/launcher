import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { GroupHead, ResetButton } from '../../components/ResetButton';
import { useSavePart } from '../../components/useSavePart';
import { useDraft } from '../../lib/useDraft';
import { useSettingsDefaults } from '../../lib/useSettingsDefaults';
import { Switch } from '../../components/Switch';
import forms from '../../components/forms.module.css';
import type {
  InstanceSummary,
  MemoryLimits,
  PhoneResolution,
  SettingsPatch,
  SettingsView,
  SharedSetting,
} from '../../lib/contracts';
import { onPhone } from '../instances/onPhone';
import { frameSize, percentOf, phoneScreen } from '../instances/settings/phoneFrame';
import { ResolutionSlider } from '../instances/settings/ResolutionSlider';
import { ownIn, sharedValues } from '../../lib/sharedSettings';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './SettingsView.module.css';
import { toInt } from '../../lib/format';

const t = strings.settings;
const d = strings.details;
const ts = strings.sharedSettings;
const ti = strings.instanceSettings;
const NO_INSTANCES: InstanceSummary[] = [];

/** The draft's mark for "Make shared" of each setting, sent with Save. */
const MAKE = {
  memory: 'makeMemory',
  resolution: 'makeResolution',
  fullscreen: 'makeFullscreen',
  console: 'makeConsole',
  compat: 'makeCompat',
  phoneResolution: 'makePhoneResolution',
} as const satisfies Record<SharedSetting, string>;

/** The section's fields as typed, and the "Make shared" marks. */
interface DefaultsDraft {
  [key: string]: string | boolean | number;
  heap: string;
  width: string;
  height: string;
  fullscreen: boolean;
  openConsole: boolean;
  compat: boolean;
  /** The game's resolution on a phone. */
  phoneResolution: PhoneResolution;
  fixed: boolean;
  makeMemory: boolean;
  makeResolution: boolean;
  makeFullscreen: boolean;
  makeConsole: boolean;
  makeCompat: boolean;
  makePhoneResolution: boolean;
}

/**
 * Under a shared setting: which installations keep their own value, and
 * "Make shared", which waits for the bar's Save like any change there.
 */
function OwnValues({
  own,
  marked,
  disabled,
  onMake,
}: {
  own: InstanceSummary[];
  marked: boolean;
  disabled: boolean;
  onMake: () => void;
}) {
  if (own.length === 0) return null;
  const names = own.map((instance) => instance.displayName);
  return (
    <div className={styles.actions}>
      <span className={[styles.hint, styles.own].join(' ')} title={names.join(', ')}>
        {own.length === 1 ? ts.ownOne({ name: names[0] ?? '' }) : ts.ownMany({ count: own.length })}
      </span>
      {marked ? (
        <span className={styles.hint} role="status">
          {ts.pending}
        </span>
      ) : (
        <Button size="small" variant="ghost" disabled={disabled} onClick={onMake}>
          {ts.make}
        </Button>
      )}
    </div>
  );
}

/** Memory, window size, fullscreen, the console at the game's start,
 * compatibility mode and, on a phone, the game's resolution shared by every
 * installation that has not changed them ("Shared for installations"). Saved with the section's bar,
 * which sends only what was changed; Rust validates the values. */
export function DefaultsForm({
  settings,
  memory,
  instances = NO_INSTANCES,
}: {
  settings: SettingsView;
  memory: MemoryLimits;
  instances?: InstanceSummary[];
}) {
  const policy = memory.policy;
  const bounds = memory.resolution;
  const memoryId = useId();
  const factory = useSettingsDefaults();
  const draft = useDraft<DefaultsDraft>({
    heap: String(settings.defaultMaxHeapMib ?? policy?.recommendedHeapMib ?? ''),
    width: String(settings.defaultResolution.width),
    height: String(settings.defaultResolution.height),
    fullscreen: settings.defaultFullscreen,
    openConsole: settings.defaultOpenConsole,
    compat: settings.defaultCompat === true,
    phoneResolution: settings.defaultPhoneResolution ?? 'auto',
    // Recommended per kind of installation, or one fixed amount.
    fixed: settings.defaultMaxHeapMib !== null,
    // "Make shared", waiting for Save.
    makeMemory: false,
    makeResolution: false,
    makeFullscreen: false,
    makeConsole: false,
    makeCompat: false,
    makePhoneResolution: false,
  });
  const { heap, width, height, fullscreen, openConsole, compat, phoneResolution, fixed } =
    draft.values;
  // The game's resolution: on a phone, in place of nothing a phone uses.
  const phone = onPhone() && settings.defaultPhoneResolution !== undefined;
  const autoPercent = memory.phoneResolutionAuto;
  const framePercent = percentOf(phoneResolution, autoPercent);
  const screen = phone ? phoneScreen() : null;
  const frame = screen === null ? null : frameSize(screen, framePercent);
  const frameId = useId();
  const frameHintId = useId();
  // Compatibility mode: only where this computer can take it.
  const compatOffered = settings.defaultCompat !== null && settings.defaultCompat !== undefined;
  // Installations with their own values, against the shared ones saved now.
  const shared = sharedValues(settings, policy);
  const own = (setting: SharedSetting) => ownIn(instances, setting, shared);
  const [busy, setBusy] = useState(0);
  // Every value sent is an argument: useCommand keeps a request ID only for
  // a retry with the same ones.
  const save = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const make = useCommand((requestId: string, setting: SharedSetting) =>
    ipc.makeInstancesShared(setting, requestId),
  );
  const pending = save.pending || make.pending;
  const disabled = !settings.writable;
  // A fixed memory that is not a whole number on this computer's scale is refused here:
  // the core would read it as "no change" (ui-2-10).
  const [refused, setRefused] = useState<string | null>(null);

  const store = async (): Promise<boolean> => {
    if (!draft.dirty) return true;
    if (pending || disabled) return false;
    setBusy(0);
    const sent = { ...draft.values };
    const changed = draft.changed;
    const patch: SettingsPatch = {};
    const heap = toInt(sent.heap);
    if (sent.fixed && (changed('fixed') || changed('heap'))) {
      const outside = policy !== null && (heap < policy.minHeapMib || heap > policy.maxHeapMib);
      if (!Number.isFinite(heap) || outside) {
        setRefused(
          policy !== null
            ? d.memoryOutside({ min: policy.minHeapMib, max: policy.maxHeapMib })
            : d.memoryWhole,
        );
        return false;
      }
    }
    setRefused(null);
    if (changed('fixed') || (sent.fixed && changed('heap')))
      patch.defaultMaxHeapMib = sent.fixed ? heap : 0;
    if (changed('width') || changed('height'))
      patch.defaultResolution = { width: toInt(sent.width), height: toInt(sent.height) };
    if (changed('fullscreen')) patch.defaultFullscreen = sent.fullscreen;
    if (changed('openConsole')) patch.defaultOpenConsole = sent.openConsole;
    if (compatOffered && changed('compat')) patch.defaultCompat = sent.compat;
    if (phone && changed('phoneResolution')) patch.defaultPhoneResolution = sent.phoneResolution;
    if (Object.keys(patch).length > 0) {
      if ((await save.run(patch)) === undefined) return false;
      const { heap, width, height, fullscreen, openConsole, compat, phoneResolution, fixed } = sent;
      draft.settle({
        heap,
        width,
        height,
        fullscreen,
        openConsole,
        compat,
        phoneResolution,
        fixed,
      });
    }
    // Then the installations take the shared values just saved.
    let left = 0;
    for (const setting of [
      'memory',
      'resolution',
      'fullscreen',
      'console',
      'compat',
      'phoneResolution',
    ] as const) {
      if (!sent[MAKE[setting]]) continue;
      const done = await make.run(setting);
      if (done === undefined) return false;
      left += done.busy;
      draft.settle({ [MAKE[setting]]: true });
    }
    setBusy(left);
    return true;
  };
  const part = useSavePart(
    { dirty: draft.dirty, pending, error: refused ?? save.error ?? make.error },
    {
      save: store,
      discard: () => {
        setRefused(null);
        draft.discard();
        save.reset();
        make.reset();
      },
    },
  );
  // Saving keeps the fields as they are (a disabled control drops the focus), but they
  // do not change until it is done.
  const edit = (patch: Partial<typeof draft.values>) => {
    if (!pending) draft.set(patch);
  };
  const ownValues = (setting: SharedSetting) => (
    <OwnValues
      own={own(setting)}
      marked={draft.values[MAKE[setting]]}
      disabled={disabled}
      onMake={() => {
        edit({ [MAKE[setting]]: true });
      }}
    />
  );
  const factoryWidth = factory === null ? null : String(factory.defaultResolution.width);
  const factoryHeight = factory === null ? null : String(factory.defaultResolution.height);

  return (
    <Panel>
      <form
        className={forms.form}
        aria-label={t.defaultsTitle}
        onSubmit={(event) => {
          event.preventDefault();
          part.submit();
        }}
      >
        <fieldset className={forms.choices} disabled={disabled} aria-labelledby={memoryId}>
          <GroupHead
            id={memoryId}
            label={d.memory}
            reset={
              factory !== null &&
              factory.defaultMaxHeapMib === null &&
              fixed && (
                <ResetButton
                  value={strings.memory.perKind}
                  pending={pending}
                  onReset={() => {
                    draft.drop('heap');
                    edit({ fixed: false });
                  }}
                />
              )
            }
          />
          <Choice
            type="radio"
            name="default-memory"
            checked={!fixed}
            title={strings.memory.perKind}
            tip={strings.memory.perKindHint}
            onChange={() => {
              edit({ fixed: false });
            }}
          />
          <Choice
            type="radio"
            name="default-memory"
            checked={fixed}
            title={strings.memory.fixed}
            onChange={() => {
              edit({ fixed: true });
            }}
          />
        </fieldset>
        {fixed && (
          <Field
            label={d.memory}
            hint={
              policy
                ? d.memoryHint({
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
                step={256}
                value={heap}
                disabled={disabled}
                readOnly={pending}
                onChange={(event) => {
                  edit({ heap: event.target.value });
                }}
              />
            )}
          </Field>
        )}
        {ownValues('memory')}
        {/* A phone's game fills the screen: no window, fullscreen or console there. */}
        {!onPhone() && (
          <>
            <div className={styles.row}>
              <Field
                label={d.width}
                reset={
                  factoryWidth !== null &&
                  width !== factoryWidth && (
                    <ResetButton
                      value={factoryWidth}
                      disabled={disabled}
                      pending={pending}
                      onReset={() => {
                        edit({ width: factoryWidth });
                      }}
                    />
                  )
                }
              >
                {(props) => (
                  <input
                    {...props}
                    className={[forms.input, styles.narrow].join(' ')}
                    type="number"
                    inputMode="numeric"
                    min={bounds.minWidth}
                    max={bounds.maxWidth}
                    value={width}
                    disabled={disabled}
                    readOnly={pending}
                    onChange={(event) => {
                      edit({ width: event.target.value });
                    }}
                  />
                )}
              </Field>
              <Field
                label={d.height}
                reset={
                  factoryHeight !== null &&
                  height !== factoryHeight && (
                    <ResetButton
                      value={factoryHeight}
                      disabled={disabled}
                      pending={pending}
                      onReset={() => {
                        edit({ height: factoryHeight });
                      }}
                    />
                  )
                }
              >
                {(props) => (
                  <input
                    {...props}
                    className={[forms.input, styles.narrow].join(' ')}
                    type="number"
                    inputMode="numeric"
                    min={bounds.minHeight}
                    max={bounds.maxHeight}
                    value={height}
                    disabled={disabled}
                    readOnly={pending}
                    onChange={(event) => {
                      edit({ height: event.target.value });
                    }}
                  />
                )}
              </Field>
            </div>
            {ownValues('resolution')}
            <label className={forms.choice}>
              <input
                type="checkbox"
                checked={fullscreen}
                disabled={disabled}
                onChange={(event) => {
                  edit({ fullscreen: event.target.checked });
                }}
              />
              {d.fullscreen}
            </label>
            {ownValues('fullscreen')}
            <label className={forms.choice}>
              <input
                type="checkbox"
                checked={openConsole}
                disabled={disabled}
                onChange={(event) => {
                  edit({ openConsole: event.target.checked });
                }}
              />
              {d.openConsole}
            </label>
            {ownValues('console')}
          </>
        )}
        {compatOffered && (
          <>
            <Choice
              type="checkbox"
              title={ti.compat}
              tip={ti.compatHint}
              checked={compat}
              disabled={disabled}
              onChange={(event) => {
                edit({ compat: event.target.checked });
              }}
            />
            {ownValues('compat')}
          </>
        )}
        {phone && (
          <fieldset className={forms.choices} disabled={disabled} aria-labelledby={frameId}>
            <GroupHead
              id={frameId}
              label={`${ti.phoneResolution} · ${ti.phoneResolutionPercent({ percent: framePercent })}`}
            />
            <Switch
              label={ti.phoneResolutionAuto}
              hint={ti.phoneResolutionAutoHint}
              checked={phoneResolution === 'auto'}
              disabled={disabled}
              pending={pending}
              onChange={(on) => {
                // Turned off: the scale starts from what it chose.
                edit({ phoneResolution: on ? 'auto' : autoPercent });
              }}
            />
            <ResolutionSlider
              id={`${frameId}-scale`}
              value={framePercent}
              advice={autoPercent}
              disabled={disabled || phoneResolution === 'auto'}
              describedBy={frameHintId}
              onChange={(percent) => {
                edit({ phoneResolution: percent });
              }}
            />
            <div id={frameHintId}>
              {frame !== null && screen !== null && (
                <p className={styles.hint}>
                  <bdi>
                    {ti.phoneResolutionPixels({
                      width: frame.width,
                      height: frame.height,
                      screenWidth: screen.width,
                      screenHeight: screen.height,
                    })}
                  </bdi>
                </p>
              )}
              <p className={styles.hint}>{ti.phoneResolutionHint}</p>
            </div>
            {ownValues('phoneResolution')}
          </fieldset>
        )}
        {busy > 0 && <Notice tone="warning">{ts.busy({ count: busy })}</Notice>}
        {/* Enter in a field saves the section, as the bar's Save does. */}
        <button type="submit" hidden />
      </form>
    </Panel>
  );
}

/** Minecraft's accessibility screen on an installation's first start: skipped
 * only when the system says no screen reader is on. */
export function FirstStartSettings({ settings }: { settings: SettingsView }) {
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  return (
    <Panel>
      <Switch
        label={t.skipAccessibility}
        hint={t.skipAccessibilityHint}
        checked={settings.skipAccessibilityScreen}
        disabled={!settings.writable}
        pending={update.pending}
        onChange={(on) => void update.run({ skipAccessibilityScreen: on })}
      />
      {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
    </Panel>
  );
}
