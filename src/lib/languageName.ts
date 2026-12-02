import { LANGUAGES, language, type LanguageInfo } from './strings';

const BY_TAG = new Map<string, LanguageInfo>(LANGUAGES.map((item) => [item.tag, item]));

/** The native name of a launcher catalog language tag, falling back to the tag itself. */
export function languageName(tag: string): string {
  return BY_TAG.get(tag)?.name ?? tag;
}

/** The catalog metadata of a language tag, if it belongs to the launcher catalog. */
export function languageInfo(tag: string): LanguageInfo | undefined {
  return BY_TAG.get(tag);
}

/** All catalog languages with the current interface language placed first. */
export function orderedLanguages(): LanguageInfo[] {
  const current = language();
  const active = BY_TAG.get(current);
  if (active === undefined) return [...LANGUAGES];
  return [active, ...LANGUAGES.filter((item) => item.tag !== current)];
}

/** Localized display name of a tag in the current UI language, or null when identical to own name. */
export function localizedLanguageName(
  display: Intl.DisplayNames | null,
  tag: string,
  own: string,
): string | null {
  if (display === null) return null;
  try {
    const name = display.of(tag);
    return name !== undefined && name.toLowerCase() !== own.toLowerCase() ? name : null;
  } catch {
    return null;
  }
}
