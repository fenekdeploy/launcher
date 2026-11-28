// A catalog project shared with friends: a chat message with the
// project's kind and slug as the site writes them in its page address, and a link to
// that page. The card in the chat reads the project from the catalog by the slug, never
// from the message's text.
//
//   📦 mod sodium
import type { ModsKind, SiteLink } from './contracts';
import { sitePageUrl } from './sitePage';

const PREFIX = '📦 ';

/** A catalog slug as the site writes it (site/src/catalog.ts `SLUG`). */
const SLUG = /^[a-z0-9][a-z0-9_-]{0,63}$/;

/** The site's address part for each kind (site/src/catalog.ts `KIND_PATH`). */
export const PATH_OF_KIND: Readonly<Record<ModsKind, string>> = {
  mod: 'mod',
  modpack: 'modpack',
  resourcepack: 'resourcepack',
  shader: 'shader',
  datapack: 'datapack',
  world: 'map',
};

const KIND_OF_PATH = new Map(
  (Object.entries(PATH_OF_KIND) as [ModsKind, string][]).map(([kind, path]) => [path, kind]),
);

export function projectShareBody(project: SiteLink): string {
  return `${PREFIX}${PATH_OF_KIND[project.kind]} ${project.slug}`;
}

/** The project a message shares, or null when the message is something else. */
export function parseProjectShare(body: string): SiteLink | null {
  if (!body.startsWith(PREFIX)) return null;
  const parts = body.slice(PREFIX.length).split(' ');
  if (parts.length !== 2) return null;
  const [path = '', slug = ''] = parts;
  const kind = KIND_OF_PATH.get(path);
  return kind !== undefined && SLUG.test(slug) ? { kind, slug } : null;
}

/** The project's page on the site, in the launcher's language when the site has it. */
export function projectPageUrl(project: SiteLink, language: string): string {
  return sitePageUrl(language, `${PATH_OF_KIND[project.kind]}/${project.slug}`);
}
