import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { ErrorLine } from '../../components/ErrorLine';
import type { DecorCatalog, DecorItem, DecorMine, FriendInvite } from '../../lib/contracts';
import { ipc, saidAs } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { RewardStage } from '../achievements/RewardMoment';
import {
  rewardName,
  useDecorMine,
  useDecorPreview,
  useRewards,
  wearRewards,
} from '../achievements/rewards';
import { PlayerHead } from './People';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import { inOrder } from './inOrder';
import styles from './InviteRewards.module.css';

const t = strings.friends.bring;
const r = strings.achievements.rewards;

interface Step {
  item: DecorItem;
  need: number;
}

function Picture({ item, size }: { item: DecorItem; size: number }) {
  const src = useDecorPreview(item);
  return src === null ? null : <img src={src} alt="" width={size} height={size} />;
}

/** The next cosmetic for an invited friend, with a way to see all of them on oneself. */
export function InviteReward({
  invite,
  onSend,
}: {
  invite: FriendInvite;
  /** Comes to what went wrong, or null. */
  onSend: () => Promise<string | null>;
}) {
  const { catalog, rewards } = useRewards();
  const [mine, setMine] = useDecorMine();
  const [open, setOpen] = useState(false);
  const [turns] = useState(inOrder);
  // A friend who just played may have opened one.
  const asked = useRef(invite);
  useEffect(() => {
    if (asked.current === invite) return;
    asked.current = invite;
    turns
      .read(() => ipc.skinsDecorMine())
      .then((now) => {
        if (now !== null) setMine(now);
      })
      .catch(() => undefined);
  }, [invite, setMine, turns]);
  const steps = useMemo(
    () =>
      invite.rewards.flatMap(({ id, need }): Step[] => {
        const item = rewards.get(id)?.[0];
        return item === undefined ? [] : [{ item, need }];
      }),
    [rewards, invite.rewards],
  );
  const got = (item: DecorItem) => mine?.open.includes(item.id) ?? false;
  const next = steps.find((s) => !got(s.item)) ?? steps.at(-1);
  if (next === undefined || catalog === null) return null;
  const played = invite.played;
  const any = steps.some((s) => got(s.item));
  const show = () => {
    setOpen(true);
  };
  const about = (
    <>
      <span className={styles.thumb} aria-hidden="true">
        <Picture item={next.item} size={44} />
      </span>
      <span className={styles.words}>
        <span className={styles.name}>{rewardName(next.item)}</span>
        <span>
          {got(next.item)
            ? t.rewardGot
            : next.need === 1
              ? t.rewardFirst
              : played > 0
                ? t.rewardPlayed({ played: Math.min(played, next.need), count: next.need })
                : t.rewardMore({ count: next.need })}
        </span>
      </span>
    </>
  );
  return (
    <>
      {onPhone() ? (
        // No room for a button beside the words: the row is one.
        <button type="button" className={styles.row} onClick={show}>
          {about}
          <Icon name="next" size={18} mirror />
        </button>
      ) : (
        <div className={styles.row}>
          {about}
          <Button size="small" onClick={show}>
            {any ? t.rewardsOpen : t.tryOn}
          </Button>
        </div>
      )}
      {open && (
        <Rewards
          catalog={catalog}
          steps={steps}
          // What is earned and not on yet comes first: it is what the player came for.
          first={steps.find((s) => got(s.item) && !mine?.worn.includes(s.item.id)) ?? next}
          mine={mine}
          onWear={(item) => turns.change(() => wearRewards([item], catalog)).then(setMine)}
          invite={invite}
          played={played}
          onSend={onSend}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </>
  );
}

function Rewards({
  catalog,
  steps,
  first,
  mine,
  onWear,
  invite,
  played,
  onSend,
  onClose,
}: {
  catalog: DecorCatalog;
  steps: readonly Step[];
  first: Step;
  mine: DecorMine | null;
  onWear: (item: DecorItem) => Promise<void>;
  invite: FriendInvite;
  played: number;
  onSend: () => Promise<string | null>;
  onClose: () => void;
}) {
  const [picked, setPicked] = useState(first.item.id);
  // The steps are made anew when a friend comes: the pick is held by its name.
  const shown = steps.find((s) => s.item.id === picked) ?? first;
  const shownItem = shown.item;
  const [busy, setBusy] = useState(false);
  /** What went wrong, said only under the reward it happened to. */
  const [failed, setFailed] = useState<{ id: string; text: string } | null>(null);
  const [sent, setSent] = useState(false);
  const items = useMemo(() => [shownItem], [shownItem]);
  const phone = onPhone();
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: phone ? 328 : 400, height: 260 });
  useLayoutEffect(() => {
    const el = box.current;
    if (el === null) return;
    const read = () => {
      // Nothing to draw into while the window is hidden or not laid out yet.
      if (el.clientWidth === 0 || el.clientHeight === 0) return;
      setSize({ width: el.clientWidth, height: el.clientHeight });
    };
    read();
    if (typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(read);
    watch.observe(el);
    return () => {
      watch.disconnect();
    };
  }, []);
  const has = (item: DecorItem) => mine?.open.includes(item.id) ?? false;
  const worn = mine?.worn.includes(shown.item.id) ?? false;
  const wear = () => {
    setBusy(true);
    setFailed(null);
    onWear(shownItem)
      .catch((e: unknown) => {
        saidAs(r.wearFailed, e);
        setFailed({ id: shownItem.id, text: r.wearFailed });
      })
      .finally(() => {
        setBusy(false);
      });
  };
  return (
    <Dialog
      title={t.rewardsTitle}
      onClose={onClose}
      initialFocus="dialog"
      help={t.rewardsNote}
      screen
    >
      <div className={styles.window}>
        <div ref={box} className={styles.stage}>
          <RewardStage catalog={catalog} items={items} {...size} waving={false} />
        </div>
        <div className={styles.steps} role="group" aria-label={t.rewardsTitle}>
          {steps.map((step) => (
            <button
              key={step.item.id}
              type="button"
              className={styles.step}
              aria-pressed={step.item.id === shownItem.id}
              onClick={() => {
                setPicked(step.item.id);
              }}
            >
              <Picture item={step.item} size={56} />
              <span className={styles.name}>{rewardName(step.item)}</span>
              <span className={styles.need} data-got={has(step.item) || undefined}>
                {has(step.item) ? (
                  <>
                    <Icon name="check" size={14} /> {t.rewardGot}
                  </>
                ) : played > 0 ? (
                  t.rewardOf({ played: Math.min(played, step.need), count: step.need })
                ) : (
                  t.rewardNeed({ count: step.need })
                )}
              </span>
            </button>
          ))}
        </div>
        {has(shown.item) ? (
          <Button variant={worn ? 'secondary' : 'primary'} disabled={busy || worn} onClick={wear}>
            {worn && <Icon name="check" size={16} />}
            {worn ? r.worn : r.wear}
          </Button>
        ) : (
          <Button
            variant="primary"
            onClick={() => {
              setFailed(null);
              void onSend().then((problem) => {
                setSent(problem === null);
                if (problem !== null) setFailed({ id: shownItem.id, text: problem });
              });
            }}
          >
            <Icon name={phone ? 'share' : sent ? 'check' : 'copy'} size={18} />
            {phone ? t.send : sent ? t.copied : t.copyInvite}
          </Button>
        )}
        {failed?.id === shownItem.id && <ErrorLine>{failed.text}</ErrorLine>}
        {invite.guests.length > 0 && <Guests guests={invite.guests} joined={invite.joined} />}
      </div>
    </Dialog>
  );
}

/** Rows shown before the list folds; it never folds away fewer than `MIN_HIDDEN`. */
const MAX_GUESTS = 3;
const MIN_HIDDEN = 3;

/** Who came by the link, and whether each counts for the rewards yet; many open in a
 * window of their own. */
function Guests({ guests, joined }: { guests: FriendInvite['guests']; joined: number }) {
  const [all, setAll] = useState(false);
  const folds = guests.length >= MAX_GUESTS + MIN_HIDDEN;
  return (
    <section className={styles.guests}>
      <h3 className={styles.guestsTitle}>
        {t.guestsTitle} <span>{joined}</span>
      </h3>
      <GuestList guests={folds ? guests.slice(0, MAX_GUESTS) : guests} />
      {folds && (
        <Button
          onClick={() => {
            setAll(true);
          }}
        >
          {t.guestsAll({ count: joined })}
        </Button>
      )}
      {all && (
        <Dialog
          title={t.guestsTitle}
          onClose={() => {
            setAll(false);
          }}
          initialFocus="dialog"
          help={t.rewardsNote}
          screen
        >
          <div className={styles.everyone}>
            <GuestList guests={guests} />
          </div>
        </Dialog>
      )}
    </section>
  );
}

function GuestList({ guests }: { guests: FriendInvite['guests'] }) {
  const heads = usePlayerHeads(guests.map((g) => g.nick));
  return (
    <ul className={styles.list}>
      {guests.map((g) => (
        <li key={g.nick}>
          <PlayerHead nick={g.nick} heads={heads} size={28} />
          <span className={styles.name}>
            <bdi>{g.nick}</bdi>
          </span>
          <span className={styles.need} data-got={g.state === 'counted' || undefined}>
            {g.state === 'counted' && <Icon name="check" size={14} />}
            {t.guestStates[g.state]}
          </span>
        </li>
      ))}
    </ul>
  );
}
