import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { ModsOwnFileDraft, ModsOwnFileShared } from '../../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../../test/fixtures';
import { refusalWords } from '../ownFileWords';
import { ShareFilePage } from './ShareFilePage';

const instance = instanceFixture({
  id: '22222222-2222-4222-8222-222222222222',
  displayName: 'Modded',
  versionId: '1.21.1',
  loader: { kind: 'fabric', version: '0.16.0' },
});

const draft: ModsOwnFileDraft = {
  kind: 'mod',
  fileName: 'fire-swords.jar',
  size: 48_000,
  title: 'Fire Swords',
  summary: 'Swords that set mobs on fire.',
  pictures: [],
  leftOut: [],
};

const account = { ...snapshotFixture().account.launcherAccount, id: 'acct-1', nick: 'Kira' };

const world: ModsOwnFileDraft = {
  kind: 'world',
  fileName: 'Kira Island',
  size: 46_000_000,
  title: 'Kira Island',
  summary: '',
  pictures: [],
  leftOut: ['datapacks/magic.zip'],
};

function setup(answer: ModsOwnFileShared, found: ModsOwnFileDraft = draft) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      switch (cmd) {
        case 'mods_own_file_draft':
          return found;
        case 'list_screenshots':
          return {
            installations: [
              {
                instanceId: instance.id,
                screenshots: [
                  {
                    file: '2026-12-01_10.00.00.png',
                    takenAt: '2026-12-01T10:00:00Z',
                    bytes: 9,
                    width: 1,
                    height: 1,
                  },
                  {
                    file: '2026-12-02_10.00.00.png',
                    takenAt: '2026-12-02T10:00:00Z',
                    bytes: 9,
                    width: 1,
                    height: 1,
                  },
                ],
              },
            ],
          };
        case 'mods_own_file_share':
          return answer;
        case 'friends_state':
          return null;
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  render(
    <ShareFilePage
      instance={instance}
      path={found.kind === 'world' ? 'saves/Kira Island' : 'mods/fire-swords.jar'}
      nick="Kira"
      account={account}
      back="Mods"
      onBack={() => undefined}
      onOpenProject={() => undefined}
    />,
  );
  return calls;
}

describe("sharing a player's own file", () => {
  it('shows what Fenek read and shares it with friends by default', async () => {
    const calls = setup({
      outcome: 'shared',
      projectId: 'p',
      versionId: 'v',
      code: 'ABCD2345',
      checking: true,
    });
    expect(await screen.findByText('Fire Swords')).toBeInTheDocument();
    expect(screen.getByText('Swords that set mobs on fire.')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Share a mod' })).toBeInTheDocument();
    // The second screenshot, then the first: the order they were ticked is the page's.
    fireEvent.click(await screen.findByRole('checkbox', { name: '2026-12-02_10.00.00.png' }));
    fireEvent.click(screen.getByRole('checkbox', { name: '2026-12-01_10.00.00.png' }));
    // Each ticked tile shows its place on the page; the first is the cover.
    expect(screen.getByRole('checkbox', { name: '2026-12-02_10.00.00.png' })).toHaveTextContent(
      '1',
    );
    expect(screen.getByRole('checkbox', { name: '2026-12-01_10.00.00.png' })).toHaveTextContent(
      '2',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Share' }));
    expect(await screen.findByText('Your mod is up')).toBeInTheDocument();
    expect(screen.getByText('Being checked')).toBeInTheDocument();
    const sent = calls.find((c) => c.cmd === 'mods_own_file_share')?.args as {
      payload: { path: string; form: { who: string; title: string; shots: string[] } };
    };
    expect(sent.payload.path).toBe('mods/fire-swords.jar');
    expect(sent.payload.form.shots).toEqual([
      'screenshot:2026-12-02_10.00.00.png',
      'screenshot:2026-12-01_10.00.00.png',
    ]);
    expect(sent.payload.form.who).toBe('friends');
    expect(sent.payload.form.title).toBe('Fire Swords');
  });

  it('explains a refusal with a line for the AI', async () => {
    setup({ outcome: 'refused', code: 'template_id', paths: ['examplemod'] });
    fireEvent.click(await screen.findByRole('button', { name: 'Share' }));
    await waitFor(() => {
      expect(screen.getByText(/examplemod to fire_swords/)).toBeInTheDocument();
    });
    expect(screen.getByRole('button', { name: 'Copy' })).toBeInTheDocument();
  });

  it('sends the catalog file when the catalog already has it', async () => {
    setup({ outcome: 'inCatalog', projectId: 'p', slug: 'fire', title: 'Fire Swords Mod' });
    fireEvent.click(await screen.findByRole('button', { name: 'Share' }));
    expect(await screen.findByText('This is already in the catalog')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Open in the catalog' })).toBeInTheDocument();
  });

  it('shows the edited title on the done screen after sharing', async () => {
    setup({
      outcome: 'shared',
      projectId: 'p',
      versionId: 'v',
      code: 'ABCD2345',
      checking: false,
    });
    expect(await screen.findByText('Fire Swords')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /edit/i }));
    const input = screen.getByDisplayValue('Fire Swords');
    fireEvent.change(input, { target: { value: 'Renamed Blades' } });
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    fireEvent.click(screen.getByRole('button', { name: 'Share' }));
    expect(await screen.findByText('Your mod is up')).toBeInTheDocument();
    expect(screen.getByText('Renamed Blades')).toBeInTheDocument();
    expect(screen.queryByText('Fire Swords')).not.toBeInTheDocument();
  });

  it('shares a world as a map and says what stays out of it', async () => {
    const calls = setup(
      { outcome: 'shared', projectId: 'p', versionId: 'v', code: 'ABCD2345', checking: false },
      world,
    );
    expect(await screen.findByRole('heading', { name: 'Share a map' })).toBeInTheDocument();
    expect(screen.getByText('Left out: players’ things and stats')).toBeInTheDocument();
    expect(screen.getByText('Left out: 1 file')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Share' }));
    expect(await screen.findByText('Your map is up')).toBeInTheDocument();
    const sent = calls.find((c) => c.cmd === 'mods_own_file_share')?.args as {
      payload: { path: string };
    };
    expect(sent.payload.path).toBe('saves/Kira Island');
  });
});

describe('every refusal of a file', () => {
  const pack: ModsOwnFileDraft = { ...draft, kind: 'resourcepack', fileName: 'fire.zip' };
  const shader: ModsOwnFileDraft = { ...draft, kind: 'shader', fileName: 'glow.zip' };
  it.each<[string, string[], ModsOwnFileDraft]>([
    ['taken_id', ['fire', 'fire-mod'], draft],
    ['wrong_loader', [], draft],
    ['not_a_mod', [], draft],
    ['not_a_pack', [], pack],
    ['not_allowed', ['run.sh'], shader],
    ['not_allowed', ['run.sh'], world],
    ['not_a_world', [], world],
    ['players_data', ['playerdata/1.dat'], world],
    ['bad_shot', [], world],
    ['too_big', [], draft],
    ['words', [], draft],
    ['dangerous', [], draft],
  ])('says %s in its own words %o', async (code, paths, found) => {
    setup({ outcome: 'refused', code, paths }, found);
    fireEvent.click(await screen.findByRole('button', { name: 'Share' }));
    const { says } = refusalWords(code, paths, found, instance);
    await waitFor(() => {
      expect(document.body).toHaveTextContent(says);
    });
  });
});
