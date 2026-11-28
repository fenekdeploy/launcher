import { useEffect, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { Switch } from '../../../components/Switch';
import btn from '../../../components/Button.module.css';
import forms from '../../../components/forms.module.css';
import type { FavFolder } from '../../../lib/contracts';
import { folderShareBody } from '../../../lib/folderShare';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { sharePageOf, shownShareCode } from '../../../lib/siteLinks';
import { language, strings } from '../../../lib/strings';
import { ShareWithFriends } from '../../friends/ShareWithFriends';
import shareStyles from '../../friends/ShareWithFriends.module.css';
import modsStyles from '../Mods.module.css';
import { takeFavs, useFavs } from './store';
import styles from './Favs.module.css';

/**
 * "Share" of a folder (stage 3): its code, made when the dialog opens, to copy or
 * send to a friend's chat; whether the notes show with it; and "Delete code", which
 * stops it opening at once. The code is live: friends see the folder as it changes.
 */
export function FavShareDialog({ folder, onClose }: { folder: FavFolder; onClose: () => void }) {
  const t = strings.mods.favs;
  const favs = useFavs();
  const coded = favs.codes.find((c) => c.folder === folder.id) ?? null;
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [deleted, setDeleted] = useState(false);
  const [copied, setCopied] = useState<'done' | 'link' | 'failed' | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const asked = useRef(false);

  const ask = (notes: boolean) => {
    setPending(true);
    setError(null);
    ipc
      .modsFavShare(folder.id, notes)
      .then(takeFavs)
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setPending(false);
      });
  };

  // The code is made once, when the dialog opens for a folder that has none.
  useEffect(() => {
    if (asked.current || !favs.signedIn || coded !== null) return;
    asked.current = true;
    ask(false);
  });
  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );

  const copy = (text: string, what: 'done' | 'link') => {
    void navigator.clipboard.writeText(text).then(
      () => {
        setCopied(what);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => {
          setCopied(null);
        }, 2000);
      },
      () => {
        setCopied('failed');
      },
    );
  };

  const remove = (code: string) => {
    if (pending) return;
    setPending(true);
    setError(null);
    ipc
      .modsFavUnshare(code)
      .then((found) => {
        takeFavs(found);
        setDeleted(true);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setPending(false);
      });
  };

  return (
    <Dialog title={t.shareTitle({ name: folder.name })} onClose={onClose}>
      <div className={forms.form}>
        {!favs.signedIn ? (
          <Notice tone="info">{t.shareSignIn}</Notice>
        ) : deleted ? (
          <Notice tone="info">{t.codeDeleted}</Notice>
        ) : coded === null ? (
          error === null && <p role="status">{t.shareMaking}</p>
        ) : (
          <>
            <p className={styles.lead}>{t.shareLead}</p>
            <div className={modsStyles.shareCard}>
              <p className={modsStyles.muted}>{t.shareCode}</p>
              <output className={modsStyles.shareCode} dir="ltr" aria-live="polite">
                {shownShareCode(coded.code)}
              </output>
              <div className={forms.actions}>
                <Button
                  variant="primary"
                  size="small"
                  onClick={() => {
                    copy(shownShareCode(coded.code), 'done');
                  }}
                >
                  <Icon name={copied === 'done' ? 'check' : 'copy'} size={16} />
                  {copied === 'done' ? t.copied : t.copyCode}
                </Button>
                <Button
                  size="small"
                  onClick={() => {
                    copy(sharePageOf(coded.code, language()), 'link');
                  }}
                >
                  <Icon name={copied === 'link' ? 'check' : 'link'} size={16} />
                  {copied === 'link' ? t.copied : t.copyLink}
                </Button>
                <ShareWithFriends
                  labelled
                  className={[btn.button, btn.secondary, btn.small].join(' ')}
                  share={{
                    body: folderShareBody(coded.code),
                    url: sharePageOf(coded.code, language()),
                    name: folder.name,
                    detail: t.inFolder({ count: folder.projects.length }),
                    detailLtr: false,
                    icon: (
                      <span className={shareStyles.groupTile} aria-hidden="true">
                        <Icon name="bookmark" size={16} />
                      </span>
                    ),
                    words: {
                      ...strings.servers.share,
                      button: t.sendToFriend,
                      title: t.sendTitle({ name: folder.name }),
                      lead: t.sendLead,
                      noLauncherHint: t.sendNoLauncher,
                    },
                  }}
                />
              </div>
              {copied === 'failed' && <Notice tone="warning">{t.copyFailed}</Notice>}
            </div>
            <Switch
              label={t.showNotes}
              hint={t.showNotesHint}
              checked={coded.notes}
              pending={pending}
              onChange={(on) => {
                if (!pending) ask(on);
              }}
            />
          </>
        )}
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          {coded !== null && !deleted && (
            <Button
              variant="danger"
              aria-disabled={pending}
              onClick={() => {
                remove(coded.code);
              }}
            >
              <Icon name="trash" size={18} />
              {t.deleteCode}
            </Button>
          )}
          <Button onClick={onClose}>{t.close}</Button>
        </div>
      </div>
    </Dialog>
  );
}
