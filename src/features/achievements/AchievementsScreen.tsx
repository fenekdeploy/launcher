// The achievements screen, opened from the profile's strip in Accounts:
// what is new above three tabs, the launcher's own achievements, the game's
// advancements and the mods', each ever taken in any version and world.
import { useContext, useEffect, useId, useMemo, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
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
} from '../../lib/contracts';
import { emailNotConfirmed, ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { onPhone } from '../../lib/phone';
import { ConfirmEmail } from '../accounts/ConfirmEmail';
import { AdvancementCard, Picture } from '../instances/WorldAdvancements';
import { useFriends } from '../friends/useFriends';
import { closeAchievements } from './achievements';
import { drawsOwn } from './icons';
import { MAX_BADGES } from './NickBadges';
import { learnSent } from './sent';
import { Badge, Card, CardReward, CardTrophy, Progress } from './parts';
import { NO_LOOKS, toggleTrophy, useTrophyCatalog, useTrophyPicture } from './trophies';
import { RewardStage } from './RewardMoment';
import {
  RewardsContext,
  TrophyLooksContext,
  rewardName,
  slotName,
  useDecorMine,
  useDecorPreview,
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

/** Cards a game's or a mod's tab shows before "N more". */
const FIRST = 6;
/** Achievements "Almost there" names. */
const ALMOST = 3;
/** No icons yet: the screen is still coming. */
const NO_ITEMS: readonly DecorItem[] = [];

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

function placeOf(view: AchievementsView, item: AdvancementItem): string | undefined {
  const place = item.done ? view.places[item.id] : undefined;
  if (place === undefined) return undefined;
  return t.place({ world: place.world, instance: place.instance, date: day(place.at) });
}

function AdvancementGroup({
  tab,
  view,
  show,
}: {
  tab: AdvancementTab;
  view: AchievementsView;
  show: Show;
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
          <span className={styles.wholeTab}>
            {t.rewards.wholeTab}
            <CardReward item={whole} earned={tab.done === tab.total} />
          </span>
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
            />
          </li>
        ))}
      </ul>
      {items.length > visible.length && (
        <div>
          <Button
            variant="ghost"
            size="small"
            onClick={() => {
              setOpen(true);
            }}
          >
            {t.more({ count: items.length - visible.length })}
          </Button>
        </div>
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

function AdvancementsTab({ view, which }: { view: AchievementsView; which: 'game' | 'mods' }) {
  const [show, setShow] = useState<Show>('all');
  const side = view.collection[which];
  if (side.tabs.length === 0) {
    return <p className={styles.muted}>{which === 'game' ? t.noneGame : t.noneMods}</p>;
  }
  return (
    <div className={styles.list}>
      <Head done={side.done} total={side.total} show={show} onShow={setShow} />
      {side.tabs.map((tab) => (
        <AdvancementGroup key={tab.id} tab={tab} view={view} show={show} />
      ))}
    </div>
  );
}

/** What was earned or taken since the player last looked, from all three tabs. */
function Fresh({
  view,
  since,
  onOpen,
}: {
  view: AchievementsView;
  since: number;
  onOpen: (item: AchievementItem) => void;
}) {
  const launcher = launcherGroups(view)
    .flatMap((g) => g.items)
    .filter((i) => i.earnedAt !== null && i.earnedAt > since);
  const taken = [...view.collection.game.tabs, ...view.collection.mods.tabs]
    .flatMap((tab) => tab.items)
    .filter((i) => i.done && (view.places[i.id]?.at ?? 0) > since);
  const count = launcher.length + taken.length;
  if (count === 0) return null;
  return (
    <section className={styles.group}>
      <h3 className={styles.groupTitle}>
        {t.fresh}
        <span className={styles.groupCount}>{count}</span>
      </h3>
      <ul className={styles.grid}>
        {launcher.map((item) => (
          <Card
            key={item.id}
            item={item}
            onOpen={() => {
              onOpen(item);
            }}
          />
        ))}
        {taken.map((item) => (
          <li key={item.id}>
            <AdvancementCard
              item={item}
              icons={view.collection.icons}
              place={placeOf(view, item)}
              reward={<AdvancementReward item={item} />}
            />
          </li>
        ))}
      </ul>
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
              else setFailed(true);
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

/** The cosmetic an achievement brings, on the player's own figure: worn from here once
 * earned, tried on before. */
function RewardPanel({
  item,
  reward,
  catalog,
}: {
  item: AchievementItem;
  reward: DecorItem;
  catalog: DecorCatalog | null;
}) {
  const earned = item.earnedAt !== null;
  const phone = onPhone();
  const src = useDecorPreview(reward);
  const [mine, setMine] = useDecorMine();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const worn = mine?.worn.includes(reward.id) ?? false;
  return (
    <div className={styles.rdetailReward}>
      <div className={styles.rstage}>
        <RewardStage
          catalog={catalog}
          items={[reward]}
          width={300}
          height={phone ? 220 : 280}
          waving={worn}
        />
        {!earned && (
          <span className={styles.rstageTag}>
            <Tag tone="neutral">{r.tryOn}</Tag>
          </span>
        )}
      </div>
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
        <p className={styles.rlocked}>{r.signIn}</p>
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
              .catch(() => {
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

/** A simple achievement's trophy in its card: the figure wearing it, and putting it on
 * where its shape sits. */
function TrophyPanel({ item, trophy }: { item: AchievementItem; trophy: string }) {
  const earned = item.earnedAt !== null;
  const phone = onPhone();
  const src = useTrophyPicture(useContext(TrophyLooksContext).icons[trophy]);
  const [mine, setMine] = useDecorMine();
  const catalog = useTrophyCatalog();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const entry = { of: item.id, item: trophy, name: null, held: earned };
  const worn = mine?.trophies.some((w) => w.of === item.id) ?? false;
  const shown = useMemo(
    () => (mine === null || !worn ? toggleTrophy([], entry, catalog) : mine.trophies),
    // `entry` follows `item` and `trophy`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [mine, worn, item.id, trophy, catalog],
  );
  return (
    <div className={styles.rdetailReward}>
      <div className={styles.rstage}>
        <RewardStage
          catalog={null}
          items={NO_ITEMS}
          trophies={shown}
          width={300}
          height={phone ? 220 : 280}
          waving={worn}
        />
        {!earned && (
          <span className={styles.rstageTag}>
            <Tag tone="neutral">{r.tryOn}</Tag>
          </span>
        )}
      </div>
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
        <p className={styles.rlocked}>{r.signIn}</p>
      ) : (
        <Button
          variant={worn ? 'secondary' : 'primary'}
          disabled={busy}
          onClick={() => {
            if (worn || busy) return;
            setBusy(true);
            setFailed(false);
            ipc
              .skinsDecorWear(mine.worn, toggleTrophy(mine.trophies, entry, catalog))
              .then(setMine)
              .catch(() => {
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
      <Dialog title={text.name} onClose={onClose} sheet wide>
        <div className={styles.rdetail}>
          <div className={styles.rdetailInfo}>{info}</div>
          {reward !== undefined ? (
            <RewardPanel item={item} reward={reward} catalog={catalog} />
          ) : (
            item.trophy !== null && <TrophyPanel item={item} trophy={item.trophy} />
          )}
        </div>
      </Dialog>
    );
  }
  return (
    <Dialog title={text.name} onClose={onClose} sheet>
      <div className={styles.detail}>{info}</div>
    </Dialog>
  );
}

export function AchievementsScreen() {
  const id = useId();
  const [view, setView] = useState<AchievementsView | null>(null);
  const [failed, setFailed] = useState(false);
  const [which, setWhich] = useState<Which>('launcher');
  const [detail, setDetail] = useState<AchievementItem | null>(null);
  const { catalog, rewards } = useRewards();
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
      .catch(() => {
        if (live) setFailed(true);
      });
    return () => {
      live = false;
    };
  }, []);

  const groups = view === null ? [] : launcherGroups(view);
  const launcher = groups.flatMap((g) => g.items);
  const count = (done: number, total: number) => (
    <span className={styles.tabCount}>{t.count({ done, total })}</span>
  );
  return (
    <Screen
      title={t.title}
      onBack={closeAchievements}
      back={
        <button type="button" className={styles.back} onClick={closeAchievements}>
          <Icon name="back" size={18} className={styles.mirror} />
          {strings.nav.account}
        </button>
      }
    >
      {failed && <Notice tone="danger">{t.failed}</Notice>}
      <RewardsContext.Provider value={rewards}>
        <TrophyLooksContext.Provider value={view?.collection ?? NO_LOOKS}>
          {view !== null && (
            <div className={styles.list}>
              <Fresh view={view} since={view.seenUntil} onOpen={setDetail} />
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
                        {!phone && count(view.collection.mods.done, view.collection.mods.total)}
                      </>
                    ),
                  },
                ]}
              />
              <TabPanel id={id} value="launcher" shown={which === 'launcher'}>
                {which === 'launcher' && <LauncherTab view={view} onOpen={setDetail} />}
              </TabPanel>
              <TabPanel id={id} value="game" shown={which === 'game'}>
                {which === 'game' && <AdvancementsTab view={view} which="game" />}
              </TabPanel>
              <TabPanel id={id} value="mods" shown={which === 'mods'}>
                {which === 'mods' && <AdvancementsTab view={view} which="mods" />}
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
        </TrophyLooksContext.Provider>
      </RewardsContext.Provider>
    </Screen>
  );
}
