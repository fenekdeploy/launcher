import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ModsShare } from '../../lib/contracts';
import { PackShareCard } from './PackShareCard';
import { forgetSharedPacks, packCodeOf } from './packShare';

const SHARE: ModsShare = {
  code: 'K7QM-3XRP',
  version: '0190a000-0000-7000-8000-000000000001',
  project: '0190a000-0000-7000-8000-000000000002',
  title: 'Our survival',
  created: 1,
  updated: 1,
  game: '1.21.1',
  loader: 'fabric',
  mods: 42,
};

function backend({
  gone = false,
  failing = false,
  share = SHARE,
}: { gone?: boolean; failing?: boolean; share?: ModsShare } = {}) {
  const asked: string[] = [];
  mockIPC((cmd, args) => {
    if (cmd === 'mods_shared') {
      asked.push((args as { code: string }).code);
      // The core refuses with its error envelope, not an Error.
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      if (failing) throw { code: 'SERVICE_UNAVAILABLE', message: 'down' };
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      if (gone) throw { code: 'INVALID_INPUT', message: 'This code no longer leads to a pack.' };
      return share;
    }
    // The pack's project: without it the card shows the pack's letter.
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    if (cmd === 'mods_project') throw { code: 'INVALID_INPUT', message: 'no' };
    return null;
  });
  return asked;
}

afterEach(() => {
  cleanup();
  forgetSharedPacks();
});

describe('packCodeOf', () => {
  const pack = (body: string) => ({ kind: 'pack' as const, body });

  it('reads the code alone from a pack message', () => {
    expect(packCodeOf(pack('{"code":"K7QM3XRP"}'))).toBe('K7QM3XRP');
  });

  it('reads nothing else', () => {
    for (const body of [
      '{"code":"K7QM-3XRP"}',
      '{"code":"k7qm3xrp"}',
      '{"code":"K7QM3XR0"}',
      '{"code":"https://x.example/share/K7QM3XRP"}',
      '{"code":"K7QM3XRP","title":"Free skins here"}',
      '{"code":7}',
      '["K7QM3XRP"]',
      'K7QM3XRP',
      'null',
      '{',
      `{"code":"K7QM3XRP"${' '.repeat(80)}}`,
    ]) {
      expect(packCodeOf(pack(body)), body).toBeNull();
    }
    // Only a pack message is a card: the same words written by hand are words.
    expect(packCodeOf({ body: '{"code":"K7QM3XRP"}' })).toBeNull();
    expect(packCodeOf({ kind: 'shot', body: '{"code":"K7QM3XRP"}' })).toBeNull();
  });
});

describe('PackShareCard', () => {
  it('shows the pack as the catalog says, and installs it by its code', async () => {
    const asked = backend();
    const open = vi.fn();
    render(<PackShareCard code="K7QM3XRP" from="Kira_Mine" mine={false} onOpen={open} />);
    expect(screen.getByText('Loading…')).toBeVisible();
    expect(await screen.findByText('Our survival')).toBeVisible();
    expect(screen.getByText('Kira_Mine invites you to a modpack')).toBeVisible();
    expect(screen.getByText('Minecraft 1.21.1 · Fabric · 42 mods')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    expect(open).toHaveBeenCalledWith('K7QM-3XRP', 'Kira_Mine');
    expect(asked).toEqual(['K7QM3XRP']);
  });

  it('shows a mod a friend made, and installs it walled off while the catalog checks it', async () => {
    const file = {
      kind: 'mod' as const,
      summary: 'Swords that set mobs on fire.',
      icon: null,
      checking: false,
      name: 'fire.jar',
      size: 48_000,
    };
    backend({ share: { ...SHARE, title: 'Fire Swords', mods: null, file } });
    const open = vi.fn();
    const { unmount } = render(
      <PackShareCard code="K7QM3XRP" from="Kira_Mine" mine={false} onOpen={open} />,
    );
    expect(await screen.findByText('Fire Swords')).toBeVisible();
    expect(screen.getByText('Kira_Mine shared a mod they made')).toBeVisible();
    expect(screen.getByText('Mod · Minecraft 1.21.1 · Fabric')).toBeVisible();
    expect(screen.getByText('Swords that set mobs on fire.')).toBeVisible();
    expect(screen.getByText('Made by a player')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    expect(open).toHaveBeenCalledWith('K7QM-3XRP', 'Kira_Mine');
    unmount();
    forgetSharedPacks();

    // Still being checked: a computer installs it walled off, a phone waits.
    backend({ share: { ...SHARE, title: 'Fire Swords', file: { ...file, checking: true } } });
    const checked = render(
      <PackShareCard code="K7QM3XRP" from="Kira_Mine" mine={false} onOpen={open} />,
    );
    expect(await screen.findByText('Being checked')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Install' })).toBeVisible();
    checked.unmount();
    const agent = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android');
    render(<PackShareCard code="K7QM3XRP" from="Kira_Mine" mine={false} onOpen={open} />);
    expect(await screen.findByText('Being checked')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Install' })).toBeNull();
    agent.mockRestore();
  });

  it('shows only what the catalog knows of it', async () => {
    backend({ share: { ...SHARE, game: null, loader: 'unknown', mods: null } });
    render(<PackShareCard code="K7QM3XRP" from="Kira_Mine" mine={false} onOpen={vi.fn()} />);
    expect(await screen.findByText('Our survival')).toBeVisible();
    expect(screen.queryByText(/Minecraft/)).toBeNull();
    expect(screen.queryByText(/unknown/)).toBeNull();
  });

  it('offers nothing to install on the sender’s own card', async () => {
    backend();
    render(<PackShareCard code="K7QM3XRP" from="Me" mine onOpen={vi.fn()} />);
    expect(await screen.findByText('Our survival')).toBeVisible();
    expect(screen.getByText('You invited them to a modpack')).toBeVisible();
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('says when the code was taken back', async () => {
    backend({ gone: true });
    render(<PackShareCard code="K7QM3XRP" from="Kira_Mine" mine={false} onOpen={vi.fn()} />);
    expect(
      await screen.findByText('This code doesn’t work anymore. Its owner cancelled it.'),
    ).toBeVisible();
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('tries again when the catalog could not be reached', async () => {
    const asked = backend({ failing: true });
    render(<PackShareCard code="K7QM3XRP" from="Kira_Mine" mine={false} onOpen={vi.fn()} />);
    expect(await screen.findByText("Couldn't load it.")).toBeVisible();
    backend();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('Our survival')).toBeVisible();
    expect(asked).toEqual(['K7QM3XRP']);
  });
});
