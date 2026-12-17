import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { RefreshButton } from './RefreshButton';

describe('refresh button', () => {
  it('turns while it asks, says when it is done, and ignores presses meanwhile', async () => {
    vi.useFakeTimers();
    let answer: () => void = () => undefined;
    const onRefresh = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          answer = resolve;
        }),
    );
    render(<RefreshButton label="Refresh" iconOnly onRefresh={onRefresh} />);
    const button = screen.getByRole('button', { name: 'Refresh' });
    fireEvent.click(button);
    expect(button).toHaveAttribute('aria-disabled', 'true');
    expect(screen.getByRole('status')).toHaveTextContent('Refreshing…');
    fireEvent.click(button);
    expect(onRefresh).toHaveBeenCalledTimes(1);
    // A quick answer still shows the turn for a moment.
    await act(async () => {
      answer();
      await Promise.resolve();
    });
    expect(screen.getByRole('status')).toHaveTextContent('Refreshing…');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
    });
    expect(screen.getByRole('status')).toHaveTextContent('Refreshed');
    expect(button).not.toHaveAttribute('aria-disabled');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1500);
    });
    expect(screen.getByRole('status')).toHaveTextContent('');
    vi.useRealTimers();
  });

  it('shows no tick when the asking failed: it reads Try again until the next press', async () => {
    vi.useFakeTimers();
    let fail = true;
    const onRefresh = vi.fn(() => (fail ? Promise.reject(new Error('down')) : Promise.resolve()));
    render(<RefreshButton label="Refresh" onRefresh={onRefresh} />);
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
    });
    const retry = screen.getByRole('button', { name: 'Try again' });
    expect(retry).not.toHaveAttribute('aria-disabled');
    expect(screen.getByRole('status')).toHaveTextContent('');
    expect(screen.queryByText('Refreshed')).toBeNull();
    // It stays until pressed again, and a press asks at once.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5000);
    });
    expect(screen.getByRole('button', { name: 'Try again' })).toBeVisible();
    fail = false;
    fireEvent.click(retry);
    expect(onRefresh).toHaveBeenCalledTimes(2);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
    });
    expect(screen.getByRole('button', { name: 'Refreshed' })).toBeVisible();
    vi.useRealTimers();
  });

  it('takes false from the asking as a failure, and names an icon-only button by it', async () => {
    vi.useFakeTimers();
    render(<RefreshButton label="Refresh" iconOnly onRefresh={() => Promise.resolve(false)} />);
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
    });
    const retry = screen.getByRole('button', { name: 'Try again' });
    expect(retry).toHaveAttribute('title', 'Try again');
    expect(screen.getByRole('status')).toHaveTextContent('');
    vi.useRealTimers();
  });

  it('says Checking and Checked for a check, and keeps a wait set elsewhere', async () => {
    vi.useFakeTimers();
    const { rerender } = render(
      <RefreshButton label="Check again" kind="check" onRefresh={() => Promise.resolve()} />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
    expect(screen.getByRole('status')).toHaveTextContent('Checking…');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
    });
    expect(screen.getByRole('button', { name: 'Checked' })).toBeVisible();
    rerender(
      <RefreshButton
        label="Check again"
        kind="check"
        disabled
        onRefresh={() => Promise.resolve()}
      />,
    );
    expect(screen.getByRole('button')).toBeDisabled();
    vi.useRealTimers();
  });
});
