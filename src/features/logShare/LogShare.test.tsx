import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { LogShareLink, LogSharePreview } from '../../lib/contracts';
import { LogShareDialog } from './LogShareDialog';
import { LogShareHistory } from './LogShareHistory';

const preview: LogSharePreview = {
  id: 'p-1',
  maxBytes: 4 * 1024 * 1024,
  removed: { chatLines: 3, names: 1, addresses: 1, worlds: 0, ids: 0 },
  files: [
    { name: 'crash-report.txt', text: '---- Minecraft Crash Report ----', lines: 1, bytes: 32 },
    {
      name: 'latest.log',
      text: '[12:00:01] [main/INFO]: Setting user: <player>',
      lines: 1,
      bytes: 46,
    },
  ],
};

const link: LogShareLink = {
  id: 'k7Q2mX9a',
  url: 'https://crashlog.dev/k7Q2mX9a',
  file: 'latest.log',
  instance: 'With mods',
  createdAt: '2026-11-17T10:00:00Z',
  expiresAt: '2026-12-17T10:00:00Z',
};

type Call = { cmd: string; args: Record<string, unknown> };

function mock(answers: Record<string, unknown>) {
  const calls: Call[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: args as Record<string, unknown> });
    return cmd in answers ? answers[cmd] : null;
  });
  return calls;
}

describe('LogShareDialog', () => {
  it('shows the scrubbed log first and sends nothing before "Make a link"', async () => {
    const calls = mock({ preview_log_share: preview, create_log_share: link });
    render(
      <LogShareDialog
        subject={{ type: 'run', runId: 'r-1', instanceId: 'i-1' }}
        cause={{ title: 'A mod failed to load', fix: 'Update it.' }}
        onClose={() => undefined}
      />,
    );
    fireEvent.click(await screen.findByText(/^Preview what the link will show/));
    expect(screen.getByText(/Removed: 3 chat lines/)).toBeVisible();
    expect(calls.some((c) => c.cmd === 'create_log_share')).toBe(false);
    fireEvent.click(screen.getByRole('radio', { name: /latest\.log/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Create link' }));
    expect(await screen.findByText('crashlog.dev/k7Q2mX9a')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'create_log_share')?.args).toMatchObject({
      previewId: 'p-1',
      file: 'latest.log',
      cause: { title: 'A mod failed to load', fix: 'Update it.' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Delete now' }));
    expect(await screen.findByText(/Link deleted/)).toBeVisible();
    expect(calls.find((c) => c.cmd === 'delete_log_share')?.args).toMatchObject({ id: 'k7Q2mX9a' });
  });

  it('says why there is nothing to share', async () => {
    mockIPC((cmd) => {
      if (cmd === 'preview_log_share')
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
        throw { code: 'INVALID_INPUT', message: 'There is no game log to share yet.' };
      return null;
    });
    render(<LogShareDialog subject={{ type: 'console' }} onClose={() => undefined} />);
    expect(await screen.findByText(/no game log to share/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Create link' })).toBeDisabled();
  });
});

describe('LogShareHistory', () => {
  it('lists the links and deletes one', async () => {
    const calls = mock({ list_log_shares: [link] });
    render(<LogShareHistory />);
    expect(await screen.findByText('crashlog.dev/k7Q2mX9a')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Delete now' }));
    await waitFor(() => {
      expect(screen.queryByText('crashlog.dev/k7Q2mX9a')).toBeNull();
    });
    expect(calls.some((c) => c.cmd === 'delete_log_share')).toBe(true);
  });
});
