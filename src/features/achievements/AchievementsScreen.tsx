// The achievements screen, opened from the profile's strip in Accounts:
// what is new above three tabs, the launcher's own achievements, the game's
// advancements and the mods', each ever taken in any version and world.
import { type ReactNode, useContext, useEffect, useId, useMemo, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { FailedCard, RetryButton } from '../../components/LoadFailed';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import { Screen } from '../../components/Screen';
import { Segmented } from '../../components/Segmented';
import { Switch } from '../../components/Switch';
import { Tag } from '../../components/Tag';
import { TabPanel, Tabs } from '../../components/Tabs';
import type {
  AchievementItem,
  AchievementsView,
  AdvancementItem,
  AdvancementTab,
  DecorCatalog,
  DecorItem,
  Trophy,
} from '../../lib/contracts';
import { emailNotConfirmed, ipc, saidAs } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { onPhone } from '../../lib/phone';
import { useMedia, useSideways } from '../../lib/phoneScreen';
import { ConfirmEmail } from '../accounts/ConfirmEmail';
import { AdvancementCard, Picture } from '../instances/WorldAdvancements';
import { useFriends } from '../friends/useFriends';
import { type Stage3D, type StageFocus, focusForSlot, focusForTrophy } from '../skins/stage3d';
import { useDecorCatalog } from '../skins/decorData';
import { closeAchievements } from './achievements';
import { drawsOwn } from './icons';
import { MAX_BADGES } from './NickBadges';
import { learnSent } from './sent';
import { Badge, Card, CardReward, CardTrophy, Progress } from './parts';
import { NO_LOOKS, toggleTrophy } from './trophies';
import { RewardStage } from './RewardMoment';
import { type ModRewardEntry, modRewardEntries } from './modRewards';
import {
  RewardsContext,
  TrophyLooksContext,
  rewardName,
  slotName,
  useDecorMine,
  useDecorPreview,
  useTrophyPicture,
  useReward,
  useRewards,
  wearRewards,
} from './rewards';
import { day, groupName, words } from './words';
import styles from './Achievements.module.css';

const t = strings.achievements;
const r = strings.achievements.rewards;

type Show = 'all' | 'done' | 'left';
type Which = 'launcher' | 'game' | 'mods';
type PreviewMode = 'close' | 'full' | 'item';

/** Cards a game's or a mod's tab shows before "N more". */
const FIRST = 6;
/** Pictures of the folded ones on "N more". */
const PEEK = 3;
/** Achievements "Almost there" names. */
const ALMOST = 3;
/** No icons yet: the screen is still coming. */
const NO_ITEMS: readonly DecorItem[] = [];
const NO_TROPHIES: readonly Trophy[] = [];

function shown(done: boolean, show: Show): boolean {
  return show === 'all' || (show === 'done') === done;
}

/** The launcher's achievements that have texts, by group. */
function launcherGroups(view: AchievementsView) {
  return view.groups
    .map((g) => ({ ...g, items: g.items.filter((i) => words(i) !== null) }))
    .filter((g) => g.items.length > 0 && groupName(g.id) !== null);
}

function Head({
  done,
  total,
  show,
  onShow,
}: {
  done: number;
  total: number;
  show: Show;
  onShow: (show: Show) => void;
}) {
  return (
    <div className={styles.listHead}>
      <div className={styles.total}>
        <ProgressBar
          value={done}
          max={Math.max(total, 1)}
          label={t.bar}
          className={styles.totalBar}
        />
        <span className={styles.totalCount}>{t.count({ done, total })}</span>
      </div>
      <Segmented<Show>
        label={t.show}
        value={show}
        onChange={onShow}
        options={[
          { value: 'all', label: t.showAll },
          { value: 'done', label: t.showDone },
          { value: 'left', label: t.showLeft },
        ]}
      />
    </div>
  );
}

/** One cosmetic to earn: its picture with the achievement's badge, and how far along. */
function ShowcaseTile({
  item,
  reward,
  onOpen,
}: {
  item: AchievementItem;
  reward: DecorItem;
  onOpen: () => void;
}) {
  const src = useDecorPreview(reward);
  const earned = item.earnedAt !== null;
  const text = words(item);
  return (
    <li>
      <button
        type="button"
        className={[styles.tile, !earned && styles.tileLocked].filter(Boolean).join(' ')}
        onClick={onOpen}
      >
        <span className={styles.tilePic}>
          {src !== null && <img src={src} alt="" width={88} height={88} />}
          <span className={styles.tileBadge}>
            <Badge item={item} size={36} />
          </span>
        </span>
        <strong className={styles.tileName}>{rewardName(reward)}</strong>
        {earned ? (
          <span className={styles.tileOpen}>
            <Icon name="check" size={14} /> {r.unlocked}
          </span>
        ) : item.progress !== null ? (
          <span className={styles.tileProgress}>
            <Progress item={item} label={text?.name ?? ''} />
          </span>
        ) : (
          <span className={styles.tileHow}>{text?.name}</span>
        )}
      </button>
    </li>
  );
}

/** Every cosmetic the launcher's achievements bring, the opened ones first. */
function Showcase({
  items,
  onOpen,
}: {
  items: AchievementItem[];
  onOpen: (item: AchievementItem) => void;
}) {
  const rewards = useContext(RewardsContext);
  const withReward = items
    .filter((i) => rewards.has(i.id) && words(i) !== null)
    .sort((a, b) => Number(b.earnedAt !== null) - Number(a.earnedAt !== null));
  if (withReward.length === 0) return null;
  const open = withReward.filter((i) => i.earnedAt !== null).length;
  return (
    <section className={styles.group}>
      <h3 className={styles.groupTitle}>
        {r.title}
        <span className={styles.groupCount}>{r.count({ open, all: withReward.length })}</span>
      </h3>
      <ul className={styles.showcase}>
        {withReward.map((i) => (
          <ShowcaseTile
            key={i.id}
            item={i}
            reward={rewards.get(i.id)?.[0] as DecorItem}
            onOpen={() => {
              onOpen(i);
            }}
          />
        ))}
      </ul>
    </section>
  );
}

function LauncherTab({
  view,
  onOpen,
}: {
  view: AchievementsView;
  onOpen: (item: AchievementItem) => void;
}) {
  const [show, setShow] = useState<Show>('all');
  const groups = launcherGroups(view);
  const all = groups.flatMap((g) => g.items);
  const done = all.filter((i) => i.earnedAt !== null).length;
  const almost = all
    .filter((i) => i.earnedAt === null && i.progress !== null && i.progress[0] > 0)
    .sort((x, y) => {
      const ratio = (i: AchievementItem) => (i.progress ? i.progress[0] / i.progress[1] : 0);
      return ratio(y) - ratio(x);
    })
    .slice(0, ALMOST);
  return (
    <div className={styles.list}>
      {show === 'all' && <Showcase items={all} onOpen={onOpen} />}
      <Head done={done} total={all.length} show={show} onShow={setShow} />
      {show !== 'done' && almost.length > 0 && (
        <section className={styles.group}>
          <h3 className={styles.groupTitle}>{t.almost}</h3>
          <ul className={styles.grid}>
            {almost.map((item) => (
              <Card
                key={item.id}
                item={item}
                onOpen={() => {
                  onOpen(item);
                }}
              />
            ))}
          </ul>
        </section>
      )}
      {groups.map((g) => {
        const items = g.items.filter((i) => shown(i.earnedAt !== null, show));
        if (items.length === 0) return null;
        return (
          <section key={g.id} className={styles.group}>
            <h3 className={styles.groupTitle}>
              {groupName(g.id)}
              <span className={styles.groupCount}>
                {g.items.filter((i) => i.earnedAt !== null).length} / {g.items.length}
              </span>
            </h3>
            <ul className={styles.grid}>
              {items.map((item) => (
                <Card
                  key={item.id}
                  item={item}
                  onOpen={() => {
                    onOpen(item);
                  }}
                />
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

/** The rest of a folded list: a row as wide as the list, with the first pictures in it. */
function More({
  count,
  onOpen,
  children,
}: {
  count: number;
  onOpen: () => void;
  children: ReactNode;
}) {
  return (
    <button type="button" className={styles.more} onClick={onOpen}>
      <span className={styles.morePictures}>{children}</span>
      {t.more({ count })}
      <Icon name="chev" size={18} />
    </button>
  );
}

function placeOf(view: AchievementsView, item: AdvancementItem): string | undefined {
  const place = item.done ? view.places[item.id] : undefined;
  if (place === undefined) return undefined;
  return t.place({ world: place.world, instance: place.instance, date: day(place.at) });
}

function AdvancementGroup({
  tab,
  view,
  show,
  onOpenAdvancement,
  onOpenWholeTab,
}: {
  tab: AdvancementTab;
  view: AchievementsView;
  show: Show;
  onOpenAdvancement: (item: AdvancementItem, tab: AdvancementTab) => void;
  onOpenWholeTab: (tab: AdvancementTab, reward: DecorItem) => void;
}) {
  const [open, setOpen] = useState(false);
  const rewards = useContext(RewardsContext);
  const items = tab.items.filter((i) => shown(i.done, show));
  if (items.length === 0) return null;
  const whole = rewards.get(`tab:${tab.id}`)?.[0];
  const visible = open ? items : items.slice(0, FIRST);
  return (
    <section className={styles.group}>
      <h3 className={styles.groupTitle}>
        <Picture icon={tab.icon} icons={view.collection.icons} small />
        <span dir="auto">{tab.title}</span>
        <span className={styles.groupCount}>
          {tab.done} / {tab.total}
        </span>
        {whole !== undefined && (
          <button
            type="button"
            className={styles.wholeTab}
            onClick={() => {
              onOpenWholeTab(tab, whole);
            }}
          >
            {t.rewards.wholeTab}
            <CardReward item={whole} earned={tab.done === tab.total} />
          </button>
        )}
      </h3>
      <ul className={styles.grid}>
        {visible.map((item) => (
          <li key={item.id}>
            <AdvancementCard
              item={item}
              icons={view.collection.icons}
              place={placeOf(view, item)}
              reward={<AdvancementReward item={item} />}
              onOpen={
                item.title === null
                  ? undefined
                  : () => {
                      onOpenAdvancement(item, tab);
                    }
              }
            />
          </li>
        ))}
      </ul>
      {items.length > visible.length && (
        <More
          count={items.length - visible.length}
          onOpen={() => {
            setOpen(true);
          }}
        >
          {items.slice(FIRST, FIRST + PEEK).map((item) => (
            <Picture
              key={item.id}
              icon={item.icon}
              icons={view.collection.icons}
              secret={item.title === null}
              muted={!item.done}
            />
          ))}
        </More>
      )}
    </section>
  );
}

/** What an advancement gives: its own cosmetic, else a trophy of its item. */
function AdvancementReward({ item }: { item: AdvancementItem }) {
  const cosmetic = useReward(item.id);
  if (cosmetic !== undefined) return <CardReward item={cosmetic} earned={item.done} />;
  if (item.icon === null) return null;
  return <CardTrophy item={item.icon} earned={item.done} />;
}

function ModRewardTile({ entry, onOpen }: { entry: ModRewardEntry; onOpen: () => void }) {
  const src = useDecorPreview(entry.reward);
  const how = entry.wholeTab
    ? r.modAll({ mod: entry.modName })
    : entry.advancement?.title
      ? `${entry.modName} · ${entry.advancement.title}`
      : r.modOne({ mod: entry.modName });
  return (
    <li>
      <button
        type="button"
        className={[styles.tile, !entry.earned && styles.tileLocked].filter(Boolean).join(' ')}
        onClick={onOpen}
      >
        <span className={styles.tilePic}>
          {src !== null && <img src={src} alt="" width={88} height={88} />}
        </span>
        <strong className={styles.tileName}>{rewardName(entry.reward)}</strong>
        {entry.earned ? (
          <span className={styles.tileOpen}>
            <Icon name="check" size={14} /> {r.unlocked}
          </span>
        ) : entry.wholeTab && entry.tab !== null && entry.tab.total > 0 ? (
          <span className={styles.tileProgress}>
            <span className={styles.progress}>
              <ProgressBar
                value={entry.tab.done}
                max={entry.tab.total}
                label={entry.modName}
                className={styles.progressBar}
              />
              <span className={styles.num}>
                {entry.tab.done} / {entry.tab.total}
              </span>
            </span>
          </span>
        ) : (
          <span className={styles.tileHow} dir="auto">
            {how}
          </span>
        )}
      </button>
    </li>
  );
}

/** Every mod cosmetic reward from the skins catalog, shown even before those mods are installed. */
function ModRewardsShowcase({
  entries,
  onOpen,
}: {
  entries: readonly ModRewardEntry[];
  onOpen: (entry: ModRewardEntry) => void;
}) {
  if (entries.length === 0) return null;
  const open = entries.filter((e) => e.earned).length;
  return (
    <section className={styles.group}>
      <h3 className={styles.groupTitle}>
        {r.title}
        <span className={styles.groupCount}>{r.count({ open, all: entries.length })}</span>
      </h3>
      <ul className={styles.showcase}>
        {entries.map((entry) => (
          <ModRewardTile
            key={entry.achievement}
            entry={entry}
            onOpen={() => {
              onOpen(entry);
            }}
          />
        ))}
      </ul>
    </section>
  );
}

function AdvancementsTab({
  view,
  which,
  modRewards,
  onOpenModReward,
  onOpenAdvancement,
  onOpenWholeTab,
}: {
  view: AchievementsView;
  which: 'game' | 'mods';
  modRewards?: readonly ModRewardEntry[];
  onOpenModReward?: (entry: ModRewardEntry) => void;
  onOpenAdvancement: (item: AdvancementItem, tab: AdvancementTab) => void;
  onOpenWholeTab: (tab: AdvancementTab, reward: DecorItem) => void;
}) {
  const [show, setShow] = useState<Show>('all');
  const side = view.collection[which];
  const hasShowcase = which === 'mods' && (modRewards?.length ?? 0) > 0;
  if (side.tabs.length === 0 && !hasShowcase) {
    return <p className={styles.muted}>{which === 'game' ? t.noneGame : t.noneMods}</p>;
  }
  return (
    <div className={styles.list}>
      {hasShowcase && modRewards !== undefined && onOpenModReward !== undefined && (
        <ModRewardsShowcase entries={modRewards} onOpen={onOpenModReward} />
      )}
      {side.tabs.length === 0 ? (
        <p className={styles.muted}>{t.noneMods}</p>
      ) : (
        <>
          <Head done={side.done} total={side.total} show={show} onShow={setShow} />
          {side.tabs.map((tab) => (
            <AdvancementGroup
              key={tab.id}
              tab={tab}
              view={view}
              show={show}
              onOpenAdvancement={onOpenAdvancement}
              onOpenWholeTab={onOpenWholeTab}
            />
          ))}
        </>
      )}
    </div>
  );
}

/** What was earned or taken since the player last looked, from all three tabs. */
function Fresh({
  view,
  since,
  onOpen,
  onOpenAdvancement,
}: {
  view: AchievementsView;
  since: number;
  onOpen: (item: AchievementItem) => void;
  onOpenAdvancement: (item: AdvancementItem, tab: AdvancementTab) => void;
}) {
  const launcher = launcherGroups(view)
    .flatMap((g) => g.items)
    .filter((i) => i.earnedAt !== null && i.earnedAt > since);
  const taken = [...view.collection.game.tabs, ...view.collection.mods.tabs].flatMap((tab) =>
    tab.items
      .filter((i) => i.done && (view.places[i.id]?.at ?? 0) > since)
      .map((item) => ({ item, tab })),
  );
  // One row; the rest on demand, so the tabs stay in sight.
  const narrow = useMedia('(max-width: 1130px)');
  const [open, setOpen] = useState(false);
  const count = launcher.length + taken.length;
  if (count === 0) return null;
  const row = open ? count : narrow ? 2 : 3;
  return (
    <section className={styles.group}>
      <h3 className={styles.groupTitle}>
        {t.fresh}
        <span className={styles.groupCount}>{count}</span>
      </h3>
      <ul className={styles.grid}>
        {launcher.slice(0, row).map((item) => (
          <Card
            key={item.id}
            item={item}
            onOpen={() => {
              onOpen(item);
            }}
          />
        ))}
        {taken.slice(0, Math.max(0, row - launcher.length)).map(({ item, tab }) => (
          <li key={item.id} className={styles.besideBadges}>
            <AdvancementCard
              item={item}
              icons={view.collection.icons}
              place={placeOf(view, item)}
              reward={<AdvancementReward item={item} />}
              onOpen={
                item.title === null
                  ? undefined
                  : () => {
                      onOpenAdvancement(item, tab);
                    }
              }
            />
          </li>
        ))}
      </ul>
      {count > row && (
        <More
          count={count - row}
          onOpen={() => {
            setOpen(true);
          }}
        >
          {launcher.slice(row, row + PEEK).map((item) => (
            <Badge key={item.id} item={item} size={32} />
          ))}
          {taken
            .slice(Math.max(0, row - launcher.length), Math.max(0, row + PEEK - launcher.length))
            .map(({ item }) => (
              <Picture key={item.id} icon={item.icon} icons={view.collection.icons} />
            ))}
        </More>
      )}
    </section>
  );
}

/** Whether friends see this achievement by the account's nick, three at most; only with a
 * Fenek account. */
function ShowByNick({ id }: { id: string }) {
  const friends = useFriends();
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  /** The friends service refused: the account's email is not confirmed yet. */
  const [refusedEmail, setRefusedEmail] = useState(false);
  if (friends?.signedIn !== true) return null;
  if (refusedEmail || friends.problem === 'email_not_confirmed') {
    return (
      <ConfirmEmail
        text={t.byNickEmail}
        onConfirmed={() => {
          setRefusedEmail(false);
        }}
      />
    );
  }
  const shown = friends.badges ?? [];
  const on = shown.includes(id);
  const full = !on && shown.length >= MAX_BADGES;
  return (
    <>
      <Switch
        className={styles.showNick}
        label={t.byNick}
        hint={full ? t.byNickFull : t.byNickHint}
        checked={on}
        disabled={full}
        pending={pending}
        onChange={(next) => {
          setPending(true);
          setFailed(false);
          ipc
            .achievementsShow(next ? [...shown, id] : shown.filter((b) => b !== id))
            .catch((e: unknown) => {
              if (emailNotConfirmed(e)) setRefusedEmail(true);
              else {
                saidAs(t.byNickFailed, e);
                setFailed(true);
              }
            })
            .finally(() => {
              setPending(false);
            });
        }}
      />
      {failed && <Notice tone="danger">{t.byNickFailed}</Notice>}
    </>
  );
}

function expandedStageSize(phone: boolean): { width: number; height: number } {
  const vw = typeof window === 'undefined' ? 900 : window.innerWidth;
  const vh = typeof window === 'undefined' ? 700 : window.innerHeight;
  if (phone) {
    return {
      width: Math.max(260, vw - 32),
      height: Math.max(260, vh - 210),
    };
  }
  return {
    width: Math.min(720, Math.max(360, vw - 112)),
    height: Math.min(500, Math.max(300, vh - 240)),
  };
}

/** Interactive 3D try-on stage: auto-focused close-up, full skin, item-only solo view,
 * +/- zoom buttons, and an expanded lightbox dialog. */
function PreviewStage({
  title,
  catalog,
  items,
  trophies = NO_TROPHIES,
  soloTrophies,
  focus,
  earned,
  waving,
}: {
  title: string;
  catalog: DecorCatalog | null;
  items: readonly DecorItem[];
  trophies?: readonly Trophy[];
  /** Single trophy shown in "Item only" mode when multiple trophies are worn. */
  soloTrophies?: readonly Trophy[];
  focus: StageFocus;
  earned: boolean;
  waving: boolean;
}) {
  const phone = onPhone();
  const sideways = useSideways();
  const [mode, setMode] = useState<PreviewMode>('close');
  const [expanded, setExpanded] = useState(false);
  const [size, setSize] = useState(() => expandedStageSize(phone));
  const stageRef = useRef<Stage3D | null>(null);
  const expandedRef = useRef<Stage3D | null>(null);
  useEffect(() => {
    if (!expanded) return;
    const update = () => {
      setSize(expandedStageSize(phone));
    };
    update();
    window.addEventListener('resize', update);
    return () => {
      window.removeEventListener('resize', update);
    };
  }, [expanded, phone]);
  const stageFocus = mode === 'full' ? null : focus;
  const solo = mode === 'item';
  const activeTrophies = solo && soloTrophies !== undefined ? soloTrophies : trophies;
  const modeOptions = [
    { value: 'close' as const, label: r.viewClose },
    { value: 'full' as const, label: r.viewFull },
    { value: 'item' as const, label: r.viewItem },
  ];
  return (
    <>
      <div className={styles.rstage}>
        {!expanded && (
          <RewardStage
            catalog={catalog}
            items={items}
            trophies={activeTrophies}
            width={300}
            height={sideways ? 200 : phone ? 220 : 280}
            waving={waving}
            focus={stageFocus}
            solo={solo}
            onStage={(s) => {
              stageRef.current = s;
            }}
          />
        )}
        {!earned && (
          <span className={styles.rstageTag}>
            <Tag tone="neutral">{r.tryOn}</Tag>
          </span>
        )}
        <div className={styles.rstageTools}>
          <button
            type="button"
            className={styles.rstageBtn}
            aria-label={r.zoomIn}
            title={r.zoomIn}
            onClick={() => {
              stageRef.current?.zoomBy(0.78);
            }}
          >
            <Icon name="plus" size={16} />
          </button>
          <button
            type="button"
            className={styles.rstageBtn}
            aria-label={r.zoomOut}
            title={r.zoomOut}
            onClick={() => {
              stageRef.current?.zoomBy(1.28);
            }}
          >
            <Icon name="minus" size={16} />
          </button>
          <button
            type="button"
            className={styles.rstageBtn}
            aria-label={r.expand}
            title={r.expand}
            onClick={() => {
              setExpanded(true);
            }}
          >
            <Icon name="expand" size={15} />
          </button>
        </div>
      </div>
      <Segmented<PreviewMode>
        compact
        className={styles.viewSwitch}
        label={r.viewMode}
        value={mode}
        onChange={setMode}
        options={modeOptions}
      />
      {expanded && (
        <Dialog
          title={title}
          onClose={() => {
            setExpanded(false);
          }}
          full
          screen
        >
          <div className={styles.expanded}>
            <div className={styles.expandedStage}>
              <RewardStage
                catalog={catalog}
                items={items}
                trophies={activeTrophies}
                width={size.width}
                height={size.height}
                waving={waving}
                focus={stageFocus}
                solo={solo}
                onStage={(s) => {
                  expandedRef.current = s;
                }}
              />
              {!earned && (
                <span className={styles.rstageTag}>
                  <Tag tone="neutral">{r.tryOn}</Tag>
                </span>
              )}
              <div className={styles.rstageTools}>
                <button
                  type="button"
                  className={styles.rstageBtn}
                  aria-label={r.zoomIn}
                  title={r.zoomIn}
                  onClick={() => {
                    expandedRef.current?.zoomBy(0.78);
                  }}
                >
                  <Icon name="plus" size={16} />
                </button>
                <button
                  type="button"
                  className={styles.rstageBtn}
                  aria-label={r.zoomOut}
                  title={r.zoomOut}
                  onClick={() => {
                    expandedRef.current?.zoomBy(1.28);
                  }}
                >
                  <Icon name="minus" size={16} />
                </button>
              </div>
            </div>
            <Segmented<PreviewMode>
              compact
              className={[styles.viewSwitch, styles.expandedSwitch].join(' ')}
              label={r.viewMode}
              value={mode}
              onChange={setMode}
              options={modeOptions}
            />
            {!phone && <p className={styles.expandedHint}>{r.controlsHint}</p>}
          </div>
        </Dialog>
      )}
    </>
  );
}

/** Signed out: the way to the Fenek account, on Accounts under this screen. */
function SignInToWear({ asked }: { asked: boolean }) {
  if (!asked) return null;
  return (
    <Button variant="primary" onClick={closeAchievements}>
      {r.signInWear}
    </Button>
  );
}

/** The cosmetic an achievement brings, on the player's own figure: worn from here once
 * earned, tried on before. */
function RewardPanel({
  earned,
  reward,
  catalog,
}: {
  earned: boolean;
  reward: DecorItem;
  catalog: DecorCatalog | null;
}) {
  const src = useDecorPreview(reward);
  const [mine, setMine, asked] = useDecorMine();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const worn = mine?.worn.includes(reward.id) ?? false;
  const focus = useMemo(() => focusForSlot(reward.slot), [reward.slot]);
  const items = useMemo(() => [reward], [reward]);
  return (
    <div className={styles.rdetailReward}>
      <PreviewStage
        title={rewardName(reward)}
        catalog={catalog}
        items={items}
        focus={focus}
        earned={earned}
        waving={worn}
      />
      <div className={styles.rrow}>
        <span className={styles.rthumb}>
          {src !== null && <img src={src} alt="" width={36} height={36} />}
        </span>
        <span className={styles.rtext}>
          <span className={styles.rlabel}>{r.reward}</span>
          <strong>{rewardName(reward)}</strong>
        </span>
        <Tag tone="neutral">{slotName(reward)}</Tag>
      </div>
      {!earned ? (
        <p className={styles.rlocked}>
          <Icon name="key" size={14} /> {r.opensLater}
        </p>
      ) : mine === null || catalog === null ? (
        <SignInToWear asked={asked} />
      ) : (
        <Button
          variant={worn ? 'secondary' : 'primary'}
          disabled={busy}
          onClick={() => {
            if (worn || busy) return;
            setBusy(true);
            setFailed(false);
            wearRewards([reward], catalog)
              .then(setMine)
              .catch((e: unknown) => {
                saidAs(r.wearFailed, e);
                setFailed(true);
              })
              .finally(() => {
                setBusy(false);
              });
          }}
        >
          {worn ? (
            <>
              <Icon name="check" size={16} /> {r.worn}
            </>
          ) : (
            r.wear
          )}
        </Button>
      )}
      {failed && <Notice tone="danger">{r.wearFailed}</Notice>}
    </div>
  );
}

/** A simple achievement's or advancement's trophy in its card: the figure wearing it, and
 * putting it on where its shape sits. */
function TrophyPanel({
  of,
  earned,
  trophy,
  title,
}: {
  of: string;
  earned: boolean;
  trophy: string;
  title: string;
}) {
  const src = useTrophyPicture(trophy, useContext(TrophyLooksContext).icons);
  const [mine, setMine, asked] = useDecorMine();
  // The catalog says where a trophy goes: "Put on" waits for it (once it fails, the
  // default place is used).
  const loaded = useDecorCatalog();
  const catalog = loaded === 'failed' ? null : loaded;
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const entry = { of, item: trophy, name: null, held: earned };
  const worn = mine?.trophies.some((w) => w.of === of) ?? false;
  const shown = useMemo(
    () => (mine === null || !worn ? toggleTrophy([], entry, catalog) : mine.trophies),
    // `entry` follows `of` and `trophy`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [mine, worn, of, trophy, catalog],
  );
  const target = shown.find((w) => w.of === of) ?? shown[0];
  const focus = useMemo(() => focusForTrophy(target?.place ?? 'hip_right'), [target?.place]);
  const soloTrophies = useMemo(() => (target === undefined ? NO_TROPHIES : [target]), [target]);
  return (
    <div className={styles.rdetailReward}>
      <PreviewStage
        title={title || r.trophy}
        catalog={null}
        items={NO_ITEMS}
        trophies={shown}
        soloTrophies={soloTrophies}
        focus={focus}
        earned={earned}
        waving={worn}
      />
      <div className={styles.rrow}>
        <span className={styles.rthumb}>
          {src !== null && <img src={src} alt="" width={36} height={36} />}
        </span>
        <span className={styles.rtext}>
          <strong>{r.trophy}</strong>
        </span>
      </div>
      {!earned ? (
        <p className={styles.rlocked}>
          <Icon name="key" size={14} /> {r.opensLater}
        </p>
      ) : mine === null ? (
        <SignInToWear asked={asked} />
      ) : (
        <Button
          variant={worn ? 'secondary' : 'primary'}
          disabled={busy || loaded === null}
          onClick={() => {
            if (worn || busy || loaded === null) return;
            setBusy(true);
            setFailed(false);
            ipc
              .skinsDecorWear(mine.worn, toggleTrophy(mine.trophies, entry, catalog))
              .then(setMine)
              .catch((e: unknown) => {
                saidAs(r.wearFailed, e);
                setFailed(true);
              })
              .finally(() => {
                setBusy(false);
              });
          }}
        >
          {worn ? (
            <>
              <Icon name="check" size={16} /> {r.worn}
            </>
          ) : (
            r.wear
          )}
        </Button>
      )}
      {failed && <Notice tone="danger">{r.wearFailed}</Notice>}
    </div>
  );
}

/** One of the launcher's achievements, large: a dialog, a sheet on a phone; with the
 * cosmetic it brings beside it. */
function Detail({
  item,
  catalog,
  onClose,
}: {
  item: AchievementItem;
  catalog: DecorCatalog | null;
  onClose: () => void;
}) {
  const text = words(item);
  const reward = useReward(item.id);
  const phone = onPhone();
  if (text === null) return null;
  const info = (
    <>
      <Badge
        item={item}
        size={(reward !== undefined || item.trophy !== null) && phone ? 112 : 128}
      />
      <p className={styles.detailHow}>{text.how}</p>
      <Progress item={item} label={text.name} />
      {item.earnedAt !== null && (
        <dl className={styles.facts}>
          <dt>{t.earned}</dt>
          <dd>{day(item.earnedAt)}</dd>
        </dl>
      )}
      {item.earnedAt !== null && <ShowByNick id={item.id} />}
    </>
  );
  if (reward !== undefined || item.trophy !== null) {
    return (
      <Dialog title={text.name} onClose={onClose} wide>
        <div className={styles.rdetail}>
          <div className={styles.rdetailInfo}>{info}</div>
          {reward !== undefined ? (
            <RewardPanel earned={item.earnedAt !== null} reward={reward} catalog={catalog} />
          ) : (
            item.trophy !== null && (
              <TrophyPanel
                of={item.id}
                earned={item.earnedAt !== null}
                trophy={item.trophy}
                title={text.name}
              />
            )
          )}
        </div>
      </Dialog>
    );
  }
  return (
    <Dialog title={text.name} onClose={onClose}>
      <div className={styles.detail}>{info}</div>
    </Dialog>
  );
}

/** A game or mod advancement dialog: details plus 3D try-on of its cosmetic or trophy. */
function AdvancementDetail({
  item,
  tab,
  view,
  catalog,
  onClose,
}: {
  item: AdvancementItem;
  tab: AdvancementTab;
  view: AchievementsView;
  catalog: DecorCatalog | null;
  onClose: () => void;
}) {
  const reward = useReward(item.id);
  const place = placeOf(view, item);
  const title = item.title ?? strings.advancements.secret;
  const hasPreview = reward !== undefined || item.icon !== null;
  const info = (
    <>
      <span className={styles.advDetailPic}>
        <Picture icon={item.icon} icons={view.collection.icons} muted={!item.done} />
      </span>
      <div className={styles.advDetailTags}>
        <Tag tone="neutral">{tab.title}</Tag>
        {item.frame === 'goal' && <Tag>{strings.advancements.goal}</Tag>}
        {item.frame === 'challenge' && <Tag>{strings.advancements.challenge}</Tag>}
      </div>
      {item.description !== null && (
        <p className={styles.detailHow} dir="auto">
          {item.description}
        </p>
      )}
      {item.parts !== null && !item.done && item.parts[1] > 0 && (
        <span className={styles.progress}>
          <ProgressBar
            value={item.parts[0]}
            max={item.parts[1]}
            label={title}
            className={styles.progressBar}
          />
          <span className={styles.num}>
            {item.parts[0]} / {item.parts[1]}
          </span>
        </span>
      )}
      {place !== undefined && (
        <dl className={styles.facts}>
          <dt>{t.earned}</dt>
          <dd dir="auto">{place}</dd>
        </dl>
      )}
    </>
  );
  if (hasPreview) {
    return (
      <Dialog title={title} onClose={onClose} wide>
        <div className={styles.rdetail}>
          <div className={styles.rdetailInfo}>{info}</div>
          {reward !== undefined ? (
            <RewardPanel earned={item.done} reward={reward} catalog={catalog} />
          ) : (
            item.icon !== null && (
              <TrophyPanel of={item.id} earned={item.done} trophy={item.icon} title={title} />
            )
          )}
        </div>
      </Dialog>
    );
  }
  return (
    <Dialog title={title} onClose={onClose}>
      <div className={styles.detail}>{info}</div>
    </Dialog>
  );
}

/** A whole-tab cosmetic reward dialog: tab progress and 3D try-on of the reward. */
function WholeTabDetail({
  tab,
  reward,
  icons,
  catalog,
  onClose,
}: {
  tab: AdvancementTab;
  reward: DecorItem;
  icons: Record<string, string>;
  catalog: DecorCatalog | null;
  onClose: () => void;
}) {
  const earned = tab.total > 0 && tab.done === tab.total;
  return (
    <Dialog title={tab.title} onClose={onClose} wide>
      <div className={styles.rdetail}>
        <div className={styles.rdetailInfo}>
          <span className={styles.advDetailPic}>
            <Picture icon={tab.icon} icons={icons} muted={!earned} />
          </span>
          <Tag tone="neutral">{r.wholeTab}</Tag>
          <p className={styles.detailHow}>{r.wholeTabHow({ tab: tab.title })}</p>
          {tab.total > 0 && (
            <span className={styles.progress}>
              <ProgressBar
                value={tab.done}
                max={tab.total}
                label={tab.title}
                className={styles.progressBar}
              />
              <span className={styles.num}>
                {tab.done} / {tab.total}
              </span>
            </span>
          )}
        </div>
        <RewardPanel earned={earned} reward={reward} catalog={catalog} />
      </div>
    </Dialog>
  );
}

/** A mod achievement's reward dialog: how to earn it and a 3D try-on of the cosmetic. */
function ModRewardDetail({
  entry,
  catalog,
  onClose,
}: {
  entry: ModRewardEntry;
  catalog: DecorCatalog | null;
  onClose: () => void;
}) {
  const title = entry.advancement?.title ?? entry.modName;
  const how =
    entry.advancement?.description ??
    (entry.wholeTab ? r.modWholeHow({ mod: entry.modName }) : r.modOneHow({ mod: entry.modName }));
  return (
    <Dialog title={title} onClose={onClose} wide>
      <div className={styles.rdetail}>
        <div className={styles.rdetailInfo}>
          {entry.advancement?.title !== undefined && <Tag tone="neutral">{entry.modName}</Tag>}
          <p className={styles.detailHow}>{how}</p>
          {entry.wholeTab && entry.tab !== null && !entry.earned && entry.tab.total > 0 && (
            <span className={styles.progress}>
              <ProgressBar
                value={entry.tab.done}
                max={entry.tab.total}
                label={entry.modName}
                className={styles.progressBar}
              />
              <span className={styles.num}>
                {entry.tab.done} / {entry.tab.total}
              </span>
            </span>
          )}
        </div>
        <RewardPanel earned={entry.earned} reward={entry.reward} catalog={catalog} />
      </div>
    </Dialog>
  );
}

export function AchievementsScreen() {
  const id = useId();
  const [view, setView] = useState<AchievementsView | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [which, setWhich] = useState<Which>('launcher');
  const [detail, setDetail] = useState<AchievementItem | null>(null);
  const [modReward, setModReward] = useState<ModRewardEntry | null>(null);
  const [advDetail, setAdvDetail] = useState<{
    item: AdvancementItem;
    tab: AdvancementTab;
  } | null>(null);
  const [wholeTab, setWholeTab] = useState<{ tab: AdvancementTab; reward: DecorItem } | null>(null);
  const { catalog, rewards } = useRewards();
  const [mine] = useDecorMine();
  const phone = onPhone();
  useEffect(() => {
    let live = true;
    ipc
      .achievementsView(language())
      .then(async (found) => {
        if (found !== null) await learnSent(found.sent, drawsOwn);
        if (!live) return;
        setView(found);
        // What was new stays marked for this visit; the next one starts clean.
        void ipc.achievementsSeen().catch(() => undefined);
      })
      .catch((e: unknown) => {
        saidAs(t.failedText, e);
        if (live) setFailed(true);
      });
    return () => {
      live = false;
    };
  }, [attempt]);

  const groups = view === null ? [] : launcherGroups(view);
  const launcher = groups.flatMap((g) => g.items);
  const modRewards = useMemo(
    () => (view === null ? [] : modRewardEntries(rewards, view, mine?.open)),
    [rewards, view, mine?.open],
  );
  const openAdvancement = (item: AdvancementItem, tab: AdvancementTab) => {
    setAdvDetail({ item, tab });
  };
  const openWholeTab = (tab: AdvancementTab, reward: DecorItem) => {
    setWholeTab({ tab, reward });
  };
  const count = (done: number, total: number) => (
    <span className={styles.tabCount}>{t.count({ done, total })}</span>
  );
  return (
    <Screen
      title={t.title}
      aside={<HelpTip label={t.title}>{t.helpTip}</HelpTip>}
      onBack={closeAchievements}
      back={
        <button type="button" className={styles.back} onClick={closeAchievements}>
          <Icon name="back" size={18} className={styles.mirror} />
          {strings.nav.account}
        </button>
      }
    >
      {failed && (
        <FailedCard
          title={t.failed}
          text={t.failedText}
          report={{ category: 'launcher', subcategory: 'interface' }}
          actions={
            <RetryButton
              onRetry={() => {
                setFailed(false);
                setAttempt((n) => n + 1);
              }}
            />
          }
        />
      )}
      <RewardsContext.Provider value={rewards}>
        <TrophyLooksContext.Provider value={view?.collection ?? NO_LOOKS}>
          {view !== null && (
            <div className={styles.list}>
              <Fresh
                view={view}
                since={view.seenUntil}
                onOpen={setDetail}
                onOpenAdvancement={openAdvancement}
              />
              <Tabs<Which>
                label={t.tabs}
                id={id}
                value={which}
                onChange={setWhich}
                items={[
                  {
                    value: 'launcher',
                    label: (
                      <>
                        {t.tabLauncher}
                        {!phone &&
                          count(
                            launcher.filter((i) => i.earnedAt !== null).length,
                            launcher.length,
                          )}
                      </>
                    ),
                  },
                  {
                    value: 'game',
                    label: (
                      <>
                        {t.tabGame}
                        {!phone && count(view.collection.game.done, view.collection.game.total)}
                      </>
                    ),
                  },
                  {
                    value: 'mods',
                    label: (
                      <>
                        {t.tabMods}
                        {!phone &&
                          (view.collection.mods.total > 0
                            ? count(view.collection.mods.done, view.collection.mods.total)
                            : modRewards.length > 0
                              ? count(modRewards.filter((m) => m.earned).length, modRewards.length)
                              : count(0, 0))}
                      </>
                    ),
                  },
                ]}
              />
              <TabPanel id={id} value="launcher" shown={which === 'launcher'}>
                {which === 'launcher' && <LauncherTab view={view} onOpen={setDetail} />}
              </TabPanel>
              <TabPanel id={id} value="game" shown={which === 'game'}>
                {which === 'game' && (
                  <AdvancementsTab
                    view={view}
                    which="game"
                    onOpenAdvancement={openAdvancement}
                    onOpenWholeTab={openWholeTab}
                  />
                )}
              </TabPanel>
              <TabPanel id={id} value="mods" shown={which === 'mods'}>
                {which === 'mods' && (
                  <AdvancementsTab
                    view={view}
                    which="mods"
                    modRewards={modRewards}
                    onOpenModReward={setModReward}
                    onOpenAdvancement={openAdvancement}
                    onOpenWholeTab={openWholeTab}
                  />
                )}
              </TabPanel>
            </div>
          )}
          {detail !== null && (
            <Detail
              item={detail}
              catalog={catalog}
              onClose={() => {
                setDetail(null);
              }}
            />
          )}
          {advDetail !== null && view !== null && (
            <AdvancementDetail
              item={advDetail.item}
              tab={advDetail.tab}
              view={view}
              catalog={catalog}
              onClose={() => {
                setAdvDetail(null);
              }}
            />
          )}
          {wholeTab !== null && view !== null && (
            <WholeTabDetail
              tab={wholeTab.tab}
              reward={wholeTab.reward}
              icons={view.collection.icons}
              catalog={catalog}
              onClose={() => {
                setWholeTab(null);
              }}
            />
          )}
          {modReward !== null && (
            <ModRewardDetail
              entry={modReward}
              catalog={catalog}
              onClose={() => {
                setModReward(null);
              }}
            />
          )}
        </TrophyLooksContext.Provider>
      </RewardsContext.Provider>
    </Screen>
  );
}
