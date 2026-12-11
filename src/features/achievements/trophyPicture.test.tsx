import { render, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { DecorCatalog, DecorItem } from '../../lib/contracts';
import { Picture } from '../instances/WorldAdvancements';
import { CardTrophy } from './parts';

const own: DecorItem = {
  id: 'chest_charm',
  slot: 'waist',
  unlock: 'trophy',
  achievement: null,
  autoColour: false,
  preview: 'a'.repeat(64),
  model: 'b'.repeat(64),
  slim: null,
  texture: { hash: 'c'.repeat(64), width: 64, height: 64, frames: 1, frameMs: [] },
  slots: null,
  place: 'hip',
  otherHip: null,
};

const shaped: DecorCatalog = {
  items: [],
  trophyItems: [own],
  trophyForms: { items: { 'minecraft:chest': 'chest_charm' }, rules: [], default: 'charm' },
};

describe('trophy pictures', () => {
  it('shows the own shape of an item the core could not draw', async () => {
    const asked: string[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'skins_decor_catalog') return shaped;
      if (cmd === 'skins_decor_preview') {
        asked.push((args as { hash: string }).hash);
        return 'data:image/png;base64,own';
      }
      return null;
    });
    const { container } = render(<CardTrophy item="minecraft:chest" earned={false} />);
    await waitFor(() => {
      expect(container.querySelector('img')?.getAttribute('src')).toBe('data:image/png;base64,own');
    });
    expect(asked).toEqual(['a'.repeat(64)]);
  });

  it("shows an undrawn advancement's trophy shape in place of its icon", async () => {
    mockIPC((cmd) => {
      if (cmd === 'skins_decor_catalog') return shaped;
      if (cmd === 'skins_decor_preview') return 'data:image/png;base64,own';
      return null;
    });
    const { container } = render(<Picture icon="minecraft:chest" icons={{}} />);
    await waitFor(() => {
      expect(container.querySelector('img')?.getAttribute('src')).toBe('data:image/png;base64,own');
    });
  });
});
