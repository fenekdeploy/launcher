import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  LoaderVersion,
  RtxFit,
  RtxOffer,
  RtxRecord,
  RtxVersion,
} from '../../../lib/contracts';
import { formatBytes } from '../../../lib/format';
import { strings } from '../../../lib/strings';
import { instanceFixture } from '../../../test/fixtures';
import { RtxCard } from './RtxCard';
import { RtxEntry, RtxSetup } from './RtxSetup';
import { atLeast, forgetRtxOffer, pickLoader } from './useRtxOffer';

const t = strings.rtx;
const GIB = 1024 ** 3;

const MIB = 1024 ** 2;

function release(version: string, overrides: Partial<RtxVersion> = {}): RtxVersion {
  return {
    version,
    game: '1.21.1',
    fabricLoader: '0.16.5',
    downloadBytes: GIB,
    downloaded: false,
    materialsBytes: 20 * MIB,
    worldBytes: 200 * MIB,
    ...overrides,
  };
}

function offer(fit: RtxFit, overrides: Partial<RtxOffer> = {}): RtxOffer {
  const card = fit === 'ready' || fit === 'old_driver';
  return {
    card: {
      fit,
      card: card ? 'NVIDIA GeForce RTX 4070' : null,
      driver: fit === 'ready' ? '621.10' : fit === 'old_driver' ? '591.44' : null,
      needs: card ? '616.92' : null,
    },
    versions: [release('0.1.1'), release('0.1.0')],
    freeBytes: 200 * GIB,
    ...overrides,
  };
}

const record = (overrides: Partial<RtxRecord> = {}): RtxRecord => ({
  version: '0.1.1',
  jarSha256: 'a'.repeat(64),
  reports: false,
  materials: true,
  world: true,
  ...overrides,
});

const loaders: LoaderVersion[] = [
  { id: '0.17.0-beta.1', label: '0.17.0-beta.1', stable: false, recommended: false },
  { id: '0.16.14', label: '0.16.14', stable: true, recommended: true },
  { id: '0.16.4', label: '0.16.4', stable: true, recommended: false },
];

type Call = { cmd: string; args: Record<string, unknown> };

function setup(answer: RtxOffer, opts: { setUp?: () => unknown } = {}) {
  forgetRtxOffer();
  const calls: Call[] = [];
  const created = instanceFixture({ id: '11111111-2222-4333-8444-555555555555' });
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: args as Record<string, unknown> });
    switch (cmd) {
      case 'rtx_check':
        return answer;
      case 'list_loader_versions':
        return loaders;
      case 'create_instance':
        return created;
      case 'rtx_set_up':
        return (
          opts.setUp?.() ?? {
            ...created,
            rtx: record(),
          }
        );
      case 'rtx_reports':
        return created;
      default:
        return null;
    }
  });
  const onDone = vi.fn();
  render(<RtxSetup physicalMib={32 * 1024} onDone={onDone} />);
  return { calls, onDone };
}

const named = (cmd: string, calls: Call[]) => calls.filter((c) => c.cmd === cmd);
const payload = (call: Call | undefined) =>
  (call?.args.request as { payload: Record<string, unknown> } | undefined)?.payload;

describe('RTX Remix page', () => {
  afterEach(cleanup);

  it('makes the installation, sets it up for RTX Remix and starts its install', async () => {
    const { calls, onDone } = setup(offer('ready'));
    const create = await screen.findByRole('button', { name: t.create });
    expect(screen.getByText('NVIDIA GeForce RTX 4070')).toBeTruthy();
    fireEvent.click(create);
    await waitFor(() => {
      expect(onDone).toHaveBeenCalled();
    });
    const made = payload(named('create_instance', calls)[0]);
    expect(made).toMatchObject({
      displayName: t.name,
      versionId: '1.21.1',
      loader: { kind: 'fabric', version: '0.16.14' },
    });
    // The newest version, with NVIDIA's pack and world.
    expect(payload(named('rtx_set_up', calls)[0])).toEqual({
      instanceId: '11111111-2222-4333-8444-555555555555',
      version: '0.1.1',
      materials: true,
      world: true,
    });
    // Reports stay off: nothing is asked of the core about them.
    expect(named('rtx_reports', calls)).toHaveLength(0);
    expect(named('install_instance', calls)).toHaveLength(1);
    const order = calls.map((c) => c.cmd).filter((c) => c !== 'set_instance_icon');
    expect(order.indexOf('rtx_set_up')).toBeLessThan(order.indexOf('install_instance'));
  });

  it('takes the version, the pack and the world the player chose', async () => {
    const { calls, onDone } = setup(offer('ready'));
    // 1 GiB for the mod, 20 MiB for the pack, 200 MiB for the world.
    expect(
      await screen.findByText(t.download({ size: formatBytes(GIB + 220 * MIB) })),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole('radio', { name: '0.1.0' }));
    fireEvent.click(screen.getByRole('checkbox', { name: t.world }));
    expect(screen.getByText(t.download({ size: formatBytes(GIB + 20 * MIB) }))).toBeTruthy();
    expect(screen.getByText('Minecraft 1.21.1 · RTX Remix 0.1.0')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: t.create }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalled();
    });
    expect(payload(named('rtx_set_up', calls)[0])).toMatchObject({
      version: '0.1.0',
      materials: true,
      world: false,
    });
  });

  it('holds back what a version does not have', async () => {
    setup(
      offer('ready', { versions: [release('0.1.0', { materialsBytes: null, worldBytes: null })] }),
    );
    const pack = await screen.findByRole<HTMLInputElement>('checkbox', { name: t.materials });
    expect(pack.disabled && !pack.checked).toBe(true);
    expect(screen.getAllByText(t.notInVersion)).toHaveLength(2);
    // One version: nothing to choose.
    expect(screen.queryByRole('radiogroup', { name: t.version })).toBeNull();
  });

  it("passes the player's yes to NVIDIA's reports", async () => {
    const { calls, onDone } = setup(offer('ready'));
    fireEvent.click(await screen.findByRole('switch', { name: t.reports }));
    fireEvent.click(screen.getByRole('button', { name: t.create }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalled();
    });
    expect(payload(named('rtx_reports', calls)[0])).toMatchObject({ reports: true });
  });

  it('does not make a second installation when a retry follows a failed set-up', async () => {
    let fail = true;
    const { calls, onDone } = setup(offer('ready'), {
      setUp: () => {
        if (fail) {
          fail = false;
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
          throw { code: 'SERVICE_UNAVAILABLE', message: 'Not now.', retryable: true };
        }
        return undefined;
      },
    });
    fireEvent.click(await screen.findByRole('button', { name: t.create }));
    await screen.findByText('Not now.');
    fireEvent.click(screen.getByRole('button', { name: t.create }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalled();
    });
    expect(named('create_instance', calls)).toHaveLength(1);
    expect(named('rtx_set_up', calls)).toHaveLength(2);
  });

  it('asks for a newer driver and makes nothing', async () => {
    const { calls } = setup(offer('old_driver'));
    expect(await screen.findByText(t.driverOld)).toBeTruthy();
    expect(screen.getByText(t.noteDriver)).toBeTruthy();
    const create = screen.getByRole('button', { name: t.create });
    expect((create as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(create);
    expect(named('create_instance', calls)).toHaveLength(0);
  });

  it('says so on a computer without a fitting card, with no reports switch', async () => {
    setup(offer('no_card'));
    expect(await screen.findByText(t.noCard)).toBeTruthy();
    expect(screen.getByText(t.cardNeed)).toBeTruthy();
    expect(screen.getByText(t.noteCard)).toBeTruthy();
    expect(screen.queryByRole('switch')).toBeNull();
  });

  it('holds the button while the disk is short of room', async () => {
    setup(offer('ready', { freeBytes: 2 * GIB }));
    expect(await screen.findByText(t.noteDisk)).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>('button', { name: t.create }).disabled).toBe(true);
  });

  it('shows the entry on Windows only', async () => {
    forgetRtxOffer();
    mockIPC(() => offer('not_windows'));
    const { container } = render(<RtxEntry onOpen={() => undefined} />);
    await waitFor(() => {
      expect(container.textContent).toBe('');
    });
    cleanup();
    forgetRtxOffer();
    mockIPC(() => offer('no_card'));
    const onOpen = vi.fn();
    render(<RtxEntry onOpen={onOpen} />);
    fireEvent.click(await screen.findByRole('button', { name: t.entryOpen }));
    expect(onOpen).toHaveBeenCalled();
  });
});

describe('RTX Remix card', () => {
  afterEach(cleanup);

  it("turns NVIDIA's reports on and off for the installation", async () => {
    forgetRtxOffer();
    const calls: Call[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args: args as Record<string, unknown> });
      return cmd === 'rtx_check' ? offer('ready') : instanceFixture();
    });
    const kept = record();
    render(<RtxCard instance={instanceFixture({ id: 'i-1', rtx: kept })} record={kept} />);
    expect(screen.getByText(t.menuKey)).toBeTruthy();
    fireEvent.click(screen.getByRole('switch', { name: t.reports }));
    await waitFor(() => {
      expect(named('rtx_reports', calls)).toHaveLength(1);
    });
    expect(payload(named('rtx_reports', calls)[0])).toEqual({ instanceId: 'i-1', reports: true });
  });
});

describe('RTX Remix card choices', () => {
  afterEach(cleanup);

  it('moves to another version and installs what it needs', async () => {
    forgetRtxOffer();
    const calls: Call[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args: args as Record<string, unknown> });
      return cmd === 'rtx_check' ? offer('ready') : instanceFixture();
    });
    const kept = record({ world: false });
    render(<RtxCard instance={instanceFixture({ id: 'i-1', rtx: kept })} record={kept} />);
    fireEvent.click(await screen.findByRole('radio', { name: '0.1.0' }));
    await waitFor(() => {
      expect(named('install_instance', calls)).toHaveLength(1);
    });
    expect(payload(named('rtx_switch', calls)[0])).toEqual({
      instanceId: 'i-1',
      version: '0.1.0',
      materials: true,
      world: false,
    });
    const order = calls.map((c) => c.cmd);
    expect(order.indexOf('rtx_switch')).toBeLessThan(order.indexOf('install_instance'));
  });

  it('offers a newer release that reached the launcher and moves to it', async () => {
    forgetRtxOffer();
    const calls: Call[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args: args as Record<string, unknown> });
      return cmd === 'rtx_check'
        ? offer('ready', { versions: [release('0.2.0'), release('0.1.1'), release('0.1.0')] })
        : instanceFixture();
    });
    const kept = record({ world: false });
    render(<RtxCard instance={instanceFixture({ id: 'i-1', rtx: kept })} record={kept} />);
    expect(await screen.findByText(t.updateOut({ version: '0.2.0' }))).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: t.update }));
    await waitFor(() => {
      expect(named('install_instance', calls)).toHaveLength(1);
    });
    expect(payload(named('rtx_switch', calls)[0])).toEqual({
      instanceId: 'i-1',
      version: '0.2.0',
      materials: true,
      world: false,
    });
  });

  it('says nothing of a release when the newest is in use', async () => {
    forgetRtxOffer();
    mockIPC((cmd) => (cmd === 'rtx_check' ? offer('ready') : instanceFixture()));
    const kept = record();
    render(<RtxCard instance={instanceFixture({ id: 'i-1', rtx: kept })} record={kept} />);
    await screen.findByRole('radio', { name: '0.1.0' });
    expect(screen.queryByRole('button', { name: t.update })).toBeNull();
  });

  it('turns the pack off and keeps the version', async () => {
    forgetRtxOffer();
    const calls: Call[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args: args as Record<string, unknown> });
      return cmd === 'rtx_check' ? offer('ready') : instanceFixture();
    });
    const kept = record();
    render(<RtxCard instance={instanceFixture({ id: 'i-1', rtx: kept })} record={kept} />);
    fireEvent.click(await screen.findByRole('switch', { name: t.materials }));
    await waitFor(() => {
      expect(named('rtx_switch', calls)).toHaveLength(1);
    });
    expect(payload(named('rtx_switch', calls)[0])).toMatchObject({
      version: '0.1.1',
      materials: false,
      world: true,
    });
  });
});

describe('Fabric Loader choice', () => {
  it('takes the recommended stable loader when it is new enough', () => {
    expect(pickLoader(loaders, '0.16.5')).toBe('0.16.14');
    expect(pickLoader(loaders, '0.16.20')).toBeNull();
    expect(
      pickLoader(
        [
          { id: '0.16.9', label: '', stable: true, recommended: false },
          { id: '0.16.3', label: '', stable: true, recommended: true },
        ],
        '0.16.5',
      ),
    ).toBe('0.16.9');
  });

  it('compares versions part by part', () => {
    expect(atLeast('0.16.10', '0.16.5')).toBe(true);
    expect(atLeast('0.16.5', '0.16.5')).toBe(true);
    expect(atLeast('0.16', '0.16.5')).toBe(false);
    expect(atLeast('1.0.0', '0.16.5')).toBe(true);
  });
});
