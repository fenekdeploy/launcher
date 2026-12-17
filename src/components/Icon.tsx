import type { ReactElement } from 'react';
import styles from './Icon.module.css';

// Concept A's icons: simple 24×24 strokes in the text color, drawn for the launcher
//
const paths = {
  feed: (
    <>
      <path d="M16 7h4v11.25c0 .97-.78 1.75-1.75 1.75H5.75C4.78 20 4 19.22 4 18.25V4h12v14M8 8h4M8 12h4M8 16h4" />
    </>
  ),
  home: (
    <>
      <rect x="4" y="4" width="16" height="16" rx="1.75" />
      <path d="M4 10h16M12 4v6M9 16h6" />
    </>
  ),
  mods: (
    <>
      <path d="M5.75 7H9V6a3 3 0 0 1 6 0v1h3.25A1.75 1.75 0 0 1 20 8.75V11h-1a3 3 0 0 0 0 6h1v1.25A1.75 1.75 0 0 1 18.25 20H5.75A1.75 1.75 0 0 1 4 18.25v-9.5A1.75 1.75 0 0 1 5.75 7Z" />
    </>
  ),
  worlds: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M3 12h18M12 3c5 5 5 13 0 18-5-5-5-13 0-18Z" />
    </>
  ),
  skins: (
    <>
      <path d="M8 3.5 4.5 6 3 10l4 2v8.5h10V12l4-2-1.5-4L16 3.5a4 4 0 0 1-8 0Z" />
    </>
  ),
  account: (
    <>
      <circle cx="12" cy="6.5" r="3" />
      <path d="M4 20c0-4 3.5-6.5 8-6.5s8 2.5 8 6.5" />
    </>
  ),
  settings: (
    <>
      <path d="M3.5 7.5h3M11.5 7.5h9M3.5 16.5h9M17.5 16.5h3" />
      <circle cx="9" cy="7.5" r="2.5" />
      <circle cx="15" cy="16.5" r="2.5" />
    </>
  ),
  friends: (
    <>
      <path d="M5.75 4h12.5C19.22 4 20 4.78 20 5.75v9.5c0 .97-.78 1.75-1.75 1.75H9l-5 4V5.75C4 4.78 4.78 4 5.75 4Z" />
      <circle cx="8" cy="10.5" r="1" fill="currentColor" stroke="none" />
      <circle cx="12" cy="10.5" r="1" fill="currentColor" stroke="none" />
      <circle cx="16" cy="10.5" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  downloads: (
    <>
      <path d="M12 3.5v11M7.5 10 12 14.5l4.5-4.5M4 16.5v2.75C4 20.22 4.78 21 5.75 21h12.5c.97 0 1.75-.78 1.75-1.75V16.5" />
    </>
  ),
  more: (
    <>
      <circle cx="5" cy="12" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="12" cy="12" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="19" cy="12" r="1.25" fill="currentColor" stroke="none" />
    </>
  ),
  search: (
    <>
      <circle cx="10.5" cy="10.5" r="7.5" />
      <path d="m16 16 5 5" />
    </>
  ),
  power: (
    <>
      <path d="M12 3v8M6 6.25a8.5 8.5 0 1 0 12 0" />
    </>
  ),
  plus: (
    <>
      <path d="M12 4v16M4 12h16" />
    </>
  ),
  minus: (
    <>
      <path d="M4 12h16" />
    </>
  ),
  expand: (
    <>
      <path d="M15 4h5v5M20 4l-6 6M9 20H4v-5M4 20l6-6" />
    </>
  ),
  play: (
    <>
      <path d="M7 4.5v15l12-7.5Z" />
    </>
  ),
  /** Play of the launch bar alone: a stepped triangle, filled. */
  playStep: (
    <>
      <path d="M4 2h4v2h3v2h3v2h3v2h3v4h-3v2h-3v2h-3v2H8v2H4z" fill="currentColor" stroke="none" />
    </>
  ),
  check: (
    <>
      <path d="M4.5 12 9.5 17 19.5 7" />
    </>
  ),
  up: (
    <>
      <path d="m5.5 15.25 6.5-6.5 6.5 6.5" />
    </>
  ),
  chev: (
    <>
      <path d="M6.5 9 12 14.5 17.5 9" />
    </>
  ),
  chevr: (
    <>
      <path d="M9 6.5 14.5 12 9 17.5" />
    </>
  ),
  down: (
    <>
      <path d="M5.5 8.5 12 15l6.5-6.5" />
    </>
  ),
  pin: (
    <>
      <path d="M8 4h8l-1 6 3 4v2H6v-2l3-4ZM12 16v5" />
    </>
  ),
  users: (
    <>
      <circle cx="8.5" cy="7.5" r="3.5" />
      <path d="M3 20v-1.5a5.5 5.5 0 0 1 11 0V20M16 4a3.5 3.5 0 0 1 0 7M18 14a5.5 5.5 0 0 1 3 5v1" />
    </>
  ),
  sun: (
    <>
      <circle cx="12" cy="12" r="4" />
      <path d="M19.16 14.97 21.01 15.73 M14.97 19.16 15.73 21.01 M9.03 19.16 8.27 21.01 M4.84 14.97 2.99 15.73 M4.84 9.03 2.99 8.27 M9.03 4.84 8.27 2.99 M14.97 4.84 15.73 2.99 M19.16 9.03 21.01 8.27" />
    </>
  ),
  palette: (
    <>
      <path d="M12 3a9 9 0 1 0 0 18h.75a2 2 0 0 0 1.5-3.32A1.75 1.75 0 0 1 15.5 15h2a3.5 3.5 0 0 0 3.5-3.5A8.75 8.75 0 0 0 12 3Z" />
      <circle cx="7.5" cy="11" r="1" fill="currentColor" stroke="none" />
      <circle cx="11" cy="7" r="1" fill="currentColor" stroke="none" />
      <circle cx="16" cy="8.5" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  db: (
    <>
      <path d="M4 6c0-1.66 3.58-3 8-3s8 1.34 8 3-3.58 3-8 3-8-1.34-8-3ZM4 6v12c0 1.66 3.58 3 8 3s8-1.34 8-3V6M4 12c0 1.66 3.58 3 8 3s8-1.34 8-3" />
    </>
  ),
  layers: (
    <>
      <rect x="4" y="4" width="16" height="8" rx="1.75" />
      <path d="M5 16h14M6 20h12" />
    </>
  ),
  map: (
    <>
      <path d="M4 6 9 4l6 2 5-2v14l-5 2-6-2-5 2ZM9 4v14M15 6v14" />
    </>
  ),
  grid: (
    <>
      <rect x="4" y="4" width="6" height="6" rx="1.75" />
      <rect x="14" y="4" width="6" height="6" rx="1.75" />
      <rect x="4" y="14" width="6" height="6" rx="1.75" />
      <rect x="14" y="14" width="6" height="6" rx="1.75" />
    </>
  ),
  list: (
    <>
      <path d="M9 5h11M9 12h11M9 19h11" />
      <circle cx="4" cy="5" r="1" fill="currentColor" stroke="none" />
      <circle cx="4" cy="12" r="1" fill="currentColor" stroke="none" />
      <circle cx="4" cy="19" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  star: (
    <>
      <path d="m12 3.5 2.75 5.75 6.25.75-4.5 4.5 1 6.25-5.5-3-5.5 3 1-6.25L3 10l6.25-.75Z" />
    </>
  ),
  heart: (
    <>
      <path d="M12 20.5 5.25 14C.75 9.5 4.5 3 9 5.25L12 7l3-1.75C19.5 3 23.25 9.5 18.75 14Z" />
    </>
  ),
  eye: (
    <>
      <path d="M3 12c2.5-4 5.5-6.5 9-6.5s6.5 2.5 9 6.5c-2.5 4-5.5 6.5-9 6.5S5.5 16 3 12Z" />
      <circle cx="12" cy="12" r="2.5" />
    </>
  ),
  link: (
    <>
      <path d="M9 15 15 9M9 8l3-3a4.24 4.24 0 0 1 6 6l-2 2M8 11l-2 2a4.24 4.24 0 0 0 6 6l3-3" />
    </>
  ),
  folder: (
    <>
      <path d="M4.75 5h4.5l2 2h8c.97 0 1.75.78 1.75 1.75v9.5c0 .97-.78 1.75-1.75 1.75H4.75C3.78 20 3 19.22 3 18.25V6.75C3 5.78 3.78 5 4.75 5Z" />
    </>
  ),
  refresh: (
    <>
      <path d="M20 8.5C18.6 5.5 15.5 3.5 12 3.5a8.5 8.5 0 1 0 6.01 14.51M20 3.5v5h-5" />
    </>
  ),
  upload: (
    <>
      <path d="M12 15.5V3.5M7 8.5l5-5 5 5M4 16.5v4h16v-4" />
    </>
  ),
  bell: (
    <>
      <path d="M5 16.5h14l-2-3V8a5 5 0 0 0-10 0v5.5zM10 20.5h4" />
    </>
  ),
  bellOff: (
    <>
      <path d="M8.6 5.2A5 5 0 0 1 17 8v4.5l1.5 2.5M6.3 10.5v3l-1.3 3h11M10 20.5h4M3.5 3.5l17 17" />
    </>
  ),
  reply: (
    <>
      <path d="M9.5 14.5 4.5 9.5l5-5" />
      <path d="M19.5 19.5v-5a5 5 0 0 0-5-5h-10" />
    </>
  ),
  x: (
    <>
      <path d="m5.5 5.5 13 13M18.5 5.5l-13 13" />
    </>
  ),
  back: (
    <>
      <path d="M10 5.5 3.5 12l6.5 6.5M3.5 12h17" />
    </>
  ),
  prev: (
    <>
      <path d="m15 5-7 7 7 7" />
    </>
  ),
  next: (
    <>
      <path d="m9 5 7 7-7 7" />
    </>
  ),
  /** The Enter key, as printed on it: a hint beside what Enter does. */
  enter: (
    <>
      <path d="M19 5v6.5a3 3 0 0 1-3 3H6" />
      <path d="m9.5 11-3.5 3.5L9.5 18" />
    </>
  ),
  stop: (
    <>
      <rect x="5" y="5" width="14" height="14" rx="1.75" />
    </>
  ),
  trash: (
    <>
      <path d="M4 7.5h16M8.5 7.5v-4h7v4M6 7.5l1 13h10l1-13M12 12v4.5" />
    </>
  ),
  edit: (
    <>
      <path d="M4 20 5 15 16.5 3.5l4 4L9 19ZM13.5 6.5l4 4" />
    </>
  ),
  copy: (
    <>
      <rect x="8" y="8" width="12" height="12" rx="1.75" />
      <path d="M15.5 4H5.75C4.78 4 4 4.78 4 5.75v9.75" />
    </>
  ),
  filter: (
    <>
      <path d="M4 4.5h16l-6 7v7L10 21v-9.5Z" />
    </>
  ),
  sort: (
    <>
      <path d="M7 3.5v17M3.5 17 7 20.5l3.5-3.5M17 20.5v-17M13.5 7 17 3.5 20.5 7" />
    </>
  ),
  clock: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3.5 2.5" />
    </>
  ),
  shield: (
    <>
      <path d="M12 3.5 20 6v6c0 4.25-3.25 7.25-8 9-4.75-1.75-8-4.75-8-9V6Z" />
    </>
  ),
  shieldCheck: (
    <>
      <path d="M12 3.5 20 6v6c0 4.25-3.25 7.25-8 9-4.75-1.75-8-4.75-8-9V6Z" />
      <path d="m8.75 12.25 2.25 2.25 4.25-4.5" />
    </>
  ),
  verified: (
    <>
      <rect x="3.5" y="3.5" width="17" height="17" rx="1.75" />
      <circle cx="7.75" cy="7.75" r="1" fill="currentColor" stroke="none" />
      <path d="M12.5 7.75h3.75" />
      <path d="m8.5 14.75 2 2 4-4" />
    </>
  ),
  info: (
    <>
      <circle cx="12" cy="12" r="9" />
      <circle cx="12" cy="7.5" r="1" fill="currentColor" stroke="none" />
      <path d="M12 11.5V17" />
    </>
  ),
  help: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M9.5 8.5a2.5 2.5 0 1 1 4 2c-1.5 1-1.5 1.5-1.5 2.5" />
      <circle cx="12" cy="17" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  warn: (
    <>
      <path d="m12 3.5 9 17h-18ZM12 9v4" />
      <circle cx="12" cy="17" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  cape: (
    <>
      <path d="M8 4c0 4 8 4 8 0l4 16c-3 1.5-5 .5-8-.5-3 1-5 2-8 .5Z" />
    </>
  ),
  wand: (
    <>
      <path d="m4 20 10-10M13.5 3.5v4M11.5 5.5h4M19 11.5v4M17 13.5h4" />
    </>
  ),
  sparkles: (
    <>
      <path d="m10 5 2 6 6 2-6 2-2 6-2-6-5-2 5-2ZM19 3v4M17 5h4" />
    </>
  ),
  grip: (
    <>
      <circle cx="9" cy="6" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="15" cy="6" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="9" cy="12" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="15" cy="12" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="9" cy="18" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="15" cy="18" r="1.25" fill="currentColor" stroke="none" />
    </>
  ),
  bookmark: (
    <>
      <path d="M7.75 3.5h8.5c.97 0 1.75.78 1.75 1.75V21l-6-4-6 4V5.25c0-.97.78-1.75 1.75-1.75Z" />
    </>
  ),
  share: (
    <>
      <circle cx="17.5" cy="6" r="3" />
      <circle cx="6" cy="12" r="3" />
      <circle cx="17.5" cy="18" r="3" />
      <path d="m8.66 10.61 6.18-3.22M8.66 13.39l6.18 3.22" />
    </>
  ),
  comment: (
    <>
      <path d="M5.75 4h12.5C19.22 4 20 4.78 20 5.75v9.5c0 .97-.78 1.75-1.75 1.75H9l-5 4V5.75C4 4.78 4.78 4 5.75 4ZM8 9h8" />
    </>
  ),
  inbox: (
    <>
      <path d="M3.5 12.5 6 5h12l2.5 7.5v6a1.75 1.75 0 0 1-1.75 1.75H5.25A1.75 1.75 0 0 1 3.5 18.5ZM3.5 12.5H8l2 3h4l2-3h4.5" />
    </>
  ),
  mail: (
    <>
      <path d="M5.25 5.5h13.5a1.75 1.75 0 0 1 1.75 1.75v9.5a1.75 1.75 0 0 1-1.75 1.75H5.25A1.75 1.75 0 0 1 3.5 16.75v-9.5A1.75 1.75 0 0 1 5.25 5.5ZM4 7l8 6 8-6" />
    </>
  ),
  pause: (
    <>
      <path d="M8 4v16M16 4v16" />
    </>
  ),
  image: (
    <>
      <rect x="4" y="4" width="16" height="16" rx="1.75" />
      <path d="M4 16l5-5 7 9" />
      <circle cx="15.5" cy="8.5" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  crop: (
    <>
      <path d="M7 3v13.25c0 .41.34.75.75.75H21M3 7h13.25c.41 0 .75.34.75.75V21" />
    </>
  ),
  camera: (
    <>
      <path d="M5.25 7h2.5l2-3h4.5l2 3h2.5c.97 0 1.75.78 1.75 1.75v9.5c0 .97-.78 1.75-1.75 1.75H5.25c-.97 0-1.75-.78-1.75-1.75v-9.5C3.5 7.78 4.28 7 5.25 7Z" />
      <circle cx="12" cy="13" r="3.5" />
    </>
  ),
  smile: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M8.5 14.5c1 1.6 2.2 2.2 3.5 2.2s2.5-.6 3.5-2.2" />
      <circle cx="9" cy="10" r="1" fill="currentColor" stroke="none" />
      <circle cx="15" cy="10" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  console: (
    <>
      <rect x="3.5" y="4.5" width="17" height="15" rx="1.75" />
      <path d="M7.5 9 10.5 12l-3 3M14 15h3" />
    </>
  ),
  copies: (
    <>
      <rect x="8" y="8" width="12" height="12" rx="1.75" />
      <path d="M15.5 4H5.75C4.78 4 4 4.78 4 5.75v9.75" />
    </>
  ),
  stethoscope: (
    <>
      <path d="M4 3.5v6a4.5 4.5 0 0 0 9 0v-6M8.5 14v1.5a5 5 0 0 0 10 0V13" />
      <circle cx="18.5" cy="10.5" r="2.5" />
    </>
  ),
  update: (
    <>
      <path d="M4.5 3.5h15M12 20.5V9M7 14l5-5 5 5" />
    </>
  ),
  video: (
    <>
      <rect x="3.5" y="5.5" width="12" height="13" rx="1.75" />
      <path d="m15.5 10 5-3v10l-5-3" />
    </>
  ),
  live: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M5.64 5.64a9 9 0 0 0 0 12.72M18.36 5.64a9 9 0 0 1 0 12.72" />
    </>
  ),
  key: (
    <>
      <circle cx="7.5" cy="15.5" r="4.5" />
      <path d="M10.75 12.25 20 3M15 8l3 3M18 5l2 2" />
    </>
  ),
  import: (
    <>
      <path d="M10 4H5.75A1.75 1.75 0 0 0 4 5.75v12.5A1.75 1.75 0 0 0 5.75 20H10M20 12H10m4-4-4 4 4 4" />
    </>
  ),
  send: (
    <>
      <path d="m3.5 11 17-7.5-7.5 17-2-7.5-7.5-2ZM11 13l9.5-9.5" />
    </>
  ),
  gauge: (
    <>
      <path d="M5.64 19.36a9 9 0 1 1 12.72 0M12 13l4.5-4.5" />
      <circle cx="12" cy="13" r="1.25" fill="currentColor" stroke="none" />
    </>
  ),
  memory: (
    <>
      <rect x="3.5" y="6" width="17" height="11" rx="1.75" />
      <path d="M8 10v3m8-3v3M7 17v3m5-3v3m5-3v3" />
    </>
  ),
  java: (
    <>
      <path d="M4 9.5h12v5.5a6 6 0 0 1-12 0ZM16 10h1.5a3 3 0 0 1 0 6H16M8 3v2.5M12 3v2.5" />
    </>
  ),
  wrench: (
    <>
      <path d="M14 3.5a5.5 5.5 0 0 0-4.5 8L4 17a2.5 2.5 0 0 0 3.5 3.5l5.5-5.5a5.5 5.5 0 0 0 7.5-5V8L17 11l-4-4 3-3.5Z" />
    </>
  ),
  books: (
    <>
      <path d="M4 20V4h5.5v16M9.5 20V7H15v13M15 20V5h5v15ZM4 20h16" />
    </>
  ),
  gear: (
    <>
      <polygon points="10.32,5.72 12.00,3.25 14.26,3.55 15.25,6.37 16.60,7.40 19.58,7.63 20.45,9.74 18.50,12.00 18.28,13.68 19.58,16.38 18.19,18.19 15.25,17.63 13.68,18.28 12.00,20.75 9.74,20.45 8.75,17.63 7.40,16.60 4.42,16.38 3.55,14.26 5.50,12.00 5.72,10.32 4.42,7.62 5.81,5.81 8.75,6.37" />
      <circle cx="12" cy="12" r="2.5" />
    </>
  ),
  compass: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M15.5 8.5 14 14l-5.5 1.5L10 10Z" />
    </>
  ),
  mountains: (
    <>
      <path d="m3.5 20 6-14 6 14Zm10.25-4.08L17 10l3.5 10h-5" />
    </>
  ),
  paw: (
    <>
      <path d="M12 12c-2.25 0-5.25 3.5-5.5 5.75-.25 2 1.25 2.75 3 2.25a8.75 8.75 0 0 1 5 0c1.75.5 3.25-.25 3-2.25C17.25 15.5 14.25 12 12 12Z" />
      <circle cx="5" cy="9" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="9" cy="5" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="15" cy="5" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="19" cy="9" r="1.25" fill="currentColor" stroke="none" />
    </>
  ),
  sword: (
    <>
      <path d="m8 13 8.5-8.5 4-1-1 4L11 16M5.5 10.5l8 8M9.5 14.5 4 20" />
    </>
  ),
  armchair: (
    <>
      <path d="M7 12V5.75C7 4.78 7.78 4 8.75 4h6.5C16.22 4 17 4.78 17 5.75V12M3.5 10v7.25c0 .97.78 1.75 1.75 1.75h13.5c.97 0 1.75-.78 1.75-1.75V10M3.5 14.5h17M7 19v2M17 19v2" />
    </>
  ),
  apple: (
    <>
      <path d="M12 8c-2.75-2-7-1.5-7 3.5 0 4 2.5 9 5 9 1 0 1.25-.5 2-.5s1 .5 2 .5c2.5 0 5-5 5-9 0-5-4.25-5.5-7-3.5ZM12 8c0-3 1.5-4.5 4-5" />
    </>
  ),
  chest: (
    <>
      <rect x="4" y="5" width="16" height="15" rx="1.75" />
      <path d="M4 11h6M14 11h6M10 9h4v6h-4Z" />
    </>
  ),
  cart: (
    <>
      <path d="M4 5h16l-2 7H6Z" />
      <circle cx="8" cy="16" r="1.5" />
      <circle cx="16" cy="16" r="1.5" />
      <path d="M3 21h18" />
    </>
  ),
  sliders: (
    <>
      <path d="M5 3V5M5 9v11.5M12 3.5V14M12 18v2.5M19 3.5V8M19 12v8.5" />
      <circle cx="5" cy="7" r="2" />
      <circle cx="12" cy="16" r="2" />
      <circle cx="19" cy="10" r="2" />
    </>
  ),
  server: (
    <>
      <rect x="3.5" y="3.5" width="17" height="17" rx="1.75" />
      <circle cx="7.75" cy="7.75" r="1" fill="currentColor" stroke="none" />
      <path d="M12.5 7.75h3.75" />
      <circle cx="7.75" cy="16.25" r="1" fill="currentColor" stroke="none" />
      <path d="M3.5 12h17M12.5 16.25h3.75" />
    </>
  ),
  chat: (
    <>
      <path d="M13 8V5.75C13 4.78 12.22 4 11.25 4h-6C4.28 4 3.5 4.78 3.5 5.75V15L7 12.5M12.75 9h6c.97 0 1.75.78 1.75 1.75V21L17 18.5h-4.25c-.97 0-1.75-.78-1.75-1.75v-6C11 9.78 11.78 9 12.75 9Z" />
    </>
  ),
  die: (
    <>
      <rect x="4" y="4" width="16" height="16" rx="1.75" />
      <circle cx="8" cy="8" r="1" fill="currentColor" stroke="none" />
      <circle cx="12" cy="12" r="1" fill="currentColor" stroke="none" />
      <circle cx="16" cy="16" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  cube: (
    <>
      <path d="M12 3 20 7.5v9L12 21l-8-4.5v-9ZM4 7.5l8 4.5 8-4.5M12 12v9" />
    </>
  ),
  shapes: (
    <>
      <circle cx="7" cy="7" r="4" />
      <rect x="12.5" y="12.5" width="8.5" height="8.5" rx="1.75" />
    </>
  ),
  castle: (
    <>
      <path d="M4 20V4h4v4h8V4h4v16h-5v-4a3 3 0 0 0-6 0v4Z" />
    </>
  ),
  letters: (
    <>
      <path d="M4 6h10M4 12h7M4 18h10M19.5 4v16" />
    </>
  ),
  pointer: (
    <>
      <path d="m6 4 5.5 15 2.2-6.3L20 10.5Z" />
      <path d="m14.5 14.5 4.5 4.5" />
    </>
  ),
  ghost: (
    <>
      <path d="M5 20V11a7 7 0 0 1 14 0v9l-3.5-2-3.5 2-3.5-2Z" />
      <circle cx="9" cy="11" r="1" fill="currentColor" stroke="none" />
      <circle cx="15" cy="11" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  moon: (
    <>
      <path d="M20 14.5A8.5 8.5 0 0 1 9.5 4 8.5 8.5 0 1 0 20 14.5Z" />
    </>
  ),
  sunHalf: (
    <>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 8v8 M19.16 14.97 21.01 15.73 M14.97 19.16 15.73 21.01 M14.97 4.84 15.73 2.99 M19.16 9.03 21.01 8.27" />
    </>
  ),
  cloud: (
    <>
      <path d="M7 19a4 4 0 0 1-.5-7.97C6.75 7.75 9 5.5 12 5.5s5.25 2.25 5.5 5.53A4 4 0 0 1 17 19Z" />
    </>
  ),
  offline: (
    <>
      <path d="M4 9q8-7 16 0M7 13q5-4 10 0M4 4l16 16" />
      <circle cx="12" cy="18" r="1.25" fill="currentColor" stroke="none" />
    </>
  ),
  checklist: (
    <>
      <path d="M4 7 6.5 9.5 11 5M15 7.5h5M4 16 6.5 18.5 11 14M15 16.5h5" />
    </>
  ),
  flame: (
    <>
      <path d="M12.5 3c.5 5 5.5 6 6 11.5.5 4-2.5 6.5-6.5 6.5s-7-2.5-6.5-6.5C6 11 8 9 10 7.5c-.5 3 1.5 4 2.5 4.5 1.5-2.5 1-5.5 0-9Z" />
    </>
  ),
  boxes: (
    <>
      <path d="M8 12V4h8v8M4 12h16v8H4ZM12 12v8" />
    </>
  ),
  feather: (
    <>
      <path d="M7 17c-1.5-4 .5-10.5 13-13-.5 9.5-7 14.5-13 13ZM4 20 15 9" />
    </>
  ),
  island: (
    <>
      <path d="M3.5 13.5h17L16 17h-2l-2 4-2-4H8ZM14.5 13.5V9.5M11.5 9.5h6l-3-6Z" />
    </>
  ),
  tent: (
    <>
      <path d="m10.5 3.5 10 17h-17l10-17M8.5 20.5 12 14l3.5 6.5" />
    </>
  ),
  house: (
    <>
      <path d="M3.5 11.5 12 4l8.5 7.5M5.5 10v10h13V10M10 20v-6h4v6" />
    </>
  ),
  // GTA RP in the rail: a car seen from the front.
  car: (
    <>
      <path d="M5 11 7 5h10l2 6M6 18v3M18 18v3" />
      <rect x="3.5" y="11" width="17" height="7" rx="1.75" />
      <circle cx="7.5" cy="14.5" r="1" fill="currentColor" stroke="none" />
      <circle cx="16.5" cy="14.5" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  gamepad: (
    <>
      <path d="M8 6.5h8c2.5 0 3.5 2 4 4.5l.75 4.5c.5 3-2 4.25-4 2.25L14.5 15h-5l-2.25 2.75c-2 2-4.5.75-4-2.25L4 11c.5-2.5 1.5-4.5 4-4.5Z" />
      <path d="M8 9.5v4M6 11.5h4" />
      <circle cx="16.5" cy="10.5" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  jump: (
    <>
      <path d="M4 12c1-6 8-8.5 14-5M15 3.5 18.5 7 15 9.5M3.5 20h6v-3M14.5 16h6v-3" />
    </>
  ),
  bulb: (
    <>
      <path d="M8 16v-1.5a6.5 6.5 0 1 1 8 0V16ZM9 20h6" />
    </>
  ),
  animated: (
    <>
      <rect x="7" y="4.5" width="14" height="15" rx="1.75" />
      <path d="M11 8.5 17 12l-6 3.5zM3 7v10" />
    </>
  ),
  // A computer among the account's devices.
  computer: (
    <>
      <rect x="3.5" y="4.5" width="17" height="11.5" rx="1.75" />
      <path d="M9 20h6M12 16v4" />
    </>
  ),
  // Voice calls with friends.
  phone: (
    <>
      <path d="M7 3.5h1.5a1.5 1.5 0 0 1 1.43 1.05l.82 2.62a1.5 1.5 0 0 1-.55 1.67L8.75 9.9a12 12 0 0 0 5.35 5.35l1.06-1.45a1.5 1.5 0 0 1 1.67-.55l2.62.82a1.5 1.5 0 0 1 1.05 1.43V17a3 3 0 0 1-3.33 3A15.5 15.5 0 0 1 4 6.83 3 3 0 0 1 7 3.5Z" />
    </>
  ),
  // Discord's own mark (Simple Icons, CC0): a link to our server carries their logo,
  // as Discord's brand guidelines ask.
  discord: (
    <path
      fill="currentColor"
      stroke="none"
      d="M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z"
    />
  ),
  // Reddit's own mark (Simple Icons, CC0), shown beside the About link to r/FenekLauncher.
  reddit: (
    <path
      fill="currentColor"
      stroke="none"
      d="M12 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0zm5.01 4.744c.688 0 1.25.561 1.25 1.249a1.25 1.25 0 0 1-2.498.056l-2.597-.547-.8 3.747c1.824.07 3.48.632 4.674 1.488.308-.309.73-.491 1.207-.491.968 0 1.754.786 1.754 1.754 0 .716-.435 1.333-1.01 1.614a3.111 3.111 0 0 1 .042.52c0 2.694-3.13 4.87-7.004 4.87-3.874 0-7.004-2.176-7.004-4.87 0-.183.015-.366.043-.534A1.748 1.748 0 0 1 4.028 12c0-.968.786-1.754 1.754-1.754.463 0 .898.196 1.207.49 1.207-.883 2.878-1.43 4.744-1.487l.885-4.182a.342.342 0 0 1 .14-.197.35.35 0 0 1 .238-.042l2.906.617a1.214 1.214 0 0 1 1.108-.701zM9.25 12C8.561 12 8 12.562 8 13.25c0 .687.561 1.248 1.25 1.248.687 0 1.248-.561 1.248-1.249 0-.688-.561-1.249-1.249-1.249zm5.5 0c-.687 0-1.248.561-1.248 1.25 0 .687.561 1.248 1.249 1.248.688 0 1.249-.561 1.249-1.249 0-.687-.562-1.249-1.25-1.249zm-5.466 3.99a.327.327 0 0 0-.231.094.33.33 0 0 0 0 .463c.842.842 2.484.913 2.961.913.477 0 2.105-.056 2.961-.913a.361.361 0 0 0 .029-.463.33.33 0 0 0-.464 0c-.547.533-1.684.73-2.512.73-.828 0-1.979-.196-2.512-.73a.326.326 0 0 0-.232-.095z"
    />
  ),
  hangup: (
    <>
      <path d="M3.5 12.5c4.75-6.5 12.25-6.5 17 0l-1.75 4-4-1.5v-3a8 8 0 0 0-5.5 0v3l-4 1.5Z" />
    </>
  ),
  mic: (
    <>
      <rect x="9" y="3.5" width="6" height="10.5" rx="3" />
      <path d="M5 10.5V11a7 7 0 0 0 14 0v-.5M12 18v3m-3 0h6" />
    </>
  ),
  micOff: (
    <>
      <rect x="9" y="3.5" width="6" height="10.5" rx="3" />
      <path d="M5 10.5V11a7 7 0 0 0 14 0v-.5M12 18v3m-3 0h6" />
      <path d="M4 4 20 20" />
    </>
  ),
  headphones: (
    <>
      <path d="M4 15v-3a8 8 0 0 1 16 0v3" />
      <rect x="4" y="13.5" width="4" height="7" rx="1.75" />
      <rect x="16" y="13.5" width="4" height="7" rx="1.75" />
    </>
  ),
  headphonesOff: (
    <>
      <path d="M4 15v-3a8 8 0 0 1 16 0v3" />
      <rect x="4" y="13.5" width="4" height="7" rx="1.75" />
      <rect x="16" y="13.5" width="4" height="7" rx="1.75" />
      <path d="M4 4l16 16" />
    </>
  ),
  volume: (
    <>
      <path d="M3.5 9h4L12 4.5v15L7.5 15h-4ZM16.5 8.5a5 5 0 0 1 0 7" />
    </>
  ),
  // The creator program: a coin before another.
  coins: (
    <>
      <circle cx="9" cy="12" r="6" />
      <path d="M17 6c5 2.5 5 9.5 0 12" />
      <path d="M9 9v6" />
    </>
  ),
  wallet: (
    <>
      <path d="M19.5 8H5.75a2.25 2.25 0 0 1 0-4.5H17M3.5 5.75V18.5a2 2 0 0 0 2 2h14V8M15.5 12h4v4h-4a2 2 0 0 1 0-4Z" />
    </>
  ),
  // The skin editor's tools (stage 4), drawn for its mockup in the same strokes.
  eraser: (
    <>
      <path d="M8.5 20.5h12M4.6 14.9l9.2-9.2a2 2 0 0 1 2.8 0l3.7 3.7a2 2 0 0 1 0 2.8L12 20.5H8.4l-3.8-3.8a1.3 1.3 0 0 1 0-1.8ZM9 10.5l6.5 6.5" />
    </>
  ),
  bucket: (
    <>
      <path d="m5 11 7-7 8 8-7 7a2 2 0 0 1-2.8 0L5 13.8a2 2 0 0 1 0-2.8ZM5 12h15M20.5 16.5s1.5 1.8 1.5 3a1.5 1.5 0 0 1-3 0c0-1.2 1.5-3 1.5-3Z" />
    </>
  ),
  picker: (
    <>
      <path d="m14 6 4 4M3.5 20.5l1.5-.5 9.5-9.5-2-2L3 18l.5 2.5ZM13 7.5l3.5-3.5a2.1 2.1 0 0 1 3 3L16 10.5" />
    </>
  ),
  mirror: (
    <>
      <path d="M12 3v18" strokeDasharray="2 2" />
      <path d="M9 7 4 12l5 5V7ZM15 7l5 5-5 5V7Z" />
    </>
  ),
  undo: (
    <>
      <path d="M9 14 4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H11" />
    </>
  ),
  redo: (
    <>
      <path d="m15 14 5-5-5-5M20 9H9.5a5.5 5.5 0 0 0 0 11H13" />
    </>
  ),
} satisfies Record<string, ReactElement>;

export type IconName = keyof typeof paths;

interface IconProps {
  name: IconName;
  /** Pixels; the icon is square. */
  size?: number;
  /** An arrow that points along the text: turned round in a right-to-left language. */
  mirror?: boolean;
  /** A disclosure arrow: it turns over while the button around it is open
   * (aria-expanded), and back as it closes. */
  turns?: boolean;
  className?: string | undefined;
}

/** A decorative icon: always hidden from assistive technology, the text next to it names the action. */
export function Icon({ name, size = 20, mirror = false, turns = false, className }: IconProps) {
  return (
    <svg
      className={[styles.icon, mirror && styles.mirror, turns && styles.turns, className]
        .filter(Boolean)
        .join(' ')}
      viewBox="0 0 24 24"
      width={size}
      height={size}
      aria-hidden="true"
      focusable="false"
    >
      {paths[name]}
    </svg>
  );
}
