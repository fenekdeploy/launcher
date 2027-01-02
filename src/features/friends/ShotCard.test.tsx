import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import { type ChatMessage, SHOT_PROBLEMS } from '../../lib/contracts';
import { ShotCard } from './ShotCard';
import { ShotPicker } from './ShotPicker';
import { shotFacts, shotProblemText } from './shot';

const PICTURE = 'data:image/png;base64,iVBORw0KGgo=';
const KIRA = '5d1c0a52-6a0e-4c43-9a51-1f6f3b8d2a01';
const ME = '0a1b2c3d-4e5f-4a6b-8c7d-8e9f0a1b2c00';
const ROOM = '7f000000-0000-4000-8000-000000000001';

let nextId = 100;

function shotMessage(sender: string, more: Partial<ChatMessage> = {}): ChatMessage {
  return {
    id: nextId++,
    room: ROOM,
    sender,
    kind: 'shot',
    created: 1_762_000_000,
    body: JSON.stringify({
      size: 1_900_000,
      sha256: 'a'.repeat(64),
      width: 1920,
      height: 1080,
      endpoint: 'b'.repeat(64),
    }),
    ...more,
  };
}

type Answer = (args: Record<string, unknown>) => unknown;

function backend(answers: Record<string, Answer>) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC(
    (cmd, args) => {
      const given = (args ?? {}) as Record<string, unknown>;
      calls.push({ cmd, args: given });
      const answer = answers[cmd];
      return answer === undefined ? null : answer(given);
    },
    { shouldMockEvents: true },
  );
  return calls;
}

function card(message: ChatMessage, mine = false, peer = { nick: 'Kira_Mine', online: false }) {
  const facts = shotFacts(message);
  if (facts === null) throw new Error('not a shot');
  return render(
    <ShotCard
      message={message}
      facts={facts}
      mine={mine}
      from="Kira_Mine"
      peer={peer}
      others={1}
    />,
  );
}

/** The core refuses with the bare ShotProblem word. */
function refuse(word: string): never {
  // eslint-disable-next-line @typescript-eslint/only-throw-error
  throw word;
}

afterEach(() => {
  cleanup();
});

describe('shotFacts', () => {
  it('takes only a shot message with sane numbers', () => {
    expect(shotFacts(shotMessage(KIRA))).toEqual({ size: 1_900_000, width: 1920, height: 1080 });
    expect(shotFacts({ ...shotMessage(KIRA), kind: 'call' })).toBeNull();
    for (const body of [
      'not json',
      'null',
      '[]',
      JSON.stringify({ size: 0, width: 10, height: 10 }),
      JSON.stringify({ size: 10, width: 9000, height: 10 }),
      JSON.stringify({ size: 10, width: 1.5, height: 10 }),
      JSON.stringify({ size: '10', width: 10, height: 10 }),
      JSON.stringify({ size: 10, width: 10, height: 10, pad: 'x'.repeat(2000) }),
    ]) {
      expect(shotFacts({ ...shotMessage(KIRA), body })).toBeNull();
    }
  });
});

describe('ShotCard', () => {
  it('fetches a friend’s shot, shows it, opens it and saves it only by the button', async () => {
    const calls = backend({
      shot_fetch: () => 'ready',
      shot_picture: () => PICTURE,
      shot_save: () => 'screenshot-1.png',
      shot_copy: () => null,
    });
    const message = shotMessage(KIRA);
    card(message);
    const open = await screen.findByRole('button', { name: 'Open screenshot' });
    expect(open.querySelector('img')?.getAttribute('src')).toBe(PICTURE);
    expect(screen.getByText('Screenshot from Kira_Mine')).toBeVisible();
    expect(calls.some((c) => c.cmd === 'shot_save')).toBe(false);

    fireEvent.click(open);
    const viewer = await screen.findByRole('dialog', { name: 'Screenshot from Kira_Mine' });
    fireEvent.click(within(viewer).getByRole('button', { name: 'Copy' }));
    expect(await within(viewer).findByRole('button', { name: 'Copied' })).toBeVisible();
    expect(calls.find((c) => c.cmd === 'shot_copy')?.args).toEqual({ message: message.id });
    fireEvent.click(within(viewer).getByRole('button', { name: 'Save' }));
    expect(await within(viewer).findByText('Saved: screenshot-1.png')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'shot_save')?.args).toEqual({
      message: message.id,
      title: 'Save screenshot',
      share: false,
    });
    fireEvent.click(within(viewer).getByRole('button', { name: 'Close' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
  });

  it('keeps the shown pictures within a bound of size, not only of number', async () => {
    const asked: unknown[] = [];
    backend({
      shot_fetch: () => 'ready',
      shot_picture: (args) => {
        asked.push(args['message']);
        return `data:image/png;base64,${'A'.repeat(20 * 1024 * 1024)}`;
      },
    });
    const messages = [shotMessage(KIRA), shotMessage(KIRA), shotMessage(KIRA)];
    for (const message of [...messages, ...messages.slice(2), ...messages.slice(0, 1)]) {
      card(message);
      await screen.findByRole('button', { name: 'Open screenshot' });
      cleanup();
    }
    // The last is still held; the first gave its room to it and is read again.
    const [first, second, third] = messages.map((m) => m.id);
    expect(asked).toEqual([first, second, third, first]);
  });

  it('waits for an absent sender and shows the shot when it comes', async () => {
    backend({ shot_fetch: () => 'waiting', shot_picture: () => PICTURE });
    const message = shotMessage(KIRA);
    card(message);
    expect(await screen.findByText('Will arrive when Kira_Mine is online')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Open screenshot' })).toBeNull();
    await act(async () => {
      await emit('shots://ready', { message: message.id + 1000 });
    });
    expect(screen.queryByRole('button', { name: 'Open screenshot' })).toBeNull();
    await act(async () => {
      await emit('shots://ready', { message: message.id });
    });
    expect(await screen.findByRole('button', { name: 'Open screenshot' })).toBeVisible();
  });

  it('says why a shot is not shown, and tries again only where that can help', async () => {
    let answer = 'expired';
    backend({ shot_fetch: () => refuse(answer), shot_picture: () => PICTURE });
    card(shotMessage(KIRA));
    expect(
      await screen.findByText(
        'This screenshot is no longer available. Either 7 days have passed or the sender deleted it.',
      ),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull();
    cleanup();

    answer = 'mismatch';
    card(shotMessage(KIRA));
    expect(
      await screen.findByText('This screenshot failed a check, so it’s hidden.'),
    ).toBeVisible();
    cleanup();

    answer = 'network';
    card(shotMessage(KIRA));
    const again = await screen.findByRole('button', { name: 'Try again' });
    answer = 'server';
    fireEvent.click(again);
    expect(await screen.findByText('That didn’t work. Try again.')).toBeVisible();
  });

  it('says whether my shot reached the friend', async () => {
    backend({ shot_picture: () => refuse('invalid') });
    const waiting = shotMessage(ME);
    card(waiting, true);
    expect(await screen.findByText('Will be sent when Kira_Mine is online')).toBeVisible();
    // The core keeps no copy to show: the card has no picture, and says nothing wrong.
    expect(screen.queryByRole('button', { name: 'Open screenshot' })).toBeNull();
    cleanup();

    card(shotMessage(ME), true, { nick: 'Kira_Mine', online: true });
    expect(await screen.findByText('Not received yet')).toBeVisible();
    cleanup();

    card(shotMessage(ME, { fetchedBy: [KIRA] }), true);
    expect(await screen.findByText('Delivered')).toBeVisible();
  });

  it('counts who got mine in a group', async () => {
    backend({ shot_picture: () => PICTURE });
    const message = shotMessage(ME, { fetchedBy: [KIRA] });
    const facts = shotFacts(message);
    if (facts === null) throw new Error('not a shot');
    render(<ShotCard message={message} facts={facts} mine from="Alex" peer={null} others={3} />);
    expect(await screen.findByText('1 of 3 received')).toBeVisible();
    // Mine opens without «Save»: it is already on this computer.
    fireEvent.click(await screen.findByRole('button', { name: 'Open screenshot' }));
    const viewer = await screen.findByRole('dialog', { name: 'Your screenshot' });
    expect(within(viewer).queryByRole('button', { name: 'Save' })).toBeNull();
    expect(within(viewer).queryByRole('button', { name: 'Copy' })).toBeNull();
  });

  it('says why a friend’s shot was not copied', async () => {
    backend({
      shot_fetch: () => 'ready',
      shot_picture: () => PICTURE,
      shot_copy: () => refuse('unreadable'),
    });
    card(shotMessage(KIRA));
    fireEvent.click(await screen.findByRole('button', { name: 'Open screenshot' }));
    const viewer = await screen.findByRole('dialog', { name: 'Screenshot from Kira_Mine' });
    fireEvent.click(within(viewer).getByRole('button', { name: 'Copy' }));
    expect(await within(viewer).findByText('This screenshot can’t be read.')).toBeVisible();
    expect(within(viewer).getByRole('button', { name: 'Copy' })).toBeVisible();
  });
});

describe('ShotPicker', () => {
  const gallery = {
    installations: [
      {
        instanceId: 'survival',
        screenshots: [
          { file: 'b.png', takenAt: '2026-11-08T07:00:00Z', bytes: 10, width: 10, height: 10 },
        ],
      },
      {
        instanceId: 'modded',
        screenshots: [
          { file: 'c.png', takenAt: '2026-11-08T08:00:00Z', bytes: 10, width: 10, height: 10 },
          { file: 'a.png', takenAt: '2026-11-07T08:00:00Z', bytes: 10, width: 10, height: 10 },
        ],
      },
    ],
    totalBytes: 30,
  };

  it('offers the newest shots of every installation and sends the one pressed', async () => {
    const sent = shotMessage(ME);
    const calls = backend({ list_screenshots: () => gallery, shot_send: () => sent });
    const got: ChatMessage[] = [];
    render(<ShotPicker room={ROOM} onSent={(m) => got.push(m)} />);
    fireEvent.click(screen.getByRole('button', { name: 'Send a screenshot' }));
    const panel = await screen.findByRole('dialog', { name: 'Recent screenshots' });
    const shots = await within(panel).findAllByRole('button');
    expect(shots).toHaveLength(3);
    // Newest first, across installations.
    expect(shots[0]?.querySelector('img')?.getAttribute('src')).toContain('modded/c.png');
    expect(shots[1]?.querySelector('img')?.getAttribute('src')).toContain('survival/b.png');
    fireEvent.click(shots[1] as HTMLElement);
    await waitFor(() => {
      expect(got).toEqual([sent]);
    });
    expect(calls.find((c) => c.cmd === 'shot_send')?.args).toEqual({
      room: ROOM,
      instanceId: 'survival',
      file: 'b.png',
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('says why a shot was not sent, and that there are none yet', async () => {
    backend({ list_screenshots: () => gallery, shot_send: () => refuse('notFriends') });
    render(<ShotPicker room={ROOM} onSent={() => undefined} />);
    fireEvent.click(screen.getByRole('button', { name: 'Send a screenshot' }));
    const panel = await screen.findByRole('dialog', { name: 'Recent screenshots' });
    fireEvent.click((await within(panel).findAllByRole('button'))[0] as HTMLElement);
    expect(await within(panel).findByRole('alert')).toHaveTextContent('You’re no longer friends.');
    fireEvent.keyDown(panel, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByRole('button', { name: 'Send a screenshot' })).toHaveFocus();
    cleanup();

    backend({ list_screenshots: () => ({ installations: [], totalBytes: 0 }) });
    render(<ShotPicker room={ROOM} onSent={() => undefined} />);
    fireEvent.click(screen.getByRole('button', { name: 'Send a screenshot' }));
    expect(
      await screen.findByText('No screenshots yet. Press F2 in the game to take one.'),
    ).toBeVisible();
  });
});

describe('every refusal of a screenshot', () => {
  it('says each in its own words', async () => {
    for (const problem of SHOT_PROBLEMS) {
      backend({ shot_fetch: () => refuse(problem) });
      card(shotMessage(KIRA));
      expect(await screen.findByText(shotProblemText(problem))).toBeVisible();
      cleanup();
    }
  });
});
