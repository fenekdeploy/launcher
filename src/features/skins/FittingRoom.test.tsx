import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type {
  AccountSummary,
  CatalogEntry,
  Closet,
  LauncherAccountView,
} from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { SkinsView } from './SkinsView';

const PNG = 'data:image/png;base64,iVBORw0KGgo=';
const hash = (n: number) => n.toString(16).padStart(64, '0');

const signedOut: LauncherAccountView = {
  id: null,
  nick: null,
  emailVerified: false,
  signingIn: false,
  needsSignIn: false,
  problem: null,
  phoneOperationId: null,
};
const signedIn: LauncherAccountView = {
  ...signedOut,
  id: 'acc-1',
  nick: 'Steve_2',
  emailVerified: true,
};

const knight: CatalogEntry = {
  basedOn: null,
  id: 'aaaaaaaaaaa1',
  kind: 'skin',
  category: 'warriors',
  title: 'Knight',
  author: null,
  credit: 'Sam',
  license: 'CC0-1.0',
  texture: { hash: hash(1), slim: false, width: 64, height: 64, frames: 1, frameMs: [] },
};

const closet: Closet = {
  worn: { skin: null, cape: null, uploads: { left: 7, resetSeconds: 600 } },
  items: [],
  sets: [],
  limits: { skins: 30, capes: 10, sets: 20 },
};

function withAccount(launcherAccount: LauncherAccountView) {
  const base = snapshotFixture();
  const account: AccountSummary = { ...base.account, launcherAccount };
  return { ...base, account };
}

describe('the fitting room’s catalog', () => {
  it('tries an entry on, and the wardrobe opens on it once signed in, with no file', async () => {
    const calls: string[] = [];
    mockIPC(
      (cmd) => {
        calls.push(cmd);
        if (cmd === 'get_app_snapshot') return withAccount(signedOut);
        if (cmd === 'skins_catalog') return { entries: [knight], total: 1, more: false };
        if (cmd === 'skins_texture') return PNG;
        if (cmd === 'skins_wardrobe') return closet;
        return null;
      },
      { shouldMockEvents: true },
    );
    const { rerender } = render(<SkinsView snapshot={withAccount(signedOut)} />);
    fireEvent.click(screen.getByRole('radio', { name: 'Catalog' }));
    expect(screen.getByText(/sign in to your launcher account/)).toBeVisible();
    const card = await screen.findByRole('button', { name: 'Try on “Knight”' });
    // The picture comes first, then the card is tried on.
    await waitFor(() => {
      fireEvent.click(card);
      expect(card).toHaveAttribute('aria-pressed', 'true');
    });
    fireEvent.click(screen.getByRole('button', { name: 'Sign in and wear' }));
    rerender(<SkinsView snapshot={withAccount(signedIn)} />);
    await screen.findByRole('tablist', { name: 'Wardrobe' });
    expect(screen.getByRole('tab', { name: 'Catalog' })).toHaveAttribute('aria-selected', 'true');
    const bar = screen.getByRole('region', { name: 'Trying on' });
    expect(within(bar).getByText(/Knight/)).toBeVisible();
    // Nothing was taken as a file: wearing it from the catalog is not an upload.
    expect(calls).not.toContain('skins_take');
  });
});
