import type { ModsCollection } from '../../lib/contracts';
import { language, listOf, strings } from '../../lib/strings';

/** The collections read this run, by kind, version and loader. */
export const collectionsRead = new Map<string, ModsCollection[]>();
export const collectionsReadAt = new Map<string, number>();
export const categoryCountsRead = new Map<string, { counts: Map<string, number>; at: number }>();
const FRESH_MS = 5 * 60 * 1000;

/** Whether what was read at `at` need not be asked again; a later time (the clock went back) is not fresh. */
export function readLately(at: number | undefined): boolean {
  if (at === undefined) return false;
  const age = Date.now() - at;
  return age >= 0 && age < FRESH_MS;
}

/** Forgets the collections and category counts read this run (tests start afresh). */
export function forgetCollections() {
  collectionsRead.clear();
  collectionsReadAt.clear();
  categoryCountsRead.clear();
}

const PRESETS = ['popular-week', 'new', 'players-packs', 'by-players'] as const;
type Preset = (typeof PRESETS)[number];
const isPreset = (id: string): id is Preset => (PRESETS as readonly string[]).includes(id);

/** A text of the owner's in the interface language, else in the source language, else any. */
export function textOf(texts: Partial<Record<string, string>> | null | undefined): string | null {
  if (texts === null || typeof texts !== 'object') return null;
  const tag = language();
  const found = [
    texts[tag],
    texts[tag.split('-')[0] ?? tag],
    texts.en,
    ...Object.values(texts),
  ].find((text): text is string => typeof text === 'string' && text.trim() !== '');
  return found ?? null;
}

/** A collection's name as the player reads it. */
export function collectionTitle(collection: ModsCollection): string {
  const t = strings.mods.catalog;
  if (collection.preset && isPreset(collection.id)) return t.presets[collection.id];
  return textOf(collection.titles) ?? collection.id;
}

/**
 * A line on what a collection holds; `own` when the owner wrote it, so it takes the
 * direction of its own words rather than the interface's.
 */
export function collectionNote(collection: ModsCollection): { text: string; own: boolean } {
  const t = strings.mods.catalog;
  const owners = collection.preset ? null : textOf(collection.notes);
  if (owners !== null) return { text: owners, own: true };
  const text = (value: string) => ({ text: value, own: false });
  if (collection.preset && isPreset(collection.id)) {
    const notes = t.presetNotes;
    if (collection.id === 'new') return text(notes.new({ days: collection.query.since ?? 30 }));
    return text(notes[collection.id]);
  }
  const names = collection.names.filter((name) => typeof name === 'string' && name !== '');
  if (names.length === 0) return text(strings.mods.results({ count: collection.count }));
  const more = collection.count - names.length;
  // Only the projects' names: their own words.
  if (more <= 0) return { text: names.join(', '), own: true };
  return text(t.andMore({ names: listOf(names), count: more }));
}
