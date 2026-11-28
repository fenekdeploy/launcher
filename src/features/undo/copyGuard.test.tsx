import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { CopyFailedDialog } from './CopyFailedDialog';
import { isCopyFailure, withCopy } from './copyGuard';

const failed = {
  code: 'DISK_FULL',
  message: 'There is not enough free space: 900 MiB more are needed.',
  retryable: false,
  diagnosticId: 'd-1',
  safeDetails: { step: 'worldCopy' },
};

describe('withCopy', () => {
  it('runs once when the copy goes', async () => {
    const run = vi.fn().mockResolvedValue(3);
    await expect(withCopy('i-1', run)).resolves.toBe(3);
    expect(run).toHaveBeenCalledWith(false);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it('asks when the copy fails and goes on without it when told', async () => {
    render(<CopyFailedDialog />);
    const run = vi.fn().mockRejectedValueOnce(failed).mockResolvedValueOnce('done');
    let result: Promise<string> = Promise.resolve('');
    act(() => {
      result = withCopy('i-1', run);
    });
    expect(
      await screen.findByRole('dialog', { name: "Couldn't copy the worlds" }),
    ).toHaveTextContent('900 MiB');
    fireEvent.click(screen.getByRole('button', { name: 'Update without a copy' }));
    await expect(result).resolves.toBe('done');
    expect(run).toHaveBeenLastCalledWith(true);
  });

  it('cancelled, nothing runs again and the copy’s error is the answer', async () => {
    render(<CopyFailedDialog />);
    const run = vi.fn().mockRejectedValue(failed);
    let result: Promise<unknown> = Promise.resolve();
    act(() => {
      result = withCopy('i-1', run).catch((e: unknown) => e);
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }));
    await expect(result).resolves.toBe(failed);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it('another error is not a copy failure and is not asked about', async () => {
    const other = { code: 'NETWORK_ERROR', message: 'x', retryable: true, diagnosticId: 'd' };
    expect(isCopyFailure(other)).toBe(false);
    expect(isCopyFailure(failed)).toBe(true);
    expect(isCopyFailure({ ...failed, safeDetails: { step: 'other' } })).toBe(false);
    const run = vi.fn().mockRejectedValue(other);
    await expect(withCopy('i-1', run)).rejects.toBe(other);
    expect(run).toHaveBeenCalledTimes(1);
  });
});
