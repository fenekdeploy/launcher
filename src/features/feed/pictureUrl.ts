/**
 * A picture name the feed may use: its article pictures, video previews
 * (upright ones of Shorts too), stream previews and channel pictures.
 */
const PICTURE =
  /^(?:img\/[0-9a-f]{64}|y[ts]\/[A-Za-z0-9_-]{11}|t[wa]\/[a-z0-9_]{3,25}|ya\/UC[A-Za-z0-9_-]{22})\.jpg$/;

/** The site's demo only: each picture's file on the site, named by its content
 * (site/demo/main.tsx fills it from the build's data). */
export const demoFeedPictures = new Map<string, string>();

/**
 * Address of a feed picture on the `feed:` protocol that Rust serves; null for
 * anything that is not one of the feed's picture names.
 */
export function pictureUrl(path: string | null): string | null {
  if (path === null || !PICTURE.test(path)) return null;
  // The site's demo has copies of them on the site (site/scripts/demo-feed.mjs).
  const demo = import.meta.env.DEMO_FEED_ORIGIN;
  if (demo !== undefined) {
    const file = demoFeedPictures.get(path);
    return file === undefined ? null : `${demo}${file}`;
  }
  // Tauri serves custom protocols as http://<name>.localhost on Windows and Android.
  const agent = navigator.userAgent;
  return agent.includes('Windows') || agent.includes('Android')
    ? `http://feed.localhost/${path}`
    : `feed://localhost/${path}`;
}
