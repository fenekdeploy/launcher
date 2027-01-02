import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { InstanceSummary, ModsImportFound } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { instanceFixture } from '../../test/fixtures';
import { dropOn } from '../../test/fileDrop';
import { onAskOpened } from '../files/askOpened';
import { ImportDialog } from './ImportDialog';

const found: ModsImportFound = {
  key: 0,
  format: 'folder',
  name: 'My mods',
  preset: null,
  shared: false,
  game: '1.20.1',
  loader: 'fabric',
  guessed: true,
  files: 3,
  bytes: 2048,
  mods: 2,
  jarMods: 0,
  leftOut: 1,
  left: { skins: 0, launcher: 0, programs: 0, logs: 1, other: 0, client: 0 },
};

type Answers = Record<string, (args: Record<string, unknown>) => unknown>;

function setup(answers: Answers = {}, existing: InstanceSummary[] = []) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  const instance = instanceFixture({ displayName: 'Brought' });
  mockIPC(
    (cmd, args) => {
      const payload = (args ?? {}) as Record<string, unknown>;
      calls.push({ cmd, args: payload });
      const answer = answers[cmd];
      if (answer !== undefined) return answer(payload);
      switch (cmd) {
        case 'list_supported_versions':
          return {
            versions: [
              {
                id: '1.21.1',
                versionType: 'release',
                releaseTime: null,
                availability: 'available',
              },
              {
                id: '24w14a',
                versionType: 'snapshot',
                releaseTime: null,
                availability: 'available',
              },
            ],
            fetchedAt: null,
            stale: false,
            error: null,
            latestRelease: '1.21.1',
            latestSnapshot: null,
          };
        case 'mods_import_pick':
        case 'mods_import_dropped':
          return { found: [found], skipped: 0 };
        case 'mods_import_places':
          return [];
        case 'mods_enqueue_import':
          return {
            instances: [instance],
            operations: [{ operationId: 'op-import', queued: false }],
            left: [],
            error: null,
          };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  const onDone = vi.fn();
  const onClose = vi.fn();
  render(<ImportDialog existing={existing} onClose={onClose} onDone={onDone} />);
  return { calls, onDone, onClose, instance };
}

const named = (cmd: string, calls: { cmd: string; args: Record<string, unknown> }[]) =>
  calls.filter((c) => c.cmd === cmd);

describe('ImportDialog', () => {
  it('queues a folder of mods into Downloads and closes immediately', async () => {
    const { calls, onDone, onClose, instance } = setup();
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    expect(await screen.findByText('Mods folder')).toBeVisible();
    for (const fact of ['2 mods', '3 files', '2.0 KiB'])
      expect(screen.getByText(fact)).toBeVisible();
    expect(screen.getByRole('listitem', { current: 'step' })).toHaveTextContent('Check');
    expect(screen.getByText(/We worked out the Minecraft version/)).toBeVisible();
    expect(await screen.findByText(/1 file won’t be copied/)).toBeVisible();
    expect(named('mods_import_pick', calls)[0]?.args).toMatchObject({ folder: true });
    // The version found is offered though the list lacks it; snapshots are not.
    const game = screen.getByLabelText('Minecraft version');
    expect(game).toHaveValue('1.20.1');
    expect(screen.queryByRole('option', { name: '24w14a' })).toBeNull();
    expect(screen.getByLabelText('Mod loader')).toHaveValue('fabric');
    fireEvent.change(screen.getByLabelText('Installation name'), { target: { value: ' Pack ' } });
    fireEvent.change(screen.getByLabelText('Mod loader'), { target: { value: 'quilt' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create installation' }));
    await waitFor(() => {
      expect(onClose).toHaveBeenCalled();
    });
    const enqueued = named('mods_enqueue_import', calls)[0]?.args.request as {
      payload: { builds: Record<string, unknown>[] };
    };
    expect(enqueued.payload.builds).toEqual([
      {
        key: 0,
        displayName: 'Pack',
        gameVersion: '1.20.1',
        loader: 'quilt',
      },
    ]);
    expect(onDone).toHaveBeenCalledWith(instance.id);
  });

  it('closes for the "Open file" sheet when the zip is a world, a mod or a pack', async () => {
    const asked = vi.fn();
    const off = onAskOpened(asked);
    const { calls, onDone, onClose } = setup({
      mods_import_pick: () => ({ found: [], skipped: 0, freeBytes: null, handed: true }),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a zip or .mrpack…' }));
    await waitFor(() => {
      expect(asked).toHaveBeenCalledOnce();
    });
    off();
    expect(named('mods_import_pick', calls)[0]?.args).toMatchObject({ handOver: true });
    expect(onClose).toHaveBeenCalledOnce();
    expect(onDone).not.toHaveBeenCalled();
  });

  it('says calmly that a file is nothing to bring in, with no report offered', async () => {
    const message = 'There’s nothing to bring in here.';
    setup({
      mods_import_pick: () =>
        // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- the core's own shape
        Promise.reject({
          code: 'INVALID_INPUT',
          message,
          retryable: false,
          diagnosticId: '11111111-1111-4111-8111-111111111111',
        }),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a zip or .mrpack…' }));
    expect(await screen.findByText(message)).toBeVisible();
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.queryByRole('button', { name: /Report/ })).toBeNull();
  });

  it('asks for the version it could not tell, and stays when the dialog is closed', async () => {
    setup({
      mods_import_pick: (args) =>
        args.folder === true ? null : { found: [{ ...found, game: null }], skipped: 0 },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Choose a zip or .mrpack…' })).toBeEnabled();
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a zip or .mrpack…' }));
    expect(
      await screen.findByText(/We couldn’t tell which Minecraft version this is\./),
    ).toBeVisible();
    const create = screen.getByRole('button', { name: 'Create installation' });
    expect(create).toBeDisabled();
    await screen.findByRole('option', { name: '1.21.1' });
    fireEvent.change(screen.getByLabelText('Minecraft version'), { target: { value: '1.21.1' } });
    expect(create).toBeEnabled();
  });

  it('shows an error if queueing fails and lets the player retry', async () => {
    let tries = 0;
    const { onDone, onClose, instance } = setup({
      mods_enqueue_import: () => {
        tries += 1;
        return tries === 1
          ? Promise.reject(new Error('Could not resolve loader.'))
          : {
              instances: [instance],
              operations: [{ operationId: 'op-retry', queued: false }],
            };
      },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Create installation' }));
    expect(await screen.findByText('Could not resolve loader.')).toBeVisible();
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Create installation' }));
    await waitFor(() => {
      expect(onClose).toHaveBeenCalled();
    });
    expect(onDone).toHaveBeenCalledWith(instance.id);
  });

  it('reads the folder dropped on its field, through the core', async () => {
    const { calls } = setup();
    expect(screen.getByText('Drag a folder, zip or .mrpack here')).toBeVisible();
    for (const source of ['Prism Launcher', 'HMCL', 'Lunar Client', 'Game folder/mods']) {
      expect(screen.getByText(source)).toBeVisible();
    }
    // The rest fold into one button that opens the whole list in place.
    const more = screen.getByRole('button', { name: '7 more' });
    expect(more).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByText('Badlion Client')).toBeNull();
    fireEvent.click(more);
    for (const source of [
      'MultiMC',
      'ATLauncher',
      'GDLauncher',
      'PCL',
      'Feather Client',
      'LabyMod',
      'Badlion Client',
    ]) {
      expect(screen.getByText(source)).toBeVisible();
    }
    const fewer = screen.getByRole('button', { name: 'Show fewer' });
    expect(fewer).toHaveAttribute('aria-expanded', 'true');
    fireEvent.click(fewer);
    expect(screen.queryByText('Badlion Client')).toBeNull();
    const field = screen.getByText('Drag a folder, zip or .mrpack here').parentElement;
    if (field === null) throw new Error('no drop field');
    await dropOn(field, { items: 1, folders: 1, zips: 0 }, { hold: true });
    expect(field).toHaveAttribute('data-over', 'true');
    expect(screen.getByText("Drop to see what's inside")).toBeVisible();
    await dropOn(field, { items: 1, folders: 1, zips: 0 });
    expect(await screen.findByText('Mods folder')).toBeVisible();
    expect(named('mods_import_dropped', calls)).toHaveLength(1);
    expect(named('mods_import_dropped', calls)[0]?.args).toEqual({});
    expect(named('mods_import_pick', calls)).toHaveLength(0);
  });

  it('queues a dropped .mrpack into Downloads and closes immediately', async () => {
    const { calls, onDone, onClose, instance } = setup({
      mods_import_dropped: () => ({
        found: [
          {
            ...found,
            format: 'mrpack',
            name: 'Cozy Pack',
            game: '1.21.1',
            loader: 'fabric',
            guessed: false,
          },
        ],
        skipped: 0,
      }),
    });
    const field = screen.getByText('Drag a folder, zip or .mrpack here').parentElement;
    if (field === null) throw new Error('no drop field');
    await dropOn(field, { items: 1, folders: 0, zips: 1 });
    expect(await screen.findByText('Modrinth modpack (.mrpack)')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Create installation' }));
    await waitFor(() => {
      expect(onClose).toHaveBeenCalled();
    });
    expect(onDone).toHaveBeenCalledWith(instance.id);
    expect(named('mods_enqueue_import', calls)).toHaveLength(1);
  });

  it('says what it takes when more is dropped, as the core refuses it', async () => {
    setup({
      mods_import_dropped: () => {
        // The Rust core rejects with a plain error envelope, not an Error instance.
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw { code: 'INVALID_INPUT', message: 'Drag in just one folder, zip or .mrpack.' };
      },
    });
    const field = screen.getByText('Drag a folder, zip or .mrpack here').parentElement;
    if (field === null) throw new Error('no drop field');
    await dropOn(field, { items: 2, folders: 1, zips: 1 }, { hold: true });
    expect(screen.getByText('Drop just one folder, zip or .mrpack')).toBeVisible();
    await dropOn(field, { items: 2, folders: 1, zips: 1 });
    expect(await screen.findByText('Drag in just one folder, zip or .mrpack.')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Choose a folder…' })).toBeVisible();
  });

  const prism = (key: number, name: string, game: string | null): ModsImportFound => ({
    ...found,
    key,
    format: 'prism',
    name,
    game,
    guessed: false,
    leftOut: 0,
  });

  it('lists the builds of a launcher folder and queues all checked ones in order', async () => {
    const instances = [instanceFixture({ id: 'i-1' }), instanceFixture({ id: 'i-0' })];
    const { calls, onDone, onClose } = setup(
      {
        mods_import_pick: () => ({
          found: [
            prism(0, 'Fabulous', '1.20.1'),
            prism(1, 'Shaders', null),
            prism(2, 'Old', '1.8.9'),
          ],
          skipped: 1,
        }),
        mods_enqueue_import: () => ({
          instances,
          operations: [
            { operationId: 'op-1', queued: false },
            { operationId: 'op-2', queued: true },
          ],
          left: [],
          error: null,
        }),
      },
      [instanceFixture({ displayName: 'old ', versionId: '1.8.9' })],
    );
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    expect(await screen.findByText('3 modpacks in this folder')).toBeVisible();
    expect(screen.getByText('Prism Launcher or MultiMC')).toBeVisible();
    expect(screen.getByText(/1 modpack couldn’t be read/)).toBeVisible();
    // The one with no version first; the one here already unchecked.
    const names = screen.getAllByRole('checkbox').slice(1);
    expect(names.map((box) => box.closest('li')?.querySelector('strong')?.textContent)).toEqual([
      'Shaders',
      'Fabulous',
      'Old',
    ]);
    expect(names.map((box) => (box as HTMLInputElement).checked)).toEqual([true, true, false]);
    expect(screen.getByText('Already here')).toBeVisible();
    expect(screen.getByText('2 of 3')).toBeVisible();
    const bring = screen.getByRole('button', { name: 'Import 2 modpacks' });
    expect(bring).toBeDisabled();
    expect(screen.getByText('Choose a version for the ticked modpacks.')).toBeVisible();
    await screen.findByRole('option', { name: '1.21.1' });
    fireEvent.change(screen.getByLabelText('Choose version'), { target: { value: '1.21.1' } });
    expect(bring).toBeEnabled();
    fireEvent.click(bring);
    await waitFor(() => {
      expect(onClose).toHaveBeenCalled();
    });
    const enqueued = named('mods_enqueue_import', calls)[0]?.args.request as {
      payload: { builds: Record<string, unknown>[] };
    };
    expect(enqueued.payload.builds).toEqual([
      { key: 1, displayName: 'Shaders', gameVersion: '1.21.1', loader: 'fabric' },
      { key: 0, displayName: 'Fabulous', gameVersion: '1.20.1', loader: 'fabric' },
    ]);
    expect(onDone).toHaveBeenCalledWith('i-0');
  });

  it('offers the builds found where other launchers keep them', async () => {
    const { calls } = setup({
      mods_import_places: () => [{ key: 0, launcher: 'prism', count: 2 }],
      mods_import_place: () => ({
        found: [prism(0, 'One', '1.20.1'), prism(1, 'Two', '1.21.1')],
        skipped: 0,
      }),
    });
    expect(await screen.findByText('Found on this computer')).toBeVisible();
    expect(screen.getByText('2 modpacks')).toBeVisible();
    expect(screen.queryByText('Game folder/mods')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Show' }));
    expect(await screen.findByText('2 modpacks in this folder')).toBeVisible();
    expect(screen.getByText('Prism Launcher')).toBeVisible();
    expect(named('mods_import_place', calls)[0]?.args).toEqual({ key: 0 });
  });

  it('shows an error if batch queueing fails and lets the player retry from the list', async () => {
    const instances = [instanceFixture({ id: 'i-0' }), instanceFixture({ id: 'i-1' })];
    let fail = true;
    const { calls, onDone, onClose } = setup({
      mods_import_pick: () => ({
        found: [prism(0, 'One', '1.20.1'), prism(1, 'Two', '1.21.1')],
        skipped: 0,
      }),
      mods_enqueue_import: () => {
        if (fail) {
          fail = false;
          // eslint-disable-next-line @typescript-eslint/only-throw-error
          throw { code: 'INVALID_INPUT', message: 'Not enough space on the disk.' };
        }
        return {
          instances,
          operations: [
            { operationId: 'op-0', queued: false },
            { operationId: 'op-1', queued: true },
          ],
          left: [],
          error: null,
        };
      },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Import 2 modpacks' }));
    expect(await screen.findByText(/Not enough space on the disk/)).toBeVisible();
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Import 2 modpacks' }));
    await waitFor(() => {
      expect(onClose).toHaveBeenCalled();
    });
    expect(onDone).toHaveBeenCalledWith('i-1');
    expect(named('mods_enqueue_import', calls)).toHaveLength(2);
  });

  it('marks the builds brought in when a later one fails, and tries only the rest again', async () => {
    const { calls, onDone, onClose } = setup({
      mods_import_pick: () => ({
        found: [prism(0, 'One', '1.20.1'), prism(1, 'Two', '1.21.1')],
        skipped: 0,
      }),
      mods_enqueue_import: () =>
        named('mods_enqueue_import', calls).length === 1
          ? {
              instances: [instanceFixture({ id: 'i-0' })],
              operations: [{ operationId: 'op-0', queued: false }],
              left: [1],
              error: { code: 'NETWORK_ERROR', message: 'The network is down.' },
            }
          : {
              instances: [instanceFixture({ id: 'i-1' })],
              operations: [{ operationId: 'op-1', queued: false }],
              left: [],
              error: null,
            },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Import 2 modpacks' }));
    expect(await screen.findByText('Added')).toBeVisible();
    expect(screen.getByRole('checkbox', { name: /One/ })).toBeDisabled();
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Import 1 modpack' }));
    await waitFor(() => {
      expect(onClose).toHaveBeenCalled();
    });
    const again = named('mods_enqueue_import', calls)[1]?.args.request as {
      payload: { builds: { key: number }[] };
    };
    expect(again.payload.builds.map((b) => b.key)).toEqual([1]);
    expect(onDone).toHaveBeenCalledWith('i-1');
  });

  it('lists the official launcher profiles, the latest release by what it is', async () => {
    setup({
      mods_import_places: () => [{ key: 0, launcher: 'minecraft', count: 2 }],
      mods_import_place: () => ({
        found: [
          { ...prism(0, '', null), format: 'minecraft', preset: 'release', shared: true },
          { ...prism(1, 'Modded', '1.21.1'), format: 'minecraft' },
        ],
        skipped: 0,
      }),
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Show' }));
    expect(await screen.findByText('Latest release')).toBeVisible();
    expect(screen.getByText('Shares a game folder with another profile')).toBeVisible();
    expect(screen.getByText('Minecraft Launcher')).toBeVisible();
  });

  it('names the other launchers it found, and a dropped one by its builds', async () => {
    setup({
      mods_import_places: () => [
        { key: 0, launcher: 'tlauncher', count: 2 },
        { key: 1, launcher: 'curseforge', count: 1 },
      ],
      mods_import_pick: () => ({
        found: [
          { ...prism(0, 'Pack', '1.12.2'), format: 'tlauncher' },
          { ...prism(1, 'Fab', '1.21.1'), format: 'tlauncher' },
        ],
        skipped: 0,
      }),
    });
    expect(await screen.findByText('TLauncher')).toBeVisible();
    expect(screen.getByText('CurseForge')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    expect(await screen.findByText('2 modpacks in this folder')).toBeVisible();
    expect(screen.getByText('TLauncher')).toBeVisible();
  });

  it.each(Object.keys(strings.mods.bringIn.formats) as ModsImportFound['format'][])(
    'names what each kind of source is: %s',
    async (format) => {
      setup({ mods_import_pick: () => ({ found: [{ ...found, format }], skipped: 0 }) });
      fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
      expect((await screen.findAllByText(strings.mods.bringIn.formats[format]))[0]).toBeVisible();
    },
  );

  it('says what the catalog knows before queueing the import', async () => {
    const check = {
      from: null,
      known: 6,
      total: 10,
      missing: [
        { path: 'mods/bad.jar', title: 'Free FPS', state: 'harmful', offer: null },
        {
          path: 'mods/zoomify.jar',
          title: 'Zoomify',
          state: 'other',
          offer: { projectId: 'p1', title: 'Zoomify', icon: null, versionId: 'v2', number: '2.0' },
        },
        { path: 'mods/clouds.jar', title: 'Better Clouds', state: 'found', offer: null },
        { path: 'mods/mine.jar', title: 'my-tweaks', state: 'own', offer: null },
      ],
      more: 0,
      left: { skins: 1, launcher: 0, programs: 0, logs: 1, other: 0, client: 0 },
      looked: true,
    };
    const { calls, onClose } = setup({
      mods_import_pick: () => ({ found: [{ ...found, format: 'tlauncher' }], skipped: 0 }),
      mods_import_check: () => check,
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    const summary = await screen.findByRole('button', { name: /In the catalog: 6 of 10/ });
    expect(summary).toHaveTextContent('Not found: 4');
    expect(summary).toHaveAttribute('aria-expanded', 'false');
    expect(named('mods_import_check', calls)[0]?.args).toEqual({
      key: 0,
      deep: true,
      game: '1.20.1',
      loader: 'fabric',
    });
    fireEvent.click(summary);
    // Before the copy there is no installation: no buttons.
    expect(screen.getByText('Different version in the catalog')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Replace' })).toBeNull();
    expect(screen.getByText('Stays in TLauncher: 2 files')).toBeVisible();
    // Another loader asks again, for that loader's files.
    fireEvent.change(screen.getByLabelText('Mod loader'), { target: { value: 'quilt' } });
    await waitFor(() => {
      expect(named('mods_import_check', calls).at(-1)?.args.loader).toBe('quilt');
    });

    fireEvent.click(screen.getByRole('button', { name: 'Create installation' }));
    await waitFor(() => {
      expect(onClose).toHaveBeenCalled();
    });
    expect(named('mods_enqueue_import', calls)).toHaveLength(1);
  });

  it('counts what the catalog knows of each build in the list', async () => {
    setup({
      mods_import_pick: () => ({
        found: [prism(0, 'Create Above', '1.20.1'), prism(1, 'Fab', '1.21.1')],
        skipped: 0,
      }),
      mods_import_check: (args) =>
        args.key === 0
          ? {
              from: null,
              known: 48,
              total: 52,
              missing: [],
              more: 0,
              left: found.left,
              looked: false,
            }
          : Promise.reject(new Error('offline')),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    expect(await screen.findByText(/48 of 52 in the catalog/)).toBeVisible();
    // One not answered keeps its count of mods.
    expect(screen.getAllByText(/2 mods/).length).toBeGreaterThan(0);
  });

  it("moves from another phone launcher through Android's window, as many builds as fit", async () => {
    const agent = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android 14');
    let asked = 0;
    const zalith = (key: number, name: string): ModsImportFound => ({
      ...prism(key, name, '1.21.1'),
      format: 'zalith',
    });
    const { calls } = setup({
      mods_import_places: () => [{ key: 1_000_000, launcher: 'zalith', count: 0 }],
      // The first time another folder is chosen.
      mods_import_phone: () =>
        ++asked === 1
          ? null
          : {
              found: [zalith(0, 'One'), zalith(1, 'Two'), zalith(2, 'Three')],
              skipped: 0,
              freeBytes: 512 * 1024 * 1024 + 4096 + 1,
            },
    });
    expect(await screen.findByText('Found on this phone')).toBeVisible();
    expect(screen.getByText('Android permission needed')).toBeVisible();
    expect(screen.getByText('Choose a folder or zip')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Import' }));
    expect(screen.getByText('An Android window will open')).toBeVisible();
    expect(screen.getByText('Use this folder')).toBeVisible();
    expect(screen.getByText('Allow')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    expect(await screen.findByText(/That's not the right folder/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('3 modpacks in this folder')).toBeVisible();
    expect(named('mods_import_phone', calls).map((c) => c.args)).toEqual([
      { key: 1_000_000 },
      { key: 1_000_000 },
    ]);
    const boxes = screen.getAllByRole('checkbox').slice(1) as HTMLInputElement[];
    expect(boxes.map((box) => box.checked)).toEqual([true, true, false]);
    expect(screen.getByText(/There isn’t enough space for every modpack,/)).toBeVisible();
    expect(screen.getByText(/Needs .*, .* free on your phone/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Import 2 modpacks' })).toBeEnabled();
    agent.mockRestore();
  });
});
