import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { DataPlace } from '../../lib/contracts';
import { DataPlaceNotice } from './DataPlaceNotice';

const inOneDrive: DataPlace = {
  risk: { kind: 'cloud', cloud: 'oneDrive', kept: false },
  leftover: null,
};

function answer(place: DataPlace, calls: { cmd: string; args: unknown }[] = []) {
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'get_data_place') return place;
    if (cmd === 'keep_data_place') return true;
    if (cmd === 'free_old_data') return 3 * 1024 * 1024 * 1024;
    if (cmd === 'move_data_to_safety') return new Promise(() => undefined);
    return null;
  });
  return calls;
}

describe('DataPlaceNotice', () => {
  it('names the cloud and keeps quiet after Keep', async () => {
    const calls = answer(inOneDrive);
    render(<DataPlaceNotice where="home" />);
    expect(await screen.findByText(/The launcher’s data is in OneDrive/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Keep' }));
    await waitFor(() => {
      expect(screen.queryByText(/OneDrive/)).toBeNull();
    });
    expect(calls.some((c) => c.cmd === 'keep_data_place')).toBe(true);
  });

  it('shows nothing on the home screen for a kept folder, but Settings still offers Move', async () => {
    answer({ ...inOneDrive, risk: { kind: 'cloud', cloud: 'oneDrive', kept: true } });
    const home = render(<DataPlaceNotice where="home" />);
    await waitFor(() => {
      expect(home.container).toBeEmptyDOMElement();
    });
    home.unmount();
    render(<DataPlaceNotice where="settings" />);
    expect(
      await screen.findByRole('button', { name: "Move the launcher's data to a safe folder" }),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Keep' })).toBeNull();
  });

  it('offers only Move for a read-only folder and shows the move going', async () => {
    const calls = answer({ risk: { kind: 'readOnly', cloud: null, kept: false }, leftover: null });
    render(<DataPlaceNotice where="home" />);
    expect(
      await screen.findByText('The launcher can’t save its data in this folder.'),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Keep' })).toBeNull();
    fireEvent.click(
      screen.getByRole('button', { name: "Move the launcher's data to a safe folder" }),
    );
    expect(await screen.findByRole('progressbar', { name: 'Moving data' })).toBeInTheDocument();
    expect(calls.some((c) => c.cmd === 'move_data_to_safety')).toBe(true);
  });

  it('frees the old copy after a move', async () => {
    const calls = answer({
      risk: null,
      leftover: { bytes: 3 * 1024 ** 3, cloud: 'oneDrive', auto: false },
    });
    render(<DataPlaceNotice where="home" />);
    fireEvent.click(await screen.findByRole('button', { name: 'Free up 3.0 GiB in OneDrive' }));
    expect(await screen.findByText('Done. 3.0 GiB freed up.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'free_old_data')?.args).toMatchObject({
      request: { payload: { forget: false } },
    });
  });

  it('shows nothing for a safe folder', async () => {
    const calls = answer({ risk: null, leftover: null });
    const { container } = render(<DataPlaceNotice where="home" />);
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'get_data_place')).toBe(true);
    });
    expect(container).toBeEmptyDOMElement();
  });
});
