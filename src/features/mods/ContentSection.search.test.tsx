import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { expect, it } from 'vitest';
import type { BisectStatus } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { ContentSection } from './ContentSection';

const fabric = instanceFixture({
  id: '22222222-2222-4222-8222-222222222222',
  displayName: 'Modded',
  versionId: '1.21.1',
  loader: { kind: 'fabric', version: '0.16.0' },
});

function setup(status: BisectStatus) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      switch (cmd) {
        case 'mods_content':
          return { items: [], pack: null };
        case 'mods_folder_check':
          return { problems: [], unused: [], own: [] };
        case 'mods_identify':
        case 'mods_harmful':
          return [];
        case 'bisect_status':
          return status;
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  render(
    <ContentSection
      instance={fabric}
      onOpen={() => undefined}
      onUpdate={() => undefined}
      onBrowse={() => undefined}
      onShare={() => undefined}
      onShareFile={() => undefined}
      revision={0}
    />,
  );
  return calls;
}

it('a crash search left unfinished stands above the mods and holds them', async () => {
  const calls = setup({ state: 'unfinished', runs: 2 });
  expect(await screen.findByText(/The search for the culprit isn’t finished/)).toBeVisible();
  expect(screen.getByRole('button', { name: 'Check for updates' })).toBeDisabled();
  fireEvent.click(screen.getByRole('button', { name: 'Restore mods' }));
  await waitFor(() => {
    expect(calls.some((c) => c.cmd === 'bisect_put_back')).toBe(true);
  });
});

it('a search that ended holds nothing', async () => {
  setup({ state: 'idle' });
  expect(await screen.findByRole('button', { name: 'Check for updates' })).toBeEnabled();
  expect(screen.queryByRole('button', { name: 'Restore mods' })).toBeNull();
});
