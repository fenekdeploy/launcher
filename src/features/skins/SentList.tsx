import { useEffect, useState } from 'react';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import type { SentEntry, SkinsProblem } from '../../lib/contracts';
import { ipc, skinsProblem } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { sentListOf, sentOrder, sentProblemText } from './catalogEntries';
import styles from './Skins.module.css';
import { useTextures } from './useTextures';
import { Picture } from './WardrobeCard';

/** Sends that may wait for the moderators at once (the service's MAX_WAITING). */
const WAITING_MAX = 20;

/**
 * What the account sent to the catalog and where each stands; a waiting or
 * shown one can be taken back.
 */
export function SentList({ onBack }: { onBack: () => void }) {
  const c = strings.accounts.skins.catalog;
  const m = c.mine;
  const [list, setList] = useState<SentEntry[] | null>(null);
  const [busy, setBusy] = useState(false);
  usePhoneBack(
    true,
    () => {
      if (busy) return false;
      onBack();
    },
    'subscreen',
  );
  const [problem, setProblem] = useState<SkinsProblem | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let live = true;
    ipc
      .skinsCatalogMine()
      .then((answer: unknown) => {
        if (!live) return;
        const read = sentListOf(answer);
        if (read === null) setProblem('server');
        else setList(read);
      })
      .catch((e: unknown) => {
        if (live) setProblem(skinsProblem(e));
      });
    return () => {
      live = false;
    };
  }, [attempt]);

  const hashes = (list ?? []).flatMap((e) =>
    [e.skin, e.cape].flatMap((t) => (t === null ? [] : [t.hash])),
  );
  const urls = useTextures(hashes);

  const withdraw = (entry: SentEntry) => {
    if (busy) return;
    setBusy(true);
    setProblem(null);
    setDone(null);
    ipc
      .skinsCatalogMine({ action: 'withdraw', id: entry.id })
      .then((answer: unknown) => {
        const read = sentListOf(answer);
        if (read === null) {
          setProblem('server');
          return;
        }
        setList(read);
        setDone(m.withdrawn);
      })
      .catch((e: unknown) => {
        setProblem(skinsProblem(e));
      })
      .finally(() => {
        setBusy(false);
      });
  };

  return (
    <section className={styles.catalog} aria-label={m.label}>
      <div className={styles.catalogTools}>
        <h3 className={styles.sentTitle}>{m.label}</h3>
        <Button size="small" onClick={onBack}>
          {m.back}
        </Button>
      </div>
      <p className={styles.hint}>{m.limit({ count: WAITING_MAX })}</p>
      {list === null && problem === null && <Loading label={m.loading} />}
      {list !== null && list.length === 0 && <p className={styles.hint}>{m.empty}</p>}
      {list !== null && list.length > 0 && (
        <ul className={[styles.grid, styles.catalogGrid].join(' ')}>
          {sentOrder(list).map((entry) => (
            <li key={entry.id} className={styles.card} data-state={entry.state}>
              <span className={styles.cardTry}>
                <span
                  className={[styles.cardPicture, styles.catalogPicture].join(' ')}
                  aria-hidden="true"
                >
                  {entry.skin !== null && (
                    <Picture kind="skin" texture={entry.skin} src={urls.get(entry.skin.hash)} />
                  )}
                  {entry.cape !== null && (
                    <Picture kind="cape" texture={entry.cape} src={urls.get(entry.cape.hash)} />
                  )}
                </span>
                <span className={styles.catalogText}>
                  <span className={styles.cardNameText} dir="auto">
                    {entry.title}
                  </span>
                  <span className={styles.catalogAuthor}>{c.categories[entry.category]}</span>
                  <span className={styles.sentState} data-state={entry.state}>
                    {m.states[entry.state]}
                  </span>
                </span>
              </span>
              {(entry.state === 'waiting' || entry.state === 'shown') && (
                <div className={styles.cardFoot}>
                  <Button
                    size="small"
                    aria-label={m.withdrawAria({ name: entry.title })}
                    aria-disabled={busy || undefined}
                    onClick={() => {
                      withdraw(entry);
                    }}
                  >
                    {m.withdraw}
                  </Button>
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
      {done !== null && (
        <p className={styles.done} role="status">
          {done}
        </p>
      )}
      {problem !== null && (
        <Notice
          tone="warning"
          actions={
            list === null ? (
              <Button
                size="small"
                onClick={() => {
                  setProblem(null);
                  setAttempt((n) => n + 1);
                }}
              >
                {c.retry}
              </Button>
            ) : undefined
          }
        >
          {sentProblemText(problem, 'mine')}
        </Notice>
      )}
    </section>
  );
}
