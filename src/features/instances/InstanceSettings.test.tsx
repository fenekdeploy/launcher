import { createRef } from 'react';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { InstanceSummary } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { noteOnboarding } from '../../lib/onboarding';
import { LeaveDialog } from '../../app/LeaveDialog';
import { InstanceSettings } from './InstanceSettings';

const memory = snapshotFixture().memory;
const fabric = instanceFixture({
  displayName: 'Shaders',
  loader: { kind: 'fabric', version: '0.16.9' },
  java: { provider: 'mojang', major: 21, release: '21.0.5' },
});

function backend(answer: (cmd: string, args: unknown) => unknown = () => null) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    const answered = answer(cmd, args);
    if (answered !== null) return answered;
    if (cmd === 'list_loader_versions') {
      return [
        { id: '0.16.10', label: '0.16.10', stable: true, recommended: true },
        { id: '0.16.9', label: '0.16.9', stable: true, recommended: false },
      ];
    }
    return null;
  });
  return calls;
}

function show(instance: InstanceSummary, queued = false) {
  const props = { memory, queued, headingRef: createRef<HTMLHeadingElement>(), onBack: vi.fn() };
  const view = render(<InstanceSettings instance={instance} {...props} />);
  return {
    ...view,
    update: (next: InstanceSummary) => {
      view.rerender(<InstanceSettings instance={next} {...props} />);
    },
  };
}

const sent = (calls: { cmd: string; args: unknown }[], cmd: string) =>
  calls
    .filter((c) => c.cmd === cmd)
    .map((c) => (c.args as { request: { payload: unknown } }).request.payload);

describe('InstanceSettings', () => {
  it('says what the sandbox does the first time it is turned on, then turns it on at once', async () => {
    const calls = backend();
    noteOnboarding({ welcomeDone: true, checklist: false, done: [], hintsSeen: [] });
    const closed = instanceFixture({ sandbox: { on: false, offline: false, support: 'full' } });
    show(closed);
    fireEvent.click(screen.getByRole('switch', { name: /Sandbox/ }));
    let dialog = within(await screen.findByRole('dialog', { name: 'Turn on the sandbox?' }));
    expect(dialog.getByText('Play as usual')).toBeVisible();
    // "Not now" leaves the switch as it was.
    fireEvent.click(dialog.getByRole('button', { name: 'Not now' }));
    expect(screen.getByRole('switch', { name: /Sandbox/ })).not.toBeChecked();

    fireEvent.click(screen.getByRole('switch', { name: /Sandbox/ }));
    dialog = within(await screen.findByRole('dialog'));
    fireEvent.click(dialog.getByRole('button', { name: 'Turn on' }));
    expect(screen.getByRole('switch', { name: /Sandbox/ })).toBeChecked();
    await waitFor(() => {
      expect(sent(calls, 'set_app_settings')).toEqual([{ onboarding: { hintSeen: 'sandbox' } }]);
    });
    // Read once: off and on again without the dialog.
    fireEvent.click(screen.getByRole('switch', { name: /Sandbox/ }));
    fireEvent.click(screen.getByRole('switch', { name: /Sandbox/ }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByRole('switch', { name: /Sandbox/ })).toBeChecked();
    noteOnboarding(null);
  });

  it('sends only what changed when Save is pressed, names as text', async () => {
    const calls = backend();
    const { update } = show(fabric);
    const save = screen.getByRole('button', { name: 'Save' });
    expect(save).toHaveAttribute('aria-disabled', 'true');
    expect(screen.getByText('No changes')).toBeVisible();

    const junk = '<img src=x onerror=alert(1)>';
    fireEvent.change(screen.getByRole('textbox', { name: 'Name' }), { target: { value: junk } });
    fireEvent.change(screen.getByRole('slider', { name: 'Memory' }), {
      target: { value: '6144' },
    });
    expect(screen.getByText('2 changes')).toBeVisible();
    // The summary shows the new amount and the old one; markup stays text.
    const summary = screen.getByRole('complementary', { name: 'Settings summary' });
    expect(within(summary).getByText('6 GiB')).toBeVisible();
    expect(within(summary).getByText('Was 4 GiB')).toBeVisible();
    expect(within(summary).getByText(junk)).toBeVisible();
    expect(document.querySelector('img[src="x"]')).toBeNull();

    fireEvent.click(save);
    await waitFor(() => {
      expect(sent(calls, 'update_instance_settings')).toHaveLength(1);
    });
    expect(sent(calls, 'rename_instance')).toEqual([{ instanceId: fabric.id, displayName: junk }]);
    expect(sent(calls, 'update_instance_settings')[0]).toMatchObject({
      maxHeapMib: 6144,
      resolution: { width: 1280, height: 720 },
      fullscreen: false,
      launcherSkins: true,
    });
    // The phone's resolution goes only when it changed.
    expect(sent(calls, 'update_instance_settings')[0]).not.toHaveProperty('phoneResolution');
    for (const untouched of ['set_instance_icon', 'set_instance_java', 'set_instance_loader']) {
      expect(sent(calls, untouched)).toEqual([]);
    }
    update({ ...fabric, displayName: junk, maxHeapMib: 6144 });
    expect(await screen.findByText('Saved.')).toBeVisible();
  });

  it('lets the launcher choose the memory before each launch, or keeps a number', async () => {
    const calls = backend((cmd) =>
      cmd === 'recommend_memory'
        ? { mib: 6144, workload: { kind: 'modded', mods: 80 }, wantedMib: null }
        : null,
    );
    const { update } = show(fabric);
    const auto = screen.getByRole('switch', { name: /Choose automatically/ });
    expect(auto).not.toBeChecked();
    fireEvent.click(auto);
    // The slider shows what it chooses now and waits.
    const slider = screen.getByRole('slider', { name: 'Memory' });
    await waitFor(() => {
      expect(slider).toHaveValue('6144');
    });
    expect(slider).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'update_instance_settings')).toHaveLength(1);
    });
    // The number kept for later stays as it was.
    expect(sent(calls, 'update_instance_settings')[0]).toMatchObject({
      maxHeapMib: fabric.maxHeapMib,
      memoryAuto: true,
    });
    const chosen = { ...fabric, memoryAuto: true };
    update(chosen);
    // Turned off again: the number starts from what it chose.
    fireEvent.click(screen.getByRole('switch', { name: /Choose automatically/ }));
    expect(screen.getByRole('slider', { name: 'Memory' })).toHaveValue('6144');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'update_instance_settings')).toHaveLength(2);
    });
    expect(sent(calls, 'update_instance_settings')[1]).toMatchObject({
      maxHeapMib: 6144,
      memoryAuto: false,
    });
  });

  it('sets the game resolution on a phone in place of the launch window', async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    vi.spyOn(window, 'devicePixelRatio', 'get').mockReturnValue(2.5);
    vi.spyOn(window.screen, 'width', 'get').mockReturnValue(432);
    vi.spyOn(window.screen, 'height', 'get').mockReturnValue(960);
    try {
      const calls = backend();
      const props = {
        memory: { ...memory, phoneResolutionAuto: 75 },
        queued: false,
        headingRef: createRef<HTMLHeadingElement>(),
        onBack: vi.fn(),
      };
      const view = render(<InstanceSettings instance={fabric} {...props} />);
      // The game fills a phone's screen: no window size, no fullscreen, no console.
      expect(screen.queryByRole('spinbutton', { name: 'Width' })).toBeNull();
      expect(
        screen.queryByRole('checkbox', { name: 'Open the console when the game starts' }),
      ).toBeNull();
      const auto = screen.getByRole('switch', { name: /Match to this phone/ });
      expect(auto).toBeChecked();
      const slider = screen.getByRole('slider', { name: 'Game resolution' });
      expect(slider).toBeDisabled();
      expect(slider).toHaveValue('75');
      expect(screen.getByText(/1800 × 810 of 2400 × 1080/)).toBeVisible();

      fireEvent.click(auto);
      expect(slider).toBeEnabled();
      fireEvent.change(slider, { target: { value: '60' } });
      expect(screen.getByText(/1440 × 648 of 2400 × 1080/)).toBeVisible();
      const summary = screen.getByRole('complementary', { name: 'Settings summary' });
      expect(within(summary).getByText('60%')).toBeVisible();
      expect(within(summary).getByText('Was 75% for this phone')).toBeVisible();
      fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() => {
        expect(sent(calls, 'update_instance_settings')).toHaveLength(1);
      });
      expect(sent(calls, 'update_instance_settings')[0]).toMatchObject({ phoneResolution: 60 });
      view.rerender(<InstanceSettings instance={{ ...fabric, phoneResolution: 60 }} {...props} />);
      expect(await screen.findByText('Saved.')).toBeVisible();
    } finally {
      vi.restoreAllMocks();
    }
  });

  it('takes a change made elsewhere while open and never writes it back', async () => {
    const calls = backend();
    const fixed = { ...fabric, memoryAuto: false, maxHeapMib: 4096 };
    const { update } = show(fixed);
    // The crash window raises the memory while the page is open.
    update({ ...fixed, maxHeapMib: 6144 });
    expect(screen.queryByText('1 change')).toBeNull();
    fireEvent.click(
      screen.getByRole('checkbox', { name: 'Open the console when the game starts' }),
    );
    expect(screen.getByText('1 change')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'update_instance_settings')).toHaveLength(1);
    });
    expect(sent(calls, 'update_instance_settings')[0]).toMatchObject({
      maxHeapMib: 6144,
      openConsole: true,
    });
  });

  it('shows no change once the core saved a value in its own form', async () => {
    const calls = backend();
    const argued = { ...fabric, gameArguments: '--fullscreen' };
    const { update } = show(argued);
    fireEvent.change(screen.getByLabelText('Minecraft arguments'), {
      target: { value: '  --demo  ' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'update_instance_settings')).toHaveLength(1);
    });
    update({ ...argued, gameArguments: '--demo' });
    await waitFor(() => {
      expect(screen.queryByText('1 change')).toBeNull();
    });
  });

  it('opens the console with the game when asked', async () => {
    const calls = backend();
    const { update } = show(fabric);
    const console = screen.getByRole('checkbox', { name: 'Open the console when the game starts' });
    expect(console).not.toBeChecked();
    fireEvent.click(console);
    expect(screen.getByText('1 change')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'update_instance_settings')).toHaveLength(1);
    });
    expect(sent(calls, 'update_instance_settings')[0]).toMatchObject({ openConsole: true });
    update({ ...fabric, openConsole: true });
    expect(await screen.findByText('Saved.')).toBeVisible();
    expect(console).toBeChecked();
  });

  it('turns Retina off only on a Mac, sending only that', async () => {
    const calls = backend();
    const { unmount } = show(fabric);
    expect(screen.queryByRole('checkbox', { name: /Retina sharpness/ })).toBeNull();
    unmount();
    const { update } = show({ ...fabric, retina: true });
    const retina = screen.getByRole('checkbox', { name: /Retina sharpness/ });
    expect(retina).toBeChecked();
    fireEvent.click(retina);
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'update_instance_settings')).toHaveLength(1);
    });
    expect(sent(calls, 'update_instance_settings')[0]).toMatchObject({ retina: false });
    update({ ...fabric, retina: false });
    expect(await screen.findByText('Saved.')).toBeVisible();
    expect(retina).not.toBeChecked();
  });

  it('names it in Windows words on a scaled Windows screen', () => {
    backend();
    show({ ...fabric, retina: true, retinaScale: 200 });
    expect(screen.getByRole('checkbox', { name: /Full screen sharpness/ })).toBeChecked();
    expect(screen.queryByRole('checkbox', { name: /Retina sharpness/ })).toBeNull();
  });

  it('turns compatibility mode on only where the computer can take it', async () => {
    const calls = backend();
    const { unmount } = show(fabric);
    expect(screen.queryByRole('checkbox', { name: /Compatibility mode/ })).toBeNull();
    unmount();
    show({ ...fabric, compat: {} });
    const box = screen.getByRole('checkbox', { name: /Compatibility mode/ });
    expect(box).not.toBeChecked();
    fireEvent.click(box);
    expect(screen.getByText('1 change')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'update_instance_settings')).toHaveLength(1);
    });
    expect(sent(calls, 'update_instance_settings')[0]).toMatchObject({ compat: true });
  });

  it('says when the launcher turned compatibility mode on itself', () => {
    backend();
    show({ ...fabric, compat: { on: true, by: 'check' } });
    expect(screen.getByText(/The launcher turned this on because/)).toBeVisible();
    fireEvent.click(screen.getByRole('checkbox', { name: /Compatibility mode/ }));
    expect(screen.queryByText(/The launcher turned this on because/)).toBeNull();
  });

  it('leaves compatibility mode out of a save that did not change it', async () => {
    const calls = backend();
    show({ ...fabric, compat: { on: true } });
    expect(screen.getByRole('checkbox', { name: /Compatibility mode/ })).toBeChecked();
    fireEvent.click(screen.getByRole('checkbox', { name: 'Start in fullscreen' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'update_instance_settings')).toHaveLength(1);
    });
    expect(sent(calls, 'update_instance_settings')[0]).not.toHaveProperty('compat');
  });

  it('puts every change back with Undo', () => {
    backend();
    show(fabric);
    const fullscreen = screen.getByRole('checkbox', { name: 'Start in fullscreen' });
    fireEvent.click(fullscreen);
    fireEvent.click(screen.getByRole('switch', { name: /Launcher skins/ }));
    expect(screen.getByText('2 changes')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    expect(fullscreen).not.toBeChecked();
    expect(screen.getByRole('switch', { name: /Launcher skins/ })).toBeChecked();
    expect(screen.getByText('No changes')).toBeVisible();
  });

  it('holds Save while a field is out of bounds', () => {
    const calls = backend();
    show(fabric);
    const width = screen.getByRole('spinbutton', { name: 'Window width' });
    fireEvent.change(width, { target: { value: '99999' } });
    expect(width).toHaveAttribute('aria-invalid', 'true');
    expect(
      screen.getByText(/Width must be 640–7680 pixels and height must be 480–4320 pixels/),
    ).toBeVisible();
    expect(screen.getByText('Please fix the marked fields')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Name' }), { target: { value: '  ' } });
    expect(screen.getByText('The name must be 1 to 64 characters long.')).toBeVisible();
    expect(
      calls.filter(
        (c) =>
          c.cmd !== 'list_loader_versions' &&
          c.cmd !== 'inspect_instance' &&
          c.cmd !== 'recommend_memory' &&
          c.cmd !== 'list_screenshots' &&
          c.cmd !== 'instance_jar_mods' &&
          c.cmd !== 'advanced_launch' &&
          c.cmd !== 'set_unsaved_settings',
      ),
    ).toEqual([]);
  });

  it('offers no "is out" for a version older than the installed one', async () => {
    backend((cmd) =>
      cmd === 'list_loader_versions'
        ? [
            { id: '0.17.0', label: '0.17.0', stable: true, recommended: false },
            { id: '0.16.10', label: '0.16.10', stable: true, recommended: true },
          ]
        : null,
    );
    show({ ...fabric, loader: { kind: 'fabric', version: '0.17.0' } });
    const select = await screen.findByRole('combobox', { name: 'Fabric version' });
    await within(select).findByRole('option', { name: /0\.16\.10/ });
    expect(screen.queryByRole('button', { name: '0.16.10 is out' })).toBeNull();
  });

  it('installs another loader version after saving it, unless an install waits', async () => {
    const calls = backend();
    show(fabric);
    const select = await screen.findByRole('combobox', { name: 'Fabric version' });
    await within(select).findByRole('option', { name: /0\.16\.10/ });
    // A newer version is offered by itself.
    fireEvent.click(screen.getByRole('button', { name: '0.16.10 is out' }));
    expect(select).toHaveValue('fabric:0.16.10');
    expect(screen.getByText(/may not work with/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'install_instance')).toBe(true);
    });
    expect(sent(calls, 'set_instance_loader')).toEqual([
      { instanceId: fabric.id, version: '0.16.10', withoutCopy: false },
    ]);

    const waiting = backend();
    show({ ...fabric, id: 'queued' }, true);
    const second = (await screen.findAllByRole('combobox', { name: 'Fabric version' }))[1];
    await within(second as HTMLElement).findByRole('option', { name: /0\.16\.10/ });
    fireEvent.change(second as HTMLElement, { target: { value: 'fabric:0.16.10' } });
    fireEvent.click(screen.getAllByRole('button', { name: 'Save' })[1] as HTMLElement);
    await waitFor(() => {
      expect(sent(waiting, 'set_instance_loader')).toHaveLength(1);
    });
    expect(waiting.some((c) => c.cmd === 'install_instance')).toBe(false);
  });

  it('lets Forge and Cleanroom trade places on 1.12.2', async () => {
    const forge = instanceFixture({
      id: 'old',
      displayName: 'Pack',
      versionId: '1.12.2',
      loader: { kind: 'forge', version: '1.12.2-14.23.5.2860' },
    });
    const calls = backend((cmd, args) => {
      if (cmd !== 'list_loader_versions') return null;
      const kind = (args as { kind: string }).kind;
      return kind === 'cleanroom'
        ? [{ id: '0.7.14-alpha', label: '0.7.14-alpha', stable: true, recommended: true }]
        : [
            {
              id: '1.12.2-14.23.5.2860',
              label: '14.23.5.2860',
              stable: true,
              recommended: true,
            },
          ];
    });
    show(forge);
    const select = await screen.findByRole('combobox', { name: 'Forge version' });
    const option = await within(select).findByRole('option', { name: /0\.7\.14-alpha/ });
    expect(option.closest('optgroup')).toHaveAttribute('label', 'Cleanroom');
    expect(screen.getByText(/Cleanroom is in the list too/)).toBeVisible();
    fireEvent.change(select, { target: { value: 'cleanroom:0.7.14-alpha' } });
    // In the warning and in the summary, named by its own loader.
    expect(screen.getAllByText(/Cleanroom 0\.7\.14-alpha/)).toHaveLength(2);
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'set_instance_loader')).toEqual([
        {
          instanceId: 'old',
          version: '0.7.14-alpha',
          withoutCopy: false,
          kind: 'cleanroom',
        },
      ]);
    });

    // Elsewhere nothing else is offered.
    const plain = backend();
    show({ ...fabric, id: 'plain' });
    const fabricSelect = (await screen.findAllByRole('combobox', { name: 'Fabric version' }))[0];
    await within(fabricSelect as HTMLElement).findByRole('option', { name: /0\.16\.10/ });
    expect(within(fabricSelect as HTMLElement).queryAllByRole('group')).toHaveLength(1);
    expect(plain.filter((c) => c.cmd === 'list_loader_versions')).toHaveLength(1);
  });

  it('runs Forge on 1.7.10 with lwjgl3ify by a switch under its version', async () => {
    const forge = instanceFixture({
      id: 'gtnh',
      displayName: 'Pack',
      versionId: '1.7.10',
      loader: { kind: 'forge', version: '1.7.10-10.13.4.1614-1.7.10' },
    });
    const answer = (cmd: string, args: unknown) => {
      if (cmd !== 'list_loader_versions') return null;
      return (args as { kind: string }).kind === 'lwjgl3ify'
        ? [
            { id: '3.0.33', label: '3.0.33', stable: true, recommended: false },
            { id: '3.1.0', label: '3.1.0', stable: true, recommended: true },
          ]
        : [
            {
              id: '1.7.10-10.13.4.1614-1.7.10',
              label: '10.13.4.1614',
              stable: true,
              recommended: true,
            },
          ];
    };
    const calls = backend(answer);
    show(forge);
    const turn = await screen.findByRole('switch', { name: 'New Java 25 (lwjgl3ify)' });
    expect(turn).not.toBeChecked();
    const select = screen.getByRole('combobox', { name: 'Forge version' });
    // One group: lwjgl3ify is not offered as a second loader in the list.
    expect(within(select).getAllByRole('group')).toHaveLength(1);
    expect(within(select).queryByRole('option', { name: /3\.1\.0/ })).toBeNull();
    fireEvent.click(turn);
    expect(turn).toBeChecked();
    // Its newest recommended build, and the list is now lwjgl3ify's.
    expect(select).toHaveValue('lwjgl3ify:3.1.0');
    expect(within(select).getByRole('option', { name: /3\.0\.33/ })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'set_instance_loader')).toEqual([
        { instanceId: 'gtnh', version: '3.1.0', withoutCopy: false, kind: 'lwjgl3ify' },
      ]);
    });

    // Turned off again: Forge's own version, as it was.
    cleanup();
    const back = backend(answer);
    show({ ...forge, id: 'back', loader: { kind: 'lwjgl3ify', version: '3.1.0' } });
    const on = await screen.findByRole('switch', { name: 'New Java 25 (lwjgl3ify)' });
    expect(on).toBeChecked();
    expect(screen.getAllByText(/Forge \+ lwjgl3ify/)[0]).toBeVisible();
    fireEvent.click(on);
    expect(screen.getByRole('combobox', { name: /version/ })).toHaveValue(
      'forge:1.7.10-10.13.4.1614-1.7.10',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(back, 'set_instance_loader')).toEqual([
        {
          instanceId: 'back',
          version: '1.7.10-10.13.4.1614-1.7.10',
          withoutCopy: false,
          kind: 'forge',
        },
      ]);
    });
  });

  it('offers the lwjgl3ify switch on a phone too', async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    try {
      const calls = backend();
      show(
        instanceFixture({
          id: 'phone',
          versionId: '1.7.10',
          loader: { kind: 'forge', version: '1.7.10-10.13.4.1614-1.7.10' },
        }),
      );
      await screen.findByRole('combobox', { name: 'Forge version' });
      await waitFor(() => {
        expect(calls.filter((c) => c.cmd === 'list_loader_versions')).toHaveLength(2);
      });
      expect(await screen.findByRole('switch', { name: 'New Java 25 (lwjgl3ify)' })).toBeVisible();
    } finally {
      vi.restoreAllMocks();
    }
  });

  it('asks before using an own Java with warnings', async () => {
    const calls = backend((cmd) =>
      cmd === 'check_java'
        ? {
            path: '/opt/java8/bin/java',
            javaVersion: '1.8.0_402',
            major: 8,
            vendor: null,
            arch: 'x86_64',
            requiredMajor: 21,
            issues: ['older'],
          }
        : null,
    );
    show(fabric);
    fireEvent.click(screen.getByRole('radio', { name: 'My own Java on this computer' }));
    expect(screen.getByText('Please fix the marked fields')).toBeVisible();
    fireEvent.change(screen.getByRole('textbox', { name: 'Path to the Java program' }), {
      target: { value: '/opt/java8/bin/java' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/older than Java 21/)).toBeVisible();
    expect(sent(calls, 'set_instance_java')).toEqual([]);
    fireEvent.click(screen.getByRole('button', { name: 'Use anyway' }));
    await waitFor(() => {
      expect(sent(calls, 'set_instance_java')).toEqual([
        {
          instanceId: fabric.id,
          java: { kind: 'custom', path: '/opt/java8/bin/java' },
          jvmArguments: '',
          acceptIssues: true,
        },
      ]);
    });
  });

  it('closes the world pictures with Close, and names the picture buttons by pointer', async () => {
    backend((cmd) => (cmd === 'worlds_importable' ? [] : null));
    show(fabric);
    const own = screen.getByRole('button', { name: 'Your own picture' });
    expect(own.getAttribute('title')).toMatch(/^Your own picture\. /);
    fireEvent.click(screen.getByRole('button', { name: 'A picture from one of the worlds' }));
    const dialog = await screen.findByRole('dialog', { name: 'A picture from one of the worlds' });
    expect(within(dialog).getByText(/no worlds/i)).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('saves a chosen picture on a chosen ground', async () => {
    const calls = backend();
    show(fabric);
    fireEvent.click(screen.getByRole('radio', { name: 'Pickaxe' }));
    fireEvent.click(screen.getByRole('button', { name: 'Blue' }));
    expect(screen.getByText('1 change')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'set_instance_icon')).toEqual([
        { instanceId: fabric.id, icon: { kind: 'art', key: 'pickaxe', ground: '#dde9f6' } },
      ]);
    });
  });
});

describe('InstanceSettings shared values', () => {
  it('says which groups are shared and puts own ones back to the shared values', async () => {
    const calls = backend((cmd) => (cmd === 'update_instance_settings' ? instanceFixture() : null));
    const defaults = { ...snapshotFixture().settings, defaultMaxHeapMib: 6144 };
    const props = {
      memory,
      queued: false,
      headingRef: createRef<HTMLHeadingElement>(),
      onBack: vi.fn(),
    };
    render(
      <InstanceSettings
        instance={instanceFixture({ memoryAuto: true, resolution: { width: 1600, height: 900 } })}
        defaults={defaults}
        {...props}
      />,
    );
    // Own memory (auto under a shared 6 GiB) and own window: arrows, no tag.
    expect(screen.queryByText('Shared')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Reset to shared, 6 GiB' }));
    fireEvent.click(screen.getByRole('button', { name: 'Reset to shared, 1280×720' }));
    expect(screen.getAllByText('Shared')).toHaveLength(2);
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(sent(calls, 'update_instance_settings').at(-1)).toMatchObject({
        maxHeapMib: 6144,
        memoryAuto: false,
        resolution: { width: 1280, height: 720 },
      });
    });
  });

  it("puts a phone's own resolution back to the shared one", async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    try {
      const calls = backend((cmd) =>
        cmd === 'update_instance_settings' ? instanceFixture() : null,
      );
      const defaults = { ...snapshotFixture().settings, defaultPhoneResolution: 60 };
      render(
        <InstanceSettings
          instance={instanceFixture({ phoneResolution: 'auto' })}
          defaults={defaults}
          memory={{ ...memory, phoneResolutionAuto: 100 }}
          queued={false}
          headingRef={createRef<HTMLHeadingElement>()}
          onBack={vi.fn()}
        />,
      );
      fireEvent.click(screen.getByRole('button', { name: 'Reset to shared, 60%' }));
      expect(screen.getByRole('slider', { name: 'Game resolution' })).toHaveValue('60');
      fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() => {
        expect(sent(calls, 'update_instance_settings').at(-1)).toMatchObject({
          phoneResolution: 60,
        });
      });
    } finally {
      vi.restoreAllMocks();
    }
  });

  it('lets experienced users pick a built-in Android OpenGL renderer and warns on legacy mismatch', async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    try {
      const calls = backend((cmd) =>
        cmd === 'update_instance_settings' ? instanceFixture() : null,
      );
      render(
        <InstanceSettings
          instance={instanceFixture({
            versionId: '1.12.2',
            javaMajor: 8,
            phoneRenderer: 'auto',
            zink: false,
          })}
          memory={memory}
          queued={false}
          headingRef={createRef<HTMLHeadingElement>()}
          onBack={vi.fn()}
        />,
      );
      // Open "For the experienced"
      fireEvent.click(screen.getByRole('button', { name: 'Open' }));
      expect(screen.getByRole('radio', { name: 'Auto' })).toBeChecked();
      fireEvent.click(screen.getByRole('radio', { name: 'MobileGlues' }));
      expect(screen.getByText(/MobileGlues doesn’t support the older OpenGL 2\.1/)).toBeVisible();
      fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() => {
        expect(sent(calls, 'update_instance_settings').at(-1)).toMatchObject({
          phoneRenderer: 'mobileglues',
          zink: false,
        });
      });
    } finally {
      vi.restoreAllMocks();
    }
  });

  it('asks before Back drops changes not saved, and saves them on Save', async () => {
    const calls = backend((cmd) => (cmd === 'rename_instance' ? fabric : null));
    const onBack = vi.fn();
    render(
      <>
        <InstanceSettings
          instance={fabric}
          memory={memory}
          queued={false}
          headingRef={createRef<HTMLHeadingElement>()}
          onBack={onBack}
        />
        <LeaveDialog />
      </>,
    );
    fireEvent.change(screen.getByRole('textbox', { name: 'Name' }), {
      target: { value: 'Renamed' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Back to the installation' }));
    expect(await screen.findByRole('dialog', { name: 'Save changes?' })).toBeVisible();
    expect(onBack).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Stay' }));
    expect(screen.getByRole('textbox', { name: 'Name' })).toHaveValue('Renamed');

    fireEvent.click(screen.getByRole('button', { name: 'Back to the installation' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Save changes?' }));
    fireEvent.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(onBack).toHaveBeenCalledOnce();
    });
    expect(sent(calls, 'rename_instance')).toEqual([
      { instanceId: fabric.id, displayName: 'Renamed' },
    ]);
  });

  it('goes back at once when nothing changed', () => {
    backend();
    const onBack = vi.fn();
    render(
      <InstanceSettings
        instance={fabric}
        memory={memory}
        queued={false}
        headingRef={createRef<HTMLHeadingElement>()}
        onBack={onBack}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Back to the installation' }));
    expect(onBack).toHaveBeenCalledOnce();
  });
});
