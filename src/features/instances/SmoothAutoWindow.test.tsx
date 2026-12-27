import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { SmoothRecord } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { SmoothAutoWindow } from './SmoothAutoWindow';

const record: SmoothRecord = {
  since: '2026-12-07T02:00:00Z',
  tier: 'light',
  need: 'gpu',
  slow: true,
  parts: [
    {
      name: 'video',
      step: 0,
      options: [{ key: 'graphicsMode', was: '1', set: '0' }],
    },
    { name: 'near', step: 0, options: [{ key: 'simulationDistance', was: '12', set: '6' }] },
  ],
  next: 1,
  trial: { step: 0, seconds: 0, need: 600 },
  before: {
    at: '2026-12-07T01:50:00Z',
    seconds: 900,
    fps: 24,
    low: 12,
    stutters: 40,
    smooth: false,
  },
  auto: true,
};

describe('SmoothAutoWindow', () => {
  it('says once what turned itself on and why, and "Got it" keeps it', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return null;
    });
    render(
      <SmoothAutoWindow
        instances={[instanceFixture({ id: 'i-1', displayName: 'Survival', smooth: record })]}
      />,
    );
    expect(screen.getByRole('dialog', { name: /We made your game smoother/ })).toBeInTheDocument();
    expect(screen.getByText(/choppy at 24 frames a second/)).toBeInTheDocument();
    expect(screen.getByText(/“Survival”/)).toBeInTheDocument();
    expect(screen.getByText('Simpler graphics')).toBeInTheDocument();
    expect(screen.getByText(/Over your next 10 minutes of play/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    await waitFor(() => {
      expect(calls).toContain('smooth_told');
    });
  });

  it('shows why its answer was not saved, then lets it go until the next start', async () => {
    mockIPC(() => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      throw { code: 'IO_ERROR', message: 'The disk is full.' };
    });
    render(
      <SmoothAutoWindow
        instances={[instanceFixture({ id: 'i-1', displayName: 'Survival', smooth: record })]}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    expect(await screen.findByText(/The disk is full/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
  });

  it('"Put it back as it was" turns it off', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return null;
    });
    render(<SmoothAutoWindow instances={[instanceFixture({ id: 'i-1', smooth: record })]} />);
    fireEvent.click(screen.getByRole('button', { name: 'Put it back as it was' }));
    await waitFor(() => {
      expect(calls).toContain('smooth_off');
    });
  });

  it('stays away when the player turned it on, already answered, or is playing', () => {
    const { container, rerender } = render(
      <SmoothAutoWindow
        instances={[instanceFixture({ id: 'i-1', smooth: { ...record, auto: false } })]}
      />,
    );
    expect(container).toBeEmptyDOMElement();
    rerender(
      <SmoothAutoWindow
        instances={[instanceFixture({ id: 'i-1', smooth: { ...record, told: true } })]}
      />,
    );
    expect(screen.queryByRole('dialog')).toBeNull();
    rerender(
      <SmoothAutoWindow instances={[instanceFixture({ id: 'i-1', busy: true, smooth: record })]} />,
    );
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
