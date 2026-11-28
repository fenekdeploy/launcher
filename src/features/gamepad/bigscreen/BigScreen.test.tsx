import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { instanceFixture, snapshotFixture } from '../../../test/fixtures';
import { padMemory, readPads, type PadLike } from '../mode/padInput';
import { BigScreen } from './BigScreen';
import { bigScreenOrder } from './order';

const OLD = instanceFixture({
  id: '00000000-0000-4000-8000-000000000001',
  displayName: 'Old world',
  createdAt: '2026-01-01T00:00:00Z',
  lastPlayedAt: '2026-02-01T00:00:00Z',
});
const RECENT = instanceFixture({
  id: '00000000-0000-4000-8000-000000000002',
  displayName: 'Recent',
  health: 'ready',
  createdAt: '2026-01-02T00:00:00Z',
  lastPlayedAt: '2026-11-01T00:00:00Z',
});
const NEW = instanceFixture({
  id: '00000000-0000-4000-8000-000000000003',
  displayName: 'Never played',
  createdAt: '2026-11-10T00:00:00Z',
  lastPlayedAt: null,
});

function pad(pressed: number[] = []): PadLike {
  return {
    connected: true,
    mapping: 'standard',
    buttons: Array.from({ length: 17 }, (_, i) => ({
      pressed: pressed.includes(i),
      value: pressed.includes(i) ? 1 : 0,
    })),
    axes: [0, 0, 0, 0],
  };
}

describe('the big screen', () => {
  it('orders the installations played last first, then made last first', () => {
    expect(bigScreenOrder([OLD, NEW, RECENT]).map((i) => i.displayName)).toEqual([
      'Recent',
      'Old world',
      'Never played',
    ]);
    // Junk dates count as never.
    expect(
      bigScreenOrder([{ ...OLD, lastPlayedAt: 'junk' }, RECENT]).map((i) => i.displayName),
    ).toEqual(['Recent', 'Old world']);
  });

  it('starts on the chosen installation, plays what is pressed and leads to the screens', () => {
    const onPlay = vi.fn();
    const onOpen = vi.fn();
    const onLeave = vi.fn();
    const onNew = vi.fn();
    const snapshot = snapshotFixture({ instances: [OLD, RECENT, NEW] });
    snapshot.settings.selectedInstanceId = OLD.id;
    render(
      <BigScreen
        snapshot={snapshot}
        onPlay={onPlay}
        onNew={onNew}
        onOpen={onOpen}
        onLeave={onLeave}
      />,
    );
    const list = screen.getByRole('list', { name: 'Installations' });
    const tiles = within(list).getAllByRole('button');
    expect(tiles.map((tile) => tile.textContent)).toEqual([
      expect.stringContaining('Recent'),
      expect.stringContaining('Old world'),
      expect.stringContaining('Never played'),
      'New installation',
    ]);
    expect(document.activeElement).toBe(tiles[1]);
    expect(tiles[1]).toHaveAttribute('aria-current', 'true');
    expect(tiles[0]?.textContent).toContain('Ready');

    fireEvent.click(screen.getByRole('button', { name: /^Recent/ }));
    expect(onPlay).toHaveBeenCalledWith(RECENT.id);
    fireEvent.click(screen.getByRole('button', { name: 'New installation' }));
    expect(onNew).toHaveBeenCalled();
    const places = screen.getByRole('navigation', { name: 'Sections' });
    fireEvent.click(within(places).getByRole('button', { name: 'Servers' }));
    fireEvent.click(within(places).getByRole('button', { name: 'Friends' }));
    expect(onOpen.mock.calls).toEqual([['servers'], ['friends']]);
    fireEvent.click(screen.getByRole('button', { name: 'Normal view' }));
    expect(onLeave).toHaveBeenCalled();
  });

  it('says which installation is being played', () => {
    const snapshot = snapshotFixture({
      instances: [RECENT],
      currentRun: {
        runId: 'r',
        kind: 'game',
        instanceId: RECENT.id,
        state: 'running',
        startedAt: '2026-11-16T00:00:00Z',
        endedAt: null,
        exitCode: null,
        durationMs: null,
        drainTimedOut: false,
        outputTail: [],
        outputLinesDropped: 0,
        error: null,
      } as never,
    });
    render(
      <BigScreen
        snapshot={snapshot}
        onPlay={vi.fn()}
        onNew={vi.fn()}
        onOpen={vi.fn()}
        onLeave={vi.fn()}
      />,
    );
    expect(screen.getByRole('button', { name: /^Recent/ }).textContent).toContain('Playing');
  });
});

describe('View on the pad', () => {
  it('opens the big screen alone, and not when it moved a row', () => {
    const memory = padMemory();
    expect(readPads([pad([8])], memory, 0, 'xbox').actions).toEqual(['view']);
    expect(readPads([pad()], memory, 100, 'xbox').actions).toEqual(['bigScreen']);
    // With Down meanwhile: a move, not the big screen.
    readPads([pad([8])], memory, 200, 'xbox');
    expect(readPads([pad([8, 13])], memory, 300, 'xbox').actions).toEqual(['moveDown']);
    expect(readPads([pad([8])], memory, 400, 'xbox').actions).toEqual([]);
    expect(readPads([pad()], memory, 500, 'xbox').actions).toEqual([]);
  });
});
