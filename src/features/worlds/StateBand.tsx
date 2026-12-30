// What this computer does now in a world, drawn one way for every state: the
// world's picture, what happens, a short line, how far, and the buttons. A state that
// needs a look has a mark by its title; longer words open from "?".

import type { ReactNode, Ref } from 'react';
import { MoreMenu, type MenuItem } from '../../app/MoreMenu';
import dialog from '../../components/Dialog.module.css';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { ProgressBar } from '../../components/ProgressBar';
import type { WorldsRoom } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { RoomTile } from './RoomIcon';
import { WorldIconFallback } from './WorldIconFallback';
import styles from './StateBand.module.css';

/** The card itself; one row for each thing that goes on, and what is asked under them. */
export function StateBand({
  label,
  bandRef,
  children,
}: {
  label: string;
  /** The card, to take the focus when the button that had it went with a state. */
  bandRef?: Ref<HTMLElement> | undefined;
  children: ReactNode;
}) {
  return (
    <section ref={bandRef} className={styles.band} aria-label={label} tabIndex={-1}>
      {children}
    </section>
  );
}

/** The world's picture: the room's own, or a world's while there is no room to show. */
export function BandPicture({ room }: { room: WorldsRoom | null }) {
  return room === null ? (
    <WorldIconFallback className={styles.picture} />
  ) : (
    <RoomTile room={room} />
  );
}

interface BandRowProps {
  picture: ReactNode;
  title: string;
  titleId?: string | undefined;
  /** Something went wrong or needs the player: a mark before the title. */
  warn?: boolean;
  /** The words behind the "?" by the title. */
  tip?: ReactNode;
  /** What it means, in one short line. */
  hint?: ReactNode;
  /** The line is a failure, read out at once. */
  alert?: boolean;
  /** How far; a null value while nobody knows. */
  progress?: { value: number | null; max?: number } | undefined;
  /** Numbers, small under the rest. */
  facts?: string | null | undefined;
  /** Its buttons. */
  actions?: ReactNode;
  /** What else can be done, behind "⋯". */
  more?: readonly MenuItem[] | undefined;
  /** The cross that puts it away. */
  onClose?: (() => void) | null | undefined;
  closing?: boolean;
}

export function BandRow({
  picture,
  title,
  titleId,
  warn = false,
  tip,
  hint,
  alert = false,
  progress,
  facts,
  actions,
  more,
  onClose,
  closing = false,
}: BandRowProps) {
  const menu = more !== undefined && more.length > 0 && (
    <MoreMenu
      label={strings.nav.more}
      ariaLabel={strings.nav.more}
      icon={<Icon name="more" size={18} />}
      caret={false}
      current={false}
      buttonClassName={styles.menuButton}
      entries={more}
    />
  );
  return (
    <div className={styles.row}>
      {picture}
      <div className={styles.text}>
        <div className={styles.head}>
          {warn && <Icon name="warn" size={18} className={styles.warn} />}
          <p
            id={titleId}
            className={styles.title}
            // The line that changes is read out: the title when there is no other.
            role={hint === undefined ? 'status' : undefined}
          >
            {title}
          </p>
          {tip !== undefined && <HelpTip label={title}>{tip}</HelpTip>}
        </div>
        {hint !== undefined && (
          <p className={styles.hint} role={alert ? 'alert' : 'status'}>
            {hint}
          </p>
        )}
        {progress !== undefined && (
          <ProgressBar
            className={styles.progress}
            value={progress.value}
            max={progress.max}
            label={title}
          />
        )}
        {facts != null && facts !== '' && <p className={styles.facts}>{facts}</p>}
      </div>
      {actions !== undefined ? (
        <div className={styles.actions}>
          {actions}
          {menu}
        </div>
      ) : (
        menu !== false && <div className={styles.corner}>{menu}</div>
      )}
      {onClose != null && (
        <button
          type="button"
          className={dialog.cross}
          aria-label={strings.worlds.close}
          title={strings.worlds.close}
          aria-disabled={closing || undefined}
          onClick={onClose}
        >
          <Icon name="x" size={18} />
        </button>
      )}
    </div>
  );
}
