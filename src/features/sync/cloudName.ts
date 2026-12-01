import type { SyncCloudProvider } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { strings } from '../../lib/strings';

/** The cloud's own name, the same in every language but Google Drive's. */
export function cloudName(provider: SyncCloudProvider): string {
  return provider === 'google' ? strings.sync.pickGoogle : 'OneDrive';
}

/** A size that never breaks between its number and its unit ("296.3 MiB"). */
export function unbroken(bytes: number): string {
  return formatBytes(bytes).replace(/ /g, '\u00a0');
}

/** "19.0 MiB/s", kept on one line. */
export function speedText(rate: number): string {
  return strings.install.speed({ rate: unbroken(rate) }).replace(/\//g, '/\u2060');
}
