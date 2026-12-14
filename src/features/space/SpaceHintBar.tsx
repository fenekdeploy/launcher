// The home screen's word on a nearly full disk: on a computer with a much
// roomier disk, "Move to D:" opens "Not enough space" with that disk in it; otherwise
// "Free up space". Closing it keeps it away for a week, unless the disk gets much fuller.
import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import type { SpaceHint } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { onPhone } from '../instances/onPhone';
import { openSpace, useSpace } from './spaceStore';

/** How often the disk is looked at again while the launcher stays open. */
const EVERY_MS = 30 * 60 * 1000;
/** How long a closed hint stays away. */
const SNOOZE_MS = 7 * 24 * 60 * 60 * 1000;
const SNOOZE_KEY = 'ui.spaceHintSnooze';

interface Snooze {
  until: number;
  /** Free bytes when it was closed: half of that brings it back early. */
  free: number;
}

function readSnooze(): Snooze | null {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(SNOOZE_KEY) ?? 'null');
    if (typeof value !== 'object' || value === null) return null;
    const { until, free } = value as Record<string, unknown>;
    return typeof until === 'number' && typeof free === 'number' ? { until, free } : null;
  } catch {
    return null;
  }
}

function writeSnooze(snooze: Snooze) {
  try {
    localStorage.setItem(SNOOZE_KEY, JSON.stringify(snooze));
  } catch {
    // Without storage the hint only stays closed until the launcher restarts.
  }
}

/** A drive's name kept left to right inside a right-to-left sentence. */
function isolated(name: string): string {
  return `⁦${name}⁩`;
}

/** `changes`: the last finished work's ID, so the disk is read again after it. */
export function SpaceHintBar({ changes }: { changes: string | null }) {
  const t = strings.space;
  const { epoch } = useSpace();
  const [hint, setHint] = useState<SpaceHint | null>(null);

  // Read again after the space window closes and after work that changes the disk.
  useEffect(() => {
    let live = true;
    const look = () => {
      ipc.spaceHint().then(
        (next) => {
          if (!live) return;
          const snooze = readSnooze();
          const snoozed =
            next !== null &&
            snooze !== null &&
            Date.now() < snooze.until &&
            next.free * 2 > snooze.free;
          setHint(snoozed ? null : next);
        },
        () => undefined,
      );
    };
    look();
    const timer = window.setInterval(look, EVERY_MS);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [epoch, changes]);

  if (hint === null) return null;

  const free = formatBytes(hint.free);
  const ask = { need: null, free: hint.free, instanceId: null, name: null };
  const other = onPhone() ? null : hint.other;
  const disk = hint.disk === null ? null : isolated(hint.disk);
  const where = onPhone() ? 'phone' : disk === null ? 'none' : 'disk';
  return (
    <Notice
      tone="warning"
      actions={
        <Button
          size="small"
          onClick={() => {
            openSpace(ask);
          }}
        >
          {other === null ? t.button : t.hintMoveButton({ other: isolated(other.name) })}
        </Button>
      }
      onDismiss={() => {
        writeSnooze({ until: Date.now() + SNOOZE_MS, free: hint.free });
        setHint(null);
      }}
    >
      {other !== null && disk !== null
        ? t.hintMove({ disk, other: isolated(other.name), free: formatBytes(other.free) })
        : t.hintLow({ where, disk: disk ?? '', free })}
    </Notice>
  );
}
