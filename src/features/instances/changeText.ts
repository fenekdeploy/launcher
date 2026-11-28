import type { RunChange } from '../../lib/contracts';
import { formatBytes, gameVersionName } from '../../lib/format';
import { isolate, strings } from '../../lib/strings';

const t = strings.crash.changes;

const switchNames: Record<string, string> = t.switches;

/** A memory change's value: MiB as the core keeps them. */
export function memory(mib: string | undefined): string {
  const n = Number(mib);
  return Number.isFinite(n) && n > 0 ? formatBytes(n * 1024 * 1024) : '';
}

/** What the player reads in one row. */
export function changeText(change: RunChange): string {
  // Names and versions are isolated, so a left-to-right name reads right in a right-to-left one.
  const name = isolate(change.name ?? '');
  const from = change.from ?? '';
  const to = change.to ?? '';
  const value = (v: string) => (v === '' ? '—' : isolate(v));
  switch (change.kind) {
    case 'modAdded':
      return t.rows.modAdded({ name, to: to === '' ? 'none' : isolate(to) });
    case 'memory':
      return t.rows.memory({ from: value(memory(from)), to: value(memory(to)) });
    case 'switch':
      return t.rows.switch({
        name: switchNames[change.name ?? ''] ?? name,
        from: from === '' ? t.off : isolate(from),
        to: to === '' ? t.off : isolate(to),
      });
    case 'game':
      return t.rows.game({
        from: value(gameVersionName(from)),
        to: value(gameVersionName(to)),
      });
    case 'loader':
    case 'liteloader':
    case 'java':
      return t.rows[change.kind]({ from: value(from), to: value(to) });
    case 'modUpdated':
    case 'launcher':
      return t.rows[change.kind]({ name, from: value(from), to: value(to) });
    case 'jvmArgs':
    case 'gameArgs':
      return t.rows[change.kind];
    default:
      return t.rows[change.kind]({ name });
  }
}
