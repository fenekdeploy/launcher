import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { AppSnapshot } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { FilmingWorld } from './FilmingWorld';

const ID = '11111111-1111-4111-8111-111111111111';
const made = instanceFixture({ id: ID, displayName: 'Filming: Fenek Grapple & Glider' });
const LANDS = ['cherry', 'badlands', 'jungle', 'desert', 'a-land-of-later'];

const WORLDS = {
  title: 'Fenek Grapple & Glider',
  game: '26.4.1',
  loader: 'fabric',
  scenes: 12,
  places: LANDS.map((land) => ({ id: `${land}-1`, land })),
};

interface Call {
  cmd: string;
  args: unknown;
}

function core(answers: Readonly<Record<string, () => unknown>> = {}): Call[] {
  const calls: Call[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (answers[cmd] !== undefined) return answers[cmd]();
    if (cmd === 'filming_worlds') return WORLDS;
    if (cmd === 'filming_picture') return 'data:image/webp;base64,UklGRg==';
    if (cmd === 'filming_create')
      return { instance: made, operation: { operationId: 'op-1', queued: false } };
    return null;
  });
  return calls;
}

const ended = (outcome: 'succeeded' | 'failed', health: 'ready' | 'not_installed') =>
  snapshotFixture({
    instances: [{ ...made, health }],
    recentOperations: [
      {
        operationId: 'op-1',
        instanceId: ID,
        kind: 'install',
        outcome,
        error: null,
        finishedAt: '2027-01-01T00:00:00Z',
        downloadedFiles: 0,
        networkBytes: 0,
        reusedFiles: 0,
      },
    ],
  });

function draw(snapshot: AppSnapshot = snapshotFixture()) {
  const onPlay = vi.fn(() => Promise.resolve());
  const onClose = vi.fn();
  const shown = (now: AppSnapshot) => (
    <FilmingWorld slug="fenek-grapple" snapshot={now} onPlay={onPlay} onClose={onClose} />
  );
  const { rerender } = render(shown(snapshot));
  return {
    onPlay,
    onClose,
    now: (next: AppSnapshot) => {
      rerender(shown(next));
    },
  };
}

describe('the window that makes a filming world', () => {
  it('offers three places with one already chosen, and others on a press', async () => {
    core();
    draw();
    const first = await screen.findAllByRole('radio');
    expect(first).toHaveLength(3);
    expect(first.filter((r) => (r as HTMLInputElement).checked)).toHaveLength(1);
    const names = () => screen.getAllByRole('radio').map((r) => r.closest('label')?.textContent);
    const before = names();
    fireEvent.click(screen.getByRole('button', { name: 'Other places' }));
    expect(names()).not.toEqual(before);
    // A land this launcher has no name for is left out.
    expect(document.body.textContent).not.toContain('a-land-of-later');
  });

  it('makes the chosen place and plays it once ready', async () => {
    const calls = core();
    const window = draw();
    const label = (await screen.findAllByRole('radio'))[1]?.closest('label');
    if (!label) throw new Error('no place');
    fireEvent.click(label);
    const name = label.textContent;
    fireEvent.click(screen.getByRole('button', { name: 'Create' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'filming_create')?.args).toMatchObject({
        request: {
          payload: {
            slug: 'fenek-grapple',
            displayName: 'Filming: Fenek Grapple & Glider',
            worldName: name,
          },
        },
      });
    });
    expect(await screen.findByRole('progressbar')).toBeInTheDocument();
    window.now(ended('succeeded', 'ready'));
    fireEvent.click(await screen.findByRole('button', { name: 'Play' }));
    expect(window.onPlay).toHaveBeenCalledWith(ID, name);
  });

  it('stops the install on Cancel', async () => {
    const calls = core();
    const window = draw();
    await screen.findAllByRole('radio');
    fireEvent.click(screen.getByRole('button', { name: 'Create' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'filming_create')).toBe(true);
    });
    await screen.findByRole('progressbar');
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(window.onClose).toHaveBeenCalled();
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'cancel_operation')).toBe(true);
    });
  });

  it('stops the install also when Cancel came before the core answered', async () => {
    let answer: ((made: unknown) => void) | undefined;
    const calls = core({
      filming_create: () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    });
    const window = draw();
    await screen.findAllByRole('radio');
    fireEvent.click(screen.getByRole('button', { name: 'Create' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }));
    expect(window.onClose).toHaveBeenCalled();
    expect(calls.some((c) => c.cmd === 'cancel_operation')).toBe(false);
    answer?.({ instance: made, operation: { operationId: 'op-1', queued: false } });
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'cancel_operation')).toBe(true);
    });
  });

  it('says why the world did not start, and lets the player try again', async () => {
    core();
    const window = draw();
    await screen.findAllByRole('radio');
    fireEvent.click(screen.getByRole('button', { name: 'Create' }));
    await screen.findByRole('progressbar');
    window.now(ended('succeeded', 'ready'));
    window.onPlay.mockRejectedValueOnce({ code: 'offline', message: 'No network', details: null });
    fireEvent.click(await screen.findByRole('button', { name: 'Play' }));
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Play' })).toBeEnabled();
  });

  it('stops waiting for a picture that did not come', async () => {
    core({
      filming_picture: () => {
        throw new Error('no picture');
      },
    });
    draw();
    await screen.findAllByRole('radio');
    await waitFor(() => {
      expect(screen.queryByText('Loading the picture…')).toBeNull();
    });
    expect(screen.getByRole('button', { name: 'Create' })).toBeEnabled();
  });

  it('offers no Play after a failed install', async () => {
    core();
    const window = draw();
    await screen.findAllByRole('radio');
    fireEvent.click(screen.getByRole('button', { name: 'Create' }));
    await screen.findByRole('progressbar');
    window.now(ended('failed', 'not_installed'));
    expect(await screen.findByText('Couldn’t create the filming world.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Play' })).toBeNull();
  });

  it('keeps every part in its place while the list and the pictures come', async () => {
    core({ filming_worlds: () => new Promise(() => undefined) });
    draw();
    expect(await screen.findByText('Finding places to film…')).toBeInTheDocument();
    expect(screen.getByText('Where do you want to film?')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Create' })).toBeDisabled();
  });

  it('waits for a picture with the places already there', async () => {
    core({ filming_picture: () => new Promise(() => undefined) });
    draw();
    expect(await screen.findAllByRole('radio')).toHaveLength(3);
    expect(screen.getByText('Loading the picture…')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Create' })).toBeEnabled();
  });

  it('asks again on a press when the list did not come', async () => {
    let fails = true;
    core({
      filming_worlds: () => {
        if (fails) throw new Error('none');
        return WORLDS;
      },
    });
    draw();
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    fails = false;
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findAllByRole('radio')).toHaveLength(3);
  });

  it('says that there is no internet', async () => {
    core({
      filming_worlds: () => {
        throw new Error('none');
      },
    });
    draw(snapshotFixture({ network: 'offline' }));
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Create' })).toBeNull();
  });
});
