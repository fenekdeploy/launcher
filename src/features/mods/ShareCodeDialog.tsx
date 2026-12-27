import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Tag } from '../../components/Tag';
import forms from '../../components/forms.module.css';
import type {
  InstanceSummary,
  ModsShare,
  ModsShareMembers,
  ModsVersion,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { readShareCode, sharePageOf } from '../../lib/siteLinks';
import { language, strings } from '../../lib/strings';
import btn from '../../components/Button.module.css';
import { ShareWithFriends } from '../friends/ShareWithFriends';
import shareStyles from '../friends/ShareWithFriends.module.css';
import { PackDialog } from './PackDialog';
import { SharedFileOffer } from './SharedFileOffer';
import { CodeFolder } from './favs/CodeFolder';
import { readShared } from './favs/friends';
import type { FavShared } from '../../lib/contracts';
import styles from './Mods.module.css';
import { gameVersionName } from '../../lib/format';

const t = strings.mods.code;
/** The longest text the code field keeps. */
const MAX_FIELD = 120;

/** Copies text, saying so for two seconds, or that it failed. */
function useCopy(): [string | null, 'failed' | null, (key: string, text: string) => void] {
  const [copied, setCopied] = useState<string | null>(null);
  const [failed, setFailed] = useState<'failed' | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );
  const copy = (key: string, text: string) => {
    void navigator.clipboard.writeText(text).then(
      () => {
        setFailed(null);
        setCopied(key);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => {
          setCopied(null);
        }, 2000);
      },
      () => {
        setFailed('failed');
      },
    );
  };
  return [copied, failed, copy];
}

/** The code, large, with buttons to copy it and its link, and to invite friends. */
export function CodeCard({ code, instance }: { code: string; instance: InstanceSummary }) {
  const [copied, failed, copy] = useCopy();
  const plain = readShareCode(code) ?? code;
  return (
    <div className={styles.shareCard}>
      <p className={styles.muted}>{t.yours}</p>
      <output className={styles.shareCode} dir="ltr" aria-live="polite">
        {code}
      </output>
      <div className={forms.actions}>
        <Button
          variant="primary"
          size="small"
          onClick={() => {
            copy('code', code);
          }}
        >
          <Icon name={copied === 'code' ? 'check' : 'copy'} size={16} />
          {copied === 'code' ? t.copied : t.copyCode}
        </Button>
        <Button
          size="small"
          onClick={() => {
            copy('link', sharePageOf(plain, language()));
          }}
        >
          <Icon name={copied === 'link' ? 'check' : 'link'} size={16} />
          {copied === 'link' ? t.copied : t.copyLink}
        </Button>
        <InviteFriends code={plain} instance={instance} />
      </div>
      {failed !== null && <Notice tone="warning">{t.copyFailed}</Notice>}
    </div>
  );
}

/**
 * "Invite friends" (stage 6): the pack's card goes into a friend's or a
 * group's chat with its code alone, and the friend installs it with one press.
 */
function InviteFriends({ code, instance }: { code: string; instance: InstanceSummary }) {
  return (
    <ShareWithFriends
      labelled
      className={[btn.button, btn.secondary, btn.small, styles.inviteFriends].join(' ')}
      share={{
        send: (room) => ipc.friendsSendPack(room, code),
        url: sharePageOf(code, language()),
        name: instance.displayName,
        detail: strings.loaders.game({ version: gameVersionName(instance.versionId) }),
        detailLtr: false,
        icon: (
          <span className={shareStyles.groupTile} aria-hidden="true">
            <Icon name="boxes" size={16} />
          </span>
        ),
        words: {
          ...strings.servers.share,
          button: t.invite,
          title: t.inviteTitle,
          lead: t.inviteLead,
          noFriends: t.inviteNoFriends,
          noLauncherHint: t.inviteNoLauncherHint,
        },
      }}
    />
  );
}

/**
 * "Installed by" (stage 5): who installed the pack by the code with a launcher
 * account. Friends by nick, with whether they have the version the code leads
 * to, and a button to take them off the list; everyone else only counted.
 */
export function Members({ code }: { code: string }) {
  const [members, setMembers] = useState<ModsShareMembers | 'failed' | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    ipc
      .modsShareMembers(code)
      .then((found) => {
        if (live) setMembers(found);
      })
      .catch(() => {
        if (live) setMembers('failed');
      });
    return () => {
      live = false;
    };
  }, [code]);

  const remove = (id: string) => {
    setRemoving(id);
    setError(null);
    ipc
      .modsShareMemberRemove(code, id)
      .then(() => {
        setMembers((now) =>
          now === null || now === 'failed'
            ? now
            : { ...now, friends: now.friends.filter((f) => f.id !== id) },
        );
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setRemoving(null);
      });
  };

  const others =
    members === null || members === 'failed' ? 0 : members.othersCurrent + members.othersOld;
  return (
    <section className={[styles.changesGroup, styles.members].join(' ')}>
      <h3 className={styles.subTitle}>{t.membersTitle}</h3>
      {members === null && <p role="status">{t.membersLoading}</p>}
      {members === 'failed' && <p className={styles.muted}>{t.membersFailed}</p>}
      {members !== null && members !== 'failed' && (
        <>
          {members.friends.length === 0 && others === 0 && (
            <p className={styles.muted}>{t.membersNone}</p>
          )}
          {members.friends.length > 0 && (
            <ul className={styles.membersList}>
              {members.friends.map((friend) => (
                <li key={friend.id} className={styles.memberRow}>
                  <span className={styles.memberName}>
                    <bdi>{friend.nick}</bdi>
                    <Tag tone={friend.current ? 'success' : 'warning'}>
                      {friend.current ? t.memberCurrent : t.memberOld}
                    </Tag>
                  </span>
                  <Button
                    size="small"
                    disabled={removing !== null}
                    aria-label={t.memberRemoveLabel({ nick: friend.nick })}
                    onClick={() => {
                      remove(friend.id);
                    }}
                  >
                    {t.memberRemove}
                  </Button>
                </li>
              ))}
            </ul>
          )}
          {others > 0 && (
            <p>
              {members.friends.length > 0
                ? t.membersOthers({ count: others, old: members.othersOld })
                : t.membersOnly({ count: others, old: members.othersOld })}
            </p>
          )}
          {(members.friends.length > 0 || others > 0) && (
            <p className={styles.muted}>{t.membersNote}</p>
          )}
        </>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
    </section>
  );
}

/**
 * Installing a pack by its code: a friend's, or one of the account's own
 * from another computer, listed below. The pack goes in as a new
 * installation, the way any modpack of the catalog does.
 */
export function OpenCodeDialog({
  initialCode = null,
  from = null,
  instances = [],
  onClose,
  onInstance,
  onFolder,
}: {
  initialCode?: string | null;
  /** The friend who shared the code in a chat. */
  from?: string | null;
  /** Where a player's own file can go. */
  instances?: readonly InstanceSummary[];
  onClose: () => void;
  onInstance: (instanceId: string) => void;
  /** A favourites folder's code was followed or saved: show that folder. */
  onFolder?: ((folder: string) => void) | undefined;
}) {
  const fieldId = useId();
  const hintId = useId();
  const problemId = useId();
  const [text, setText] = useState(initialCode ?? '');
  const [finding, setFinding] = useState(
    initialCode !== null && readShareCode(initialCode) !== null,
  );
  const [found, setFound] = useState<ModsShare | null>(null);
  const [folder, setFolder] = useState<FavShared | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [mine, setMine] = useState<ModsShare[] | 'signedOut' | null>(null);
  const [forgetting, setForgetting] = useState<string | null>(null);
  const [installing, setInstalling] = useState<{ share: ModsShare; version: ModsVersion } | null>(
    null,
  );
  const latest = useRef(0);

  useEffect(() => {
    let live = true;
    ipc
      .modsShares()
      .then((list) => {
        if (live) setMine(Array.isArray(list) ? list : []);
      })
      .catch(() => {
        if (live) setMine('signedOut');
      });
    return () => {
      live = false;
    };
  }, []);

  /** Asks where `code` leads; only the latest answer counts. */
  const lookUp = (code: string) => {
    const ask = ++latest.current;
    // Packs' and favourites folders' codes are one space: one of them leads on.
    void Promise.allSettled([ipc.modsShared(code), readShared(code, true)])
      .then(([pack, favs]) => {
        if (ask !== latest.current) return;
        if (pack.status === 'fulfilled') setFound(pack.value);
        else if (favs.status === 'fulfilled') setFolder(favs.value);
        else setError(describeIpcError(pack.reason));
      })
      .finally(() => {
        if (ask === latest.current) setFinding(false);
      });
  };
  const find = (raw: string) => {
    const code = readShareCode(raw);
    if (code === null) return;
    setFinding(true);
    setError(null);
    setFound(null);
    setFolder(null);
    lookUp(code);
  };
  // A code from a link is looked up at once; installing stays a press.
  const linkCode = useRef(initialCode === null ? null : readShareCode(initialCode));
  useEffect(() => {
    if (linkCode.current !== null) lookUp(linkCode.current);
  }, []);

  const install = (share: ModsShare) => {
    setError(null);
    // A player's own file has no version in the catalog: its code shows it.
    ipc
      .modsShared(share.code)
      .then(async (full) => {
        if (full.file !== undefined) {
          setFolder(null);
          setFound(full);
          return;
        }
        setInstalling({ share, version: await ipc.modsVersion(share.version) });
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      });
  };
  const forget = (code: string) => {
    setError(null);
    ipc
      .modsUnshare(code)
      .then(() => {
        setForgetting(null);
        setMine((list) => (Array.isArray(list) ? list.filter((s) => s.code !== code) : list));
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      });
  };

  if (installing !== null) {
    return (
      <PackDialog
        title={installing.share.title}
        version={installing.version}
        share={installing.share.code}
        onClose={onClose}
        onDone={onInstance}
      />
    );
  }

  const code = readShareCode(text);
  const typed = text.trim() !== '' && code === null;
  return (
    <Dialog title={t.openTitle} describedBy={hintId} onClose={onClose} wide>
      <p id={hintId} className={styles.muted}>
        {t.openHint}
      </p>
      <form
        className={styles.shareFind}
        onSubmit={(event) => {
          event.preventDefault();
          find(text);
        }}
      >
        <label htmlFor={fieldId}>{t.label}</label>
        <input
          id={fieldId}
          className={[forms.input, styles.shareInput].join(' ')}
          value={text}
          dir="ltr"
          spellCheck={false}
          autoComplete="off"
          autoCapitalize="characters"
          placeholder="K7QM-3XRP"
          aria-invalid={typed || undefined}
          aria-describedby={error === null ? undefined : problemId}
          onChange={(event) => {
            setText(event.currentTarget.value.slice(0, MAX_FIELD));
          }}
        />
        <Button type="submit" size="small" disabled={code === null || finding}>
          <Icon name="search" size={16} />
          {t.find}
        </Button>
      </form>
      {finding && <p role="status">{t.finding}</p>}
      {error !== null && (
        <div id={problemId}>
          <Notice tone="danger">{error}</Notice>
        </div>
      )}
      {found?.file !== undefined && (
        <SharedFileOffer
          key={found.code}
          share={found}
          file={found.file}
          from={from}
          instances={instances}
          onInstalled={(id) => {
            onClose();
            onInstance(id);
          }}
        />
      )}
      {found !== null && found.file === undefined && (
        <div className={styles.shareCard}>
          <p>{t.found({ title: found.title })}</p>
          <div className={forms.actions}>
            <Button
              variant="primary"
              size="small"
              onClick={() => {
                install(found);
              }}
            >
              <Icon name="downloads" size={16} />
              {t.install}
            </Button>
          </div>
        </div>
      )}
      {folder !== null && (
        <CodeFolder
          shared={folder}
          onDone={(id) => {
            onClose();
            onFolder?.(id);
          }}
        />
      )}

      <h3 className={styles.subTitle}>{t.mine}</h3>
      {mine === 'signedOut' ? (
        <p className={styles.muted}>{t.signedOut}</p>
      ) : mine === null ? null : mine.length === 0 ? (
        <p className={styles.muted}>{t.mineEmpty}</p>
      ) : (
        <>
          <p className={styles.muted}>{t.mineHint}</p>
          <ul className={styles.shareList}>
            {mine.map((share) => (
              <li key={share.code} className={styles.shareRow}>
                <span className={styles.shareTitle}>{share.title}</span>
                <bdi dir="ltr" className={styles.shareInline}>
                  {share.code}
                </bdi>
                {forgetting === share.code ? (
                  <span className={styles.shareActions}>
                    <span>{t.forgetConfirm({ code: share.code })}</span>
                    <Button
                      size="small"
                      variant="danger"
                      onClick={() => {
                        forget(share.code);
                      }}
                    >
                      {t.forgetYes}
                    </Button>
                    <Button
                      size="small"
                      onClick={() => {
                        setForgetting(null);
                      }}
                    >
                      {t.cancel}
                    </Button>
                  </span>
                ) : (
                  <span className={styles.shareActions}>
                    <Button
                      size="small"
                      onClick={() => {
                        install(share);
                      }}
                    >
                      {t.install}
                    </Button>
                    <Button
                      size="small"
                      variant="ghost"
                      onClick={() => {
                        setForgetting(share.code);
                      }}
                    >
                      {t.forget}
                    </Button>
                  </span>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
    </Dialog>
  );
}
