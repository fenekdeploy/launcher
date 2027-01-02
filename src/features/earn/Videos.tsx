// Earn, stage 2: the cabinet's videos. The link for descriptions with
// its copy button, the player's channels (linked quietly: the first checked
// video with the player's link in its description or title links its channel),
// the videos with their state, window and money, adding a video and asking for
// a new check, and the next step at the top.
import { useEffect, useId, useState, type SyntheticEvent } from 'react';
import { Button } from '../../components/Button';
import forms from '../../components/forms.module.css';
import { Icon } from '../../components/Icon';
import { RefreshButton } from '../../components/RefreshButton';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { ProgressBar } from '../../components/ProgressBar';
import { Tag, type TagTone } from '../../components/Tag';
import type {
  EarnCabinet,
  EarnPlatform,
  EarnVideo,
  EarnVideoDone,
  EarnVideoState,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { shortWhen } from '../../lib/time';
import { putEarn } from './earnStore';
import { kindName } from './kinds';
import { levelText } from './level';
import { usd } from './money';
import styles from './Earn.module.css';

/** The platforms' own names; they are not translated. */
const PLATFORM_NAMES: Record<EarnPlatform, string> = {
  youtube: 'YouTube',
  vk: 'VK',
  twitch: 'Twitch',
  telegram: 'Telegram',
  vkpost: 'VK',
  rutube: 'Rutube',
  twitchclip: 'Twitch',
};
const DAY = 86_400;
/** The longest link the core sends. */
const MAX_LINK = 500;

const TONES: Record<EarnVideoState, TagTone> = {
  checking: 'outline',
  counting: 'success',
  fix: 'warning',
  review: 'warning',
  rejected: 'neutral',
  closed: 'neutral',
};

function when(at: number): string {
  return shortWhen(new Date(at * 1000).toISOString(), { time: 'always' });
}

function now(): number {
  return Math.floor(Date.now() / 1000);
}

/** What the player reads about a video's problem, or nothing. */
function problemText(video: EarnVideo): string | null {
  const p = strings.earn.videos.problem;
  if (video.state === 'review') return p.review;
  switch (video.problem) {
    case 'link-channel':
      return p.linkChannel;
    case 'no-link':
      return p.noLink;
    case 'two-links':
      return p.twoLinks;
    case 'too-many-channels':
      return p.tooManyChannels;
    case 'gone':
      return p.gone;
    case 'not-yours':
      return p.notYours;
    case 'forwarded':
      return p.forwarded;
    case 'before-joining':
      return p.beforeJoining;
    case 'window-over':
      return video.state === 'rejected' ? p.windowOver : null;
    case 'not-joined':
      return p.notJoined;
    default:
      return video.state === 'checking' ? p.checking : null;
  }
}

/** What a video request came to, as one line; null when it worked. */
function doneText(done: EarnVideoDone): string | null {
  const d = strings.earn.videos.done;
  switch (done.result) {
    case 'done':
      return null;
    case 'wait':
      return d.wait({ time: isolate(when(done.retryAt)) });
    case 'signedOut':
    case 'signInAgain':
      return strings.earn.signInAgain;
    default:
      return d[done.result];
  }
}

/** The next thing the player should do, above everything else. */
export function NextStep({ cabinet }: { cabinet: EarnCabinet }) {
  const t = strings.earn.next;
  const fix = cabinet.videos.filter((v) => v.state === 'fix').length;
  if (cabinet.status === 'blocked') return null;
  if (fix > 0) {
    return (
      <Notice tone="warning">
        <p>{t.fix({ count: fix })}</p>
      </Notice>
    );
  }
  if (cabinet.videos.length === 0) {
    return (
      <Notice tone="info">
        <p>{t.addVideo}</p>
      </Notice>
    );
  }
  return null;
}

/** The line for descriptions, with its copy button. */
export function LinkPanel({ link }: { link: string }) {
  const t = strings.earn.link;
  const [copied, setCopied] = useState(false);
  const line = `${t.prefix} ${link}`;
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => {
      setCopied(false);
    }, 1600);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copied]);
  return (
    <Panel title={t.title}>
      <p className={styles.muted}>{t.text}</p>
      <div className={styles.copyLine}>
        <code className={styles.code}>
          <bdi>{t.prefix}</bdi> <bdi dir="ltr">{link}</bdi>
        </code>
        <Button
          size="small"
          onClick={() => {
            void navigator.clipboard
              .writeText(line)
              .then(() => {
                setCopied(true);
              })
              .catch(() => undefined);
          }}
        >
          <Icon name={copied ? 'check' : 'copy'} size={16} />
          {copied ? t.copied : t.copy}
        </Button>
      </div>
    </Panel>
  );
}

/** The player's channels, linked quietly by the link in their videos. */
export function ChannelsPanel({ cabinet }: { cabinet: EarnCabinet }) {
  const t = strings.earn.channels;
  return (
    <Panel title={t.title} count={cabinet.channels.length}>
      {cabinet.channels.length === 0 ? (
        <p className={styles.muted}>{t.noneQuiet}</p>
      ) : (
        <ul className={styles.coins}>
          {cabinet.channels.map((channel) => (
            <li key={`${channel.platform}-${String(channel.linked)}`} className={styles.coin}>
              <span>
                <strong>{PLATFORM_NAMES[channel.platform]}</strong>{' '}
                {channel.title !== '' && <bdi>{channel.title}</bdi>}
              </span>
              <span className={styles.small}>{when(channel.linked)}</span>
            </li>
          ))}
        </ul>
      )}
      {cabinet.channels.length > 0 && <p className={styles.small}>{t.quiet}</p>}
    </Panel>
  );
}

function VideoRow({
  video,
  windowDays,
  onRecheck,
}: {
  video: EarnVideo;
  windowDays: number;
  onRecheck: (id: number) => Promise<void>;
}) {
  const t = strings.earn.videos;
  const problem = problemText(video);
  const canRecheck = video.state === 'fix' || video.state === 'checking';
  const waitUntil = video.recheckAt !== null && video.recheckAt > now() ? video.recheckAt : null;
  const level = video.level !== undefined && video.level !== null ? levelText(video.level) : null;
  const left =
    video.state === 'counting' && video.windowEnd !== null
      ? Math.max(0, Math.ceil((video.windowEnd - now()) / DAY))
      : null;
  return (
    <li className={styles.video}>
      <div className={styles.videoHead}>
        <span className={styles.videoTitle}>
          <bdi>
            {video.title !== ''
              ? video.title
              : t.untitled({ platform: PLATFORM_NAMES[video.platform] })}
          </bdi>
        </span>
        <Tag tone={TONES[video.state]}>{t.state[video.state]}</Tag>
      </div>
      <p className={styles.small}>
        {video.kind !== undefined && video.kind !== ''
          ? kindName(video.kind)
          : PLATFORM_NAMES[video.platform]}{' '}
        · {t.views({ count: video.views })} ·{' '}
        {t.earned({ amount: isolate(usd(video.earnedMicro)) })}
      </p>
      {level !== null && <p className={styles.muted}>{level}</p>}
      {left !== null && (
        <div className={styles.window}>
          <ProgressBar value={windowDays - left} max={windowDays} label={t.window} />
          <span className={styles.small}>{t.daysLeft({ days: left })}</span>
        </div>
      )}
      {problem !== null && <p className={styles.muted}>{problem}</p>}
      {video.note !== '' && <p className={styles.muted}>{t.note({ note: isolate(video.note) })}</p>}
      {canRecheck && waitUntil !== null && (
        <p className={styles.muted}>{t.done.wait({ time: isolate(when(waitUntil)) })}</p>
      )}
      <div className={styles.actions}>
        <Button
          size="small"
          variant="ghost"
          onClick={() => {
            void ipc.earnOpenVideo(video.platform, video.url).catch(() => undefined);
          }}
        >
          <Icon name="video" size={16} />
          {t.open}
        </Button>
        {canRecheck && waitUntil === null && (
          <RefreshButton
            kind="check"
            size="small"
            label={t.recheck}
            onRefresh={() => onRecheck(video.id)}
          />
        )}
      </div>
    </li>
  );
}

/** The player's videos, with the form to add one. */
export function VideosPanel({ cabinet, windowDays }: { cabinet: EarnCabinet; windowDays: number }) {
  const t = strings.earn.videos;
  const inputId = useId();
  const hintId = useId();
  const [url, setUrl] = useState('');
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<string | null>(null);
  const blocked = cabinet.status === 'blocked';
  const act = async (call: () => Promise<EarnVideoDone>, after?: () => void) => {
    setBusy(true);
    setSaid(null);
    let done: EarnVideoDone;
    try {
      done = await call();
    } catch {
      done = { result: 'unreachable' };
    }
    setBusy(false);
    if (done.result === 'done') {
      putEarn(done.view);
      after?.();
    } else {
      setSaid(doneText(done));
    }
  };
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    const typed = url.trim();
    if (typed === '' || busy) return;
    void act(
      () => ipc.earnAddVideo(typed),
      () => {
        setUrl('');
      },
    );
  };
  return (
    <Panel title={t.title} count={cabinet.videos.length}>
      <form className={styles.addVideo} onSubmit={submit}>
        <label htmlFor={inputId} className={styles.addLabel}>
          {t.addLabel}
        </label>
        <div className={styles.addRow}>
          <input
            id={inputId}
            className={forms.input}
            type="url"
            inputMode="url"
            dir="ltr"
            spellCheck={false}
            autoComplete="off"
            maxLength={MAX_LINK}
            placeholder="https://youtu.be/…"
            value={url}
            disabled={blocked}
            aria-describedby={hintId}
            onChange={(event) => {
              setUrl(event.target.value);
            }}
          />
          <Button type="submit" variant="primary" disabled={blocked || busy || url.trim() === ''}>
            <Icon name="plus" size={16} />
            {t.add}
          </Button>
        </div>
        <p id={hintId} className={styles.small}>
          {t.addHint}
        </p>
      </form>
      {said !== null && (
        <Notice tone="warning">
          <p>{said}</p>
        </Notice>
      )}
      {cabinet.videos.length === 0 ? (
        <p className={styles.muted}>{t.empty}</p>
      ) : (
        <ul className={styles.videos}>
          {cabinet.videos.map((video) => (
            <VideoRow
              key={video.id}
              video={video}
              windowDays={windowDays}
              onRecheck={(id) => act(() => ipc.earnRecheck(id))}
            />
          ))}
        </ul>
      )}
    </Panel>
  );
}
