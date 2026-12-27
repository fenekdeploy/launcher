// What a remix is based on, read with care: kept apart from the wardrobe so the
// editor's drafts (also on the site) can read it without the wardrobe's strings.
import type { BasedOn } from '../../lib/contracts';

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const isPlain = (value: unknown): value is string =>
  typeof value === 'string' &&
  value.trim() !== '' &&
  Array.from(value).length <= 80 &&
  // eslint-disable-next-line no-control-regex
  !/[\u0000-\u001f\u007f-\u009f\u061c\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]/.test(value);

/** What a remix is based on (stage 4), as the core passes it on: a catalog ID,
 * plain texts, a licence's short name. None (undefined) reads as null. */
export function basedOnOf(value: unknown): BasedOn | null | undefined {
  if (value === null || value === undefined) return null;
  if (!isRecord(value)) return undefined;
  const { id, title, author, credit, license } = value;
  const textOrNull = (v: unknown): v is string | null | undefined =>
    v === null || v === undefined || isPlain(v);
  if (
    typeof id !== 'string' ||
    !/^[0-9a-f]{12}$/.test(id) ||
    !isPlain(title) ||
    !textOrNull(author) ||
    !textOrNull(credit) ||
    !(
      license === null ||
      license === undefined ||
      (typeof license === 'string' && /^[A-Za-z0-9.-]{1,24}$/.test(license))
    )
  ) {
    return undefined;
  }
  return {
    id,
    title,
    author: author ?? null,
    credit: credit ?? null,
    license: license ?? null,
  };
}
