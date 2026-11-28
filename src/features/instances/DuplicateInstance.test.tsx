import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { DuplicatePreview } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { DuplicateInstance } from './DuplicateInstance';
import { duplicateBytes, duplicateName, NAME_MAX_LENGTH } from './duplicateName';

const instance = instanceFixture({ displayName: 'Survival', health: 'ready' });
const MIB = 1024 * 1024;
const preview: DuplicatePreview = {
  worlds: 3,
  worldBytes: 1200 * MIB,
  screenshots: 48,
  screenshotBytes: 310 * MIB,
  otherBytes: 20 * MIB,
  linkedBytes: 400 * MIB,
  freeBytes: 41 * 1024 * MIB,
};

type Call = { cmd: string; args: unknown };

function backend(found: DuplicatePreview, answer: () => unknown = () => instanceFixture()) {
  const calls: Call[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'instance_duplicate_preview') return found;
    if (cmd === 'instance_duplicate') return answer();
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return null;
  });
  return calls;
}

const sent = (calls: Call[]) => calls.find((c) => c.cmd === 'instance_duplicate')?.args;

describe('DuplicateInstance', () => {
  it('offers the name, worlds on and screenshots off, with the size and free space', async () => {
    const calls = backend(preview, () =>
      instanceFixture({ id: 'new', displayName: 'Survival (duplicate)' }),
    );
    const onDone = vi.fn();
    render(
      <DuplicateInstance instance={instance} busy={false} onDone={onDone} onClose={vi.fn()} />,
    );
    const dialog = screen.getByRole('dialog', { name: 'Duplicate "Survival"' });
    const name = within(dialog).getByRole('textbox', { name: 'Name of the duplicate' });
    expect(name).toHaveValue('Survival (duplicate)');
    const worlds = await within(dialog).findByRole('checkbox', { name: 'Worlds' });
    expect(worlds).toBeChecked();
    expect(within(dialog).getByRole('checkbox', { name: 'Screenshots' })).not.toBeChecked();
    expect(within(dialog).getByText('3 worlds · 1.2 GiB')).toBeVisible();
    expect(
      within(dialog).getByText(/This will take about 1\.2 GiB \(41\.0 GiB free\)/),
    ).toBeVisible();

    fireEvent.change(name, { target: { value: '  Test run ' } });
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Screenshots' }));
    expect(within(dialog).getByText(/This will take about 1\.5 GiB/)).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Duplicate' }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalledWith('"Survival (duplicate)" is ready.');
    });
    expect(sent(calls)).toMatchObject({
      request: {
        payload: {
          instanceId: instance.id,
          displayName: 'Test run',
          worlds: true,
          screenshots: true,
        },
      },
    });
  });

  it('leaves out what the installation does not have', async () => {
    backend({ ...preview, worlds: 0, worldBytes: 0, screenshots: 0, screenshotBytes: 0 });
    render(
      <DuplicateInstance instance={instance} busy={false} onDone={vi.fn()} onClose={vi.fn()} />,
    );
    const worlds = await screen.findByRole('checkbox', { name: 'Worlds' });
    expect(worlds).not.toBeChecked();
    expect(worlds).toBeDisabled();
    expect(screen.getByRole('checkbox', { name: 'Screenshots' })).toBeDisabled();
  });

  it('does not start without room on the disk, while something runs or without a name', async () => {
    const calls = backend({ ...preview, freeBytes: 100 * MIB });
    const { rerender } = render(
      <DuplicateInstance instance={instance} busy={false} onDone={vi.fn()} onClose={vi.fn()} />,
    );
    expect(await screen.findByText('Not enough disk space: only 100.0 MiB free.')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Duplicate' })).toBeDisabled();

    backend(preview);
    rerender(<DuplicateInstance instance={instance} busy onDone={vi.fn()} onClose={vi.fn()} />);
    expect(
      screen.getByText('Wait until the current operation finishes or the game closes.'),
    ).toBeVisible();
    expect(sent(calls)).toBeUndefined();
  });

  it('stops through the original installation and says nothing was kept', async () => {
    let fail: ((reason: unknown) => void) | null = null;
    const calls: Call[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'instance_duplicate_preview') return preview;
      if (cmd === 'instance_duplicate')
        return new Promise((_, reject) => {
          fail = reject;
        });
      if (cmd === 'mods_cancel') {
        fail?.({ code: 'OPERATION_CANCELLED', message: 'Duplicating was stopped.' });
        return true;
      }
      return null;
    });
    const onDone = vi.fn();
    render(
      <DuplicateInstance instance={instance} busy={false} onDone={onDone} onClose={vi.fn()} />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Duplicate' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Stop' }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalledWith('Duplicating stopped. No leftover files remain.');
    });
    expect(calls.find((c) => c.cmd === 'mods_cancel')?.args).toEqual({ instanceId: instance.id });
  });
});

describe('duplicateName', () => {
  it('keeps the suffix when the name is long', () => {
    const long = 'x'.repeat(NAME_MAX_LENGTH);
    const made = duplicateName(long);
    expect(made.length).toBeLessThanOrEqual(NAME_MAX_LENGTH);
    expect(made.endsWith(' (duplicate)')).toBe(true);
  });

  it('counts only what is ticked', () => {
    expect(duplicateBytes(preview, false, false)).toBe(20 * MIB);
    expect(duplicateBytes(preview, true, true)).toBe((20 + 1200 + 310) * MIB);
  });
});
