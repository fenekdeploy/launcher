/**
 * The phone game's own touch buttons, as Screenshots shows them on a phone in
 * place of F2, F1 and F5: the strips of `TouchIcons.kt` on a grid of 16 by 16,
 * three letters each (first cell, row, length; `a` is 0). touchRuns.test.ts keeps them
 * the same as the game's.
 */
export const TOUCH_RUNS = {
  screenshot:
    'gbefcgcdmbeobfcnfcbgcggengcbhcfhgnhcbicficjicnicbjcfjcjjcnjcbkcfkgnkcblcglenlcbmcnmcbnocom',
  'hide-hud':
    'bacbbdbcobdbdddodbbebeedoebbfbdffofbbgbggdogbbhbhhdohbbibiidoibbjbjjdojbbkbdkekkdokb' +
    'blbllebmbmmdbnpooc',
  view: 'fdgdekdfclfcbgcggengcahdghenhdaidgienidbjcgjenjcdkclkcdlkfmg',
} as const;

export type TouchGlyphName = keyof typeof TOUCH_RUNS;
