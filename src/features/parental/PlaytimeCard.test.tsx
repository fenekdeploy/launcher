import { render, screen, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { PlaytimeView } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { instanceFixture } from '../../test/fixtures';
import { PlaytimeCard } from './PlaytimeCard';
import { blockMinutes, blocksFor, minutesText } from './time';

const t = strings.parental;

const week: PlaytimeView = {
  todayMinutes: 40,
  weekMinutes: 380,
  totalMinutes: 2410,
  days: [35, 0, 80, 45, 120, 60, 40].map((minutes, i) => ({
    day: `2026-11-${String(30 - 6 + i).padStart(2, '0')}`,
    minutes,
  })),
};

describe('PlaytimeCard', () => {
  it('shows the totals and every day with its time in words', async () => {
    mockIPC((cmd) => (cmd === 'instance_playtime' ? week : undefined));
    render(<PlaytimeCard instance={instanceFixture({ playedMinutes: 2410 })} />);
    const days = await screen.findByRole('list', { name: t.week });
    expect(screen.getByText(minutesText(2410))).toBeInTheDocument();
    const items = within(days).getAllByRole('listitem');
    expect(items).toHaveLength(7);
    expect(items[2]).toHaveTextContent(minutesText(80));
    expect(items[1]).toHaveTextContent('—');
  });

  it('shows nothing before the first game', async () => {
    mockIPC((cmd) =>
      cmd === 'instance_playtime' ? { ...week, totalMinutes: 0, days: [] } : undefined,
    );
    const { container } = render(<PlaytimeCard instance={instanceFixture()} />);
    await Promise.resolve();
    expect(container).toBeEmptyDOMElement();
  });

  it('fits the longest day into at most 8 blocks and gives any play one', () => {
    expect(blockMinutes(120)).toBe(15);
    expect(blockMinutes(121)).toBe(30);
    expect(blockMinutes(600)).toBe(120);
    expect(blockMinutes(100_000)).toBe(1440);
    expect(blocksFor(0, 15)).toBe(0);
    expect(blocksFor(3, 15)).toBe(1);
    expect(blocksFor(120, 15)).toBe(8);
    expect(blocksFor(100_000, 1440)).toBe(8);
  });
});
