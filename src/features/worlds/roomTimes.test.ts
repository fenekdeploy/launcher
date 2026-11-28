import { describe, expect, it } from 'vitest';
import type { WorldsActivity } from '../../lib/contracts';
import { openings, timesOpened, usualHours, weekHours } from './roomTimes';

const ROOM = '0b6f2c1e-5d4a-4f3b-9c2d-1e0f9a8b7c6d';

/** Unix seconds of a local date and time. */
const at = (day: number, hour: number, minute = 0) =>
  Math.floor(new Date(2026, 9, day, hour, minute).getTime() / 1000);

const event = (kind: WorldsActivity['kind'], seconds: number): WorldsActivity => ({
  room: ROOM,
  kind,
  at: seconds,
  nick: null,
});

/** An evening the world was open, on a day of October 2026. */
const evening = (day: number, from: number, to: number, toDay = day) => [
  event('opened', at(day, from)),
  event('came', at(day, from, 10)),
  event('closed', at(toDay, to)),
];

describe('when a room is open', () => {
  it('pairs each opening with the closing after it, newest first or not', () => {
    const events = [...evening(26, 19, 23), ...evening(27, 18, 20)].reverse();
    expect(openings(events, false, at(28, 12))).toEqual([
      { from: at(26, 19), to: at(26, 23) },
      { from: at(27, 18), to: at(27, 20) },
    ]);
  });

  it('counts a world open now until now, and drops one whose closing is lost', () => {
    const events = [event('closed', at(25, 2)), event('opened', at(26, 19))];
    expect(openings(events, true, at(26, 21))).toEqual([{ from: at(26, 19), to: at(26, 21) }]);
    expect(openings(events, false, at(26, 21))).toEqual([]);
  });

  it('counts a host that never closed for a day at most, and ignores junk', () => {
    const events = [
      event('opened', at(1, 10)),
      event('closed', at(5, 10)),
      event('closed', at(1, 9)),
      { ...event('opened', Number.NaN) },
    ];
    expect(openings(events, false, at(6, 0))).toEqual([{ from: at(1, 10), to: at(2, 10) }]);
  });

  it('says the usual hours only from three openings, across midnight too', () => {
    const two = openings([...evening(20, 19, 23), ...evening(21, 19, 23)], false, at(30, 0));
    expect(usualHours(two)).toBeNull();
    const three = openings(
      [...evening(20, 19, 23), ...evening(21, 20, 22), ...evening(22, 19, 1, 23)],
      false,
      at(30, 0),
    );
    expect(usualHours(three)).toEqual({ from: 19, to: 23 });
    const late = openings(
      [...evening(20, 22, 1, 21), ...evening(21, 22, 2, 22), ...evening(22, 23, 1, 23)],
      false,
      at(30, 0),
    );
    expect(usualHours(late)).toEqual({ from: 22, to: 1 });
  });

  it('adds up the hours by day of the week, Monday first', () => {
    // 26 October 2026 is a Monday, 31 October a Saturday.
    const list = openings(
      [...evening(26, 19, 21), ...evening(31, 18, 22), ...evening(24, 18, 19)],
      false,
      at(31, 23),
    );
    expect(weekHours(list)).toEqual([2, 0, 0, 0, 0, 5, 0]);
    expect(timesOpened([...evening(26, 19, 21), ...evening(31, 18, 22)])).toBe(2);
  });
});
