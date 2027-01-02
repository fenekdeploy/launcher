import { mockIPC } from '@tauri-apps/api/mocks';
import { expect, it } from 'vitest';
import type { DecorCatalog, DecorItem } from '../../lib/contracts';
import { wearRewards } from './rewards';

const decor = (id: string, slot: DecorItem['slot']) => ({ id, slot }) as DecorItem;
const WINGS = decor('wings', 'back');
const CROWN = decor('crown', 'head');
const CATALOG: DecorCatalog = {
  items: [WINGS, CROWN],
  trophyItems: [],
  trophyForms: { items: {}, rules: [], default: 'charm' },
};

it('puts on both of two rewards pressed one after another, also after a failure', async () => {
  let worn: string[] = [];
  let down = true;
  const mine = () => ({ worn, open: ['wings', 'crown'], trophies: [] });
  mockIPC(async (cmd, args) => {
    if (cmd === 'skins_decor_mine') return mine();
    // The service answers later than the next press comes.
    await new Promise((done) => setTimeout(done, 5));
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    if (down) throw 'network';
    worn = (args as { ids: string[] }).ids;
    return mine();
  });
  await expect(wearRewards([WINGS], CATALOG)).rejects.toBe('network');
  down = false;
  await Promise.all([wearRewards([WINGS], CATALOG), wearRewards([CROWN], CATALOG)]);
  expect(worn).toEqual(['wings', 'crown']);
});
