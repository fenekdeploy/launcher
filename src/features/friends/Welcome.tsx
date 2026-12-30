import { useEffect, useState } from 'react';
import a11y from '../../components/a11y.module.css';
import { Button } from '../../components/Button';
import { Icon, type IconName } from '../../components/Icon';
import { strings } from '../../lib/strings';
import { AddFriend } from './AddFriend';
import { EmoteGlyph } from './EmoteGlyph';
import styles from './Friends.module.css';

const t = strings.friends;

/** The player's own nick, to give to a friend, with Copy. `compact` (the narrow side
 * of the chats) copies with the icon alone, which turns into a tick for a moment. */
export function MyNick({ nick, compact = false }: { nick: string; compact?: boolean }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => {
      setCopied(false);
    }, 1600);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copied]);
  const copy = () => {
    void navigator.clipboard
      .writeText(nick)
      .then(() => {
        setCopied(true);
      })
      .catch(() => undefined);
  };
  return (
    <div className={[styles.myNick, compact && styles.myNickCompact].filter(Boolean).join(' ')}>
      <Icon name="account" size={18} />
      <span className={styles.who}>
        <span className={styles.hint}>{t.yourNick}</span>
        <bdi className={styles.nick} dir="ltr">
          {nick}
        </bdi>
      </span>
      {compact ? (
        <Button
          size="small"
          className={[styles.square, styles.copyMark].join(' ')}
          aria-label={t.copyNickLabel}
          title={copied ? t.copied : t.copyNickLabel}
          data-copied={copied || undefined}
          onClick={copy}
        >
          <Icon name={copied ? 'check' : 'copy'} size={16} />
        </Button>
      ) : (
        <Button size="small" onClick={copy}>
          <Icon name={copied ? 'check' : 'copy'} size={16} />
          {copied ? t.copied : t.copyNick}
        </Button>
      )}
      <span className={a11y.visuallyHidden} role="status">
        {copied ? t.copied : ''}
      </span>
    </div>
  );
}

const BENEFITS: readonly [IconName, keyof typeof t.benefits][] = [
  ['chat', 'chats'],
  ['worlds', 'presence'],
  ['shield', 'safe'],
];

/** What friends give, as three short points. */
function Benefits() {
  return (
    <ul className={styles.benefits}>
      {BENEFITS.map(([icon, key]) => (
        <li key={key} className={styles.benefit}>
          <span className={styles.benefitIcon} aria-hidden="true">
            <Icon name={icon} size={18} />
          </span>
          <span className={styles.who}>
            <span className={styles.benefitTitle}>{t.benefits[key].title}</span>
            <span className={styles.hint}>{t.benefits[key].text}</span>
          </span>
        </li>
      ))}
    </ul>
  );
}

/** Signed out: why to sign in, and the way to Accounts. Someone who came to ask Fenek
 * (`asking`) reads that, not what friends give; `kept`, when their question waits here. */
export function SignedOut({
  asking,
  kept,
  onOpenAccounts,
}: {
  asking: boolean;
  kept: boolean;
  onOpenAccounts: () => void;
}) {
  const ways = (
    <div className={styles.inline}>
      <Button variant="primary" onClick={onOpenAccounts}>
        <Icon name="account" size={18} />
        {t.signIn}
      </Button>
      <Button onClick={onOpenAccounts}>{t.createAccount}</Button>
    </div>
  );
  if (asking)
    return (
      <div className={styles.askFenek}>
        <EmoteGlyph value="fenek_question" size={128} />
        <h3 className={styles.welcomeTitle}>{t.askTitle}</h3>
        <p className={styles.muted}>{kept ? t.askSignedOut : t.askFirst}</p>
        {ways}
      </div>
    );
  return (
    <div className={styles.split}>
      <div className={styles.side}>
        <div className={styles.welcome}>
          <h3 className={styles.welcomeTitle}>{t.signedOutTitle}</h3>
          <p className={styles.muted}>{t.signedOut}</p>
          {ways}
        </div>
      </div>
      <div className={styles.pane}>
        <Benefits />
      </div>
    </div>
  );
}

/**
 * No friends yet: three steps (ask by nick, give your nick, play together in a world)
 * in the conversation pane.
 */
export function FirstFriend({
  nick,
  addFocus,
  onAddFocused,
  onOpenWorlds,
}: {
  nick: string;
  addFocus: boolean;
  onAddFocused: () => void;
  onOpenWorlds: () => void;
}) {
  return (
    <div className={styles.home}>
      <div className={styles.welcome}>
        <h3 className={styles.welcomeTitle}>{t.first.title}</h3>
        <p className={styles.muted}>{t.first.text}</p>
      </div>
      <ol className={styles.steps}>
        <li className={styles.step}>
          <span className={styles.stepNumber} aria-hidden="true">
            1
          </span>
          <div className={styles.stepBody}>
            <AddFriend focusNow={addFocus} onFocused={onAddFocused} />
          </div>
        </li>
        <li className={styles.step}>
          <span className={styles.stepNumber} aria-hidden="true">
            2
          </span>
          <div className={styles.stepBody}>
            <span className={styles.subtitle}>{t.first.give}</span>
            <MyNick nick={nick} />
            <span className={styles.hint}>{t.first.giveHint}</span>
          </div>
        </li>
        <li className={styles.step}>
          <span className={styles.stepNumber} aria-hidden="true">
            3
          </span>
          <div className={styles.stepBody}>
            <span className={styles.subtitle}>{t.first.play}</span>
            <span className={styles.muted}>{t.first.playText}</span>
            <button type="button" className={styles.link} onClick={onOpenWorlds}>
              {t.first.openWorlds}
            </button>
          </div>
        </li>
      </ol>
      <Benefits />
    </div>
  );
}

/** Where chats will be, while there are none: a few empty rows. Decoration only. */
export function GhostRows() {
  return (
    <div className={styles.ghosts}>
      <div aria-hidden="true" className={styles.ghostList}>
        {[0, 1, 2, 3].map((i) => (
          <span key={i} className={styles.ghostRow}>
            <span className={styles.ghostFace} />
            <span className={styles.ghostLines}>
              <span className={styles.ghostLine} />
              <span className={styles.ghostLine} />
            </span>
          </span>
        ))}
      </div>
      <p className={styles.hint}>{t.chatsWillBeHere}</p>
    </div>
  );
}
