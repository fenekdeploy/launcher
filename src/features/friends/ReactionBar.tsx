import { useCallback, useRef, useState } from 'react';
import { Icon } from '../../components/Icon';
import type { MessageReaction } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { onPhone } from '../../lib/phone';
import { EmoteGlyph } from './EmoteGlyph';
import { ReactionPicker } from './EmojiPicker';
import { QUICK_REACTIONS, isEmoteId } from './emotes';
import styles from './Friends.module.css';

const t = strings.friends.emotes;
const ta = strings.friends.actions;

/** Sizes in the quick bar: a Fenek picture has room around its art, so it is drawn larger
 * than an emoji to look the same size; a phone's bar is larger for a finger. */
function quickSize(emoji: string): number {
  const phone = onPhone();
  if (isEmoteId(emoji)) return phone ? 26 : 22;
  return phone ? 20 : 17;
}

/**
 * Floating quick-reaction and message-action bar shown on hover/focus of a chat
 * message, plus `+` to pick any of the 70 safe Unicode emojis or 300 Fenek emotes.
 */
export function QuickReactionBar({
  onReact,
  onReply,
  onEdit,
  onDelete,
}: {
  onReact: (emoji: string) => void;
  onReply?: (() => void) | undefined;
  onEdit?: (() => void) | undefined;
  onDelete?: (() => void) | undefined;
}) {
  const [moreOpen, setMoreOpen] = useState(false);
  const moreRef = useRef<HTMLButtonElement>(null);
  const close = useCallback((focusBack: boolean) => {
    setMoreOpen(false);
    if (focusBack) moreRef.current?.focus();
  }, []);
  const hasActions = onReply !== undefined || onEdit !== undefined || onDelete !== undefined;

  return (
    <div
      className={styles.quickBar}
      data-open={moreOpen ? 'true' : undefined}
      role="toolbar"
      aria-label={t.quickReactions}
    >
      {QUICK_REACTIONS.map((emoji) => (
        <button
          key={emoji}
          type="button"
          className={styles.quickBtn}
          aria-label={emoji}
          onClick={() => {
            onReact(emoji);
          }}
        >
          <EmoteGlyph value={emoji} size={quickSize(emoji)} />
        </button>
      ))}
      <span className={styles.quickSep} aria-hidden="true" />
      <button
        ref={moreRef}
        type="button"
        className={styles.quickBtn}
        aria-label={t.moreReactions}
        title={t.moreReactions}
        aria-haspopup="dialog"
        aria-expanded={moreOpen}
        onClick={() => {
          setMoreOpen((now) => !now);
        }}
      >
        +
      </button>
      {hasActions && <span className={styles.quickSep} aria-hidden="true" />}
      {onReply !== undefined && (
        <button
          type="button"
          className={styles.quickBtn}
          aria-label={ta.reply}
          title={ta.reply}
          onClick={onReply}
        >
          <Icon name="reply" size={14} />
        </button>
      )}
      {onEdit !== undefined && (
        <button
          type="button"
          className={styles.quickBtn}
          aria-label={ta.edit}
          title={ta.edit}
          onClick={onEdit}
        >
          <Icon name="edit" size={14} />
        </button>
      )}
      {onDelete !== undefined && (
        <button
          type="button"
          className={[styles.quickBtn, styles.quickBtnDanger].join(' ')}
          aria-label={ta.delete}
          title={ta.delete}
          onClick={onDelete}
        >
          <Icon name="trash" size={14} />
        </button>
      )}
      {moreOpen && <ReactionPicker anchor={moreRef} onClose={close} onSelect={onReact} />}
    </div>
  );
}

/**
 * Reaction chips displayed beneath a message bubble or sticker. Clicking a chip toggles
 * the current player's reaction; hovering shows who reacted.
 */
export function ReactionBar({
  reactions,
  meId,
  canReact,
  nickOf,
  onReact,
}: {
  reactions: readonly MessageReaction[];
  meId: string | undefined;
  canReact: boolean;
  nickOf: (id: string) => string;
  onReact: (emoji: string) => void;
}) {
  if (reactions.length === 0) return null;
  return (
    <div className={styles.reactions}>
      {reactions.map((group) => {
        const active = meId !== undefined && group.users.includes(meId);
        const who = group.users.map(nickOf).join(', ');
        return (
          <button
            key={group.emoji}
            type="button"
            className={styles.reactChip}
            data-active={active ? 'true' : undefined}
            aria-pressed={active}
            disabled={!canReact}
            title={who}
            aria-label={`${group.emoji} (${String(group.users.length)}): ${who}`}
            onClick={() => {
              onReact(group.emoji);
            }}
          >
            <EmoteGlyph value={group.emoji} size={17} />
            <span>{group.users.length}</span>
          </button>
        );
      })}
    </div>
  );
}
