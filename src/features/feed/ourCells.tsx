import { useState, type ReactNode } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon, type IconName } from '../../components/Icon';
import type { FeedVideo, NoteCard, OurAction, OurCard } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { CardMenu, Cell } from './Card';
import { NewsBanner } from './NewsBanner';
import { OurButton } from './OurButton';
import { hideNews, ourNote, ourShown, ourVideo, siteOf, type OurPlace } from './ours';
import { PersonalFrame } from './PersonalFrame';
import styles from './Personal.module.css';
import { pictureUrl } from './pictureUrl';

const ICONS: Record<OurAction['kind'], IconName> = {
  rtx: 'sunHalf',
  newInstall: 'plus',
  skins: 'skins',
  worlds: 'worlds',
  friends: 'friends',
  settings: 'settings',
  mod: 'mods',
  pack: 'boxes',
  version: 'update',
  article: 'sparkles',
  link: 'link',
};

/** What our cards can do. */
export interface OurActions {
  /** Runs a card's own action (a screen, its article, a page in the browser). */
  onAction: (id: string, action: OurAction) => void;
  /** Opens a card's article over the window. */
  onOpen: (card: NoteCard) => void;
}

/** A tile of ours among the feed's: an article among the news, a video among the videos. */
export type OurTile =
  | { type: 'ourArticle'; card: OurCard; note: NoteCard }
  | { type: 'ourVideo'; card: OurCard; video: FeedVideo };

/**
 * Our own news in the feed: banners over the whole row, pinned cards before the
 * others, and article and video tiles that go among Mojang's news and the videos. Each has
 * ⋯ → Hide; a card shows only on its systems and not when its condition holds here.
 */
export function useOurCells(
  ours: readonly OurCard[] | null,
  place: OurPlace,
  { onAction, onOpen }: OurActions,
): {
  banners: ReactNode[];
  pinned: ReactNode[];
  tiles: OurTile[];
  /** ⋯ → Hide on a tile of ours. */
  hide: (id: string) => void;
} {
  // Hiding draws the feed again.
  const [, setChanged] = useState(0);
  const t = strings.feed.ours;
  const shown = (ours ?? []).filter((card) => ourShown(card, place));
  const hide = (id: string) => {
    hideNews(id);
    setChanged((n) => n + 1);
  };
  const menuOf = (card: OurCard): MenuItem[] => [
    {
      kind: 'item',
      key: 'hide',
      label: t.hide,
      onSelect: () => {
        hide(card.id);
      },
    },
  ];
  const act = (card: OurCard) =>
    card.action === null || card.button === null
      ? null
      : { action: card.action, label: card.button };
  const more = (card: OurCard) =>
    card.more && card.article
      ? () => {
          onOpen(ourNote(card));
        }
      : null;

  const banners = shown
    .filter((card) => card.mode === 'banner')
    .map((card) => {
      const own = act(card);
      const openMore = more(card);
      const site = siteOf(own?.action ?? null);
      return (
        <NewsBanner
          key={card.id}
          picture={pictureUrl(card.picture)}
          chip={t.chip}
          date={card.date}
          title={card.title}
          text={card.text}
          action={own?.label ?? null}
          site={site}
          siteHint={site === null ? undefined : t.site({ domain: site })}
          more={openMore === null ? null : t.more}
          menu={
            <CardMenu label={strings.feed.itemMenu({ title: card.title })} entries={menuOf(card)} />
          }
          onAction={
            own === null
              ? undefined
              : () => {
                  onAction(card.id, own.action);
                }
          }
          onMore={openMore ?? undefined}
        />
      );
    });

  const pinned = shown
    .filter((card) => card.mode === 'pinned')
    .map((card) => {
      const own = act(card);
      const openMore = more(card);
      const image = pictureUrl(card.picture);
      const tone = card.important ? 'warning' : 'neutral';
      return (
        <Cell key={`ours:${card.id}`}>
          <PersonalFrame
            when=""
            menu={menuOf(card)}
            picture={
              <span className={styles.statusIcon} data-tone={tone} aria-hidden="true">
                <Icon
                  name={card.action === null ? 'sparkles' : ICONS[card.action.kind]}
                  size={22}
                />
              </span>
            }
            title={card.title}
            line={null}
          >
            {card.text !== '' && (
              <p className={styles.note} dir="auto">
                {card.text}
              </p>
            )}
            {image !== null && <img className={styles.shot} src={image} alt="" loading="lazy" />}
            {(own !== null || openMore !== null) && (
              <div className={styles.actions}>
                {own !== null && (
                  <OurButton
                    action={own.action}
                    label={own.label}
                    onPress={() => {
                      onAction(card.id, own.action);
                    }}
                  />
                )}
                {openMore !== null && (
                  <Button variant="ghost" onClick={openMore}>
                    {t.more}
                  </Button>
                )}
              </div>
            )}
          </PersonalFrame>
        </Cell>
      );
    });

  const tiles = shown.flatMap((card): OurTile[] => {
    if (card.mode === 'article') return [{ type: 'ourArticle', card, note: ourNote(card) }];
    const video = card.mode === 'video' ? ourVideo(card) : null;
    return video === null ? [] : [{ type: 'ourVideo', card, video }];
  });

  return { banners, pinned, tiles, hide };
}
