import type { UpdateView } from '../../lib/contracts';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { spaceText } from './updateSpace';

const t = strings.updates.settings.phases;

/** Where the update stands, as a sentence; null when there is nothing to say. */
export function phaseText(update: UpdateView): string | null {
  const version = update.version;
  if (update.space !== null) return spaceText(update.space);
  if (update.phase === 'failed') return t.failed;
  if (update.phase === 'idle' || version === null) return null;
  switch (update.phase) {
    case 'available':
    case 'notice':
      return t.available({ version });
    case 'downloading':
      return t.downloading({ version });
    case 'ready':
      // A phone installs on a press, never when the launcher closes.
      if (onPhone()) return t.readyPhone({ version });
      return update.restartOnly ? t.readyRestart({ version }) : t.ready({ version });
  }
}

/** A phone's sheet: the update while it is offered, downloads or is ready. */
export function inSheet(update: UpdateView): boolean {
  return (
    onPhone() &&
    (update.space !== null ||
      update.phase === 'available' ||
      update.phase === 'downloading' ||
      update.phase === 'ready')
  );
}
