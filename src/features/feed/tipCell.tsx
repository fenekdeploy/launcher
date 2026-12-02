import type { ReactNode } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import { Icon } from '../../components/Icon';
import { strings } from '../../lib/strings';
import { Cell } from './Card';
import { PersonalFrame } from './PersonalFrame';
import styles from './Personal.module.css';

/**
 * The tip of the day as a card of the mosaic (a card, not a line
 * over the filters). Hide puts away this tip; the next day's tip comes back.
 */
export function tipCell(
  tip: string | null,
  onHide: () => void,
  onTurnOff?: { label: string; run: () => void },
): ReactNode[] {
  if (tip === null) return [];
  const t = strings.feed;
  const menu: MenuItem[] = [{ kind: 'item', key: 'hide', label: t.tipHide, onSelect: onHide }];
  if (onTurnOff !== undefined) {
    menu.push(
      { kind: 'separator', key: 's' },
      { kind: 'item', key: 'off', label: onTurnOff.label, onSelect: onTurnOff.run },
    );
  }
  return [
    <Cell key="tip">
      <PersonalFrame
        when=""
        menu={menu}
        picture={
          <span className={styles.statusIcon} data-tone="neutral" aria-hidden="true">
            <Icon name="info" size={22} />
          </span>
        }
        title={t.tipTitle}
        line={null}
      >
        <p className={styles.note}>{tip}</p>
      </PersonalFrame>
    </Cell>,
  ];
}
