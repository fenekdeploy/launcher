import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { RunSummary } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { instanceFixture } from '../../test/fixtures';
import { InstanceDetails } from './InstanceDetails';
import { InstanceIconsProvider } from './icons/InstanceIcons';

function backend(answer: (cmd: string) => unknown = () => null) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    return answer(cmd);
  });
  return calls;
}

const userData = {
  worlds: ['New World'],
  mods: 0,
  resourcePacks: 0,
  shaderPacks: 0,
  screenshots: 0,
  bytes: 1024 * 1024 * 1024,
};

function shot(file: string) {
  return { file, takenAt: '2026-10-20T18:00:00Z', bytes: 1000, width: 1920, height: 1080 };
}

/** The entries of the installation's ⋯ menu; the menu closes again. */
function menuNames(): string[] {
  const button = screen.getByRole('button', { name: 'Installation actions' });
  fireEvent.click(button);
  const names = within(screen.getByRole('menu'))
    .getAllByRole('menuitem')
    .map((item) => item.textContent);
  fireEvent.click(button);
  return names;
}

/** Presses an entry of the installation's ⋯ menu. */
function fromMenu(name: string | RegExp) {
  fireEvent.click(screen.getByRole('button', { name: 'Installation actions' }));
  fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name }));
}

describe('InstanceDetails', () => {
  it('never shows one installation’s touch buttons on another', async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    mockIPC((cmd, args) => {
      if (cmd !== 'touch_layout') return null;
      // The second one's answer never comes: nothing of the first may stand in for it.
      if (JSON.stringify(args).includes('second')) return new Promise(() => undefined);
      return {
        state: 'broken',
        preset: null,
        scheme: null,
        layout: { version: 2, preset: 0 },
        undo: null,
      };
    });
    const page = (id: string) => (
      <InstanceDetails
        instance={instanceFixture({ id, health: 'ready' })}
        onEditSettings={() => undefined}
      />
    );
    const view = render(page('first'));
    const damaged = strings.touch.broken;
    expect(await screen.findByText(damaged)).toBeVisible();
    view.rerender(page('second'));
    expect(screen.queryByText(damaged)).toBeNull();
  });

  it('keeps "Put back as it was" in sight with what it did, though the point is gone', async () => {
    let undone = false;
    backend((cmd) => {
      if (cmd === 'mods_restore_point')
        return undone
          ? null
          : {
              at: 1_790_000_000,
              until: 1_790_604_800,
              ranWell: false,
              whole: false,
              worlds: ['Home'],
              changed: [],
              withoutWorlds: false,
            };
      if (cmd === 'mods_restore_old') {
        undone = true;
        return { files: 4, worlds: ['Home'], lost: [], whole: false, reinstall: false };
      }
      return null;
    });
    render(<InstanceDetails instance={instanceFixture()} onEditSettings={() => undefined} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Put back as it was' }));
    expect(await screen.findByText(/The mods and worlds are back to how/)).toBeVisible();
    // The core is asked again and has no point any more; the result stays.
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.getByText(/The mods and worlds are back to how/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Put back as it was' })).toBeNull();
  });

  it('saves notes for the installation', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'set_instance_notes') {
        const payload = (args as { request: { payload: { notes: string } } }).request.payload;
        return instanceFixture({ notes: payload.notes.trim() });
      }
      return null;
    });
    const { rerender } = render(
      <InstanceDetails instance={instanceFixture()} onEditSettings={() => undefined} />,
    );
    // Without notes there is no block; "Add a note" in the menu opens the editor.
    expect(screen.queryByRole('button', { name: 'Edit notes' })).toBeNull();
    expect(screen.queryByLabelText('Notes')).toBeNull();
    fromMenu('Add a note');
    const save = screen.getByRole('button', { name: 'Save notes' });
    expect(save).toBeDisabled();
    expect(screen.getByLabelText('Notes')).toHaveFocus();
    expect(screen.getByLabelText('Notes')).toHaveAttribute('maxLength', '4000');
    fireEvent.change(screen.getByLabelText('Notes'), {
      target: { value: 'Create mod pack\nserver: example.org ' },
    });
    fireEvent.click(save);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_instance_notes')?.args).toMatchObject({
        request: {
          payload: {
            instanceId: instanceFixture().id,
            notes: 'Create mod pack\nserver: example.org ',
          },
        },
      });
    });
    rerender(
      <InstanceDetails
        instance={instanceFixture({ notes: 'Create mod pack\nserver: example.org' })}
        onEditSettings={() => undefined}
      />,
    );
    expect(await screen.findByText('Saved.')).toBeVisible();
    // The editor closed: the notes show as text and "Edit" has focus again.
    expect(screen.queryByLabelText('Notes')).toBeNull();
    expect(screen.getByText(/Create mod pack/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Edit notes' })).toHaveFocus();
  });

  it('shows the worlds once when a note is added', async () => {
    backend((cmd) => (cmd === 'inspect_instance' ? { ...userData, worlds: [] } : null));
    render(<InstanceDetails instance={instanceFixture()} onEditSettings={() => undefined} />);
    expect(await screen.findByRole('heading', { name: 'Worlds' })).toBeVisible();
    fromMenu('Add a note');
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    fromMenu('Add a note');
    expect(screen.getAllByRole('heading', { name: 'Worlds' })).toHaveLength(1);
    expect(screen.getAllByText(/No worlds yet/)).toHaveLength(1);
  });

  it('cancels editing the notes without saving', () => {
    const calls = backend();
    render(
      <InstanceDetails
        instance={instanceFixture({ notes: 'Old notes' })}
        onEditSettings={() => undefined}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Edit notes' }));
    fireEvent.change(screen.getByLabelText('Notes'), { target: { value: '<b>new</b>' } });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.getByText('Old notes')).toBeVisible();
    // Escape closes the editor too.
    fireEvent.click(screen.getByRole('button', { name: 'Edit notes' }));
    fireEvent.keyDown(screen.getByLabelText('Notes'), { key: 'Escape' });
    expect(screen.queryByLabelText('Notes')).toBeNull();
    expect(calls.some((c) => c.cmd === 'set_instance_notes')).toBe(false);
  });

  it('renames the installation and opens its folders', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'rename_instance') {
        return instanceFixture({ displayName: 'With friends' });
      }
      if (cmd === 'inspect_instance') return userData;
      return null;
    });
    const { rerender } = render(
      <InstanceDetails instance={instanceFixture()} onEditSettings={() => undefined} />,
    );
    // A vanilla installation has no mods folder to offer.
    expect(menuNames()).not.toContain('Mods folder');
    // The worlds folder is in «All worlds».
    fireEvent.click(await screen.findByRole('button', { name: 'All worlds (1)' }));
    fireEvent.click(screen.getByRole('button', { name: 'Worlds folder' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'open_instance_folder')?.args).toMatchObject({
        request: { payload: { instanceId: instanceFixture().id, folder: 'saves' } },
      });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    // Rename is in the installation's menu and opens under its head.
    expect(screen.queryByLabelText('Name')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Installation actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const rename = screen.getByRole('button', { name: 'Rename' });
    expect(screen.getByLabelText('Name')).toHaveFocus();
    expect(screen.getByLabelText('Name')).toHaveAttribute('maxLength', '64');
    expect(rename).toBeDisabled();
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: '   ' } });
    expect(rename).toBeDisabled();
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: ' With friends ' } });
    fireEvent.click(rename);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'rename_instance')?.args).toMatchObject({
        request: { payload: { instanceId: instanceFixture().id, displayName: ' With friends ' } },
      });
    });
    rerender(
      <InstanceDetails
        instance={instanceFixture({
          displayName: 'With friends',
          loader: { kind: 'fabric', version: '0.16.0' },
        })}
        onEditSettings={() => undefined}
      />,
    );
    // Renamed: the form closed and the new name, a heading, has focus.
    expect(screen.queryByLabelText('Name')).toBeNull();
    expect(await screen.findByRole('heading', { name: 'With friends' })).toHaveFocus();
    expect(menuNames()).toEqual(expect.arrayContaining(['Mods folder', 'Shader packs folder']));
  });

  it('names the antivirus after a game that could not check its connections', () => {
    backend();
    const instance = instanceFixture({ id: 'i-1' });
    const game: RunSummary = {
      runId: 'run-1',
      kind: 'game',
      instanceId: 'i-1',
      state: 'exited',
      startedAt: '2026-10-18T12:00:00Z',
      endedAt: '2026-10-18T12:30:00Z',
      exitCode: 0,
      durationMs: 1_800_000,
      drainTimedOut: false,
      outputTail: [],
      outputLinesDropped: 0,
      loggingDegraded: false,
      error: null,
      signal: null,
      diagnosis: null,
      server: null,
    };
    const { rerender } = render(
      <InstanceDetails instance={instance} lastRun={game} onEditSettings={() => undefined} />,
    );
    expect(screen.queryByText(/antivirus/)).toBeNull();
    rerender(
      <InstanceDetails
        instance={instance}
        lastRun={{ ...game, untrusted: true }}
        onEditSettings={() => undefined}
      />,
    );
    expect(
      screen.getByText(
        'Your antivirus is blocking the game from loading skins and accessing servers',
      ),
    ).toBeVisible();
    // Another installation's game says nothing here; a crash says it in its own panel.
    rerender(
      <InstanceDetails
        instance={instance}
        lastRun={{ ...game, untrusted: true, instanceId: 'i-2' }}
        onEditSettings={() => undefined}
      />,
    );
    expect(screen.queryByText(/antivirus/)).toBeNull();
    rerender(
      <InstanceDetails
        instance={instance}
        lastRun={{ ...game, untrusted: true }}
        crashed
        onEditSettings={() => undefined}
      />,
    );
    expect(screen.queryByText(/antivirus/)).toBeNull();
  });

  it('shows memory and window as separate facts, with the launcher skins', () => {
    backend();
    const { rerender } = render(
      <InstanceDetails
        instance={instanceFixture({ jvmArguments: '-XX:+UseZGC' })}
        onEditSettings={() => undefined}
      />,
    );
    const facts = screen.getByRole('list', { name: 'Details' });
    expect(within(facts).getByText('4096 MiB')).toBeVisible();
    expect(within(facts).getByText('1280×720')).toBeVisible();
    expect(within(facts).getByText('On')).toBeVisible();
    expect(within(facts).getByText('-XX:+UseZGC')).toHaveAttribute('dir', 'ltr');
    rerender(
      <InstanceDetails
        instance={instanceFixture({ fullscreen: true, launcherSkins: false })}
        onEditSettings={() => undefined}
      />,
    );
    expect(within(facts).getByText('1280×720, fullscreen')).toBeVisible();
    expect(within(facts).getByText('Off')).toBeVisible();
  });

  it('shows what the folder holds, its worlds and newest screenshots', async () => {
    const calls = backend((cmd) => {
      if (cmd === 'inspect_instance')
        return { ...userData, worlds: ['A', 'B', 'C', 'D', 'E'], screenshots: 5 };
      if (cmd === 'instance_saves')
        return {
          worlds: ['A', 'B', 'C', 'D', 'E'].map((folder) => ({
            folder,
            name: folder,
            mode: null,
            playedTicks: null,
            lastPlayed: null,
            icon: null,
          })),
          total: 5,
          quickPlay: true,
          sync: {},
        };
      if (cmd === 'list_screenshots') {
        return {
          installations: [
            { instanceId: 'other', screenshots: [shot('x.png')] },
            {
              instanceId: instanceFixture().id,
              screenshots: ['1.png', '2.png', '3.png', '4.png', '5.png'].map(shot),
            },
          ],
          totalBytes: 0,
        };
      }
      return null;
    });
    const openAll = vi.fn();
    render(
      <InstanceDetails
        instance={instanceFixture()}
        onEditSettings={() => undefined}
        onOpenScreenshots={openAll}
      />,
    );
    const facts = screen.getByRole('list', { name: 'Details' });
    expect(within(facts).getByText('Calculating size…')).toBeVisible();
    expect(await within(facts).findByText('5 worlds, 5 screenshots')).toBeVisible();
    const worlds = screen.getByRole('region', { name: 'Worlds' });
    await within(worlds).findByRole('button', { name: 'Play “A”' });
    expect(
      within(worlds)
        .getAllByRole('button', { name: /^Play “/ })
        .map((button) => button.getAttribute('aria-label')),
    ).toEqual(['Play “A”', 'Play “B”', 'Play “C”']);
    expect(within(worlds).getByRole('button', { name: 'All worlds (5)' })).toBeVisible();
    // Four of this installation's screenshots, none of another's.
    const shots = screen.getByRole('region', { name: 'Latest screenshots' });
    const opens = within(shots).getAllByRole('button', { name: /^Open .*screenshot from/ });
    expect(opens).toHaveLength(4);
    fireEvent.click(opens[0] as HTMLElement);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'open_screenshot')?.args).toMatchObject({
        request: { payload: { instanceId: instanceFixture().id, file: '1.png', reveal: false } },
      });
    });
    fireEvent.click(within(shots).getByRole('button', { name: 'See all (5)' }));
    expect(openAll).toHaveBeenCalledExactlyOnceWith(instanceFixture().id);
  });

  it('says so when the installation has no worlds yet', async () => {
    backend((cmd) => (cmd === 'inspect_instance' ? { ...userData, worlds: [] } : null));
    render(<InstanceDetails instance={instanceFixture()} onEditSettings={() => undefined} />);
    expect(
      await screen.findByText('No worlds yet. They’ll show up here once you’ve played.'),
    ).toBeVisible();
    // Without screenshots there is no screenshots row.
    expect(screen.queryByRole('region', { name: 'Latest screenshots' })).toBeNull();
  });

  it('keeps the actions in a toolbar and runs them for this installation', async () => {
    const calls = backend((cmd) => (cmd === 'repair_instance' ? { operationId: 'op-1' } : null));
    const onEditSettings = vi.fn();
    const onOpenContent = vi.fn();
    const onOpenBackups = vi.fn();
    const ready = instanceFixture({ health: 'ready' });
    const { rerender } = render(
      <InstanceDetails
        instance={ready}
        onEditSettings={onEditSettings}
        onOpenContent={onOpenContent}
        onOpenBackups={onOpenBackups}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Installation settings' }));
    fireEvent.click(screen.getByRole('button', { name: 'Mods and content' }));
    // The rest waits in the menu.
    fromMenu('Backups');
    expect(onEditSettings).toHaveBeenCalledOnce();
    expect(onOpenContent).toHaveBeenCalledOnce();
    expect(onOpenBackups).toHaveBeenCalledOnce();
    fromMenu('Game folder');
    fromMenu(/^Verify files/);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'repair_instance')).toBeDefined();
    });
    expect(calls.find((c) => c.cmd === 'open_instance_folder')?.args).toMatchObject({
      request: { payload: { instanceId: ready.id, folder: null } },
    });
    // While its own operation runs there is nothing to verify; queued, it waits.
    rerender(
      <InstanceDetails
        instance={ready}
        onEditSettings={onEditSettings}
        activeOperation={{ kind: 'install', instanceId: ready.id, operationId: 'op-2' }}
      />,
    );
    expect(menuNames()).not.toContainEqual(expect.stringMatching(/^Verify files/));
    rerender(
      <InstanceDetails
        instance={ready}
        onEditSettings={onEditSettings}
        activeOperation={{ kind: 'install', instanceId: 'other', operationId: 'op-3' }}
        queue={[
          {
            queueId: 'q-1',
            instanceId: ready.id,
            kind: 'repair',
            queuedAt: '2026-10-20T19:00:00Z',
          },
        ]}
      />,
    );
    expect(menuNames()).not.toContainEqual(expect.stringMatching(/^Verify files/));
    expect(calls.filter((c) => c.cmd === 'repair_instance')).toHaveLength(1);
    // A vanilla installation that is not installed has no files to verify yet.
    rerender(<InstanceDetails instance={instanceFixture()} onEditSettings={onEditSettings} />);
    expect(menuNames()).not.toContainEqual(expect.stringMatching(/^Verify files/));
  });

  it('opens the modpack an installation was made from in the catalog, from its menu', async () => {
    const PROJECT = '00000000-0000-4000-8000-000000000002';
    const pack = instanceFixture({ displayName: 'Fabulously Optimized' });
    const plain = instanceFixture({ id: '11111111-2222-4333-8444-555555555555' });
    backend((cmd) =>
      cmd === 'instance_icon_extras'
        ? [{ instanceId: pack.id, pack: null, packProject: PROJECT, picture: null }]
        : null,
    );
    const onOpenPack = vi.fn();
    const { rerender } = render(
      <InstanceIconsProvider instances={[pack, plain]}>
        <InstanceDetails instance={pack} onEditSettings={() => undefined} onOpenPack={onOpenPack} />
      </InstanceIconsProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Installation actions' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Open in catalog' }));
    expect(onOpenPack).toHaveBeenCalledWith(PROJECT);

    // One not made from a catalog modpack has no such entry.
    rerender(
      <InstanceIconsProvider instances={[pack, plain]}>
        <InstanceDetails
          key={plain.id}
          instance={plain}
          onEditSettings={() => undefined}
          onOpenPack={onOpenPack}
        />
      </InstanceIconsProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Installation actions' }));
    expect(screen.getByRole('menuitem', { name: 'Rename' })).toBeVisible();
    expect(screen.queryByRole('menuitem', { name: 'Open in catalog' })).toBeNull();
  });
});
