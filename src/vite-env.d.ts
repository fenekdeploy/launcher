/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** Set only by the site's demo build (site/scripts/demo.mjs). */
  readonly DEMO_PICTURE_ORIGIN?: string;
  /** The site's demo: where the feed's pictures are (site/scripts/demo-feed.mjs). */
  readonly DEMO_FEED_ORIGIN?: string;
}
