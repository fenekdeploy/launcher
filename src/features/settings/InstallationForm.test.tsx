import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { ComponentProps } from 'react';
import { SaveGroup } from '../../components/SaveGroup';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { InstallationForm } from './InstallationForm';

/** The form under its section's bar, as Settings → Installations shows it. */
function Shown(props: ComponentProps<typeof InstallationForm>) {
  return (
    <SaveGroup>
      <InstallationForm {...props} />
    </SaveGroup>
  );
}

const sentOf = (calls: { cmd: string; args: unknown }[]) =>
  (
    calls.filter((c) => c.cmd === 'update_instance_settings').at(-1)?.args as
      { request: { payload: Record<string, unknown> } } | undefined
  )?.request.payload;

describe('InstallationForm', () => {
  it('saves fullscreen and Minecraft arguments with the window settings', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'update_instance_settings') return instanceFixture({ fullscreen: true });
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const instance = instanceFixture({ gameArguments: '--server old.example' });
    render(<Shown instance={instance} memory={snapshotFixture().memory} />);
    const args = screen.getByLabelText('Minecraft arguments');
    expect(args).toHaveValue('--server old.example');
    expect(
      screen.getByRole('checkbox', { name: 'Start the game in fullscreen' }),
    ).not.toBeChecked();
    fireEvent.click(screen.getByRole('checkbox', { name: 'Start the game in fullscreen' }));
    fireEvent.change(args, { target: { value: '--quickPlaySingleplayer "My World"' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'update_instance_settings')?.args).toMatchObject({
        request: {
          payload: {
            instanceId: instance.id,
            maxHeapMib: 4096,
            fullscreen: true,
            gameArguments: '--quickPlaySingleplayer "My World"',
          },
        },
      });
    });
  });

  it('shows Launcher skins on by default and saves it switched off', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'update_instance_settings') return instanceFixture({ launcherSkins: false });
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const instance = instanceFixture();
    render(<Shown instance={instance} memory={snapshotFixture().memory} />);
    const skins = screen.getByRole('checkbox', { name: 'Launcher skins' });
    expect(skins).toBeChecked();
    expect(skins).toHaveAccessibleDescription(
      'Shows the skins and capes of launcher accounts in this game, including HD and animated ones. Works only in supported game versions.',
    );
    fireEvent.click(skins);
    expect(skins).not.toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'update_instance_settings')?.args).toMatchObject({
        request: { payload: { instanceId: instance.id, launcherSkins: false } },
      });
    });
    await waitFor(() => {
      expect(screen.getByRole('status')).toHaveTextContent(/^Saved$/);
    });
  });

  it("keeps an installation's own game settings when shared ones are turned off", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'update_instance_settings') return instanceFixture({ ownGameSettings: true });
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const instance = instanceFixture();
    render(<Shown instance={instance} memory={snapshotFixture().memory} />);
    const shared = screen.getByRole('checkbox', { name: 'Shared game settings' });
    expect(shared).toBeChecked();
    fireEvent.click(shared);
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'update_instance_settings')?.args).toMatchObject({
        request: { payload: { instanceId: instance.id, ownGameSettings: true } },
      });
    });
  });

  it('shows Launcher skins off for an installation that has it off', () => {
    mockIPC(() => null);
    render(
      <Shown
        instance={instanceFixture({ launcherSkins: false, busy: true })}
        memory={snapshotFixture().memory}
      />,
    );
    const skins = screen.getByRole('checkbox', { name: 'Launcher skins' });
    expect(skins).not.toBeChecked();
    expect(skins).toBeDisabled();
  });

  it('sends a changed fullscreen with a new request ID after a lost answer', async () => {
    const saves: { requestId: string; fullscreen: boolean | undefined }[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'update_instance_settings') {
        const { request } = args as {
          request: { requestId: string; payload: { fullscreen?: boolean } };
        };
        saves.push({ requestId: request.requestId, fullscreen: request.payload.fullscreen });
        // The first answer is lost on the way (not a typed error).
        if (saves.length === 1) throw new Error('connection lost');
        return instanceFixture();
      }
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    render(<Shown instance={instanceFixture()} memory={snapshotFixture().memory} />);
    fireEvent.change(screen.getByLabelText('Minecraft arguments'), {
      target: { value: '--demo' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(saves).toHaveLength(1);
    });
    // The form takes changes again once the lost answer came back as a failure: until
    // then a press does nothing, and on a loaded runner that is a while.
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Save' })).not.toHaveAttribute('aria-disabled');
    });
    expect(screen.getByRole('alert')).toBeVisible();
    fireEvent.click(screen.getByRole('checkbox', { name: 'Start the game in fullscreen' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(saves).toHaveLength(2);
    });
    expect(saves[1]?.fullscreen).toBe(true);
    expect(saves[1]?.requestId).not.toBe(saves[0]?.requestId);
  });

  it('shows the bar only once something changed, and Discard puts it back', () => {
    mockIPC(() => null);
    render(
      <Shown
        instance={instanceFixture({ gameArguments: '--old' })}
        memory={snapshotFixture().memory}
      />,
    );
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();
    const args = screen.getByLabelText('Minecraft arguments');
    fireEvent.change(args, { target: { value: '--new' } });
    expect(screen.getByRole('status')).toHaveTextContent('Unsaved changes');
    fireEvent.click(screen.getByRole('button', { name: 'Discard' }));
    expect(args).toHaveValue('--old');
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();
    // Typed back to what is saved, nothing is left to save.
    fireEvent.change(args, { target: { value: '--x' } });
    fireEvent.change(args, { target: { value: '--old' } });
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();
  });

  it('sends only what was changed, and follows what the launcher changes meanwhile', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'update_instance_settings') return instanceFixture();
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const memory = snapshotFixture().memory;
    const { rerender } = render(<Shown instance={instanceFixture()} memory={memory} />);
    fireEvent.change(screen.getByLabelText('Minecraft arguments'), {
      target: { value: '--demo' },
    });
    // The launcher changes the memory meanwhile: the untouched field follows it.
    rerender(<Shown instance={instanceFixture({ maxHeapMib: 6144 })} memory={memory} />);
    expect(screen.getByLabelText('Memory')).toHaveValue(6144);
    expect(screen.getByLabelText('Minecraft arguments')).toHaveValue('--demo');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sentOf(calls)).toBeDefined();
    });
    const sent = sentOf(calls) ?? {};
    expect(sent).toMatchObject({ maxHeapMib: 6144, gameArguments: '--demo' });
    for (const untouched of [
      'memoryAuto',
      'fullscreen',
      'launcherSkins',
      'ownGameSettings',
      'graphics',
    ]) {
      expect(sent).not.toHaveProperty(untouched);
    }
  });

  it('puts the memory and the window back to the shared ones', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'update_instance_settings') return instanceFixture();
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const snapshot = snapshotFixture();
    const instance = instanceFixture({
      memoryAuto: false,
      resolution: { width: 1920, height: 720 },
    });
    render(<Shown instance={instance} memory={snapshot.memory} defaults={snapshot.settings} />);
    // Own values have the arrow, which names the shared value; shared ones say so.
    expect(screen.queryByText('Shared')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Reset to shared, 1280×720' }));
    expect(screen.getByLabelText('Window width')).toHaveValue(1280);
    expect(screen.getByLabelText('Window width')).toHaveFocus();
    expect(screen.queryByRole('button', { name: 'Reset to shared, 1280×720' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Reset to shared, automatic' }));
    expect(screen.queryByRole('button', { name: 'Reset: shared, automatic' })).toBeNull();
    expect(screen.getAllByText('Shared')).toHaveLength(2);
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sentOf(calls)).toMatchObject({
        memoryAuto: true,
        maxHeapMib: 4096,
        resolution: { width: 1280, height: 720 },
      });
    });
  });

  it('puts a fixed shared amount back as a number', () => {
    mockIPC(() => null);
    const snapshot = snapshotFixture();
    render(
      <Shown
        instance={instanceFixture({ memoryAuto: true })}
        memory={snapshot.memory}
        defaults={{ ...snapshot.settings, defaultMaxHeapMib: 6144 }}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Reset to shared, 6 GiB' }));
    expect(screen.getByLabelText('Memory')).toHaveValue(6144);
  });

  it('takes a typed amount of memory off automatic', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'update_instance_settings') return instanceFixture();
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const snapshot = snapshotFixture();
    render(
      <Shown
        instance={instanceFixture({ memoryAuto: true })}
        memory={snapshot.memory}
        defaults={snapshot.settings}
      />,
    );
    expect(screen.queryByRole('button', { name: 'Reset to shared, automatic' })).toBeNull();
    fireEvent.change(screen.getByLabelText('Memory'), {
      target: { value: '6144' },
    });
    expect(screen.getByRole('button', { name: 'Reset to shared, automatic' })).toBeVisible();
    // Enter in a field saves, as the bar's Save does.
    fireEvent.submit(screen.getByRole('form', { name: 'Installation settings' }));
    await waitFor(() => {
      expect(sentOf(calls)).toMatchObject({ maxHeapMib: 6144, memoryAuto: false });
    });
  });

  it('shows the recommendation for its mods and applies it on request', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'recommend_memory') {
        return { mib: 8192, workload: { kind: 'modded', mods: 330 }, wantedMib: null };
      }
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const instance = instanceFixture();
    render(<Shown instance={instance} memory={snapshotFixture().memory} />);
    expect(
      await screen.findByText('Recommended: 8192 MiB for a mod loader with 330 mods.'),
    ).toBeVisible();
    expect(calls.find((c) => c.cmd === 'recommend_memory')?.args).toEqual({
      instanceId: instance.id,
    });
    fireEvent.click(screen.getByRole('button', { name: 'Use recommended' }));
    expect(screen.getByLabelText('Memory')).toHaveValue(8192);
    expect(screen.queryByRole('button', { name: 'Use recommended' })).toBeNull();
  });

  it('chooses OpenGL or Vulkan only for a game that has both', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'update_instance_settings') return instanceFixture();
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const old = render(<Shown instance={instanceFixture()} memory={snapshotFixture().memory} />);
    expect(screen.queryByRole('radiogroup', { name: 'Graphics' })).toBeNull();
    old.unmount();
    const instance = instanceFixture({
      versionId: '26.3',
      graphics: { offered: true, last: 'vulkan' },
    });
    render(<Shown instance={instance} memory={snapshotFixture().memory} />);
    expect(screen.getByRole('radio', { name: 'Same as in game' })).toBeChecked();
    expect(screen.getByText('Last time: Vulkan')).toBeVisible();
    // Which mods need OpenGL waits behind the "?" of Graphics.
    expect(
      screen.queryByText('Iris before 1.12, Oculus and OptiFine only work on OpenGL'),
    ).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Help: Graphics' }));
    expect(
      screen.getByText('Iris before 1.12, Oculus and OptiFine only work on OpenGL'),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: 'OpenGL' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'update_instance_settings')?.args).toMatchObject({
        request: { payload: { instanceId: instance.id, graphics: 'opengl' } },
      });
    });
  });

  it("offers a phone's game Smoothest, and no Vulkan where the phone cannot", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'update_instance_settings') return instanceFixture();
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const fits = instanceFixture({
      versionId: '26.3',
      graphics: { phone: true, last: 'vulkan' },
    });
    const shown = render(<Shown instance={fits} memory={snapshotFixture().memory} />);
    expect(screen.getByRole('radio', { name: 'Smoothest' })).toBeChecked();
    expect(screen.getByRole('radio', { name: 'Vulkan' })).not.toBeDisabled();
    expect(screen.getByText('Now: Vulkan')).toBeVisible();
    expect(screen.queryByText('This phone doesn’t support Vulkan')).toBeNull();
    fireEvent.click(screen.getByRole('radio', { name: 'Vulkan' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sentOf(calls)).toMatchObject({ instanceId: fits.id, graphics: 'vulkan' });
    });
    shown.unmount();
    const unfit = instanceFixture({
      versionId: '26.3',
      graphics: { phone: true, phoneUnfit: true, last: 'opengl' },
    });
    render(<Shown instance={unfit} memory={snapshotFixture().memory} />);
    expect(screen.getByRole('radio', { name: 'Vulkan' })).toBeDisabled();
    expect(screen.getByText('This phone doesn’t support Vulkan')).toBeVisible();
    expect(screen.queryByText('Now: OpenGL')).toBeNull();
  });

  it('offers zink only where the launcher says so, and saves it (stage 8)', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'update_instance_settings') return instanceFixture();
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const none = render(<Shown instance={instanceFixture()} memory={snapshotFixture().memory} />);
    expect(screen.queryByRole('radio', { name: 'Zink' })).toBeNull();
    expect(screen.queryByRole('radio', { name: 'GL4ES' })).toBeNull();
    none.unmount();
    const usual = instanceFixture({ versionId: '1.21.4', zink: false, phoneRenderer: 'auto' });
    const shown = render(<Shown instance={usual} memory={snapshotFixture().memory} />);
    expect(screen.getByRole('radio', { name: 'Auto' })).toBeChecked();
    expect(screen.getByRole('radio', { name: 'MobileGlues' })).toBeInTheDocument();
    expect(screen.getByRole('radio', { name: 'GL4ES' })).toBeInTheDocument();
    expect(screen.queryByText(/Zink gives you full OpenGL 4\.6/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /Graphics/i }));
    expect(screen.getByRole('tooltip')).toHaveTextContent(/Zink gives you full OpenGL 4\.6/);
    // Picking zink first asks, and Cancel keeps Auto.
    fireEvent.click(screen.getByRole('radio', { name: 'Zink' }));
    expect(screen.getByRole('alertdialog')).toHaveTextContent(/runs slower with Zink/);
    expect(screen.getByRole('radio', { name: 'Auto' })).toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(screen.getByRole('radio', { name: 'Auto' })).toBeChecked();
    fireEvent.click(screen.getByRole('radio', { name: 'Zink' }));
    fireEvent.click(screen.getByRole('button', { name: 'Turn on Zink' }));
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(screen.getByRole('radio', { name: 'Zink' })).toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sentOf(calls)).toMatchObject({
        instanceId: usual.id,
        phoneRenderer: 'zink',
        zink: true,
      });
    });
    shown.unmount();
    render(
      <Shown
        instance={instanceFixture({ versionId: '1.21.4', zink: true })}
        memory={snapshotFixture().memory}
      />,
    );
    expect(screen.getByRole('radio', { name: 'Zink' })).toBeChecked();
  });

  it('offers built-in Android OpenGL renderers with non-blocking mismatch hints', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'update_instance_settings') return instanceFixture();
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const modern = instanceFixture({
      versionId: '1.21.4',
      javaMajor: 21,
      phoneRenderer: 'auto',
      zink: null,
    });
    const shown = render(<Shown instance={modern} memory={snapshotFixture().memory} />);
    expect(screen.queryByRole('radio', { name: 'Zink' })).toBeNull();
    // GL4ES gives OpenGL 2.1 only: 1.17 and newer ended on their first shader with it,
    // so such a game is not offered it.
    expect(screen.getByRole('radio', { name: 'MobileGlues' })).toBeVisible();
    expect(screen.queryByRole('radio', { name: 'GL4ES' })).toBeNull();
    shown.unmount();

    const old = instanceFixture({
      versionId: '1.12.2',
      javaMajor: 8,
      phoneRenderer: 'auto',
      zink: null,
    });
    const classic = render(<Shown instance={old} memory={snapshotFixture().memory} />);
    fireEvent.click(screen.getByRole('radio', { name: 'MobileGlues' }));
    expect(screen.getByText(/MobileGlues doesn’t support the older OpenGL 2\.1/)).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: 'GL4ES' }));
    expect(screen.queryByText(/MobileGlues doesn’t support the older OpenGL 2\.1/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sentOf(calls)).toMatchObject({ instanceId: old.id, phoneRenderer: 'gl4es' });
    });
    classic.unmount();

    // Hidden on 26.2+ where OpenGL/Vulkan selector is shown instead.
    const nextGen = render(
      <Shown
        instance={instanceFixture({
          versionId: '26.3',
          graphics: { phone: true },
          phoneRenderer: 'auto',
        })}
        memory={snapshotFixture().memory}
      />,
    );
    expect(screen.queryByRole('radio', { name: 'GL4ES' })).toBeNull();
    nextGen.unmount();
  });
});
