package to.fenek.launcher.game

import android.graphics.Path

// The touch controls' icons (the «Game» buttons): pixel art on a grid of 16 by 16
// cells, every icon drawn as filled strips of one row. Each strip is three letters, `a`
// for 0: the first cell, the row and how many cells it takes.
internal object TouchIcons {
  const val GRID = 16

  private val RUNS: Map<String, String> =
    mapOf(
      // The library's tile for the movement pad: a stick in its ring.
      "pad" to "fbgdckcdekdececmecbfdgfemfdbgcfggngcbhcfhgnhcbicfignicbjcfjgnjcbkdgkemkdclcmlccmekmednkfog",
      "jump" to "hccgdefegefidgdhgckgddhchhclhchichjchkcdnkdok",
      "sneak" to "jbejcejdejeefgfdhlcidgiibjdfjdbkcekdelidmjcndknecodkoe",
      "sprint" to "bdcidcbediedcfdjfddgdkgdehdlhdeidliddjdkjdckdjkdbldildbmcimc",
      "inventory" to "bbobcobdcfdcjdcndcbecfecjecnecbfobgobhcfhgnhcbicfignicbjobkoblcflcjlcnlcbmcfmcjmcnmcbnoboo",
      "pause" to "ecdkcdeddkddeedkedefdkfdegdkgdehdkhdeidkidejdkjdekdkkdeldkldemdkmdendknd",
      "chat" to "ccmcdmbecnecbfcnfcbgcegbhgbkgbngcbhcehbhhbkhbnhcbicnicbjcnjcbkodlkdmednc",
      "view" to "fdgdekdfclfcbgcggengcahdghenhdaidgienidbjcgjenjcdkclkcdlkfmg",
      "more" to "chchhcmhccichicmic",
      "attack" to "nacmbdlcekdejeeifehgedhcghedigejeekedlgcmdhmdbndincboc",
      "use" to "ibcfcciccfdcidcldcfecieclecffcifclfefgcigclgechcfhcihclhecicfikcjndkmdlmgmigniioe",
      "drop" to "ldcleccfhlfccghlgcchhlhccihliccjhljdckhlkdclhmlbbnoboo",
      "swap" to "lbclcdbdobeolfdlgcdjcckdblobmocnddoc",
      "pick" to "mbbcchlcdcdhlddcehleccfhlfccghlgcchhlhccihlicljcbnoboo",
      "players" to "kbekcekdedefkeedffdgfkgedhfjhgdifjigckhbljbmjbnjboj",
      "screenshot" to "gbefcgcdmbeobfcnfcbgcggengcbhcfhgnhcbicficjicnicbjcfjcjjcnjcbkcfkgnkcblcglenlcbmcnmcbnocom",
      "hide-hud" to
        "bacbbdbcobdbdddodbbebeedoebbfbdffofbbgbggdogbbhbhhdohbbibiidoibbjbjjdojbbkbdkekkdokb" +
          "blbllebmbmmdbnpooc",
      "keyboard" to
        "adqaebpebafbcfcffcifclfcpfbagbpgbahbphbaibcicficiiclicpibajbpjbakbpkbalbeliplbambpmb" +
          "anq",
      "edit" to
        "ebclbcecclccedcldccecgecleccfbhfblfccgbhgblgcchcghclhceiclicejcjjcnjcekcjkbokbelcjlb" +
          "olbemcjmcnmcenclnceocloc",
      "invite" to "dceddeldcdeelecdfelfcigiihicigliccjgljcbkchkclkcblchlcbmchmcbnicog",
      "right-click" to "fbgdcchcgddchdgdechegdfchfgdgchggdhchhgdikdjcljcdkclkcdlcllcdmclmcfngfog",
      "shift-click" to "fbceceddgceicfiegeeheeiejicjjdjkejlfjmgjndjoc",
      "interact" to "jccnccidiieijfgfgckgefhclhcbicfiebjcfjgbkmcllemifngfog",
      // The FPS counter's sign that the phone is hot.
      "thermometer" to "hbcgcbjcbgdbjdbldcgebjebgfbjfblfcggbhgcjgbghbhhcjhblhcgibhicjibgjbhjcjjbfkgeliemienifog",
      // A phone with arcs on its sides, the way it turns.
      "gyro" to "fcgfdbkdbfebkebdfbffbkfbmfbcgbfgbkgbngbchbfhbkhbnhbcibfibkibnibcjbfjbkjbnjbdkbfkbkkbmkbflbhlcklbfmbkmbfng",
      "swim-up" to "hbcgcefdgeeidfdhfckfddgchgclgchhchicblcflelledmcjmcbocfoeloedpcjpc",
      "swim-down" to "bbcfbelbedccjccbecfeeleedfcjfchgchhcdichiclicdjdhjckjdekiflggmehnc",
      "fly-up" to "hbcgcefdgeedjeddfdkfddgclgchicgjefkgeldjlddmdkmddnclnc",
      "fly-down" to "dcclccdddkddeedjedffgggehhcdjcljcdkdkkdeldjldfmggnehoc",
      "dismount" to "lceldemedbfglfebggkgfbhchhfnhcbichiebjchjdbkchkcblchlcbmibni",
      "dpad-up" to "hccgdefegefidgdhgckgddhchhclhchichjchkchlchmchnc",
      "dpad-down" to "hcchdchechfchgchhcdichiclicdjdhjckjdekiflggmehnc",
      "dpad-left" to "gdcfedefddgdchmcimdjdekdfldgmc",
      "dpad-right" to "idciedjfdkgdchmcimkjdjkdildimc",
      "dpad-up-left" to "ccjcdjceecffcgcfgdchcghdcichidcjcijdckcjkdkldlmdmnc",
      "dpad-up-right" to "fcjfdjkeejffigdmgchhdmhcgidmicfjdmjcekdmkcdldcmdcnc",
      "dpad-down-left" to "mcclddkedcfcjfdcgcigdchchhdcicgidcjcfjdckfclecmjcnj",
      "dpad-down-right" to "ccccdddedefdmfcfgdmgcghdmhchidmicijdmjcjkfklefmjfnj",
      "crosshair" to "hbchcchdchechfcbhfkhfbifkifhkchlchmchnchoc",
      // The windows' and the editor's keys.
      "plus" to "hcchdchechfchgchhchichjchkchlchmchncchmcim",
      "minus" to "chmcim",
      "undo" to "fccfdcdecdfcfehffhmgcmhcmicmjcmkcfgcfhchlfhmf",
      "reset" to "fcgfdgdecdfcleclfccgcchcciccjcmgcmhcmicmjcdkcdlclkcllcfmgfngjbcjed",
      "check" to "ndcneclfclgcjhcjichjchkcflcfmcdjcdkcbhcbic",
      "close" to "declecefckfcfgcjgcghehicgjefkcjkcelcklcdmclmc",
      "trash" to "gbegcecdmcemdgcdhcdicdjcdkcdlcdmcdnclgclhclicljclkcllclmclnchgchhchichjchkchlchmcfngfog",
      "back" to "jccjdchechfcfgcfhcficfjchkchlcjmcjnc",
      "next" to "fccfdchechfcjgcjhcjicjjchkchlcfmcfnc",
      "settings" to "dcdddddedbdokhdkidkjdbiogmdgndgodbno",
      // The arrow in the menus: a touchpad with a small arrow, as «Shift click» has an
      // arrow already.
      "pointer" to
        "bcobnobdbodbbeboebbfbofbbgbogbbhbohbbiboibbjbojbbkbokbblbolbbmbom" +
          "bfebffcfgdfhefiffjdfkbilbjme",
      // The gyroscope's choices: while a finger is on the screen, by turning, by tilting.
      "finger" to "gbcfcbfdbfebffbfgbfhbfibicbidbiebifbigbjgclhbmibmjbmkbmlbdiccjbckbdlbdmbenbfoglmblnb",
      "turn" to "gdefebffbfgbfhbfibfjbfkbflbkebkfbkgbkhbkibkjbkkbklbgmebhdbidcgbcjbmhdmidngbnjb",
      "tilt" to "hbghcbmcbgdbldbgeblebgfblfbfgbkgbfhbkhbfibkibejbjjbekbjkbelbjlbdmbimbdnbinbdog",
      // The game screen's link windows (GameLinkSheet): help, the catalog, the phone,
      // the launcher, a copy, sharing, pictures, bringing back, kids mode and a QR code.
      "help" to "fbgecidddkdddedkedkfdjgdihdhidhjdhkdhmdhnd",
      "catalog" to "bbfibfbcbfcbicbmcbbdbfdbidbmdbbebfebiebmebbffiffbhfjhdbibfibiibmibbjbfjbijbmjbbkbfkbikbmkbblfjlenmbonbpob",
      "phone" to "ebiecblcbedbhdcldbeebheclebefbhfclfbegbggelgbehbhhclhbeiblibejbljbekielbhlcllbemi",
      "launcher" to "bbobcbocbbdbodbbeobfbofbbgbogbbhbfhgohbbiboibbjbojbbkbokbblbolbbmo",
      "copy" to "bbjbcbjcbbdbjdbbebfekbfbffbofbbgbfgbogbbhbfhbohbbifoibfjbojbfkbokbflbolbfmk",
      "share" to "kadjbfjcfhdckddfeccfdbgfbhfcidfjchkckkdjlfjmfknd",
      "pictures" to "bcobdbodbbeblecoebbfblfcofbbgbogbbhbghbohbbibfidoibbjbejfljbojbbkbdkkokbblo",
      "restore" to "fbgdcclcccdbndbbeboebbfbhfbofbbgbhgbogbbhbhhdohbbibkiboibajfojbbkdnkbclbmlbfmg",
      "lock" to "fbgecckccedbldbeeblebefblfbcgmchmcifjifcjfjjfckfjkfclmcmm",
      "qr" to "bbfjbfbcbfcbjcbncbbdbddbfdbjdbldbndbbebfebjebnebbffjffbifjicmicbjbfjbkjbbkbdkbfkbjkcmkcblbflbllbbmfjmcmmc",
    )

  /** Every icon's name. */
  val names: Set<String> get() = RUNS.keys

  private val made = HashMap<String, Path>()

  /** The icon's cells in the 16 by 16 grid; an empty path for a name it does not know. */
  fun path(name: String): Path =
    made.getOrPut(name) {
      val path = Path()
      val runs = RUNS[name] ?: return@getOrPut path
      var i = 0
      while (i + 2 < runs.length) {
        val x = (runs[i] - 'a').toFloat()
        val y = (runs[i + 1] - 'a').toFloat()
        val w = (runs[i + 2] - 'a').toFloat()
        path.addRect(x, y, x + w, y + 1, Path.Direction.CW)
        i += 3
      }
      path
    }
}
