// Installation settings that follow "Shared for installations". The core decides
// (src-tauri/src/state/shared.rs); the forms only show which values are the shared
// ones, with the same rule: a value equal to the shared one is shared.
import { heapLabel } from '../features/instances/settings/heapLabel';
import type {
  InstanceSummary,
  MemoryPolicy,
  PhoneResolution,
  SettingsView,
  SharedSetting,
  SharedSettings,
} from './contracts';
import { strings } from './strings';

export type SharedDefaults = Pick<
  SettingsView,
  | 'defaultMaxHeapMib'
  | 'defaultResolution'
  | 'defaultFullscreen'
  | 'defaultOpenConsole'
  | 'defaultCompat'
  | 'defaultPhoneResolution'
>;

/** The shared values as an installation keeps them. */
export interface SharedValues {
  /** The memory is chosen before each launch. */
  auto: boolean;
  /** The shared amount within this computer's bounds; null while it is chosen. */
  heap: number | null;
  width: number;
  height: number;
  fullscreen: boolean;
  openConsole: boolean;
  /** Compatibility mode: off where the computer cannot take it. */
  compat: boolean;
  /** The game's resolution on a phone; "auto" from a core before it. */
  phoneResolution: PhoneResolution;
}

/** An installation's memory and window as a form holds them. */
export interface SharedFields {
  memoryAuto: boolean;
  heap: string;
  width: string;
  height: string;
  fullscreen: boolean;
  openConsole: boolean;
  /** Left out by a form without compatibility mode: off. */
  compat?: boolean;
  /** Left out by a form without the phone's resolution: "auto". */
  phoneResolution?: PhoneResolution;
}

export function sharedValues(defaults: SharedDefaults, policy: MemoryPolicy | null): SharedValues {
  const fixed = defaults.defaultMaxHeapMib;
  return {
    auto: fixed === null,
    heap:
      fixed === null
        ? null
        : policy === null
          ? fixed
          : Math.min(Math.max(fixed, policy.minHeapMib), policy.maxHeapMib),
    width: defaults.defaultResolution.width,
    height: defaults.defaultResolution.height,
    fullscreen: defaults.defaultFullscreen,
    openConsole: defaults.defaultOpenConsole,
    compat: defaults.defaultCompat === true,
    phoneResolution: defaults.defaultPhoneResolution ?? 'auto',
  };
}

/** Which of the fields hold the shared values. */
export function sharingOf(fields: SharedFields, shared: SharedValues): SharedSettings {
  return {
    memory: shared.auto
      ? fields.memoryAuto
      : !fields.memoryAuto && Number(fields.heap) === shared.heap,
    resolution: Number(fields.width) === shared.width && Number(fields.height) === shared.height,
    fullscreen: fields.fullscreen === shared.fullscreen,
    console: fields.openConsole === shared.openConsole,
    compat: (fields.compat ?? false) === shared.compat,
    phoneResolution: (fields.phoneResolution ?? 'auto') === shared.phoneResolution,
  };
}

/** What the installation shares, from the core, or from its values for a core before it. */
export function sharingOfInstance(instance: InstanceSummary, shared: SharedValues): SharedSettings {
  return (
    instance.shared ??
    sharingOf(
      {
        memoryAuto: instance.memoryAuto,
        heap: String(instance.maxHeapMib),
        width: String(instance.resolution.width),
        height: String(instance.resolution.height),
        fullscreen: instance.fullscreen,
        openConsole: instance.openConsole,
        compat: instance.compat?.on === true,
        phoneResolution: instance.phoneResolution,
      },
      shared,
    )
  );
}

/** The fields' memory set back to the shared one. */
export function sharedMemoryFields(
  shared: SharedValues,
): Pick<SharedFields, 'memoryAuto'> & Partial<Pick<SharedFields, 'heap'>> {
  return shared.heap === null
    ? { memoryAuto: true }
    : { memoryAuto: false, heap: String(shared.heap) };
}

/** "shared, automatic" / "shared, 6 GiB": what "Reset" puts back. */
export function sharedMemoryText(shared: SharedValues): string {
  return strings.sharedSettings.value({
    value: shared.heap === null ? strings.unsaved.auto : heapLabel(shared.heap),
  });
}

/** "shared, 1280×720". */
export function sharedWindowText(shared: SharedValues): string {
  return strings.sharedSettings.value({
    value: `${String(shared.width)}×${String(shared.height)}`,
  });
}

/** "shared, automatic" / "shared, 60%": the phone's resolution "Reset" puts back. */
export function sharedPhoneResolutionText(shared: SharedValues): string {
  return strings.sharedSettings.value({
    value:
      shared.phoneResolution === 'auto'
        ? strings.unsaved.auto
        : strings.instanceSettings.phoneResolutionPercent({ percent: shared.phoneResolution }),
  });
}

/** The installations that keep their own value of `setting`. */
export function ownIn(
  instances: readonly InstanceSummary[],
  setting: SharedSetting,
  shared: SharedValues,
): InstanceSummary[] {
  // A core before says nothing of the mode: nobody's own then.
  return instances.filter((instance) => sharingOfInstance(instance, shared)[setting] === false);
}
