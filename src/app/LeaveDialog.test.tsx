import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { leaveGuarded, useUnsaved } from '../lib/unsaved';
import { LeaveDialog } from './LeaveDialog';

/** A screen with one field whose save works or fails. */
function Form({ saves }: { saves: () => boolean }) {
  const [value, setValue] = useState('');
  useUnsaved(value !== '', {
    save: () => {
      const done = saves();
      if (done) setValue('');
      return Promise.resolve(done);
    },
    discard: () => {
      setValue('');
    },
  });
  return (
    <label>
      Name
      <input
        value={value}
        onChange={(event) => {
          setValue(event.target.value);
        }}
      />
    </label>
  );
}

function setup(saves: () => boolean = () => true) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      return null;
    },
    { shouldMockEvents: true },
  );
  render(
    <>
      <Form saves={saves} />
      <LeaveDialog />
    </>,
  );
  return calls;
}

const told = (calls: { cmd: string; args: unknown }[]) =>
  calls.filter((c) => c.cmd === 'set_unsaved_settings').map((c) => c.args);

describe('LeaveDialog', () => {
  it('goes at once when nothing waits to be saved', () => {
    setup();
    const go = vi.fn();
    leaveGuarded(go);
    expect(go).toHaveBeenCalledOnce();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('asks before leaving changes, and Stay keeps them', async () => {
    const calls = setup();
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'x' } });
    await waitFor(() => {
      expect(told(calls)).toEqual([{ unsaved: true }]);
    });
    const go = vi.fn();
    act(() => {
      leaveGuarded(go);
    });
    expect(screen.getByRole('dialog', { name: 'Save changes?' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Stay' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(go).not.toHaveBeenCalled();
    expect(screen.getByLabelText('Name')).toHaveValue('x');
  });

  it("drops the changes with Don't save and goes", async () => {
    const calls = setup();
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'x' } });
    const go = vi.fn();
    act(() => {
      leaveGuarded(go);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Don’t save' }));
    await waitFor(() => {
      expect(go).toHaveBeenCalledOnce();
    });
    expect(screen.getByLabelText('Name')).toHaveValue('');
    expect(told(calls).at(-1)).toEqual({ unsaved: false });
  });

  it('saves and goes, or stays when the save fails', async () => {
    let works = false;
    setup(() => works);
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'x' } });
    const go = vi.fn();
    act(() => {
      leaveGuarded(go);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(go).not.toHaveBeenCalled();
    expect(screen.getByLabelText('Name')).toHaveValue('x');
    works = true;
    act(() => {
      leaveGuarded(go);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(go).toHaveBeenCalledOnce();
    });
  });

  it('asks when the window closes, then closes it as its button does', async () => {
    const calls = setup();
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'x' } });
    await act(() => emit('unsaved_close'));
    fireEvent.click(await screen.findByRole('button', { name: 'Don’t save' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'close_main_window')).toBe(true);
    });
    // The core heard «nothing waits» before the window closed again.
    const order = calls.map((c) => c.cmd).filter((cmd) => cmd !== 'plugin:event|listen');
    expect(order.lastIndexOf('set_unsaved_settings')).toBeLessThan(
      order.indexOf('close_main_window'),
    );
  });

  it('a page that holds no changes tells the core so before it closes again', async () => {
    // A page loaded again (or a window made again) while the core still remembers
    // changes of the page before it.
    const calls = setup();
    await act(() => emit('unsaved_close'));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'close_main_window')).toBe(true);
    });
    expect(told(calls)).toEqual([{ unsaved: false }]);
    const order = calls.map((c) => c.cmd).filter((cmd) => cmd !== 'plugin:event|listen');
    expect(order.indexOf('set_unsaved_settings')).toBeLessThan(order.indexOf('close_main_window'));
    expect(screen.queryByRole('button', { name: 'Don’t save' })).toBeNull();
  });

  it('the tray’s Quit asks too, then quits instead of closing the window', async () => {
    const calls = setup();
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'x' } });
    await act(() => emit('unsaved_close', { quit: true }));
    fireEvent.click(await screen.findByRole('button', { name: 'Don’t save' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'request_quit')).toBe(true);
    });
    expect(calls.some((c) => c.cmd === 'close_main_window')).toBe(false);
  });
});
