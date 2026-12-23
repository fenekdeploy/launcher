import { afterEach, describe, expect, it } from 'vitest';
import { askDriverBeforeLaunch, forgetDriversPlayed, onDriverQuestion } from './launchCheck';
import type { DriverQuestion } from './launchCheck';
import type { BrokenDriver } from './contracts';

const intel: BrokenDriver = { maker: 'intel', version: '31.0.101.2111', fix: '31.0.101.2125' };

describe('askDriverBeforeLaunch', () => {
  afterEach(() => {
    forgetDriversPlayed();
  });

  it('starts at once without a listed driver or anything on screen to ask with', async () => {
    expect(await askDriverBeforeLaunch(null)).toBe(true);
    expect(await askDriverBeforeLaunch(intel)).toBe(true);
  });

  it('asks, and never again about a version played on anyway', async () => {
    let asked: DriverQuestion | null = null;
    const stop = onDriverQuestion((question) => {
      asked = question;
    });
    try {
      const notNow = askDriverBeforeLaunch(intel);
      expect(asked).not.toBeNull();
      (asked as DriverQuestion | null)?.answer(false);
      expect(await notNow).toBe(false);
      expect(asked).toBeNull();

      const anyway = askDriverBeforeLaunch(intel);
      (asked as DriverQuestion | null)?.answer(true);
      expect(await anyway).toBe(true);

      // The same version starts without a question; another one is asked about.
      expect(await askDriverBeforeLaunch(intel)).toBe(true);
      expect(asked).toBeNull();
      void askDriverBeforeLaunch({ ...intel, version: '31.0.101.2112' });
      expect(asked).not.toBeNull();
      (asked as DriverQuestion | null)?.answer(false);
    } finally {
      stop();
    }
  });
});
