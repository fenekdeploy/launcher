/** How far back the rate looks, so one slow file does not swing it. */
const WINDOW_MS = 5000;

/**
 * Bytes a second from a count that grows, fed as each count arrives: what moved
 * over the last few seconds, or null until a second has passed. A count that
 * drops starts over.
 */
export class RateMeter {
  private samples: { at: number; bytes: number }[] = [];

  add(bytes: number, now = Date.now()): number | null {
    const last = this.samples.at(-1);
    if (last !== undefined && bytes < last.bytes) this.samples = [];
    this.samples.push({ at: now, bytes });
    this.samples = this.samples.filter((s) => now - s.at <= WINDOW_MS);
    const first = this.samples[0];
    if (first === undefined || now - first.at < 1000) return null;
    return ((bytes - first.bytes) * 1000) / (now - first.at);
  }

  reset(): void {
    this.samples = [];
  }
}
