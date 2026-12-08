import { readdirSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import book from '../../../shared/achievements.json';
import { badgeUrl } from './icons';

const ids = (book.groups as { items: { id: string; icon: string }[] }[]).flatMap((g) =>
  g.items.map((i) => i.id),
);
const files = readdirSync('src/features/achievements/icons');

describe('achievement pictures', () => {
  it('has a drawing for every achievement the built-in book holds', () => {
    for (const id of ids) expect(files, id).toContain(`${id}.webp`);
  });

  it('names no drawing the book does not hold', () => {
    for (const f of files) expect(ids).toContain(f.replace(/(\.anim)?\.webp$/, ''));
  });

  it('plays the moving picture only big and earned', () => {
    expect(badgeUrl('hours_100', 'fenek_hot', 128, true)).toContain('hours_100.anim');
    expect(badgeUrl('hours_100', 'fenek_hot', 40, true)).not.toContain('.anim');
    expect(badgeUrl('hours_100', 'fenek_hot', 128, false)).not.toContain('.anim');
  });

  it('falls back to the emote for an id it has no drawing of', () => {
    expect(badgeUrl('new_one', 'fenek_hi', 56, true)).toContain('fenek_hi');
  });
});
