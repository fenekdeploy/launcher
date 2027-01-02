import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  AppSnapshot,
  ContentJobView,
  CrashAction,
  CrashDiagnosis,
  CrashKind,
  InstanceSummary,
  ModsFix,
  RunSummary,
} from '../../lib/contracts';
import { appStore } from '../../lib/store';
import { loadLanguage, setLanguage, strings } from '../../lib/strings';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { crashText } from '../diagnostics/crashText';
import { onShowChat } from '../friends/showChat';
import { onOpenUpdateAsked } from '../updates/openUpdate';
import { handed } from '../friends/fenekStore';
import { CrashHelp } from './CrashHelp';

/** Opens "What to do", behind "?" after the cause. */
function whatToDo(): void {
  fireEvent.click(screen.getByRole('button', { name: 'Help: What to do' }));
}

/** The card's actions in order, without the "?" buttons. */
function actionNames(): string[] {
  return screen
    .getAllByRole('button')
    .map((b) => b.textContent)
    .map((name) => name.trim())
    .filter((name) => name !== '');
}

/** Presses a row of the crash card's "Details". */
function pressRow(name: string): void {
  const details = screen.getByRole('button', { name: 'Details' });
  if (details.getAttribute('aria-expanded') !== 'true') fireEvent.click(details);
  fireEvent.click(screen.getByRole('button', { name }));
}

const diagnosis: CrashDiagnosis = {
  kind: 'out_of_memory',
  details: { area: 'Java heap space', memory: '2048', suggested: '4096', exitCode: '-1' },
  evidence: ['java.lang.OutOfMemoryError: Java heap space'],
  suspects: ['Alex’s Mobs (alexsmobs)'],
  report: 'crash-2026-10-18_12.21.54-client.txt',
  actions: ['memory_settings', 'open_crash_reports', 'open_mods'],
  notes: [
    {
      kind: 'mod_for_other_loader',
      details: { file: 'sodium-fabric-0.5.13.jar', loader: 'Fabric' },
    },
  ],
};

const run: RunSummary & { diagnosis: CrashDiagnosis } = {
  runId: 'run-1',
  kind: 'game',
  instanceId: 'i-1',
  state: 'failed',
  startedAt: '2026-10-18T12:00:00Z',
  endedAt: '2026-10-18T12:01:00Z',
  exitCode: -1,
  durationMs: 60000,
  drainTimedOut: false,
  outputTail: [],
  outputLinesDropped: 0,
  loggingDegraded: false,
  error: null,
  signal: null,
  diagnosis,
  server: null,
};

const kinds: CrashKind[] = [
  'jvm_option',
  'heap_unavailable',
  'java_too_old',
  'java_too_new',
  'missing_dependency',
  'wrong_dependency_version',
  'wrong_minecraft_version',
  'loader_too_old',
  'incompatible_mods',
  'duplicate_mods',
  'mod_for_other_loader',
  'corrupt_mod_file',
  'corrupt_config',
  'mixin_failed',
  'mod_failed_to_load',
  'optifine_conflict',
  'out_of_memory',
  'pack_needs_memory',
  'system_memory',
  'killed',
  'opengl_unsupported',
  'graphics_driver',
  'overlay',
  'native_crash',
  'missing_native_library',
  'broken_installation',
  'disk_full',
  'file_access',
  'world_load_failed',
  'ticking_entity',
  'ticking_block_entity',
  'server_hang',
  'debug_crash',
  'game_crash',
  'not_responding',
  'terminated',
  'console_question',
  'phone_memory',
  'phone_graphics',
  'phone_crash',
  'unknown',
];

const full: Record<string, string> = {
  option: '-XX:+NoSuchFlag',
  options: '-Xmx96M',
  memory: '2048',
  suggested: '4096',
  required: '21',
  found: '17',
  mod: 'Create',
  modId: 'create',
  dependency: 'Fabric API',
  dependencyId: 'fabric-api',
  count: '3',
  files: 'a.jar, b.jar',
  file: 'a.jar',
  loader: 'Fabric',
  place: 'mods',
  error: '65542',
  module: 'nvoglv64.dll',
  vendor: 'nvidia',
  program: 'RTSSHooks64',
  signal: 'SIGSEGV',
  library: 'liblwjgl.so',
  description: 'Ticking entity',
  exception: 'java.lang.NullPointerException',
  entity: 'minecraft:zombie',
  block: 'create:press',
  position: '1, 2, 3',
  seconds: '60',
  exitCode: '1',
};

describe('CrashHelp', () => {
  afterEach(() => {
    setLanguage('en');
  });

  it('explains the cause, offers its actions and shows the evidence', () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return null;
    });
    const onEditSettings = vi.fn();
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={run}
        onEditSettings={onEditSettings}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    const region = screen.getByRole('region', { name: 'Why the game stopped' });
    // Under the installation's name (h3) on Installations.
    expect(screen.getByRole('heading', { name: 'Why the game stopped' })).toHaveProperty(
      'tagName',
      'H4',
    );
    expect(region).toHaveTextContent('The game ran out of memory');
    expect(region).toHaveTextContent('The game used up all 2048 MiB it was given.');
    // What to do waits behind "?" after the cause.
    expect(screen.queryByText(/4096 MiB is a good start/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Help: What to do' }));
    expect(screen.getByRole('tooltip')).toHaveTextContent('4096 MiB is a good start');
    // The evidence, the folders and the log wait in "Details".
    expect(region).not.toHaveTextContent('Mods the crash report points to');
    expect(screen.queryByRole('button', { name: 'Open crash reports' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Details' }));
    expect(region).toHaveTextContent('Mods the crash report points to: Alex’s Mobs (alexsmobs)');
    expect(region).toHaveTextContent(
      'sodium-fabric-0.5.13.jar is a Fabric mod, so this installation’s loader can’t run it.',
    );
    expect(region).toHaveTextContent(
      'Exit code -1 · Crash report: crash-2026-10-18_12.21.54-client.txt',
    );
    expect(region).toHaveTextContent('java.lang.OutOfMemoryError: Java heap space');
    fireEvent.click(screen.getByRole('button', { name: 'Memory settings' }));
    expect(onEditSettings).toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Open crash reports' }));
    expect(calls.find((c) => c.cmd === 'open_instance_folder')?.args).toMatchObject({
      request: { payload: { instanceId: 'i-1', folder: 'crash-reports' } },
    });
    // "Did it help?" waits for a fix the launcher made itself.
    expect(region).not.toHaveTextContent('Did this explanation help?');
    // The report to the developers is in sight, under the buttons.
    fireEvent.click(within(region).getByRole('button', { name: 'Send a report' }));
    expect(screen.getByRole('dialog', { name: 'Report to the developers' })).toBeVisible();
    expect(calls.find((c) => c.cmd === 'preview_crash_report')?.args).toEqual({
      subject: { type: 'game', runId: 'run-1', instanceId: 'i-1' },
    });
  });

  it('names the antivirus only when the game could not check its connections', () => {
    mockIPC(() => null);
    const { rerender } = render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={run}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    const region = screen.getByRole('region', { name: 'Why the game stopped' });
    expect(region).not.toHaveTextContent('antivirus');
    rerender(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={{ ...run, untrusted: true }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    expect(region).toHaveTextContent(
      'Also found: Your antivirus is blocking the game from loading skins and accessing servers',
    );
    expect(region).toHaveTextContent('add Java to the exceptions for HTTPS');
  });

  it('opens the site’s page of the cause, in the launcher’s language', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'open_crash_help' && calls.filter((c) => c.cmd === cmd).length > 1)
        throw new Error('refused');
      return null;
    });
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={run}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    pressRow('More on the site');
    expect(calls.find((c) => c.cmd === 'open_crash_help')?.args).toEqual({
      kind: 'out_of_memory',
      language: 'en',
    });
    // A refusal shows, not a silent button.
    pressRow('More on the site');
    expect(await screen.findByRole('alert')).toBeVisible();
  });

  it('asks Fenek with the game, the cause and the mods, never a file', () => {
    mockIPC(() => null);
    const shown: string[] = [];
    const stop = onShowChat((room) => shown.push(room));
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={{
          ...run,
          diagnosis: { ...diagnosis, suspects: [...diagnosis.suspects, '../../evil/path.jar'] },
        }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Ask Fenek' }));
    stop();
    expect(shown).toEqual(['fenek']);
    expect(handed()?.said).toBe('');
    const question = handed()?.question ?? '';
    expect(question).toContain(crashText(diagnosis).title);
    expect(question).toContain('Alex’s Mobs (alexsmobs)');
    expect(question).not.toContain('evil');
    expect(question).not.toContain(diagnosis.report ?? 'x');
    expect(question).toMatch(/What should I do\?$/);
  });

  it('tells Fenek which library a crash outside Java names, and never a path', () => {
    mockIPC(() => null);
    const asked = (module: string) => {
      const crash: CrashDiagnosis = {
        ...diagnosis,
        kind: 'phone_crash',
        details: { module, signal: 'SIGSEGV' },
        suspects: [],
        notes: [],
      };
      const view = render(
        <CrashHelp
          instance={instanceFixture({ id: 'i-1' })}
          run={{ ...run, diagnosis: crash }}
          onEditSettings={() => undefined}
          onOpenBackups={() => undefined}
          busy={false}
        />,
      );
      fireEvent.click(screen.getByRole('button', { name: 'Ask Fenek' }));
      view.unmount();
      return handed()?.question ?? '';
    };
    const question = asked('libjvm.so');
    expect(question).toContain('libjvm.so');
    expect(question).toContain('SIGSEGV');
    expect(question).toMatch(/What should I do\?$/);
    expect(asked('/data/user/0/alex/libjvm.so')).not.toContain('alex');
  });

  it('offers the mod the game needs from the catalog, and only when it has one', async () => {
    const missing: CrashDiagnosis = {
      ...diagnosis,
      kind: 'wrong_dependency_version',
      details: { mod: 'Iris', dependency: 'Sodium', dependencyId: 'sodium', required: '0.6' },
      notes: [],
      actions: ['update_mod', 'open_mods'],
    };
    const calls: { cmd: string; args: unknown }[] = [];
    let answer: unknown = {
      modId: 'sodium',
      projectId: 'p-1',
      title: 'Sodium',
      icon: null,
      versionId: 'v-2',
      number: '0.6.0',
      installed: 'mods/sodium-0.5.jar',
      replaces: null,
    };
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'mods_fix') return answer;
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      if (cmd === 'mods_plan') {
        return {
          items: [],
          missing: [],
          conflicts: [],
          misfit: null,
          totalBytes: 0,
          approval: null,
          turnOn: [],
          problems: [],
          instead: null,
        };
      }
      return null;
    });
    // An earlier test's late answer may have left the store without a snapshot.
    appStore.refresh();
    await waitFor(() => {
      expect(appStore.getState()).toMatchObject({ snapshot: { currentRun: null } });
    });
    const view = (
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={{ ...run, diagnosis: missing }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />
    );
    const { unmount } = render(view);
    // Asked about the mod the loader named; the plan opens on a click.
    fireEvent.click(await screen.findByRole('button', { name: 'Update Sodium' }));
    expect(calls.find((c) => c.cmd === 'mods_fix')?.args).toEqual({
      instanceId: 'i-1',
      modId: 'sodium',
    });
    expect(await screen.findByRole('dialog')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'mods_plan')?.args).toMatchObject({
      payload: { instanceId: 'i-1', version: 'v-2', replaces: null },
    });
    unmount();

    // Nothing better in the catalog: only the folder.
    answer = null;
    render(view);
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'mods_fix')).toHaveLength(2);
    });
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.queryByRole('button', { name: /^(Update|Install) / })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Details' }));
    expect(screen.getByRole('button', { name: 'Open mods folder' })).toBeVisible();
  });

  it('offers to put back the mods and worlds from before a change', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'mods_restore_point')
        return {
          at: 1_790_000_000,
          until: 1_790_604_800,
          ranWell: false,
          whole: false,
          worlds: ['Home'],
          changed: [],
          withoutWorlds: false,
        };
      if (cmd === 'mods_restore_old')
        return { files: 4, worlds: ['Home'], lost: [], whole: false, reinstall: false };
      return null;
    });
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={run}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Put back as it was' }));
    expect(await screen.findByText(/The mods and worlds are back to how/)).toBeVisible();
    const undo = calls.find((c) => c.cmd === 'mods_restore_old')?.args as {
      request: { payload: unknown };
    };
    expect(undo.request.payload).toEqual({ instanceId: 'i-1', worlds: true });
    expect(screen.queryByRole('button', { name: 'Put back as it was' })).toBeNull();
  });

  it('starts a game closed while it loaded again, and offers memory only later', () => {
    mockIPC(() => null);
    const onPlay = vi.fn();
    const show = (over: Partial<CrashDiagnosis>) =>
      render(
        <CrashHelp
          instance={instanceFixture({ id: 'i-1' })}
          run={{
            ...run,
            exitCode: -805306369,
            diagnosis: {
              ...diagnosis,
              kind: 'not_responding',
              details: {},
              evidence: [],
              suspects: [],
              notes: [],
              actions: [],
              report: null,
              ...over,
            },
          }}
          onEditSettings={() => undefined}
          onOpenBackups={() => undefined}
          onPlay={onPlay}
          busy={false}
        />,
      );
    const loading = show({ details: { area: 'loading' } });
    expect(loading.container).toHaveTextContent('The game was closed while loading');
    expect(loading.container).toHaveTextContent('that’s normal, just wait');
    expect(actionNames().slice(0, 2)).toEqual(['Play again', 'Ask Fenek']);
    fireEvent.click(screen.getByRole('button', { name: 'Play again' }));
    expect(onPlay).toHaveBeenCalledWith('i-1');
    loading.unmount();

    const played = show({
      details: { memory: '4096', suggested: '6144' },
      actions: ['raise_memory', 'memory_settings'],
      fix: { memoryMib: 6144 },
    });
    expect(played.container).toHaveTextContent('The game froze and was closed');
    expect(actionNames().slice(0, 2)).toEqual(['Give the game 6.0 GiB', 'Ask Fenek']);
    played.unmount();

    // Enough memory already: nothing about it.
    show({ details: { memory: '6144' } });
    expect(screen.queryByRole('button', { name: /GiB|Memory/ })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Play again' })).toBeNull();
  });

  it('offers the game again once a mod is off: two buttons, Fenek and Details in words', async () => {
    mockIPC(() => null);
    const onPlay = vi.fn();
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={{
          ...run,
          diagnosis: {
            ...diagnosis,
            kind: 'mixin_failed',
            details: { modId: 'broken' },
            notes: [],
            actions: ['disable_mod', 'open_mods'],
            fix: { disable: 'broken-1.0.jar' },
          },
        }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        onPlay={onPlay}
        busy={false}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Turn off broken-1.0.jar' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Play again' }));
    expect(onPlay).toHaveBeenCalledWith('i-1');
    expect(actionNames().slice(0, 4)).toEqual([
      'Play again',
      'Turn it back on',
      'Ask Fenek',
      'Details',
    ]);
    pressRow('Send a report');
    expect(screen.getByRole('dialog', { name: 'Report to the developers' })).toBeVisible();
  });

  it('presses the fix the uninstaller’s button named, once, and plays', async () => {
    const calls: string[] = [];
    let answer: unknown = null;
    mockIPC((cmd) => {
      calls.push(cmd);
      return cmd === 'mods_fix' ? answer : null;
    });
    const onPlay = vi.fn();
    const card = (over: Partial<CrashDiagnosis>, press: CrashAction) => (
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={{ ...run, diagnosis: { ...diagnosis, notes: [], ...over } }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        onPlay={onPlay}
        busy={false}
        press={press}
      />
    );
    const mixin: Partial<CrashDiagnosis> = {
      kind: 'mixin_failed',
      details: { modId: 'broken' },
      actions: ['disable_mod', 'open_mods'],
      fix: { disable: 'broken-1.0.jar' },
    };
    const view = render(card(mixin, 'disable_mod'));
    await waitFor(() => {
      expect(onPlay).toHaveBeenCalledWith('i-1');
    });
    view.rerender(card(mixin, 'disable_mod'));
    expect(calls.filter((c) => c === 'mods_set_enabled')).toHaveLength(1);
    expect(onPlay).toHaveBeenCalledOnce();
    view.unmount();
    // A pinned mod waits for the player's own word.
    answer = {
      modId: 'sodium',
      projectId: 'p-1',
      title: 'Sodium',
      icon: null,
      versionId: 'v-2',
      number: '0.6.0',
      installed: 'mods/sodium.jar',
      replaces: null,
      pinned: true,
    };
    render(
      card(
        {
          kind: 'missing_dependency',
          details: { dependencyId: 'sodium' },
          actions: ['update_mod'],
        },
        'update_mod',
      ),
    );
    expect(await screen.findByRole('button', { name: /Unpin and update/ })).toBeVisible();
    expect(onPlay).toHaveBeenCalledOnce();
  });

  it('fixes in one click: turns the mod off and back on, gives memory, puts in Java', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'mods_kept_at') return null;
      if (cmd === 'repair_instance') return { operationId: 'op-1', requestId: 'r', kind: 'repair' };
      return null;
    });
    const payloads = (cmd: string) =>
      calls
        .filter((c) => c.cmd === cmd)
        .map((c) => (c.args as { request: { payload: unknown } }).request.payload);
    const mixin: CrashDiagnosis = {
      ...diagnosis,
      kind: 'mixin_failed',
      details: { modId: 'broken' },
      notes: [],
      actions: ['disable_mod', 'open_mods'],
      fix: { disable: 'broken-1.0.jar' },
    };
    const instance = instanceFixture({ id: 'i-1' });
    const { unmount } = render(
      <CrashHelp
        instance={instance}
        run={{ ...run, diagnosis: mixin }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Turn off broken-1.0.jar' }));
    expect(await screen.findByText(/broken-1\.0\.jar is off/)).toBeVisible();
    expect(payloads('mods_set_enabled')).toEqual([
      { instanceId: 'i-1', path: 'mods/broken-1.0.jar', enabled: false },
    ]);
    expect(screen.queryByRole('button', { name: 'Turn off broken-1.0.jar' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Turn it back on' }));
    expect(await screen.findByText('broken-1.0.jar is on again.')).toBeVisible();
    expect(payloads('mods_set_enabled')[1]).toEqual({
      instanceId: 'i-1',
      path: 'mods/broken-1.0.jar.disabled',
      enabled: true,
    });
    unmount();

    const oom: CrashDiagnosis = {
      ...diagnosis,
      actions: ['raise_memory', 'memory_settings'],
      fix: { memoryMib: 6144 },
    };
    const second = render(
      <CrashHelp
        instance={instance}
        run={{ ...run, diagnosis: oom }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Give the game 6.0 GiB' }));
    expect(await screen.findByText(/The game now has 6\.0 GiB of memory/)).toBeVisible();
    expect(payloads('update_instance_settings')).toEqual([
      { instanceId: 'i-1', maxHeapMib: 6144, resolution: instance.resolution, memoryAuto: false },
    ]);
    second.unmount();

    const java: CrashDiagnosis = {
      ...diagnosis,
      kind: 'java_too_old',
      details: { required: '21', found: '17' },
      notes: [],
      actions: ['install_java', 'java_settings'],
      fix: { javaMajor: 21 },
    };
    render(
      <CrashHelp
        instance={instance}
        run={{ ...run, diagnosis: java }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Install Java 21' }));
    expect(await screen.findByText(/The launcher is installing Java 21/)).toBeVisible();
    expect(payloads('use_launcher_java')).toEqual([{ instanceId: 'i-1', major: 21 }]);
    expect(calls.map((c) => c.cmd)).toContain('repair_instance');
  });

  it('shows the team’s known solution in place of the general advice, its button first', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'crash_solution')
        return {
          known: {
            text: 'GeckoLib 4.2 breaks with this pack: turn it off until 4.3.',
            lang: 'en',
            action: 'disable_mod',
            disable: 'geckolib-4.2.jar',
            mod: 'geckolib',
          },
        };
      return null;
    });
    const instance = instanceFixture({ id: 'i-1' });
    const solved: CrashDiagnosis = {
      ...diagnosis,
      notes: [],
      signature: 'out_of_memory:heap',
    };
    render(
      <CrashHelp
        instance={instance}
        run={{ ...run, diagnosis: solved }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    await screen.findByRole('button', { name: 'Turn off geckolib' });
    whatToDo();
    expect(
      await screen.findByText('GeckoLib 4.2 breaks with this pack: turn it off until 4.3.'),
    ).toBeVisible();
    expect(screen.getByText(/Solution from the launcher team/)).toBeVisible();
    expect(screen.queryByText(crashText(solved).fix)).toBeNull();
    const buttons = actionNames();
    expect(buttons[0]).toBe('Turn off geckolib');
    expect(JSON.stringify(calls.find((c) => c.cmd === 'crash_solution')?.args)).toContain(
      'out_of_memory:heap',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Turn off geckolib' }));
    await waitFor(() => {
      expect(JSON.stringify(calls.filter((c) => c.cmd === 'mods_set_enabled'))).toContain(
        'mods/geckolib-4.2.jar',
      );
    });
  });

  it('keeps the general advice when no solution is known or the crash has no signature', async () => {
    const asked: string[] = [];
    mockIPC((cmd) => {
      asked.push(cmd);
      return null;
    });
    const instance = instanceFixture({ id: 'i-1' });
    const { unmount } = render(
      <CrashHelp
        instance={instance}
        run={{ ...run, diagnosis: { ...diagnosis, signature: 'out_of_memory:heap' } }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    await waitFor(() => {
      expect(asked).toContain('crash_solution');
    });
    whatToDo();
    expect(screen.getByText(crashText(diagnosis).fix)).toBeVisible();
    expect(screen.queryByText(/Solution from the launcher team/)).toBeNull();
    unmount();
    asked.length = 0;
    render(
      <CrashHelp
        instance={instance}
        run={{ ...run, diagnosis }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    await act(async () => {
      await Promise.resolve();
    });
    expect(asked).not.toContain('crash_solution');
  });

  it('asks Fenek about the error lines only on the press, and shows his checked answer', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    let answer: unknown = {
      outcome: 'answer',
      cause: 'Sodium could not prepare the world with this Iris. Turn Sodium off.',
      lang: 'en',
      action: 'disable_mod',
      disable: 'sodium-0.6.jar',
      mod: 'sodium',
    };
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'crash_ask') return answer;
      return null;
    });
    const instance = instanceFixture({ id: 'i-1' });
    const unknown: CrashDiagnosis = {
      ...diagnosis,
      kind: 'unknown',
      details: {},
      actions: ['open_crash_reports'],
      notes: [],
      signature: 'unknown:x',
    };
    const view = render(
      <CrashHelp
        instance={instance}
        run={{ ...run, diagnosis: unknown }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    // One Fenek on the card: his button asks about the error lines, and what is sent is
    // behind the card's one "?".
    const ask = await screen.findByRole('button', { name: 'Ask Fenek' });
    expect(screen.getAllByRole('button', { name: 'Ask Fenek' })).toHaveLength(1);
    const sent =
      'Only the error lines from the log and your mod list are sent. Your nick and file paths aren’t.';
    expect(screen.queryByText(sent)).toBeNull();
    whatToDo();
    expect(await screen.findByText(sent)).toBeVisible();
    expect(calls.some((c) => c.cmd === 'crash_ask')).toBe(false);
    fireEvent.click(ask);
    expect(
      await screen.findByText(
        'Sodium could not prepare the world with this Iris. Turn Sodium off.',
      ),
    ).toBeVisible();
    expect(calls.find((c) => c.cmd === 'crash_ask')?.args).toEqual({
      instanceId: 'i-1',
      runId: 'run-1',
      kind: 'unknown',
      signature: 'unknown:x',
      language: 'en',
    });
    fireEvent.click(screen.getByRole('button', { name: 'Turn off sodium' }));
    await waitFor(() => {
      expect(JSON.stringify(calls.filter((c) => c.cmd === 'mods_set_enabled'))).toContain(
        'mods/sodium-0.6.jar',
      );
    });
    // More in the chat: the answer joins Fenek's conversation, the crash is written in.
    const shown: string[] = [];
    const stop = onShowChat((room) => shown.push(room));
    fireEvent.click(screen.getByRole('button', { name: 'Ask more in chat' }));
    stop();
    expect(shown).toEqual(['fenek']);
    expect(handed()?.said).toBe(
      'Sodium could not prepare the world with this Iris. Turn Sodium off.',
    );
    expect(handed()?.question).toMatch(/What should I do\?$/);
    fireEvent.click(screen.getByRole('button', { name: 'Yes' }));
    expect(await screen.findByText('Thanks for letting us know.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'send_explanation_feedback')?.args).toEqual({
      kind: 'unknown',
      signature: 'unknown:x',
      helpful: true,
      helper: true,
    });
    view.unmount();

    // The day's questions spent: signing in is offered, and the chat, then asking again.
    answer = { outcome: 'limit', signedIn: false };
    const again = render(
      <CrashHelp
        instance={instance}
        run={{ ...run, runId: 'run-2', diagnosis: unknown }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Ask Fenek' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Sign in' }));
    expect(calls.some((c) => c.cmd === 'launcher_account_open')).toBe(true);
    expect(await screen.findByRole('button', { name: 'Ask Fenek' })).toBeVisible();
    // Busy: the offer stays, with a warning.
    answer = { outcome: 'busy' };
    calls.length = 0;
    fireEvent.click(screen.getByRole('button', { name: 'Ask Fenek' }));
    expect(
      await screen.findByText('Fenek is busy right now. Try again later or send a report.'),
    ).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'crash_ask')).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Ask Fenek' })).toBeEnabled();
    again.unmount();

    // Not for a cause the launcher explains, nor beside a known solution.
    render(
      <CrashHelp
        instance={instance}
        run={{ ...run, diagnosis }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    await act(async () => {
      await Promise.resolve();
    });
    calls.length = 0;
    fireEvent.click(screen.getByRole('button', { name: 'Ask Fenek' }));
    expect(calls.some((c) => c.cmd === 'crash_ask')).toBe(false);
  });

  it('puts the report first for a game crash without mods, and in sight with them until there are enough', async () => {
    mockIPC(() => null);
    const crashed: CrashDiagnosis = {
      ...diagnosis,
      kind: 'game_crash',
      notes: [],
      signature: 'game_crash:x',
    };
    const card = (loader: InstanceSummary['loader'], over: Partial<CrashDiagnosis> = {}) => (
      <CrashHelp
        instance={instanceFixture({ id: 'i-1', loader })}
        run={{ ...run, diagnosis: { ...crashed, ...over } }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />
    );
    const fabric = { kind: 'fabric', version: '0.16.14' } as const;
    const first = render(card(null));
    expect(screen.getByRole('button', { name: 'Send a report to the developers' })).toBeVisible();
    first.unmount();
    // With mods it is the main button, and what only opens a folder is in "Details".
    const modded = render(card(fabric, { actions: ['open_mods'] }));
    expect(actionNames()[0]).toBe('Send a report');
    expect(screen.queryByText(strings.crash.actions.open_mods)).toBeNull();
    modded.unmount();
    // A fix stays the main one, the report in words under it.
    const fixable = render(card(fabric, { actions: ['open_mods', 'repair'] }));
    expect(actionNames().slice(0, 2)).toEqual([strings.crash.actions.repair, 'Send a report']);
    fixable.unmount();
    // A cause the window explains whole does not ask for a report first.
    const plain = render(card(fabric, { kind: 'missing_dependency' }));
    expect(actionNames()[0]).not.toBe('Send a report');
    plain.unmount();
    // Enough reports came and nothing here fixes it: Fenek is the main button.
    mockIPC((cmd) => (cmd === 'crash_solution' ? { enough: true } : null));
    render(card(fabric, { actions: ['open_mods'] }));
    await waitFor(() => {
      expect(actionNames().slice(0, 2)).toEqual(['Ask Fenek', 'Send a report']);
    });
  });

  it('puts the report first for a crash in our own code, with mods too', () => {
    mockIPC(() => null);
    const crashed = {
      ...run,
      diagnosis: {
        ...diagnosis,
        kind: 'ticking_entity' as const,
        notes: [],
        ours: true,
        signature: 'ticking_entity:ours,description=Rendering entity in world',
      },
    };
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1', loader: { kind: 'fabric', version: '0.16.14' } })}
        run={crashed}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    expect(screen.getByRole('button', { name: 'Send a report to the developers' })).toBeVisible();
  });

  it('offers the update when the crash is fixed in it, the fixes waiting in the menu', async () => {
    mockIPC((cmd) => (cmd === 'crash_solution' ? { fixedIn: '1.1.1' } : null));
    const asked = vi.fn();
    const stop = onOpenUpdateAsked(asked);
    const crashed = {
      ...run,
      diagnosis: {
        ...diagnosis,
        kind: 'game_crash' as const,
        notes: [],
        signature: 'game_crash:description=Loading JNA',
      },
    };
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1', loader: null })}
        run={crashed}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    expect(
      await screen.findByText(
        'This is fixed in Fenek 1.1.1. Update the launcher and start the game again.',
      ),
    ).toBeVisible();
    expect(actionNames()[0]).toBe('Update launcher');
    // The report a crash without mods puts first gives way to the update.
    expect(
      screen.queryByRole('button', { name: 'Send a report to the developers' }),
    ).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Update launcher' }));
    expect(asked).toHaveBeenCalledTimes(1);
    stop();
  });

  it('says when Fenek could not take the crash, and keeps the chat', async () => {
    mockIPC((cmd) => (cmd === 'crash_ask' ? { outcome: 'report' } : null));
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={{
          ...run,
          diagnosis: { ...diagnosis, kind: 'game_crash', notes: [], signature: 'game_crash:x' },
        }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Ask Fenek' }));
    expect(
      await screen.findByText(
        'Fenek couldn’t figure out this crash. Send a report and we’ll look into it ourselves.',
      ),
    ).toBeVisible();
    // The chat stays open to the player.
    const shown: string[] = [];
    const stop = onShowChat((room) => shown.push(room));
    fireEvent.click(screen.getByRole('button', { name: 'Ask Fenek' }));
    stop();
    expect(shown).toEqual(['fenek']);
  });

  it('starts the game again on the other backend in one click', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return null;
    });
    const instance = instanceFixture({ id: 'i-1' });
    const plays: string[] = [];
    const failed: CrashDiagnosis = {
      ...diagnosis,
      kind: 'opengl_unsupported',
      details: { api: 'vulkan', backend: 'vulkan' },
      notes: [],
      suspects: [],
      report: null,
      actions: ['switch_graphics', 'open_game_folder'],
      fix: { graphics: 'opengl' },
    };
    render(
      <CrashHelp
        instance={instance}
        run={{ ...run, diagnosis: failed }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
        onPlay={(id) => plays.push(id)}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Start on OpenGL' }));
    expect(await screen.findByText(/now starts on OpenGL/)).toBeVisible();
    const saved = calls
      .filter((c) => c.cmd === 'update_instance_settings')
      .map((c) => (c.args as { request: { payload: unknown } }).request.payload);
    expect(saved).toEqual([
      {
        instanceId: 'i-1',
        maxHeapMib: instance.maxHeapMib,
        resolution: instance.resolution,
        graphics: 'opengl',
      },
    ]);
    expect(plays).toEqual(['i-1']);
    expect(screen.queryByRole('button', { name: 'Start on OpenGL' })).toBeNull();
  });

  it('offers compatibility mode first to a card without OpenGL', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return null;
    });
    const instance = instanceFixture({ id: 'i-1', compat: {} });
    const plays: string[] = [];
    const failed: CrashDiagnosis = {
      ...diagnosis,
      kind: 'opengl_unsupported',
      details: {},
      notes: [],
      suspects: [],
      report: null,
      actions: ['compat_mode', 'open_game_folder'],
      fix: { compat: 'fast' },
    };
    render(
      <CrashHelp
        instance={instance}
        run={{ ...run, diagnosis: failed }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
        onPlay={(id) => plays.push(id)}
      />,
    );
    // The driver first, the mode when there is no newer one.
    whatToDo();
    expect(screen.getByText(/Install the latest driver from your graphics/)).toBeVisible();
    const buttons = actionNames();
    expect(buttons[0]).toBe('Launch in compatibility mode');
    fireEvent.click(screen.getByRole('button', { name: 'Launch in compatibility mode' }));
    expect(await screen.findByText(/Compatibility mode is on/)).toBeVisible();
    const saved = calls
      .filter((c) => c.cmd === 'update_instance_settings')
      .map((c) => (c.args as { request: { payload: unknown } }).request.payload);
    expect(saved).toEqual([
      {
        instanceId: 'i-1',
        maxHeapMib: instance.maxHeapMib,
        resolution: instance.resolution,
        compat: true,
      },
    ]);
    expect(plays).toEqual(['i-1']);
    expect(screen.queryByRole('button', { name: 'Launch in compatibility mode' })).toBeNull();
  });

  it('says LLVMpipe is next, without a button, when Direct3D 12 failed', () => {
    mockIPC(() => null);
    const failed: CrashDiagnosis = {
      ...diagnosis,
      kind: 'graphics_driver',
      details: {},
      notes: [],
      suspects: [],
      report: null,
      actions: ['compat_mode', 'open_game_folder'],
      fix: { compat: 'software', compatRetry: true },
    };
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1', compat: { on: true } })}
        run={{ ...run, diagnosis: failed }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    expect(screen.getByText(/The game couldn’t start with fast rendering,/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Launch in compatibility mode' })).toBeNull();
    expect(screen.queryByText(/Install the latest driver from your graphics/)).toBeNull();
  });

  it('puts in the mod that saves memory, only where the catalog has it', async () => {
    const oom: CrashDiagnosis = {
      ...diagnosis,
      details: { area: 'Java heap space', memory: '1024' },
      notes: [],
      actions: ['save_memory', 'memory_settings'],
      fix: { memoryMod: 'ferritecore' },
    };
    const found: ModsFix = {
      modId: 'ferritecore',
      projectId: 'p1',
      title: 'FerriteCore',
      icon: null,
      versionId: 'v1',
      number: '7.1.3',
      installed: null,
      replaces: null,
    };
    const instance = instanceFixture({ id: 'i-1' });
    const queued: unknown[] = [];
    let answer: ModsFix | null = null;
    let snapshot: AppSnapshot = snapshotFixture({ instances: [instance] });
    mockIPC((cmd, args) => {
      if (cmd === 'get_app_snapshot') return snapshot;
      if (cmd === 'mods_fix') return answer;
      if (cmd === 'mods_enqueue_content') {
        queued.push((args as { request: { payload: unknown } }).request.payload);
        return `job-${String(queued.length)}`;
      }
      return null;
    });
    const show = () =>
      render(
        <CrashHelp
          instance={instance}
          run={{ ...run, diagnosis: oom }}
          onEditSettings={() => undefined}
          onOpenBackups={() => undefined}
          busy={false}
        />,
      );
    const jobIs = async (job: Partial<ContentJobView>) => {
      snapshot = {
        ...snapshot,
        revision: snapshot.revision + 1,
        contentJobs: [
          {
            id: `job-${String(queued.length)}`,
            instanceId: 'i-1',
            kind: 'mods',
            title: 'FerriteCore',
            state: 'running',
            phase: null,
            bytes: 0,
            totalBytes: 0,
            done: 0,
            total: 0,
            failed: 0,
            world: null,
            error: null,
            ...job,
          },
        ],
      };
      await act(async () => {
        appStore.refresh();
        await Promise.resolve();
      });
    };
    const name = 'Use less memory';
    // No version for this game, or the mod is there already: no button.
    for (const none of [null, { ...found, installed: 'mods/ferritecore.jar' }]) {
      answer = none;
      const { unmount } = show();
      await act(async () => {
        await Promise.resolve();
      });
      expect(screen.queryByRole('button', { name })).toBeNull();
      expect(screen.getByRole('button', { name: 'Memory settings' })).toBeVisible();
      unmount();
    }
    answer = found;
    show();
    const button = await screen.findByRole('button', { name });
    whatToDo();
    expect(screen.getByText(/to install FerriteCore/)).toBeVisible();
    // A failed job says why and leaves the button.
    fireEvent.click(button);
    await waitFor(() => {
      expect(queued).toHaveLength(1);
    });
    expect(queued[0]).toEqual({
      instanceId: 'i-1',
      title: 'FerriteCore',
      work: { kind: 'mods', version: 'v1' },
    });
    await jobIs({
      state: 'failed',
      error: { code: 'NETWORK_ERROR', message: 'x', retryable: true, diagnosticId: 'd' },
    });
    await waitFor(() => {
      expect(screen.getByRole('button', { name })).toBeEnabled();
    });
    expect(screen.queryByText(/Added the FerriteCore mod/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name }));
    await waitFor(() => {
      expect(queued).toHaveLength(2);
    });
    await jobIs({ state: 'done' });
    expect(await screen.findByText(/Added the FerriteCore mod/)).toBeVisible();
    expect(screen.queryByRole('button', { name })).toBeNull();
  });

  it('offers the driver of a crash inside it first, then the mode', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return null;
    });
    const failed: CrashDiagnosis = {
      ...diagnosis,
      kind: 'graphics_driver',
      details: { module: 'ig9icd64.dll', vendor: 'intel' },
      notes: [],
      suspects: [],
      report: null,
      actions: ['update_driver', 'compat_mode', 'open_game_folder'],
      fix: { compat: 'fast' },
    };
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1', compat: {} })}
        run={{ ...run, diagnosis: failed }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    whatToDo();
    expect(screen.getByText(/Install the latest driver from your graphics/)).toBeVisible();
    // One button that fixes and Fenek; the other fix is in the quiet line under them.
    expect(actionNames().slice(0, 3)).toEqual([
      'Update the graphics driver',
      'Ask Fenek',
      'Launch in compatibility mode',
    ]);
    fireEvent.click(screen.getByRole('button', { name: 'Update the graphics driver' }));
    expect(await screen.findByText(/A newer driver usually fixes this/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: "Open Intel's site" }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'open_driver_page').map((c) => c.args)).toEqual([
        { crash: 'intel' },
      ]);
    });
  });

  it('says the launcher turned the mode on and starts again, without a button', () => {
    mockIPC(() => null);
    const failed: CrashDiagnosis = {
      ...diagnosis,
      kind: 'opengl_unsupported',
      details: {},
      notes: [],
      suspects: [],
      report: null,
      actions: ['compat_mode', 'open_game_folder'],
      fix: { compat: 'fast', compatRetry: true },
    };
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={{ ...run, diagnosis: failed }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    expect(screen.getByText(/the launcher turned on compatibility mode/)).toBeVisible();
    expect(screen.queryByText(/The game couldn’t start with fast rendering,/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Launch in compatibility mode' })).toBeNull();
  });

  it('names Vulkan too when the game tried it (26.x)', async () => {
    for (const [tag, vulkan] of [
      ['en', 'Vulkan'],
      ['ru', 'Vulkan'],
      ['ar', 'Vulkan'],
    ] as const) {
      setLanguage(tag === 'en' ? 'en' : await loadLanguage(tag));
      const both = crashText({ kind: 'opengl_unsupported', details: { api: 'vulkan' } }).cause;
      expect(both, tag).toContain(vulkan);
      expect(both, tag).not.toMatch(/GLFW/);
      const old = crashText({ kind: 'opengl_unsupported', details: { error: '65542' } }).cause;
      expect(old, tag).not.toContain('Vulkan');
      expect(old, tag).toContain('65542');
    }
    setLanguage('en');
  });

  it('sends memory set in the JVM options to those options', async () => {
    for (const tag of ['en', 'ru', 'ar'] as const) {
      setLanguage(tag === 'en' ? 'en' : await loadLanguage(tag));
      const set = crashText({
        kind: 'out_of_memory',
        details: { options: '-Xms48M -Xmx96M', memory: '96', suggested: '3072' },
      });
      expect(set.cause, tag).toContain('-Xmx96M');
      expect(set.cause, tag).toContain('96');
      expect(set.fix, tag).toContain('-Xms48M -Xmx96M');
      expect(set.fix, tag).toContain('3072');
      const slider = crashText({
        kind: 'out_of_memory',
        details: { memory: '2048', suggested: '4096' },
      });
      expect(slider.fix, tag).not.toContain('JVM');
      const heap = crashText({ kind: 'heap_unavailable', details: { options: '-Xms4G -Xmx1G' } });
      expect(heap.cause, tag).toContain('-Xms4G -Xmx1G');
      expect(heap.fix, tag).toContain('-Xms4G -Xmx1G');
    }
    setLanguage('en');
  });

  it('explains a desktop Linux native library in a mod on Android', async () => {
    for (const [tag, expected] of [
      ['en', 'not compatible with Android'],
      ['ru', 'несовместим с Android'],
    ] as const) {
      setLanguage(tag === 'en' ? 'en' : await loadLanguage(tag));
      const text = crashText({
        kind: 'mod_failed_to_load',
        details: {
          area: 'android_native',
          modId: 'sable',
          module: 'sable_rapier_aarch64_linux.so',
          library: 'libm.so.6',
        },
      });
      expect(text.title.toLowerCase(), tag).toContain(
        tag === 'en' ? 'android' : expected.toLowerCase(),
      );
      expect(text.cause, tag).toContain('sable');
      expect(text.cause, tag).toContain('sable_rapier_aarch64_linux.so');
      expect(text.cause, tag).toContain('libm.so.6');
      expect(text.fix, tag).not.toMatch(/\{|\bnone\b/);
    }
    setLanguage('en');
  });

  it('explains Android 16 KB alignment, macOS architecture, and platform native mod errors', async () => {
    for (const tag of ['en', 'ru'] as const) {
      setLanguage(tag === 'en' ? 'en' : await loadLanguage(tag));
      const align = crashText({
        kind: 'mod_failed_to_load',
        details: { area: 'android_align', modId: 'physics', module: 'libphysx.so' },
      });
      expect(align.cause, tag).toContain('physics');
      expect(align.cause, tag).toContain('libphysx.so');
      expect(align.fix, tag).not.toMatch(/\{|\bnone\b/);

      const mac = crashText({
        kind: 'mod_failed_to_load',
        details: {
          area: 'macos_arch',
          modId: 'physx',
          module: 'libphysx_osx.dylib',
          have: 'x86_64',
          need: 'arm64',
        },
      });
      expect(mac.cause, tag).toContain('physx');
      expect(mac.cause, tag).toContain('x86_64');
      expect(mac.cause, tag).toContain('arm64');
      expect(mac.fix, tag).not.toMatch(/\{|\bnone\b/);

      const win = crashText({
        kind: 'mod_failed_to_load',
        details: { area: 'platform_native', modId: 'voicechat', module: 'opus_win.dll' },
      });
      expect(win.cause, tag).toContain('voicechat');
      expect(win.cause, tag).toContain('opus_win.dll');
      expect(win.fix, tag).not.toMatch(/\{|\bnone\b/);

      // A Mac's old game whose window did not open: its own words, not the native crash's.
      const window = crashText({
        kind: 'native_crash',
        details: { area: 'macos_window', module: 'CoreFoundation', signal: 'SIGSEGV' },
      });
      const native = crashText({
        kind: 'native_crash',
        details: { module: 'CoreFoundation', signal: 'SIGSEGV' },
      });
      expect(window.title, tag).not.toBe(native.title);

      // LabyMod stopped by the launcher's guard: why, not that files are incomplete.
      const guard = crashText({ kind: 'broken_installation', details: { area: 'labymod_guard' } });
      expect(guard.title, tag).toContain('LabyMod');
      expect(window.fix, tag).not.toMatch(/\{|\bnone\b/);
    }
    setLanguage('en');
  });

  it('has a sentence for every cause in every language, with or without details', async () => {
    for (const tag of ['en', 'ru', 'ar']) {
      setLanguage(tag === 'en' ? 'en' : await loadLanguage(tag));
      for (const kind of kinds) {
        // Without details nothing breaks; with them, every value is used.
        for (const [details, unused] of [
          [{}, /crash\.kinds|\{/],
          [full, /\bnone\b|crash\.kinds|\{/],
        ] as const) {
          const text = crashText({ kind, details });
          for (const part of [text.title, text.cause, text.fix]) {
            expect(part, `${tag} ${kind}`).not.toMatch(unused);
            expect(part.length).toBeGreaterThan(5);
          }
        }
      }
    }
  });

  // Every cause as the player sees it on the card, with "What to do" open.
  it.each<[string, CrashKind, Record<string, string>]>([
    ...kinds.map((kind): [string, CrashKind, Record<string, string>] => [kind, kind, full]),
    ['a library for desktop Linux', 'mod_failed_to_load', { ...full, area: 'android_native' }],
    ['a library not aligned', 'mod_failed_to_load', { ...full, area: 'android_align' }],
    [
      'a library for the other Mac',
      'mod_failed_to_load',
      { ...full, area: 'macos_arch', have: 'x86_64', need: 'arm64' },
    ],
    ['a library for another system', 'mod_failed_to_load', { ...full, area: 'platform_native' }],
    ['the loader’s list of mods', 'game_crash', { ...full, area: 'loader_mod_list' }],
    ['a Mac’s window', 'native_crash', { ...full, area: 'macos_window' }],
    ['LabyMod stopped', 'broken_installation', { area: 'labymod_guard' }],
    ['the sandbox', 'sandbox_denied', full],
  ])('says on the card what happened and what to do: %s', async (_, kind, details) => {
    mockIPC(() => null);
    const crash: CrashDiagnosis = {
      ...diagnosis,
      kind,
      details,
      notes: [],
      suspects: [],
      actions: ['open_config', 'open_game_folder', 'java_settings', 'loader_settings', 'backups'],
    };
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1' })}
        run={{ ...run, signal: 11, diagnosis: crash }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        busy={false}
      />,
    );
    const text = crashText(crash);
    const card = await screen.findByRole('region', { name: 'Why the game stopped' });
    expect(card).toHaveTextContent(text.cause.replace(/\s+/g, ' ').trim());
    whatToDo();
    expect(screen.getByRole('tooltip')).toHaveTextContent(text.fix.replace(/\s+/g, ' ').trim());
    fireEvent.click(screen.getByRole('button', { name: 'Details' }));
    expect(card).toHaveTextContent('Signal 11');
    expect(card.textContent).not.toMatch(/\{|undefined|\bnone\b/);
  });

  // Each fix: what its button says, what is said once it is done, and a failure of it.
  it.each<[string, CrashAction, CrashDiagnosis['fix'], Partial<InstanceSummary>, string | null]>([
    ['repair', 'repair', undefined, {}, 'Repair'],
    ['less memory', 'raise_memory', { memoryMib: 6144 }, {}, null],
    ['the right Java', 'install_java', { javaMajor: 21 }, {}, null],
    ['the other graphics', 'switch_graphics', { graphics: 'opengl' }, {}, null],
    ['the folder of data', 'move_data', undefined, {}, null],
    ['a mod off', 'disable_mod', { disable: 'create.jar' }, {}, null],
    [
      'no sandbox',
      'without_sandbox',
      undefined,
      { sandbox: { on: true, offline: false, support: 'full' } },
      null,
    ],
  ])('does the fix and says so, or why it could not: %s', async (_, action, fix, own) => {
    let refuse = true;
    mockIPC((cmd) => {
      const quiet = /^(mods_fix|crash_|bisect_|content_|undo_|stats_|restore_)/.test(cmd);
      if (!quiet && refuse) throw new Error('The disk is read-only.');
      return null;
    });
    const crash: CrashDiagnosis = {
      ...diagnosis,
      kind: 'missing_dependency',
      notes: [],
      actions: [action],
      ...(fix === undefined ? {} : { fix }),
    };
    render(
      <CrashHelp
        instance={instanceFixture({ id: 'i-1', ...own })}
        run={{ ...run, diagnosis: crash }}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        onPlay={() => undefined}
        busy={false}
      />,
    );
    const [first] = screen.getAllByRole('button').filter((b) => !b.hasAttribute('aria-label'));
    if (first === undefined) throw new Error('no button');
    fireEvent.click(first);
    expect(await screen.findByText(/read-only/)).toBeVisible();
    refuse = false;
    await waitFor(() => {
      expect(first).toBeEnabled();
    });
    fireEvent.click(first);
    await waitFor(() => {
      expect(screen.queryByText(/read-only/)).toBeNull();
    });
  });
});
