import '@testing-library/jest-dom/vitest';
import { cleanup, configure } from '@testing-library/react';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach } from 'vitest';
import { forgetAppInfo } from '../app/useAppInfo';
import { forgetBack } from '../app/useBackCloses';
import { forgetCutHeads } from '../components/cutHeads';
import { forgetMicrosoftHeads } from '../features/accounts/useMicrosoftHeads';
import { forgetCloset, forgetProfileRooms } from '../features/accounts/useProfile';
import { forgetFeed } from '../features/feed/feedMemory';
import { forgetServerAds } from '../features/feed/useServerAds';
import { forgetPopularPacks } from '../features/instances/packsMemory';
import { forgetPlans } from '../features/instances/usePlanEstimate';
import { forgetVersionList } from '../features/instances/useNewInstallation';
import { forgetChats } from '../features/friends/chatMemory';
import { forgetFriendsView } from '../features/friends/useFriends';
import { forgetVoice } from '../features/voice/useVoice';
import { forgetCatalog } from '../features/mods/catalogMemory';
import { forgetCollections } from '../features/mods/collections';
import { forgetReleases } from '../features/mods/gameVersions';
import { forgetDecoded } from '../features/skins/decoded';
import { forgetOwnSkin } from '../features/skins/useOwnSkin';
import { forgetTextures } from '../features/skins/useTextures';
import { forgetSettingsDefaults } from '../lib/useSettingsDefaults';
import { forgetUnsaved } from '../lib/unsaved';
import { firstScreenDrawn } from '../lib/ipc';

// On CI's shared machines (vite.config.ts) a screen can take longer than the 1 s
// findBy/waitFor default to settle.
// Tests draw no first screen of the whole window: what waits for it goes at once (ipc.ts).
firstScreenDrawn();

if (import.meta.env.CI) configure({ asyncUtilTimeout: 10_000 });

afterEach(() => {
  cleanup();
  clearMocks();
  // A drop test points at its field (fileDrop.ts).
  Reflect.deleteProperty(document, 'elementFromPoint');
  // The catalog and the feed keep their place for the run; every test starts afresh.
  forgetAppInfo();
  forgetBack();
  forgetCatalog();
  forgetUnsaved();
  forgetSettingsDefaults();
  forgetCollections();
  forgetReleases();
  forgetFeed();
  forgetServerAds();
  forgetPopularPacks();
  forgetPlans();
  forgetVersionList();
  // So are the heads and the own skin.
  forgetCutHeads();
  forgetMicrosoftHeads();
  forgetOwnSkin();
  forgetTextures();
  forgetDecoded();
  // And what Accounts and the friends sheet read last.
  forgetCloset();
  forgetProfileRooms();
  forgetFriendsView();
  forgetVoice();
  forgetChats();
});
