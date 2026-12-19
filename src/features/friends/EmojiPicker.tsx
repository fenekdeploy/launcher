import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { strings } from '../../lib/strings';
import { usePhoneBack } from '../../app/useBackCloses';
import { EmoteGlyph } from './EmoteGlyph';
import {
  ALLOWED_UNICODE_REACTIONS,
  recentEmojis,
  rememberEmoji,
  STICKER_CATEGORIES,
  UNICODE_CATEGORIES,
} from './emotes';
import styles from './Friends.module.css';

const t = strings.friends.emotes;

/**
 * Composer emoji & Fenek sticker picker button + popover (same accessible dialog
 * lifecycle as ShotPicker: Escape returns focus to the button, outside pointer closes).
 * Clicking an emoji inserts it at the cursor while keeping the picker open; clicking
 * one of the 300 Fenek stickers sends it right away.
 */
export function EmojiPicker({
  sending,
  onInsertEmoji,
  onSendSticker,
}: {
  sending: boolean;
  onInsertEmoji: (emoji: string) => void;
  /** Absent where a sticker cannot go (Fenek's chat): only emojis are offered. */
  onSendSticker?: (emoteId: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const panelId = useId();
  const close = useCallback((focusBack: boolean) => {
    setOpen(false);
    if (focusBack) button.current?.focus();
  }, []);

  return (
    <div className={styles.emoteAttach}>
      <Button
        ref={button}
        variant="ghost"
        className={styles.shotAttachButton}
        aria-label={t.open}
        title={t.open}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        onClick={() => {
          setOpen((now) => !now);
        }}
      >
        <Icon name="smile" size={18} />
      </Button>
      {open && (
        <PickerPanel
          id={panelId}
          mode="composer"
          sending={sending}
          anchor={button}
          onClose={close}
          onPickUnicode={(emoji) => {
            rememberEmoji(emoji);
            onInsertEmoji(emoji);
          }}
          onPickSticker={
            onSendSticker === undefined
              ? undefined
              : (id) => {
                  onSendSticker(id);
                  close(false);
                }
          }
        />
      )}
    </div>
  );
}

/**
 * Popover opened from a message's `+` button to react with any of the 70 safe Unicode
 * emojis or any of the 300 Fenek/Minecraft emotes.
 */
export function ReactionPicker({
  anchor,
  onClose,
  onSelect,
}: {
  anchor: React.RefObject<HTMLButtonElement | null>;
  onClose: (focusBack: boolean) => void;
  onSelect: (value: string) => void;
}) {
  const panelId = useId();
  return (
    <PickerPanel
      id={panelId}
      mode="reaction"
      sending={false}
      anchor={anchor}
      onClose={onClose}
      onPickUnicode={(emoji) => {
        onSelect(emoji);
        onClose(true);
      }}
      onPickSticker={(id) => {
        onSelect(id);
        onClose(true);
      }}
    />
  );
}

function PickerPanel({
  id,
  mode,
  sending,
  anchor,
  onClose,
  onPickUnicode,
  onPickSticker,
}: {
  id: string;
  mode: 'composer' | 'reaction';
  sending: boolean;
  anchor: React.RefObject<HTMLButtonElement | null>;
  onClose: (focusBack: boolean) => void;
  onPickUnicode: (emoji: string) => void;
  /** Absent: no stickers, only emojis. */
  onPickSticker: ((emoteId: string) => void) | undefined;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const [tab, setTab] = useState<'stickers' | 'emoji'>(
    onPickSticker === undefined ? 'emoji' : 'stickers',
  );
  const [stickerCat, setStickerCat] = useState(STICKER_CATEGORIES[0]?.id ?? 'fenek');
  const [emojiCat, setEmojiCat] = useState<string>('recent');
  const [recent, setRecent] = useState<string[]>(() => recentEmojis());
  // The phone's Back closes the panel first, not the chat under it.
  usePhoneBack(
    true,
    () => {
      onClose(true);
    },
    'popup',
  );

  useEffect(() => {
    const outside = (event: PointerEvent) => {
      const at = event.target as Node | null;
      if (anchor.current?.contains(at) || panel.current?.contains(at)) return;
      onClose(false);
    };
    document.addEventListener('pointerdown', outside);
    return () => {
      document.removeEventListener('pointerdown', outside);
    };
  }, [anchor, onClose]);

  const currentStickers =
    STICKER_CATEGORIES.find((c) => c.id === stickerCat) ?? STICKER_CATEGORIES[0];
  const currentUnicode =
    mode === 'reaction'
      ? ALLOWED_UNICODE_REACTIONS
      : emojiCat === 'recent'
        ? recent
        : (UNICODE_CATEGORIES.find((c) => c.id === emojiCat)?.items ?? []);

  return (
    <div
      ref={panel}
      id={id}
      className={[styles.emotePicker, mode === 'reaction' ? styles.reactionPicker : '']
        .filter(Boolean)
        .join(' ')}
      role="dialog"
      aria-label={mode === 'reaction' ? t.addReaction : t.open}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.stopPropagation();
          onClose(true);
        }
      }}
    >
      {onPickSticker !== undefined && (
        <div className={styles.emoteModeTabs} role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'stickers'}
            className={styles.emoteModeTab}
            onClick={() => {
              setTab('stickers');
            }}
          >
            <EmoteGlyph value="fenek_happy" size={18} />
            <span>{t.stickersTab}</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'emoji'}
            className={styles.emoteModeTab}
            onClick={() => {
              setTab('emoji');
            }}
          >
            <EmoteGlyph value="😄" size={16} />
            <span>{t.emojiTab}</span>
          </button>
        </div>
      )}

      {tab === 'stickers' ? (
        <>
          <div className={styles.emoteCatStrip} role="tablist">
            {STICKER_CATEGORIES.map((cat) => (
              <button
                key={cat.id}
                type="button"
                role="tab"
                aria-selected={stickerCat === cat.id}
                className={styles.emoteCatBtn}
                onClick={() => {
                  setStickerCat(cat.id);
                }}
              >
                <EmoteGlyph value={cat.icon} size={20} />
              </button>
            ))}
          </div>
          <div className={styles.emotePickerBody}>
            <div className={styles.stickerGrid}>
              {(currentStickers?.items ?? []).map((emoteId) => (
                <button
                  key={emoteId}
                  type="button"
                  className={styles.stickerCell}
                  disabled={sending}
                  aria-label={emoteId.replaceAll('_', ' ')}
                  onClick={() => {
                    onPickSticker?.(emoteId);
                  }}
                >
                  <EmoteGlyph value={emoteId} size={44} />
                </button>
              ))}
            </div>
          </div>
        </>
      ) : (
        <>
          {mode === 'composer' && (
            <div className={styles.emoteCatStrip} role="tablist">
              <button
                type="button"
                role="tab"
                aria-selected={emojiCat === 'recent'}
                aria-label={t.recent}
                className={styles.emoteCatBtn}
                onClick={() => {
                  setEmojiCat('recent');
                }}
              >
                <EmoteGlyph value="🕒" size={16} />
              </button>
              {UNICODE_CATEGORIES.map((cat) => (
                <button
                  key={cat.id}
                  type="button"
                  role="tab"
                  aria-selected={emojiCat === cat.id}
                  className={styles.emoteCatBtn}
                  onClick={() => {
                    setEmojiCat(cat.id);
                  }}
                >
                  <EmoteGlyph value={cat.icon} size={16} />
                </button>
              ))}
            </div>
          )}
          <div className={styles.emotePickerBody}>
            <div className={styles.emojiGrid}>
              {currentUnicode.map((emoji) => (
                <button
                  key={emoji}
                  type="button"
                  className={styles.emojiCell}
                  onClick={() => {
                    if (mode === 'composer') setRecent(rememberEmoji(emoji));
                    onPickUnicode(emoji);
                  }}
                >
                  <EmoteGlyph value={emoji} size={20} />
                </button>
              ))}
            </div>
          </div>
        </>
      )}
    </div>
  );
}
