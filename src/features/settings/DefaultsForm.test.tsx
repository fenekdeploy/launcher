import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { ComponentProps } from 'react';
import { SaveGroup } from '../../components/SaveGroup';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { DefaultsForm as Form, FirstStartSettings } from './DefaultsForm';

/** The form under its section's bar. */
function DefaultsForm(props: ComponentProps<typeof Form>) {
  return (
    <SaveGroup>
      <Form {...props} />
    </SaveGroup>
  );
}

describe('DefaultsForm', () => {
  it('skips the accessibility screen by default and turns that off', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'set_app_settings') return snapshotFixture().settings;
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    render(<FirstStartSettings settings={snapshotFixture().settings} />);
    const toggle = screen.getByRole('switch', {
      name: 'Skip the accessibility screen on first launch',
    });
    expect(toggle).toBeChecked();
    expect(toggle).toHaveAccessibleDescription(/Ctrl\+B/);
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { skipAccessibilityScreen: false } },
      });
    });
  });

  it('saves defaults for new installations through the backend', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'set_app_settings') return snapshotFixture().settings;
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const snapshot = snapshotFixture();
    render(<DefaultsForm settings={snapshot.settings} memory={snapshot.memory} />);
    // Recommended per kind of installation until a fixed amount is chosen.
    expect(
      screen.getByRole('radio', { name: 'Recommended for each kind of installation' }),
    ).toBeChecked();
    expect(screen.queryByRole('spinbutton', { name: 'Maximum memory (MiB)' })).toBeNull();
    fireEvent.click(screen.getByRole('radio', { name: 'The same for every installation' }));
    fireEvent.change(screen.getByRole('spinbutton', { name: 'Maximum memory (MiB)' }), {
      target: { value: '6144' },
    });
    fireEvent.click(screen.getByRole('checkbox', { name: 'Start the game in fullscreen' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: {
          // Only what was changed goes.
          payload: { defaultMaxHeapMib: 6144, defaultFullscreen: true },
        },
      });
    });
    expect(await screen.findByText('Saved')).toBeVisible();
  });

  it("refuses a fixed memory that is empty or off this computer's scale, and saves nothing", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'set_app_settings') return snapshotFixture().settings;
      return null;
    });
    const snapshot = snapshotFixture();
    const policy = snapshot.memory.policy;
    if (policy === null) throw new Error('the fixture has a memory policy');
    render(<DefaultsForm settings={snapshot.settings} memory={snapshot.memory} />);
    fireEvent.click(screen.getByRole('radio', { name: 'The same for every installation' }));
    const field = screen.getByRole('spinbutton', { name: 'Maximum memory (MiB)' });
    const refusal = `On this computer, maximum memory must be between ${String(policy.minHeapMib)} and ${String(policy.maxHeapMib)} MiB.`;
    for (const value of ['', '0', String(policy.maxHeapMib + 1)]) {
      fireEvent.change(field, { target: { value } });
      fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      expect(await screen.findByText(refusal)).toBeVisible();
    }
    expect(calls.filter((c) => c.cmd === 'set_app_settings')).toEqual([]);
    fireEvent.change(field, { target: { value: String(policy.minHeapMib) } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { defaultMaxHeapMib: policy.minHeapMib } },
      });
    });
    expect(screen.queryByText(refusal)).toBeNull();
  });

  it('names the installations with their own values and makes them shared on Save', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'make_instances_shared') return { changed: 1, busy: 1 };
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const snapshot = snapshotFixture();
    const shared = { memory: true, resolution: true, fullscreen: true, console: true };
    const long = 'وضع البقاء'.repeat(12);
    const instances = [
      instanceFixture({ displayName: 'Plain', shared }),
      instanceFixture({ displayName: long, shared: { ...shared, resolution: false } }),
      instanceFixture({ displayName: 'Mods', shared: { ...shared, memory: false } }),
      instanceFixture({ displayName: 'Big', shared: { ...shared, memory: false } }),
      // From a core before read from its values.
      instanceFixture({ displayName: 'Old', memoryAuto: true, fullscreen: true }),
    ];
    render(
      <DefaultsForm settings={snapshot.settings} memory={snapshot.memory} instances={instances} />,
    );
    expect(screen.getByText('2 installations have their own values')).toHaveAttribute(
      'title',
      'Mods, Big',
    );
    expect(screen.getByText(`“${long}” has its own value`)).toBeVisible();
    expect(screen.getByText('“Old” has its own value')).toBeVisible();
    const window = () => screen.getAllByRole('button', { name: 'Make shared' })[1] as HTMLElement;
    expect(screen.getAllByRole('button', { name: 'Make shared' })).toHaveLength(3);
    fireEvent.click(window());
    expect(screen.getByText('Will be shared after you save')).toBeVisible();
    // Nothing is sent before Save, and Discard takes it back.
    expect(calls.some((c) => c.cmd === 'make_instances_shared')).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'Discard' }));
    expect(screen.queryByText('Will be shared after you save')).toBeNull();
    fireEvent.click(window());
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'make_instances_shared')?.args).toMatchObject({
        request: { payload: { setting: 'resolution' } },
      });
    });
    // No settings changed: only the installations.
    expect(calls.some((c) => c.cmd === 'set_app_settings')).toBe(false);
    expect(
      await screen.findByText(
        '1 installation is busy, so it kept its own value. Try again once they’re free.',
      ),
    ).toBeVisible();
  });

  it('shares compatibility mode only where the computer can take it', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'set_app_settings') return snapshotFixture().settings;
      if (cmd === 'make_instances_shared') return { changed: 1, busy: 0 };
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const snapshot = snapshotFixture();
    const { unmount } = render(
      <DefaultsForm
        settings={{ ...snapshot.settings, defaultCompat: null }}
        memory={snapshot.memory}
      />,
    );
    expect(screen.queryByRole('checkbox', { name: /Compatibility mode/ })).toBeNull();
    unmount();
    const shared = {
      memory: true,
      resolution: true,
      fullscreen: true,
      console: true,
      compat: true,
    };
    render(
      <DefaultsForm
        settings={{ ...snapshot.settings, defaultCompat: false }}
        memory={snapshot.memory}
        instances={[
          instanceFixture({ displayName: 'Plain', shared }),
          instanceFixture({
            displayName: 'Old card',
            compat: { on: true },
            shared: { ...shared, compat: false },
          }),
        ]}
      />,
    );
    expect(screen.getByText('“Old card” has its own value')).toBeVisible();
    fireEvent.click(screen.getByRole('checkbox', { name: /Compatibility mode/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Make shared' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'make_instances_shared')?.args).toMatchObject({
        request: { payload: { setting: 'compat' } },
      });
    });
    expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
      request: { payload: { defaultCompat: true } },
    });
  });

  it('shares the game resolution on a phone only', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'set_app_settings') return snapshotFixture().settings;
      if (cmd === 'make_instances_shared') return { changed: 1, busy: 0 };
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const snapshot = snapshotFixture();
    const { unmount } = render(
      <DefaultsForm settings={snapshot.settings} memory={snapshot.memory} />,
    );
    // A computer's game has a window: no phone resolution there.
    expect(screen.queryByRole('switch', { name: /Match to this phone/ })).toBeNull();
    unmount();
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    try {
      const shared = {
        memory: true,
        resolution: true,
        fullscreen: true,
        console: true,
        compat: true,
        phoneResolution: true,
      };
      render(
        <DefaultsForm
          settings={snapshot.settings}
          memory={{ ...snapshot.memory, phoneResolutionAuto: 60 }}
          instances={[
            instanceFixture({ displayName: 'Plain', shared }),
            instanceFixture({
              displayName: 'Sharp',
              phoneResolution: 100,
              shared: { ...shared, phoneResolution: false },
            }),
          ]}
        />,
      );
      expect(screen.getByText('“Sharp” has its own value')).toBeVisible();
      // A phone's game fills the screen: no window size there.
      expect(screen.queryAllByRole('spinbutton')).toHaveLength(0);
      const auto = screen.getByRole('switch', { name: /Match to this phone/ });
      expect(auto).toBeChecked();
      const scale = screen.getByRole('slider');
      expect(scale).toBeDisabled();
      fireEvent.click(auto);
      expect(scale).toBeEnabled();
      fireEvent.change(scale, { target: { value: '55' } });
      fireEvent.click(screen.getByRole('button', { name: 'Make shared' }));
      fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() => {
        expect(calls.find((c) => c.cmd === 'make_instances_shared')?.args).toMatchObject({
          request: { payload: { setting: 'phoneResolution' } },
        });
      });
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { defaultPhoneResolution: 55 } },
      });
    } finally {
      agent.mockRestore();
    }
  });

  it('goes back to the recommendation per kind of installation', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'set_app_settings') return snapshotFixture().settings;
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const snapshot = snapshotFixture();
    render(
      <DefaultsForm
        settings={{ ...snapshot.settings, defaultMaxHeapMib: 5120 }}
        memory={snapshot.memory}
      />,
    );
    expect(screen.getByRole('spinbutton', { name: 'Maximum memory (MiB)' })).toHaveValue(5120);
    fireEvent.click(
      screen.getByRole('radio', { name: 'Recommended for each kind of installation' }),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { defaultMaxHeapMib: 0 } },
      });
    });
  });

  it('keeps the fields as sent while they are saved', async () => {
    let answer: (value: unknown) => void = () => undefined;
    const saves: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'set_app_settings') {
        saves.push(args);
        return new Promise((done) => {
          answer = done;
        });
      }
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const snapshot = snapshotFixture();
    render(<DefaultsForm settings={snapshot.settings} memory={snapshot.memory} />);
    fireEvent.change(screen.getByLabelText('Window width'), { target: { value: '1600' } });
    const save = screen.getByRole('button', { name: 'Save' });
    save.focus();
    fireEvent.click(save);
    await waitFor(() => {
      expect(save).toHaveAttribute('aria-disabled', 'true');
    });
    expect(save).toHaveFocus();
    // Nothing changes until the answer, and a second press sends nothing more.
    expect(screen.getByLabelText('Window width')).toHaveAttribute('readonly');
    fireEvent.click(screen.getByRole('checkbox', { name: 'Start the game in fullscreen' }));
    expect(
      screen.getByRole('checkbox', { name: 'Start the game in fullscreen' }),
    ).not.toBeChecked();
    fireEvent.click(screen.getByRole('radio', { name: 'The same for every installation' }));
    expect(screen.queryByRole('spinbutton', { name: 'Maximum memory (MiB)' })).toBeNull();
    fireEvent.click(save);
    expect(saves).toHaveLength(1);
    answer(snapshotFixture().settings);
    expect(await screen.findByText('Saved')).toBeVisible();
    expect(screen.getByLabelText('Window width')).not.toHaveAttribute('readonly');
  });

  it("puts the window and the memory back to the launcher's own defaults", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    const snapshot = snapshotFixture();
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'settings_defaults') return snapshot.settings;
      if (cmd === 'set_app_settings') return snapshot.settings;
      if (cmd === 'get_app_snapshot') return snapshot;
      return null;
    });
    render(
      <DefaultsForm
        settings={{
          ...snapshot.settings,
          defaultMaxHeapMib: 5120,
          defaultResolution: { width: 1920, height: 720 },
        }}
        memory={snapshot.memory}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Reset to 1280' }));
    expect(screen.queryByRole('button', { name: 'Reset to 720' })).toBeNull();
    fireEvent.click(
      screen.getByRole('button', { name: 'Reset to Recommended for each kind of installation' }),
    );
    expect(
      screen.getByRole('radio', { name: 'Recommended for each kind of installation' }),
    ).toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: {
          payload: { defaultMaxHeapMib: 0, defaultResolution: { width: 1280, height: 720 } },
        },
      });
    });
    const payload = (
      calls.find((c) => c.cmd === 'set_app_settings')?.args as {
        request: { payload: object };
      }
    ).request.payload;
    expect(payload).not.toHaveProperty('defaultFullscreen');
  });
});
