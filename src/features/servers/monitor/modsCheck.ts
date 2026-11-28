import type { ServerMod } from '../../../lib/contracts';

/** IDs a Forge or NeoForge server lists for the game and the loader, not for a mod. */
const LOADER_IDS = new Set([
  'minecraft',
  'mcp',
  'fml',
  'forge',
  'neoforge',
  'javafml',
  'lowcodefml',
]);

/**
 * The server's mods a build lacks (stage 5): mods a player needs too (the
 * server gives a version), by their IDs, in the server's order. A mod the server
 * needs alone is not missed.
 */
export function missingMods(server: readonly ServerMod[], build: readonly string[]): string[] {
  const has = new Set(build);
  return server
    .filter((mod) => mod.version !== '' && !LOADER_IDS.has(mod.id) && !has.has(mod.id))
    .map((mod) => mod.id);
}
