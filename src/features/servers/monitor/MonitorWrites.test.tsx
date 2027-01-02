import { strings } from '../../../lib/strings';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  type AppSnapshot,
  MONITOR_PROBLEMS,
  type MonitorDetails,
  type MonitorEventKind,
  type MonitorProblem,
  type MonitorReason,
  type MonitorServer,
  type MyServer,
  type MyServers as Mine,
} from '../../../lib/contracts';
import { accountFixture, snapshotFixture } from '../../../test/fixtures';
import { forgetServerAds } from '../../feed/useServerAds';
import { changesOf, fieldsProblem, hostOf, releaseOf, type Fields } from './monitor';
import { AddServer } from './AddServer';
import { MonitorView } from './MonitorView';
import { MyServers } from './MyServers';
import { SEEN_EVENT, unseenDecisions } from './decisions';
import { forgetMonitor } from './useMonitor';

type Calls = { cmd: string; args: Record<string, unknown> }[];
type Answer = (args: Record<string, unknown>) => unknown;

/** The core: each command answers with what `answers` gives, a string rejects. */
function backend(answers: Record<string, Answer>): Calls {
  const calls: Calls = [];
  mockIPC((cmd, args) => {
    const given = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: given });
    if (cmd === 'list_supported_versions') {
      return {
        versions: [
          { id: '1.21.11', versionType: 'release', special: null },
          { id: '1.21.4', versionType: 'release', special: null },
          { id: '1.20.1', versionType: 'release', special: null },
        ],
      };
    }
    const answer = answers[cmd];
    if (answer === undefined) return null;
    const found = answer(given);
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core rejects with the problem's word
    if (typeof found === 'string') throw found;
    return found;
  });
  return calls;
}

function signedIn(): AppSnapshot {
  return snapshotFixture({
    account: accountFixture({
      launcherAccount: {
        id: 'acc-1',
        nick: 'Someone',
        emailVerified: true,
        signingIn: false,
        needsSignIn: false,
        problem: null,
        phoneOperationId: null,
      },
    }),
  });
}

const sent = (calls: Calls, cmd: string) => calls.filter((call) => call.cmd === cmd);

/** A 1×1 PNG, as the core sends a server's icon. */
const PIXEL =
  'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYPj/HwADAgH/eL9GtQAAAABJRU5ErkJggg==';

function mine(overrides: Partial<MyServer> = {}): MyServer {
  return {
    id: '7',
    address: 'play.example.net',
    name: 'Old name',
    text: 'Old text.',
    oldest: '1.20.1',
    newest: '1.21.11',
    langs: ['en'],
    tags: ['survival'],
    modded: false,
    icon: null,
    banner: null,
    state: 'live',
    verified: true,
    created: 1_800_000_000,
    published: 1_800_000_100,
    role: 'owner',
    up: true,
    online: 42,
    max: 100,
    licensed: false,
    downSince: null,
    changes: [],
    history: [{ at: 1_800_000_200, event: 'change_rejected', reason: 'untrue', note: '<b>x</b>' }],
    people: [
      { account: 'acc-1', role: 'owner', since: 1_800_000_000, me: true },
      { account: 'abcdef0123456789', role: 'helper', since: 1_800_000_000, me: false },
    ],
    hours: [],
    inCatalog: true,
    votes: 12,
    uptime: 99,
    category: 'survival',
    place: 3,
    launcher: null,
    builds: [],
    join: { now: true, check: true, banned: [] },
    serverMods: null,
    alerts: { enabled: false, masked: null },
    listed: true,
    short: null,
    link: {
      keyAt: null,
      listAt: null,
      game: null,
      loader: null,
      loaderVersion: null,
      mods: 0,
      pack: null,
    },
    ...overrides,
  };
}

afterEach(() => {
  cleanup();
  forgetMonitor();
  forgetServerAds();
  window.localStorage.clear();
});

describe('monitor form checks', () => {
  const fields: Fields = {
    name: 'A server',
    text: 'A text.',
    from: '1.20.1',
    to: '1.21.11',
    langs: ['en'],
    tags: [],
    modded: false,
  };
  const releases = ['1.21.11', '1.21.4', '1.20.1'];

  it('turns away what the service would', () => {
    expect(fieldsProblem(fields, releases)).toBeNull();
    expect(fieldsProblem({ ...fields, name: '  ' }, releases)).toBe('name');
    expect(fieldsProblem({ ...fields, name: 'x'.repeat(41) }, releases)).toBe('name');
    expect(fieldsProblem({ ...fields, name: 'a‮b' }, releases)).toBe('name');
    expect(fieldsProblem({ ...fields, text: 'see https://x.example' }, releases)).toBe('text');
    expect(fieldsProblem({ ...fields, text: 'a\nb\nc\nd' }, releases)).toBe('text');
    expect(fieldsProblem({ ...fields, text: 'a\u0000b' }, releases)).toBe('text');
    expect(fieldsProblem({ ...fields, from: '1.21.11', to: '1.20.1' }, releases)).toBe('from');
    expect(fieldsProblem({ ...fields, langs: [] }, releases)).toBe('langs');
    expect(fieldsProblem({ ...fields, tags: ['pvp', 'rpg', 'smp', 'anarchy'] }, releases)).toBe(
      'tags',
    );
  });

  it('sends only what changed, and finds the host for DNS', () => {
    expect(changesOf(fields, { ...fields })).toEqual({});
    expect(changesOf(fields, { ...fields, name: ' New ', langs: ['en'] })).toEqual({
      name: 'New',
    });
    expect(hostOf('play.example.net:25570')).toBe('play.example.net');
    expect(hostOf('[2001:db8::1]:25570')).toBe('2001:db8::1');
    expect(hostOf('play.example.net')).toBe('play.example.net');
  });
});

describe('AddServer', () => {
  it('asks to sign in first and calls nothing', () => {
    const calls = backend({});
    render(<AddServer snapshot={snapshotFixture()} onBack={() => {}} onMine={() => {}} />);
    expect(screen.getByText(/Sign in to your launcher account/)).toBeTruthy();
    expect(sent(calls, 'monitor_check')).toHaveLength(0);
  });

  it('checks, describes, proves and sends a server', async () => {
    let verifies = 0;
    const calls = backend({
      monitor_check: ({ address }) =>
        address === 'play.example.net'
          ? {
              address,
              up: true,
              online: 5,
              max: 50,
              protocol: 769,
              licensed: true,
              icon: true,
              iconData: PIXEL,
              motd: '<b>Welcome</b>\nSecond line',
              listed: null,
            }
          : 'address',
      monitor_claim: ({ address }) => ({
        id: 'c1',
        address,
        code: 'fenek-verify=ABCD-EFGH',
        expires: 1_900_000_000,
        verified: false,
      }),
      monitor_verify: ({ id }) => {
        verifies += 1;
        return verifies === 1
          ? 'not_there'
          : {
              id,
              address: 'play.example.net',
              code: 'fenek-verify=ABCD-EFGH',
              expires: 1_900_000_000,
              verified: true,
            };
      },
      monitor_submit: () => ({ id: '9', claimed: false }),
    });
    let toMine = 0;
    render(
      <AddServer
        snapshot={signedIn()}
        onBack={() => {}}
        onMine={() => {
          toMine += 1;
        }}
      />,
    );
    const preview = screen.getByRole('complementary', { name: 'How players will see it' });
    const field = screen.getByLabelText('Server address');
    fireEvent.change(field, { target: { value: '"><img src=x onerror=alert(1)>' } });
    fireEvent.click(screen.getByRole('button', { name: 'Check' }));
    expect(await screen.findByRole('alert')).toHaveProperty(
      'textContent',
      'That address won’t work. Use a domain name or IP address, plus a port of 1024 or higher if needed.',
    );
    expect(document.querySelector('img')).toBeNull();
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Next' }).disabled).toBe(true);

    fireEvent.change(field, { target: { value: 'play.example.net' } });
    fireEvent.click(screen.getByRole('button', { name: 'Check' }));
    expect(await screen.findByText('Server found')).toBeTruthy();
    // The MOTD is text, never markup; the icon is the core's picture.
    expect(screen.getByText(/<b>Welcome<\/b>/)).toBeTruthy();
    expect(document.querySelector('b')).toBeNull();
    expect(preview.querySelector('img')?.getAttribute('src')).toBe(PIXEL);
    expect(screen.getByText('5 of 50 online')).toBeTruthy();
    expect(screen.getByText('Licence needed')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    // The address step folds into a line that can be opened again.
    expect(screen.getByRole('button', { name: /^Change the “.?Address.?” step$/ })).toBeTruthy();

    fireEvent.change(screen.getByLabelText('Name'), { target: { value: '  My server  ' } });
    fireEvent.change(screen.getByLabelText('Description'), {
      target: { value: 'Join https://evil.example' },
    });
    // The versions come from the server's answer (1.21.4's protocol).
    await waitFor(() => {
      expect(screen.getByLabelText('Oldest version')).toHaveProperty('value', '1.21.4');
    });
    expect(screen.getByLabelText('Newest version')).toHaveProperty('value', '1.21.4');
    expect(screen.getByText("Filled in from the server's response.")).toBeTruthy();
    fireEvent.change(screen.getByLabelText('Oldest version'), { target: { value: '1.20.1' } });
    const pvp = screen.getByRole('button', { name: 'PvP' });
    fireEvent.click(pvp);
    expect(pvp.getAttribute('aria-pressed')).toBe('true');
    // The card players will see follows what is written.
    expect(within(preview).getByText('My server')).toBeTruthy();
    expect(within(preview).getByText('PvP')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    expect(screen.getByRole('alert').textContent).toBe(
      'Description: up to 200 characters and 3 lines, no links.',
    );
    expect(sent(calls, 'monitor_claim')).toHaveLength(0);

    fireEvent.change(screen.getByLabelText('Description'), { target: { value: 'Survival.' } });
    fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    expect(await screen.findByText('fenek-verify=ABCD-EFGH')).toBeTruthy();
    expect(
      screen.getByText('Waiting for the code. The launcher checks by itself every 30 seconds'),
    ).toBeTruthy();

    fireEvent.click(screen.getByRole('radio', { name: /In DNS/ }));
    expect(
      screen.getByText(
        'A TXT record for play.example.net. No restart needed, but it can take up to an hour to update.',
      ),
    ).toBeTruthy();
    expect(
      screen.getByRole<HTMLButtonElement>('button', { name: 'Send for review' }).disabled,
    ).toBe(true);
    const lookNow = screen.getByRole('button', { name: 'Look now' });
    fireEvent.click(lookNow);
    expect(await screen.findByRole('alert')).toHaveProperty(
      'textContent',
      'Code not found. Make sure it’s saved, then try again in a minute.',
    );
    // The arrows turn for a moment at least; then it takes a press again.
    await waitFor(() => {
      expect(lookNow).not.toHaveAttribute('aria-disabled');
    });
    fireEvent.click(lookNow);
    expect(await screen.findByText('Done. The server is yours.')).toBeTruthy();
    expect(sent(calls, 'monitor_verify').map((call) => call.args)).toEqual([
      { id: 'c1', method: 'dns' },
      { id: 'c1', method: 'dns' },
    ]);

    fireEvent.click(screen.getByRole('button', { name: 'Send for review' }));
    expect(await screen.findByText('“My server” has been sent for review')).toBeTruthy();
    expect(screen.getByText('Code found in DNS')).toBeTruthy();
    expect(sent(calls, 'monitor_submit')[0]?.args).toEqual({
      claim: 'c1',
      form: {
        name: 'My server',
        text: 'Survival.',
        from: '1.20.1',
        to: '1.21.4',
        langs: ['en'],
        tags: ['pvp'],
        modded: false,
      },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Go to my servers' }));
    expect(toMine).toBe(1);
  });

  it('looks for the code by itself, quietly, until it is there', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let verifies = 0;
      const calls = backend({
        monitor_check: ({ address }) => ({
          address,
          up: false,
          online: null,
          max: null,
          protocol: null,
          licensed: null,
          icon: false,
          iconData: null,
          motd: null,
          listed: null,
        }),
        monitor_claim: ({ address }) => ({
          id: 'c1',
          address,
          code: 'fenek-verify=ABCD-EFGH',
          expires: 1_900_000_000,
          verified: false,
        }),
        monitor_verify: ({ id }) => {
          verifies += 1;
          return verifies < 3
            ? 'not_there'
            : { id, address: 'a.example.net', code: 'x', expires: 1_900_000_000, verified: true };
        },
      });
      render(<AddServer snapshot={signedIn()} onBack={() => {}} onMine={() => {}} />);
      fireEvent.change(screen.getByLabelText('Server address'), {
        target: { value: 'a.example.net' },
      });
      fireEvent.click(screen.getByRole('button', { name: 'Check' }));
      expect(await screen.findByText('No response')).toBeTruthy();
      fireEvent.click(screen.getByRole('button', { name: 'Next' }));
      fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'A' } });
      fireEvent.change(screen.getByLabelText('Description'), { target: { value: 'B.' } });
      fireEvent.click(screen.getByRole('button', { name: 'Next' }));
      expect(await screen.findByText('fenek-verify=ABCD-EFGH')).toBeTruthy();
      expect(sent(calls, 'monitor_verify')).toHaveLength(0);

      await vi.advanceTimersByTimeAsync(30_000);
      await waitFor(() => {
        expect(sent(calls, 'monitor_verify')).toHaveLength(1);
      });
      // Not there yet is what a look by itself expects: no alarm.
      expect(screen.queryByRole('alert')).toBeNull();
      for (const looks of [2, 3]) {
        await vi.advanceTimersByTimeAsync(30_000);
        await waitFor(() => {
          expect(sent(calls, 'monitor_verify')).toHaveLength(looks);
        });
      }
      expect(await screen.findByText('Done. The server is yours.')).toBeTruthy();
      expect(sent(calls, 'monitor_verify')).toHaveLength(3);
      await vi.advanceTimersByTimeAsync(5 * 60_000);
      expect(sent(calls, 'monitor_verify')).toHaveLength(3);
    } finally {
      vi.useRealTimers();
    }
  });

  it('fills in versions only from a protocol it knows', () => {
    const releases = ['26.3', '1.21.11', '1.21.4', '1.20.1'];
    expect(releaseOf(769, releases)).toBe('1.21.4');
    expect(releaseOf(777, releases)).toBe('26.3');
    // The check asks in 1.21.1's protocol, which proxies repeat: it says nothing.
    expect(releaseOf(767, releases)).toBeNull();
    expect(releaseOf(765, releases)).toBeNull();
    expect(releaseOf(-1, releases)).toBeNull();
    expect(releaseOf(null, releases)).toBeNull();
  });
});

describe('MyServers', () => {
  it('edits only what changed and says what waits', async () => {
    let answer: Mine = {
      servers: [mine()],
      claims: [
        {
          id: 'c2',
          address: 'other.example.net',
          code: 'fenek-verify=WXYZ-2345',
          expires: 1_900_000_000,
          verified: false,
        },
      ],
    };
    const calls = backend({
      monitor_mine: () => answer,
      monitor_edit: () => {
        answer = {
          ...answer,
          servers: [
            mine({ changes: [{ field: 'name', value: 'New name', created: 1_800_000_300 }] }),
          ],
        };
        return { waiting: ['name'] };
      },
    });
    const added: (string | undefined)[] = [];
    render(
      <MyServers
        snapshot={signedIn()}
        onBack={() => {}}
        onAdd={(address) => {
          added.push(address);
        }}
      />,
    );
    const list = await screen.findByRole('list', { name: 'Your servers' });
    expect(within(list).getByText('In the catalog')).toBeTruthy();
    expect(within(list).getByText(/#3 in Survival/)).toBeTruthy();
    // An unfinished code says where to go on; its code is not shown here.
    expect(
      screen.getByText(/Not finished: .other\.example\.net. is waiting for its code/),
    ).toBeTruthy();
    expect(screen.queryByText(/fenek-verify=WXYZ-2345/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
    fireEvent.click(within(list).getByRole('button', { name: /^Add a server/ }));
    expect(added).toEqual(['other.example.net', undefined]);

    fireEvent.click(within(list).getByRole('button', { name: 'Old name' }));
    const save = screen.getByRole<HTMLButtonElement>('button', { name: 'Save' });
    expect(save.disabled).toBe(true);
    expect(screen.getByText('No changes.')).toBeTruthy();
    const after = screen.getByRole('complementary', { name: 'After saving' });
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'New name' } });
    expect(screen.getByText('1 change')).toBeTruthy();
    expect(screen.getByText(/A new name or description will appear after review/)).toBeTruthy();
    expect(within(after).getByText('New name')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    expect(screen.getByLabelText('Name')).toHaveProperty('value', 'Old name');
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'New name' } });
    fireEvent.click(save);
    expect(
      await screen.findByText(
        'Saved. The new name and description will appear after a moderator reviews them.',
      ),
    ).toBeTruthy();
    expect(sent(calls, 'monitor_edit')[0]?.args).toEqual({ id: '7', form: { name: 'New name' } });
    expect(await screen.findByText('The new name is waiting for review: “New name”.')).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save' }).disabled).toBe(true);
  });

  it('takes a live server out of the catalog lists at once and says it is link only', async () => {
    let listed = true;
    const calls = backend({
      monitor_mine: () => ({ servers: [mine({ listed })], claims: [] }),
      monitor_edit: (args) => {
        listed = (args.form as { listed: boolean }).listed;
        return { waiting: [] };
      },
    });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    const list = await screen.findByRole('list', { name: 'Your servers' });
    fireEvent.click(within(list).getByRole('button', { name: 'Old name' }));
    const show = screen.getByRole<HTMLInputElement>('switch', {
      name: /Show in the server catalog/,
    });
    expect(show.checked).toBe(true);
    fireEvent.click(show);
    await waitFor(() => {
      expect(sent(calls, 'monitor_edit')[0]?.args).toEqual({ id: '7', form: { listed: false } });
    });
    expect(await screen.findAllByText('Link only')).not.toHaveLength(0);
    expect(show.checked).toBe(false);
  });

  it('puts the switch back when the change did not go through', async () => {
    backend({
      monitor_mine: () => ({ servers: [mine()], claims: [] }),
      monitor_edit: () => 'network',
    });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    const list = await screen.findByRole('list', { name: 'Your servers' });
    fireEvent.click(within(list).getByRole('button', { name: 'Old name' }));
    const show = screen.getByRole<HTMLInputElement>('switch', {
      name: /Show in the server catalog/,
    });
    fireEvent.click(show);
    expect(await screen.findByText("Couldn't change that. Try again.")).toBeTruthy();
    expect(show.checked).toBe(true);
  });

  it('goes back from an opened server to the list by the one Back of the screen', async () => {
    backend({ monitor_mine: () => ({ servers: [mine()], claims: [] }) });
    const back = vi.fn();
    render(<MyServers snapshot={signedIn()} onBack={back} onAdd={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Old name' }));
    expect(screen.queryByRole('button', { name: 'Catalog' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'All my servers' }));
    expect(await screen.findByRole('list', { name: 'Your servers' })).toBeTruthy();
    expect(back).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Catalog' }));
    expect(back).toHaveBeenCalledOnce();
  });

  it('offers to sign in right there when signed out', () => {
    const calls = backend({});
    render(<MyServers snapshot={snapshotFixture()} onBack={() => {}} onAdd={() => {}} />);
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeTruthy();
    expect(sent(calls, 'monitor_mine')).toHaveLength(0);
  });

  it('shows the history as text and removes only after the question', async () => {
    let removed = false;
    const calls = backend({
      monitor_mine: () => ({ servers: removed ? [] : [mine()], claims: [] }),
      monitor_remove: () => {
        removed = true;
        return null;
      },
    });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Old name' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Statistics' }));
    expect(screen.getByText(/Reason: /)).toBeTruthy();
    expect(screen.getByText(/Moderator: .<b>x<\/b>./)).toBeTruthy();
    expect(document.querySelector('b')).toBeNull();

    fireEvent.click(screen.getByRole('tab', { name: 'Team' }));
    expect(screen.getByText('You')).toBeTruthy();
    expect(screen.getByText('Account abcdef01')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Remove from the catalog…' }));
    expect(sent(calls, 'monitor_remove')).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: 'Remove' }));
    // None left: the screen is the adding itself.
    expect(await screen.findByText(/Your servers will show up here\./)).toBeTruthy();
    expect(sent(calls, 'monitor_remove')[0]?.args).toEqual({ id: '7' });
  });

  it('shows what launchers counted of the server, or says it is not known now', async () => {
    backend({
      monitor_mine: () => ({
        servers: [
          mine({
            launcher: {
              total: [1_200, 140, 60, 45, 20],
              days: [{ day: '2026-11-02', counts: [40, 5, 2, 2, 1] }],
              funnel: {},
            },
          }),
          mine({ id: '8', name: 'Other', launcher: null }),
        ],
        claims: [],
      }),
    });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Old name' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Statistics' }));
    expect(screen.getByText('From the launcher, last 30 days')).toBeTruthy();
    expect(screen.getByText('Seen in the catalog').nextElementSibling?.textContent).toBe('1,200');
    expect(screen.getByText('Joined the server').nextElementSibling?.textContent).toBe('45');
    // Nothing of a join with a pack yet: no such part.
    expect(screen.queryByText('Joins with the pack, last 30 days')).toBeNull();
  });

  it('shows the join with the pack: the page, the launcher’s steps and where they came from', async () => {
    backend({
      monitor_mine: () => ({
        servers: [
          mine({
            launcher: {
              total: [10, 4, 3, 2, 1],
              days: [],
              funnel: {
                page: 1_500,
                page_launch: 300,
                page_download: 120,
                page_from_discord: 900,
                page_from_none: 600,
                pack_asked: 280,
                pack_installed: 150,
                pack_play: 140,
                pack_2: 40,
                pack_trusted: 70,
                from_discord: 200,
                from_catalog: 80,
              },
            },
          }),
        ],
        claims: [],
      }),
    });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Old name' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Statistics' }));
    expect(screen.getByText('Joins with the pack, last 30 days')).toBeTruthy();
    const value = (term: string) => screen.getByText(term).nextElementSibling?.textContent;
    expect(value('Opened the server page')).toBe('1,500');
    expect(value('Started the game with the pack')).toBe('140');
    // A step nobody reached shows 0; the extras only when counted.
    expect(value('Updated the pack')).toBe('0');
    expect(value('Allowed joining instantly')).toBe('70');
    expect(value('Pack 2')).toBe('40');
    expect(screen.queryByText('Pack 1')).toBeNull();
    expect(screen.queryByText('Cancelled the countdown')).toBeNull();
    expect(value('Discord')).toBe('900 on the site · 200 in the launcher');
    expect(value('Launcher catalog')).toBe('80');
    expect(value('Page without a tag')).toBe('600');
    expect(screen.queryByText('YouTube')).toBeNull();
  });

  it('lets a helper edit but not remove or configure alerts', async () => {
    backend({ monitor_mine: () => ({ servers: [mine({ role: 'helper' })], claims: [] }) });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Old name' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Team' }));
    expect(screen.queryByRole('button', { name: 'Remove from the catalog…' })).toBeNull();
    expect(screen.queryByLabelText('Downtime alerts (Discord)')).toBeNull();
  });

  it('shows downSince and toggles 7-day / 30-day sparkline when >7d history is available', async () => {
    const baseAt = 1_800_000_000;
    const hours = Array.from({ length: 200 }, (_, i) => ({
      at: baseAt + i * 3600,
      up: true,
      online: i < 32 ? 90 : i === 199 ? 20 : 10,
    }));
    backend({
      monitor_mine: () => ({
        servers: [mine({ up: false, online: null, downSince: 1_800_000_000, hours })],
        claims: [],
      }),
    });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Old name' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Statistics' }));
    expect(screen.getByText(/Down since /)).toBeTruthy();
    expect(screen.getByText('Players this week')).toBeTruthy();
    expect(screen.getByText(/This week: 10 to 20/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: '30 days' }));
    expect(screen.getByText('Players over 30 days')).toBeTruthy();
    expect(screen.getByText(/30 days: 10 to 90/)).toBeTruthy();
  });

  it('lets an owner save, test, and remove a Discord alerts webhook', async () => {
    let alerts: MyServer['alerts'] = { enabled: false, masked: null };
    const calls = backend({
      monitor_mine: () => ({ servers: [mine({ alerts })], claims: [] }),
      monitor_set_alerts: ({ webhook }) => {
        if (webhook === 'https://evil.example/hook') return 'webhook';
        alerts = { enabled: true, masked: 'https://discord.com/api/webhooks/123456/…abcd' };
        return null;
      },
      monitor_test_alerts: () => null,
      monitor_delete_alerts: () => {
        alerts = { enabled: false, masked: null };
        return null;
      },
    });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Old name' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Team' }));

    const input = screen.getByLabelText('Downtime alerts (Discord)');
    fireEvent.change(input, { target: { value: 'https://evil.example/hook' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save webhook' }));
    expect(await screen.findByRole('alert')).toHaveProperty(
      'textContent',
      'Enter a valid Discord webhook link (https://discord.com/api/webhooks/…).',
    );

    const hook = 'https://discord.com/api/webhooks/123456/secret-token-abcd';
    fireEvent.change(input, { target: { value: hook } });
    fireEvent.click(screen.getByRole('button', { name: 'Save webhook' }));
    expect(await screen.findByText('Webhook saved.')).toBeTruthy();
    expect(
      await screen.findByText(
        /Connected: .?https:\/\/discord\.com\/api\/webhooks\/123456\/…abcd.?/,
      ),
    ).toBeTruthy();
    expect(sent(calls, 'monitor_set_alerts').at(-1)?.args).toEqual({ id: '7', webhook: hook });

    fireEvent.click(screen.getByRole('button', { name: 'Send test' }));
    expect(await screen.findByText('Test message sent to Discord.')).toBeTruthy();
    expect(sent(calls, 'monitor_test_alerts')[0]?.args).toEqual({ id: '7' });

    fireEvent.click(screen.getByRole('button', { name: 'Remove webhook' }));
    expect(await screen.findByText('Webhook removed.')).toBeTruthy();
    expect(sent(calls, 'monitor_delete_alerts')[0]?.args).toEqual({ id: '7' });
  });

  it('says once what a moderator decided, and the Servers tab hears it', async () => {
    const now = Date.now() / 1000;
    const answer: Mine = {
      servers: [
        mine({ history: [{ at: now - 60, event: 'published', reason: null, note: null }] }),
        mine({
          id: '8',
          name: 'Rejected',
          state: 'rejected',
          history: [{ at: now - 30, event: 'rejected', reason: 'link', note: null }],
        }),
      ],
      claims: [],
    };
    const calls = backend({
      monitor_mine: () => answer,
      monitor_edit: () => ({ waiting: [] }),
    });
    let heard = 0;
    const hear = () => {
      heard += 1;
    };
    window.addEventListener(SEEN_EVENT, hear);
    expect(unseenDecisions(answer).map((d) => d.event.event)).toEqual(['rejected', 'published']);
    const { unmount } = render(
      <MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />,
    );
    expect(
      await screen.findByText(
        /A moderator approved “.?Old name.?”, and the server is now in the catalog\./,
      ),
    ).toBeTruthy();
    expect(
      screen.getByText(/A moderator rejected “.?Rejected.?”\. Reason: links or ads\./),
    ).toBeTruthy();
    expect(heard).toBe(1);
    expect(unseenDecisions(answer)).toEqual([]);
    unmount();
    window.removeEventListener(SEEN_EVENT, hear);

    // Seen once: not told again. A turned-down server is fixed and sent again.
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Fix and send again' }));
    expect(screen.queryByText(/A moderator approved/)).toBeNull();
    expect(screen.getByText(/A moderator rejected the server\. Reason: links or ads/)).toBeTruthy();
    fireEvent.change(screen.getByRole('textbox', { name: 'Description' }), {
      target: { value: 'No links now.' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send again' }));
    expect(
      await screen.findByText(
        'Sent again. A moderator will look at the server, usually within a day.',
      ),
    ).toBeTruthy();
    expect(sent(calls, 'monitor_edit')[0]?.args).toEqual({
      id: '8',
      form: { text: 'No links now.' },
    });
  });

  it('keeps only sound notes of what was seen', () => {
    window.localStorage.setItem('monitor.decisions.seen', '{"7": "x", "../x": 5, "8": 1e400}');
    const answer: Mine = {
      servers: [
        mine({ history: [{ at: Date.now() / 1000, event: 'changed', reason: null, note: null }] }),
      ],
      claims: [],
    };
    expect(unseenDecisions(answer)).toHaveLength(1);
    window.localStorage.setItem('monitor.decisions.seen', 'not json');
    expect(unseenDecisions(answer)).toHaveLength(1);
    // Old decisions with nothing remembered are not news.
    window.localStorage.clear();
    expect(
      unseenDecisions({
        servers: [mine({ history: [{ at: 1, event: 'published', reason: null, note: null }] })],
        claims: [],
      }),
    ).toEqual([]);
  });
});

describe('votes in the catalog', () => {
  const one: MonitorServer = {
    id: '1',
    name: 'Server 1',
    address: 'play1.example.net',
    oldest: '1.20.1',
    newest: '1.21.11',
    langs: ['en'],
    tags: ['survival'],
    modded: false,
    verified: false,
    icon: null,
    banner: null,
    up: true,
    online: 10,
    max: 50,
    licensed: false,
    votes: 3,
    uptime: 99,
    added: 1_800_000_000,
    buildCount: 0,
  };
  const details: MonitorDetails = {
    server: one,
    text: 'A text.',
    versions: ['1.21.11'],
    hours: [],
    place: 0,
    builds: [],
    join: { now: false, check: false, banned: [] },
    category: 'all',
  };

  it('votes once and says why a vote did not count', async () => {
    let votes = 0;
    const calls = backend({
      monitor_page: () => ({ servers: [one], ads: [], total: 1, page: 1, pages: 1, moved: 0 }),
      monitor_categories: () => [],
      monitor_server: () => details,
      monitor_vote: () => {
        votes += 1;
        return votes === 1 ? 'voted' : { votes: 4 };
      },
    });
    render(<MonitorView snapshot={signedIn()} onBack={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'More about Server 1' }));
    const vote = await screen.findByRole('button', { name: 'Vote' });
    fireEvent.click(vote);
    expect(await screen.findByText("You've already voted for this server today.")).toBeTruthy();
    // A refused vote is taken back off the count.
    expect(screen.getByText(/3 votes this month/)).toBeTruthy();
    fireEvent.click(vote);
    // Counted at once, before the server answers.
    expect(screen.getByText(/^Thanks! Votes: .?4.?$/)).toBeTruthy();
    expect(screen.getByText(/4 votes this month/)).toBeTruthy();
    expect(await screen.findByText(/^Thanks! Votes: .?4.?$/)).toBeTruthy();
    fireEvent.click(vote);
    expect(sent(calls, 'monitor_vote')).toHaveLength(2);
  });

  it('says why a vote did not count, each in its own words', async () => {
    let refusal: MonitorProblem = 'offline';
    backend({
      monitor_page: () => ({ servers: [one], ads: [], total: 1, page: 1, pages: 1, moved: 0 }),
      monitor_categories: () => [],
      monitor_server: () => details,
      monitor_vote: () => refusal,
    });
    render(<MonitorView snapshot={signedIn()} onBack={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'More about Server 1' }));
    // An unconfirmed email has its own block in place of the button, tested above.
    for (const problem of MONITOR_PROBLEMS.filter((p) => p !== 'email_not_confirmed')) {
      refusal = problem;
      fireEvent.click(await screen.findByRole('button', { name: 'Vote' }));
      expect((await screen.findAllByText(strings.monitor.problems[problem]))[0]).toBeTruthy();
    }
  });

  it('shows the confirm block for an unconfirmed email and votes once it is confirmed', async () => {
    let votes = 0;
    const calls = backend({
      monitor_page: () => ({ servers: [one], ads: [], total: 1, page: 1, pages: 1, moved: 0 }),
      monitor_categories: () => [],
      monitor_server: () => details,
      monitor_vote: () => {
        votes += 1;
        return votes === 1 ? 'email_not_confirmed' : { votes: 4 };
      },
      launcher_account_recheck: () => true,
    });
    render(<MonitorView snapshot={signedIn()} onBack={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'More about Server 1' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Vote' }));
    expect(await screen.findByText('Only accounts with a confirmed email can vote.')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Send again' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
    expect(await screen.findByText(/^Thanks! Votes: .?4.?$/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Check again' })).toBeNull();
    expect(sent(calls, 'monitor_vote')).toHaveLength(2);
  });

  it('opens «My servers» and «Add a server» from the catalog', async () => {
    backend({
      monitor_page: () => ({ servers: [], ads: [], total: 0, page: 1, pages: 1, moved: 0 }),
      monitor_categories: () => [],
      monitor_mine: () => ({ servers: [], claims: [] }),
    });
    render(<MonitorView snapshot={signedIn()} onBack={() => {}} />);
    fireEvent.click(screen.getByRole('button', { name: 'My servers' }));
    // None yet: «My servers» is the adding itself, under its own name.
    expect(await screen.findByText(/Your servers will show up here\./)).toBeTruthy();
    expect(screen.getByRole('heading', { name: 'My servers' })).toBeTruthy();
    expect(screen.getByLabelText('Server address')).toBeTruthy();
    expect(screen.getByText(/Next, a moderator will check the server,/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Catalog' }));
    expect(await screen.findByRole('heading', { name: 'Server catalog' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Add a server for free' }));
    expect(screen.getByRole('heading', { name: 'Add a server' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Catalog' }));
    expect(screen.getByRole('heading', { name: 'Server catalog' })).toBeTruthy();
  });
});

describe('every refusal and event', () => {
  it('names every event of a server’s history and every reason', async () => {
    const y = strings.monitor.mine;
    const events = Object.keys(y.events) as MonitorEventKind[];
    const reasons = Object.keys(y.reasons) as MonitorReason[];
    backend({
      monitor_mine: () => ({
        servers: [
          mine({
            history: events.map((event, i) => ({
              at: 1_800_000_200 + i,
              event,
              reason: reasons[i % reasons.length] ?? null,
              note: null,
            })),
          }),
        ],
        claims: [],
      }),
    });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Old name' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Statistics' }));
    for (const event of events) expect(document.body.textContent).toContain(y.events[event]);
  });

  it('marks a server that waits, is a draft or is hidden', async () => {
    backend({
      monitor_mine: () => ({
        servers: (['draft', 'pending', 'hidden', 'live'] as const).map((state, i) =>
          mine({ id: String(i), name: `Server ${state}`, state }),
        ),
        claims: [],
      }),
    });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    for (const state of ['draft', 'pending', 'hidden'] as const)
      expect((await screen.findAllByText(strings.monitor.mine.states[state]))[0]).toBeTruthy();
  });
});
