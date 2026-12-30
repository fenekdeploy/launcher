import { ipc } from '../../lib/ipc';

/**
 * A mod by its jar: the name before its version and loader, as `BelowLand` of
 * `BelowLand-1.20.1-2.3.jar`; the whole name when nothing else is left of it.
 */
export function modOfJar(jar: string): string {
  const name = jar.replace(/\.jar$/i, '');
  const own = name.replace(
    /[-_+ .[(]+(?:(?:mc|v)?\d|(?:fabric|forge|neoforge|quilt)(?=$|[-_+ .\])])).*$/i,
    '',
  );
  return own === '' ? name : own;
}

/** Shows the folder where the installation keeps its mods. */
export function showMods(instanceId: string): void {
  void ipc.openInstanceFolder(instanceId, undefined, 'mods').catch(() => undefined);
}
