// The source catalog (`en`), the source of every other one (src/lib/strings.ts). The site's
// demo builds an outline of it in place of this file (vite.demo.config.ts): the keys
// and which texts take values, so that a visitor reading another language does not load
// the source texts too; `full` loads them when the source language is chosen.
import english from './messages/en.json';

export default english;

/** The whole catalog: here it is already the one above. */
export const full = () => Promise.resolve(english);
