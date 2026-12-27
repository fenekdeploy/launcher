import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { FeedModUpdate, FeedUpdatesCard, MutationRequest } from '../../lib/contracts';
import { contentQueue } from '../../test/contentQueue';
import { instanceFixture } from '../../test/fixtures';
import { ModUpdatesCard, PackUpdateCard } from './ModUpdatesCard';
import { forgetUpdateRuns } from './updateRuns';

const instance = instanceFixture({
  displayName: 'Fabric 26.3',
  versionId: '26.3',
  loader: { kind: 'fabric', version: '0.17.3' },
});

function offer(n: number, title = `Mod ${String(n)}`): FeedModUpdate {
  return {
    path: `mods/mod-${String(n)}.jar`,
    projectId: `p${String(n)}`,
    title,
    icon: null,
    fromNumber: '1.0',
    toVersionId: `v${String(n)}`,
    toNumber: '1.1',
  };
}

function cardWith(overrides: Partial<FeedUpdatesCard> = {}): FeedUpdatesCard {
  return {
    instanceId: instance.id,
    foundAt: Math.floor(Date.now() / 1000) - 7200,
    updates: [1, 2, 3, 4, 5].map((n) => offer(n)),
    pack: null,
    keptAt: null,
    ...overrides,
  };
}

const point = {
  at: Math.floor(Date.now() / 1000) - 60,
  until: Math.floor(Date.now() / 1000) + 7 * 86400,
  ranWell: false,
  whole: false,
  worlds: ['Home'],
  changed: [] as string[],
  withoutWorlds: false,
};

function backend(fail: Set<string> = new Set()) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  // The queue runs "Update all": a step whose version cannot go is counted.
  const queue = contentQueue(({ work }) => {
    const steps = work.kind === 'update_all' ? work.steps : [];
    const failed = steps.filter((s) => fail.has(s.toVersionId)).length;
    return { done: steps.length - failed, failed };
  });
  mockIPC((cmd, payload) => {
    const args = (payload ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args });
    switch (cmd) {
      case 'mods_enqueue_content':
        return queue.answers.mods_enqueue_content(args);
      case 'get_app_snapshot':
        return queue.answers.get_app_snapshot();
      case 'mods_plan': {
        const version = (args.payload as { version: string }).version;
        return {
          items: [],
          missing: fail.has(version) ? ['x'] : [],
          conflicts: [],
          approval: null,
        };
      }
      case 'mods_restore_point':
        return point;
      case 'mods_restore_old':
        return { files: 5, worlds: ['Home'], lost: [], whole: false, reinstall: false };
      case 'mods_versions':
        return [];
      default:
        return null;
    }
  });
  return calls;
}

function actions() {
  return {
    onOpenMods: vi.fn(),
    onPlay: vi.fn(),
    onHide: vi.fn(),
    onTurnOff: vi.fn(),
    onChanged: vi.fn(),
  };
}

describe('ModUpdatesCard', () => {
  afterEach(() => {
    forgetUpdateRuns();
  });

  it('names three files, counts the rest, and updates all after keeping the old ones', async () => {
    const calls = backend(new Set(['v4']));
    const on = actions();
    render(<ModUpdatesCard card={cardWith()} instance={instance} held={false} {...on} />);

    expect(
      screen.getByRole('heading', { name: /Updates available for .*Fabric 26\.3.*: 5/ }),
    ).toBeInTheDocument();
    expect(screen.getByText('Mod 1')).toBeInTheDocument();
    expect(screen.queryByText('Mod 4')).not.toBeInTheDocument();
    expect(screen.getByText(/and 2 more/)).toHaveTextContent('Mod 4');

    fireEvent.click(screen.getByRole('button', { name: 'Update all' }));
    await screen.findByRole('heading', { name: /4 files updated/ });

    const kept = calls.find((c) => c.cmd === 'mods_keep_old');
    expect((kept?.args.request as MutationRequest<{ paths: string[] }>).payload.paths).toEqual([
      'mods/mod-1.jar',
      'mods/mod-2.jar',
      'mods/mod-3.jar',
      'mods/mod-4.jar',
      'mods/mod-5.jar',
    ]);
    // Kept first, then the queue takes the files one after another.
    const order = calls
      .map((c) => c.cmd)
      .filter((c) => c.startsWith('mods_') && c !== 'mods_plan' && c !== 'mods_restore_point');
    expect(order).toEqual(['mods_keep_old', 'mods_enqueue_content']);
    expect(screen.getByText(/1 file was not updated/)).toBeInTheDocument();
    expect(on.onChanged).toHaveBeenCalled();
  });

  it('waits for the game to close', () => {
    backend();
    render(<ModUpdatesCard card={cardWith()} instance={instance} held {...actions()} />);
    expect(screen.getByRole('button', { name: 'Update all' })).toBeDisabled();
    expect(screen.getByText('You can update after you close the game')).toBeInTheDocument();
  });

  it('nothing is updated when the old files cannot be kept', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === 'mods_keep_old') {
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw { code: 'INVALID_INPUT', message: 'No room.', retryable: false };
      }
      return null;
    });
    render(<ModUpdatesCard card={cardWith()} instance={instance} held={false} {...actions()} />);
    fireEvent.click(screen.getByRole('button', { name: 'Update all' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('No room.');
    expect(calls).not.toContain('mods_enqueue_content');
    expect(screen.getByRole('button', { name: 'Update all' })).toBeEnabled();
  });

  it('says why the queue did not take the update, and offers it again', async () => {
    mockIPC((cmd) => {
      if (cmd === 'mods_enqueue_content') {
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw { code: 'INVALID_INPUT', message: 'Too much is waiting.', retryable: false };
      }
      return null;
    });
    render(<ModUpdatesCard card={cardWith()} instance={instance} held={false} {...actions()} />);
    fireEvent.click(screen.getByRole('button', { name: 'Update all' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Too much is waiting.');
    expect(screen.getByRole('button', { name: 'Update all' })).toBeEnabled();
  });

  it('after an update: Play, and «Put back as it was» brings mods and worlds back', async () => {
    const calls = backend();
    const on = actions();
    render(
      <ModUpdatesCard
        card={cardWith({ updates: [], keptAt: Math.floor(Date.now() / 1000) })}
        instance={instance}
        held={false}
        {...on}
      />,
    );
    expect(screen.getByRole('heading', { name: /Fabric 26\.3.* updated/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Play' }));
    expect(on.onPlay).toHaveBeenCalledWith(instance.id);
    // Not played since: it goes back at once, worlds too.
    fireEvent.click(await screen.findByRole('button', { name: 'Put back as it was' }));
    await waitFor(() => {
      expect(on.onChanged).toHaveBeenCalled();
    });
    const undo = calls.find((c) => c.cmd === 'mods_restore_old');
    expect((undo?.args.request as MutationRequest<{ instanceId: string }>).payload).toEqual({
      instanceId: instance.id,
      worlds: true,
    });
  });

  it('asks first when a world was played in since, and can put back only the mods', async () => {
    point.changed = ['Home'];
    const calls = backend();
    render(
      <ModUpdatesCard
        card={cardWith({ updates: [], keptAt: Math.floor(Date.now() / 1000) })}
        instance={instance}
        held={false}
        {...actions()}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Put back as it was' }));
    const question = screen.getByRole('alertdialog');
    expect(question).toHaveTextContent(/Put the mods and worlds back to how/);
    expect(question).toHaveTextContent('Home');
    expect(calls.find((c) => c.cmd === 'mods_restore_old')).toBeUndefined();
    fireEvent.click(screen.getByRole('button', { name: 'Only mods' }));
    await screen.findByText(/The mods are back to how/);
    const undo = calls.find((c) => c.cmd === 'mods_restore_old');
    expect((undo?.args.request as MutationRequest<{ worlds: boolean }>).payload.worlds).toBe(false);
    point.changed = [];
  });

  it('the menu hides these versions or the installation', () => {
    backend();
    const on = actions();
    render(<ModUpdatesCard card={cardWith()} instance={instance} held={false} {...on} />);
    fireEvent.click(screen.getByRole('button', { name: /More: Updates available for/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Hide until newer versions come out' }));
    expect(on.onHide).toHaveBeenCalledWith(instance.id, 'versions');
    fireEvent.click(screen.getByRole('button', { name: /More: Updates available for/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: "Don't show mod updates in the feed" }));
    expect(on.onTurnOff).toHaveBeenCalled();
  });

  it('a title from the catalog is text, never markup', () => {
    backend();
    render(
      <ModUpdatesCard
        card={cardWith({ updates: [offer(1, '<img src=x onerror=alert(1)>')] })}
        instance={instance}
        held={false}
        {...actions()}
      />,
    );
    expect(screen.getByText('<img src=x onerror=alert(1)>')).toBeInTheDocument();
    expect(document.querySelector('img[src="x"]')).toBeNull();
  });
});

describe('PackUpdateCard', () => {
  it('opens the Mods tab when the catalog no longer has that version', async () => {
    const calls = backend();
    const on = actions();
    const pack = {
      projectId: 'fo',
      title: 'Fabulously Optimized',
      icon: null,
      fromNumber: '6.4.0',
      toVersionId: 'v650',
      toNumber: '6.5.0',
    };
    render(
      <PackUpdateCard
        card={cardWith({ updates: [], pack })}
        pack={pack}
        instance={instance}
        held={false}
        {...on}
      />,
    );
    expect(
      screen.getByRole('heading', {
        name: /A new version of the .*Fabulously Optimized.* modpack is out/,
      }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Update the modpack' }));
    await waitFor(() => {
      expect(on.onOpenMods).toHaveBeenCalledWith(instance.id);
    });
    expect(calls.find((c) => c.cmd === 'mods_versions')?.args).toMatchObject({ project: 'fo' });
  });

  it('a pack shared by a code names the code, and its version is asked by itself', async () => {
    const calls = backend();
    const on = actions();
    const pack = {
      projectId: 'room',
      title: 'Friends',
      icon: null,
      fromNumber: '',
      toVersionId: 'v2',
      toNumber: '',
      code: 'K7QM-3XRP',
    };
    render(
      <PackUpdateCard
        card={cardWith({ updates: [], pack })}
        pack={pack}
        instance={instance}
        held={false}
        {...on}
      />,
    );
    expect(screen.getByText(/From code: .K7QM-3XRP./)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Update the modpack' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'mods_version')?.args).toEqual({ version: 'v2' });
    });
    expect(calls.find((c) => c.cmd === 'mods_versions')).toBeUndefined();
  });
});
