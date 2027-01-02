import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { ModsImportCheck } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { instanceFixture } from '../../test/fixtures';
import { ImportBand } from './ImportReport';

const report: ModsImportCheck = {
  from: 'prism',
  known: 6,
  total: 10,
  missing: [
    { path: 'mods/wurst.jar', title: 'Wurst', state: 'not_catalog', offer: null },
    { path: 'mods/mine.jar', title: '‮my-tweaks', state: 'own', offer: null },
  ],
  more: 2,
  left: { skins: 0, launcher: 0, programs: 0, logs: 0, other: 0, client: 0 },
  looked: true,
};

function setup(answer: ModsImportCheck | null) {
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    return cmd === 'mods_import_report' ? answer : null;
  });
  const instance = instanceFixture();
  render(
    <ImportBand
      instance={instance}
      revision={0}
      onOpenProject={() => undefined}
      onChanged={() => undefined}
    />,
  );
  return calls;
}

describe('ImportBand', () => {
  it('says where the installation came from and what the catalog lacks, until closed', async () => {
    const calls = setup(report);
    expect(await screen.findByText('Imported from Prism Launcher')).toBeVisible();
    expect(screen.getByText('In the catalog: 6 of 10 · Not found: 4')).toBeVisible();
    expect(screen.getByText('Not a catalog file')).toBeVisible();
    expect(screen.getByText('And 2 more')).toBeVisible();
    // A name from a jar is text in its own direction, nothing more.
    expect(screen.getByText('‮my-tweaks').tagName).toBe('BDI');
    expect(screen.getAllByRole('button', { name: 'Add to the catalog' })).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'Hide' }));
    expect(screen.queryByText('Not a catalog file')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Close report' }));
    expect(screen.queryByText('Imported from Prism Launcher')).toBeNull();
    await waitFor(() => {
      expect(calls).toContain('mods_import_close');
    });
  });

  it("counts files that stay, and names a client's built-in mods without a count", async () => {
    setup({
      ...report,
      from: 'lunar',
      left: { ...report.left, logs: 2, client: 1 },
    });
    expect(await screen.findByText('Stays in Lunar Client: 2 files')).toBeInTheDocument();
    expect(
      screen.getByText('The client’s built-in mods and addons: they only work in that client'),
    ).toBeInTheDocument();
  });

  it('names the built-in mods alone when no file stays', async () => {
    setup({ ...report, from: 'badlion', left: { ...report.left, client: 1 } });
    expect(
      await screen.findByText(
        'The client’s built-in mods and addons: they only work in that client',
      ),
    ).toBeVisible();
  });

  it('shows nothing for an installation that was not brought in', async () => {
    const calls = setup(null);
    await waitFor(() => {
      expect(calls).toContain('mods_import_report');
    });
    expect(screen.queryByRole('region')).toBeNull();
  });

  it('counts each kind of what stays in a folder', async () => {
    setup({
      ...report,
      from: 'folder',
      missing: [
        { path: 'mods/a.jar', title: 'Looked for', state: 'searching', offer: null },
      ] as never,
      left: { skins: 3, launcher: 4, programs: 5, logs: 6, other: 7, client: 0 },
    });
    expect(await screen.findByText(strings.mods.bringIn.report.bandFolder)).toBeVisible();
  });
});
