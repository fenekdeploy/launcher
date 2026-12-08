import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { ModsOwnFileDraft, ModsOwnFileShared } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { ShareOwnFileDialog } from './ShareOwnFileDialog';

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
};

function setup(answer: ModsOwnFileShared) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      switch (cmd) {
        case 'mods_own_file_draft':
          return draft;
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
    <ShareOwnFileDialog
      instance={instance}
      path="mods/fire-swords.jar"
      onClose={() => undefined}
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
    fireEvent.click(screen.getByRole('button', { name: 'Share' }));
    expect(await screen.findByText('Your mod is up')).toBeInTheDocument();
    expect(screen.getByText('Being checked')).toBeInTheDocument();
    const sent = calls.find((c) => c.cmd === 'mods_own_file_share')?.args as {
      payload: { path: string; form: { who: string; title: string } };
    };
    expect(sent.payload.path).toBe('mods/fire-swords.jar');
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
    fireEvent.click(screen.getByRole('button', { name: 'Share' }));
    expect(await screen.findByText('Your mod is up')).toBeInTheDocument();
    expect(screen.getByText('Renamed Blades')).toBeInTheDocument();
    expect(screen.queryByText('Fire Swords')).not.toBeInTheDocument();
  });
});
