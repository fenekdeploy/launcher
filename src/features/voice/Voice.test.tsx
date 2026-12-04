import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type {
  CallView,
  ChatMessage,
  FriendsView,
  VoiceSettings as VoiceSettingsValue,
  VoiceState,
} from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { FriendsCorner } from '../friends/FriendsCorner';
import { callLineText, durationText } from './callText';
import { buttonName, keyLabel, keyName } from './pushKey';
import { IDLE } from './useVoice';
import { VoiceSettings } from './VoiceSettings';

const ME = { id: '00000000-0000-4000-8000-000000000001', nick: 'Steve_2' };
const ALEX = { id: '00000000-0000-4000-8000-000000000002', nick: 'Alex' };
const ROOM = '10000000-0000-4000-8000-000000000001';
const KEY = 'a'.repeat(64);

function message(id: number, sender: string, body: string, kind?: 'call'): ChatMessage {
  return { id, room: ROOM, sender, body, created: 1_790_000_000 + id, ...(kind ? { kind } : {}) };
}

function view(overrides: Partial<FriendsView> = {}): FriendsView {
  return {
    signedIn: true,
    connected: true,
    me: ME,
    friends: [{ ...ALEX, at: 1, online: true, playing: 'Minecraft 1.21.1 · Fabric' }],
    incoming: [],
    outgoing: [],
    blocked: [],
    rooms: [
      {
        id: ROOM,
        kind: 'direct',
        name: '',
        owner: ME.id,
        members: [ME, ALEX],
        last: message(2, ALEX.id, 'missed', 'call'),
        unread: 0,
      },
    ],
    unread: 0,
    visible: true,
    sanction: null,
    problem: null,
    ...overrides,
  };
}

function call(overrides: Partial<CallView> = {}): CallView {
  return {
    id: 'c1',
    room: ROOM,
    direct: true,
    caller: ALEX.id,
    started: 1_790_000_000,
    ringing: true,
    talkingSince: null,
    seats: [{ id: ALEX.id, joined: 1_790_000_000, endpoint: KEY }],
    seatsMax: 2,
    ...overrides,
  };
}

function setup(
  answers: Record<string, (args: unknown) => unknown> = {},
  friends: FriendsView = view(),
  voice: Partial<VoiceSettingsValue> = {},
) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      const answer = answers[cmd];
      if (answer !== undefined) return answer(args);
      if (cmd === 'friends_state') return friends;
      if (cmd === 'friends_messages') {
        return [
          message(1, ME.id, '754', 'call'),
          message(2, ALEX.id, 'missed', 'call'),
          message(3, ME.id, 'missed', 'call'),
        ];
      }
      if (cmd === 'voice_calls') return [];
      if (cmd === 'voice_state') return IDLE;
      return null;
    },
    { shouldMockEvents: true },
  );
  const snapshot = snapshotFixture();
  render(
    <FriendsCorner
      snapshot={{
        ...snapshot,
        settings: { ...snapshot.settings, voice: { ...snapshot.settings.voice, ...voice } },
      }}
      onOpenAccounts={() => undefined}
      onOpenWorld={() => undefined}
      onOpenWorlds={() => undefined}
    />,
  );
  return { calls };
}

async function openChat() {
  fireEvent.click(await screen.findByRole('button', { name: /Friends and chats/ }));
  const panel = screen.getByRole('region', { name: 'Friends and chats' });
  fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
  return panel;
}

function inCall(state: Partial<VoiceState> = {}) {
  return { ...IDLE, room: ROOM, ...state };
}

describe('voice calls', () => {
  it('says what a call line in a chat means', () => {
    expect(durationText(0)).toBe('1 s');
    expect(durationText(45)).toBe('45 s');
    expect(durationText(754)).toBe('13 min');
    expect(durationText(3900)).toBe('1 h 5 min');
    expect(callLineText({ body: 'missed', sender: ALEX.id }, ME.id)).toBe('Missed call');
    expect(callLineText({ body: 'missed', sender: ME.id }, ME.id)).toBe('No answer');
    expect(callLineText({ body: '754', sender: ME.id }, ME.id)).toBe('Call, 13 min');
    for (const junk of ['', '-5', '1e9', '<b>1</b>', '9'.repeat(12), 'missed ']) {
      expect(callLineText({ body: junk, sender: ALEX.id }, ME.id)).toBeNull();
    }
  });

  it('shows calls as lines in the history and in the chats list', async () => {
    setup();
    const panel = await openChat();
    expect(within(panel).getAllByText('Missed call').length).toBeGreaterThan(0);
    const history = await screen.findByRole('list', { name: 'Alex' });
    await waitFor(() => {
      expect(within(history).getByText('Call, 13 min')).toBeVisible();
    });
    expect(within(history).getByText('No answer')).toBeVisible();
    // A call line has nothing to report.
    expect(within(history).queryByRole('button', { name: 'Report' })).toBeNull();
  });

  it('calls a friend from the chat and shows the call on the strip and the rail', async () => {
    const { calls } = setup();
    const panel = await openChat();
    fireEvent.click(await within(panel).findByRole('button', { name: 'Call' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'voice_join')?.args).toEqual({ room: ROOM });
    });
    await act(async () => {
      await emit('friends://call', {
        room: ROOM,
        call: call({ caller: ME.id, seats: [{ id: ME.id, joined: 1, endpoint: KEY }] }),
      });
      await emit('voice://state', inCall());
    });
    const strip = within(panel).getByRole('region', { name: 'Call with Alex' });
    expect(within(strip).getByText('Calling…')).toBeVisible();
    await act(async () => {
      await emit('friends://call', {
        room: ROOM,
        call: call({
          caller: ME.id,
          ringing: false,
          talkingSince: Math.floor(Date.now() / 1000) - 65,
          seats: [
            { id: ME.id, joined: 1, endpoint: KEY },
            { id: ALEX.id, joined: 2, endpoint: 'b'.repeat(64) },
          ],
        }),
      });
      await emit('voice://state', inCall({ paths: { [ALEX.id]: 'relay' }, speakers: [ALEX.id] }));
    });
    expect(within(strip).getByText('In a call')).toBeVisible();
    expect(within(strip).getByText(/1:0\d · via server/)).toBeVisible();
    fireEvent.click(within(strip).getByRole('button', { name: 'Turn off microphone' }));
    fireEvent.click(within(strip).getByRole('button', { name: 'Turn off sound' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'voice_set').map((c) => c.args)).toEqual([
        { muted: true },
        { deafened: true },
      ]);
    });
    // The friend's volume, for this call.
    fireEvent.click(within(strip).getByRole('button', { name: 'Alex’s volume' }));
    const volume = screen.getByRole('dialog', { name: 'Alex’s volume' });
    fireEvent.change(within(volume).getByRole('slider', { name: 'Volume' }), {
      target: { value: '150' },
    });
    fireEvent.click(within(volume).getByRole('button', { name: /Mute/ }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'voice_peer_volume').map((c) => c.args)).toEqual([
        { id: ALEX.id, volume: 150 },
        { id: ALEX.id, volume: 0 },
      ]);
    });
    // The rail has it too.
    expect(screen.getAllByRole('region', { name: 'Call with Alex' })).toHaveLength(2);
    fireEvent.click(within(strip).getByRole('button', { name: /End/ }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'voice_leave')?.args).toEqual({ room: ROOM });
    });
  });

  it('rings over any screen and takes or turns down the call', async () => {
    const { calls } = setup({ voice_calls: () => [call()] });
    const card = await screen.findByRole('region', { name: 'Call from Alex' });
    expect(within(card).getByText('Playing Minecraft 1.21.1 · Fabric')).toBeVisible();
    fireEvent.click(within(card).getByRole('button', { name: /Accept/ }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'voice_join')?.args).toEqual({ room: ROOM });
    });
    fireEvent.click(within(card).getByRole('button', { name: /Decline/ }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'voice_leave')?.args).toEqual({ room: ROOM });
    });
    // Once it stops ringing the card goes.
    await act(async () => {
      await emit('friends://call', { room: ROOM, call: null });
    });
    expect(screen.queryByRole('region', { name: 'Call from Alex' })).toBeNull();
  });

  it('says why a call could not start, and ignores a broken call view', async () => {
    setup({
      voice_join: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error
        throw 'microphone_denied';
      },
      voice_calls: () => [{ room: ROOM }, 'junk', null],
    });
    const panel = await openChat();
    fireEvent.click(await within(panel).findByRole('button', { name: 'Call' }));
    expect(await within(panel).findByRole('alert')).toHaveTextContent(
      'Your system won’t let the launcher use the microphone',
    );
    expect(screen.queryByRole('region', { name: /Call from/ })).toBeNull();
  });

  it('holds the microphone open while the push-to-talk key is down in the window', async () => {
    const { calls } = setup({}, view(), { activation: 'push', pushKey: 'V' });
    await screen.findByRole('button', { name: /Friends and chats/ });
    const holds = () => calls.filter((c) => c.cmd === 'voice_hold').map((c) => c.args);
    // Not in a call: the key is only a key.
    fireEvent.keyDown(window, { code: 'KeyV' });
    fireEvent.keyUp(window, { code: 'KeyV' });
    expect(holds()).toEqual([]);
    await act(async () => {
      await emit('voice://state', inCall());
    });
    fireEvent.keyDown(window, { code: 'KeyV' });
    fireEvent.keyDown(window, { code: 'KeyV', repeat: true });
    fireEvent.keyDown(window, { code: 'KeyB' });
    fireEvent.keyUp(window, { code: 'KeyV' });
    fireEvent.keyDown(window, { code: 'KeyV' });
    fireEvent.blur(window);
    await waitFor(() => {
      expect(holds()).toEqual([{ held: true }, { held: false }, { held: true }, { held: false }]);
    });
  });

  it('names keys the core can read and nothing else', () => {
    expect(keyName('KeyV')).toBe('V');
    expect(keyName('Digit3')).toBe('Key3');
    expect(keyName('Numpad7')).toBe('Numpad7');
    expect(keyName('F13')).toBe('F13');
    expect(keyName('ControlLeft')).toBe('LControl');
    expect(keyName('Period')).toBe('Dot');
    for (const junk of ['', 'Escape', 'F21', 'MetaLeft', 'KeyVV', 'Key1', 'constructor']) {
      expect(keyName(junk)).toBeNull();
    }
    expect(buttonName(1)).toBe('MouseMiddle');
    expect(buttonName(3)).toBe('Mouse4');
    expect(buttonName(0)).toBeNull();
    expect(buttonName(2)).toBeNull();
    expect(keyLabel('LControl')).toBe('Ctrl (left)');
    expect(keyLabel('Key3')).toBe('3');
    expect(keyLabel('Mouse4')).toBe('Mouse button 4');
    expect(keyLabel('Space')).toBe('Space');
    expect(keyLabel('NumpadAdd')).toBe('Num +');
    expect(keyLabel('NumpadDecimal')).toBe('Num .');
  });

  it('joins a group voice, shows everyone seated and leaves it', async () => {
    const KIRKA = { id: '00000000-0000-4000-8000-000000000003', nick: 'Kirka' };
    const GROUP = '10000000-0000-4000-8000-000000000002';
    const groupView = view({
      friends: [
        { ...ALEX, at: 1, online: true, playing: null },
        { ...KIRKA, at: 2, online: true, playing: null },
      ],
      rooms: [
        {
          id: GROUP,
          kind: 'group',
          name: 'Beacon',
          owner: ME.id,
          members: [ME, ALEX, KIRKA],
          last: null,
          unread: 0,
        },
      ],
    });
    const groupCall = (seats: string[]) =>
      call({
        id: 'g1',
        room: GROUP,
        direct: false,
        caller: ALEX.id,
        ringing: false,
        talkingSince: Math.floor(Date.now() / 1000) - 5,
        seats: seats.map((id, i) => ({ id, joined: i, endpoint: String(i).repeat(64) })),
        seatsMax: 5,
      });
    const { calls } = setup({ voice_calls: () => [groupCall([ALEX.id, KIRKA.id])] }, groupView);
    fireEvent.click(await screen.findByRole('button', { name: /Friends and chats/ }));
    const panel = screen.getByRole('region', { name: 'Friends and chats' });
    expect(await within(panel).findByText('in voice: 2')).toBeVisible();
    fireEvent.click(within(panel).getByRole('button', { name: /^Beacon/ }));
    expect(await within(panel).findByText('In voice: Alex, Kirka')).toBeVisible();
    // No ringing card for a group.
    expect(screen.queryByRole('region', { name: /Call from/ })).toBeNull();
    fireEvent.click(within(panel).getByRole('button', { name: 'Join voice' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'voice_join')?.args).toEqual({ room: GROUP });
    });
    await act(async () => {
      await emit('friends://call', { room: GROUP, call: groupCall([ALEX.id, KIRKA.id, ME.id]) });
      await emit('voice://state', { ...IDLE, room: GROUP, speakers: [KIRKA.id] });
    });
    const strip = within(panel).getByRole('region', { name: 'Voice in Beacon' });
    expect(within(strip).getByText('Group voice')).toBeVisible();
    expect(within(strip).getByText('You')).toBeVisible();
    expect(within(strip).getByText('Kirka')).toBeVisible();
    expect(within(strip).getByText(/0:0\d · 3 of 5/)).toBeVisible();
    expect(within(panel).queryByRole('button', { name: 'Join voice' })).toBeNull();
    expect(screen.getAllByRole('region', { name: 'Voice in Beacon' })).toHaveLength(2);
    fireEvent.click(within(strip).getByRole('button', { name: /Leave/ }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'voice_leave')?.args).toEqual({ room: GROUP });
    });
    // Five seats taken: no way in.
    await act(async () => {
      await emit('voice://state', IDLE);
      await emit('friends://call', {
        room: GROUP,
        call: groupCall([ALEX.id, KIRKA.id, 'x1', 'x2', 'x3']),
      });
    });
    expect(within(panel).getByRole('button', { name: 'Join voice' })).toBeDisabled();
    expect(within(panel).getByText('Voice is full (5 of 5)')).toBeVisible();
  });

  it('offers no call to a friend who is offline', async () => {
    setup({}, view({ friends: [{ ...ALEX, at: 1, online: false, playing: null }] }));
    const panel = await openChat();
    const button = await within(panel).findByRole('button', { name: 'Alex is offline' });
    expect(button).toHaveAttribute('aria-disabled', 'true');
  });
});

describe('Settings → Voice', () => {
  function settings(voice: Partial<VoiceSettingsValue> = {}) {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC(
      (cmd, args) => {
        calls.push({ cmd, args });
        if (cmd === 'voice_devices') {
          return {
            inputs: [{ id: 'mic-1', name: 'Headset <b>mic</b>', default: true }],
            outputs: [],
          };
        }
        if (cmd === 'voice_state') return IDLE;
        if (cmd === 'voice_calls') return [];
        return null;
      },
      { shouldMockEvents: true },
    );
    const base = snapshotFixture().settings;
    render(<VoiceSettings settings={{ ...base, voice: { ...base.voice, ...voice } }} />);
    return calls;
  }
  const saved = (calls: { cmd: string; args: unknown }[]) =>
    calls
      .filter((c) => c.cmd === 'set_app_settings')
      .map((c) => (c.args as { request: { payload: unknown } }).request.payload);

  it('chooses devices, how the microphone opens and the server only', async () => {
    const calls = settings();
    const mic = await screen.findByRole('combobox', { name: 'Microphone' });
    expect(within(mic).getByRole('option', { name: 'Headset <b>mic</b>' })).toBeInTheDocument();
    fireEvent.change(mic, { target: { value: 'mic-1' } });
    await waitFor(() => {
      expect(saved(calls)).toEqual([{ voice: { input: 'mic-1' } }]);
    });
    const always = screen.getByRole('radio', { name: 'Always on' });
    await waitFor(() => {
      expect(always).not.toHaveAttribute('aria-disabled', 'true');
    });
    fireEvent.click(always);
    await waitFor(() => {
      expect(saved(calls)).toHaveLength(2);
    });
    const relay = screen.getByRole('switch', { name: /Server only/ });
    await waitFor(() => {
      expect(relay).not.toHaveAttribute('aria-disabled', 'true');
    });
    fireEvent.click(relay);
    await waitFor(() => {
      expect(saved(calls)).toEqual([
        { voice: { input: 'mic-1' } },
        { voice: { activation: 'always' } },
        { voice: { relayOnly: true } },
      ]);
    });
  });

  it('chooses the push-to-talk key by pressing it', async () => {
    const calls = settings({ activation: 'push' });
    expect(
      screen.getByText('Choose a key. Until you do, the microphone won’t turn on.'),
    ).toBeVisible();
    const choose = within(screen.getByRole('group', { name: 'Key' })).getByRole('button', {
      name: 'Choose a key',
    });
    fireEvent.click(choose);
    expect(screen.getByText(/Press a key or mouse button… Press/)).toBeVisible();
    // Escape cancels; a key the core cannot read is passed over.
    fireEvent.keyDown(window, { code: 'Escape' });
    expect(screen.queryByText(/Press a key or mouse button… Press/)).toBeNull();
    fireEvent.click(choose);
    fireEvent.keyDown(window, { code: 'MetaLeft' });
    fireEvent.keyDown(window, { code: 'ControlLeft' });
    await waitFor(() => {
      expect(saved(calls)).toEqual([{ voice: { pushKey: 'LControl' } }]);
    });
  });

  it('shows the key and says when it is heard only in the window', async () => {
    settings({ activation: 'push', pushKey: 'Mouse4' });
    expect(screen.getByRole('group', { name: 'Key' })).toHaveTextContent('Mouse button 4');
    expect(screen.getByRole('button', { name: 'Change' })).toBeVisible();
    await act(async () => {
      await emit('voice://state', { ...IDLE, testing: true, keyWindowOnly: true });
    });
    expect(screen.getByText(/Your system won’t let the launcher detect/)).toBeVisible();
  });

  it('checks the microphone and shows the level against the threshold', async () => {
    const calls = settings();
    fireEvent.click(await screen.findByRole('button', { name: 'Test microphone' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'voice_test')?.args).toEqual({ on: true });
    });
    await act(async () => {
      await emit('voice://state', { ...IDLE, testing: true, levelDb: -40 });
    });
    expect(screen.getByRole('meter', { name: 'Your voice now' })).toHaveAttribute(
      'aria-valuenow',
      '50',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Stop test' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'voice_test').map((c) => c.args)).toEqual([
        { on: true },
        { on: false },
      ]);
    });
  });

  it('offers the test again once the core stops it by itself', async () => {
    settings();
    fireEvent.click(await screen.findByRole('button', { name: 'Test microphone' }));
    await act(async () => {
      await emit('voice://state', { ...IDLE, testing: true, levelDb: -40 });
    });
    expect(screen.getByRole('button', { name: 'Stop test' })).toBeVisible();
    // A call began: the core ended the test.
    await act(async () => {
      await emit('voice://state', { ...IDLE, testing: false });
    });
    expect(await screen.findByRole('button', { name: 'Test microphone' })).toBeVisible();
  });

  it('clears a device problem and resets the button when the test stops', async () => {
    const calls = settings();
    fireEvent.click(await screen.findByRole('button', { name: 'Test microphone' }));
    await act(async () => {
      await emit('voice://state', {
        ...IDLE,
        testing: true,
        levelDb: -40,
        problem: 'device_gone',
      });
    });
    expect(screen.getByText('The microphone or speakers were disconnected.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Stop test' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'voice_test').map((c) => c.args)).toEqual([
        { on: true },
        { on: false },
      ]);
    });
    await act(async () => {
      await emit('voice://state', IDLE);
    });
    expect(await screen.findByRole('button', { name: 'Test microphone' })).toBeVisible();
    expect(screen.queryByText('The microphone or speakers were disconnected.')).toBeNull();
  });

  it('toggles automatic volume leveling and configures/clears mute and deafen hotkeys', async () => {
    const calls = settings({ muteKey: 'M' });
    const agc = screen.getByRole('switch', { name: /Automatic volume leveling/ });
    expect(agc).toBeChecked();
    fireEvent.click(agc);
    await waitFor(() => {
      expect(saved(calls)).toEqual([{ voice: { autoGain: false } }]);
    });

    const muteGroup = screen.getByRole('group', { name: 'Mute microphone' });
    expect(muteGroup).toHaveTextContent('M');
    fireEvent.click(within(muteGroup).getByRole('button', { name: 'Clear' }));
    await waitFor(() => {
      expect(saved(calls)).toContainEqual({ voice: { muteKey: '' } });
    });

    const deafenGroup = screen.getByRole('group', { name: 'Mute sound' });
    fireEvent.click(within(deafenGroup).getByRole('button', { name: 'Choose a key' }));
    fireEvent.keyDown(window, { code: 'F9' });
    await waitFor(() => {
      expect(saved(calls)).toContainEqual({ voice: { deafenKey: 'F9' } });
    });
  });

  it('gates macOS Accessibility hint to macOS and hides push-to-talk and hotkeys on Android', () => {
    const orig = Object.getOwnPropertyDescriptor(window.navigator, 'userAgent');
    const setUA = (ua: string) => {
      Object.defineProperty(window.navigator, 'userAgent', { value: ua, configurable: true });
    };
    try {
      // Windows/Linux: PTT and Hotkeys visible, no macOS hint.
      setUA('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36');
      const win = render(
        <VoiceSettings
          settings={{
            ...snapshotFixture().settings,
            voice: { ...snapshotFixture().settings.voice, activation: 'push' },
          }}
        />,
      );
      expect(within(win.container).getByRole('radio', { name: 'Push to talk' })).toBeVisible();
      expect(within(win.container).getByText('Hotkeys')).toBeVisible();
      expect(within(win.container).queryByText(/On macOS, the system will ask/)).toBeNull();
      win.unmount();

      // macOS: macOS Accessibility hint visible once (never duplicated between PTT and Hotkeys).
      setUA('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15');
      const mac = render(
        <VoiceSettings
          settings={{
            ...snapshotFixture().settings,
            voice: { ...snapshotFixture().settings.voice, activation: 'push' },
          }}
        />,
      );
      expect(within(mac.container).getAllByText(/On macOS, the system will ask/)).toHaveLength(1);
      mac.unmount();

      // Android: no Push to talk, no Hotkeys panel, no macOS hint; saved 'push' falls back to Voice activity.
      setUA('Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Mobile');
      const phone = render(
        <VoiceSettings
          settings={{
            ...snapshotFixture().settings,
            voice: { ...snapshotFixture().settings.voice, activation: 'push', pushKey: 'V' },
          }}
        />,
      );
      expect(within(phone.container).queryByRole('radio', { name: 'Push to talk' })).toBeNull();
      expect(within(phone.container).queryByText('Hotkeys')).toBeNull();
      expect(within(phone.container).queryByText(/On macOS, the system will ask/)).toBeNull();
      expect(within(phone.container).getByRole('radio', { name: 'Voice activity' })).toBeChecked();
      expect(
        within(phone.container).getByRole('switch', { name: /Automatic volume leveling/ }),
      ).toBeVisible();
      phone.unmount();
    } finally {
      if (orig !== undefined) {
        Object.defineProperty(window.navigator, 'userAgent', orig);
      }
    }
  });

  it('toggles mute and deafen from the window only when keyWindowOnly is active', async () => {
    const { calls } = setup({}, view(), { muteKey: 'M', deafenKey: 'F9' });
    await screen.findByRole('button', { name: /Friends and chats/ });
    const sets = () => calls.filter((c) => c.cmd === 'voice_set').map((c) => c.args);
    await act(async () => {
      await emit('voice://state', inCall({ keyWindowOnly: false }));
    });
    // Global watcher handles keys when keyWindowOnly is false: window listener stays silent.
    fireEvent.keyDown(window, { code: 'KeyM' });
    fireEvent.keyDown(window, { code: 'F9' });
    expect(sets()).toEqual([]);

    await act(async () => {
      await emit('voice://state', inCall({ keyWindowOnly: true }));
    });
    fireEvent.keyDown(window, { code: 'KeyM' });
    fireEvent.keyDown(window, { code: 'F9' });
    await waitFor(() => {
      expect(sets()).toEqual([{ muted: true }, { deafened: true }]);
    });

    // A letter typed into a field (the chat) is only a letter there.
    const field = document.createElement('input');
    document.body.append(field);
    fireEvent.keyDown(field, { code: 'KeyM' });
    field.remove();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(sets()).toEqual([{ muted: true }, { deafened: true }]);
  });
});
