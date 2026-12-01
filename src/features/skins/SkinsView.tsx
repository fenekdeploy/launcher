import { useEffect, useState } from 'react';
import type { AppSnapshot, CatalogEntry, PickedTexture } from '../../lib/contracts';
import { ScreenHint } from '../welcome/ScreenHint';
import type { CreateSessionStore } from './createKit';
import { FittingRoom } from './FittingRoom';
import { mcAccountsOf } from './minecraft';
import { onOpenedSkin, takeOpenedSkin } from './openedSkin';
import { Wardrobe } from './Wardrobe';

interface Props {
  snapshot: AppSnapshot;
  createSession?: CreateSessionStore | undefined;
}

/**
 * The Skins tab: the launcher account's wardrobe once it is signed in, and
 * before that a fitting room, whose "Sign in and wear" opens the wardrobe on
 * what was tried.
 */
export function SkinsView({ snapshot, createSession }: Props) {
  const account = snapshot.account.launcherAccount;
  const [handed, setHanded] = useState<PickedTexture | null>(null);
  const [handedEntry, setHandedEntry] = useState<CatalogEntry | null>(null);
  // A skin another app opened on a phone opens the wardrobe on it anew.
  const [opened, setOpened] = useState(0);
  useEffect(() => {
    const take = () => {
      const skin = takeOpenedSkin();
      if (skin === null) return;
      setHandedEntry(null);
      setHanded(skin);
      setOpened((n) => n + 1);
    };
    take();
    return onOpenedSkin(take);
  }, []);
  const nick = account.id !== null && !account.needsSignIn ? account.nick : null;
  const mcAccounts = mcAccountsOf(snapshot.account.accounts);
  const played = snapshot.account.defaultProfile;
  const hint = <ScreenHint screen="skins" onboarding={snapshot.settings.onboarding} />;
  if (nick !== null) {
    return (
      <Wardrobe
        key={`${account.id ?? ''}-${String(opened)}`}
        nick={nick}
        accountId={account.id}
        createSession={createSession}
        hint={hint}
        mcAccounts={mcAccounts}
        played={played}
        picked={handed}
        entry={handedEntry}
        onPickedOpened={() => {
          setHanded(null);
          setHandedEntry(null);
        }}
      />
    );
  }
  return (
    <FittingRoom
      account={account}
      hint={hint}
      mcAccounts={mcAccounts}
      played={played}
      onHandOver={(picked) => {
        setHandedEntry(null);
        setHanded(picked);
      }}
      onHandOverEntry={(entry) => {
        setHanded(null);
        setHandedEntry(entry);
      }}
    />
  );
}
