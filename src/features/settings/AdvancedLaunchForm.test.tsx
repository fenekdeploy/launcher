import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { readFileSync } from 'node:fs';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { AdvancedLaunchOptions, AdvancedLaunchView } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { AdvancedLaunchForm } from './AdvancedLaunchForm';
import { BLOCKED, blockedName, nameProblem } from './advancedLaunch';

const instance = instanceFixture({ health: 'ready', displayName: 'Survival' });

const none: AdvancedLaunchOptions = {
  priority: 'normal',
  gamemode: false,
  discreteGpu: false,
  env: [],
  preLaunch: '',
  postExit: '',
  wrapper: '',
};

function backend(
  options: Partial<AdvancedLaunchOptions> = {},
  offered: Partial<AdvancedLaunchView['offered']> = {},
  unconfirmed: AdvancedLaunchView['unconfirmed'] = [],
) {
  const calls: { cmd: string; args: unknown }[] = [];
  const all = {
    priority: false,
    gamemode: true,
    discreteGpu: false,
    wrapper: true,
    ...offered,
  };
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'advanced_launch') {
      return { options: { ...none, ...options }, unconfirmed, offered: all };
    }
    if (cmd === 'set_advanced_launch') {
      const payload = (args as { request: { payload: { options: AdvancedLaunchOptions } } }).request
        .payload;
      // As the core: a new command waits for the launcher's own dialog.
      return {
        options: payload.options,
        unconfirmed: payload.options.preLaunch === '' ? [] : ['preLaunch'],
        offered: all,
      };
    }
    if (cmd === 'confirm_advanced_launch') {
      return { options: { ...none, ...options }, unconfirmed: [], offered: all };
    }
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return null;
  });
  return calls;
}

const saved = (calls: { cmd: string; args: unknown }[]) =>
  calls.filter((c) => c.cmd === 'set_advanced_launch').at(-1)?.args;

describe('AdvancedLaunchForm', () => {
  it('stays folded behind Show while nothing is set', async () => {
    backend();
    render(<AdvancedLaunchForm instance={instance} />);
    const show = await screen.findByRole('button', { name: 'Show' });
    expect(screen.queryByLabelText('Before launch')).toBeNull();
    fireEvent.click(show);
    expect(screen.getByLabelText('Before launch')).toBeVisible();
    expect(screen.getByLabelText('Launch the game through')).toBeVisible();
    expect(screen.getByRole('checkbox', { name: 'Performance mode (GameMode)' })).toBeVisible();
    expect(screen.queryByRole('combobox', { name: 'Game priority' })).toBeNull();
  });

  it('marks a refused variable and keeps it from being saved', async () => {
    const calls = backend({ env: [{ name: 'A', value: '1' }] });
    render(<AdvancedLaunchForm instance={instance} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Add' }));
    const names = screen.getAllByRole('textbox', { name: 'Variable name' });
    const second = names[1];
    if (second === undefined) throw new Error('no second row');
    fireEvent.change(second, { target: { value: 'LD_PRELOAD' } });
    expect(screen.getByRole('alert')).toHaveTextContent(
      'You can’t set LD_PRELOAD: it replaces the game’s code.',
    );
    expect(screen.getByRole('button', { name: 'Save launch options' })).toBeDisabled();
    fireEvent.change(second, { target: { value: 'MESA_GL_VERSION_OVERRIDE' } });
    fireEvent.change(screen.getByRole('textbox', { name: 'Value of MESA_GL_VERSION_OVERRIDE' }), {
      target: { value: '4.6' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save launch options' }));
    await waitFor(() => {
      expect(saved(calls)).toMatchObject({
        request: {
          payload: {
            options: {
              env: [
                { name: 'A', value: '1' },
                { name: 'MESA_GL_VERSION_OVERRIDE', value: '4.6' },
              ],
            },
          },
        },
      });
    });
  });

  it('sends no yes with the save and lets the core ask in its own dialog', async () => {
    const calls = backend({ env: [{ name: 'A', value: '1' }] });
    render(<AdvancedLaunchForm instance={instance} />);
    fireEvent.change(await screen.findByLabelText('Before launch'), {
      target: { value: '  /home/me/bin/sync-worlds pull ' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save launch options' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'confirm_advanced_launch')).toBe(true);
    });
    const sent = saved(calls) as { request: { payload: Record<string, unknown> } };
    expect(sent.request.payload).toEqual({
      instanceId: instance.id,
      options: {
        ...none,
        env: [{ name: 'A', value: '1' }],
        preLaunch: '/home/me/bin/sync-worlds pull',
      },
    });
    expect(calls.find((c) => c.cmd === 'confirm_advanced_launch')?.args).toEqual({
      instanceId: instance.id,
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('shows what still waits and asks the core again on «Confirm…»', async () => {
    const calls = backend(
      { postExit: '/opt/backup.sh', env: [{ name: 'DXVK_HUD', value: '1' }] },
      {},
      ['postExit', 'env'],
    );
    render(<AdvancedLaunchForm instance={instance} />);
    expect(
      await screen.findByText(
        'These won’t take effect until you confirm them in the launcher window:',
      ),
    ).toBeVisible();
    expect(screen.getAllByText('/opt/backup.sh').length).toBeGreaterThan(0);
    expect(screen.getByText('DXVK_HUD=1')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Confirm…' }));
    await waitFor(() => {
      expect(screen.queryByText('DXVK_HUD=1')).toBeNull();
    });
    expect(calls.filter((c) => c.cmd === 'confirm_advanced_launch')).toHaveLength(1);
    expect(calls.some((c) => c.cmd === 'set_advanced_launch')).toBe(false);
  });

  it('offers the priority on Windows only', async () => {
    backend({ priority: 'aboveNormal' }, { priority: true, gamemode: false, wrapper: false });
    render(<AdvancedLaunchForm instance={instance} />);
    expect(await screen.findByRole('combobox', { name: 'Game priority' })).toHaveValue(
      'aboveNormal',
    );
    expect(screen.queryByLabelText('Launch the game through')).toBeNull();
    expect(screen.queryByRole('checkbox', { name: 'Performance mode (GameMode)' })).toBeNull();
  });
});

describe('advanced launch names', () => {
  it('mirrors the core list', () => {
    const core = readFileSync('src-tauri/src/launch/advanced.rs', 'utf8');
    const start = core.indexOf('pub const BLOCKED');
    const list = core.slice(start, core.indexOf('];', start));
    expect([...list.matchAll(/"([^"]+)"/g)].map((m) => m[1])).toEqual(BLOCKED);
  });

  it('refuses what the core refuses', () => {
    for (const name of [
      'LD_PRELOAD',
      'ld_audit',
      'DYLD_X',
      'Path',
      'BASH_ENV',
      'INST_NAME',
      'VK_LAYER_PATH',
      'NODE_OPTIONS',
    ]) {
      expect(blockedName(name)).toBe(true);
    }
    for (const name of ['MESA_GL_VERSION_OVERRIDE', '__GL_THREADED_OPTIMIZATIONS', 'PATHS']) {
      expect(blockedName(name)).toBe(false);
    }
    expect(nameProblem('1A', [])).not.toBeNull();
    expect(nameProblem('A=B', [])).not.toBeNull();
    expect(nameProblem('a', ['A'])).toBe('a is set twice.');
    expect(nameProblem('', [])).toBeNull();
  });
});
