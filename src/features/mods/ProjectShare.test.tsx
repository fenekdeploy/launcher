import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { FriendsView, ModsProject } from '../../lib/contracts';
import { forgetFriendsView } from '../friends/useFriends';
import { ProjectCard } from './ProjectCard';

const ME = { id: '00000000-0000-4000-8000-000000000000', nick: 'Alex' };
const KIRA = {
  id: '10000000-0000-4000-8000-000000000001',
  nick: 'Kira_Mine',
  at: 0,
  online: true,
  playing: null,
};

const VIEW: FriendsView = {
  signedIn: true,
  connected: true,
  me: ME,
  friends: [KIRA],
  incoming: [],
  outgoing: [],
  blocked: [],
  rooms: [],
  unread: 0,
  visible: true,
  sanction: null,
  problem: null,
};

const PROJECT: ModsProject = {
  id: '00000000-0000-4000-8000-000000000001',
  kind: 'world',
  slug: 'skyblock',
  title: 'Skyblock',
  summary: '',
  body: [],
  license: '',
  icon: null,
  clientSide: 'unknown',
  serverSide: 'unknown',
  status: 'ready',
  downloads: 1,
  followers: 0,
  published: 0,
  updated: 0,
  goneAt: null,
  authors: [],
  categories: [],
  categoryIds: [],
  sources: [{ source: 'curseforge', url: 'https://www.curseforge.com/minecraft/worlds/x' }],
  gallery: [],
};

function card(project: ModsProject) {
  return (
    <ProjectCard
      project={project}
      instance={null}
      offer={{ state: 'loading' }}
      versions={null}
      checked={false}
      headingRef={null}
      onAdd={() => undefined}
      onInstallPack={() => undefined}
      onLink={() => undefined}
      onChooseInstallation={() => undefined}
    />
  );
}

afterEach(() => {
  cleanup();
  forgetFriendsView();
  Reflect.deleteProperty(navigator, 'clipboard');
});

describe('Share on a project’s card', () => {
  it('sends the project by its kind and slug, and links its page on the site', async () => {
    const sent: { room: string; body: string }[] = [];
    mockIPC((cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      if (cmd === 'friends_state') return VIEW;
      if (cmd === 'friends_open_direct') return `room-of-${String(a.id)}`;
      if (cmd === 'friends_send') {
        sent.push({ room: String(a.room), body: String(a.body) });
        return { id: 1, room: a.room, sender: ME.id, body: a.body, created: 0 };
      }
      if (cmd === 'skins_heads') return {};
      return null;
    });
    render(card(PROJECT));
    fireEvent.click(screen.getByRole('button', { name: 'Share' }));
    const dialog = screen.getByRole('dialog', { name: 'Share with friends' });
    expect(within(dialog).getByText('fenek.to/map/skyblock/')).toBeVisible();
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Send to Kira_Mine' }));
    await waitFor(() => {
      expect(sent).toEqual([{ room: `room-of-${KIRA.id}`, body: '📦 map skyblock' }]);
    });
  });

  it('is not offered for a slug the site would not take', () => {
    mockIPC(() => null);
    render(card({ ...PROJECT, slug: 'Bad Slug' }));
    expect(screen.queryByRole('button', { name: 'Share' })).toBeNull();
  });
});
