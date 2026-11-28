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

  it('says it is done even when the asking failed, with words on the button', async () => {
    vi.useFakeTimers();
    render(<RefreshButton label="Refresh" onRefresh={() => Promise.reject(new Error('down'))} />);
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(600);
    });
    expect(screen.getByRole('button', { name: 'Refreshed' })).toBeVisible();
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
