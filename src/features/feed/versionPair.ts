/** Words a file's version carries for its loader, which the card's line names already. */
const LOADERS = new Set(['fabric', 'quilt', 'forge', 'neoforge']);
/** A game version among a file's version parts: `1.21.1`, `mc1.21.1`, `1.21.x`. */
const GAME = /^(?:mc|minecraft)?1\.\d{1,2}(?:\.(?:\d{1,2}|x))?$/i;

/**
 * A file's own version without the game's and the loader's: `0.116.18+1.21.1` is
 * `0.116.18`, `mc1.21.1-0.8.15-fabric` is `0.8.15`. Only the installation's own game
 * version goes, or one written with `mc`; empty when nothing else is left.
 */
function own(number: string, game: string): string {
  // Each part with the mark before it: "+1.21.1", "-fabric".
  const parts = number.trim().match(/[-+_ ]*[^-+_ ]+/g) ?? [];
  const kept = parts.filter((part) => {
    const word = part.replace(/^[-+_ ]+/, '').replace(/^[[(]|[\])]$/g, '');
    if (LOADERS.has(word.toLowerCase())) return false;
    if (word === game) return false;
    return !(GAME.test(word) && /^m/i.test(word));
  });
  return kept.join('').replace(/^[-+_ ]+/, '');
}

/**
 * Both versions of an update as the card shows them, short when that still tells them
 * apart; as the files write them otherwise.
 */
export function versionPair(from: string, to: string, game: string): { from: string; to: string } {
  const short = { from: own(from, game), to: own(to, game) };
  if (short.to === '' || (from !== '' && (short.from === '' || short.from === short.to)))
    return { from, to };
  return short;
}
