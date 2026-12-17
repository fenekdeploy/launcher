import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { openedAnyway } from './check';
import { OldSafari } from './OldSafari';

describe('the old Safari window', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('names the Safari, opens Software Update and says when it did not open', async () => {
    vi.spyOn(ipc, 'safariVersion').mockResolvedValue('15.6.1');
    const open = vi.spyOn(ipc, 'openSoftwareUpdate').mockResolvedValue(false);
    render(<OldSafari onAnyway={() => undefined} />);
    expect(await screen.findByText(strings.oldSafari.now({ version: '15.6.1' }))).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: strings.oldSafari.open }));
    expect(open).toHaveBeenCalledOnce();
    expect(await screen.findByText(strings.oldSafari.notOpened)).toBeTruthy();
  });

  it('opens the launcher anyway and remembers it', async () => {
    vi.spyOn(ipc, 'safariVersion').mockResolvedValue(null);
    const anyway = vi.fn();
    render(<OldSafari onAnyway={anyway} />);
    expect(screen.getByText(strings.oldSafari.needs)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: strings.oldSafari.anyway }));
    await waitFor(() => {
      expect(anyway).toHaveBeenCalledOnce();
    });
    expect(openedAnyway()).toBe(true);
  });
});
