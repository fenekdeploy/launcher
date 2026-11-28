import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ModsReview } from '../../lib/contracts';
import { ProjectReview } from './ProjectReview';
import { reviewParts } from './reviewParts';

afterEach(cleanup);

const shot = (caption: string, after: number) => ({
  caption,
  after,
  thumb: `https://files-mods.lapi.sh/i/${caption}-t.jpg`,
  full: `https://files-mods.lapi.sh/i/${caption}.jpg`,
  anim: null,
});

const review: ModsReview = {
  at: 1_800_000_000,
  lang: 'en',
  summary: 'Our short words.',
  sections: [
    {
      heading: 'In the kitchen',
      list: false,
      claims: [
        { text: 'A pot cooks.', lead: true },
        { text: 'A board cuts.', lead: false },
        { text: 'Soup heals.', lead: false },
      ],
      pictures: [shot('pot', 0), shot('board', 1), shot('knife', 1), shot('soup', 2)],
      tables: [
        {
          id: 'food',
          title: 'Food',
          columns: ['Food', 'Hunger'],
          rows: [
            { cells: ['Stew', '14'], plain: false },
            { cells: ['Bread', '5'], plain: true },
          ],
        },
      ],
    },
    {
      heading: 'In short',
      list: true,
      claims: [{ text: 'Worth it.', lead: false }],
      pictures: [],
      tables: [],
    },
  ],
  table: [
    { label: 'Card', plain: 'Mesa', with: 'Mesa', change: '', clear: false, tone: '' },
    { label: 'Frames', plain: '60', with: '59', change: '-1%', clear: false, tone: 'worse' },
  ],
  tableAt: 1,
};

describe('reviewParts', () => {
  it('ends a part at each claim with pictures and at the last claim', () => {
    const parts = reviewParts(4, [shot('a', 1), shot('b', 1), shot('c', 2)]);
    expect(parts.map((p) => [p.from, p.to, p.pictures.length])).toEqual([
      [0, 2, 2],
      [2, 3, 1],
      [3, 4, 0],
    ]);
    expect(reviewParts(0, [])).toEqual([]);
  });
});

describe('ProjectReview', () => {
  it('lays a review out as the site does', () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    const { container } = render(<ProjectReview review={review} />);
    // The contents, each section a button that scrolls to it.
    const contents = screen.getByRole('navigation', { name: 'Contents' });
    fireEvent.click(contents.querySelectorAll('button')[1] as HTMLButtonElement);
    expect(scroll).toHaveBeenCalledTimes(1);
    // Each picture right after the claim it shows.
    const order = Array.from(container.querySelectorAll('p, figcaption')).map((e) => e.textContent);
    expect(order).toEqual([
      'Our short words.',
      'Contents',
      'A pot cooks.',
      'pot',
      'A board cuts.',
      'board',
      'knife',
      'Soup heals.',
      'soup',
    ]);
    // A lone picture is wide; a pair is not.
    const wide = (caption: string) =>
      screen.getByText(caption).closest('li')?.className.includes('reviewWide');
    expect(wide('pot')).toBe(true);
    expect(wide('board')).toBe(false);
    // The things table, its plain rows marked; the numbers with a whole row.
    expect(screen.getByText(/Food · grey rows/)).toBeDefined();
    expect(screen.getByText('Mesa').getAttribute('colspan')).toBe('3');
    expect(screen.getByText('-1%').className).toContain('muted');
    // The full-size view opens at the picture pressed, in the order shown.
    fireEvent.click(screen.getByRole('button', { name: /knife/ }));
    expect(screen.getByRole('dialog')).toBeDefined();
  });
});
