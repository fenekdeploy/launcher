package to.fenek.launcher.game;

// A QR code of a web link for the game screen's kids-mode window (GameLinkSheet: a
// parent opens the link on their own phone). Byte mode, error correction level L,
// versions 1 to 10 (up to 271 bytes): the game screen has no QR library and needs no
// more. Written from the QR code standard (ISO/IEC 18004); checked against the core's
// qrcodegen in the container. Plain Java, no Android: the module grid only.
final class QrCode {
  static final int MAX_VERSION = 10;
  // Level L, per version 1 to 10: error correction codewords per block, and blocks.
  private static final int[] ECC_PER_BLOCK = {-1, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18};
  private static final int[] BLOCKS = {-1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4};

  private final int size;
  private final boolean[][] dark;
  private final boolean[][] function;
  final int mask;

  private QrCode(int version, byte[] codewords, int forcedMask) {
    size = version * 4 + 17;
    dark = new boolean[size][size];
    function = new boolean[size][size];
    drawFunctionPatterns(version);
    drawCodewords(codewords);
    int chosen = forcedMask;
    if (chosen < 0) {
      int least = Integer.MAX_VALUE;
      for (int m = 0; m < 8; m++) {
        applyMask(m);
        drawFormatBits(m);
        int penalty = penalty();
        if (penalty < least) {
          least = penalty;
          chosen = m;
        }
        applyMask(m);
      }
    }
    mask = chosen;
    applyMask(mask);
    drawFormatBits(mask);
  }

  int size() {
    return size;
  }

  boolean dark(int x, int y) {
    return x >= 0 && y >= 0 && x < size && y < size && dark[y][x];
  }

  /** The code of `data`, or null when it is longer than version 10 holds. */
  static QrCode encode(byte[] data) {
    return encode(data, -1);
  }

  static QrCode encode(byte[] data, int forcedMask) {
    for (int version = 1; version <= MAX_VERSION; version++) {
      int capacityBits = dataCodewords(version) * 8;
      int countBits = version < 10 ? 8 : 16;
      int used = 4 + countBits + data.length * 8;
      if (data.length < (1 << countBits) && used <= capacityBits) {
        return new QrCode(version, withEcc(version, dataBytes(data, countBits, capacityBits)), forcedMask);
      }
    }
    return null;
  }

  // The data codewords: mode, count, the bytes, the terminator and padding.
  private static byte[] dataBytes(byte[] data, int countBits, int capacityBits) {
    Bits bits = new Bits(capacityBits);
    bits.add(0b0100, 4);
    bits.add(data.length, countBits);
    for (byte b : data) bits.add(b & 0xFF, 8);
    bits.add(0, Math.min(4, capacityBits - bits.length));
    bits.add(0, (8 - bits.length % 8) % 8);
    for (int pad = 0xEC; bits.length < capacityBits; pad ^= 0xEC ^ 0x11) bits.add(pad, 8);
    return bits.bytes();
  }

  private static final class Bits {
    final byte[] out;
    int length;

    Bits(int capacity) {
      out = new byte[capacity / 8];
    }

    void add(int value, int count) {
      for (int i = count - 1; i >= 0; i--) {
        if (((value >>> i) & 1) != 0) out[length >>> 3] |= (byte) (0x80 >>> (length & 7));
        length++;
      }
    }

    byte[] bytes() {
      return out;
    }
  }

  private static int rawModules(int version) {
    int result = (16 * version + 128) * version + 64;
    if (version >= 2) {
      int align = version / 7 + 2;
      result -= (25 * align - 10) * align - 55;
      if (version >= 7) result -= 36;
    }
    return result;
  }

  private static int dataCodewords(int version) {
    return rawModules(version) / 8 - ECC_PER_BLOCK[version] * BLOCKS[version];
  }

  // The blocks with their error correction, interleaved.
  private static byte[] withEcc(int version, byte[] data) {
    int blocks = BLOCKS[version];
    int eccLength = ECC_PER_BLOCK[version];
    int raw = rawModules(version) / 8;
    int shortBlocks = blocks - raw % blocks;
    int shortLength = raw / blocks;
    byte[] divisor = divisor(eccLength);
    byte[][] all = new byte[blocks][];
    for (int i = 0, k = 0; i < blocks; i++) {
      int length = shortLength - eccLength + (i < shortBlocks ? 0 : 1);
      byte[] part = new byte[length];
      System.arraycopy(data, k, part, 0, length);
      k += length;
      byte[] ecc = remainder(part, divisor);
      byte[] block = new byte[shortLength + 1];
      System.arraycopy(part, 0, block, 0, length);
      System.arraycopy(ecc, 0, block, block.length - eccLength, eccLength);
      all[i] = block;
    }
    byte[] result = new byte[raw];
    int at = 0;
    for (int i = 0; i < all[0].length; i++) {
      for (int j = 0; j < blocks; j++) {
        if (i != shortLength - eccLength || j >= shortBlocks) result[at++] = all[j][i];
      }
    }
    return result;
  }

  private static byte[] divisor(int degree) {
    byte[] result = new byte[degree];
    result[degree - 1] = 1;
    int root = 1;
    for (int i = 0; i < degree; i++) {
      for (int j = 0; j < degree; j++) {
        result[j] = (byte) multiply(result[j] & 0xFF, root);
        if (j + 1 < degree) result[j] ^= result[j + 1];
      }
      root = multiply(root, 0x02);
    }
    return result;
  }

  private static byte[] remainder(byte[] data, byte[] divisor) {
    byte[] result = new byte[divisor.length];
    for (byte b : data) {
      int factor = (b ^ result[0]) & 0xFF;
      System.arraycopy(result, 1, result, 0, result.length - 1);
      result[result.length - 1] = 0;
      for (int i = 0; i < result.length; i++) result[i] ^= (byte) multiply(divisor[i] & 0xFF, factor);
    }
    return result;
  }

  // In GF(2^8) modulo x^8 + x^4 + x^3 + x^2 + 1.
  private static int multiply(int x, int y) {
    int z = 0;
    for (int i = 7; i >= 0; i--) {
      z = (z << 1) ^ ((z >>> 7) * 0x11D);
      z ^= ((y >>> i) & 1) * x;
    }
    return z;
  }

  private void set(int x, int y, boolean on) {
    dark[y][x] = on;
    function[y][x] = true;
  }

  private void drawFunctionPatterns(int version) {
    for (int i = 0; i < size; i++) {
      set(6, i, i % 2 == 0);
      set(i, 6, i % 2 == 0);
    }
    finder(3, 3);
    finder(size - 4, 3);
    finder(3, size - 4);
    int[] at = alignmentPositions(version);
    for (int i = 0; i < at.length; i++) {
      for (int j = 0; j < at.length; j++) {
        boolean corner = (i == 0 && j == 0) || (i == 0 && j == at.length - 1) || (i == at.length - 1 && j == 0);
        if (!corner) alignment(at[i], at[j]);
      }
    }
    drawFormatBits(0);
    if (version >= 7) {
      int rem = version;
      for (int i = 0; i < 12; i++) rem = (rem << 1) ^ ((rem >>> 11) * 0x1F25);
      int bits = version << 12 | rem;
      for (int i = 0; i < 18; i++) {
        boolean on = ((bits >>> i) & 1) != 0;
        int a = size - 11 + i % 3;
        int b = i / 3;
        set(a, b, on);
        set(b, a, on);
      }
    }
  }

  private void finder(int x, int y) {
    for (int dy = -4; dy <= 4; dy++) {
      for (int dx = -4; dx <= 4; dx++) {
        int distance = Math.max(Math.abs(dx), Math.abs(dy));
        int xx = x + dx, yy = y + dy;
        if (xx >= 0 && xx < size && yy >= 0 && yy < size) set(xx, yy, distance != 2 && distance != 4);
      }
    }
  }

  private void alignment(int x, int y) {
    for (int dy = -2; dy <= 2; dy++) {
      for (int dx = -2; dx <= 2; dx++) set(x + dx, y + dy, Math.max(Math.abs(dx), Math.abs(dy)) != 1);
    }
  }

  private int[] alignmentPositions(int version) {
    if (version == 1) return new int[0];
    int count = version / 7 + 2;
    int step = (version * 4 + count * 2 + 1) / (count * 2 - 2) * 2;
    int[] result = new int[count];
    result[0] = 6;
    for (int i = count - 1, position = size - 7; i >= 1; i--, position -= step) result[i] = position;
    return result;
  }

  // Level L is 01 in the format bits.
  private void drawFormatBits(int mask) {
    int data = 1 << 3 | mask;
    int rem = data;
    for (int i = 0; i < 10; i++) rem = (rem << 1) ^ ((rem >>> 9) * 0x537);
    int bits = (data << 10 | rem) ^ 0x5412;
    for (int i = 0; i <= 5; i++) set(8, i, bit(bits, i));
    set(8, 7, bit(bits, 6));
    set(8, 8, bit(bits, 7));
    set(7, 8, bit(bits, 8));
    for (int i = 9; i < 15; i++) set(14 - i, 8, bit(bits, i));
    for (int i = 0; i < 8; i++) set(size - 1 - i, 8, bit(bits, i));
    for (int i = 8; i < 15; i++) set(8, size - 15 + i, bit(bits, i));
    set(8, size - 8, true);
  }

  private static boolean bit(int value, int i) {
    return ((value >>> i) & 1) != 0;
  }

  private void drawCodewords(byte[] data) {
    int i = 0;
    for (int right = size - 1; right >= 1; right -= 2) {
      if (right == 6) right = 5;
      for (int vert = 0; vert < size; vert++) {
        for (int j = 0; j < 2; j++) {
          int x = right - j;
          boolean upward = ((right + 1) & 2) == 0;
          int y = upward ? size - 1 - vert : vert;
          if (!function[y][x] && i < data.length * 8) {
            dark[y][x] = bit(data[i >>> 3], 7 - (i & 7));
            i++;
          }
        }
      }
    }
  }

  private void applyMask(int mask) {
    for (int y = 0; y < size; y++) {
      for (int x = 0; x < size; x++) {
        boolean invert;
        switch (mask) {
          case 0: invert = (x + y) % 2 == 0; break;
          case 1: invert = y % 2 == 0; break;
          case 2: invert = x % 3 == 0; break;
          case 3: invert = (x + y) % 3 == 0; break;
          case 4: invert = (x / 3 + y / 2) % 2 == 0; break;
          case 5: invert = x * y % 2 + x * y % 3 == 0; break;
          case 6: invert = (x * y % 2 + x * y % 3) % 2 == 0; break;
          default: invert = ((x + y) % 2 + x * y % 3) % 2 == 0; break;
        }
        if (invert && !function[y][x]) dark[y][x] = !dark[y][x];
      }
    }
  }

  // Runs of five or more alike, 2 by 2 blocks and the balance of dark and light; any
  // mask reads, this only picks a clearer one.
  private int penalty() {
    int result = 0;
    for (int line = 0; line < 2; line++) {
      for (int a = 0; a < size; a++) {
        int run = 0;
        boolean last = false;
        for (int b = 0; b < size; b++) {
          boolean now = line == 0 ? dark[a][b] : dark[b][a];
          if (b > 0 && now == last) {
            run++;
            if (run == 5) result += 3;
            else if (run > 5) result++;
          } else {
            run = 1;
            last = now;
          }
        }
      }
    }
    int darkCount = 0;
    for (int y = 0; y < size; y++) {
      for (int x = 0; x < size; x++) {
        if (dark[y][x]) darkCount++;
        if (x + 1 < size && y + 1 < size) {
          boolean c = dark[y][x];
          if (c == dark[y][x + 1] && c == dark[y + 1][x] && c == dark[y + 1][x + 1]) result += 3;
        }
      }
    }
    int total = size * size;
    int k = (Math.abs(darkCount * 20 - total * 10) + total - 1) / total - 1;
    return result + Math.max(0, k) * 10;
  }
}
