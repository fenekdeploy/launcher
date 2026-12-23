import type { ConsoleSaid } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { isolate, strings } from '../../lib/strings';
import { crashTitle } from '../diagnostics/crashText';
import { formatDuration } from '../instances/lastRunLine';

const t = strings.console.said;
const MIB = 1024 * 1024;

/** A launcher's entry in the player's language; the text itself never changes. */
export function saidText(said: ConsoleSaid): string {
  switch (said.what) {
    case 'starting':
      return t.starting({
        name: isolate(said.name),
        mods: said.mods,
        memory: isolate(formatBytes(said.heapMib * MIB)),
      });
    case 'arguments':
      return t.arguments;
    case 'crash':
      return t.crash({ title: crashTitle(said.kind, said.details) });
    case 'ended': {
      if (said.state === 'cancelled') return t.cancelled;
      const duration = formatDuration(said.ms ?? 0);
      if (said.state === 'failed') return t.failed({ duration });
      return said.state === 'stopped' ? t.stopped({ duration }) : t.exited({ duration });
    }
    case 'created':
      return t.created({ name: isolate(said.name) });
    case 'phase':
      return strings.downloads.state({ kind: said.kind, phase: said.phase });
    case 'finished': {
      const name = isolate(said.name);
      if (said.outcome === 'cancelled') return t.called({ kind: said.kind, name });
      if (said.outcome !== 'succeeded') return t.notDone({ kind: said.kind, name });
      return t.done({
        kind: said.kind,
        name,
        files: said.files,
        bytes: isolate(formatBytes(said.bytes)),
      });
    }
  }
}
