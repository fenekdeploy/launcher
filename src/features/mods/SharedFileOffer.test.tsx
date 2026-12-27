import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { ModsShare, ModsSharedFile } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { SharedFileOffer } from './SharedFileOffer';

const fabric = instanceFixture({
  id: '22222222-2222-4222-8222-222222222222',
  displayName: 'Modded',
  versionId: '1.21.1',
  loader: { kind: 'fabric', version: '0.16.0' },
});
const forge = instanceFixture({
  id: '33333333-3333-4333-8333-333333333333',
  displayName: 'Classic',
  versionId: '1.12.2',
  loader: { kind: 'forge', version: '14.23.5.2860' },
});
const file: ModsSharedFile = {
  kind: 'mod',
  summary: 'Hot swords.',
  icon: null,
  checking: false,
  name: 'fire.jar',
  size: 48_000,
};
const share: ModsShare = {
  code: 'FRSW-2345',
  version: 'v',
  project: 'p',
  title: 'Fire Swords',
  created: 1,
  updated: 1,
  game: '1.21.1',
  loader: 'fabric',
  file,
};

describe("a player's own file behind a code", () => {
  it('goes only into an installation that runs its loader, marked with the friend', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return cmd === 'mods_install_shared' ? 'mods/fire.jar' : null;
    });
    const done = vi.fn();
    render(
      <SharedFileOffer
        share={share}
        file={file}
        from="Kira_Mine"
        instances={[forge, fabric]}
        onInstalled={done}
      />,
    );
    expect(screen.getByText('Made by a player')).toBeVisible();
    const select = screen.getByLabelText<HTMLSelectElement>('Install into');
    expect([...select.options].map((o) => o.text)).toEqual(['Modded']);
    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    await waitFor(() => {
      expect(done).toHaveBeenCalledWith(fabric.id);
    });
    expect(calls.find((c) => c.cmd === 'mods_install_shared')?.args).toEqual({
      payload: { instanceId: fabric.id, code: 'FRSW-2345', from: 'Kira_Mine' },
    });
  });

  it("offers the installation of the file's own game version first", () => {
    const newest = { ...fabric, id: 'newest', displayName: 'Newest', versionId: '26.4' };
    const offered = (game: string) => {
      const { unmount } = render(
        <SharedFileOffer
          share={{ ...share, game }}
          file={file}
          from={null}
          instances={[fabric, newest]}
          onInstalled={vi.fn()}
        />,
      );
      const chosen = screen.getByLabelText<HTMLSelectElement>('Install into').value;
      unmount();
      return chosen;
    };
    expect(offered('26.4')).toBe('newest');
    // None of that version: the first that runs the loader.
    expect(offered('26.2')).toBe(fabric.id);
  });

  it('follows the installations as they come and go', async () => {
    const installed: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'mods_install_shared') installed.push(args);
      return null;
    });
    const other = { ...fabric, id: 'other', displayName: 'Other' };
    const offer = (instances: (typeof fabric)[]) => (
      <SharedFileOffer
        share={share}
        file={file}
        from={null}
        instances={instances}
        onInstalled={vi.fn()}
      />
    );
    const { rerender } = render(offer([]));
    rerender(offer([fabric, other]));
    const select = screen.getByLabelText<HTMLSelectElement>('Install into');
    fireEvent.change(select, { target: { value: 'other' } });
    expect(select.value).toBe('other');
    rerender(offer([fabric]));
    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    await waitFor(() => {
      expect(installed).toEqual([
        { payload: { instanceId: fabric.id, code: 'FRSW-2345', from: '' } },
      ]);
    });
  });

  it("asks for the parent's PIN when the parent chose so, then installs", async () => {
    let installs = 0;
    mockIPC((cmd) => {
      if (cmd === 'mods_install_shared') {
        installs += 1;
        if (installs === 1) {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
          throw {
            code: 'PERMISSION_DENIED',
            message: 'A parent’s PIN is needed to install a file another player made.',
            retryable: false,
            diagnosticId: 'd',
            safeDetails: { parental: 'pin' },
          };
        }
        return 'mods/fire.jar';
      }
      if (cmd === 'parental_unlock') return { ok: true, triesLeft: 5, view: {} };
      return null;
    });
    const done = vi.fn();
    render(
      <SharedFileOffer
        share={share}
        file={file}
        from="Kira_Mine"
        instances={[fabric]}
        onInstalled={done}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    const pin = await screen.findByLabelText('PIN');
    fireEvent.change(pin, { target: { value: '4826' } });
    fireEvent.submit(pin.closest('form') as HTMLFormElement);
    await waitFor(() => {
      expect(done).toHaveBeenCalledWith(fabric.id);
    });
    expect(installs).toBe(2);
  });

  it('says what to make when nothing fits, and walls off or waits while it is checked', () => {
    const { unmount } = render(
      <SharedFileOffer
        share={share}
        file={file}
        from={null}
        instances={[forge]}
        onInstalled={vi.fn()}
      />,
    );
    expect(screen.getByText(/None of your installations runs Fabric mods/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Install' })).toBeNull();
    unmount();
    const held = (
      <SharedFileOffer
        share={share}
        file={{ ...file, checking: true }}
        from={null}
        instances={[fabric]}
        onInstalled={vi.fn()}
      />
    );
    // A computer installs it, saying first that it plays walled off.
    const computer = render(held);
    expect(screen.getByText('Being checked')).toBeVisible();
    expect(screen.getByText(/sandbox without the internet/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Install' })).toBeVisible();
    computer.unmount();
    // A phone waits for the check.
    const agent = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android');
    render(held);
    expect(screen.getByText(/once the check is done/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Install' })).toBeNull();
    agent.mockRestore();
  });
});
