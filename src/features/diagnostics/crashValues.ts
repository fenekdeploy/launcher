// The details a cause's words are formatted with, shared with the site's help
// pages (site/src/help/launcherCrash.ts), which show the same words.

export type CrashValues = Record<string, string | number>;
/** Details a message may name; an absent one reads "none", which messages select on. */
const KEYS = [
  'option',
  'memory',
  'suggested',
  'required',
  'found',
  'mod',
  'modId',
  'dependency',
  'dependencyId',
  'count',
  'files',
  'file',
  'loader',
  'place',
  'area',
  'error',
  'api',
  'options',
  'module',
  'vendor',
  'program',
  'signal',
  'library',
  'description',
  'exception',
  'entity',
  'block',
  'position',
  'seconds',
  'exitCode',
  'have',
  'need',
] as const;

/** Details formatted as numbers (MiB amounts and counts). */
const NUMBERS = new Set(['memory', 'suggested', 'count']);

/** A cause's details as message values: every known name present, absent ones "none". */
export function crashValues(details: Record<string, string>): CrashValues {
  const result: CrashValues = {};
  for (const key of KEYS) result[key] = 'none';
  result.count = 1;
  for (const [key, value] of Object.entries(details)) {
    const number = Number(value);
    result[key] = NUMBERS.has(key) && Number.isFinite(number) ? number : value;
  }
  return result;
}
