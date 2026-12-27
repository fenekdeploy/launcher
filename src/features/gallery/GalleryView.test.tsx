import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Dialog } from '../../components/Dialog';
import type { Gallery, Screenshot } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { iconPaths } from '../../test/icons';
import { forgetFriendsView } from '../friends/useFriends';
import { GalleryView } from './GalleryView';
import { galleryUrl } from './galleryUrl';

const survival = instanceFixture({ displayName: 'Survival' });
const modded = instanceFixture({
  id: '1f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0',
  displayName: 'Modded',
  versionId: '1.20.1',
  loader: { kind: 'fabric', version: '0.16.14' },
});

function shot(file: string, takenAt: string): Screenshot {
  return { file, takenAt, bytes: 2 * 1024 * 1024, width: 1920, height: 1080 };
}

const gallery: Gallery = {
  installations: [
    {
      instanceId: survival.id,
      screenshots: [
        shot('2026-10-03_10.00.00.png', '2026-10-03T10:00:00Z'),
        shot('2026-10-02_10.00.00.png', '2026-10-02T10:00:00Z'),
        shot('2026-10-01_10.00.00.png', '2026-10-01T10:00:00Z'),
      ],
    },
    {
      instanceId: modded.id,
      screenshots: [shot('2026-09-30_10.00.00.png', '2026-09-30T10:00:00Z')],
    },
  ],
  totalBytes: 8 * 1024 * 1024,
};

type Answers = Record<string, (args: unknown) => unknown>;

interface Options {
  instances?: (typeof survival)[];
  initialInstance?: string;
  initialShot?: string;
  initialFriend?: boolean;
  onPlay?: (id: string) => void;
  onCreate?: () => void;
  onOpenInstallation?: (id: string) => void;
}

function setup(found: Gallery = gallery, answers: Answers = {}, options: Options = {}) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    const answer = answers[cmd];
    if (answer !== undefined) return answer(args);
    if (cmd === 'list_screenshots') return found;
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return null;
  });
  const { instances = [survival, modded], ...props } = options;
  render(<GalleryView snapshot={snapshotFixture({ instances })} {...props} />);
  return calls;
}

/** The screenshots folders: what is deleted is gone from the next list. With `held`, each
 * delete waits for `finish` (or `fail`). */
function disk({ held = false } = {}) {
  let found = gallery;
  const waiting: {
    drop: () => void;
    resolve: (value: null) => void;
    reject: (e: unknown) => void;
  }[] = [];
  const answers: Answers = {
    list_screenshots: () => found,
    delete_screenshot: (args) => {
      const { instanceId, file } = (args as { request: { payload: Shown } }).request.payload;
      const drop = () => {
        found = {
          ...found,
          // As the backend lists them: an installation without screenshots is left out.
          installations: found.installations
            .map((group) =>
              group.instanceId === instanceId
                ? { ...group, screenshots: group.screenshots.filter((s) => s.file !== file) }
                : group,
            )
            .filter((group) => group.screenshots.length > 0),
        };
      };
      if (!held) {
        drop();
        return null;
      }
      return new Promise((resolve, reject) => {
        waiting.push({ drop, resolve, reject });
      });
    },
  };
  return {
    answers,
    finish() {
      const next = waiting.shift();
      next?.drop();
      next?.resolve(null);
    },
    fail(error: string) {
      waiting.shift()?.reject(error);
    },
  };
}

interface Shown {
  instanceId: string;
  file: string;
}

/** Deletes the shot the viewer shows, answering its question. */
function deleteShown() {
  fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete' }));
  fireEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Delete' }));
}

const named = (cmd: string, calls: { cmd: string; args: unknown }[]) =>
  calls.filter((c) => c.cmd === cmd);

/** Text as read: without the isolation marks, one kind of space. */
const plain = (element: Element) => element.textContent.replace(/[⁨⁩]/gu, '').replace(/\s/gu, ' ');

/** The thumbnails of the chosen installation's shots, newest first. */
async function thumbnails() {
  const all = await screen.findByRole('region', { name: 'All shots' });
  return within(all).getAllByRole('button', { name: /^Open .*screenshot from/ });
}

/** Opens the viewer on the chosen installation's newest screenshot. */
async function openFirst() {
  fireEvent.click((await thumbnails())[0] as HTMLElement);
  return screen.getByRole('dialog', { name: /Survival/ });
}

afterEach(() => {
  forgetFriendsView();
  vi.useRealTimers();
  document.documentElement.dir = 'ltr';
});

describe('GalleryView', () => {
  it('lists the installations with their shots and shows the chosen one', async () => {
    setup();
    const list = await screen.findByRole('list', { name: 'Installations' });
    const rows = within(list).getAllByRole('button');
    expect(rows.map(plain)).toEqual([
      expect.stringMatching(/^Survival3 screenshots · 6\.0 MiB/),
      expect.stringMatching(/^Modded1 screenshot · 2\.0 MiB/),
    ]);
    expect(rows[0]).toHaveAttribute('aria-current', 'true');
    expect(screen.getByText('All screenshots take up ⁨8.0 MiB⁩')).toBeVisible();
    const card = screen.getByRole('region', { name: 'Survival' });
    expect(within(card).getByText('3 screenshots')).toBeVisible();
    expect(within(card).getByRole('region', { name: 'Latest shot' })).toBeVisible();
    const images = within(await screen.findByRole('region', { name: 'All shots' }))
      .getAllByRole('listitem')
      .map((item) => item.querySelector('img')?.getAttribute('src'));
    expect(images[1]).toBe(
      `gallery://localhost/thumb/${survival.id}/2026-10-02_10.00.00.png?v=2026-10-02T10%3A00%3A00Z`,
    );

    fireEvent.click(rows[1] as HTMLElement);
    const moddedCard = screen.getByRole('region', { name: 'Modded' });
    expect(within(moddedCard).getByText('1 screenshot')).toBeVisible();
    expect(await thumbnails()).toHaveLength(1);
  });

  it('opens on the installation asked for', async () => {
    setup(gallery, {}, { initialInstance: modded.id });
    expect(await screen.findByRole('region', { name: 'Modded' })).toBeVisible();
    expect(await thumbnails()).toHaveLength(1);
  });

  it('shows one screenshot at a time and opens, reveals or deletes it', async () => {
    const calls = setup();
    const viewer = await openFirst();
    expect(within(viewer).getByText('1 of 3')).toBeVisible();
    expect(within(viewer).getByText(/1920 × 1080/)).toBeVisible();
    // At the first shot Previous does nothing, but keeps a focus it has.
    const previous = within(viewer).getByRole('button', { name: 'Previous' });
    expect(previous).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(previous);
    expect(within(viewer).getByText('1 of 3')).toBeVisible();

    fireEvent.keyDown(viewer, { key: 'ArrowRight' });
    expect(screen.getByText('2 of 3')).toBeVisible();
    // The strip marks the shot shown and moves to another.
    const strip = within(viewer).getByRole('list', { name: 'All shots' });
    expect(within(strip).getAllByRole('button')[1]).toHaveAttribute('aria-current', 'true');
    fireEvent.click(within(strip).getAllByRole('button')[2] as HTMLElement);
    expect(screen.getByText('3 of 3')).toBeVisible();
    fireEvent.click(within(strip).getAllByRole('button')[1] as HTMLElement);

    fireEvent.click(screen.getByRole('button', { name: 'Show in folder' }));
    await waitFor(() => {
      expect(named('open_screenshot', calls)[0]?.args).toMatchObject({
        request: {
          payload: { instanceId: survival.id, file: '2026-10-02_10.00.00.png', reveal: true },
        },
      });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open in image viewer' }));
    await waitFor(() => {
      expect(named('open_screenshot', calls)[1]?.args).toMatchObject({
        request: { payload: { reveal: false } },
      });
    });

    fireEvent.click(within(viewer).getByRole('button', { name: 'Delete' }));
    const question = screen.getByRole('alertdialog');
    expect(within(question).getByText(/Delete this screenshot\?/)).toBeVisible();
    expect(named('delete_screenshot', calls)).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Delete' }));
    await waitFor(() => {
      expect(named('delete_screenshot', calls)[0]?.args).toMatchObject({
        request: { payload: { instanceId: survival.id, file: '2026-10-02_10.00.00.png' } },
      });
    });
    expect(await screen.findByText('Screenshot deleted.')).toBeVisible();
    // The next screenshot is shown after a delete.
    expect(screen.getByText(/2026-10-01_10\.00\.00\.png/)).toBeVisible();

    // Keys work without focus inside the viewer: the focused button is gone.
    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('opens the newest shot from its card, here or in the image viewer', async () => {
    const calls = setup();
    const latest = await screen.findByRole('region', { name: 'Latest shot' });
    fireEvent.click(within(latest).getByRole('button', { name: 'In image viewer' }));
    await waitFor(() => {
      expect(named('open_screenshot', calls)[0]?.args).toMatchObject({
        request: {
          payload: { instanceId: survival.id, file: '2026-10-03_10.00.00.png', reveal: false },
        },
      });
    });
    fireEvent.click(within(latest).getByRole('button', { name: 'Open' }));
    expect(within(screen.getByRole('dialog')).getByText('1 of 3')).toBeVisible();
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Close' }));

    // The trash button, in the danger color, opens the viewer with its question asked.
    const trash = within(latest).getByRole('button', { name: 'Delete' });
    expect(trash).toHaveClass('danger');
    expect(trash).toHaveAttribute('title', 'Delete');
    fireEvent.click(trash);
    const question = screen.getByRole('alertdialog');
    expect(within(question).getByText(/Delete this screenshot\?/)).toBeVisible();
    expect(named('delete_screenshot', calls)).toHaveLength(0);
  });

  it('opens the screenshots folder of the installation', async () => {
    const calls = setup();
    const card = await screen.findByRole('region', { name: 'Survival' });
    fireEvent.click(within(card).getByRole('button', { name: 'Folder' }));
    await waitFor(() => {
      expect(named('open_instance_folder', calls)[0]?.args).toMatchObject({
        request: { payload: { instanceId: survival.id, folder: 'screenshots' } },
      });
    });
  });

  it('leaves its keys to a dialog over it', async () => {
    setup();
    await openFirst();
    // A question that opened by itself (a download on a metered connection).
    function Question() {
      const [open, setOpen] = useState(true);
      return open ? (
        <Dialog
          title="Download?"
          onClose={() => {
            setOpen(false);
          }}
        >
          <button type="button">Download</button>
        </Dialog>
      ) : null;
    }
    render(<Question />);
    fireEvent.keyDown(document.body, { key: 'ArrowRight' });
    expect(screen.getByText('1 of 3')).toBeVisible();
    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: 'Download?' })).toBeNull();
    expect(screen.getByRole('dialog', { name: /Survival/ })).toBeVisible();
  });

  it('puts the shots under their day, or in a grid with their dates', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(2026, 9, 3, 12, 0));
    const at = (day: number, hour = 10) => new Date(2026, 9, day, hour, 0).toISOString();
    setup({
      installations: [
        {
          instanceId: survival.id,
          screenshots: [
            shot('a.png', at(3, 11)),
            shot('b.png', at(3)),
            shot('c.png', at(2)),
            shot('d.png', at(1)),
          ],
        },
      ],
      totalBytes: 8 * 1024 * 1024,
    });
    const all = await screen.findByRole('region', { name: 'All shots' });
    const days = within(all).getAllByRole('list');
    expect(days.map((day) => day.getAttribute('aria-label'))).toEqual([
      'Today · 2 shots',
      'Yesterday · 1 shot',
      'October 1 · 1 shot',
    ]);
    expect([...(days[0]?.querySelectorAll('li span') ?? [])].map(plain)).toEqual([
      '11:00 AM',
      '10:00 AM',
    ]);

    fireEvent.click(within(all).getByRole('radio', { name: 'Grid' }));
    const grid = within(all).getByRole('list', { name: 'All shots' });
    expect([...grid.querySelectorAll('li span')].map(plain)).toEqual([
      'Today, 11:00 AM',
      'Today, 10:00 AM',
      'Yesterday, 10:00 AM',
      'October 1',
    ]);
  });

  it('keeps the focus on Open and Show in folder while they go', async () => {
    const calls = setup(gallery, { open_screenshot: () => new Promise(() => undefined) });
    const viewer = await openFirst();
    const reveal = within(viewer).getByRole('button', { name: 'Show in folder' });
    reveal.focus();
    fireEvent.click(reveal);
    await waitFor(() => {
      expect(reveal).toHaveAttribute('aria-disabled', 'true');
    });
    expect(reveal).toHaveFocus();
    expect(reveal).toBeEnabled();
    fireEvent.click(reveal);
    fireEvent.click(within(viewer).getByRole('button', { name: 'Open in image viewer' }));
    expect(named('open_screenshot', calls)).toHaveLength(1);
  });

  it('closes only the question on Escape and gives the focus back to Delete', async () => {
    setup();
    const viewer = await openFirst();
    fireEvent.click(within(viewer).getByRole('button', { name: 'Delete' }));
    const question = screen.getByRole('alertdialog');
    fireEvent.keyDown(question, { key: 'Escape' });
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(screen.getByRole('dialog', { name: /Survival/ })).toBeVisible();
    await waitFor(() => {
      expect(within(viewer).getByRole('button', { name: 'Delete' })).toHaveFocus();
    });
  });

  it('gives the focus back to the thumbnail of the screenshot it showed last', async () => {
    setup();
    const viewer = await openFirst();
    fireEvent.keyDown(viewer, { key: 'ArrowRight' });
    expect(within(viewer).getByText('2 of 3')).toBeVisible();
    fireEvent.click(within(viewer).getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    const shown = await thumbnails();
    await waitFor(() => {
      expect(shown[1]).toHaveFocus();
    });
  });

  it('moves along the reading direction and leaves keys typed in a field alone', async () => {
    setup();
    document.documentElement.dir = 'rtl';
    const viewer = await openFirst();
    fireEvent.keyDown(viewer, { key: 'ArrowLeft' });
    expect(within(viewer).getByText('2 of 3')).toBeVisible();
    fireEvent.keyDown(viewer, { key: 'ArrowRight' });
    expect(within(viewer).getByText('1 of 3')).toBeVisible();
    // A field outside the viewer: the Ctrl K palette's.
    const field = document.createElement('input');
    document.body.append(field);
    try {
      fireEvent.keyDown(field, { key: 'ArrowLeft' });
      expect(within(viewer).getByText('1 of 3')).toBeVisible();
    } finally {
      field.remove();
    }
  });

  it('stays closed when it is closed while a delete goes', async () => {
    let finish: (value: null) => void = () => undefined;
    setup(gallery, {
      delete_screenshot: () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    });
    const viewer = await openFirst();
    fireEvent.click(within(viewer).getByRole('button', { name: 'Delete' }));
    fireEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Delete' }),
    );
    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    finish(null);
    expect(await screen.findByText('Screenshot deleted.')).toBeVisible();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('looks for screenshots again when a game ends', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return cmd === 'list_screenshots' ? gallery : null;
    });
    const running = snapshotFixture({
      instances: [survival, modded],
      activeOperation: { kind: 'launch', instanceId: survival.id, operationId: 'op-9' },
    });
    const { rerender } = render(<GalleryView snapshot={running} />);
    expect(await thumbnails()).toHaveLength(3);
    const before = calls.filter((cmd) => cmd === 'list_screenshots').length;
    rerender(<GalleryView snapshot={snapshotFixture({ instances: [survival, modded] })} />);
    await waitFor(() => {
      expect(calls.filter((cmd) => cmd === 'list_screenshots')).toHaveLength(before + 1);
    });
  });

  it('gives the focus to the title when the only shot shown is deleted', async () => {
    const files = disk();
    // The list after the delete comes when the test says, so the focus is seen before it.
    let listed = 0;
    let release: () => void = () => undefined;
    const list = files.answers.list_screenshots;
    setup(
      gallery,
      {
        ...files.answers,
        list_screenshots: (args) =>
          ++listed === 1
            ? list?.(args)
            : new Promise((resolve) => {
                release = () => {
                  resolve(list?.(args));
                };
              }),
      },
      { initialInstance: modded.id },
    );
    fireEvent.click((await thumbnails())[0] as HTMLElement);
    deleteShown();
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    // Not the thumbnail of the shot deleted, which goes with the list.
    const title = screen.getByRole('heading', { name: 'Screenshots' });
    expect(title).toHaveFocus();
    release();
    expect(await screen.findByRole('heading', { name: 'Take your first shot' })).toBeVisible();
    expect(title).toHaveFocus();
  });

  it('hands the focus on to the next thumbnail when closed while a delete goes', async () => {
    const files = disk({ held: true });
    setup(gallery, files.answers);
    const viewer = await openFirst();
    fireEvent.keyDown(viewer, { key: 'ArrowRight' });
    deleteShown();
    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    files.finish();
    await waitFor(async () => {
      expect(await thumbnails()).toHaveLength(2);
    });
    await waitFor(async () => {
      expect((await thumbnails())[1]).toHaveFocus();
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('keeps the shot of a viewer opened again while a delete went', async () => {
    const files = disk({ held: true });
    setup(gallery, files.answers);
    const viewer = await openFirst();
    fireEvent.keyDown(viewer, { key: 'ArrowRight' });
    deleteShown();
    fireEvent.keyDown(document.body, { key: 'Escape' });
    await openFirst();
    files.finish();
    const reopened = screen.getByRole('dialog', { name: /Survival/ });
    expect(await within(reopened).findByText('1 of 2')).toBeVisible();
    expect(within(reopened).getByRole('status')).toHaveTextContent('Screenshot deleted.');
  });

  it('says on the page that a delete failed after the viewer closed', async () => {
    const files = disk({ held: true });
    setup(gallery, files.answers);
    await openFirst();
    deleteShown();
    fireEvent.keyDown(document.body, { key: 'Escape' });
    files.fail('The file is in use.');
    expect(await screen.findByRole('alert')).toHaveTextContent('The file is in use.');
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(await thumbnails()).toHaveLength(3);
  });

  it('says a second delete again, and not once more on the page after closing', async () => {
    const files = disk({ held: true });
    setup(gallery, files.answers);
    await openFirst();
    deleteShown();
    files.finish();
    const status = () => within(screen.getByRole('dialog')).getByRole('status');
    await waitFor(() => {
      expect(status()).toHaveTextContent('Screenshot deleted.');
    });
    expect(within(screen.getByRole('dialog')).getByText('1 of 2')).toBeVisible();
    // Emptied while the next one goes, so the same words are read out again.
    deleteShown();
    expect(status()).toHaveTextContent('');
    files.finish();
    await waitFor(() => {
      expect(status()).toHaveTextContent('Screenshot deleted.');
    });
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByText('Screenshot deleted.')).toBeNull();
  });

  it('forgets what the buttons of another shot did', async () => {
    setup(gallery, {
      open_screenshot: () => {
        throw new Error('No program opens this file.');
      },
    });
    const viewer = await openFirst();
    fireEvent.click(within(viewer).getByRole('button', { name: 'Open in image viewer' }));
    expect(await within(viewer).findByRole('alert')).toHaveTextContent(
      'No program opens this file.',
    );
    fireEvent.keyDown(viewer, { key: 'ArrowRight' });
    expect(within(viewer).getByText('2 of 3')).toBeVisible();
    expect(within(viewer).queryByRole('alert')).toBeNull();
  });

  it('offers only Play for a first shot: Install and Repair stay on the launch bar', async () => {
    const onPlay = vi.fn();
    const fresh = instanceFixture({
      id: '3a2b1c0d-4b5a-4978-8796-a5b4c3d2e1f0',
      displayName: 'Fresh',
      health: 'not_installed',
    });
    const broken = instanceFixture({
      id: '4b3c2d1e-4b5a-4978-8796-a5b4c3d2e1f0',
      displayName: 'Broken',
      health: 'repair_required',
    });
    setup(gallery, {}, { instances: [fresh, broken, survival], onPlay });
    const primaries = async (name: string) =>
      within(
        within(await screen.findByRole('region', { name })).getByRole('region', {
          name: 'Take your first shot',
        }),
      )
        .queryAllByRole('button')
        .filter((button) => button.classList.contains('primary'));

    expect(await primaries('Fresh')).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: /Broken/ }));
    expect(await primaries('Broken')).toHaveLength(0);
    expect(onPlay).not.toHaveBeenCalled();
  });

  it('says how to take the first shot and shows the other installations’ ones', async () => {
    const onPlay = vi.fn();
    const empty = instanceFixture({
      id: '2f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0',
      displayName: 'Empty',
      health: 'ready',
    });
    setup(gallery, {}, { instances: [empty, survival, modded], onPlay });
    const card = await screen.findByRole('region', { name: 'Empty' });
    expect(within(card).getByText('No shots')).toBeVisible();
    const first = within(card).getByRole('region', { name: 'Take your first shot' });
    const play = within(first).getByRole('button', { name: 'Play' });
    expect(play.querySelector('svg')?.innerHTML).toBe(iconPaths('play'));
    fireEvent.click(play);
    expect(onPlay).toHaveBeenCalledExactlyOnceWith(empty.id);

    const others = within(card).getByRole('region', {
      name: 'Latest shots from other installations',
    });
    const shots = within(others).getAllByRole('button', { name: /screenshot from/ });
    expect(shots).toHaveLength(4);
    expect(shots[3]).toHaveAccessibleName(/Modded/);
    fireEvent.click(within(others).getByRole('button', { name: /Survival.* · 3/ }));
    expect(await screen.findByRole('region', { name: 'Survival' })).toBeVisible();

    // A shot of another installation opens there.
    const list = screen.getByRole('list', { name: 'Installations' });
    fireEvent.click(within(list).getAllByRole('button')[0] as HTMLElement);
    const again = within(
      await screen.findByRole('region', { name: 'Latest shots from other installations' }),
    ).getAllByRole('button', { name: /screenshot from/ });
    fireEvent.click(again[3] as HTMLElement);
    expect(await screen.findByRole('dialog', { name: /Modded/ })).toBeVisible();
    expect(screen.getByRole('region', { name: 'Modded' })).toBeVisible();
  });

  it('shows examples while no installation has shots', async () => {
    setup({ installations: [], totalBytes: 0 });
    const card = await screen.findByRole('region', { name: 'Survival' });
    expect(
      await within(card).findByRole('heading', { name: 'Take your first shot' }),
    ).toBeVisible();
    const examples = within(card).getByRole('region', { name: 'Here’s what it’ll look like' });
    expect(within(examples).getAllByText('Example')).toHaveLength(5);
    expect(
      within(examples).getByText('Examples: shots by Xbox México, licensed CC BY 3.0'),
    ).toBeVisible();
    expect(screen.queryByText(/All screenshots take up/)).toBeNull();
    // An example opens big, turns to the next and gives the focus back on closing.
    const second = within(examples).getByRole('button', { name: 'Open example 2 of 6' });
    second.focus();
    fireEvent.click(second);
    const viewer = await screen.findByRole('dialog', { name: 'Here’s what it’ll look like' });
    expect(within(viewer).getByText('2 of 6')).toBeVisible();
    fireEvent.click(within(viewer).getByRole('button', { name: 'Next' }));
    expect(within(viewer).getByText('3 of 6')).toBeVisible();
    expect(within(viewer).getByRole('button', { name: 'Open example 3 of 6' })).toHaveAttribute(
      'aria-current',
      'true',
    );
    fireEvent.click(within(viewer).getByRole('button', { name: 'Close' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(second).toHaveFocus();
  });

  it('shows the way to the first installation while there is none', async () => {
    const onCreate = vi.fn();
    setup({ installations: [], totalBytes: 0 }, {}, { instances: [], onCreate });
    const start = await screen.findByRole('region', {
      name: 'Your screenshots will show up here',
    });
    expect(within(start).getAllByRole('listitem')).toHaveLength(3);
    fireEvent.click(within(start).getByRole('button', { name: 'New installation' }));
    expect(onCreate).toHaveBeenCalledOnce();
    expect(screen.getByRole('heading', { name: 'Taking shots' })).toBeVisible();
    expect(screen.getByRole('region', { name: 'Here’s what it’ll look like' })).toBeVisible();
  });

  it('builds the Windows address of the protocol', () => {
    const agent = navigator.userAgent;
    Object.defineProperty(navigator, 'userAgent', {
      value: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)',
      configurable: true,
    });
    try {
      expect(galleryUrl('full', survival.id, shot('a b.png', 't'))).toBe(
        `http://gallery.localhost/full/${survival.id}/a%20b.png?v=t`,
      );
    } finally {
      Object.defineProperty(navigator, 'userAgent', { value: agent, configurable: true });
    }
  });

  it('copies a shot from the viewer, by its button or Ctrl+C, and the newest from its card', async () => {
    const calls = setup();
    const viewer = await openFirst();
    const copied = () => named('copy_screenshot', calls).map((c) => c.args);
    fireEvent.click(within(viewer).getByRole('button', { name: 'Copy' }));
    await waitFor(() => {
      expect(copied()[0]).toMatchObject({
        request: { payload: { instanceId: survival.id, file: '2026-10-03_10.00.00.png' } },
      });
    });
    expect(await within(viewer).findByRole('button', { name: 'Copied' })).toBeVisible();
    expect(within(viewer).getByRole('status')).toHaveTextContent('Copied');

    // «Copied» was said for that shot, not for the next one.
    fireEvent.keyDown(viewer, { key: 'ArrowRight' });
    expect(within(viewer).getByRole('button', { name: 'Copy' })).toBeVisible();
    fireEvent.keyDown(document.body, { key: 'c', ctrlKey: true });
    await waitFor(() => {
      expect(copied()[1]).toMatchObject({
        request: { payload: { file: '2026-10-02_10.00.00.png' } },
      });
    });

    // Selected text is left to the system's own copy; other keys copy nothing.
    const selection = vi.spyOn(window, 'getSelection').mockReturnValue({
      toString: () => 'some words',
    } as Selection);
    fireEvent.keyDown(document.body, { key: 'c', ctrlKey: true });
    selection.mockRestore();
    fireEvent.keyDown(document.body, { key: 'c' });
    fireEvent.keyDown(document.body, { key: 'c', ctrlKey: true, shiftKey: true });
    expect(copied()).toHaveLength(2);

    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    // Without the viewer Ctrl+C is the page's: nothing is copied.
    fireEvent.keyDown(document.body, { key: 'c', ctrlKey: true });
    expect(copied()).toHaveLength(2);
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await waitFor(() => {
      expect(copied()[2]).toMatchObject({
        request: { payload: { file: '2026-10-03_10.00.00.png' } },
      });
    });
  });

  it('sends a shot to a friend through the core, with no site link', async () => {
    const me = { id: '00000000-0000-4000-8000-000000000000', nick: 'Alex' };
    const kira = { id: '10000000-0000-4000-8000-000000000001', nick: 'Kira_Mine' };
    const calls = setup(gallery, {
      friends_state: () => ({
        signedIn: true,
        connected: true,
        me,
        friends: [{ ...kira, at: 0, online: true, playing: null }],
        incoming: [],
        outgoing: [],
        blocked: [],
        rooms: [],
        unread: 0,
        visible: true,
        sanction: null,
        problem: null,
      }),
      friends_open_direct: () => 'room-of-kira',
      shot_send: (args) => ({
        id: 7,
        room: (args as { room: string }).room,
        sender: me.id,
        body: '{}',
        kind: 'shot',
        created: 0,
      }),
      skins_heads: () => ({}),
    });
    const viewer = await openFirst();
    fireEvent.click(within(viewer).getByRole('button', { name: 'To a friend' }));
    const panel = await screen.findByRole('dialog', { name: 'Send screenshot' });
    expect(within(panel).queryByRole('link')).toBeNull();
    expect(
      within(panel).getByText(
        'The screenshot stays on this computer for up to 7 days until your friend gets it.',
      ),
    ).toBeVisible();
    fireEvent.click(await within(panel).findByRole('button', { name: 'Send to Kira_Mine' }));
    await waitFor(() => {
      expect(named('shot_send', calls).map((c) => c.args)).toEqual([
        { room: 'room-of-kira', instanceId: survival.id, file: '2026-10-03_10.00.00.png' },
      ]);
    });
    expect(named('friends_send', calls)).toEqual([]);
  });

  it('opens the shot the game asked for with its friends window, and sends nothing by itself', async () => {
    const calls = setup(
      gallery,
      { friends_state: () => null, skins_heads: () => ({}) },
      {
        initialInstance: survival.id,
        initialShot: '2026-10-02_10.00.00.png',
        initialFriend: true,
      },
    );
    const panel = await screen.findByRole('dialog', { name: 'Send screenshot' });
    expect(within(panel).getByText('2026-10-02_10.00.00.png')).toBeVisible();
    const viewer = screen.getByRole('dialog', { name: /Survival/ });
    expect(within(viewer).getByRole('button', { name: 'To a friend' })).toHaveAttribute(
      'aria-expanded',
      'true',
    );
    expect(named('shot_send', calls)).toEqual([]);
    // Moving on to another shot does not open its window.
    fireEvent.keyDown(panel, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Send screenshot' })).toBeNull();
    });
    fireEvent.keyDown(viewer, { key: 'ArrowRight' });
    expect(await within(viewer).findByRole('button', { name: 'To a friend' })).toHaveAttribute(
      'aria-expanded',
      'false',
    );
    expect(screen.queryByRole('dialog', { name: 'Send screenshot' })).toBeNull();
    // Nor does coming back to the shot.
    fireEvent.keyDown(viewer, { key: 'ArrowLeft' });
    expect(await within(viewer).findByText(/10\.00\.00\.png|Oct 2/)).toBeVisible();
    expect(screen.queryByRole('dialog', { name: 'Send screenshot' })).toBeNull();
  });

  it('says why a shot could not be copied', async () => {
    setup(gallery, {
      copy_screenshot: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
        throw {
          code: 'INTERNAL',
          message: 'The picture could not be put on the clipboard.',
        };
      },
    });
    const viewer = await openFirst();
    fireEvent.click(within(viewer).getByRole('button', { name: 'Copy' }));
    expect(
      await within(viewer).findByText('The picture could not be put on the clipboard.'),
    ).toBeVisible();
    expect(within(viewer).getByRole('button', { name: 'Copy' })).toBeVisible();
  });
});
