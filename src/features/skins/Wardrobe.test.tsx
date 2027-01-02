import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  AccountSummary,
  CapeFinish,
  CapeRecipe,
  CatalogEntry,
  CatalogPage,
  Closet,
  DecorCatalog,
  DroppedFile,
  LauncherAccountView,
  PickedTexture,
  SentEntry,
  SkinRecipe,
  SkinsProblem,
  Wardrobe,
  WardrobeChange,
  WardrobeItem,
  WardrobeSet,
  WornTexture,
} from '../../lib/contracts';
import { SKINS_PROBLEMS } from '../../lib/contracts';
import { MoreMenu } from '../../app/MoreMenu';
import { snapshotFixture } from '../../test/fixtures';
import { dropOn, dropped } from '../../test/fileDrop';
import { strings } from '../../lib/strings';
import { CreateSessionStore } from './createKit';
import { DecorPicker } from './Decor';
import { onOwnSkinChanged } from './ownSkin';
import { SkinsView } from './SkinsView';

/** What the stand-in editor saves with its picture: the name, slim arms, frame times. */
const editorSaves = vi.hoisted(() => ({
  current: ['Drawn', false, null] as [string, boolean, number[] | null],
}));

// The editor draws on a canvas the test page lacks; here it is a stand-in that saves
// one fixed picture, so the wardrobe's handling of what it saves is what is tested.
vi.mock('./editor/SkinEditor', () => ({
  SkinEditor: ({
    texts,
    busy,
    message,
    onSave,
    onBasedOn,
  }: {
    texts: { keep: string };
    busy: boolean;
    message: { text: string } | null;
    onSave: (
      png: string,
      name: string,
      slim: boolean,
      wear: boolean,
      frameMs: number[] | null,
    ) => void;
    onBasedOn?: (basedOn: unknown) => void;
  }) => (
    <>
      {message !== null && <p>{message.text}</p>}
      <button
        type="button"
        onClick={() => {
          onBasedOn?.({
            id: 'cccccccccc01',
            title: 'Old knight',
            author: 'Alex_99',
            credit: null,
            license: 'CC-BY-SA-4.0',
          });
        }}
      >
        Go on with a remix draft
      </button>
      <button
        type="button"
        aria-disabled={busy || undefined}
        onClick={() => {
          const [name, slim, frameMs] = editorSaves.current;
          onSave('data:image/png;base64,iVBORw0KGgo=', name, slim, false, frameMs);
        }}
      >
        {texts.keep}
      </button>
    </>
  ),
}));

const PNG = 'data:image/png;base64,iVBORw0KGgo=';
const id = (n: number) => n.toString(16).padStart(32, '0');
const hash = (n: number) => n.toString(16).padStart(64, '0');
const char = (code: number) => String.fromCodePoint(code);
/** Text set apart from the line around it, as the screen shows a file's or a nick's name. */
const isolated = (text: string) => `${char(0x2068)}${text}${char(0x2069)}`;

/** An answer the test gives when it chooses. */
function later() {
  let give: (value: unknown) => void = () => undefined;
  const answer = new Promise<unknown>((resolve) => {
    give = resolve;
  });
  return { answer, give };
}

function view(overrides: Partial<LauncherAccountView> = {}): LauncherAccountView {
  return {
    id: 'acc-1',
    nick: 'Steve_2',
    emailVerified: true,
    signingIn: false,
    needsSignIn: false,
    problem: null,
    phoneOperationId: null,
    ...overrides,
  };
}

function texture(n: number, overrides: Partial<WornTexture> = {}): WornTexture {
  return {
    hash: hash(n),
    slim: false,
    width: 64,
    height: 64,
    frames: 1,
    frameMs: [],
    ...overrides,
  };
}

function item(n: number, overrides: Partial<WardrobeItem> = {}): WardrobeItem {
  return {
    basedOn: null,
    id: id(n),
    kind: 'skin',
    name: `Skin ${String(n)}`,
    favourite: false,
    created: 1_700_000_000 + n,
    worn: 0,
    texture: texture(n),
    ...overrides,
  };
}

function cape(n: number, overrides: Partial<WardrobeItem> = {}): WardrobeItem {
  return item(n, {
    kind: 'cape',
    name: `Cape ${String(n)}`,
    texture: texture(n, { height: 32 }),
    ...overrides,
  });
}

function set(n: number, overrides: Partial<WardrobeSet> = {}): WardrobeSet {
  return {
    id: id(100 + n),
    name: `Set ${String(n)}`,
    favourite: false,
    created: 1_700_000_000 + n,
    worn: 0,
    skin: texture(n),
    cape: texture(50 + n, { height: 32 }),
    ...overrides,
  };
}

function closet(overrides: Partial<Closet> = {}): Closet {
  return {
    worn: { skin: null, cape: null, uploads: { left: 7, resetSeconds: 600 } },
    items: [],
    sets: [],
    limits: { skins: 30, capes: 10, sets: 20 },
    ...overrides,
  };
}

function picked(overrides: Partial<PickedTexture> = {}): PickedTexture {
  return {
    kind: 'skin',
    name: 'neon_walk.png',
    width: 64,
    height: 256,
    frames: 4,
    frameMs: [],
    source: 'png',
    notes: [],
    bytes: 3000,
    preview: PNG,
    slim: null,
    ...overrides,
  };
}

type Answer = unknown;
type Call = { cmd: string; args: Record<string, unknown> };

/** The core: a string answer to a skins command is thrown, as the core rejects with a
 * problem code; a function is asked with the command's arguments. */
/** The calls of the current test's core. */
let recorded: Call[] = [];

function backend(answers: Record<string, Answer>) {
  const calls: Call[] = [];
  recorded = calls;
  mockIPC(
    (cmd, args) => {
      const given = (args ?? {}) as Record<string, unknown>;
      calls.push({ cmd, args: given });
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      if (cmd === 'dropped_files') return droppedNext;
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
      if (cmd === 'skins_texture') return PNG;
      return null;
    },
    { shouldMockEvents: true },
  );
  return calls;
}

/** The Skins tab of a signed-in launcher account, with these answers. */
/** A PNG's signature and header: 64×64 (the page reads its size, then hands it on). */
const PICKED_PNG = 'iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAYAAAAAAAAA';

/** A picked file as the dialog gives it now (fixFile.ts fixes it on the page, then
 * `skins_take` checks it): what a test gives for `skins_pick` is the core's answer
 * to that take. */
function viaTake(answers: Record<string, Answer>): Record<string, Answer> {
  if (!('skins_pick' in answers) || 'skins_take' in answers) return answers;
  const answer = answers.skins_pick;
  const value = (args: Record<string, unknown>) =>
    typeof answer === 'function'
      ? (answer as (a: Record<string, unknown>) => unknown)(args)
      : answer;
  return {
    ...answers,
    skins_pick: async (args: Record<string, unknown>) =>
      (await value(args)) === null ? null : { name: 'picked.png', data: PICKED_PNG },
    skins_take: (args: Record<string, unknown>) => value(args),
  };
}

async function setup(answers: Record<string, Answer> = {}) {
  const calls = backend(viaTake(answers));
  const base = snapshotFixture();
  const account: AccountSummary = { ...base.account, launcherAccount: view() };
  render(<SkinsView snapshot={{ ...base, account }} />);
  await screen.findByRole('tablist', { name: 'Wardrobe' });
  return calls;
}

const named = (calls: Call[], cmd: string) => calls.filter((c) => c.cmd === cmd);
const changes = (calls: Call[]) =>
  named(calls, 'skins_wardrobe_change').map((c) => c.args.change as WardrobeChange);

/** The card of an entry, by its name. */
function card(name: string): HTMLElement {
  const li = screen.getByRole('button', { name: `Try on “${name}”` }).closest('li');
  if (li === null) throw new Error(`no card for ${name}`);
  return li;
}

/** Chooses an entry of a card's menu. */
function menu(name: string, entry: string) {
  fireEvent.click(within(card(name)).getByRole('button', { name: `Actions: ${name}` }));
  fireEvent.click(screen.getByRole('menuitem', { name: entry }));
}

/** What the core hands from the next drop. */
let droppedNext: DroppedFile[] = [];

/** Drops files on the tab's first card; the core hands them as they are given. */
async function drop(files: DroppedFile[]) {
  const target = screen.getByRole('button', { name: /^Upload a (skin|cape)/ }).closest('li');
  if (target === null) throw new Error('no drop target');
  droppedNext = files;
  const carried = { items: files.length, folders: 0, zips: 0 };
  const asked = () => named(recorded, 'dropped_files').length;
  const before = asked();
  await dropOn(target, carried);
  // The card listens for drops from an effect, and a busy card takes none: on a
  // loaded machine the first drop can come before either is ready. Drop again
  // for up to a second until the screen asks the core (a drop meant to be
  // ignored is still never asked for).
  for (let i = 0; i < 10 && asked() === before; i += 1) {
    await act(() => new Promise((done) => setTimeout(done, 100)));
    if (asked() === before) await dropOn(target, carried);
  }
}

/** The screen's status region (notices have their own). */
function status(): HTMLElement {
  const region = screen.getAllByRole('status').find((element) => element.tagName === 'P');
  if (region === undefined) throw new Error('no status region');
  return region;
}

/** Opens the stage's fold, then its view options (the "without the mod" look). */
function openViewOptions() {
  fireEvent.click(
    screen.getByRole('button', { name: 'Pose, view and background', expanded: false }),
  );
  const named = screen.getAllByRole('button', { name: 'Pose, view and background' });
  fireEvent.click(named[named.length - 1] as HTMLElement);
}

describe('the wardrobe', () => {
  it('shows what the account keeps, by kind, with nothing from the network', async () => {
    const calls = await setup({
      skins_wardrobe: closet({
        worn: { skin: texture(1), cape: null, uploads: { left: 7, resetSeconds: 600 } },
        items: [
          item(1),
          item(2, { texture: texture(2, { width: 128, height: 512, frames: 4, slim: true }) }),
          cape(3),
        ],
        sets: [set(1)],
      }),
    });
    const tabs = screen.getAllByRole('tab');
    expect(tabs.map((t) => t.textContent)).toEqual([
      'Wardrobe 4',
      'Cosmetics',
      'Catalog',
      'Create',
      'Microsoft',
    ]);
    expect(screen.getByRole('tab', { name: 'Wardrobe 4' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(screen.getByRole('button', { name: 'Skins 2' })).toHaveAttribute('aria-pressed', 'true');
    expect(within(card('Skin 1')).getByText('Worn')).toBeVisible();
    expect(within(card('Skin 2')).getByText('HD ×2')).toBeVisible();
    expect(within(card('Skin 2')).getByText('4 frames')).toBeVisible();
    expect(within(card('Skin 2')).getByText('Slim arms')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Try on “Cape 3”' })).not.toBeInTheDocument();
    // Nothing about limits while uploads are left.
    expect(screen.queryByText(/Uploads left this hour/)).not.toBeInTheDocument();
    expect(screen.getByText('Launcher account: Steve_2')).toBeVisible();
    // Pictures come from the core, by hash, each once: what is worn, the tab's cards in
    // their order, then the rest.
    await waitFor(() => {
      expect(named(calls, 'skins_texture')).toHaveLength(4);
    });
    expect(named(calls, 'skins_texture').map((c) => c.args.hash)).toEqual([
      hash(1),
      hash(2),
      hash(3),
      hash(51),
    ]);
    await waitFor(() => {
      expect(screen.queryByText('Loading…')).not.toBeInTheDocument();
    });
    expect(document.querySelector('img[src^="http"]')).toBeNull();
    // Opening it asks for nothing it does not need.
    expect(
      calls.some((c) => ['skins_pick', 'skins_take', 'skins_upload', 'skins_keep'].includes(c.cmd)),
    ).toBe(false);
  });

  it('says what is empty, and when there is no room', async () => {
    await setup({
      skins_wardrobe: closet({ items: [cape(1)], limits: { skins: 30, capes: 1, sets: 20 } }),
    });
    expect(screen.getByText('No skins in the wardrobe yet.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Capes 1' }));
    expect(screen.getByText(/There’s no more room for capes/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Sets 0' }));
    expect(screen.getByText(/No sets yet/)).toBeVisible();
    // Nothing is worn: there is nothing to save as a set.
    expect(screen.getByRole('button', { name: 'Save outfit as a set' })).toBeDisabled();
  });

  it('moves between tabs with the arrow keys, Home and End', async () => {
    await setup();
    const wardrobeTab = screen.getByRole('tab', { name: 'Wardrobe 0' });
    wardrobeTab.focus();
    fireEvent.keyDown(wardrobeTab, { key: 'ArrowRight' });
    expect(screen.getByRole('tab', { name: 'Cosmetics' })).toHaveFocus();
    expect(screen.getByRole('tab', { name: 'Cosmetics' })).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Cosmetics' }), { key: 'End' });
    expect(screen.getByRole('tab', { name: 'Microsoft' })).toHaveFocus();
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Microsoft' }), { key: 'ArrowRight' });
    expect(screen.getByRole('tab', { name: 'Wardrobe 0' })).toHaveFocus();
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Wardrobe 0' }), { key: 'ArrowLeft' });
    expect(screen.getByRole('tab', { name: 'Microsoft' })).toHaveFocus();
    expect(screen.getByRole('tabpanel')).toHaveAccessibleName('Microsoft');
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Microsoft' }), { key: 'ArrowLeft' });
    expect(screen.getByRole('tab', { name: 'Create' })).toHaveFocus();
    expect(screen.getByRole('tabpanel')).toHaveAccessibleName('Create');
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Create' }), { key: 'ArrowLeft' });
    expect(screen.getByRole('tab', { name: 'Catalog' })).toHaveFocus();
    expect(screen.getByRole('tabpanel')).toHaveAccessibleName('Catalog');
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Catalog' }), { key: 'ArrowLeft' });
    expect(screen.getByRole('tab', { name: 'Cosmetics' })).toHaveFocus();
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Cosmetics' }), { key: 'Home' });
    expect(screen.getByRole('tab', { name: 'Wardrobe 0' })).toHaveFocus();
    expect(screen.getByRole('tabpanel')).toHaveAccessibleName('Wardrobe 0');
  });

  it('sorts by the order chosen, from a row of pills', async () => {
    await setup({
      skins_wardrobe: closet({
        items: [
          item(1, { name: 'beta', worn: 9 }),
          item(2, { name: 'Alpha', worn: 5 }),
          item(3, { name: 'gamma', favourite: true }),
        ],
      }),
    });
    const order = () =>
      screen
        .getAllByRole('button', { name: /^Try on/ })
        .map((b) => (b.getAttribute('aria-label') ?? '').slice(8, -1));
    const sorts = screen.getByRole('group', { name: 'Sort' });
    const pill = (name: string) => within(sorts).getByRole('button', { name });
    expect(pill('Recently worn')).toHaveAttribute('aria-pressed', 'true');
    expect(order()).toEqual(['beta', 'Alpha', 'gamma']);
    fireEvent.click(pill('Name'));
    expect(pill('Name')).toHaveAttribute('aria-pressed', 'true');
    expect(pill('Recently worn')).toHaveAttribute('aria-pressed', 'false');
    expect(order()).toEqual(['Alpha', 'beta', 'gamma']);
    fireEvent.click(pill('Newest'));
    expect(order()).toEqual(['gamma', 'Alpha', 'beta']);
    fireEvent.click(pill('Favourites'));
    expect(order()).toEqual(['gamma', 'beta', 'Alpha']);
    expect(screen.queryByRole('combobox')).not.toBeInTheDocument();
  });

  it('names what has no name, and shows a name as text whatever it holds', async () => {
    await setup({
      skins_wardrobe: closet({
        items: [item(1, { name: '' }), item(2, { name: '<img src=x onerror=alert(1)>' })],
      }),
    });
    expect(screen.getByRole('button', { name: /^Try on “Skin from / })).toBeVisible();
    expect(screen.getByText('<img src=x onerror=alert(1)>')).toBeVisible();
    expect(document.querySelector('img[src="x"]')).toBeNull();
  });

  it('says a picture did not load when the core gave something other than a PNG', async () => {
    await setup({
      skins_wardrobe: closet({ items: [item(1)] }),
      skins_texture: 'javascript:alert(1)',
    });
    expect(await within(card('Skin 1')).findByText('The picture didn’t load.')).toBeVisible();
    expect(document.querySelector('[src^="javascript"]')).toBeNull();
  });

  it('says why it could not be read, and tries again', async () => {
    let answer: unknown = 'network';
    backend({ skins_wardrobe: () => answer });
    const base = snapshotFixture();
    render(
      <SkinsView snapshot={{ ...base, account: { ...base.account, launcherAccount: view() } }} />,
    );
    expect(await screen.findByText(/Can't reach our skins server/)).toBeVisible();
    answer = { items: 'junk' };
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(
      await screen.findByText('Something went wrong on the skins server. Try again later.'),
    ).toBeVisible();
    answer = closet();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByRole('tablist', { name: 'Wardrobe' })).toBeVisible();
  });

  it('says when the account must sign in again', async () => {
    backend({ skins_wardrobe: 'signed_out' });
    const base = snapshotFixture();
    render(
      <SkinsView snapshot={{ ...base, account: { ...base.account, launcherAccount: view() } }} />,
    );
    expect(
      await screen.findByText('Sign in to your Fenek account to save and wear skins.'),
    ).toBeVisible();
  });
});

describe('cosmetics', () => {
  const HASH = (n: number) => String(n).repeat(64).slice(0, 64);
  const decorItem = (id: string, slot: string, unlock = 'free', n = 1) => ({
    id,
    slot,
    unlock,
    autoColour: true,
    preview: HASH(n),
    slim: null,
    model: HASH(n + 1),
    texture: { hash: HASH(n + 2), width: 16, height: 16, frames: 1, frameMs: [] },
    slots: null,
  });
  const catalog = {
    items: [
      decorItem('angel_wings', 'back', 'free', 1),
      decorItem('dragon_wings', 'back', 'reward', 4),
      decorItem('fox_ears', 'head', 'free', 7),
    ],
  };

  it('tries cosmetics on, one per slot, and wears the open ones through the account', async () => {
    const calls = await setup({
      skins_decor_catalog: catalog,
      skins_decor_mine: { worn: [], open: [], trophies: [] },
      skins_decor_preview: PNG,
      skins_decor_texture: PNG,
      skins_decor_wear: (args: Record<string, unknown>) => ({
        worn: args.ids,
        open: [],
        trophies: [],
      }),
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Cosmetics' }));
    expect(await screen.findByText('2 of 3 unlocked')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Try on Dragon wings' }));
    fireEvent.click(screen.getByRole('button', { name: 'Try on Fox ears' }));
    let bar = screen.getByRole('region', { name: 'Trying on' });
    expect(within(bar).getByText('Dragon wings + 1 more')).toBeVisible();
    expect(within(bar).getByText(/Dragon wings isn't unlocked yet/)).toBeVisible();
    // Another item of the same slot takes the first one's place.
    fireEvent.click(screen.getByRole('button', { name: 'Try on Angel wings' }));
    expect(screen.getByRole('button', { name: 'Try on Dragon wings' })).toHaveAttribute(
      'aria-pressed',
      'false',
    );
    bar = screen.getByRole('region', { name: 'Trying on' });
    expect(within(bar).getByText('Fox ears + 1 more')).toBeVisible();
    fireEvent.click(within(bar).getByRole('button', { name: 'Wear' }));
    await waitFor(() => {
      expect(status()).toHaveTextContent(/Cosmetics are on/);
    });
    expect(named(calls, 'skins_decor_wear').map((c) => c.args.ids)).toEqual([
      ['fox_ears', 'angel_wings'],
    ]);
    expect(screen.queryByRole('region', { name: 'Trying on' })).not.toBeInTheDocument();
  });

  it('asks for a cosmetic’s picture once its card is near the screen, not for all at once', async () => {
    const near = new Map<Element, () => void>();
    class Watcher {
      private readonly tell: () => void;
      constructor(tell: (entries: { isIntersecting: boolean }[]) => void) {
        this.tell = () => {
          tell([{ isIntersecting: true }]);
        };
      }
      observe(node: Element) {
        near.set(node, this.tell);
      }
      disconnect() {}
    }
    vi.stubGlobal('IntersectionObserver', Watcher);
    try {
      const calls = await setup({
        skins_decor_catalog: catalog,
        skins_decor_mine: { worn: [], open: [], trophies: [] },
        skins_decor_preview: PNG,
      });
      fireEvent.click(screen.getByRole('tab', { name: 'Cosmetics' }));
      const card = (await screen.findByRole('button', { name: 'Try on Fox ears' })).closest('li');
      if (card === null) throw new Error('no card for Fox ears');
      // Cards watch from an effect, which a loaded machine may run later.
      await waitFor(() => {
        expect(near.has(card)).toBe(true);
      });
      expect(named(calls, 'skins_decor_preview')).toEqual([]);
      act(() => {
        near.get(card)?.();
      });
      await waitFor(() => {
        expect(named(calls, 'skins_decor_preview').map((c) => c.args.hash)).toEqual([HASH(7)]);
      });
    } finally {
      // Before the watcher goes: a card still mounted would look for it.
      cleanup();
      vi.unstubAllGlobals();
    }
  });

  it('disables Wear when only locked cosmetics are tried, and lets locked chips be removed', async () => {
    const calls = await setup({
      skins_decor_catalog: catalog,
      skins_decor_mine: { worn: [], open: [], trophies: [] },
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Cosmetics' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Try on Dragon wings' }));
    const bar = screen.getByRole('region', { name: 'Trying on' });
    expect(within(bar).getByText(/Dragon wings isn't unlocked yet/)).toBeVisible();
    expect(within(bar).getByRole('button', { name: 'Wear' })).toBeDisabled();
    fireEvent.click(within(bar).getByRole('button', { name: 'Cancel: Dragon wings' }));
    expect(screen.queryByRole('region', { name: 'Trying on' })).not.toBeInTheDocument();
    expect(named(calls, 'skins_decor_wear')).toHaveLength(0);
  });

  it('wears unlocked cosmetics while skipping locked ones and preserving worn slots', async () => {
    const calls = await setup({
      skins_decor_catalog: catalog,
      skins_decor_mine: { worn: ['angel_wings'], open: ['fox_ears', 'angel_wings'], trophies: [] },
      skins_decor_wear: (args: Record<string, unknown>) => ({
        worn: args.ids as string[],
        open: ['fox_ears', 'angel_wings'],
        trophies: [],
      }),
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Cosmetics' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Try on Dragon wings' }));
    fireEvent.click(screen.getByRole('button', { name: 'Try on Fox ears' }));
    const bar = screen.getByRole('region', { name: 'Trying on' });
    expect(within(bar).getByRole('button', { name: 'Wear' })).toBeEnabled();
    expect(within(bar).getByRole('button', { name: 'Cancel: Dragon wings' })).toBeVisible();
    fireEvent.click(within(bar).getByRole('button', { name: 'Wear' }));
    await waitFor(() => {
      expect(status()).toHaveTextContent(/Cosmetics are on/);
    });
    // Angel wings stayed on because its slot was only displaced by a locked trial item.
    expect(named(calls, 'skins_decor_wear').map((c) => c.args.ids)).toEqual([
      ['fox_ears', 'angel_wings'],
    ]);
    expect(screen.queryByRole('region', { name: 'Trying on' })).not.toBeInTheDocument();
  });

  it('combines a catalog skin trial and a cosmetics trial into one bar and wears both', async () => {
    const calls = await setup({
      skins_decor_catalog: catalog,
      skins_decor_mine: { worn: [], open: ['fox_ears'], trophies: [] },
      skins_decor_wear: { worn: ['fox_ears'], open: ['fox_ears'], trophies: [] },
      skins_catalog: catalogPage([entry(1)]),
      skins_wardrobe_change: closet({
        worn: { skin: texture(201), cape: null, uploads: null },
      }),
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Try on “Knight 1”' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Cosmetics' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Try on Fox ears' }));
    fireEvent.click(screen.getByRole('button', { name: 'Try on Dragon wings' }));
    // Only one unified TryBar is shown even with both skin and cosmetics trials active.
    const [bar] = screen.getAllByRole('region', { name: 'Trying on' });
    expect(screen.getAllByRole('region', { name: 'Trying on' })).toHaveLength(1);
    if (bar === undefined) throw new Error('expected unified TryBar');
    expect(within(bar).getByText(/Knight 1/)).toBeVisible();
    expect(within(bar).getByRole('button', { name: 'Cancel: Dragon wings' })).toBeVisible();
    fireEvent.click(within(bar).getByRole('button', { name: 'Wear' }));
    await waitFor(() => {
      expect(changes(calls)).toEqual([{ action: 'catalogWear', id: entry(1).id }]);
      expect(named(calls, 'skins_decor_wear').map((c) => c.args.ids)).toEqual([['fox_ears']]);
    });
    expect(screen.queryByRole('region', { name: 'Trying on' })).not.toBeInTheDocument();
  });

  it('shows a dismissible network error notice when wearing cosmetics fails', async () => {
    await setup({
      skins_decor_catalog: catalog,
      skins_decor_mine: { worn: [], open: ['fox_ears'], trophies: [] },
      skins_decor_wear: 'network',
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Cosmetics' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Try on Fox ears' }));
    fireEvent.click(
      within(screen.getByRole('region', { name: 'Trying on' })).getByRole('button', {
        name: 'Wear',
      }),
    );
    const notice = await screen.findByText(/Can't reach our skins server/);
    expect(notice).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByText(/Can't reach our skins server/)).not.toBeInTheDocument();
  });

  it('explains the cosmetic card icons inside the Cosmetics help tip', async () => {
    await setup({
      skins_decor_catalog: catalog,
      skins_decor_mine: { worn: [], open: ['fox_ears'], trophies: [] },
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Cosmetics' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Help: Cosmetics' }));
    const tip = screen.getByRole('tooltip');
    expect(within(tip).getByText(/Most cosmetics are free/)).toBeVisible();
    expect(within(tip).getByText('Animation')).toBeVisible();
    expect(within(tip).getByText('Reward')).toBeVisible();
    expect(within(tip).getByText('Special')).toBeVisible();
  });
});

describe('trying on', () => {
  const wardrobe = closet({
    worn: { skin: texture(9), cape: texture(8, { height: 32 }), uploads: null },
    items: [item(1), item(9, { name: 'Worn skin' }), cape(3), cape(8, { name: 'Worn cape' })],
    sets: [set(1), set(2, { name: 'Skin only', cape: null })],
  });

  it('tries a skin and a cape, then wears them from the wardrobe, never as an upload', async () => {
    const changed = vi.fn();
    const off = onOwnSkinChanged(changed);
    const calls = await setup({
      skins_wardrobe: wardrobe,
      skins_wardrobe_change: closet({
        ...wardrobe,
        worn: { ...wardrobe.worn, skin: texture(1), cape: texture(3, { height: 32 }) },
      }),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Skin 1”' }));
    expect(screen.getByRole('button', { name: 'Try on “Skin 1”' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Capes 2' }));
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Cape 3”' }));
    const bar = screen.getByRole('region', { name: 'Trying on' });
    expect(within(bar).getByText('Trying on “Skin 1” and the cape “Cape 3”')).toBeVisible();
    // What trying on means waits behind "?"; the bar shows the action.
    expect(within(bar).queryByText(/You are only trying this/)).toBeNull();
    expect(within(bar).getByRole('button', { name: 'Help: Trying on' })).toBeVisible();
    fireEvent.click(within(bar).getByRole('button', { name: 'Wear' }));
    await waitFor(() => {
      expect(status()).toHaveTextContent(/Done\. Other players will/);
    });
    expect(changes(calls)).toEqual([
      { action: 'wear', of: 'item', id: id(1) },
      { action: 'wear', of: 'item', id: id(3) },
    ]);
    expect(named(calls, 'skins_upload')).toHaveLength(0);
    expect(changed).toHaveBeenCalled();
    expect(screen.queryByRole('region', { name: 'Trying on' })).not.toBeInTheDocument();
    off();
  });

  it('tries nothing on for what is worn already, and the fitting can be cancelled', async () => {
    const calls = await setup({ skins_wardrobe: wardrobe });
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Worn skin”' }));
    expect(screen.queryByRole('region', { name: 'Trying on' })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Skin 1”' }));
    const cancel = within(screen.getByRole('region', { name: 'Trying on' })).getByRole('button', {
      name: 'Cancel',
    });
    cancel.focus();
    fireEvent.click(cancel);
    expect(screen.queryByRole('region', { name: 'Trying on' })).not.toBeInTheDocument();
    // Its button is gone with it: the focus goes to the tab shown, not to the page.
    expect(screen.getByRole('tab', { name: 'Wardrobe 6' })).toHaveFocus();
    expect(changes(calls)).toEqual([]);
  });

  it('tries a set, and says what comes off', async () => {
    const calls = await setup({ skins_wardrobe: wardrobe, skins_wardrobe_change: wardrobe });
    fireEvent.click(screen.getByRole('button', { name: 'Sets 2' }));
    expect(within(card('Set 1')).getByText('Skin and cape')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Skin only”' }));
    const bar = screen.getByRole('region', { name: 'Trying on' });
    expect(within(bar).getByText('Trying on the set “Skin only”')).toBeVisible();
    expect(
      within(bar).getByText('This set has no cape, so the cape you’re wearing will be taken off.'),
    ).toBeVisible();
    fireEvent.click(within(bar).getByRole('button', { name: 'Wear' }));
    await waitFor(() => {
      expect(changes(calls)).toEqual([{ action: 'wear', of: 'set', id: id(102) }]);
    });
  });

  it('keeps the fitting when wearing is refused, and says why', async () => {
    await setup({ skins_wardrobe: wardrobe, skins_wardrobe_change: 'gone' });
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Skin 1”' }));
    fireEvent.click(
      within(screen.getByRole('region', { name: 'Trying on' })).getByRole('button', {
        name: 'Wear',
      }),
    );
    expect(await screen.findByText(/isn’t in the wardrobe anymore/)).toBeVisible();
    expect(screen.getByRole('region', { name: 'Trying on' })).toBeVisible();
  });
});

describe('a card', () => {
  it('marks a favourite', async () => {
    const one = item(1);
    const calls = await setup({
      skins_wardrobe: closet({ items: [one] }),
      skins_wardrobe_change: closet({ items: [{ ...one, favourite: true }] }),
    });
    const star = within(card('Skin 1')).getByRole('button', { name: 'Favourite' });
    expect(star).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(star);
    await waitFor(() => {
      expect(within(card('Skin 1')).getByRole('button', { name: 'Favourite' })).toHaveAttribute(
        'aria-pressed',
        'true',
      );
    });
    expect(changes(calls)).toEqual([
      { action: 'favourite', of: 'item', id: id(1), favourite: true },
    ]);
  });

  it('renames, refusing hidden characters before anything is sent', async () => {
    const one = item(1);
    const calls = await setup({
      skins_wardrobe: closet({ items: [one] }),
      skins_wardrobe_change: closet({ items: [{ ...one, name: 'Neon' }] }),
    });
    menu('Skin 1', 'Rename');
    const input = screen.getByRole('textbox', { name: 'Name in the wardrobe' });
    expect(input).toHaveFocus();
    expect(input).toHaveValue('Skin 1');
    for (const junk of [
      `Ne${char(0x202e)}on`,
      `a${char(0x200b)}b`,
      `a${char(0)}b`,
      'x'.repeat(40),
    ]) {
      fireEvent.change(input, { target: { value: junk } });
      expect(screen.getByText(/A name can have up to 32 characters,/)).toBeVisible();
      fireEvent.submit(input);
    }
    // Typing past the rule stops one character over, to say why.
    expect(input).toHaveValue('x'.repeat(33));
    expect(changes(calls)).toEqual([]);
    fireEvent.change(input, { target: { value: '  Neon  ' } });
    fireEvent.submit(input);
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Try on “Neon”' })).toHaveFocus();
    });
    expect(changes(calls)).toEqual([{ action: 'rename', of: 'item', id: id(1), name: 'Neon' }]);
    expect(status()).toHaveTextContent('Renamed.');
  });

  it('closes the name with Escape and gives the focus back', async () => {
    await setup({ skins_wardrobe: closet({ items: [item(1)] }) });
    menu('Skin 1', 'Rename');
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Name in the wardrobe' }), {
      key: 'Escape',
    });
    expect(screen.queryByRole('textbox', { name: 'Name in the wardrobe' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try on “Skin 1”' })).toHaveFocus();
  });

  it('asks before removing, and the focus goes on', async () => {
    const calls = await setup({
      skins_wardrobe: closet({ items: [item(1), item(2)] }),
      skins_wardrobe_change: closet({ items: [item(2)] }),
    });
    menu('Skin 1', 'Remove from the wardrobe…');
    const question = screen.getByRole('alertdialog', {
      name: /Remove “Skin 1” from the wardrobe\?/,
    });
    expect(within(question).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    fireEvent.keyDown(question, { key: 'Escape' });
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try on “Skin 1”' })).toHaveFocus();
    menu('Skin 1', 'Remove from the wardrobe…');
    fireEvent.click(
      within(
        screen.getByRole('alertdialog', { name: /Remove “Skin 1” from the wardrobe\?/ }),
      ).getByRole('button', { name: 'Cancel' }),
    );
    expect(screen.getByRole('button', { name: 'Try on “Skin 1”' })).toHaveFocus();
    expect(changes(calls)).toEqual([]);
    menu('Skin 1', 'Remove from the wardrobe…');
    fireEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Remove' }),
    );
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: 'Try on “Skin 1”' })).not.toBeInTheDocument();
    });
    expect(changes(calls)).toEqual([{ action: 'delete', of: 'item', id: id(1) }]);
    expect(status()).toHaveTextContent('Removed from the wardrobe.');
    // The card is gone: the focus goes to the tab shown, not to the page.
    expect(screen.getByRole('tab', { name: 'Wardrobe 1' })).toHaveFocus();
  });

  it('wears from its menu, and takes off what is worn', async () => {
    const changed = vi.fn();
    const off = onOwnSkinChanged(changed);
    const one = item(1);
    const worn = closet({ worn: { skin: one.texture, cape: null, uploads: null }, items: [one] });
    const calls = await setup({
      skins_wardrobe: closet({ items: [one] }),
      skins_wardrobe_change: worn,
      skins_remove: { skin: null, cape: null, uploads: null } satisfies Wardrobe,
    });
    menu('Skin 1', 'Wear');
    await waitFor(() => {
      expect(within(card('Skin 1')).getByText('Worn')).toBeVisible();
    });
    expect(changes(calls)).toEqual([{ action: 'wear', of: 'item', id: id(1) }]);
    expect(changed).toHaveBeenCalledTimes(1);
    menu('Skin 1', 'Take off');
    await waitFor(() => {
      expect(status()).toHaveTextContent('Skin removed.');
    });
    expect(named(calls, 'skins_remove').map((c) => c.args)).toEqual([{ kind: 'skin' }]);
    expect(within(card('Skin 1')).queryByText('Worn')).not.toBeInTheDocument();
    expect(changed).toHaveBeenCalledTimes(2);
    off();
  });
});

describe('outfit', () => {
  it('keeps what is worn but not kept, or takes it off', async () => {
    const wornOnly = closet({ worn: { skin: texture(5), cape: null, uploads: null } });
    const calls = await setup({
      skins_wardrobe: wornOnly,
      skins_wardrobe_change: closet({ ...wornOnly, items: [item(5, { name: '' })] }),
    });
    expect(screen.getByText('Worn, not in the wardrobe')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Save to wardrobe' }));
    await waitFor(() => {
      expect(status()).toHaveTextContent('Saved to the wardrobe.');
    });
    expect(changes(calls)).toEqual([{ action: 'keepWorn', kind: 'skin', name: '' }]);
    expect(screen.queryByText('Worn, not in the wardrobe')).not.toBeInTheDocument();
  });

  it('saves what is worn as a set and shows the sets', async () => {
    const worn = closet({
      worn: { skin: texture(5), cape: texture(6, { height: 32 }), uploads: null },
    });
    const calls = await setup({
      skins_wardrobe: worn,
      skins_wardrobe_change: closet({ ...worn, sets: [set(5, { name: '' })] }),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save outfit as a set' }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Sets 1' })).toHaveAttribute(
        'aria-pressed',
        'true',
      );
    });
    expect(changes(calls)).toEqual([{ action: 'keepSet', name: '' }]);
    expect(status()).toHaveTextContent('Saved as a set.');
    // The button may close once the sets are full: the focus is on the wardrobe tab.
    expect(screen.getByRole('tab', { name: 'Wardrobe 1' })).toHaveFocus();
  });

  it('leaves cape or elytra to the 3D view, not the wardrobe', async () => {
    await setup({ skins_wardrobe: closet({ items: [cape(6)] }) });
    fireEvent.click(screen.getByRole('button', { name: 'Capes 1' }));
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Cape 6”' }));
    // The choice sits in the 3D picture's corner; the flat pictures
    // here show the cape itself, and the wardrobe has no row of its own for it.
    expect(screen.queryByRole('radiogroup', { name: 'On the back' })).not.toBeInTheDocument();
    expect(screen.queryByText('On the back')).not.toBeInTheDocument();
  });

  it('shows how players without the mod see the account', async () => {
    await setup({
      skins_wardrobe: closet({ worn: { skin: texture(5), cape: null, uploads: null } }),
    });
    openViewOptions();
    fireEvent.click(screen.getByRole('switch', { name: 'Without the mod' }));
    expect(screen.getByText('Seen by players without the mod')).toBeVisible();
    expect(screen.getByText(/Players without the launcher’s mod see/)).toBeVisible();
  });

  it('keeps the main poses in the bar and opens the rest from More', async () => {
    await setup({
      skins_wardrobe: closet({ worn: { skin: texture(5), cape: null, uploads: null } }),
    });
    // Pose, view and background fold under one button, closed at first.
    expect(screen.queryByRole('button', { name: 'Standing' })).not.toBeInTheDocument();
    fireEvent.click(
      screen.getByRole('button', { name: 'Pose, view and background', expanded: false }),
    );
    expect(screen.getByRole('button', { name: 'Standing' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(screen.getByRole('button', { name: 'Walking' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Running' })).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Flying on elytra' })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'More' }));
    fireEvent.click(screen.getByRole('button', { name: 'Flying on elytra' }));
    expect(screen.getByRole('button', { name: 'Flying on elytra' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
  });
});

describe('a new skin', () => {
  it('opens a picked file on its own screen and keeps and wears it', async () => {
    const changed = vi.fn();
    const off = onOwnSkinChanged(changed);
    const after = closet({
      worn: { skin: texture(7, { height: 256, frames: 4 }), cape: null, uploads: null },
    });
    const calls = await setup({
      skins_pick: picked({ frameMs: [100, 200, 300, 400] }),
      skins_upload: after.worn,
      skins_wardrobe_change: closet({ ...after, items: [item(7, { name: 'neon_walk' })] }),
    });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const heading = await screen.findByRole('heading', { name: 'New skin' });
    await waitFor(() => {
      expect(heading).toHaveFocus();
    });
    expect(named(calls, 'skins_pick')[0]?.args).toEqual({
      kind: 'skin',
      title: 'Choose a skin (PNG, GIF, APNG, JPEG, WebP or BMP)',
    });
    const form = screen.getByRole('form', { name: 'New skin' });
    expect(screen.getByText(`${isolated('neon_walk.png')} · PNG 64×256`)).toBeVisible();
    expect(within(form).getByText('4 frames in a strip from top to bottom')).toBeVisible();
    expect(within(form).getByRole('textbox', { name: /Name in the wardrobe/ })).toHaveValue(
      'neon_walk',
    );
    expect(within(form).getByRole('spinbutton', { name: 'Frame 2 duration, ms' })).toHaveValue(200);
    expect(within(form).getByText(/Uploads left this hour: 7 of 10/)).toBeVisible();
    fireEvent.click(within(form).getByRole('radio', { name: 'Slim, 3 pixels wide' }));
    fireEvent.change(within(form).getByRole('spinbutton', { name: 'Frame 4 duration, ms' }), {
      target: { value: '250' },
    });
    fireEvent.click(within(form).getByRole('button', { name: 'Save and wear' }));
    expect(await screen.findByRole('tablist', { name: 'Wardrobe' })).toBeVisible();
    expect(named(calls, 'skins_upload')[0]?.args).toEqual({
      kind: 'skin',
      slim: true,
      frameMs: [100, 200, 300, 250],
    });
    expect(changes(calls)).toEqual([{ action: 'keepWorn', kind: 'skin', name: 'neon_walk' }]);
    expect(named(calls, 'skins_keep')).toHaveLength(0);
    expect(status()).toHaveTextContent(/Done\. Other players/);
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'Skins' })).toHaveFocus();
    });
    expect(screen.getByRole('button', { name: 'Try on “neon_walk”' })).toBeVisible();
    expect(changed).toHaveBeenCalledTimes(1);
    off();
  });

  it('keeps without wearing, with one duration for all', async () => {
    const changed = vi.fn();
    const off = onOwnSkinChanged(changed);
    const calls = await setup({
      skins_pick: picked({ frameMs: [120, 120, 120, 120] }),
      skins_keep: closet({ items: [item(7, { name: 'Neon' })] }),
    });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    expect(within(form).getByRole('switch', { name: 'One duration for all' })).toHaveAttribute(
      'aria-checked',
      'true',
    );
    fireEvent.change(within(form).getByRole('spinbutton', { name: 'Each frame, ms' }), {
      target: { value: '300' },
    });
    fireEvent.change(within(form).getByRole('textbox', { name: /Name in the wardrobe/ }), {
      target: { value: ' Neon ' },
    });
    fireEvent.click(within(form).getByRole('button', { name: 'Save to wardrobe' }));
    expect(await screen.findByRole('button', { name: 'Try on “Neon”' })).toBeVisible();
    expect(named(calls, 'skins_keep')[0]?.args).toEqual({
      kind: 'skin',
      slim: false,
      frameMs: [300],
      name: 'Neon',
    });
    expect(named(calls, 'skins_upload')).toHaveLength(0);
    expect(status()).toHaveTextContent('Saved to the wardrobe.');
    // Nothing worn changed.
    expect(changed).not.toHaveBeenCalled();
    off();
  });

  it('refuses durations and names outside the rule before anything is sent', async () => {
    const calls = await setup({ skins_pick: picked({ frameMs: [100, 150, 100, 100] }) });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    const input = within(form).getByRole('spinbutton', { name: 'Frame 1 duration, ms' });
    const wear = within(form).getByRole('button', { name: 'Save and wear' });
    const keep = within(form).getByRole('button', { name: 'Save to wardrobe' });
    for (const junk of ['49', '10001', '', '-100', '1e3', '0x64']) {
      fireEvent.change(input, { target: { value: junk } });
      expect(wear).toBeDisabled();
      expect(keep).toBeDisabled();
    }
    fireEvent.change(input, { target: { value: '50' } });
    expect(wear).toBeEnabled();
    const name = within(form).getByRole('textbox', { name: /Name in the wardrobe/ });
    fireEvent.change(name, { target: { value: `a${char(0x2067)}b` } });
    expect(wear).toBeDisabled();
    expect(within(form).getByText(/A name can have up to 32 characters,/)).toBeVisible();
    fireEvent.submit(form);
    expect(calls.some((c) => c.cmd === 'skins_upload' || c.cmd === 'skins_keep')).toBe(false);
  });

  it('only wears when the wardrobe is full, and keeps nothing', async () => {
    const full = closet({ items: [item(1)], limits: { skins: 1, capes: 10, sets: 20 } });
    const calls = await setup({
      skins_wardrobe: full,
      skins_pick: picked({ frames: 1, height: 64 }),
      skins_upload: { skin: texture(7), cape: null, uploads: null },
    });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    expect(within(form).getByText(/Your wardrobe has no room for more skins/)).toBeVisible();
    expect(
      within(form).queryByRole('button', { name: 'Save to wardrobe' }),
    ).not.toBeInTheDocument();
    fireEvent.click(within(form).getByRole('button', { name: 'Wear' }));
    await screen.findByRole('tablist', { name: 'Wardrobe' });
    expect(named(calls, 'skins_upload')[0]?.args).toEqual({
      kind: 'skin',
      slim: false,
      frameMs: null,
    });
    expect(changes(calls)).toEqual([]);
  });

  it('says what the skin check does with what is worn, and keeps a ban from uploading', async () => {
    const calls = await setup({
      skins_wardrobe: closet({
        worn: {
          skin: texture(1, { check: 'held' }),
          cape: texture(51, { height: 32, check: 'waiting' }),
          uploads: { left: 7, resetSeconds: 600, blocked: { until: null } },
        },
      }),
      skins_pick: picked({ frames: 1, height: 64 }),
    });
    expect(
      screen.getByText(
        "Your skin is waiting for a moderator's decision. Until then, only you can see it.",
      ),
    ).toBeVisible();
    expect(screen.getByText(/^Your cape is being checked\./)).toBeVisible();
    expect(screen.getByText(/Uploads are blocked because pictures on this/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    expect(within(form).getByText(/^Uploads are blocked/)).toBeVisible();
    expect(within(form).getByRole('button', { name: 'Save and wear' })).toBeDisabled();
    expect(within(form).getByRole('button', { name: 'Save to wardrobe' })).toBeDisabled();
    fireEvent.submit(form);
    expect(named(calls, 'skins_upload')).toHaveLength(0);
  });

  it('says nothing of the check once all passed', async () => {
    await setup({
      skins_wardrobe: closet({
        worn: {
          skin: texture(1, { check: null }),
          cape: null,
          uploads: { left: 7, resetSeconds: 600 },
        },
      }),
    });
    expect(screen.queryByText(/being checked|waits for a moderator|Uploads are closed/)).toBeNull();
  });

  it('says when it was worn but could not be kept', async () => {
    await setup({
      skins_pick: picked({ frames: 1, height: 64 }),
      skins_upload: { skin: texture(7), cape: null, uploads: null },
      skins_wardrobe_change: 'wardrobe_full',
    });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Save and wear' }));
    await waitFor(() => {
      expect(status()).toHaveTextContent(
        'You’re wearing it, but it wasn’t saved to your wardrobe.',
      );
    });
    expect(screen.getByText(/Your wardrobe is full/)).toBeVisible();
    expect(screen.getByText('Worn, not in the wardrobe')).toBeVisible();
  });

  it('says why the core or the service refused, and keeps the file for another try', async () => {
    let refusal: unknown = 'too_many_frames';
    await setup({
      skins_pick: () => refusal,
      skins_upload: () => refusal,
    });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    expect(await screen.findByText(/The animation is too long/)).toBeVisible();
    refusal = picked({ frames: 1, height: 64 });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    refusal = 'rate_limited';
    fireEvent.click(within(form).getByRole('button', { name: 'Save and wear' }));
    expect(
      await screen.findByText(
        'Too many uploads. You can upload up to 10 an hour, so please try again later.',
      ),
    ).toBeVisible();
    expect(screen.getByRole('form', { name: 'New skin' })).toBeVisible();
    refusal = '<img src=x onerror=alert(1)>';
    fireEvent.click(within(form).getByRole('button', { name: 'Save and wear' }));
    expect(
      await screen.findByText('Something went wrong on the skins server. Try again later.'),
    ).toBeVisible();
    expect(document.querySelector('img[src="x"]')).toBeNull();
  });

  it('does not open what the core did not describe', async () => {
    await setup({ skins_pick: { ...picked(), preview: 'https://example.com/x.png' } });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    expect(
      await screen.findByText('Something went wrong on the skins server. Try again later.'),
    ).toBeVisible();
    expect(screen.queryByRole('form', { name: 'New skin' })).not.toBeInTheDocument();
  });

  it('goes back to the wardrobe without sending anything', async () => {
    const calls = await setup({ skins_pick: picked() });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    await screen.findByRole('form', { name: 'New skin' });
    fireEvent.click(screen.getByRole('button', { name: 'Wardrobe' }));
    expect(screen.getByRole('heading', { name: 'Skins' })).toHaveFocus();
    expect(await screen.findByRole('tablist', { name: 'Wardrobe' })).toBeVisible();
    expect(calls.some((c) => c.cmd === 'skins_upload' || c.cmd === 'skins_keep')).toBe(false);
  });

  it('says what importing a GIF changed, and steps through its frames', async () => {
    await setup({
      skins_pick: picked({
        source: 'gif',
        name: 'neon.gif',
        width: 256,
        height: 1024,
        frames: 4,
        frameMs: [100, 50, 50, 10_000],
        bytes: 400 * 1024,
        notes: [
          { kind: 'everyNth', from: 8, to: 4, step: 2 },
          { kind: 'clamped', frame: 1, was: 20, now: 50 },
          { kind: 'clamped', frame: 2, was: 30, now: 50 },
          { kind: 'clamped', frame: 3, was: 12_000, now: 10_000 },
          { kind: 'clamped', frame: 0, was: 49, now: 50 },
          { kind: 'clamped', frame: 9, was: 1, now: 50 },
        ],
      }),
    });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    expect(screen.getByText(`${isolated('neon.gif')} → PNG frame strip 256×1024`)).toBeVisible();
    for (const text of [
      'Frame 256×256, HD ×4',
      '400 KB of 2,048 KB',
      'Turned the GIF into a strip of frames, using the frame durations from the file.',
      'Frame 2 lasted 20 ms; the game will show it for 50 ms.',
      'Frame 4 lasted 12000 ms; the game will show it for 10000 ms.',
      '2 more frames were adjusted to fit 50–10000 ms.',
    ]) {
      expect(within(form).getByText(text)).toBeVisible();
    }
    const strip = screen.getByRole('group', { name: 'Frames' });
    fireEvent.click(within(strip).getByRole('button', { name: 'Pause' }));
    expect(within(strip).getByText('Frame 1 of 4 · 100 ms')).toBeVisible();
    fireEvent.click(within(strip).getByRole('button', { name: 'Previous frame' }));
    expect(within(strip).getByText('Frame 4 of 4 · 10,000 ms')).toBeVisible();
    fireEvent.click(within(strip).getByRole('button', { name: 'Hold frame 2' }));
    expect(within(strip).getByRole('button', { name: 'Hold frame 2' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(within(strip).getByText('Frame 2 of 4 · 50 ms')).toBeVisible();
  });

  it('takes a dropped file through the core, by its contents', async () => {
    const calls = await setup({
      skins_take: picked({ kind: 'cape', name: 'drop.gif', height: 64, frames: 2, source: 'gif' }),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Capes 0' }));
    await drop([dropped('drop.gif', 'GIF89a\x40\0\x40\0')]);
    expect(await screen.findByRole('form', { name: 'New cape' })).toBeVisible();
    expect(named(calls, 'skins_take')[0]?.args).toEqual({
      kind: 'cape',
      name: 'drop.gif',
      data: 'R0lGODlhQABAAA==',
      basedOn: null,
    });
    // A cape has no arms.
    expect(screen.queryByRole('radiogroup', { name: 'Arms' })).not.toBeInTheDocument();
  });

  it('refuses a dropped file of another kind or too heavy before sending it', async () => {
    const calls = await setup();
    await drop([dropped('skin.svg', '<svg onload=alert(1)>')]);
    expect(
      await screen.findByText(
        'This isn’t a PNG, GIF, APNG, JPEG, WebP or BMP image, or the file is damaged.',
      ),
    ).toBeVisible();
    await drop([{ name: 'big.png', size: 9 * 1024 * 1024, data: null, tail: false }]);
    expect(await screen.findByText(/The file is too big/)).toBeVisible();
    expect(calls.some((c) => c.cmd === 'skins_take')).toBe(false);
    // The core reads no more than a skin takes, and never the end of a file.
    expect(named(calls, 'dropped_files')[0]?.args).toEqual({
      maxBytes: 8 * 1024 * 1024,
      tailBytes: 0,
    });
  });
});

describe('by nick', () => {
  it('takes what another player wears, as its owner wears it', async () => {
    const calls = await setup({
      skins_by_nick: picked({ name: 'Alex_99', frames: 1, height: 64, slim: true }),
    });
    const open = screen.getByRole('button', { name: 'Get a skin by nick' });
    fireEvent.click(open);
    expect(open).toHaveAttribute('aria-expanded', 'true');
    const form = screen.getByRole('form', { name: 'Get a skin by nick' });
    const nick = within(form).getByRole('textbox', { name: /Player's nick/ });
    expect(nick).toHaveFocus();
    const take = within(form).getByRole('button', { name: 'Take' });
    for (const junk of ['ab', 'Алекс', 'a b c', '<script>', "x' OR 1=1", '../../etc']) {
      fireEvent.change(nick, { target: { value: junk } });
      expect(take).toBeDisabled();
      fireEvent.submit(form);
    }
    fireEvent.change(nick, { target: { value: 'a'.repeat(40) } });
    expect(nick).toHaveValue('a'.repeat(16));
    expect(named(calls, 'skins_by_nick')).toHaveLength(0);
    fireEvent.change(nick, { target: { value: 'Alex_99' } });
    fireEvent.click(take);
    const heading = await screen.findByRole('heading', { name: 'New skin' });
    await waitFor(() => {
      expect(heading).toHaveFocus();
    });
    expect(named(calls, 'skins_by_nick')[0]?.args).toEqual({ kind: 'skin', nick: 'Alex_99' });
    expect(screen.getByText(`Worn by ${isolated('Alex_99')}`)).toBeVisible();
    expect(screen.getByText("Same as the owner's.")).toBeVisible();
    expect(screen.getByRole('radio', { name: 'Slim, 3 pixels wide' })).toHaveAttribute(
      'aria-checked',
      'true',
    );
  });

  it('says when nobody wears one, and closes with Escape', async () => {
    const calls = await setup({ skins_by_nick: 'not_found' });
    fireEvent.click(screen.getByRole('button', { name: 'Get a skin by nick' }));
    const form = screen.getByRole('form', { name: 'Get a skin by nick' });
    fireEvent.click(within(form).getByRole('radio', { name: 'Cape' }));
    fireEvent.change(within(form).getByRole('textbox', { name: /Player's nick/ }), {
      target: { value: 'nobody' },
    });
    fireEvent.click(within(form).getByRole('button', { name: 'Take' }));
    expect(await within(form).findByText(/Nobody with that nick/)).toBeVisible();
    expect(named(calls, 'skins_by_nick')[0]?.args).toEqual({ kind: 'cape', nick: 'nobody' });
    fireEvent.keyDown(within(form).getByRole('textbox', { name: /Player's nick/ }), {
      key: 'Escape',
    });
    expect(screen.queryByRole('form', { name: 'Get a skin by nick' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Get a skin by nick' })).toHaveFocus();
  });

  it('opens from the upload card for the tab shown', async () => {
    await setup();
    fireEvent.click(screen.getByRole('button', { name: 'Capes 0' }));
    fireEvent.click(screen.getByRole('button', { name: 'Or get one by a friend’s nick' }));
    const form = screen.getByRole('form', { name: 'Get a skin by nick' });
    expect(within(form).getByRole('radio', { name: 'Cape' })).toHaveAttribute(
      'aria-checked',
      'true',
    );
  });

  it('does not open what the core did not describe', async () => {
    await setup({ skins_by_nick: { ...picked(), kind: 'elytra' } });
    fireEvent.click(screen.getByRole('button', { name: 'Get a skin by nick' }));
    const form = screen.getByRole('form', { name: 'Get a skin by nick' });
    fireEvent.change(within(form).getByRole('textbox', { name: /Player's nick/ }), {
      target: { value: 'Alex_99' },
    });
    fireEvent.click(within(form).getByRole('button', { name: 'Take' }));
    expect(await within(form).findByText(/Something went wrong on the skins server/)).toBeVisible();
    expect(screen.queryByRole('heading', { name: 'New skin' })).not.toBeInTheDocument();
  });
});

describe('the skins tab before the launcher account', () => {
  function tab(launcherAccount: LauncherAccountView, answers: Record<string, Answer> = {}) {
    const calls = backend(answers);
    const base = snapshotFixture();
    const result = render(
      <SkinsView snapshot={{ ...base, account: { ...base.account, launcherAccount } }} />,
    );
    const rerender = (next: LauncherAccountView) => {
      result.rerender(
        <SkinsView snapshot={{ ...base, account: { ...base.account, launcherAccount: next } }} />,
      );
    };
    return { calls, rerender };
  }
  const guest = () => view({ id: null, nick: null });
  const trying = () => screen.getByRole('region', { name: 'Trying on' });

  beforeEach(() => {
    window.localStorage.clear();
  });

  it('is the wardrobe with our skins and capes, every tab, asking nothing of the service', () => {
    const { calls } = tab(guest());
    expect(screen.getByRole('tablist', { name: 'Wardrobe' })).toBeVisible();
    expect(screen.getAllByRole('tab').map((t) => t.textContent)).toEqual([
      'Wardrobe 11',
      'Cosmetics',
      'Catalog',
      'Create',
      'Microsoft',
    ]);
    expect(screen.getByRole('button', { name: 'Editor' })).toBeVisible();
    // The first skin of ours is on the character.
    expect(within(trying()).getByText('Trying on “Fox”')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Create account' })).toBeVisible();
    expect(screen.queryByText(/^Launcher account:/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Knight”' }));
    expect(within(trying()).getByText('Trying on “Knight”')).toBeVisible();
    fireEvent.click(screen.getByRole('tab', { name: 'Wardrobe 11' }));
    fireEvent.click(screen.getByRole('button', { name: 'Capes 5' }));
    expect(screen.getByRole('button', { name: 'Try on “Ember cape”' })).toBeVisible();
    // Ours are the page's own: nothing reaches the skins service.
    expect(calls.some((c) => c.cmd === 'skins_wardrobe' || c.cmd === 'skins_texture')).toBe(false);
  });

  it('asks to sign in to wear, and sends nothing', () => {
    const { calls } = tab(guest());
    fireEvent.click(within(trying()).getByRole('button', { name: 'Wear' }));
    expect(screen.getByText('Sign in to your Fenek account to save and wear skins.')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Sign in' })).toHaveFocus();
    expect(changes(calls)).toEqual([]);
  });

  it('signs in, then opens the wardrobe on the skin that was tried', async () => {
    const { calls, rerender } = tab(guest(), {
      skins_take: (args: Record<string, unknown>) =>
        picked({ name: String(args.name), frames: 2, height: 128 }),
      skins_wardrobe: closet(),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Bee”' }));
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    await waitFor(() => {
      expect(named(calls, 'launcher_account_open')).toHaveLength(1);
    });
    await waitFor(() => {
      expect(named(calls, 'skins_take')).toHaveLength(1);
    });
    const take = named(calls, 'skins_take')[0]?.args;
    expect(take).toMatchObject({ kind: 'skin', name: 'bee.png' });
    expect(String(take?.data)).toMatch(/^iVBORw0KGgo/);
    rerender(view());
    expect(await screen.findByRole('form', { name: 'New skin' })).toBeVisible();
    expect(screen.getByDisplayValue('bee')).toBeVisible();
  });

  it('opens the wardrobe as it is when nothing was tried', async () => {
    const { rerender } = tab(guest(), { skins_wardrobe: closet() });
    fireEvent.click(within(trying()).getByRole('button', { name: 'Cancel' }));
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    rerender(view());
    expect(await screen.findByRole('tablist', { name: 'Wardrobe' })).toBeVisible();
    expect(await screen.findByText(/^Launcher account:/)).toBeVisible();
    expect(screen.queryByRole('form', { name: 'New skin' })).toBeNull();
  });

  it('keeps a lapsed account’s wardrobe in sight until it signs in again', async () => {
    const { calls, rerender } = tab(view(), {
      skins_wardrobe: closet({ items: [item(1, { name: 'My knight' })] }),
    });
    expect(await screen.findByRole('button', { name: 'Try on “My knight”' })).toBeVisible();
    rerender(view({ needsSignIn: true, problem: 'sign_in_again' }));
    expect(await screen.findByRole('button', { name: 'Try on “My knight”' })).toBeVisible();
    expect(screen.getByRole('region', { name: /signed out/i })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Create account' })).toBeNull();
    expect(named(calls, 'skins_wardrobe')).toHaveLength(1);
  });

  it('asks to sign in on a new file’s own screen, and opens it again once signed in', async () => {
    const { calls, rerender } = tab(
      guest(),
      viaTake({
        skins_pick: picked({ name: 'mine.png', frames: 1, height: 64 }),
        skins_wardrobe: closet(),
      }),
    );
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    // The new view has settled: its title took the focus, as it does for a player.
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'New skin' })).toHaveFocus();
    });
    fireEvent.click(within(form).getByRole('button', { name: 'Save and wear' }));
    expect(screen.getByText('Sign in to your Fenek account to save and wear skins.')).toBeVisible();
    const signIn = screen.getByRole('button', { name: 'Sign in' });
    expect(signIn).toHaveFocus();
    expect(changes(calls)).toEqual([]);
    expect(named(calls, 'skins_upload')).toEqual([]);
    fireEvent.click(signIn);
    rerender(view());
    expect(await screen.findByRole('form', { name: 'New skin' })).toBeVisible();
    expect(screen.getByDisplayValue('mine')).toBeVisible();
  });

  it('takes along only the picture of the editor session open now', async () => {
    const { calls, rerender } = tab(guest(), {
      skins_take: (args: Record<string, unknown>) => picked({ name: String(args.name) }),
      skins_wardrobe: closet(),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Editor' }));
    await screen.findByRole('heading', { name: 'Skin editor' });
    fireEvent.click(screen.getByRole('button', { name: 'Save to wardrobe' }));
    await waitFor(() => {
      expect(named(calls, 'skins_take')).toHaveLength(1);
    });
    expect(
      await screen.findByText('Sign in to your Fenek account to save and wear skins.'),
    ).toBeVisible();
    // Left and opened again: the picture taken before is not this session's.
    fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Editor' }));
    await screen.findByRole('heading', { name: 'Skin editor' });
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    rerender(view());
    expect(await screen.findByText(/^Launcher account:/)).toBeVisible();
    expect(screen.queryByRole('form', { name: 'New skin' })).toBeNull();
  });

  it('takes along the name, arms and frame times the editor was told', async () => {
    editorSaves.current = ['A knight with a very long name from the catalog', true, [120]];
    const { rerender } = tab(guest(), {
      skins_take: () => picked({ name: 'editor.png', height: 128, frames: 2, frameMs: [100, 100] }),
      skins_wardrobe: closet(),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Editor' }));
    await screen.findByRole('heading', { name: 'Skin editor' });
    fireEvent.click(screen.getByRole('button', { name: 'Save to wardrobe' }));
    await screen.findByText('Sign in to your Fenek account to save and wear skins.');
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    rerender(view());
    const form = await screen.findByRole('form', { name: 'New skin' });
    expect(within(form).getByDisplayValue('A knight with a very long name f')).toBeVisible();
    expect(within(form).getByDisplayValue('120')).toBeVisible();
    expect(within(form).getByRole('radio', { name: /Slim/ })).toBeChecked();
    editorSaves.current = ['Drawn', false, null];
  });

  it('sends what a remix draft is based on, even when the editor was opened empty', async () => {
    const { calls } = tab(guest(), {
      skins_take: (args: Record<string, unknown>) => picked({ name: String(args.name) }),
      skins_wardrobe: closet(),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Editor' }));
    await screen.findByRole('heading', { name: 'Skin editor' });
    fireEvent.click(screen.getByRole('button', { name: 'Go on with a remix draft' }));
    expect(await screen.findByText(/Old knight/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Save to wardrobe' }));
    await waitFor(() => {
      expect(named(calls, 'skins_take')).toHaveLength(1);
    });
    expect(named(calls, 'skins_take')[0]?.args.basedOn).toBe('cccccccccc01');
  });

  it('offers no sending to the catalog and no submissions before the account', async () => {
    tab(guest(), { skins_catalog: catalogPage([]) });
    fireEvent.click(within(card('Knight')).getByRole('button', { name: 'Actions: Knight' }));
    expect(screen.queryByRole('menuitem', { name: 'Send to the catalog' })).toBeNull();
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    await screen.findByRole('tabpanel', { name: 'Catalog' });
    expect(screen.queryByRole('button', { name: 'My submissions' })).toBeNull();
  });

  it('lets go of what a cancelled sign-in took along once nothing is tried', async () => {
    const { calls, rerender } = tab(guest(), {
      skins_take: (args: Record<string, unknown>) => picked({ name: String(args.name) }),
      skins_wardrobe: closet(),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    await waitFor(() => {
      expect(named(calls, 'skins_take')).toHaveLength(1);
    });
    // The window was closed; the try-on is cancelled and signing in starts again.
    fireEvent.click(within(trying()).getByRole('button', { name: 'Cancel' }));
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    rerender(view());
    expect(await screen.findByText(/^Launcher account:/)).toBeVisible();
    expect(screen.queryByRole('form', { name: 'New skin' })).toBeNull();
  });

  it('forgets the kept wardrobe once signed out on purpose', async () => {
    const { rerender } = tab(view(), {
      skins_wardrobe: closet({ items: [item(1, { name: 'My knight' })] }),
    });
    expect(await screen.findByRole('button', { name: 'Try on “My knight”' })).toBeVisible();
    rerender(guest());
    rerender(view({ needsSignIn: true, problem: 'sign_in_again' }));
    expect(screen.queryByRole('button', { name: 'Try on “My knight”' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Try on “Fox”' })).toBeVisible();
  });
});

describe('while a request is on its way', () => {
  it('saves a new skin once, however often it is pressed, and waits to go back', async () => {
    const upload = later();
    const calls = await setup({
      skins_pick: picked({ frames: 1, height: 64 }),
      skins_upload: () => upload.answer,
      skins_wardrobe_change: closet({ items: [item(7)] }),
    });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    const wear = within(form).getByRole('button', { name: 'Save and wear' });
    fireEvent.click(wear);
    await waitFor(() => {
      expect(wear).toHaveAttribute('aria-disabled', 'true');
    });
    fireEvent.click(wear);
    fireEvent.submit(form);
    fireEvent.click(within(form).getByRole('button', { name: 'Save to wardrobe' }));
    // Going back now would hide a save that still happens.
    fireEvent.click(screen.getByRole('button', { name: 'Wardrobe' }));
    expect(screen.getByRole('form', { name: 'New skin' })).toBeVisible();
    upload.give({ skin: texture(7), cape: null, uploads: null });
    expect(await screen.findByRole('tablist', { name: 'Wardrobe' })).toBeVisible();
    expect(named(calls, 'skins_upload')).toHaveLength(1);
    expect(named(calls, 'skins_keep')).toHaveLength(0);
    expect(changes(calls)).toEqual([{ action: 'keepWorn', kind: 'skin', name: 'neon_walk' }]);
  });

  it('keeps a new skin once', async () => {
    const keep = later();
    const calls = await setup({
      skins_pick: picked({ frames: 1, height: 64 }),
      skins_keep: () => keep.answer,
    });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    const save = within(form).getByRole('button', { name: 'Save to wardrobe' });
    fireEvent.click(save);
    await waitFor(() => {
      expect(save).toHaveAttribute('aria-disabled', 'true');
    });
    fireEvent.click(save);
    keep.give(closet({ items: [item(7)] }));
    await screen.findByRole('tablist', { name: 'Wardrobe' });
    expect(named(calls, 'skins_keep')).toHaveLength(1);
  });

  it('sends one change for a star, a menu and a removal pressed meanwhile', async () => {
    const answer = later();
    const calls = await setup({
      skins_wardrobe: closet({ items: [item(1), item(2)] }),
      skins_wardrobe_change: () => answer.answer,
    });
    const star = within(card('Skin 1')).getByRole('button', { name: 'Favourite' });
    fireEvent.click(star);
    await waitFor(() => {
      expect(star).toHaveAttribute('aria-disabled', 'true');
    });
    fireEvent.click(star);
    menu('Skin 1', 'Wear');
    menu('Skin 2', 'Remove from the wardrobe…');
    fireEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Remove' }),
    );
    menu('Skin 2', 'Rename');
    fireEvent.change(screen.getByRole('textbox', { name: 'Name in the wardrobe' }), {
      target: { value: 'Neon' },
    });
    fireEvent.submit(screen.getByRole('textbox', { name: 'Name in the wardrobe' }));
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Skin 1”' }));
    fireEvent.click(
      within(screen.getByRole('region', { name: 'Trying on' })).getByRole('button', {
        name: 'Wear',
      }),
    );
    expect(changes(calls)).toEqual([
      { action: 'favourite', of: 'item', id: id(1), favourite: true },
    ]);
    answer.give(closet({ items: [{ ...item(1), favourite: true }, item(2)] }));
    await waitFor(() => {
      expect(star).not.toHaveAttribute('aria-disabled');
    });
    expect(changes(calls)).toHaveLength(1);
  });

  it('takes no file while one is being picked', async () => {
    const pick = later();
    const calls = await setup({ skins_pick: () => pick.answer });
    const upload = screen.getByRole('button', { name: /^Upload a skin/ });
    fireEvent.click(upload);
    await waitFor(() => {
      expect(upload).toHaveAttribute('aria-disabled', 'true');
    });
    fireEvent.click(upload);
    const target = upload.closest('li');
    if (target === null) throw new Error('no drop target');
    // A file held over the card is not offered a place.
    await dropOn(target, undefined, { hold: true });
    expect(target).toHaveAttribute('data-over', 'false');
    await drop([dropped('other.png', 'PNG')]);
    expect(named(calls, 'dropped_files')).toHaveLength(0);
    pick.give(null);
    await waitFor(() => {
      expect(upload).not.toHaveAttribute('aria-disabled');
    });
    expect(named(calls, 'skins_pick')).toHaveLength(1);
    expect(named(calls, 'skins_take')).toHaveLength(0);
    // Closing the dialog is no problem.
    expect(screen.queryByText(/went wrong/)).not.toBeInTheDocument();
  });
});

describe('wearing what is tried on', () => {
  const wardrobe = closet({
    worn: { skin: texture(9), cape: texture(8, { height: 32 }), uploads: null },
    items: [item(1), item(9, { name: 'Worn skin' }), cape(3), cape(8, { name: 'Worn cape' })],
  });
  const skinOn = closet({ ...wardrobe, worn: { ...wardrobe.worn, skin: texture(1) } });

  async function tryBoth(second: unknown) {
    const changed = vi.fn();
    const off = onOwnSkinChanged(changed);
    let answers = 0;
    const calls = await setup({
      skins_wardrobe: wardrobe,
      skins_wardrobe_change: () => {
        answers += 1;
        return answers === 1 ? skinOn : second;
      },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Skin 1”' }));
    fireEvent.click(screen.getByRole('button', { name: 'Capes 2' }));
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Cape 3”' }));
    fireEvent.click(
      within(screen.getByRole('region', { name: 'Trying on' })).getByRole('button', {
        name: 'Wear',
      }),
    );
    return { calls, changed, off };
  }

  it('keeps what was put on when the next piece is refused', async () => {
    const { calls, changed, off } = await tryBoth('gone');
    expect(await screen.findByText(/isn’t in the wardrobe anymore/)).toBeVisible();
    expect(changes(calls)).toHaveLength(2);
    // The skin is on; the cape is still tried on, to wear again.
    const bar = screen.getByRole('region', { name: 'Trying on' });
    expect(within(bar).getByText('Trying on the cape “Cape 3”')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Skins 2' }));
    expect(within(card('Skin 1')).getByText('Worn')).toBeVisible();
    expect(changed).toHaveBeenCalledTimes(1);
    off();
  });

  it('keeps what was put on when the next answer is not a wardrobe', async () => {
    const { off } = await tryBoth({ items: 'junk' });
    expect(
      await screen.findByText('Something went wrong on the skins server. Try again later.'),
    ).toBeVisible();
    expect(screen.getByRole('region', { name: 'Trying on' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Skins 2' }));
    expect(within(card('Skin 1')).getByText('Worn')).toBeVisible();
    off();
  });
});

/** A recipe as the core makes one (shared/skin-recipe). */
function recipe(seed: number, overrides: Partial<SkinRecipe> = {}): SkinRecipe {
  return {
    body: 'human',
    arms: 'classic',
    style: 'flat',
    eyes: 'normal',
    mouth: 'smile',
    brows: 'thin',
    face: 'none',
    hair: 'short',
    headwear: 'none',
    top: 'hoodie',
    pattern: 'plain',
    bottom: 'jeans',
    shoes: 'sneakers',
    gloves: 'none',
    extra: 'none',
    colors: {
      skin: '#f1c8a8',
      hair: '#3a2418',
      eyes: '#1464d2',
      top: '#151515',
      top2: '#e51d2a',
      bottom: '#1f2a44',
      shoes: '#f4f4f4',
      accent: '#00d8ef',
    },
    seed,
    ...overrides,
  };
}

/** A recipe's picture as the core draws it: its seed in the PNG, to tell them apart. */
const drawnOf = (r: SkinRecipe) => ({
  preview: `${PNG}${String(r.seed)}`,
  slim: r.arms === 'slim',
});

function capeRecipe(seed: number, overrides: Partial<CapeRecipe> = {}): CapeRecipe {
  return {
    background: 'drape',
    layers: [{ shape: 'chevron_down', color: '#d9b04c' }],
    border: 'gold',
    emblem: 'crown',
    place: 'middle',
    outline: true,
    light: 2,
    animation: 'none',
    main: '#1b2640',
    second: '#2e4470',
    trim: '#d9b04c',
    mark: '#f7e7b4',
    seed,
    ...overrides,
  };
}

const drawnCapeOf = (r: CapeRecipe, finish?: CapeFinish | null) => ({
  preview: `${PNG}cape${String(r.seed)}`,
  size: finish?.size ?? 64,
  frames: finish !== null && finish !== undefined && finish.animation !== 'none' ? 8 : 1,
  frameMs:
    finish !== null && finish !== undefined && finish.animation !== 'none'
      ? [120, 120, 120, 120, 120, 120, 120, 120]
      : [],
});

/** Whether words are taken now, as the core gives it. */
const wordsState = (overrides: Record<string, unknown> = {}) => ({
  available: true,
  allowed: true,
  left: 20,
  day: 20,
  waiting: null,
  kinds: ['skin', 'cape', 'set'],
  ...overrides,
});

const ASK = 'ab'.repeat(16);

/** The core's "Create" commands, drawing whatever it is given. */
function createAnswers(overrides: Record<string, Answer> = {}): Record<string, Answer> {
  return {
    skins_create_random: [recipe(1), recipe(2), recipe(3), recipe(4)],
    skins_create_draw: (args: Record<string, unknown>) => drawnOf(args.recipe as SkinRecipe),
    skins_create_similar: [recipe(11), recipe(12), recipe(13), recipe(14)],
    skins_create_choices: (args: Record<string, unknown>) =>
      args.field === 'hair'
        ? [
            { value: 'short', preview: PNG },
            { value: 'long', preview: `${PNG}long` },
            { value: 'afro', preview: null },
          ]
        : [{ value: (args.recipe as Record<string, unknown>)[args.field as string], preview: PNG }],
    skins_create_take: picked({ height: 64, frames: 1, name: 'My skin' }),
    skins_create_cape_random: [capeRecipe(101), capeRecipe(102), capeRecipe(103), capeRecipe(104)],
    skins_create_cape_similar: [capeRecipe(111), capeRecipe(112), capeRecipe(113), capeRecipe(114)],
    skins_create_cape_for_skin: (args: Record<string, unknown>) =>
      capeRecipe(200 + (args.recipe as SkinRecipe).seed),
    skins_create_cape_draw: (args: Record<string, unknown>) =>
      drawnCapeOf(args.recipe as CapeRecipe, (args.finish as CapeFinish | null) ?? null),
    skins_create_cape_choices: (args: Record<string, unknown>) =>
      args.field === 'background'
        ? [
            { value: 'drape', preview: PNG, recipe: args.recipe },
            {
              value: 'stars',
              preview: `${PNG}stars`,
              recipe: { ...(args.recipe as CapeRecipe), background: 'stars' },
            },
          ]
        : [{ value: 'none', preview: PNG, recipe: args.recipe }],
    skins_create_cape_take: picked({ kind: 'cape', height: 32, frames: 1, name: 'My cape' }),
    skins_create_state: wordsState({ available: false }),
    ...overrides,
  };
}

async function openCreate(answers: Record<string, Answer> = {}) {
  const calls = await setup(createAnswers(answers));
  fireEvent.click(screen.getByRole('tab', { name: 'Create' }));
  return calls;
}

describe('creating a skin', () => {
  it('describes a skin in words and follows the ask until its skins come', async () => {
    const calls = await openCreate({
      skins_create_state: wordsState({ left: 3 }),
      skins_create_ask: { state: 'asked', id: ASK, left: 2 },
      skins_create_result: {
        state: 'done',
        kind: 'skin',
        skins: [
          { recipe: recipe(21, { arms: 'slim' }), title: 'Ночной маг' },
          { recipe: recipe(22, { arms: 'slim' }), title: '' },
        ],
      },
      skins_keep: closet({ items: [item(7, { name: 'Ночной маг' })] }),
    });
    const panel = screen.getByRole('tabpanel');
    expect(await within(panel).findByText(/3 of 20 descriptions left today/)).toBeVisible();
    const button = within(panel).getByRole('button', { name: 'Come up with 4 variants' });
    expect(button).toBeDisabled();
    fireEvent.change(within(panel).getByRole('textbox', { name: /Describe the skin in words/ }), {
      target: { value: 'маг ночи\nсо звёздами' },
    });
    fireEvent.change(within(panel).getByRole('combobox', { name: 'Arms' }), {
      target: { value: 'slim' },
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'purple' }));
    fireEvent.click(button);
    expect(
      await within(panel).findByRole('button', { name: 'Coming up with variants…' }),
    ).toBeVisible();
    expect(named(calls, 'skins_create_ask')[0]?.args).toEqual({
      words: {
        text: 'маг ночи\nсо звёздами',
        kind: 'skin',
        style: '',
        arms: 'slim',
        freedom: 'close',
        colors: ['purple'],
      },
    });
    expect(
      await within(panel).findByText(
        '2 of 20 descriptions left today. “Random”, “Similar” and “By parts” have no limit.',
      ),
    ).toBeVisible();
    // The ask is looked at by its ID until it is done; its titles name the variants.
    expect(
      await within(panel).findByRole('button', { name: 'Try on variant 2' }, { timeout: 5000 }),
    ).toBeVisible();
    expect(named(calls, 'skins_create_result')[0]?.args).toEqual({ id: ASK });
    expect(within(panel).getByText('Ночной маг')).toBeVisible();
    expect(within(panel).getByText('from your description')).toBeVisible();
    expect(screen.getByText('Trying on variant 1')).toBeVisible();
    // Kept under the model's name.
    fireEvent.click(screen.getByRole('button', { name: 'To wardrobe' }));
    await waitFor(() => {
      expect(named(calls, 'skins_create_take')[0]?.args).toEqual({
        recipe: recipe(21, { arms: 'slim' }),
        title: 'Ночной маг',
        finish: null,
      });
    });
  });

  it('goes on asking for the variants after a moment without the service', async () => {
    let asked = 0;
    await openCreate({
      skins_create_state: wordsState({ waiting: ASK, kinds: ['skin'] }),
      skins_create_result: () => {
        asked += 1;
        if (asked === 1) throw new Error('server');
        return { state: 'done', kind: 'skin', skins: [{ recipe: recipe(21), title: 'Ranger' }] };
      },
    });
    const panel = screen.getByRole('tabpanel');
    expect(await within(panel).findByText('Ranger', undefined, { timeout: 5000 })).toBeVisible();
    expect(asked).toBe(2);
  });

  it('says why words are not taken, and what came of an ask', async () => {
    await openCreate({ skins_create_state: wordsState({ allowed: false }) });
    let panel = screen.getByRole('tabpanel');
    expect(await within(panel).findByText(/Describing a skin in words unlocks/)).toBeVisible();
    expect(within(panel).getByRole('button', { name: 'Come up with 4 variants' })).toBeDisabled();
    cleanup();

    await openCreate({
      skins_create_state: wordsState(),
      skins_create_ask: { state: 'refused', reason: 'limit' },
    });
    panel = screen.getByRole('tabpanel');
    fireEvent.change(
      await within(panel).findByRole('textbox', { name: /Describe the skin in words/ }),
      { target: { value: 'a knight' } },
    );
    await waitFor(() => {
      expect(within(panel).getByRole('button', { name: 'Come up with 4 variants' })).toBeEnabled();
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Come up with 4 variants' }));
    expect(await within(panel).findByText(/You've used all your descriptions/)).toBeVisible();
    expect(within(panel).getByRole('button', { name: 'Come up with 4 variants' })).toBeDisabled();
    cleanup();

    // An ask made before (another window, a restart) is followed; a refused one says so.
    await openCreate({
      skins_create_state: wordsState({ waiting: ASK, kinds: ['skin'] }),
      skins_create_result: { state: 'failed', reason: 'refused' },
    });
    panel = screen.getByRole('tabpanel');
    expect(
      await within(panel).findByText(/We couldn’t use this description\. Describe/, undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();
    // An older server that only advertises skin keeps cape words disabled.
    fireEvent.change(within(panel).getByRole('combobox', { name: 'What to make' }), {
      target: { value: 'cape' },
    });
    expect(within(panel).getByRole('button', { name: 'Come up with 4 variants' })).toBeDisabled();
  });

  it('says words are not taken yet, and makes four random ones here', async () => {
    const calls = await openCreate();
    const panel = screen.getByRole('tabpanel');
    expect(within(panel).getByRole('button', { name: 'Come up with 4 variants' })).toBeDisabled();
    expect(await within(panel).findByText(/Describing in words is turned off/)).toBeVisible();
    expect(within(panel).getByText(/Describe a skin or press “Random”/)).toBeVisible();
    // The description is never longer than the service takes.
    const words = within(panel).getByRole('textbox', { name: /Describe the skin in words/ });
    fireEvent.change(words, { target: { value: 'я'.repeat(250) } });
    expect((words as HTMLTextAreaElement).value).toHaveLength(200);
    fireEvent.change(within(panel).getByRole('combobox', { name: 'Arms' }), {
      target: { value: 'slim' },
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Random' }));
    expect(await within(panel).findByRole('button', { name: 'Try on variant 4' })).toBeVisible();
    // The arms chosen go into every recipe drawn.
    const drawn = named(calls, 'skins_create_draw').map((c) => c.args.recipe as SkinRecipe);
    expect(drawn.map((r) => [r.seed, r.arms])).toEqual([
      [1, 'slim'],
      [2, 'slim'],
      [3, 'slim'],
      [4, 'slim'],
    ]);
    expect(within(panel).getAllByText('random')).toHaveLength(4);
    // The first is tried on at once.
    expect(within(panel).getByRole('button', { name: 'Try on variant 1' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(screen.getByText('Trying on variant 1')).toBeVisible();
    fireEvent.click(within(panel).getByRole('button', { name: 'Try on variant 3' }));
    expect(screen.getByText('Trying on variant 3')).toBeVisible();
    // Nothing left this computer.
    expect(named(calls, 'skins_upload')).toHaveLength(0);
    expect(named(calls, 'skins_keep')).toHaveLength(0);
    expect(named(calls, 'skins_create_take')).toHaveLength(0);
  });

  it('draws what is tried on larger and moving, and keeps it so', async () => {
    const calls = await openCreate({
      skins_create_finish: {
        preview: `${PNG}hd`,
        slim: false,
        size: 256,
        frames: 2,
        frameMs: [2600, 140],
      },
      skins_keep: closet({ items: [item(7, { name: 'My skin' })] }),
    });
    const panel = screen.getByRole('tabpanel');
    // Only what the core draws: three sizes, three animations.
    const size = within(panel).getByRole('combobox', { name: 'Size' });
    expect(
      within(size)
        .getAllByRole('option')
        .map((o) => o.textContent),
    ).toEqual(['64 (standard)', '128 HD', '256 HD']);
    fireEvent.change(size, { target: { value: '256' } });
    fireEvent.change(within(panel).getByRole('combobox', { name: 'Animation' }), {
      target: { value: 'blink' },
    });
    expect(within(panel).getByText(/Players with the launcher’s mod see HD/)).toBeVisible();
    // Junk in the list is never taken.
    fireEvent.change(size, { target: { value: '512' } });
    fireEvent.click(within(panel).getByRole('button', { name: 'Random' }));
    await screen.findByText('Trying on variant 1');
    await waitFor(() => {
      expect(named(calls, 'skins_create_finish')[0]?.args).toEqual({
        recipe: recipe(1),
        finish: { size: 256, animation: 'blink' },
      });
    });
    fireEvent.click(screen.getByRole('button', { name: 'To wardrobe' }));
    await waitFor(() => {
      expect(named(calls, 'skins_create_take')[0]?.args).toEqual({
        recipe: recipe(1),
        title: 'My skin',
        finish: { size: 256, animation: 'blink' },
      });
    });
  });

  it('adapts controls and animations across skin, cape, and set modes', async () => {
    await openCreate();
    const panel = screen.getByRole('tabpanel');
    const box = within(panel).getByRole('textbox', { name: /Describe the skin in words/ });
    expect(box).toHaveAttribute(
      'placeholder',
      'Go into detail on clothes, hair or accessories — it really helps the skin come out right.',
    );
    fireEvent.change(within(panel).getByRole('combobox', { name: 'Animation' }), {
      target: { value: 'blink' },
    });
    expect(within(panel).getByText(/Players with the launcher’s mod see HD/)).toBeVisible();

    const what = within(panel).getByRole('combobox', { name: 'What to make' });
    fireEvent.change(what, { target: { value: 'cape' } });
    expect(within(panel).queryByRole('combobox', { name: 'Arms' })).toBeNull();
    expect(within(panel).getByRole('combobox', { name: 'Size' })).toBeVisible();
    const capeAnim = within(panel).getByRole('combobox', { name: 'Animation' });
    expect(
      within(capeAnim)
        .getAllByRole('option')
        .map((o) => o.textContent),
    ).toEqual(['None', 'Twinkle', 'Shine', 'Flame', 'Wave', 'Pulse']);
    fireEvent.change(capeAnim, { target: { value: 'twinkle' } });
    expect(within(panel).getByText(/cape animation/)).toBeVisible();

    fireEvent.change(what, { target: { value: 'set' } });
    expect(within(panel).getByRole('combobox', { name: 'Arms' })).toBeVisible();
    expect(within(panel).getByRole('combobox', { name: 'Skin animation' })).toHaveValue('blink');
    expect(within(panel).getByRole('combobox', { name: 'Cape animation' })).toHaveValue('twinkle');

    // Switching back to skin keeps previous skin animation intact.
    fireEvent.change(what, { target: { value: 'skin' } });
    expect(within(panel).getByRole('combobox', { name: 'Arms' })).toBeVisible();
    expect(within(panel).getByRole('combobox', { name: 'Animation' })).toHaveValue('blink');
  });

  it('generates capes, edits them by parts, and keeps without showing skin-only actions', async () => {
    const calls = await openCreate({
      skins_keep: closet({ items: [item(9, { kind: 'cape', name: 'My cape' })] }),
    });
    const panel = screen.getByRole('tabpanel');
    fireEvent.change(within(panel).getByRole('combobox', { name: 'What to make' }), {
      target: { value: 'cape' },
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Random' }));
    expect(await within(panel).findByRole('button', { name: 'Try on variant 4' })).toBeVisible();
    expect(named(calls, 'skins_create_cape_random')).toHaveLength(1);
    const bar = screen.getByRole('region', { name: 'Trying on' });
    fireEvent.click(within(bar).getByRole('button', { name: 'Help: Trying on' }));
    expect(screen.getByText(/Both upload the cape\./)).toBeVisible();
    // Cape try bar has no Edit action (skin editor is skin-only).
    expect(within(bar).queryByRole('button', { name: 'More actions' })).toBeNull();

    // Open cape By parts and pick a background choice: tiles with the parts' names.
    const [firstParts] = within(panel).getAllByRole('button', { name: 'By parts' });
    expect(firstParts).toBeDefined();
    if (firstParts !== undefined) fireEvent.click(firstParts);
    expect(await within(panel).findByRole('button', { name: 'Stars' })).toBeVisible();
    fireEvent.click(within(panel).getByRole('button', { name: 'Stars' }));
    expect(screen.getByText('Trying on variant 1 with your changes')).toBeVisible();

    fireEvent.click(within(bar).getByRole('button', { name: 'To wardrobe' }));
    await waitFor(() => {
      expect(named(calls, 'skins_create_cape_take')).toHaveLength(1);
    });
    expect(named(calls, 'skins_create_cape_take')[0]?.args.recipe).toMatchObject({
      background: 'stars',
    });
    expect(named(calls, 'skins_keep')[0]?.args).toMatchObject({ kind: 'cape' });
  });

  it('matches a cape to a skin and saves a set directly to Sets without wearing it', async () => {
    let keepCount = 0;
    const calls = await openCreate({
      skins_keep: () => {
        keepCount += 1;
        if (keepCount === 1) {
          return closet({ items: [item(51, { kind: 'skin', name: 'My skin' })] });
        }
        return closet({
          items: [
            item(51, { kind: 'skin', name: 'My skin' }),
            item(52, { kind: 'cape', name: 'My cape' }),
          ],
        });
      },
      skins_wardrobe_change: closet({
        items: [
          item(51, { kind: 'skin', name: 'My skin' }),
          item(52, { kind: 'cape', name: 'My cape' }),
        ],
      }),
    });
    const panel = screen.getByRole('tabpanel');
    fireEvent.click(within(panel).getByRole('button', { name: 'Random' }));
    expect(await within(panel).findByRole('button', { name: 'Try on variant 1' })).toBeVisible();

    // Match a cape turns skin card 1 into a Set card.
    const [firstMatch] = within(panel).getAllByRole('button', { name: 'Match a cape' });
    expect(firstMatch).toBeDefined();
    if (firstMatch !== undefined) fireEvent.click(firstMatch);
    await waitFor(() => {
      expect(named(calls, 'skins_create_cape_for_skin')).toHaveLength(1);
    });
    const bar = screen.getByRole('region', { name: 'Trying on' });
    fireEvent.click(within(bar).getByRole('button', { name: 'Help: Trying on' }));
    expect(screen.getByText(/Both upload the skin and cape\./)).toBeVisible();

    // Opening By parts on a Set shows the Skin / Cape editor switcher.
    const [setParts] = within(panel).getAllByRole('button', { name: 'By parts' });
    expect(setParts).toBeDefined();
    if (setParts !== undefined) fireEvent.click(setParts);
    expect(within(panel).getByRole('radiogroup', { name: 'Editing' })).toBeVisible();
    fireEvent.click(within(panel).getByRole('radio', { name: 'Cape' }));
    expect(await within(panel).findByRole('button', { name: 'Stars' })).toBeVisible();

    // Saving a Set to wardrobe uploads both items and saves a Set card via Option B.
    fireEvent.click(within(bar).getByRole('button', { name: 'To wardrobe' }));
    await waitFor(() => {
      expect(changes(calls)).toEqual([
        {
          action: 'keepSet',
          name: 'My set',
          skinId: id(51),
          capeId: id(52),
        },
      ]);
    });
    expect(named(calls, 'skins_upload')).toHaveLength(0);
  });

  it('asks the model for a matching set in words', async () => {
    const calls = await openCreate({
      skins_create_state: wordsState({ left: 5 }),
      skins_create_ask: { state: 'asked', id: ASK, left: 4 },
      skins_create_result: {
        state: 'done',
        kind: 'set',
        skins: [{ recipe: recipe(31), cape: capeRecipe(301), title: 'Star Knight' }],
      },
    });
    const panel = screen.getByRole('tabpanel');
    fireEvent.change(within(panel).getByRole('combobox', { name: 'What to make' }), {
      target: { value: 'set' },
    });
    fireEvent.change(
      within(panel).getByRole('textbox', { name: /Describe the skin and cape in words/ }),
      {
        target: { value: 'star knight in navy and gold' },
      },
    );
    await waitFor(() => {
      expect(within(panel).getByRole('button', { name: 'Come up with 4 variants' })).toBeEnabled();
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Come up with 4 variants' }));
    expect(named(calls, 'skins_create_ask')[0]?.args).toEqual({
      words: {
        text: 'star knight in navy and gold',
        kind: 'set',
        style: '',
        arms: 'classic',
        freedom: 'close',
        colors: [],
      },
    });
    expect(
      await within(panel).findByText('Star Knight', undefined, { timeout: 5000 }),
    ).toBeVisible();
  });

  it('keeps generated variants and the tried skin when leaving and returning to Skins', async () => {
    const session = new CreateSessionStore();
    backend(createAnswers());
    const base = snapshotFixture();
    const snapA = {
      ...base,
      account: { ...base.account, launcherAccount: view({ id: 'acct-a', nick: 'Alex' }) },
    };
    const first = render(<SkinsView snapshot={snapA} createSession={session} />);
    await screen.findByRole('tab', { name: 'Create' });
    fireEvent.click(screen.getByRole('tab', { name: 'Create' }));
    const panel = screen.getByRole('tabpanel');
    fireEvent.change(within(panel).getByRole('textbox', { name: /Describe the skin in words/ }), {
      target: { value: 'forest ranger with green cloak' },
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Random' }));
    await screen.findByText('Trying on variant 1');
    expect(screen.getByRole('button', { name: 'Try on variant 4' })).toBeVisible();

    // Simulate navigating away to another screen (unmounts SkinsView) and coming back.
    first.unmount();
    const second = render(<SkinsView snapshot={snapA} createSession={session} />);
    await screen.findByText('Trying on variant 1');
    expect(screen.getByRole('tab', { name: 'Create' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('button', { name: 'Try on variant 4' })).toBeVisible();
    expect(screen.getByRole('textbox', { name: /Describe the skin in words/ })).toHaveValue(
      'forest ranger with green cloak',
    );

    // Another account never inherits the previous account's session.
    second.unmount();
    const snapB = {
      ...base,
      account: { ...base.account, launcherAccount: view({ id: 'acct-b', nick: 'Steve' }) },
    };
    render(<SkinsView snapshot={snapB} createSession={session} />);
    await screen.findByRole('tab', { name: 'Create' });
    expect(screen.getByRole('tab', { name: 'Create' })).toHaveAttribute('aria-selected', 'false');
    expect(screen.queryByText('Trying on variant 1')).toBeNull();
  });

  it('flips MoreMenu upward when opening below would pass the container bottom', () => {
    const { container } = render(
      <div style={{ overflowY: 'auto' }} data-testid="scroller">
        <MoreMenu
          label="More"
          ariaLabel="More"
          current={false}
          entries={[
            { kind: 'item', key: 'edit', label: 'Edit', onSelect: vi.fn() },
            { kind: 'item', key: 'mc', label: 'Wear in Minecraft', onSelect: vi.fn() },
          ]}
        />
      </div>,
    );
    const scroller = container.querySelector('[data-testid="scroller"]') as HTMLElement;
    const button = screen.getByRole('button', { name: 'More' });
    const rectOf = (top: number, bottom: number, left: number, right: number): DOMRect => ({
      top,
      bottom,
      left,
      right,
      width: right - left,
      height: bottom - top,
      x: left,
      y: top,
      toJSON: () => ({}),
    });
    const spy = vi
      .spyOn(HTMLElement.prototype, 'getBoundingClientRect')
      .mockImplementation(function (this: HTMLElement) {
        if (this === scroller) return rectOf(0, 600, 0, 800);
        if (this === button) return rectOf(540, 576, 400, 436);
        if (this.getAttribute('role') === 'menu') return rectOf(584, 704, 250, 436);
        return rectOf(0, 0, 0, 0);
      });
    try {
      fireEvent.click(button);
      const menuEl = screen.getByRole('menu');
      expect(menuEl.style.top).toBe('auto');
      expect(menuEl.style.bottom).toBe('calc(100% + var(--space-2))');
    } finally {
      spy.mockRestore();
    }
  });

  it('keeps what is tried on as an upload, drawn again by the core', async () => {
    const calls = await openCreate({
      skins_keep: closet({ items: [item(7, { name: 'My skin' })] }),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Random' }));
    await screen.findByText('Trying on variant 1');
    fireEvent.click(screen.getByRole('button', { name: 'To wardrobe' }));
    await waitFor(() => {
      expect(status()).toHaveTextContent('Saved to the wardrobe.');
    });
    expect(named(calls, 'skins_create_take')[0]?.args).toEqual({
      recipe: recipe(1),
      title: 'My skin',
      finish: null,
    });
    expect(named(calls, 'skins_keep')[0]?.args).toEqual({
      kind: 'skin',
      slim: false,
      frameMs: null,
      name: 'My skin',
    });
    expect(named(calls, 'skins_upload')).toHaveLength(0);
    expect(screen.queryByText(/Trying on variant/)).toBeNull();
    // "Create" stays open with its variants.
    expect(screen.getByRole('tab', { name: 'Create' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('button', { name: 'Try on variant 1' })).toBeVisible();
  });

  it('changes a variant by parts, and wears it with its arms', async () => {
    const after = closet({ worn: { skin: texture(9), cape: null, uploads: null } });
    const calls = await openCreate({
      skins_create_draw: (args: Record<string, unknown>) => {
        const r = args.recipe as SkinRecipe;
        return r.colors.hair === '#151515' ? 'invalid' : drawnOf(r);
      },
      skins_upload: after.worn,
      skins_wardrobe_change: closet({ ...after, items: [item(9, { name: 'My skin' })] }),
    });
    fireEvent.click(screen.getByRole('button', { name: 'Random' }));
    await screen.findByText('Trying on variant 1');
    fireEvent.click(within(card2()).getByRole('button', { name: 'By parts' }));
    expect(screen.getByRole('heading', { name: 'Variant 2 by parts' })).toBeVisible();
    expect(screen.getByText('Trying on variant 2')).toBeVisible();
    const hair = await screen.findByRole('button', { name: 'Long' });
    expect(screen.getByRole('button', { name: 'Short' })).toHaveAttribute('aria-pressed', 'true');
    // A choice that does not pass is not offered.
    expect(screen.getByRole('button', { name: 'Afro' })).toBeDisabled();
    fireEvent.click(hair);
    expect(screen.getByText('Trying on variant 2 with your changes')).toBeVisible();
    // A colour is drawn first; one the core refuses says so and changes nothing.
    const hairColour = screen.getByRole('radiogroup', { name: 'Colour: “Hair”' });
    fireEvent.click(within(hairColour).getByRole('radio', { name: 'Colour black' }));
    expect(await screen.findByText('Doesn’t go with these colours')).toBeVisible();
    expect(screen.getByText('Trying on variant 2 with your changes')).toBeVisible();
    fireEvent.click(within(hairColour).getByRole('radio', { name: 'Colour pink' }));
    await waitFor(() => {
      expect(
        named(calls, 'skins_create_draw').some(
          (c) => (c.args.recipe as SkinRecipe).colors.hair === '#ff39a7',
        ),
      ).toBe(true);
    });
    fireEvent.click(screen.getByRole('radio', { name: 'Body' }));
    fireEvent.click(screen.getByRole('radio', { name: 'Slim' }));
    await waitFor(() => {
      expect(
        named(calls, 'skins_create_draw').some(
          (c) => (c.args.recipe as SkinRecipe).arms === 'slim',
        ),
      ).toBe(true);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Wear' }));
    await waitFor(() => {
      expect(named(calls, 'skins_upload')).toHaveLength(1);
    });
    const taken = named(calls, 'skins_create_take')[0]?.args.recipe as SkinRecipe;
    expect([taken.seed, taken.hair, taken.colors.hair, taken.arms]).toEqual([
      2,
      'long',
      '#ff39a7',
      'slim',
    ]);
    expect(named(calls, 'skins_upload')[0]?.args).toEqual({
      kind: 'skin',
      slim: true,
      frameMs: null,
    });
    await waitFor(() => {
      expect(changes(calls)).toEqual([{ action: 'keepWorn', kind: 'skin', name: 'My skin' }]);
    });
  });

  it('keeps a variant first among those like it', async () => {
    const calls = await openCreate();
    fireEvent.click(screen.getByRole('button', { name: 'Random' }));
    await screen.findByText('Trying on variant 1');
    fireEvent.click(within(card2()).getByRole('button', { name: 'Similar' }));
    await waitFor(() => {
      expect(screen.getAllByText('similar')).toHaveLength(3);
    });
    expect(named(calls, 'skins_create_similar')[0]?.args).toEqual({ recipe: recipe(2) });
    expect(screen.getAllByText('random')).toHaveLength(1);
    expect(screen.getByText('Trying on variant 1')).toBeVisible();
  });

  it('leaves out what the core did not draw, and says why nothing came', async () => {
    await openCreate({
      skins_create_draw: (args: Record<string, unknown>) => {
        const r = args.recipe as SkinRecipe;
        return r.seed === 2 ? { preview: 'javascript:alert(1)', slim: false } : drawnOf(r);
      },
      skins_create_similar: 'invalid',
    });
    fireEvent.click(screen.getByRole('button', { name: 'Random' }));
    await screen.findByText('Trying on variant 1');
    expect(screen.queryByRole('button', { name: 'Try on variant 4' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Try on variant 3' })).toBeVisible();
    fireEvent.click(within(card2()).getByRole('button', { name: 'Similar' }));
    expect(await screen.findByText("Couldn't draw the variants. Please try again.")).toBeVisible();
    expect(screen.getByRole('button', { name: 'Try on variant 3' })).toBeVisible();
  });
});

/** The second variant's card. */
function card2(): HTMLElement {
  const li = screen.getByRole('button', { name: 'Try on variant 2' }).closest('li');
  if (li === null) throw new Error('no card for variant 2');
  return li;
}

describe('answers that are not what the core sends', () => {
  async function newSkin(answers: Record<string, Answer>) {
    const calls = await setup({ skins_pick: picked({ frames: 1, height: 64 }), ...answers });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    await screen.findByRole('form', { name: 'New skin' });
    return calls;
  }

  it('does not keep what is worn after an upload answered with junk', async () => {
    const calls = await newSkin({ skins_upload: { skin: { hash: 'x' }, cape: null } });
    fireEvent.click(screen.getByRole('button', { name: 'Save and wear' }));
    expect(
      await screen.findByText('Something went wrong on the skins server. Try again later.'),
    ).toBeVisible();
    expect(screen.getByRole('form', { name: 'New skin' })).toBeVisible();
    expect(changes(calls)).toEqual([]);
  });

  it('says it was worn but not kept when keeping answered with junk', async () => {
    await newSkin({
      skins_upload: { skin: texture(7), cape: null, uploads: null },
      skins_wardrobe_change: { items: 'junk' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save and wear' }));
    await waitFor(() => {
      expect(status()).toHaveTextContent(
        'You’re wearing it, but it wasn’t saved to your wardrobe.',
      );
    });
  });

  it('does not take junk for a kept skin', async () => {
    await newSkin({ skins_keep: { worn: null } });
    fireEvent.click(screen.getByRole('button', { name: 'Save to wardrobe' }));
    expect(
      await screen.findByText('Something went wrong on the skins server. Try again later.'),
    ).toBeVisible();
    expect(screen.getByRole('form', { name: 'New skin' })).toBeVisible();
  });
});

describe('the character', () => {
  it('shows the game’s own skin while none is worn, and what is tried on', async () => {
    await setup({ skins_wardrobe: closet({ items: [item(1)] }) });
    expect(
      screen.getByText('No skin yet, so you’re seeing the game’s default skin.'),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Skin 1”' }));
    expect(await screen.findByRole('img', { name: 'Skin from the front' })).toBeInTheDocument();
    expect(screen.getByRole('img', { name: 'Skin from the back' })).toBeInTheDocument();
    expect(
      screen.queryByText('No skin yet, so you’re seeing the game’s default skin.'),
    ).not.toBeInTheDocument();
    // On the card; the stage says only a warning.
    expect(screen.getAllByText('Trying on')).toHaveLength(1);
  });

  it('keeps what is worn on the character until a tried-on picture comes', async () => {
    const picture = later();
    await setup({
      skins_wardrobe: closet({
        worn: { skin: texture(9), cape: null, uploads: null },
        items: [item(1), item(9)],
      }),
      skins_texture: ({ hash: asked }: Record<string, unknown>) =>
        asked === hash(1) ? picture.answer : PNG,
    });
    expect(await screen.findByRole('img', { name: 'Skin from the front' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Skin 1”' }));
    expect(screen.getByRole('img', { name: 'Skin from the front' })).toBeInTheDocument();
    picture.give(PNG);
  });

  it('hides the cape for players without the mod', async () => {
    await setup({
      skins_wardrobe: closet({
        worn: { skin: texture(5), cape: texture(6, { height: 32 }), uploads: null },
      }),
    });
    expect(await screen.findByRole('img', { name: 'Cape from the back' })).toBeInTheDocument();
    openViewOptions();
    fireEvent.click(screen.getByRole('switch', { name: 'Without the mod' }));
    expect(screen.queryByRole('img', { name: 'Cape from the back' })).not.toBeInTheDocument();
  });

  it('shows a picked file’s name as text, whatever it holds', async () => {
    await setup({ skins_pick: picked({ name: '<img src=x onerror=alert(1)>.png' }) });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    expect(
      await screen.findByText(`${isolated('<img src=x onerror=alert(1)>.png')} · PNG 64×256`),
    ).toBeVisible();
    expect(document.querySelector('img[src="x"]')).toBeNull();
  });
});

describe('more of a card', () => {
  it('keeps the name form when the service refuses the name', async () => {
    const calls = await setup({
      skins_wardrobe: closet({ items: [item(1)] }),
      skins_wardrobe_change: 'bad_name',
    });
    menu('Skin 1', 'Rename');
    const input = screen.getByRole('textbox', { name: 'Name in the wardrobe' });
    fireEvent.change(input, { target: { value: 'Neon' } });
    fireEvent.submit(input);
    expect(await screen.findByText(/A name can have up to 32 characters,/)).toBeVisible();
    expect(screen.getByRole('textbox', { name: 'Name in the wardrobe' })).toHaveValue('Neon');
    expect(changes(calls)).toHaveLength(1);
  });

  it('closes the name form without asking when the name did not change', async () => {
    const calls = await setup({ skins_wardrobe: closet({ items: [item(1)] }) });
    menu('Skin 1', 'Rename');
    fireEvent.submit(screen.getByRole('textbox', { name: 'Name in the wardrobe' }));
    expect(screen.queryByRole('textbox', { name: 'Name in the wardrobe' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try on “Skin 1”' })).toHaveFocus();
    expect(changes(calls)).toEqual([]);
  });

  it('says why a name is refused, on the field', async () => {
    await setup({ skins_wardrobe: closet({ items: [item(1)] }), skins_pick: picked() });
    menu('Skin 1', 'Rename');
    const input = screen.getByRole('textbox', { name: 'Name in the wardrobe' });
    fireEvent.change(input, { target: { value: `a${char(0x200b)}b` } });
    expect(input).toHaveAccessibleDescription(/A name can have up to 32 characters,/);
    fireEvent.keyDown(input, { key: 'Escape' });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    const name = within(form).getByRole('textbox', { name: /Name in the wardrobe/ });
    expect(name).toHaveAccessibleDescription('Up to 32 characters. Only you can see it.');
    fireEvent.change(name, { target: { value: `a${char(0x202e)}b` } });
    expect(name).toHaveAccessibleDescription(
      /^Up to 32 characters\. Only you can see it\. A name can have up to 32 characters/,
    );
  });

  it('keeps the same status region from one view to the next, so its message is said', async () => {
    await setup({
      skins_pick: picked({ frames: 1, height: 64 }),
      skins_keep: closet({ items: [item(7)] }),
    });
    const region = status();
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    await screen.findByRole('form', { name: 'New skin' });
    expect(status()).toBe(region);
    fireEvent.click(screen.getByRole('button', { name: 'Save to wardrobe' }));
    await screen.findByRole('tablist', { name: 'Wardrobe' });
    expect(status()).toBe(region);
    expect(region).toHaveTextContent('Saved to the wardrobe.');
  });

  it('moves between tabs with the arrow keys in a right-to-left reading direction', async () => {
    await setup();
    const tablist = screen.getByRole('tablist', { name: 'Wardrobe' });
    tablist.style.direction = 'rtl';
    const wardrobeTab = screen.getByRole('tab', { name: 'Wardrobe 0' });
    wardrobeTab.focus();
    fireEvent.keyDown(wardrobeTab, { key: 'ArrowLeft' });
    expect(screen.getByRole('tab', { name: 'Cosmetics' })).toHaveFocus();
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Cosmetics' }), { key: 'ArrowRight' });
    expect(screen.getByRole('tab', { name: 'Wardrobe 0' })).toHaveFocus();
  });
});

describe('by nick, more', () => {
  it('does not open an answer that came after the panel was closed', async () => {
    const answer = later();
    const calls = await setup({ skins_by_nick: () => answer.answer, skins_pick: picked() });
    fireEvent.click(screen.getByRole('button', { name: 'Get a skin by nick' }));
    const form = screen.getByRole('form', { name: 'Get a skin by nick' });
    fireEvent.change(within(form).getByRole('textbox', { name: /Player's nick/ }), {
      target: { value: 'Alex_99' },
    });
    fireEvent.click(within(form).getByRole('button', { name: 'Take' }));
    fireEvent.submit(form);
    // Meanwhile nothing else is picked: the core keeps the answer as the skin's file.
    const upload = screen.getByRole('button', { name: /^Upload a skin/ });
    await waitFor(() => {
      expect(upload).toHaveAttribute('aria-disabled', 'true');
    });
    fireEvent.click(upload);
    fireEvent.click(within(form).getByRole('button', { name: 'Cancel' }));
    answer.give(picked({ name: 'Alex_99', slim: true }));
    await waitFor(() => {
      expect(upload).not.toHaveAttribute('aria-disabled');
    });
    expect(screen.queryByRole('heading', { name: 'New skin' })).not.toBeInTheDocument();
    expect(named(calls, 'skins_by_nick')).toHaveLength(1);
    expect(named(calls, 'skins_pick')).toHaveLength(0);
  });

  it('opens anew for the kind of the card it is opened from', async () => {
    await setup();
    fireEvent.click(screen.getByRole('button', { name: 'Get a skin by nick' }));
    fireEvent.change(screen.getByRole('textbox', { name: /Player's nick/ }), {
      target: { value: 'Alex_99' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Capes 0' }));
    fireEvent.click(screen.getByRole('button', { name: 'Or get one by a friend’s nick' }));
    const form = screen.getByRole('form', { name: 'Get a skin by nick' });
    expect(within(form).getByRole('radio', { name: 'Cape' })).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(within(form).getByRole('textbox', { name: /Player's nick/ })).toHaveFocus();
  });

  it('opens a taken skin without an old problem', async () => {
    await setup({
      skins_wardrobe: closet({ items: [item(1)] }),
      skins_wardrobe_change: 'network',
      skins_by_nick: picked({ name: 'Alex_99', frames: 1, height: 64, slim: false }),
    });
    fireEvent.click(within(card('Skin 1')).getByRole('button', { name: 'Favourite' }));
    expect(await screen.findByText(/Can't reach our skins server/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Get a skin by nick' }));
    fireEvent.change(screen.getByRole('textbox', { name: /Player's nick/ }), {
      target: { value: 'Alex_99' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Take' }));
    expect(await screen.findByRole('form', { name: 'New skin' })).toBeVisible();
    expect(screen.queryByText(/cannot be reached/)).not.toBeInTheDocument();
  });
});

/** A catalog entry as the core hands one (skins::CatalogEntry). */
function entry(n: number, overrides: Partial<CatalogEntry> = {}): CatalogEntry {
  return {
    basedOn: null,
    id: n.toString(16).padStart(12, 'a'),
    kind: 'skin',
    category: 'warriors',
    title: `Knight ${String(n)}`,
    author: null,
    credit: 'Sam',
    license: 'CC-BY-SA-3.0',
    texture: texture(200 + n),
    ...overrides,
  };
}

const catalogPage = (entries: CatalogEntry[], more = false): CatalogPage => ({
  entries,
  total: entries.length,
  more,
});

describe('the catalog', () => {
  it('tries an entry on and wears it with no upload', async () => {
    const calls = await setup({
      skins_catalog: catalogPage([entry(1), entry(2)]),
      skins_wardrobe_change: closet({
        worn: { skin: texture(201), cape: null, uploads: { left: 7, resetSeconds: 600 } },
      }),
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Try on “Knight 1”' }));
    const bar = screen.getByRole('region', { name: 'Trying on' });
    expect(within(bar).getByText('By Sam')).toBeVisible();
    expect(within(bar).getByText(/CC BY-SA 3\.0/)).toBeVisible();
    fireEvent.click(within(bar).getByRole('button', { name: 'Wear' }));
    await waitFor(() => {
      expect(changes(calls)).toEqual([{ action: 'catalogWear', id: entry(1).id }]);
    });
    expect(named(calls, 'skins_upload')).toHaveLength(0);
    expect(named(calls, 'skins_keep')).toHaveLength(0);
    await waitFor(() => {
      expect(screen.queryByRole('region', { name: 'Trying on' })).toBeNull();
    });
  });

  it('names what a remix is based on, and who made that', async () => {
    await setup({
      skins_catalog: catalogPage([
        entry(1, {
          basedOn: {
            id: 'cccccccccc01',
            title: 'Old knight',
            author: 'Alex_99',
            credit: null,
            license: 'CC-BY-SA-4.0',
          },
        }),
      ]),
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Try on “Knight 1”' }));
    const bar = screen.getByRole('region', { name: 'Trying on' });
    expect(within(bar).getByText('Based on “Old knight”')).toBeVisible();
    expect(within(bar).getByText('By Alex_99')).toBeVisible();
    fireEvent.click(within(bar).getByRole('button', { name: 'More actions' }));
    expect(screen.getByRole('menuitem', { name: 'Edit' })).toBeVisible();
  });

  it('keeps an entry under its title', async () => {
    const calls = await setup({ skins_catalog: catalogPage([entry(1)]) });
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Try on “Knight 1”' }));
    fireEvent.click(screen.getByRole('button', { name: 'To wardrobe' }));
    await waitFor(() => {
      expect(changes(calls)).toEqual([
        { action: 'catalogKeep', id: entry(1).id, name: 'Knight 1' },
      ]);
    });
  });

  it('asks again for a search, a kind and a style, and for more', async () => {
    const calls = await setup({
      skins_catalog: (args: Record<string, unknown>) => {
        const query = args.query as { page: number };
        return catalogPage([entry(query.page + 1)], query.page === 0);
      },
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    await screen.findByRole('button', { name: 'Try on “Knight 1”' });
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    await screen.findByRole('button', { name: 'Try on “Knight 2”' });
    expect(screen.getByRole('button', { name: 'Try on “Knight 1”' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Mobs' }));
    fireEvent.click(screen.getByRole('radio', { name: 'Capes' }));
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search the catalog' }), {
      target: { value: '  кот  ' },
    });
    await waitFor(() => {
      expect(named(calls, 'skins_catalog').at(-1)?.args.query).toEqual({
        kind: 'cape',
        category: 'mobs',
        query: 'кот',
        page: 0,
        lang: 'en',
      });
    });
    expect(named(calls, 'skins_catalog')[1]?.args.query).toMatchObject({ page: 1 });
  });

  it('leaves out entries that do not read as the core’s, and says a problem', async () => {
    await setup({
      skins_catalog: {
        entries: [entry(1), { ...entry(2), id: '../x' }, { ...entry(3), kind: 'cape' }],
        total: 3,
        more: false,
      },
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    await screen.findByRole('button', { name: 'Try on “Knight 1”' });
    expect(screen.queryByRole('button', { name: 'Try on “Knight 2”' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Try on “Knight 3”' })).toBeNull();
  });

  it('offers to ask again when the catalog cannot be reached', async () => {
    let fail = true;
    await setup({
      skins_catalog: () => (fail ? 'network' : catalogPage([entry(1)])),
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    fail = false;
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    await screen.findByRole('button', { name: 'Try on “Knight 1”' });
  });

  it('reports what is tried on, for someone else’s rights or a picture', async () => {
    const calls = await setup({
      skins_catalog: catalogPage([entry(1), entry(2, { author: 'Steve_2', credit: null })]),
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Try on “Knight 1”' }));
    const bar = screen.getByRole('region', { name: 'Trying on' });
    fireEvent.click(within(bar).getByRole('button', { name: 'More actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Report' }));
    const reasons = within(bar).getByRole('group', { name: 'What’s wrong?' });
    fireEvent.click(within(reasons).getByRole('button', { name: 'Not their work' }));
    await waitFor(() => {
      expect(named(calls, 'skins_catalog_report').map((c) => c.args)).toEqual([
        { id: entry(1).id, reason: 'rights' },
      ]);
    });
    // Shown in the closet, and said by the status region.
    expect(await screen.findAllByText('Thanks. The moderators will take a look.')).toHaveLength(2);
    // The account's own entry has nothing to report.
    fireEvent.click(screen.getByRole('button', { name: 'Try on “Knight 2”' }));
    fireEvent.click(
      within(screen.getByRole('region', { name: 'Trying on' })).getByRole('button', {
        name: 'More actions',
      }),
    );
    expect(screen.queryByRole('menuitem', { name: 'Report' })).toBeNull();
  });

  it('says a refused report in the catalog’s words', async () => {
    await setup({
      skins_catalog: catalogPage([entry(1)]),
      skins_catalog_report: 'rate_limited',
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Try on “Knight 1”' }));
    fireEvent.click(screen.getByRole('button', { name: 'More actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Report' }));
    fireEvent.click(screen.getByRole('button', { name: 'Inappropriate picture' }));
    expect(await screen.findByText('Too many reports. Please try again later.')).toBeVisible();
  });
});

/** A send as the core hands one (skins::SentEntry). */
function sent(n: number, overrides: Partial<SentEntry> = {}): SentEntry {
  return {
    id: n.toString(16).padStart(12, 'b'),
    kind: 'skin',
    title: `Sent ${String(n)}`,
    category: 'simple',
    byNick: true,
    license: 'CC-BY-SA-4.0',
    state: 'waiting',
    created: 1_700_000_000 + n,
    skin: texture(300 + n),
    cape: null,
    ...overrides,
  };
}

describe('sending to the catalog', () => {
  it('says a remix names both authors, and asks for the remix licence', async () => {
    await setup({
      skins_wardrobe: closet({
        items: [
          item(1, {
            basedOn: {
              id: 'cccccccccc01',
              title: 'Old knight',
              author: null,
              credit: null,
              license: null,
            },
          }),
        ],
      }),
      skins_catalog_mine: [],
    });
    menu('Skin 1', 'Send to the catalog');
    const dialog = await screen.findByRole('dialog', { name: 'Send to the catalog' });
    expect(within(dialog).getByText(/This is a remix of “Old knight”/)).toBeVisible();
    expect(within(dialog).getByRole('checkbox', { name: /This is my remix/ })).toBeVisible();
  });

  it('leaves out an item whose remix base does not read as the core’s', async () => {
    await setup({
      skins_wardrobe: closet({
        items: [
          item(1, {
            basedOn: { id: '../x', title: 'Old knight', author: null, credit: null, license: null },
          }),
          item(2, {
            basedOn: {
              id: 'cccccccccc01',
              title: 'a\u202Eb',
              author: null,
              credit: null,
              license: null,
            },
          }),
          item(3),
        ],
      }),
      skins_catalog_mine: [],
    });
    expect(await screen.findByText('Skin 3')).toBeVisible();
    expect(screen.queryByText('Skin 1')).toBeNull();
    expect(screen.queryByText('Skin 2')).toBeNull();
    menu('Skin 3', 'Send to the catalog');
    const dialog = await screen.findByRole('dialog', { name: 'Send to the catalog' });
    expect(within(dialog).queryByText(/remix/)).toBeNull();
  });

  it('sends a skin only once the licence is ticked, with the name and style chosen', async () => {
    const calls = await setup({
      skins_wardrobe: closet({ items: [item(1)] }),
      skins_catalog_mine: [sent(1)],
    });
    menu('Skin 1', 'Send to the catalog');
    const dialog = await screen.findByRole('dialog', { name: 'Send to the catalog' });
    const name = within(dialog).getByRole('textbox', { name: 'Name in the catalog' });
    expect(name).toHaveValue('Skin 1');
    const send = within(dialog).getByRole('button', { name: 'Send' });
    expect(send).toBeDisabled();
    fireEvent.change(name, { target: { value: '  Red knight  ' } });
    fireEvent.change(within(dialog).getByRole('combobox', { name: 'Style' }), {
      target: { value: 'warriors' },
    });
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Sign it with my nick' }));
    fireEvent.click(within(dialog).getByRole('checkbox', { name: /CC BY-SA 4\.0 licence/ }));
    expect(send).toBeEnabled();
    fireEvent.click(send);
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(named(calls, 'skins_catalog_mine').map((c) => c.args.change)).toEqual([
      {
        action: 'send',
        from: 'item',
        id: id(1),
        title: 'Red knight',
        category: 'warriors',
        byNick: false,
        license: 'CC-BY-SA-4.0',
      },
    ]);
    expect(status()).toHaveTextContent(
      'Sent to the moderators. You can check on it in the catalog under “My submissions”.',
    );
  });

  it('sends a set of a skin and a cape, and not one of a skin alone', async () => {
    await setup({ skins_wardrobe: closet({ sets: [set(1), set(2, { cape: null })] }) });
    fireEvent.click(screen.getByRole('button', { name: /^Sets/ }));
    fireEvent.click(within(card('Set 2')).getByRole('button', { name: 'Actions: Set 2' }));
    expect(screen.queryByRole('menuitem', { name: 'Send to the catalog' })).toBeNull();
    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });
    menu('Set 1', 'Send to the catalog');
    expect(await screen.findByRole('dialog', { name: 'Send to the catalog' })).toBeVisible();
  });

  it('keeps the dialog open and says why a send was refused', async () => {
    await setup({
      skins_wardrobe: closet({ items: [item(1)] }),
      skins_catalog_mine: 'not_own',
    });
    menu('Skin 1', 'Send to the catalog');
    const dialog = await screen.findByRole('dialog', { name: 'Send to the catalog' });
    fireEvent.click(within(dialog).getByRole('checkbox', { name: /CC BY-SA 4\.0 licence/ }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Send' }));
    expect(
      await within(dialog).findByText(
        /Another author has already added this picture to the catalog/,
      ),
    ).toBeVisible();
  });

  it('lists what was sent, waiting first, and takes one back', async () => {
    const calls = await setup({
      skins_catalog: catalogPage([]),
      skins_catalog_mine: (args: Record<string, unknown>) =>
        args.change === null
          ? [sent(1, { state: 'refused' }), sent(2), { ...sent(3), id: '../x' }]
          : [sent(1, { state: 'refused' }), sent(2, { state: 'removed' })],
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Catalog' }));
    fireEvent.click(await screen.findByRole('button', { name: 'My submissions' }));
    const mine = await screen.findByRole('region', { name: 'What I’ve sent to the catalog' });
    await within(mine).findByText('Sent 2');
    const titles = within(mine)
      .getAllByText(/^Sent \d$/)
      .map((e) => e.textContent);
    expect(titles).toEqual(['Sent 2', 'Sent 1']);
    expect(within(mine).getByText('Under review')).toBeVisible();
    expect(within(mine).getByText('Rejected')).toBeVisible();
    expect(
      within(mine).queryByRole('button', { name: 'Take Sent 1 back from the catalog' }),
    ).toBeNull();
    fireEvent.click(
      within(mine).getByRole('button', { name: 'Take Sent 2 back from the catalog' }),
    );
    expect(await within(mine).findByText('Taken back from the catalog.')).toBeVisible();
    expect(named(calls, 'skins_catalog_mine').at(-1)?.args.change).toEqual({
      action: 'withdraw',
      id: sent(2).id,
    });
    fireEvent.click(within(mine).getByRole('button', { name: 'Whole catalog' }));
    expect(await screen.findByRole('searchbox', { name: 'Search the catalog' })).toBeVisible();
  });
});

describe('every word of the skins', () => {
  const names = strings.accounts.skins;

  it('names every cosmetic', async () => {
    const h = (n: number) => String(n).repeat(64).slice(0, 64);
    const ids = Object.keys(names.decor.items);
    const slots = ['head', 'face', 'neck', 'waist', 'back', 'tail'];
    const { container } = render(
      <DecorPicker
        catalog={{
          items: ids.map((item, i) => ({
            id: item,
            slot: slots[i % slots.length] as 'head',
            unlock: (['free', 'reward', 'special'] as const)[i % 3] ?? 'free',
            autoColour: true,
            preview: h(1),
            slim: null,
            model: h(2),
            texture: { hash: h(3), width: 16, height: 16, frames: 1, frameMs: [] },
            slots: null,
          })) as unknown as DecorCatalog['items'],
          trophyItems: [],
          trophyForms: [] as never,
        }}
        tried={ids.slice(0, 1)}
        open={[]}
        onTry={() => undefined}
      />,
    );
    await act(async () => Promise.resolve());
    expect(screen.getAllByRole('listitem')).toHaveLength(ids.length);
    // A name of the catalog, never the ID with spaces.
    for (const name of Object.values(names.decor.items)) expect(container).toHaveTextContent(name);
  });

  it('names every part of a skin and of a cape', async () => {
    const parts = names.create.partNames as Record<string, Record<string, string>>;
    const capes = names.create.capeNames as Record<string, Record<string, string>>;
    await openCreate({
      skins_create_choices: (args: Record<string, unknown>) =>
        Object.keys(parts[args.field as string] ?? {}).map((value) => ({ value, preview: PNG })),
      skins_create_cape_choices: (args: Record<string, unknown>) =>
        Object.keys(
          capes[String(args.field).startsWith('layer') ? 'shape' : (args.field as string)] ?? {
            none: '',
          },
        ).map((value) => ({ value, preview: PNG, recipe: args.recipe })),
    });
    const panel = screen.getByRole('tabpanel');
    fireEvent.click(within(panel).getByRole('button', { name: 'Random' }));
    await within(panel).findByRole('button', { name: 'Try on variant 4' });
    const first = () => within(panel).getAllByRole('button', { name: 'By parts' })[0];
    fireEvent.click(first() as HTMLElement);
    for (const [section, field] of [
      ['Head', 'headwear'],
      ['Face', 'mouth'],
      ['Clothes', 'bottom'],
      ['Things', 'wings'],
      ['Body', 'body'],
    ] as const) {
      fireEvent.click(within(panel).getByRole('radio', { name: section }));
      const last = Object.values(parts[field] ?? {}).at(-1) ?? '';
      expect((await within(panel).findAllByRole('button', { name: last }))[0]).toBeVisible();
    }
    fireEvent.click(within(panel).getByRole('button', { name: 'All variants' }));

    fireEvent.change(within(panel).getByRole('combobox', { name: 'What to make' }), {
      target: { value: 'cape' },
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Random' }));
    await waitFor(() => {
      expect(first()).toBeDefined();
      expect(within(panel).getByRole('button', { name: 'Try on variant 4' })).toBeVisible();
    });
    fireEvent.click(first() as HTMLElement);
    for (const [section, field] of [
      ['Cloth', 'background'],
      ['Emblem', 'emblem'],
      ['Finish', 'border'],
    ] as const) {
      fireEvent.click(within(panel).getByRole('radio', { name: section }));
      const last = Object.values(capes[field] ?? {}).at(-1) ?? '';
      expect((await within(panel).findAllByRole('button', { name: last }))[0]).toBeVisible();
    }
  });

  it('says every problem in its own words', async () => {
    let refusal: SkinsProblem = 'network';
    await setup({ skins_pick: () => refusal });
    for (const problem of SKINS_PROBLEMS) {
      refusal = problem;
      fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
      expect(await screen.findByText(names.problems[problem])).toBeVisible();
    }
  });

  it('says every change made to a file', async () => {
    const notes = [
      { kind: 'merged', from: 40, to: 32 },
      { kind: 'converted', format: 'jpeg' },
      { kind: 'cropped', from: '70×70', to: '64×64' },
      { kind: 'scaled', from: '100×100', to: '128×128' },
      { kind: 'capeCanvas', from: '46×22', to: '64×32' },
      { kind: 'leftover', from: '64×200', to: '64×192' },
      { kind: 'holes', count: 12 },
      { kind: 'solidLayer' },
      { kind: 'glowLost' },
      { kind: 'compressed' },
    ];
    await setup({ skins_pick: picked({ source: 'apng', notes: notes as never }) });
    fireEvent.click(screen.getByRole('button', { name: /^Upload a skin/ }));
    const form = await screen.findByRole('form', { name: 'New skin' });
    for (const text of [names.notes.solidLayer, names.notes.compressed])
      expect(within(form).getByText(text)).toBeVisible();
    expect(form).toHaveTextContent('12 empty pixels');
  });
});
