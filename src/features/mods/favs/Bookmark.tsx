import { Icon } from '../../../components/Icon';
import { strings } from '../../../lib/strings';
import { useBookmark } from './useBookmark';
import styles from './Favs.module.css';

/**
 * The bookmark of a project: a first press saves it into the folder saved into
 * last and says so with "Change"; a press on a saved one opens its folders and note.
 * A bookmark, not a star: the star means the default account. The same icon in a tile's
 * corner and beside a project's name on its page.
 */
export function Bookmark({ project, title }: { project: string; title: string }) {
  const t = strings.mods.favs;
  const { folders, saved, pending, press } = useBookmark(project, title);
  const name = `⁨${title}⁩`;

  return (
    <button
      type="button"
      className={[styles.bookmark, saved && styles.saved].filter(Boolean).join(' ')}
      aria-pressed={saved}
      aria-disabled={pending}
      aria-label={saved ? t.bookmarkSaved({ name }) : t.bookmark({ name })}
      title={saved ? folders.map((f) => f.name).join(', ') : undefined}
      onClick={press}
    >
      <Icon name="bookmark" size={20} className={saved ? styles.filled : undefined} />
    </button>
  );
}
