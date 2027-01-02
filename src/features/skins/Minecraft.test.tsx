import { strings } from '../../lib/strings';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type {
  AccountSummary,
  Closet,
  LauncherAccountView,
  McSkinView,
  MicrosoftAccount,
} from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { pngSize } from './minecraft';
import { SkinsView } from './SkinsView';

// A 64×64 PNG's signature and header, as a `data:` URL.
const PNG64 = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAYAAAAAAAAA';
const hash = (n: number) => n.toString(16).padStart(64, '0');
const A = '0123456789abcdef0123456789abcdef';
const B = 'fedcba9876543210fedcba9876543210';
const CAPE = '1981aad3-73a1-4c8e-8ae6-46e8d7ab6c2a';

type Call = { cmd: string; args: Record<string, unknown> };

function account(id: string, name: string): MicrosoftAccount {
  return { profileId: id, profileName: name, state: 'verified_access', error: null };
}

function mcView(overrides: Partial<McSkinView> = {}): McSkinView {
  return {
    accounts: [{ id: A, name: 'Kotofey' }],
    account: { id: A, name: 'Kotofey' },
    skin: { src: PNG64, slim: false },
    capes: [
      { id: CAPE, name: 'Migrator', src: null, worn: true },
      { id: 'other', name: 'Minecon 2016', src: null, worn: false },
    ],
    history: [{ key: hash(9), src: PNG64, slim: true, at: 1_800_000_000 }],
    changedElsewhere: false,
    ...overrides,
  };
}

function closet(overrides: Partial<Closet> = {}): Closet {
  return {
    worn: { skin: null, cape: null, uploads: { left: 7, resetSeconds: 600 } },
    items: [
      {
        basedOn: null,
        id: '1'.padStart(32, '0'),
        kind: 'skin',
        name: 'Fox',
        favourite: false,
        created: 1_700_000_000,
        worn: 0,
        texture: { hash: hash(1), slim: true, width: 128, height: 128, frames: 1, frameMs: [] },
      },
    ],
    sets: [],
    limits: { skins: 30, capes: 10, sets: 20 },
    ...overrides,
  };
}

function backend(answers: Record<string, unknown>): Call[] {
  const calls: Call[] = [];
  mockIPC(
    (cmd, args) => {
      const given = (args ?? {}) as Record<string, unknown>;
      calls.push({ cmd, args: given });
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      if (cmd in answers) {
        const answer = answers[cmd];
        const value =
          typeof answer === 'function'
            ? (answer as (a: Record<string, unknown>) => unknown)(given)
            : answer;
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        if (typeof value === 'string' && cmd !== 'skins_texture') throw value;
        return value;
      }
      if (cmd === 'skins_wardrobe') return closet();
      if (cmd === 'skins_texture') return PNG64;
      if (cmd === 'mc_skin_state') return mcView();
      return null;
    },
    { shouldMockEvents: true },
  );
  return calls;
}

const named = (calls: Call[], cmd: string) => calls.filter((c) => c.cmd === cmd);

function render_(launcher: boolean, accounts: MicrosoftAccount[]) {
  const base = snapshotFixture();
  const launcherAccount: LauncherAccountView = launcher
    ? {
        id: 'acc-1',
        nick: 'Steve_2',
        emailVerified: true,
        signingIn: false,
        needsSignIn: false,
        problem: null,
        phoneOperationId: null,
      }
    : base.account.launcherAccount;
  const summary: AccountSummary = {
    ...base.account,
    accounts,
    defaultProfile: accounts.length > 1 ? { kind: 'microsoft', id: B } : null,
    launcherAccount,
  };
  render(<SkinsView snapshot={{ ...base, account: summary }} />);
}

async function wardrobe(answers: Record<string, unknown> = {}, accounts = [account(A, 'Kotofey')]) {
  const calls = backend(answers);
  render_(true, accounts);
  await screen.findByRole('tablist', { name: 'Wardrobe' });
  return calls;
}

function tryOn(name: string) {
  fireEvent.click(screen.getByRole('button', { name: `Try on “${name}”` }));
}

afterEach(cleanup);

describe('the skin in Minecraft itself', () => {
  it('puts a wardrobe skin on in Minecraft by its hash, and says it went', async () => {
    const calls = await wardrobe({ mc_skin_wear: mcView() });
    tryOn('Fox');
    const bar = screen.getByRole('region', { name: 'Trying on' });
    // An HD skin goes as a 64×64 copy, and the bar says so.
    expect(within(bar).getByText(/64 × 64/)).toBeVisible();
    fireEvent.click(within(bar).getByRole('button', { name: 'More actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'In Minecraft' }));
    await waitFor(() => {
      expect(named(calls, 'mc_skin_wear')).toHaveLength(1);
    });
    expect(named(calls, 'mc_skin_wear')[0]?.args).toEqual({
      profileId: A,
      source: { from: 'texture', hash: hash(1), slim: true },
    });
    expect(
      (await screen.findAllByText(/Now wearing it in Minecraft\. Everyone can/)).length,
    ).toBeGreaterThan(0);
    // Nothing was worn in the launcher.
    expect(named(calls, 'skins_wardrobe_change')).toHaveLength(0);
  });

  it('wears everywhere: Minecraft first, then the launcher, and stops when Minecraft refused', async () => {
    let refuse = true;
    const calls = await wardrobe({
      mc_skin_wear: () => (refuse ? 'rate_limited' : mcView()),
      skins_wardrobe_change: closet(),
    });
    tryOn('Fox');
    const everywhere = () => {
      fireEvent.click(screen.getByRole('button', { name: 'More actions' }));
      fireEvent.click(screen.getByRole('menuitem', { name: 'Wear everywhere' }));
    };
    everywhere();
    expect(await screen.findByText('Too many tries. Try again in a minute.')).toBeVisible();
    expect(named(calls, 'skins_wardrobe_change')).toHaveLength(0);
    refuse = false;
    everywhere();
    expect(
      (await screen.findAllByText('Now wearing it in the launcher and in Minecraft.')).length,
    ).toBeGreaterThan(0);
    const order = calls
      .map((c) => c.cmd)
      .filter((c) => c === 'mc_skin_wear' || c === 'skins_wardrobe_change');
    expect(order).toEqual(['mc_skin_wear', 'mc_skin_wear', 'skins_wardrobe_change']);
  });

  it('offers "Wear in Minecraft" in a skin card menu', async () => {
    const calls = await wardrobe({ mc_skin_wear: mcView() });
    const card = screen.getByRole('button', { name: 'Try on “Fox”' }).closest('li');
    if (card === null) throw new Error('no card');
    fireEvent.click(within(card).getByRole('button', { name: 'Actions: Fox' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Wear in Minecraft' }));
    await waitFor(() => {
      expect(named(calls, 'mc_skin_wear')).toHaveLength(1);
    });
  });

  it('shows no Minecraft button without a Microsoft account, and says why on the tab', async () => {
    const calls = await wardrobe({}, []);
    tryOn('Fox');
    expect(screen.queryByRole('button', { name: 'In Minecraft' })).toBeNull();
    fireEvent.click(screen.getByRole('tab', { name: 'Microsoft' }));
    expect(screen.getByText(/Add a Microsoft account with Minecraft/)).toBeVisible();
    expect(named(calls, 'mc_skin_state')).toHaveLength(0);
  });

  it('shows the skin, the kept ones and the capes, and changes them', async () => {
    const calls = await wardrobe({
      mc_skin_cape: mcView({ capes: mcView().capes.map((c) => ({ ...c, worn: false })) }),
      mc_skin_restore: mcView({ history: [] }),
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Microsoft' }));
    const panel = screen.getByRole('tabpanel');
    expect(await within(panel).findByText('Now in Minecraft')).toBeVisible();
    expect(within(panel).getByRole('button', { name: 'Migrator' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    fireEvent.click(within(panel).getByRole('button', { name: 'No cape' }));
    await waitFor(() => {
      expect(named(calls, 'mc_skin_cape')[0]?.args).toEqual({ profileId: A, capeId: null });
    });
    expect((await screen.findAllByText('Cape removed in Minecraft.')).length).toBeGreaterThan(0);
    fireEvent.click(within(panel).getByRole('button', { name: /^Put back/ }));
    await waitFor(() => {
      expect(named(calls, 'mc_skin_restore')[0]?.args).toEqual({ profileId: A, key: hash(9) });
    });
    expect(await within(panel).findByText(/capes Mojang has given/)).toBeVisible();
  });

  it('shows the skin worn in Minecraft on the character, and one it wore when pressed', async () => {
    await wardrobe({});
    fireEvent.click(screen.getByRole('tab', { name: 'Microsoft' }));
    const panel = screen.getByRole('tabpanel');
    const now = (await within(panel).findByText('Now in Minecraft')).closest('button');
    expect(now).toHaveAttribute('aria-pressed', 'true');
    // The character shows it, though nothing is tried on in the launcher.
    expect(await screen.findByRole('img', { name: 'Skin from the front' })).toBeVisible();
    expect(screen.queryByRole('region', { name: 'Trying on' })).toBeNull();
    const kept = within(panel)
      .getAllByRole('button', { pressed: false })
      .find((b) => b.closest('li')?.textContent.includes('Put back') === true);
    expect(kept).toBeDefined();
    fireEvent.click(kept as HTMLElement);
    expect(kept).toHaveAttribute('aria-pressed', 'true');
    expect(now).toHaveAttribute('aria-pressed', 'false');
  });

  it('says a change made on minecraft.net until it is seen', async () => {
    const calls = await wardrobe({
      mc_skin_state: mcView({ changedElsewhere: true }),
      mc_skin_seen: mcView(),
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Microsoft' }));
    expect(await screen.findByText(/changed on minecraft\.net/)).toBeVisible();
    fireEvent.click(within(screen.getByRole('tabpanel')).getByRole('button', { name: 'Got it' }));
    await waitFor(() => {
      expect(screen.queryByText(/changed on minecraft\.net/)).toBeNull();
    });
    expect(named(calls, 'mc_skin_seen')).toHaveLength(1);
  });

  it('says what went wrong and asks again', async () => {
    let answer: unknown = 'sign_in';
    await wardrobe({ mc_skin_state: () => answer });
    fireEvent.click(screen.getByRole('tab', { name: 'Microsoft' }));
    expect(await screen.findByText(/Sign in to your Microsoft account again/)).toBeVisible();
    answer = mcView();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('Now in Minecraft')).toBeVisible();
  });

  it('changes the account of several', async () => {
    const calls = await wardrobe(
      {
        mc_skin_state: (args: Record<string, unknown>) =>
          args.profileId === B ? mcView({ account: { id: B, name: 'Second' } }) : mcView(),
      },
      [account(A, 'Kotofey'), account(B, 'Second')],
    );
    fireEvent.click(screen.getByRole('tab', { name: 'Microsoft' }));
    // The account played as comes first.
    await waitFor(() => {
      expect(named(calls, 'mc_skin_state')[0]?.args).toEqual({ profileId: B });
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Microsoft account: Second' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Kotofey' }));
    await waitFor(() => {
      expect(named(calls, 'mc_skin_state').at(-1)?.args).toEqual({ profileId: A });
    });
  });
});

describe('before the launcher account', () => {
  it('puts a skin of ours on in Minecraft through the core, as a picked file', async () => {
    const calls = backend({ mc_skin_wear: mcView(), skins_take: null });
    render_(false, [account(A, 'Kotofey')]);
    const bar = await screen.findByRole('region', { name: 'Trying on' });
    fireEvent.click(within(bar).getByRole('button', { name: 'More actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'In Minecraft' }));
    await waitFor(() => {
      expect(named(calls, 'mc_skin_wear')).toHaveLength(1);
    });
    expect(named(calls, 'skins_take')[0]?.args).toMatchObject({ kind: 'skin', name: 'fox.png' });
    expect(named(calls, 'mc_skin_wear')[0]?.args).toEqual({
      profileId: A,
      source: { from: 'picked', slim: false },
    });
    expect((await screen.findAllByText(/Now wearing it in Minecraft\./)).length).toBeGreaterThan(0);
  });

  it('asks to sign in before wearing everywhere, and Minecraft waits too', async () => {
    const calls = backend({ mc_skin_wear: mcView() });
    render_(false, [account(A, 'Kotofey')]);
    const bar = await screen.findByRole('region', { name: 'Trying on' });
    fireEvent.click(within(bar).getByRole('button', { name: 'More actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Wear everywhere' }));
    expect(
      await screen.findByText('Sign in to your Fenek account to save and wear skins.'),
    ).toBeVisible();
    expect(named(calls, 'mc_skin_wear')).toHaveLength(0);
  });
});

describe('pngSize', () => {
  it('reads a PNG header and nothing else', () => {
    expect(pngSize(PNG64)).toEqual({ width: 64, height: 64 });
    for (const junk of [
      '',
      'data:image/png;base64,!!!',
      'data:text/html;base64,PGh0bWw+',
      PNG64.slice(0, 40),
    ]) {
      expect(pngSize(junk)).toBeNull();
    }
  });
});

describe('every refusal of Minecraft', () => {
  it.each([
    'no_account',
    'network',
    'no_minecraft',
    'rate_limited',
    'refused',
    'not_a_skin',
    'gone',
    'server',
  ] as const)('says it in its own words: %s', async (problem) => {
    await wardrobe({ mc_skin_state: () => problem });
    fireEvent.click(screen.getByRole('tab', { name: 'Microsoft' }));
    expect(
      (await screen.findAllByText(strings.accounts.skins.minecraft.problems[problem]))[0],
    ).toBeVisible();
  });
});
