import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { OurAction } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { siteOf } from './ours';
import styles from './Personal.module.css';

/**
 * A card's action button: its words and icon, and for a page in the browser the site it
 * goes to, shown beside it (the ASCII host, never decoded) and in its hint.
 */
export function OurButton({
  action,
  label,
  onPress,
  variant = 'primary',
}: {
  action: OurAction;
  label: string;
  onPress: () => void;
  variant?: 'primary' | 'secondary';
}) {
  const site = siteOf(action);
  return (
    <span className={styles.ourButton}>
      <Button
        variant={variant}
        onClick={onPress}
        title={site === null ? undefined : strings.feed.ours.site({ domain: site })}
      >
        <Icon name={action.kind === 'link' ? 'link' : 'play'} size={18} /> {label}
      </Button>
      {site !== null && (
        <span className={styles.ourSite} dir="ltr">
          {site}
        </span>
      )}
    </span>
  );
}
