import { Icon } from '../components/Icon';
import { earnShown, useEarn } from '../features/earn/earnStore';
import { usd } from '../features/earn/money';
import { isolate, strings } from '../lib/strings';
import styles from './App.module.css';

interface RailEarnProps {
  /** The launcher account signed in now, if any. */
  account: string | null;
  current: boolean;
  onOpen: () => void;
}

/**
 * Earn in the rail, variant 2 "A card with the balance": a card of its own above
 * Friends with the balance under the name, shown while the program is open or the
 * player tests it. The design's arrow is left out: the balance and today's sum need
 * the room.
 */
export function RailEarn({ account, current, onOpen }: RailEarnProps) {
  const { view } = useEarn(account);
  if (!earnShown(view)) return null;
  const cabinet = view?.cabinet ?? null;
  const line =
    cabinet?.joined === true
      ? cabinet.todayMicro > 0
        ? strings.earn.railToday({
            balance: isolate(usd(cabinet.balanceMicro)),
            today: isolate(usd(cabinet.todayMicro)),
          })
        : usd(cabinet.balanceMicro)
      : strings.earn.railLine;
  return (
    <button
      type="button"
      className={[styles.navItem, styles.earnCard].join(' ')}
      aria-current={current ? 'page' : undefined}
      title={`${strings.nav.earn}: ${line}`}
      onClick={onOpen}
    >
      <Icon name="coins" className={styles.earnIcon} />
      <span className={styles.navLabel}>
        <span className={styles.earnName}>{strings.nav.earn}</span>
        <span className={styles.earnLine}>
          <bdi>{line}</bdi>
        </span>
      </span>
    </button>
  );
}
