// Who changes a shared pack: the owner and up to five co-authors, friends who
// installed the pack by its code. Co-authors may change the pack and update it for
// everyone; only the owner picks them, deletes the pack or revokes its code.
import { type ReactNode, useEffect, useState } from 'react';
import { MoreMenu } from '../../../app/MoreMenu';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import dialog from '../../../components/Dialog.module.css';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { Panel } from '../../../components/Panel';
import type {
  ModsShareAuthor,
  ModsShareAuthorAdded,
  ModsShareAuthors,
  ModsShareMembers,
} from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { onPhone } from '../../instances/onPhone';
import catalog from '../Catalog.module.css';
import s from './ShareAuthors.module.css';
import { Letter } from './ShareSide';

type Friend = ModsShareMembers['friends'][number];

function name(person: ModsShareAuthor): string {
  return person.nick ?? strings.mods.packAuthors.notFriend;
}

function Person({
  person,
  role,
  menu,
}: {
  person: ModsShareAuthor;
  role: string;
  menu: ReactNode;
}) {
  const t = strings.mods.packAuthors;
  return (
    <li className={s.person}>
      <Letter className={s.head} name={person.nick ?? '?'} />
      <span className={s.text}>
        <span>
          <bdi className={s.nick}>{name(person)}</bdi>
          {person.mine && <span className={s.muted}> · {t.you}</span>}
        </span>
        <span className={s.muted}>{role}</span>
      </span>
      {menu}
    </li>
  );
}

/** What a refusal to add `nick` says, or null when they were added. */
function refusal(added: ModsShareAuthorAdded, nick: string, most: number): string | null {
  const t = strings.mods.packAuthors;
  switch (added) {
    case 'added':
      return null;
    case 'notInstalled':
      return t.notInstalled({ nick });
    case 'full':
      return t.full({ most });
    case 'notFriend':
      return t.notAFriend({ nick });
  }
}

/** "Add a co-author": friends who installed the pack, ticked up to the room left. */
function AddDialog({
  code,
  authors,
  onClose,
  onAdded,
}: {
  code: string;
  authors: ModsShareAuthors;
  onClose: () => void;
  onAdded: (added: ModsShareAuthor[]) => void;
}) {
  const t = strings.mods.packAuthors;
  const [friends, setFriends] = useState<Friend[] | 'failed' | null>(null);
  const [picked, setPicked] = useState<string[]>([]);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const room = Math.max(0, authors.most - authors.authors.length);

  useEffect(() => {
    let live = true;
    const taken = new Set([authors.owner.id, ...authors.authors.map((a) => a.id)]);
    ipc.modsShareMembers(code).then(
      (members) => {
        if (live) setFriends(members.friends.filter((f) => !taken.has(f.id)));
      },
      () => {
        if (live) setFriends('failed');
      },
    );
    return () => {
      live = false;
    };
  }, [code, authors]);

  const go = async () => {
    if (friends === null || friends === 'failed') return;
    setWorking(true);
    setError(null);
    const added: ModsShareAuthor[] = [];
    try {
      for (const friend of friends.filter((f) => picked.includes(f.id))) {
        const answer = await ipc.modsShareAuthorAdd(code, friend.id);
        const said = refusal(answer, friend.nick, authors.most);
        if (said !== null) {
          setError(said);
          break;
        }
        added.push({ id: friend.id, nick: friend.nick, mine: false });
      }
    } catch (e: unknown) {
      setError(describeIpcError(e));
    }
    setWorking(false);
    if (added.length > 0) onAdded(added);
    if (added.length === picked.length) onClose();
    else setPicked((now) => now.filter((id) => !added.some((a) => a.id === id)));
  };

  const list = friends !== null && friends !== 'failed' ? friends : [];
  return (
    <Dialog
      title={t.addTitle}
      onClose={working ? () => undefined : onClose}
      closable={!working}
      sheet={onPhone()}
      initialFocus="dialog"
    >
      {friends === null && <p role="status">{strings.mods.code.membersLoading}</p>}
      {friends === 'failed' && <Notice tone="danger">{strings.mods.code.membersFailed}</Notice>}
      {friends !== null && friends !== 'failed' && list.length === 0 && (
        <p className={s.muted}>{t.addNone}</p>
      )}
      {list.length > 0 && (
        <>
          <p className={s.subHead}>{t.addHint}</p>
          <ul className={s.people}>
            {list.map((friend) => {
              const on = picked.includes(friend.id);
              return (
                <li key={friend.id}>
                  <label className={[s.person, s.pick].join(' ')}>
                    <input
                      type="checkbox"
                      checked={on}
                      disabled={working || (!on && picked.length >= room)}
                      onChange={(event) => {
                        const tick = event.target.checked;
                        setPicked((now) =>
                          tick ? [...now, friend.id] : now.filter((id) => id !== friend.id),
                        );
                      }}
                    />
                    <Letter className={s.head} name={friend.nick} />
                    <span className={s.text}>
                      <bdi className={s.nick}>{friend.nick}</bdi>
                      <span className={s.muted}>{friend.current ? t.current : t.old}</span>
                    </span>
                  </label>
                </li>
              );
            })}
          </ul>
          <p className={s.muted}>{t.addNote({ most: authors.most })}</p>
        </>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={dialog.actions}>
        {list.length > 0 && (
          <Button
            variant="primary"
            size="small"
            disabled={working || picked.length === 0}
            onClick={() => {
              void go();
            }}
          >
            {working ? t.adding : t.addGo}
          </Button>
        )}
        <Button size="small" disabled={working} onClick={onClose}>
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}

/** The share screen's panel "Who changes the pack", read once per code. */
export function AuthorsPanel({ code }: { code: string }) {
  const t = strings.mods.packAuthors;
  const [authors, setAuthors] = useState<ModsShareAuthors | null>(null);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    ipc.modsShareAuthors(code).then(
      (found) => {
        if (live) setAuthors(found);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [code]);

  // Nothing to show when the catalog could not say (offline, an old code).
  if (authors === null) return null;
  const owner = authors.me === 'owner';

  const remove = (id: string) => {
    setRemoving(id);
    setError(null);
    ipc.modsShareAuthorRemove(code, id).then(
      () => {
        setRemoving(null);
        setAuthors((now) =>
          now === null ? now : { ...now, authors: now.authors.filter((a) => a.id !== id) },
        );
      },
      (e: unknown) => {
        setRemoving(null);
        setError(describeIpcError(e));
      },
    );
  };

  return (
    <Panel title={t.title} level={3} help={t.help}>
      <ul className={s.people}>
        <Person person={authors.owner} role={t.owner} menu={null} />
        {authors.authors.map((author) => (
          <Person
            key={author.id}
            person={author}
            role={t.author}
            menu={
              owner && (
                <MoreMenu
                  label={t.more({ nick: name(author) })}
                  iconOnly
                  icon={<Icon name="more" size={18} />}
                  caret={false}
                  current={false}
                  buttonClassName={catalog.smallButton}
                  entries={[
                    {
                      kind: 'item',
                      key: 'remove',
                      label: t.remove,
                      danger: true,
                      onSelect: () => {
                        if (removing === null) remove(author.id);
                      },
                    },
                  ]}
                />
              )
            }
          />
        ))}
      </ul>
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {owner && authors.authors.length < authors.most && (
        <div>
          <Button
            size="small"
            onClick={() => {
              setAdding(true);
            }}
          >
            <Icon name="plus" size={16} />
            {t.add}
          </Button>
        </div>
      )}
      {adding && (
        <AddDialog
          code={code}
          authors={authors}
          onClose={() => {
            setAdding(false);
          }}
          onAdded={(added) => {
            setAuthors((now) =>
              now === null ? now : { ...now, authors: [...now.authors, ...added] },
            );
          }}
        />
      )}
    </Panel>
  );
}
