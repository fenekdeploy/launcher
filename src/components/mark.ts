import { createContext } from 'react';
import inlineMark from '../../shared/brand/mark.svg?inline';

/**
 * Where the product's mark (shared/brand/mark.svg, written by scripts/app-icon.mjs) is
 * read from: inside the bundle by default; the site gives its own file's address, so
 * its pages do not carry the picture.
 */
export const MarkContext = createContext<string>(inlineMark);
