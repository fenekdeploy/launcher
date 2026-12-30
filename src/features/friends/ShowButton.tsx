import type { ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { FenekShot, FenekWay } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { placeWords, useWay } from './useWay';

interface ShowButtonProps {
  shot: FenekShot;
  onShow: (way: FenekWay) => void;
  /** Shown while the core looks the screen up, and for one it does not show. */
  instead?: ReactNode;
  variant?: 'primary' | undefined;
  /** Names only the part, where the whole place does not fit a line. */
  short?: boolean;
}

/** "Show me: Settings › Language": opens the screen and rings the part. */
export function ShowButton({ shot, onShow, instead = null, variant, short }: ShowButtonProps) {
  const way = useWay(shot);
  const place = way === null ? [] : placeWords(way);
  if (way === null || place.length === 0) return instead;
  return (
    <Button
      {...(variant === undefined ? { size: 'small' } : { variant })}
      onClick={() => {
        void ipc.statsFenek('show').catch(() => undefined);
        onShow(way);
      }}
    >
      <Icon name="next" size={16} />
      {strings.friends.fenek.show({
        place: (short === true ? place.slice(-1) : place).join(' › '),
      })}
    </Button>
  );
}
