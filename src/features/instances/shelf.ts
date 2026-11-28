// Groups and labels of installations. Pure functions: the list, the pickers and
// the settings share them. The core cleans and bounds the text; this only arranges it.
import type { InstanceLabel, InstanceSummary, LabelColor } from '../../lib/contracts';

/** The longest group name the core takes (src-tauri/src/shelf.rs). */
export const GROUP_MAX_LENGTH = 40;
/** The longest label name. */
export const LABEL_MAX_LENGTH = 24;
/** How many labels the player keeps. */
export const MAX_LABELS = 32;
/** How many labels one installation carries. */
export const MAX_PER_INSTANCE = 3;

export const LABEL_COLORS: readonly LabelColor[] = [
  'green',
  'blue',
  'yellow',
  'red',
  'grey',
  'violet',
];

/** Names compared as the player reads them, as the core does. */
export function sameName(a: string, b: string): boolean {
  return a.toLowerCase() === b.toLowerCase();
}

/** The labels an installation carries, in its order; ids no longer kept are left out. */
export function labelsOf(
  instance: Pick<InstanceSummary, 'labels'>,
  known: readonly InstanceLabel[],
): InstanceLabel[] {
  return instance.labels.flatMap((id) => known.filter((label) => label.id === id));
}

/** Every group in use, each once, in the order of the collator. */
export function groupsOf(
  instances: readonly Pick<InstanceSummary, 'group'>[],
  compare: (a: string, b: string) => number,
): string[] {
  const out: string[] = [];
  for (const { group } of instances) {
    if (group !== '' && !out.some((g) => sameName(g, group))) out.push(group);
  }
  return out.sort(compare);
}

/** One section of the list: a group, or the installations without one (`group` ''). */
export interface Section<T> {
  group: string;
  items: T[];
}

/**
 * The installations cut into sections by group, each in the order given, groups by
 * name and the ones without a group last. One section of '' when nobody has a group:
 * the list then looks as it did before groups.
 */
export function sections<T extends Pick<InstanceSummary, 'group'>>(
  ordered: readonly T[],
  compare: (a: string, b: string) => number,
): Section<T>[] {
  const groups = groupsOf(ordered, compare);
  const out: Section<T>[] = groups.map((group) => ({
    group,
    items: ordered.filter((i) => i.group !== '' && sameName(i.group, group)),
  }));
  const loose = ordered.filter((i) => i.group === '');
  if (loose.length > 0 || out.length === 0) out.push({ group: '', items: loose });
  return out;
}

/** Whether a group is folded in the settings. */
export function isCollapsed(collapsed: readonly string[], group: string): boolean {
  return collapsed.some((g) => (group === '' ? g === '' : g !== '' && sameName(g, group)));
}

/** The installations that carry the label; all of them when none is chosen. */
export function withLabel<T extends Pick<InstanceSummary, 'labels'>>(
  instances: readonly T[],
  label: string | null,
): T[] {
  return label === null ? [...instances] : instances.filter((i) => i.labels.includes(label));
}

/** The record without one key, as a new object. */
export function without<T>(record: Record<string, T>, key: string): Record<string, T> {
  return Object.fromEntries(Object.entries(record).filter(([k]) => k !== key));
}
