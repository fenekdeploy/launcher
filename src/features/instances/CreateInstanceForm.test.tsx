import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type {
  CatalogView,
  LoaderKind,
  LoaderVersion,
  PlanSummary,
  VersionAvailability,
  VersionView,
} from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { CreateInstanceForm } from './CreateInstanceForm';

function catalog(availability: VersionAvailability, stale = false): CatalogView {
  const version = (
    id: string,
    versionType: VersionView['versionType'],
    verified = false,
  ): VersionView => ({
    id,
    versionType,
    releaseTime: '2024-08-08T12:00:00+00:00',
    verified,
    availability,
    special: null,
  });
  return {
    versions: [
      version('26.4-snapshot-4', 'snapshot'),
      version('1.21.1', 'release', true),
      version('1.12.2', 'release'),
      version('b1.7.3', 'old_beta'),
      version('rd-132211', 'old_alpha'),
    ],
    fetchedAt: '2026-10-17T00:00:00Z',
    stale,
    error: null,
    latestRelease: '1.21.1',
    latestSnapshot: '26.4-snapshot-4',
  };
}

const plan: PlanSummary = {
  versionId: '1.21.1',
  descriptorSha1: '499680d659b7a0ccb2fa9a809c345c5baf2ace7d',
  javaMajor: 21,
  libraries: 56,
  assetObjects: 3888,
  gameArtifacts: 3947,
  gameBytes: 900 * 1024 * 1024,
  missingGameBytes: 900 * 1024 * 1024,
  runtimeBytes: null,
};

const loaderGames: Record<string, string[]> = {
  fabric: ['1.21.1', '1.21'],
  forge: ['1.12.2', '1.20.1'],
  // Supports nothing the catalog lists.
  quilt: ['1.0'],
};

const loaderVersions: Record<string, LoaderVersion[]> = {
  'fabric:1.21.1': [
    { id: '0.17.0-beta.1', label: '0.17.0-beta.1', stable: false, recommended: false },
    { id: '0.16.14', label: '0.16.14', stable: true, recommended: true },
  ],
  'forge:1.12.2': [
    { id: '1.12.2-14.23.5.2860', label: '14.23.5.2860', stable: true, recommended: false },
    { id: '1.12.2-14.23.5.2859', label: '14.23.5.2859', stable: true, recommended: true },
  ],
};

/** 1.7.10, where Forge may run with lwjgl3ify. */
const release1710: VersionView = {
  id: '1.7.10',
  versionType: 'release',
  releaseTime: '2014-06-26T11:48:18+00:00',
  verified: false,
  availability: 'available',
  special: null,
};

interface SetupOptions {
  onDone?: (createdId?: string) => void;
  initialLoader?: LoaderKind | null;
  /** Answers instead of the fixtures; return undefined to use them. */
  override?: (cmd: string, args: unknown) => unknown;
}

function setup(view: CatalogView, options: SetupOptions = {}) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    const overridden = options.override?.(cmd, args);
    if (overridden !== undefined) return overridden;
    const a = args as { kind?: string; gameVersion?: string };
    if (cmd === 'list_loader_game_versions') return loaderGames[a.kind ?? ''] ?? [];
    if (cmd === 'list_loader_versions')
      return loaderVersions[`${a.kind ?? ''}:${a.gameVersion ?? ''}`] ?? [];
    if (cmd === 'list_supported_versions') return view;
    if (cmd === 'preview_install_plan') return plan;
    if (cmd === 'create_instance') return instanceFixture({ id: 'made' });
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return null;
  });
  render(
    <CreateInstanceForm
      onDone={options.onDone ?? (() => undefined)}
      initialLoader={options.initialLoader ?? null}
    />,
  );
  return calls;
}

/** A promise the test settles when it wants. */
function deferred<T>() {
  let resolve: (value: T) => void = () => undefined;
  const promise = new Promise<T>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

describe('CreateInstanceForm', () => {
  it('fetches the version list again when the connection returns', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    const second = deferred<CatalogView>();
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'list_supported_versions') {
        return (args as { refresh: boolean }).refresh ? second.promise : catalog('available');
      }
      if (cmd === 'recommend_memory') return null;
      return [];
    });
    const { rerender } = render(<CreateInstanceForm network="offline" onDone={() => undefined} />);
    const lists = () => calls.filter((c) => c.cmd === 'list_supported_versions');
    await waitFor(() => {
      expect(lists()).toHaveLength(1);
    });
    expect(lists()[0]?.args).toMatchObject({ refresh: false });
    expect(await screen.findByText('Available from Mojang')).toBeVisible();
    rerender(<CreateInstanceForm network="online" onDone={() => undefined} />);
    await waitFor(() => {
      expect(lists()).toHaveLength(2);
    });
    expect(lists()[1]?.args).toMatchObject({ refresh: true });
    // It says that it checks while the answer is on its way.
    expect(screen.getByText('Checking the Mojang catalog…')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Check again' })).toBeDisabled();
    second.resolve(catalog('available'));
    expect(await screen.findByText('Available from Mojang')).toBeVisible();
  });

  it('drops a catalog answer that a newer request overtook', async () => {
    const first = deferred<CatalogView>();
    let asked = 0;
    mockIPC((cmd) => {
      if (cmd === 'list_supported_versions') {
        asked += 1;
        return asked === 1 ? first.promise : catalog('available');
      }
      return null;
    });
    const { rerender } = render(<CreateInstanceForm network="offline" onDone={() => undefined} />);
    await waitFor(() => {
      expect(asked).toBe(1);
    });
    // Back online before the first answer: the second request answers first.
    rerender(<CreateInstanceForm network="online" onDone={() => undefined} />);
    expect(await screen.findByText('Available from Mojang')).toBeVisible();
    first.resolve(catalog('catalog_unavailable'));
    await first.promise;
    await waitFor(() => {
      expect(screen.getByText('Available from Mojang')).toBeVisible();
    });
    expect(screen.queryByText('Can’t reach the Mojang catalog')).toBeNull();
  });

  it('counts what the choice downloads by itself', async () => {
    const calls = setup(catalog('available'));
    expect(await screen.findByText('Available from Mojang')).toBeVisible();
    const result = screen.getByRole('complementary', { name: 'What you get' });
    expect(await within(result).findByText('About 900.0 MiB to download')).toBeVisible();
    // Java's own size is not known yet: the line says so.
    expect(within(result).getByText(/Not counting Java:/)).toBeVisible();
    expect(within(result).getByText('Java 21')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'preview_install_plan')?.args).toEqual({
      versionId: '1.21.1',
      loader: null,
    });
  });

  it('opened again, shows the versions and the count read before while it asks anew', async () => {
    setup(catalog('available'));
    const result = () => screen.getByRole('complementary', { name: 'What you get' });
    expect(await within(result()).findByText('About 900.0 MiB to download')).toBeVisible();
    // The memory row is there before its answer, as are all four.
    expect(within(result()).getAllByRole('listitem')).toHaveLength(4);
    cleanup();
    const never = deferred<never>();
    mockIPC((cmd) =>
      cmd === 'list_supported_versions' || cmd === 'preview_install_plan' ? never.promise : null,
    );
    render(<CreateInstanceForm onDone={() => undefined} />);
    expect(screen.getByRole('button', { name: /^1\.21\.1/ })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(within(result()).getByText('About 900.0 MiB to download')).toBeVisible();
    expect(within(result()).getAllByRole('listitem')).toHaveLength(4);
  });

  it('drops a count that arrives after the version changed', async () => {
    const answers: ReturnType<typeof deferred<PlanSummary>>[] = [];
    setup(catalog('available'), {
      override: (cmd) => {
        if (cmd !== 'preview_install_plan') return undefined;
        const answer = deferred<PlanSummary>();
        answers.push(answer);
        return answer.promise;
      },
    });
    expect(await screen.findByText('Available from Mojang')).toBeVisible();
    await waitFor(() => {
      expect(answers).toHaveLength(1);
    });
    fireEvent.click(screen.getByRole('button', { name: /^1\.12\.2/ }));
    answers[0]?.resolve(plan);
    await answers[0]?.promise;
    expect(screen.getByText('Working out the download size…')).toBeVisible();
    expect(screen.queryByText('About 900.0 MiB to download')).toBeNull();
    await waitFor(() => {
      expect(answers).toHaveLength(2);
    });
    answers[1]?.resolve({ ...plan, versionId: '1.12.2', javaMajor: 8, runtimeBytes: 0 });
    expect(await screen.findByText('Java 8')).toBeVisible();
  });

  it('says the chosen version and its availability on one status line', async () => {
    setup(catalog('available'));
    const chosen = await screen.findByText('Selected: 1.21.1');
    const line = chosen.closest('[role="status"]');
    expect(line).not.toBeNull();
    expect(line).toHaveTextContent('Selected: 1.21.1 · Available from Mojang');
    expect(within(line as HTMLElement).queryAllByRole('status')).toHaveLength(0);
  });

  it('separates version types into tabs and searches within one', async () => {
    const calls = setup(catalog('available'));
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    expect(screen.getByLabelText('Name')).toHaveValue('1.21.1');
    const releases = screen.getByRole('list', { name: 'Releases' });
    expect(releases).toHaveTextContent('1.21.1');
    expect(releases).toHaveTextContent('Verified');
    expect(releases).not.toHaveTextContent('26.4-snapshot-4');
    expect(screen.getByRole('tab', { name: /Releases/ })).toHaveTextContent('2');

    fireEvent.click(screen.getByRole('tab', { name: /Snapshots/ }));
    expect(screen.getByText(/can damage worlds/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: /26\.4-snapshot-4/ }));
    expect(screen.getByText('Selected: 26.4-snapshot-4')).toBeVisible();
    expect(screen.getByLabelText('Name')).toHaveValue('26.4-snapshot-4');

    fireEvent.click(screen.getByRole('tab', { name: /Alpha/ }));
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'zzz' } });
    expect(screen.getByText('No matching versions.')).toBeVisible();
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'rd' } });
    fireEvent.click(screen.getByRole('button', { name: /rd-132211/ }));
    expect(screen.getByText(/Alpha, Classic and pre-Classic versions/)).toBeVisible();

    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'create_instance')?.args).toMatchObject({
        request: { payload: { displayName: 'rd-132211', versionId: 'rd-132211' } },
      });
    });
  });

  it("names a version of the launcher's own list by its name and source", async () => {
    const view = catalog('available');
    view.versions.push({
      id: '2.0-blue',
      versionType: 'release',
      releaseTime: '2013-04-01T00:00:00+00:00',
      verified: false,
      availability: 'available',
      special: {
        name: '2.0 Blue',
        title: 'Minecraft 2.0',
        group: 'joke',
        variant: null,
        note: null,
        server: false,
      },
    });
    const calls = setup(view);
    await screen.findByText('Selected: 1.21.1');
    fireEvent.click(screen.getByRole('tab', { name: /Special/ }));
    fireEvent.click(screen.getByRole('button', { name: /2\.0 Blue/ }));
    const line = screen.getByText(/Selected: /).closest('[role="status"]') as HTMLElement;
    // The name is isolated for right to left.
    expect(line).toHaveTextContent(
      "Selected: \u20682.0 Blue\u2069 · Available from the launcher's server",
    );
    expect(screen.getByLabelText('Name')).toHaveValue('2.0 Blue');
    expect(screen.queryByText(/crashes on launch/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'create_instance')?.args).toMatchObject({
        request: { payload: { displayName: '2.0 Blue', versionId: '2.0-blue' } },
      });
    });
  });

  it('warns that a build crashes at start', async () => {
    const view = catalog('available');
    view.versions.push({
      id: 'in-20100124-2310',
      versionType: 'old_alpha',
      releaseTime: '2010-01-24T23:10:00+00:00',
      verified: false,
      availability: 'available',
      special: {
        name: 'in-20100124-2310',
        title: null,
        group: 'indev',
        variant: null,
        note: 'crashes-at-start',
        server: false,
      },
    });
    setup(view);
    await screen.findByText('Selected: 1.21.1');
    fireEvent.click(screen.getByRole('tab', { name: /Special/ }));
    fireEvent.click(screen.getByRole('button', { name: /in-20100124-2310/ }));
    expect(screen.getByText(/This build crashes on launch/)).toBeVisible();
  });

  it('does not count a download without the catalog', async () => {
    const calls = setup(catalog('catalog_unavailable'));
    expect(await screen.findByText('Can’t reach the Mojang catalog')).toBeVisible();
    expect(screen.getByText('Download size not known yet')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Check again' })).toBeEnabled();
    expect(calls.some((c) => c.cmd === 'preview_install_plan')).toBe(false);
  });

  it('explains a stale catalog and can force a refresh', async () => {
    const calls = setup(catalog('available', true));
    expect(await screen.findByText(/last saved one/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'list_supported_versions').at(-1)?.args).toEqual({
        refresh: true,
      });
    });
  });

  it('offers the mod loaders as one group of pills whose hint follows the pick', async () => {
    setup(catalog('available'));
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    const group = screen.getByRole('group', { name: 'Mod loader' });
    expect(
      within(group)
        .getAllByRole('radio')
        .map((radio) => radio.getAttribute('value')),
    ).toEqual(['none', 'fabric', 'quilt', 'forge', 'neoforge', 'optifine', 'labymod']);
    expect(within(group).getByRole('radio', { name: 'None' })).toBeChecked();
    expect(group).toHaveAccessibleDescription('The unmodified game.');
    expect(screen.queryByLabelText('Fabric version')).toBeNull();

    fireEvent.click(within(group).getByRole('radio', { name: 'Fabric' }));
    expect(within(group).getByRole('radio', { name: 'Fabric' })).toBeChecked();
    expect(within(group).getByRole('radio', { name: 'None' })).not.toBeChecked();
    expect(group).toHaveAccessibleDescription('A lightweight loader for Fabric mods.');
    expect(await screen.findByLabelText('Fabric version')).toBeVisible();

    fireEvent.click(within(group).getByRole('radio', { name: 'None' }));
    expect(group).toHaveAccessibleDescription('The unmodified game.');
    expect(screen.queryByLabelText('Fabric version')).toBeNull();
    expect(screen.getByLabelText('Name')).toHaveValue('1.21.1');
  });

  it('installs a mod loader with a chosen game and loader version', async () => {
    const calls = setup(catalog('available'));
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: 'Fabric' }));
    expect(screen.getByRole('radio', { name: 'Fabric' })).toBeChecked();
    expect(
      await screen.findByText('Only Minecraft versions that Fabric supports are listed.'),
    ).toBeVisible();
    // Only what Fabric supports; 1.12.2 is hidden.
    const releases = screen.getByRole('list', { name: 'Releases' });
    expect(releases).toHaveTextContent('1.21.1');
    expect(releases).not.toHaveTextContent('1.12.2');
    const version = screen.getByLabelText('Fabric version');
    await waitFor(() => {
      expect(version).toHaveValue('0.16.14');
    });
    expect(screen.getByRole('option', { name: '\u20680.16.14\u2069 (recommended)' })).toBeVisible();
    expect(screen.getByRole('option', { name: '\u20680.17.0-beta.1\u2069 (beta)' })).toBeVisible();
    expect(screen.getByLabelText('Name')).toHaveValue('1.21.1 Fabric');
    fireEvent.change(version, { target: { value: '0.17.0-beta.1' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'create_instance')?.args).toMatchObject({
        request: {
          payload: {
            displayName: '1.21.1 Fabric',
            versionId: '1.21.1',
            loader: { kind: 'fabric', version: '0.17.0-beta.1' },
          },
        },
      });
    });
  });

  it('moves to a game version the loader supports', async () => {
    const calls = setup(catalog('available'));
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: 'Forge' }));
    expect(screen.getByRole('radio', { name: 'Forge' })).toBeChecked();
    expect(await screen.findByText('Selected: 1.12.2')).toBeVisible();
    await waitFor(() => {
      expect(screen.getByLabelText('Forge version')).toHaveValue('1.12.2-14.23.5.2859');
    });
    expect(
      screen.getByRole('option', { name: '\u206814.23.5.2859\u2069 (recommended)' }),
    ).toBeVisible();
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'preview_install_plan')?.args).toEqual({
        versionId: '1.12.2',
        loader: { kind: 'forge', version: '1.12.2-14.23.5.2859' },
      });
    });
  });

  it('adds LiteLoader next to Forge where it runs there', async () => {
    const calls = setup(catalog('available'), { initialLoader: 'forge' });
    expect(await screen.findByText('Selected: 1.12.2')).toBeVisible();
    await waitFor(() => {
      expect(screen.getByLabelText('Forge version')).toHaveValue('1.12.2-14.23.5.2859');
    });
    const add = screen.getByRole('switch', { name: 'Add LiteLoader' });
    expect(add).not.toBeChecked();
    fireEvent.click(add);
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'create_instance')?.args).toMatchObject({
        request: {
          payload: {
            versionId: '1.12.2',
            loader: { kind: 'forge', version: '1.12.2-14.23.5.2859' },
            liteloader: true,
          },
        },
      });
    });
  });

  it('runs Forge on 1.7.10 with lwjgl3ify when it is switched on', async () => {
    const view = catalog('available');
    view.versions.push(release1710);
    const calls = setup(view, {
      initialLoader: 'forge',
      override: (cmd, args) => {
        const a = args as { kind?: string; gameVersion?: string };
        if (cmd === 'list_loader_game_versions' && a.kind === 'forge') return ['1.7.10'];
        if (cmd !== 'list_loader_versions') return undefined;
        if (a.kind === 'forge')
          return [
            {
              id: '1.7.10-10.13.4.1614-1.7.10',
              label: '10.13.4.1614',
              stable: true,
              recommended: true,
            },
          ];
        if (a.kind === 'lwjgl3ify')
          return [
            { id: '3.1.0', label: '3.1.0', stable: true, recommended: true },
            { id: '3.0.33', label: '3.0.33', stable: true, recommended: false },
          ];
        return undefined;
      },
    });
    expect(await screen.findByText('Selected: 1.7.10')).toBeVisible();
    // No pill of its own: a switch under Forge.
    expect(screen.queryByRole('radio', { name: /lwjgl3ify/ })).toBeNull();
    const turn = await screen.findByRole('switch', { name: 'New Java 25 (lwjgl3ify)' });
    expect(turn).not.toBeChecked();
    fireEvent.click(turn);
    // LiteLoader does not run with it.
    expect(screen.queryByRole('switch', { name: 'Add LiteLoader' })).toBeNull();
    await waitFor(() => {
      expect([...calls].reverse().find((c) => c.cmd === 'preview_install_plan')?.args).toEqual({
        versionId: '1.7.10',
        loader: { kind: 'lwjgl3ify', version: '3.1.0' },
      });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'create_instance')?.args).toMatchObject({
        request: {
          payload: {
            versionId: '1.7.10',
            loader: { kind: 'lwjgl3ify', version: '3.1.0' },
          },
        },
      });
    });
    const made = calls.find((c) => c.cmd === 'create_instance')?.args as {
      request: { payload: Record<string, unknown> };
    };
    expect(made.request.payload).not.toHaveProperty('liteloader');
  });

  it('offers lwjgl3ify on 1.7.10 only, on a phone too', async () => {
    setup(catalog('available'), { initialLoader: 'forge' });
    expect(await screen.findByText('Selected: 1.12.2')).toBeVisible();
    await screen.findByRole('switch', { name: 'Add LiteLoader' });
    expect(screen.queryByRole('switch', { name: 'New Java 25 (lwjgl3ify)' })).toBeNull();
    cleanup();
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    try {
      const view = catalog('available');
      view.versions.push(release1710);
      setup(view, {
        initialLoader: 'forge',
        override: (cmd, args) => {
          const a = args as { kind?: string };
          if (cmd === 'list_loader_game_versions' && a.kind === 'forge') return ['1.7.10'];
          if (cmd === 'list_loader_versions' && a.kind === 'lwjgl3ify')
            return [{ id: '3.1.0', label: '3.1.0', stable: true, recommended: true }];
          return undefined;
        },
      });
      expect(await screen.findByText('Selected: 1.7.10')).toBeVisible();
      expect(
        await screen.findByRole('switch', { name: 'New Java 25 (lwjgl3ify)' }),
      ).not.toBeChecked();
    } finally {
      vi.restoreAllMocks();
    }
  });

  it('starts with the loader asked for and lists only what it supports', async () => {
    setup(catalog('available'), { initialLoader: 'fabric' });
    const fabric = await screen.findByRole('radio', { name: 'Fabric' });
    expect(fabric).toBeChecked();
    expect(
      await screen.findByText('Only Minecraft versions that Fabric supports are listed.'),
    ).toBeVisible();
    const releases = screen.getByRole('list', { name: 'Releases' });
    expect(releases).toHaveTextContent('1.21.1');
    expect(releases).not.toHaveTextContent('1.12.2');
    // Fabric supports no snapshot, beta or alpha here: no tabs to choose from.
    expect(screen.queryByRole('tablist')).toBeNull();
    await waitFor(() => {
      expect(screen.getByLabelText('Fabric version')).toHaveValue('0.16.14');
    });
    expect(screen.getByLabelText('Name')).toHaveValue('1.21.1 Fabric');
  });

  it('moves to a supported version when the loader answers before the catalog', async () => {
    const view = deferred<CatalogView>();
    const calls = setup(catalog('available'), {
      initialLoader: 'forge',
      override: (cmd) => (cmd === 'list_supported_versions' ? view.promise : undefined),
    });
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'list_loader_game_versions')).toBe(true);
    });
    expect(screen.getByText('Choose a version.')).toBeVisible();
    view.resolve(catalog('available'));
    expect(await screen.findByText('Selected: 1.12.2')).toBeVisible();
    await waitFor(() => {
      expect(screen.getByLabelText('Forge version')).toHaveValue('1.12.2-14.23.5.2859');
    });
  });

  it('goes back to the installations from the back button', async () => {
    const onDone = vi.fn();
    setup(catalog('available'), { onDone });
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    expect(screen.getByRole('heading', { level: 2, name: 'New installation' })).toHaveFocus();
    const back = screen.getByRole('button', { name: 'Back to installations' });
    expect(back).toHaveAttribute('title', 'Back to installations');
    fireEvent.click(back);
    expect(onDone).toHaveBeenCalledTimes(1);
    expect(onDone).toHaveBeenLastCalledWith();
  });

  it('tries a failed loader request again and clears its error', async () => {
    let fails = 1;
    const calls = setup(catalog('available'), {
      override: (cmd) => {
        if (cmd === 'list_loader_versions' && fails > 0) {
          fails -= 1;
          return Promise.reject(new Error('The Fabric servers did not answer.'));
        }
        return undefined;
      },
    });
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: 'Fabric' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'The Fabric servers did not answer.',
    );
    expect(screen.getByLabelText('Fabric version')).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Create and download' })).toHaveAttribute(
      'aria-disabled',
      'true',
    );

    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(screen.getByLabelText('Fabric version')).toHaveValue('0.16.14');
    });
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull();
    expect(calls.filter((c) => c.cmd === 'list_loader_versions')).toHaveLength(2);
    expect(screen.getByRole('button', { name: 'Create and download' })).not.toHaveAttribute(
      'aria-disabled',
    );
  });

  it('clears a failed loader list once the same loader answers', async () => {
    let fails = 1;
    setup(catalog('available'), {
      override: (cmd) => {
        if (cmd === 'list_loader_game_versions' && fails > 0) {
          fails -= 1;
          return Promise.reject(new Error('Fabric is not reachable.'));
        }
        return undefined;
      },
    });
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: 'Fabric' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Fabric is not reachable.');
    // Another loader and back: the request runs again and its success clears the error.
    fireEvent.click(screen.getByRole('radio', { name: 'Forge' }));
    expect(screen.queryByRole('alert')).toBeNull();
    fireEvent.click(screen.getByRole('radio', { name: 'Fabric' }));
    await waitFor(() => {
      expect(screen.getByLabelText('Fabric version')).toHaveValue('0.16.14');
    });
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('says so when the loader supports no version in the catalog', async () => {
    setup(catalog('available'));
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: 'Quilt' }));
    expect(
      await screen.findByText(
        'Quilt doesn’t support any version in the Mojang catalog. Choose another loader or check the catalog again.',
      ),
    ).toBeVisible();
    expect(screen.queryByRole('list', { name: 'Releases' })).toBeNull();
    expect(screen.getByText('Quilt has no version for Minecraft 1.21.1.')).toBeVisible();
    expect(screen.getByLabelText('Quilt version')).toBeDisabled();
    expect(screen.queryByText('Loading versions…')).toBeNull();
    expect(screen.getByRole('button', { name: 'Create and download' })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
  });

  it('keeps a typed name within the limit the core accepts', async () => {
    const calls = setup(catalog('available'));
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    const name = screen.getByLabelText('Name');
    expect(name).toHaveAttribute('maxLength', '64');
    const junk = `<img src=x onerror=alert(1)>${'é'.repeat(200)}`;
    fireEvent.change(name, { target: { value: junk } });
    expect((name as HTMLInputElement).value).toBe(junk.slice(0, 64));
    expect(document.querySelector('img')).toBeNull();
    fireEvent.change(name, { target: { value: '   ' } });
    expect(screen.getByRole('button', { name: 'Create and download' })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
    fireEvent.change(name, { target: { value: '  Creative  ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'create_instance')?.args).toMatchObject({
        request: { payload: { displayName: '  Creative  ', versionId: '1.21.1' } },
      });
    });
  });

  it('creates, gives the picture and skins, chooses it and starts its install', async () => {
    const onDone = vi.fn();
    const calls = setup(catalog('available'), { onDone });
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: 'Chest' }));
    fireEvent.click(screen.getByRole('switch', { name: /Launcher skins/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalledWith('made');
    });
    const sent = calls.map((c) => c.cmd);
    expect(sent.filter((c) => c === 'create_instance')).toHaveLength(1);
    expect(calls.find((c) => c.cmd === 'set_instance_icon')?.args).toMatchObject({
      request: { payload: { instanceId: 'made', icon: { kind: 'art', key: 'chest' } } },
    });
    expect(calls.find((c) => c.cmd === 'update_instance_settings')?.args).toMatchObject({
      request: { payload: { instanceId: 'made', launcherSkins: false } },
    });
    expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
      request: { payload: { selectedInstanceId: 'made' } },
    });
    expect(sent.indexOf('install_instance')).toBeGreaterThan(sent.indexOf('set_app_settings'));
  });

  it('does not create a second installation when its install is tried again', async () => {
    let installs = 0;
    const onDone = vi.fn();
    const calls = setup(catalog('available'), {
      onDone,
      override: (cmd) => {
        if (cmd !== 'install_instance') return undefined;
        installs += 1;
        return installs === 1 ? Promise.reject(new Error('Offline.')) : { operationId: 'op' };
      },
    });
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    expect(await screen.findByText(/Offline/)).toBeVisible();
    expect(onDone).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalledWith('made');
    });
    expect(calls.filter((c) => c.cmd === 'create_instance')).toHaveLength(1);
    expect(installs).toBe(2);
  });
  it('starts on the version asked for when it arrives after the list read before (U02)', async () => {
    const full = catalog('available');
    const older = { ...full, versions: full.versions.filter((v) => v.id !== '1.12.2') };
    setup(older);
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    cleanup();
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === 'list_supported_versions') return full;
      if (cmd === 'preview_install_plan') return plan;
      return null;
    });
    render(<CreateInstanceForm onDone={() => undefined} initialVersion="1.12.2" />);
    expect(await screen.findByText('Selected: 1.12.2')).toBeVisible();
  });

  it('keeps the version the player picked when the list arrives (U02)', async () => {
    setup(catalog('available'));
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    cleanup();
    const later = deferred<CatalogView>();
    mockIPC((cmd) => {
      if (cmd === 'list_supported_versions') return later.promise;
      if (cmd === 'preview_install_plan') return plan;
      return null;
    });
    render(<CreateInstanceForm onDone={() => undefined} initialVersion="1.21.1" />);
    fireEvent.click(screen.getByRole('button', { name: /^1\.12\.2/ }));
    expect(screen.getByText('Selected: 1.12.2')).toBeVisible();
    later.resolve(catalog('available'));
    await waitFor(() => {
      expect(screen.getByText('Selected: 1.12.2')).toBeVisible();
    });
  });

  it('sends the skins choice again on a retry after the first change was saved (U04)', async () => {
    let installs = 0;
    const onDone = vi.fn();
    const calls = setup(catalog('available'), {
      onDone,
      override: (cmd, args) => {
        if (cmd === 'update_instance_settings') {
          const payload = (args as { request: { payload: { launcherSkins: boolean } } }).request
            .payload;
          return instanceFixture({ id: 'made', launcherSkins: payload.launcherSkins });
        }
        if (cmd !== 'install_instance') return undefined;
        installs += 1;
        return installs === 1 ? Promise.reject(new Error('Offline.')) : { operationId: 'op' };
      },
    });
    expect(await screen.findByText('Selected: 1.21.1')).toBeVisible();
    const skins = screen.getByRole('switch', { name: /Launcher skins/ });
    fireEvent.click(skins);
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    expect(await screen.findByText(/Offline/)).toBeVisible();
    fireEvent.click(skins);
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalledWith('made');
    });
    const sent = calls
      .filter((c) => c.cmd === 'update_instance_settings')
      .map(
        (c) =>
          (c.args as { request: { payload: { launcherSkins: boolean } } }).request.payload
            .launcherSkins,
      );
    expect(sent).toEqual([false, true]);
  });
});
