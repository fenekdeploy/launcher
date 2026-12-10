// Mod achievement rewards: cosmetics unlocked by mod advancements or whole mod
// tabs, shown on the Mods tab of Achievements even before those mods are installed so
// players can browse and try them on.
import type {
  AchievementsView,
  AdvancementItem,
  AdvancementTab,
  DecorItem,
} from '../../lib/contracts';
import type { Rewards } from './rewards';

/** Known display names for mod namespaces that award cosmetics; any mod added later on
 * the server falls back to its installed tab title or a readable title from its id. */
const MOD_NAMES: Readonly<Record<string, string>> = {
  alexsmobs: 'Alex’s Mobs',
  aquamirae: 'Aquamirae',
  beautify: 'Beautify!',
  betterdungeons: 'YUNG’s Better Dungeons',
  betternether: 'BetterNether',
  biomesoplenty: 'Biomes O’ Plenty',
  biomeswevegone: 'Oh The Biomes We’ve Gone',
  create: 'Create',
  deeperdarker: 'Deeper and Darker',
  dungeons_arise: 'When Dungeons Arise',
  exposure: 'Exposure',
  friendsandfoes: 'Friends&Foes',
  incendium: 'Incendium',
  mes: 'Moog’s End Structures',
  natures_spirit: 'Nature’s Spirit',
  nova_structures: 'Nova Structures',
  quark: 'Quark',
  repurposed_structures: 'Repurposed Structures',
  supplementaries: 'Supplementaries',
  touhou_little_maid: 'Touhou Little Maid',
  travelersbackpack: 'Traveler’s Backpack',
};

export interface ModRewardEntry {
  /** Full achievement key in the skins catalog (e.g. `tab:create:root` or `quark:...`). */
  achievement: string;
  /** Mod namespace (`create`, `betternether`, ...). */
  namespace: string;
  /** Human-readable mod name. */
  modName: string;
  /** True when unlocking requires every advancement in the mod's tab (`tab:...`). */
  wholeTab: boolean;
  /** The mod's installed advancement tab, if present on this computer. */
  tab: AdvancementTab | null;
  /** The matching installed advancement, if a single advancement unlocks the cosmetic. */
  advancement: AdvancementItem | null;
  /** The cosmetic unlocked by this mod achievement. */
  reward: DecorItem;
  /** True once unlocked (either recorded locally or already open on the account). */
  earned: boolean;
}

function readableNamespace(namespace: string): string {
  return namespace
    .split(/[_-]+/)
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(' ');
}

/** Extracts every mod-advancement reward from the skins catalog, paired with local
 * progress when the mod is installed, sorted with unlocked and installed mods first. */
export function modRewardEntries(
  rewards: Rewards,
  view: AchievementsView,
  openIds: readonly string[] = [],
): ModRewardEntry[] {
  const openSet = new Set(openIds);
  const modTabs = view.collection.mods.tabs;
  const allAdvancements = new Map<string, AdvancementItem>();
  for (const tab of [...modTabs, ...view.collection.game.tabs]) {
    for (const item of tab.items) allAdvancements.set(item.id, item);
  }

  const out: ModRewardEntry[] = [];
  for (const [achievement, items] of rewards.entries()) {
    const reward = items[0];
    if (reward === undefined) continue;
    const wholeTab = achievement.startsWith('tab:');
    const target = wholeTab ? achievement.slice(4) : achievement;
    const colon = target.indexOf(':');
    if (colon <= 0) continue;
    const namespace = target.slice(0, colon);
    if (namespace === 'minecraft') continue;

    const tab = wholeTab
      ? (modTabs.find((t) => t.id === target) ?? null)
      : (modTabs.find((t) => t.id.startsWith(`${namespace}:`)) ?? null);
    const advancement = wholeTab ? null : (allAdvancements.get(target) ?? null);
    const earned =
      openSet.has(reward.id) ||
      (wholeTab
        ? tab !== null && tab.total > 0 && tab.done === tab.total
        : advancement?.done === true || view.places[target] !== undefined);
    const modName = MOD_NAMES[namespace] ?? tab?.title ?? readableNamespace(namespace);

    out.push({
      achievement,
      namespace,
      modName,
      wholeTab,
      tab,
      advancement,
      reward,
      earned,
    });
  }

  return out.sort((a, b) => {
    const earnedDiff = Number(b.earned) - Number(a.earned);
    if (earnedDiff !== 0) return earnedDiff;
    const installedDiff =
      Number(b.tab !== null || b.advancement !== null) -
      Number(a.tab !== null || a.advancement !== null);
    if (installedDiff !== 0) return installedDiff;
    return a.modName.localeCompare(b.modName);
  });
}
