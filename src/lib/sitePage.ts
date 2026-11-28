// A page of the site in the interface's language when the site has it, as the site links
// it (site/src/paths.ts): the source language at the root (`https://fenek.to/mods/`), the other site
// languages under their lowercase tag (`https://fenek.to/<tag>/mods/`, `https://fenek.to/pt-br/mods/`),
// every address ending with a slash. Built-in languages come from shared/site-languages.json;
// languages added after the launcher was built arrive from signed help-pages.
import siteLanguages from '../../shared/site-languages.json';
import { ipc } from './ipc';

const SITE_LANG_RE = /^[a-z]{2,3}(?:-[a-z0-9]{2,4})?$/;
const BUILT_IN_SITE_LANGS: readonly string[] = siteLanguages.languages.map((lang) =>
  lang.toLowerCase(),
);
const MUTABLE_SITE_LANG_PATHS = new Set<string>(BUILT_IN_SITE_LANGS);
let addedLanguages: Promise<void> | null = null;

/** All site language URL segments in lower case (built-in plus server-added via). */
export const SITE_LANG_PATHS: ReadonlySet<string> = MUTABLE_SITE_LANG_PATHS;

/** Asks the core once for site languages beyond the built-in list. */
export function loadAddedSiteLanguages(): Promise<void> {
  addedLanguages ??= ipc
    .siteLanguages()
    .then((languages) => {
      for (const lang of languages) {
        if (typeof lang !== 'string') continue;
        const normalized = lang.trim().toLowerCase();
        if (SITE_LANG_RE.test(normalized)) MUTABLE_SITE_LANG_PATHS.add(normalized);
      }
    })
    .catch(() => undefined);
  return addedLanguages;
}

/** Forgets languages asked for, for tests. */
export function resetSiteLanguagesForTests(): void {
  addedLanguages = null;
  MUTABLE_SITE_LANG_PATHS.clear();
  for (const lang of BUILT_IN_SITE_LANGS) MUTABLE_SITE_LANG_PATHS.add(lang);
}

/** The page at `rest` (its path without slashes at the ends, empty for the home page)
 * in `language`, a language tag such as `pt-BR`; the source language for one the site lacks. */
export function sitePageUrl(language: string, rest: string): string {
  const tag = language.trim().toLowerCase().replace(/_/g, '-');
  const primary = tag.split('-')[0] ?? '';
  const lang = SITE_LANG_PATHS.has(tag) ? tag : SITE_LANG_PATHS.has(primary) ? primary : 'en';
  const head = lang === 'en' ? '' : `/${lang}`;
  return rest === '' ? `https://fenek.to${head}/` : `https://fenek.to${head}/${rest}/`;
}
