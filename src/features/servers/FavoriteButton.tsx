import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { SharedServer } from '../../lib/serverShare';
import { strings } from '../../lib/strings';
import { MAX_FAVORITES, addFavorite, removeFavorite, useFavorites } from './favorites';
import styles from './Servers.module.css';

const t = strings.servers;

/**
 * The bookmark beside Copy and Share: keeps the server in "Favourites"
 * of the Servers tab, or takes it out. Pressed, it is filled.
 */
export function FavoriteButton({
  server,
  name,
  address,
  className,
}: {
  server: SharedServer;
  name: string;
  address: string;
  className?: string | undefined;
}) {
  const list = useFavorites();
  const on = list.some((one) => one.server.kind === server.kind && one.server.id === server.id);
  const full = !on && list.length >= MAX_FAVORITES;
  const label = on ? t.favoriteRemove : t.favoriteAdd;
  return (
    <Button
      variant="ghost"
      size="small"
      className={[className, on && styles.favoriteOn].filter(Boolean).join(' ')}
      aria-label={label}
      aria-pressed={on}
      aria-disabled={full ? 'true' : undefined}
      title={full ? t.favoriteFull({ max: MAX_FAVORITES }) : label}
      onClick={() => {
        if (on) removeFavorite(server);
        else if (!full) addFavorite(server, name, address);
      }}
    >
      <Icon name="bookmark" size={16} />
    </Button>
  );
}
