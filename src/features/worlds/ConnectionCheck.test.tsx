import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { WorldsConnection } from '../../lib/contracts';
import { ConnectionCheck } from './ConnectionCheck';
import { connectionReport, nearestFirst, placeWords, whyText } from './connectionFacts';

const ROOM = '6f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b';

const FRA = { code: 'fra', name: 'Frankfurt', country: 'DE', lat: 50.11, lon: 8.68 };
const AMS = { code: 'ams', name: 'Amsterdam', country: 'NL', lat: 52.37, lon: 4.9 };
const GRU = { code: 'gru', name: 'Sao Paulo', country: 'BR', lat: -23.55, lon: -46.63 };

const RELAY = { udp: true, ipv6: false, portsVary: true, captive: false };

function connection(path: 'relay' | 'direct' | null | 'none'): WorldsConnection {
  return {
    relays: [
      { name: 'gru1.relay.example.test', place: GRU, ms: 212 },
      { name: 'relay.example.test', place: FRA, ms: 41 },
      { name: 'silent.relay.example.test', place: null, ms: null },
      { name: 'ams1.relay.example.test', place: AMS, ms: 46 },
    ],
    measuredSecs: 30,
    guest:
      path === 'none'
        ? null
        : {
            room: ROOM,
            path,
            relay: path === 'relay' ? 'relay.example.test' : null,
            ms: path === 'direct' ? 23 : path === 'relay' ? 74 : null,
            history: [70, 74, 96],
            lostTenths: 4,
          },
    network: RELAY,
  };
}

function setup(answer: (again: boolean) => WorldsConnection) {
  const asked: boolean[] = [];
  mockIPC((cmd, args) => {
    if (cmd !== 'worlds_connection') return null;
    const again = (args as { again: boolean }).again;
    asked.push(again);
    return answer(again);
  });
  const onClose = vi.fn();
  render(<ConnectionCheck room={ROOM} host="Host_Player" onClose={onClose} />);
  return { asked, onClose };
}

const dialog = () => screen.getByRole('dialog');

describe('the connection check', () => {
  beforeEach(() => {
    // Still, so numbers show at once; one test turns motion back on.
    document.documentElement.dataset.motion = 'off';
  });

  afterEach(() => {
    cleanup();
    delete document.documentElement.dataset.motion;
    vi.useRealTimers();
  });

  it('shows the route through the relay with a ping per leg, and never an address', async () => {
    setup(() => connection('relay'));
    const route = await waitFor(() => {
      const list = dialog().querySelector('ol');
      expect(list).not.toBeNull();
      return list as HTMLElement;
    });
    expect(route.dataset.path).toBe('relay');
    expect(within(route).getByText('Frankfurt')).toBeTruthy();
    expect(within(route).getByText('41 ms')).toBeTruthy();
    expect(within(route).getByText('≈ 33 ms')).toBeTruthy();
    expect(within(route).getByText('74 ms total')).toBeTruthy();
    expect(within(route).getByText('0.4 % of packets lost')).toBeTruthy();
    expect(dialog().textContent).not.toMatch(/example|relay\./);
    expect(screen.getByText(/new port for every address/)).toBeTruthy();
  });

  it('folds the relay away when the game goes direct', async () => {
    setup(() => connection('direct'));
    await waitFor(() => {
      expect(dialog().querySelector('ol')?.dataset.path).toBe('direct');
    });
    const folded = dialog().querySelectorAll('ol > [data-folded]');
    expect(folded).toHaveLength(2);
    folded.forEach((part) => {
      expect(part.getAttribute('aria-hidden')).toBe('true');
    });
    expect(screen.getByText(/Direct/)).toBeTruthy();
    expect(screen.getByText(/Our relays are/)).toBeTruthy();
    expect(screen.queryByText(/Why not direct/)).toBeNull();
  });

  it('says the route comes once in the game, and lists the relays nearest first', async () => {
    setup(() => connection('none'));
    await screen.findByText(/You’ll see the route to the host/);
    expect(dialog().querySelector('ol')).toBeNull();
    const rows = within(dialog().querySelector('ul') as HTMLElement).getAllByRole('button');
    expect(rows.map((row) => row.textContent)).toEqual([
      expect.stringMatching(/^Frankfurt.*41 ms.*Spare$/),
      expect.stringMatching(/^Amsterdam.*46 ms.*Spare$/),
      expect.stringMatching(/^São Paulo.*212 ms.*Spare$/),
      expect.stringMatching(/^Our relay.*No answer$/),
    ]);
  });

  it('marks a relay on the map and in the list together while one of them is pointed at', async () => {
    setup(() => connection('relay'));
    const pin = await screen.findByRole('button', {
      name: /^Amsterdam, Netherlands: 46 ms, Spare$/,
    });
    const row = within(dialog().querySelector('ul') as HTMLElement).getAllByRole('button')[1];
    expect(row?.textContent).toMatch(/^Amsterdam/);
    fireEvent.mouseEnter(row as HTMLElement);
    expect(pin.className).toMatch(/pinHot/);
    fireEvent.mouseLeave(row as HTMLElement);
    expect(pin.className).not.toMatch(/pinHot/);
    fireEvent.focus(pin);
    expect(row?.parentElement?.className).toMatch(/relayHot/);
    expect(
      screen.getByRole('button', { name: /^Frankfurt, Germany: 41 ms, In use$/ }),
    ).toBeTruthy();
  });

  it('zooms into Europe from a pin there and back from the scale switch', async () => {
    setup(() => connection('relay'));
    const pin = await screen.findByRole('button', { name: /^Frankfurt, Germany:/ });
    const map = dialog().querySelector('figure') as HTMLElement;
    expect(map.dataset.view).toBe('world');
    fireEvent.click(pin);
    expect(map.dataset.view).toBe('europe');
    // The part of the world grid in view: Europe is 48 of its 180 columns.
    const viewport = map.querySelector('.viewport') as HTMLElement;
    await waitFor(() => {
      expect(Number(viewport.style.getPropertyValue('--w'))).toBeCloseTo(48);
    });
    fireEvent.click(screen.getByRole('radio', { name: 'Whole world' }));
    expect(map.dataset.view).toBe('world');
    await waitFor(() => {
      expect(viewport.style.getPropertyValue('--w')).toBe('180');
    });
  });

  it('measures again on its button and keeps asking while open', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { asked } = setup(() => connection('relay'));
    await screen.findByText(/measured/);
    fireEvent.click(screen.getByRole('button', { name: /Check again/ }));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4500);
    });
    expect(asked[0]).toBe(false);
    expect(asked).toContain(true);
    expect(asked.filter((again) => !again).length).toBeGreaterThanOrEqual(2);
  });

  it('copies a report with codes and numbers only', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.assign(navigator, { clipboard: { writeText } });
    setup(() => connection('relay'));
    await screen.findByText(/measured/);
    fireEvent.click(screen.getByRole('button', { name: /Copy report/ }));
    await screen.findByText('Report copied');
    const text = (writeText.mock.calls[0] as unknown as [string])[0];
    expect(text).toContain('Path: relay fra');
    expect(text).not.toMatch(/example|Host_Player|6f1d3b8e/);
  });

  it('counts a ping up to its value when motion is on', async () => {
    delete document.documentElement.dataset.motion;
    setup(() => connection('relay'));
    const route = await waitFor(() => {
      const list = dialog().querySelector('ol');
      expect(list).not.toBeNull();
      return list as HTMLElement;
    });
    await waitFor(
      () => {
        expect(within(route).getByText('74 ms total')).toBeTruthy();
        expect(within(route).getByText('41 ms')).toBeTruthy();
      },
      // The count lasts 0.7 s; a loaded runner draws its frames much later.
      { timeout: 15_000 },
    );
  });
});

describe('the connection facts', () => {
  it('places pin words where they cover no pin, no other words and not the scale switch', () => {
    const size = { w: 100, h: 20, gap: 12 };
    const sides = placeWords(
      [
        { name: 'fra', x: 200, y: 50, ...size, first: 'above' },
        { name: 'ams', x: 185, y: 60, ...size },
        { name: 'dme', x: 300, y: 45, ...size },
        { name: 'edge', x: 590, y: 100, ...size },
      ],
      600,
      200,
      [{ l: 400, t: 0, r: 600, b: 52 }],
    );
    expect(sides.fra).toBe('above');
    // Amsterdam's words go left, clear of Frankfurt's block; Moscow's would cover the
    // switch on the right and Frankfurt's words on the left, so they go above.
    expect(sides.ams).toBe('left');
    expect(sides.dme).toBe('above');
    // At the right edge, the words turn left.
    expect(sides.edge).toBe('left');
  });

  it('orders relays by ping, the silent ones last in the service order', () => {
    const order = nearestFirst(connection('none').relays).map((r) => r.place?.code ?? '-');
    expect(order).toEqual(['fra', 'ams', 'gru', '-']);
    const junk = nearestFirst([
      { name: 'a', place: null, ms: -1 },
      { name: 'b', place: null, ms: 1.5 },
      { name: 'c', place: null, ms: 5 },
      { name: 'd', place: null, ms: 1e9 },
    ]);
    expect(junk.map((r) => r.name)).toEqual(['c', 'a', 'b', 'd']);
  });

  it('says why not direct from the network check', () => {
    expect(whyText(null)).toMatch(/isn’t finished/);
    expect(whyText({ ...RELAY, captive: true })).toMatch(/sign in/);
    expect(whyText({ ...RELAY, udp: false })).toMatch(/Your network/);
    expect(whyText(RELAY)).toMatch(/new port/);
    expect(whyText({ ...RELAY, portsVary: false })).toMatch(/host's router/);
  });

  it('writes no address, nick or room into the report, and no junk code', () => {
    const c = connection('relay');
    c.relays.push({
      name: 'evil.example.test',
      place: { ...AMS, code: '<script>' },
      ms: 50,
    });
    const text = connectionReport(c, ROOM, new Date('2026-11-02T20:00:00Z'));
    expect(text).toBe(
      [
        'Connection check 2026-11-02T20:00Z',
        'Path: relay fra',
        'Ping to host: 74 ms (last 3 looks: 70-96 ms)',
        'Ping to relay: 41 ms',
        'Lost packets: 0.4 %',
        'Relays: fra 41 ms (in use), ams 46 ms, unknown 50 ms, gru 212 ms, unknown no answer',
        'Relays measured: 30 s ago',
        'Network: UDP yes, IPv6 no, ports vary yes, sign-in page no',
      ].join('\n'),
    );
    expect(connectionReport(connection('relay'), 'another room')).toContain(
      'Path: not in the game',
    );
  });
});
