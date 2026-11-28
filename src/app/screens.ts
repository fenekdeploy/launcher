// The screens the rail opens. The launcher takes them all in its one bundle: loading
// them on demand was measured and turned down (each file through the window's protocol
// costs, and a screen first opened waits on React's suspense). The site's demo, loaded
// over the network, builds site/demo/screens.tsx in place of this file
// (vite.demo.config.ts), which loads each screen on its own.
export { AboutView } from './AboutView';
export { AccountView } from '../features/accounts/AccountView';
export { BackupsView } from '../features/backups/BackupsView';
export { DiagnosticsView } from '../features/diagnostics/DiagnosticsView';
export { EarnView } from '../features/earn/EarnView';
export { GalleryView } from '../features/gallery/GalleryView';
export { InstancesView } from '../features/instances/InstancesView';
export { ModsView } from '../features/mods/ModsView';
export { ReviewsView } from '../features/reviews/ReviewsView';
export { ServersView } from '../features/servers/ServersView';
export { SettingsView } from '../features/settings/SettingsView';
export { SkinsView } from '../features/skins/SkinsView';
export { ThemesView } from '../features/themes/ThemesView';
export { WorldsView } from '../features/worlds/WorldsView';
