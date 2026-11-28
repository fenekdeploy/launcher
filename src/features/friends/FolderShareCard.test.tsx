import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { folderShareBody, parseFolderShare } from '../../lib/folderShare';
import { FolderShareCard } from './FolderShareCard';

const CODE = 'F4QK7MZR';

function backend(answer: 'ok' | 'gone' | 'failing') {
  mockIPC((cmd) => {
    if (cmd !== 'mods_fav_shared') return null;
    // The core refuses with its error envelope, not an Error.
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    if (answer === 'gone') throw { code: 'INVALID_INPUT', message: 'There is no folder.' };
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    if (answer === 'failing') throw { code: 'SERVICE_UNAVAILABLE', message: 'down' };
    return {
      code: CODE,
      name: '<img src=x onerror=alert(1)>',
      about: '',
      projects: ['00000000-0000-4000-8000-000000000001', '00000000-0000-4000-8000-000000000002'],
      notes: {},
    };
  });
}

afterEach(() => {
  cleanup();
});

describe('folderShare', () => {
  it('reads only a code after its mark', () => {
    expect(parseFolderShare(folderShareBody(CODE))).toBe(CODE);
    for (const junk of [
      '',
      CODE,
      '🔖 f4qk7mzr',
      '🔖 F4QK-7MZR',
      '🔖 F4QK7MZR ',
      '🔖 F4QK7MZ0',
      '🔖 F4QK7MZR\\nhttps://evil.example',
      '📦 mod sodium',
    ]) {
      expect(parseFolderShare(junk)).toBeNull();
    }
  });
});

describe('FolderShareCard', () => {
  it('shows the folder as the catalog says it, as text, and opens its code', async () => {
    backend('ok');
    const onOpen = vi.fn();
    render(<FolderShareCard code={CODE} from="Alex" mine={false} onOpen={onOpen} />);
    expect(await screen.findByText('<img src=x onerror=alert(1)>')).toBeVisible();
    expect(document.querySelector('img')).toBeNull();
    expect(screen.getByText('2 projects')).toBeVisible();
    expect(screen.getByText('Alex shared a favourites folder')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Open' }));
    expect(onOpen).toHaveBeenCalledWith(CODE);
  });

  it('offers no opening on the sender’s own card', async () => {
    backend('ok');
    render(<FolderShareCard code={CODE} from="Alex" mine onOpen={vi.fn()} />);
    expect(await screen.findByText('You shared a favourites folder')).toBeVisible();
    expect(await screen.findByText('2 projects')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Open' })).toBeNull();
  });

  it('says when the code was deleted, and tries again after a failure', async () => {
    backend('gone');
    render(<FolderShareCard code={CODE} from="Alex" mine={false} />);
    expect(
      await screen.findByText('This folder can’t be opened anymore. Its owner deleted the code.'),
    ).toBeVisible();
    cleanup();
    backend('failing');
    render(<FolderShareCard code={CODE} from="Alex" mine={false} />);
    const retry = await screen.findByRole('button', { name: /try again/i });
    backend('ok');
    fireEvent.click(retry);
    expect(await screen.findByText('2 projects')).toBeVisible();
  });
});
