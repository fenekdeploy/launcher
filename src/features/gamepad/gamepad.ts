import { useEffect, useState } from 'react';
import type { InstanceSummary } from '../../lib/contracts';

/** The longest gamepad name shown. */
const MAX_NAME = 64;

/**
 * A gamepad's name as people know it: the browser's id without the vendor and product
 * numbers (`Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e Product: 0b13)`,
 * `045e-0b13-Xbox Wireless Controller`). It stays on this computer.
 */
export function padName(id: string): string {
  const cut = id
    .replace(/\s*\(.*$/s, '')
    .replace(/^[0-9a-f]{1,4}-[0-9a-f]{1,4}-/i, '')
    // Control and direction characters from a device never reach the page.
    .replace(/[\p{Cc}\p{Cf}]/gu, '')
    .trim();
  const name = cut === '' ? id.replace(/[\p{Cc}\p{Cf}]/gu, '').trim() : cut;
  return Array.from(name).slice(0, MAX_NAME).join('');
}

/** The first connected gamepad's name, or null. Browsers show a gamepad only after a
 * button on it was pressed while the window was open. */
export function connectedPad(): string | null {
  if (typeof navigator === 'undefined' || typeof navigator.getGamepads !== 'function') {
    return null;
  }
  let pads: (Gamepad | null)[];
  try {
    pads = navigator.getGamepads();
  } catch {
    return null;
  }
  for (const pad of pads) {
    if (pad?.connected === true) {
      const name = padName(pad.id);
      if (name !== '') return name;
    }
  }
  return null;
}

/** The connected gamepad's name while there is one: the window's own Gamepad
 * API, no library. */
export function useGamepad(): string | null {
  const [name, setName] = useState<string | null>(connectedPad);
  useEffect(() => {
    const update = () => {
      setName(connectedPad());
    };
    window.addEventListener('gamepadconnected', update);
    window.addEventListener('gamepaddisconnected', update);
    update();
    return () => {
      window.removeEventListener('gamepadconnected', update);
      window.removeEventListener('gamepaddisconnected', update);
    };
  }, []);
  return name;
}

/** `1.20.4` → [1, 20, 4]; null for a snapshot or anything else. */
function release(version: string): number[] | null {
  if (!/^\d+(\.\d+){1,2}$/.test(version)) return null;
  return version.split('.').map(Number);
}

function atLeast(version: string, floor: number[]): boolean {
  const numbers = release(version);
  // A snapshot or another name: the catalog decides.
  if (numbers === null) return true;
  for (const [i, want] of floor.entries()) {
    const have = numbers[i] ?? 0;
    if (have !== want) return have > want;
  }
  return true;
}

/** Why the switch cannot be turned on, as far as the launcher knows before asking the
 * catalog: `optifine` (OptiFine alone) or `no_mod` (no controller mod has this version:
 * 1.7.10–1.11, Forge before 1.12.2, Fabric before 1.18; on a phone also the games where it
 * would stop the game, as the core knows them). */
export function gamepadBlocked(
  instance: Pick<InstanceSummary, 'versionId' | 'loader' | 'gamepadNone'>,
): 'optifine' | 'no_mod' | null {
  const kind = instance.loader?.kind ?? null;
  if (kind === 'optifine') return 'optifine';
  if (instance.gamepadNone === true) return 'no_mod';
  if (kind === 'forge') return atLeast(instance.versionId, [1, 12, 2]) ? null : 'no_mod';
  if (kind === 'neoforge') return null;
  // Fabric, Quilt, or none (Fabric is added).
  return atLeast(instance.versionId, [1, 18]) ? null : 'no_mod';
}

const ASKED_KEY = 'gamepad.asked';
const MAX_ASKED = 200;

function askedList(): string[] {
  try {
    const raw = window.localStorage.getItem(ASKED_KEY);
    const list: unknown = raw === null ? [] : JSON.parse(raw);
    return Array.isArray(list) ? list.filter((v): v is string => typeof v === 'string') : [];
  } catch {
    return [];
  }
}

/** The launch hint was shown for this installation already (once each). */
export function launchAsked(instanceId: string): boolean {
  return askedList().includes(instanceId);
}

export function noteLaunchAsked(instanceId: string): void {
  const list = askedList().filter((id) => id !== instanceId);
  list.push(instanceId);
  try {
    window.localStorage.setItem(ASKED_KEY, JSON.stringify(list.slice(-MAX_ASKED)));
  } catch {
    // Without storage the hint may come again; nothing else depends on it.
  }
}
