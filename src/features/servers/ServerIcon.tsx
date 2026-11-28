import { useState } from 'react';
import styles from './Servers.module.css';

/** A server's icon, pixelated like a skin head, or its first letter. */
export function ServerIcon({
  name,
  icon,
  size,
}: {
  name: string;
  icon: string | null;
  size: 'small' | 'large';
}) {
  const [failed, setFailed] = useState<string | null>(null);
  const classes = [styles.icon, styles[size]].join(' ');
  if (icon === null || failed === icon) {
    return (
      <span className={[classes, styles.letter].join(' ')} aria-hidden="true">
        {Array.from(name)[0]?.toLocaleUpperCase() ?? ''}
      </span>
    );
  }
  return (
    <img
      className={classes}
      src={icon}
      alt=""
      onError={() => {
        setFailed(icon);
      }}
    />
  );
}
