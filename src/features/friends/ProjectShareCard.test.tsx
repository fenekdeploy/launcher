import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ModsProject, SiteLink } from '../../lib/contracts';
import { ProjectShareCard } from './ProjectShareCard';
import { forgetSharedProjects } from './sharedProjects';

const SODIUM: ModsProject = {
  id: '00000000-0000-4000-8000-000000000001',
  kind: 'mod',
  slug: 'sodium',
  title: 'Sodium',
  summary: 'A modern rendering engine.',
  body: [],
  license: 'LGPL-3.0',
  icon: null,
  clientSide: 'required',
  serverSide: 'unsupported',
  status: 'ready',
  downloads: 1000,
  followers: 0,
  published: 0,
  updated: 0,
  goneAt: null,
  authors: [],
  categories: [],
  categoryIds: [],
  sources: [{ source: 'modrinth', url: null }],
  gallery: [],
};

function backend({ gone = false, failing = false } = {}) {
  const asked: string[] = [];
  mockIPC((cmd, args) => {
    if (cmd !== 'mods_project') return null;
    const { project } = args as { project: string };
    asked.push(project);
    // The core refuses with its error envelope, not an Error.
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    if (failing) throw { code: 'SERVICE_UNAVAILABLE', message: 'down' };
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    if (gone) throw { code: 'INVALID_INPUT', message: 'This project is not in the catalog.' };
    return { ...SODIUM, slug: project };
  });
  return asked;
}

function card(project: SiteLink, onOpen?: (link: SiteLink) => void, mine = false) {
  return <ProjectShareCard project={project} from="Kira_Mine" mine={mine} onOpen={onOpen} />;
}

afterEach(() => {
  cleanup();
  forgetSharedProjects();
});

describe('ProjectShareCard', () => {
  it('shows the project as the catalog says, and opens it', async () => {
    backend();
    const open = vi.fn();
    render(card({ kind: 'mod', slug: 'sodium' }, open));
    expect(screen.getByText('Loading…')).toBeVisible();
    expect(await screen.findByText('Sodium')).toBeVisible();
    expect(screen.getByText('Kira_Mine shared something from the catalog')).toBeVisible();
    expect(screen.getByText('A modern rendering engine.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Open' }));
    expect(open).toHaveBeenCalledWith({ kind: 'mod', slug: 'sodium' });
  });

  it('says it is gone when the catalog has none, or one of another kind', async () => {
    backend({ gone: true });
    const first = render(card({ kind: 'mod', slug: 'nothing' }, vi.fn()));
    expect(await screen.findByText("This isn't in the catalog right now.")).toBeVisible();
    expect(screen.queryByRole('button')).toBeNull();
    first.unmount();
    forgetSharedProjects();
    backend();
    render(card({ kind: 'shader', slug: 'sodium' }, vi.fn()));
    expect(await screen.findByText("This isn't in the catalog right now.")).toBeVisible();
  });

  it('offers to try again when the catalog does not answer', async () => {
    const asked = backend({ failing: true });
    render(card({ kind: 'mod', slug: 'sodium' }, vi.fn()));
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(asked).toHaveLength(2);
    });
  });

  it('shows the sender only the project, and asks once for several cards', async () => {
    const asked = backend();
    render(
      <>
        {card({ kind: 'mod', slug: 'sodium' }, vi.fn(), true)}
        {card({ kind: 'mod', slug: 'sodium' }, vi.fn(), true)}
      </>,
    );
    expect(await screen.findAllByText('Sodium')).toHaveLength(2);
    expect(screen.getAllByText('You shared something from the catalog')).toHaveLength(2);
    expect(screen.queryByRole('button')).toBeNull();
    expect(asked).toEqual(['sodium']);
  });
});
