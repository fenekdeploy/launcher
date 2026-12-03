import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { InstanceSummary, ModsImportFound } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { dropOn } from '../../test/fileDrop';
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
                verified: true,
                availability: 'available',
              },
              {
                id: '24w14a',
                versionType: 'snapshot',
                releaseTime: null,
                verified: false,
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
        case 'mods_import_create':
          return instance;
        case 'mods_import_apply':
          return { files: 3, kept: 0, leftOut: 1, turnedOff: 0 };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  const onDone = vi.fn();
  const onPlay = vi.fn();
  const onClose = vi.fn();
  render(<ImportDialog existing={existing} onClose={onClose} onDone={onDone} onPlay={onPlay} />);
  return { calls, onDone, onPlay, onClose, instance };
}

const named = (cmd: string, calls: { cmd: string; args: Record<string, unknown> }[]) =>
  calls.filter((c) => c.cmd === cmd);

describe('ImportDialog', () => {
  it('brings a folder of mods into a new installation', async () => {
    const { calls, onDone, instance } = setup();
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
    expect(await screen.findByText(/3 files copied/)).toBeVisible();
    expect(screen.getByText('Ready')).toBeVisible();
    expect(screen.getByText('Brought')).toBeVisible();
    const create = named('mods_import_create', calls)[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(create.payload).toEqual({
      key: 0,
      displayName: 'Pack',
      gameVersion: '1.20.1',
      loader: 'quilt',
    });
    const apply = named('mods_import_apply', calls)[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(apply.payload).toEqual({ instanceId: instance.id });
    expect(onDone).toHaveBeenCalledWith(instance.id);
  });

  it('asks for the version it could not tell, and stays when the dialog is closed', async () => {
    const { calls } = setup({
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
    expect(named('mods_import_create', calls)).toHaveLength(0);
  });

  it('offers to finish when copying stopped', async () => {
    let tries = 0;
    setup({
      mods_import_apply: () => {
        tries += 1;
        return tries === 1
          ? Promise.reject(new Error('The download was cancelled.'))
          : { files: 1, kept: 2, leftOut: 0 };
      },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Create installation' }));
    expect(await screen.findByText('Copying stopped')).toBeVisible();
    expect(screen.getByText('The download was cancelled.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Copy the rest' }));
    expect(await screen.findByText(/3 files copied/)).toBeVisible();
  });

  it('reads the folder dropped on its field, through the core', async () => {
    const { calls } = setup();
    expect(screen.getByText('Drag a folder, zip or .mrpack here')).toBeVisible();
    for (const source of ['Prism Launcher', 'HMCL', 'Lunar Client', 'Game folder/mods']) {
      expect(screen.getByText(source)).toBeVisible();
    }
    // The rest in one tag, named in full to a screen reader.
    const more = screen.getByText('7 more');
    expect(more).toBeVisible();
    expect(more.closest('[title]')).toHaveAttribute(
      'title',
      'MultiMC, ATLauncher, GDLauncher, PCL, Feather Client, LabyMod, Badlion Client',
    );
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

  it('imports a dropped .mrpack and shows the downloading phase', async () => {
    let finish: (report: unknown) => void = () => undefined;
    const { instance } = setup({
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
      mods_import_apply: () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    });
    const field = screen.getByText('Drag a folder, zip or .mrpack here').parentElement;
    if (field === null) throw new Error('no drop field');
    await dropOn(field, { items: 1, folders: 0, zips: 1 });
    expect(await screen.findByText('Modrinth modpack (.mrpack)')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Create installation' }));
    await waitFor(async () => {
      await act(async () => {
        await emit('mods://progress', {
          instanceId: instance.id,
          phase: 'downloading',
          files: 1,
          totalFiles: 4,
          bytes: 512,
          totalBytes: 2048,
        });
      });
      expect(screen.getByText('Downloading mods')).toBeVisible();
    });
    await act(async () => {
      finish({ files: 4, kept: 0, leftOut: 0, turnedOff: 0 });
      await Promise.resolve();
    });
    expect(await screen.findByText(/4 files copied/)).toBeVisible();
  });

  it('says what it takes when more is dropped, as the core refuses it', async () => {
    const { calls } = setup({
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
    expect(named('mods_import_create', calls)).toHaveLength(0);
  });

  it('fills the bench as files are copied, then plays the new installation', async () => {
    let finish: (report: unknown) => void = () => undefined;
    const { onPlay, onClose, instance } = setup({
      mods_import_apply: () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Create installation' }));
    expect(await screen.findByText('Copying files')).toBeVisible();
    expect(screen.getByRole('listitem', { current: 'step' })).toHaveTextContent('Copy');
    // The dialog listens once its copy started; a slow runner may not listen yet
    // at the first event, so it is sent again until the bench shows it.
    await waitFor(async () => {
      await act(async () => {
        await emit('mods://progress', {
          instanceId: instance.id,
          phase: 'unpacking',
          files: 2,
          totalFiles: 3,
          bytes: 1024,
          totalBytes: 2048,
        });
      });
      expect(screen.getByText('2 of 3')).toBeVisible();
    });
    // Another installation's copy is not this one's.
    await act(async () => {
      await emit('mods://progress', {
        instanceId: 'other',
        phase: 'unpacking',
        files: 3,
        totalFiles: 3,
        bytes: 9,
        totalBytes: 9,
      });
    });
    expect(screen.getByText('2 of 3')).toBeVisible();
    expect(screen.getByText('\u20681.0 KiB\u2069 of \u20682.0 KiB\u2069')).toBeVisible();
    expect(screen.getByRole('progressbar', { name: 'Copying files' })).toHaveAttribute(
      'value',
      '2',
    );
    await act(async () => {
      finish({ files: 3, kept: 0, leftOut: 1 });
      await Promise.resolve();
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Play' }));
    expect(onClose).toHaveBeenCalled();
    expect(onPlay).toHaveBeenCalledWith(instance.id);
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

  it('lists the builds of a launcher folder and brings in the checked ones in turn', async () => {
    const instances = [instanceFixture({ id: 'i-0' }), instanceFixture({ id: 'i-1' })];
    const { calls, onDone, onPlay, onClose } = setup(
      {
        mods_import_pick: () => ({
          found: [
            prism(0, 'Fabulous', '1.20.1'),
            prism(1, 'Shaders', null),
            prism(2, 'Old', '1.8.9'),
          ],
          skipped: 1,
        }),
        mods_import_create: (args) => {
          const { payload } = args.request as { payload: { key: number } };
          return instances[payload.key === 1 ? 1 : 0];
        },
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
    expect(await screen.findByText('2 modpacks of 2 imported')).toBeVisible();
    const creates = named('mods_import_create', calls).map(
      (c) => (c.args.request as { payload: Record<string, unknown> }).payload,
    );
    expect(creates).toEqual([
      { key: 1, displayName: 'Shaders', gameVersion: '1.21.1', loader: 'fabric' },
      { key: 0, displayName: 'Fabulous', gameVersion: '1.20.1', loader: 'fabric' },
    ]);
    expect(named('mods_import_apply', calls)).toHaveLength(2);
    expect(onDone).toHaveBeenCalledWith('i-0');
    fireEvent.click(screen.getAllByRole('button', { name: 'Play' })[0] as HTMLElement);
    expect(onClose).toHaveBeenCalled();
    expect(onPlay).toHaveBeenCalledWith('i-1');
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

  it('says why a build was not brought in and retries only that one', async () => {
    const instances = [instanceFixture({ id: 'i-0' }), instanceFixture({ id: 'i-1' })];
    let fail = true;
    const { calls } = setup({
      mods_import_pick: () => ({
        found: [prism(0, 'One', '1.20.1'), prism(1, 'Two', '1.21.1')],
        skipped: 0,
      }),
      mods_import_create: (args) => {
        const { payload } = args.request as { payload: { key: number } };
        return instances[payload.key];
      },
      mods_import_apply: (args) => {
        const { payload } = args.request as { payload: { instanceId: string } };
        if (payload.instanceId === 'i-1' && fail) {
          fail = false;
          // eslint-disable-next-line @typescript-eslint/only-throw-error
          throw { code: 'INVALID_INPUT', message: 'Not enough space on the disk.' };
        }
        return { files: 3, kept: 0, leftOut: 0 };
      },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Import 2 modpacks' }));
    expect(await screen.findByText('1 modpack of 2 imported')).toBeVisible();
    expect(screen.getByText(/Not enough space on the disk/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(await screen.findByText('2 modpacks of 2 imported')).toBeVisible();
    // The installation made the first time is filled, not made again.
    expect(named('mods_import_create', calls)).toHaveLength(2);
    expect(named('mods_import_apply', calls)).toHaveLength(3);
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

  it('says what the catalog knows before the copy, and offers what it found after it', async () => {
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
    const { calls } = setup({
      mods_import_pick: () => ({ found: [{ ...found, format: 'tlauncher' }], skipped: 0 }),
      mods_import_check: () => check,
      mods_import_report: () => ({ ...check, from: 'tlauncher' }),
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
    expect(await screen.findByText(/3 files copied/)).toBeVisible();
    expect(await screen.findByRole('button', { name: 'Replace' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Add to the catalog' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Remove' })).toBeVisible();
    expect(screen.getByText('Found, catalog is checking it')).toBeVisible();
    expect(named('mods_import_report', calls).length).toBeGreaterThan(0);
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
