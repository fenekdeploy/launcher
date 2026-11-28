import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AppSnapshot, BackupInfo, Gallery, WorldReminder } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { forgetMemories } from './memories';
import { forgetMuted } from './mutedWorlds';
import { useWorldCells } from './worldCells';

const ID = '0a1b2c3d-1111-4222-8333-444455556666';
const DAY = 24 * 3600 * 1000;
/** Matches a name or text with the RTL isolates around names left out. */
const bare = (want: string) => (text: string) => text.replace(/[\u2066-\u2069]/g, '') === want;
const ago = (days: number) => new Date(Date.now() - days * DAY).toISOString();

const island: WorldReminder = {
  instanceId: ID,
  instanceName: 'Fabric 26.3',
  world: 'Island',
  playedAt: ago(1),
  backedUpAt: ago(21),
};
const fresh: WorldReminder = { ...island, world: 'New World', backedUpAt: null, playedAt: ago(0) };

const made: BackupInfo = {
  id: 'b1',
  instanceId: ID,
  instanceName: 'Fabric 26.3',
  versionLabel: '26.3',
  scope: { kind: 'world', name: 'Island' },
  reason: 'manual',
  createdAt: ago(0),
  fileCount: 40,
  totalBytes: 148 * 1024 * 1024,
  newBytes: 12 * 1024 * 1024,
};

function gallery(shots: { file: string; days: number }[]): Gallery {
  return {
    installations: [
      {
        instanceId: ID,
        screenshots: shots.map(({ file, days }) => ({
          file,
          takenAt: ago(days),
          bytes: 1000,
          width: 1920,
          height: 1080,
        })),
      },
    ],
    totalBytes: 1000 * shots.length,
  };
}

function backend(reminders: WorldReminder[], shots: Gallery | null = null) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, payload) => {
    const args = (payload ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args });
    switch (cmd) {
      case 'feed_world_backups':
        return reminders;
      case 'list_screenshots':
        return shots;
      case 'create_backup':
        return made;
      case 'set_app_settings':
        return null;
      default:
        return null;
    }
  });
  return calls;
}

function snapshotWith(
  feed: Partial<AppSnapshot['settings']['feed']> = {},
  more: Partial<AppSnapshot> = {},
): AppSnapshot {
  const base = snapshotFixture();
  return {
    ...base,
    instances: [instanceFixture({ id: ID, displayName: 'Fabric 26.3' })],
    ...more,
    settings: { ...base.settings, feed: { ...base.settings.feed, ...feed } },
  };
}

function Harness({
  snapshot,
  ...actions
}: Parameters<typeof useWorldCells>[2] & { snapshot: AppSnapshot }) {
  return <div role="list">{useWorldCells(snapshot, 0, actions)}</div>;
}

function show(snapshot: AppSnapshot = snapshotWith()) {
  const onOpenBackups = vi.fn();
  const onOpenScreenshot = vi.fn();
  render(
    <Harness
      snapshot={snapshot}
      onOpenBackups={onOpenBackups}
      onOpenScreenshot={onOpenScreenshot}
    />,
  );
  return { onOpenBackups, onOpenScreenshot };
}

describe('world cards in the feed', () => {
  afterEach(() => {
    forgetMuted();
    forgetMemories();
  });

  it('reminds of a world without a recent backup and backs it up', async () => {
    const calls = backend([island, fresh]);
    const { onOpenBackups } = show();
    const card = await screen.findByRole('article', {
      name: bare('“Island” hasn’t been backed up in 3 weeks'),
    });
    expect(within(card).getByText(bare('Fabric 26.3 · last played yesterday'))).toBeVisible();
    fireEvent.click(
      within(card).getByRole('button', { name: '1 more world doesn’t have a recent backup' }),
    );
    expect(onOpenBackups).toHaveBeenCalled();
    fireEvent.click(within(card).getByRole('button', { name: 'Back up' }));
    const done = await screen.findByRole('article', { name: bare('“Island” is backed up') });
    expect(within(done).getByText(bare('Fabric 26.3 · 148.0 MiB, 12.0 MiB new'))).toBeVisible();
    expect(calls.find((c) => c.cmd === 'create_backup')?.args).toMatchObject({
      request: { payload: { instanceId: ID, scope: { kind: 'world', name: 'Island' } } },
    });
  });

  it('turns on backups after every game, with Undo', async () => {
    const calls = backend([fresh]);
    show();
    const card = await screen.findByRole('article', {
      name: bare('“New World” has never been backed up'),
    });
    fireEvent.click(within(card).getByRole('button', { name: 'Back up after every game' }));
    const auto = await screen.findByRole('article', {
      name: bare('Worlds are backed up after every game'),
    });
    expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
      request: { payload: { backupAfterPlay: true } },
    });
    fireEvent.click(within(auto).getByRole('button', { name: 'Undo' }));
    await screen.findByRole('article', { name: bare('“New World” has never been backed up') });
    expect(calls.filter((c) => c.cmd === 'set_app_settings').at(-1)?.args).toMatchObject({
      request: { payload: { backupAfterPlay: false } },
    });
  });

  it('waits while the game runs, and forgets a muted world', async () => {
    backend([island, fresh]);
    show(
      snapshotWith(
        {},
        { activeOperation: { kind: 'launch', instanceId: ID, operationId: 'op-1' } },
      ),
    );
    const card = await screen.findByRole('article', {
      name: bare('“Island” hasn’t been backed up in 3 weeks'),
    });
    expect(
      within(card).getByText(
        'Backing up and restoring will wait until the current task or game finishes.',
      ),
    ).toBeVisible();
    expect(within(card).getByRole('button', { name: 'Back up' })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
    fireEvent.click(within(card).getByRole('button', { name: /More:/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Don’t remind me about this world' }));
    expect(
      await screen.findByRole('article', { name: bare('“New World” has never been backed up') }),
    ).toBeVisible();
  });

  it('asks for nothing when the cards are off', async () => {
    const calls = backend([island], gallery([{ file: 'a.png', days: 30 }]));
    show(snapshotWith({ worldBackups: false, memories: false }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(calls.some((c) => c.cmd === 'feed_world_backups')).toBe(false);
    expect(calls.some((c) => c.cmd === 'list_screenshots')).toBe(false);
    expect(screen.queryByRole('article')).toBeNull();
  });

  it('shows a screenshot from a month ago and opens it', async () => {
    backend(
      [],
      gallery([
        { file: 'new.png', days: 2 },
        { file: 'a.png', days: 30 },
        { file: 'b.png', days: 30 },
      ]),
    );
    const { onOpenScreenshot } = show();
    const card = await screen.findByRole('article', { name: bare('A month ago in “Fabric 26.3”') });
    expect(within(card).getByText(/1 more screenshot from that day/)).toBeVisible();
    fireEvent.click(within(card).getByRole('button', { name: 'Open in screenshots' }));
    expect(onOpenScreenshot).toHaveBeenCalledWith(ID, expect.stringMatching(/^[ab]\.png$/));
    // Hidden from the menu.
    fireEvent.click(within(card).getByRole('button', { name: /More:/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Hide' }));
    await waitFor(() => {
      expect(screen.queryByRole('article')).toBeNull();
    });
  });
});
