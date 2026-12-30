import { fireEvent, render as draw, screen, waitFor } from '@testing-library/react';
import { openRows } from '../../test/rows';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { GamepadRecord } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { GamepadCard } from './GamepadCard';
import { gamepadBlocked, launchAsked, noteLaunchAsked, padName } from './gamepad';

/** Renders and opens the option rows, as a player presses them to read. */
function render(...args: Parameters<typeof draw>): ReturnType<typeof draw> {
  const view = draw(...args);
  openRows();
  return view;
}

const fabric = { kind: 'fabric' as const, version: '0.16.9' };

const record: GamepadRecord = {
  since: '2026-11-09T04:00:00Z',
  part: 'controlify',
  mods: [
    { path: 'mods/controlify.jar', title: 'Controlify', number: '3.0.1+lts' },
    { path: 'mods/yacl.jar', title: 'YetAnotherConfigLib', number: '3.6.6' },
  ],
  loaderAdded: true,
};

function pads(list: (Partial<Gamepad> | null)[]) {
  Object.defineProperty(navigator, 'getGamepads', {
    configurable: true,
    value: () => list,
  });
}

describe('GamepadCard', () => {
  afterEach(() => {
    Reflect.deleteProperty(navigator, 'getGamepads');
  });

  it('turns on with the switch where a loader is there', async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      return instanceFixture({ id: 'i-1', loader: fabric, gamepad: record });
    });
    render(<GamepadCard instance={instanceFixture({ id: 'i-1', loader: fabric })} />);
    fireEvent.click(screen.getByRole('switch', { name: 'Gamepad controls' }));
    await waitFor(() => {
      expect(calls.some(([cmd]) => cmd === 'gamepad_on')).toBe(true);
    });
    const [, args] = calls.find(([cmd]) => cmd === 'gamepad_on') ?? [];
    expect(args).toMatchObject({ request: { payload: { instanceId: 'i-1' } } });
  });

  it('asks before adding Fabric to a vanilla installation', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return instanceFixture({ id: 'i-1', loader: fabric, gamepad: record });
    });
    render(<GamepadCard instance={instanceFixture({ id: 'i-1', loader: null })} />);
    expect(screen.getByText(/Fabric will be added/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('switch', { name: 'Gamepad controls' }));
    expect(screen.getByRole('alertdialog')).toHaveTextContent(
      'Your worlds and settings will be kept',
    );
    expect(calls).not.toContain('gamepad_on');
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('alertdialog')).toBeNull();
    fireEvent.click(screen.getByRole('switch', { name: 'Gamepad controls' }));
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => {
      expect(calls).toContain('gamepad_on');
    });
  });

  it('shows what it added and turns off', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return instanceFixture({ id: 'i-1', loader: null, gamepad: null });
    });
    render(
      <GamepadCard instance={instanceFixture({ id: 'i-1', loader: fabric, gamepad: record })} />,
    );
    expect(screen.getByRole('switch', { name: 'Gamepad controls' })).toBeChecked();
    expect(
      screen.getByText('Added: Controlify 3.0.1+lts, YetAnotherConfigLib 3.6.6'),
    ).toBeInTheDocument();
    expect(screen.getByText(/Fabric was added for it/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('switch', { name: 'Gamepad controls' }));
    await waitFor(() => {
      expect(calls).toContain('gamepad_off');
    });
  });

  it('cannot be turned on where no mod fits', () => {
    render(
      <GamepadCard instance={instanceFixture({ id: 'i-1', versionId: '1.8.9', loader: null })} />,
    );
    expect(screen.getByRole('switch', { name: 'Gamepad controls' })).toBeDisabled();
    expect(screen.getByText('There’s no gamepad mod for this version.')).toBeInTheDocument();
  });

  it('names a connected gamepad', () => {
    pads([
      null,
      {
        id: 'Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e Product: 0b13)',
        connected: true,
      },
    ]);
    render(<GamepadCard instance={instanceFixture({ id: 'i-1', loader: fabric })} />);
    expect(screen.getByRole('status')).toHaveTextContent(
      'Connected: \u2068Xbox Wireless Controller\u2069',
    );
  });
});

describe('gamepad helpers', () => {
  it('keeps the name people know and drops junk', () => {
    expect(padName('045e-0b13-Xbox Wireless Controller')).toBe('Xbox Wireless Controller');
    expect(padName('DualSense Wireless Controller (STANDARD GAMEPAD)')).toBe(
      'DualSense Wireless Controller',
    );
    expect(padName('(odd)')).toBe('(odd)');
    expect(padName('Pad‮\u0000evil')).toBe('Padevil');
    expect(Array.from(padName('x'.repeat(500)))).toHaveLength(64);
  });

  it('knows where no controller mod exists', () => {
    const at = (versionId: string, kind: 'fabric' | 'forge' | 'neoforge' | 'optifine' | null) =>
      gamepadBlocked({ versionId, loader: kind === null ? null : { kind, version: '1' } });
    expect(at('1.21.4', null)).toBeNull();
    expect(at('1.18', 'fabric')).toBeNull();
    expect(at('1.17.1', 'fabric')).toBe('no_mod');
    expect(at('1.12.2', 'forge')).toBeNull();
    expect(at('1.8.9', 'forge')).toBe('no_mod');
    expect(at('26.1', null)).toBeNull();
    expect(at('25w14a', null)).toBeNull();
    expect(at('1.21.1', 'neoforge')).toBeNull();
    expect(at('1.21.1', 'optifine')).toBe('optifine');
  });

  it('offers no mod on a phone where it would stop the game', () => {
    const forge = { versionId: '1.12.2', loader: { kind: 'forge' as const, version: '1' } };
    expect(gamepadBlocked({ ...forge, gamepadNone: true })).toBe('no_mod');
    expect(gamepadBlocked(forge)).toBeNull();
  });

  it('remembers the launch question per installation', () => {
    window.localStorage.removeItem('gamepad.asked');
    expect(launchAsked('i-1')).toBe(false);
    noteLaunchAsked('i-1');
    expect(launchAsked('i-1')).toBe(true);
    expect(launchAsked('i-2')).toBe(false);
    window.localStorage.setItem('gamepad.asked', '{junk');
    expect(launchAsked('i-1')).toBe(false);
  });
});
