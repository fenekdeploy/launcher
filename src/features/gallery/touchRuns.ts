/**
 * The phone game's own touch buttons: what Screenshots shows on a phone in place
 * of F2, F1 and F5 and what the pictures of a layout show: the strips of
 * `TouchIcons.kt` on a grid of 16 by 16, three letters each (first cell, row, length; `a`
 * is 0). touchRuns.test.ts keeps them the same as the game's.
 */
export const TOUCH_RUNS = {
  jump: 'hccgdefegefidgdhgckgddhchhclhchichjchkcdnkdok',
  sprint: 'bdcidcbediedcfdjfddgdkgdehdlhdeidliddjdkjdckdjkdbldildbmcimc',
  sneak: 'jbejcejdejeefgfdhlcidgiibjdfjdbkcekdelidmjcndknecodkoe',
  attack: 'nacmbdlcekdejeeifehgedhcghedigejeekedlgcmdhmdbndincboc',
  use: 'ibcfcciccfdcidcldcfecieclecffcifclfefgcigclgechcfhcihclhecicfikcjndkmdlmgmigniioe',
  inventory:
    'bbobcobdcfdcjdcndcbecfecjecnecbfobgobhcfhgnhcbicfignicbjobkoblcflcjlcnlcbmcfmcjmcnmcbnoboo',
  pause: 'ecdkcdeddkddeedkedefdkfdegdkgdehdkhdeidkidejdkjdekdkkdeldkldemdkmdendknd',
  chat: 'ccmcdmbecnecbfcnfcbgcegbhgbkgbngcbhcehbhhbkhbnhcbicnicbjcnjcbkodlkdmednc',
  view: 'fdgdekdfclfcbgcggengcahdghenhdaidgienidbjcgjenjcdkclkcdlkfmg',
  more: 'chchhcmhccichicmic',
  'dpad-up': 'hccgdefegefidgdhgckgddhchhclhchichjchkchlchmchnc',
  'dpad-down': 'hcchdchechfchgchhcdichiclicdjdhjckjdekiflggmehnc',
  'dpad-left': 'gdcfedefddgdchmcimdjdekdfldgmc',
  'dpad-right': 'idciedjfdkgdchmcimkjdjkdildimc',
  pick: 'mbbcchlcdcdhlddcehleccfhlfccghlgcchhlhccihlicljcbnoboo',
  swap: 'lbclcdbdobeolfdlgcdjcckdblobmocnddoc',
  drop: 'ldcleccfhlfccghlgcchhlhccihliccjhljdckhlkdclhmlbbnoboo',
  players: 'kbekcekdedefkeedffdgfkgedhfjhgdifjigckhbljbmjbnjboj',
  screenshot:
    'gbefcgcdmbeobfcnfcbgcggengcbhcfhgnhcbicficjicnicbjcfjcjjcnjcbkcfkgnkcblcglenlcbmcnmcbnocom',
  'hide-hud':
    'bacbbdbcobdbdddodbbebeedoebbfbdffofbbgbggdogbbhbhhdohbbibiidoibbjbjjdojbbkbdkekkdokbblbllebmbmmdbnpooc',
  gyro: 'fcgfdbkdbfebkebdfbffbkfbmfbcgbfgbkgbngbchbfhbkhbnhbcibfibkibnibcjbfjbkjbnjbdkbfkbkkbmkbflbhlcklbfmbkmbfng',
  catalog:
    'bbfibfbcbfcbicbmcbbdbfdbidbmdbbebfebiebmebbffiffbhfjhdbibfibiibmibbjbfjbijbmjbbkbfkbikbmkbblfjlenmbonbpob',
} as const;

export type TouchGlyphName = keyof typeof TOUCH_RUNS;

/** An icon's strips as rows of its cells: where each starts, its row and its length. */
export function touchStrips(name: TouchGlyphName): { x: number; y: number; w: number }[] {
  const runs = TOUCH_RUNS[name];
  const cell = (at: number) => runs.charCodeAt(at) - 97;
  const strips = [];
  for (let i = 0; i + 2 < runs.length; i += 3) {
    strips.push({ x: cell(i), y: cell(i + 1), w: cell(i + 2) });
  }
  return strips;
}
