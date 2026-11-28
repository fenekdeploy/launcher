// Minecraft test versions named the way Mojang writes them in prose: `26.4-snapshot-10`
// is "26.4 Snapshot 10", `26.4-pre-1` "26.4 Pre-release 1". Shared by the launcher and
// the site (both pass their own words); the raw id stays wherever a person has to find
// that exact version in a list, and in addresses, data and logs.

/** A test version's kind, as the id names it. */
export type TestKind = 'snapshot' | 'pre' | 'rc';

export interface TestVersion {
  /** The release it leads to: `26.4`. */
  release: string;
  kind: TestKind;
  /** Its number in the release's run: 10 for `26.4-snapshot-10`. */
  n: number;
}

// Ids Mojang's list uses: `26.4-snapshot-10`, `26.4-pre-1`, `26.4-rc-1`, the older
// `1.21-pre1` and `1.16-rc1`, and the oldest `1.14 Pre-Release 1`. A number with a
// leading zero is not read, so a name never shows a different number than the id.
const NUMBER = String.raw`(0|[1-9]\d{0,2})`;
const RELEASE = String.raw`(\d{1,3}\.\d{1,3}(?:\.\d{1,3})?)`;
const HYPHENATED = new RegExp(String.raw`^${RELEASE}-(snapshot|pre|rc)-?${NUMBER}$`);
const SPELLED = new RegExp(String.raw`^${RELEASE} (Pre-Release|Release Candidate) ${NUMBER}$`);

/** Reads a test version's id; null for releases, weekly snapshots and anything else. */
export function parseTestVersion(id: string): TestVersion | null {
  if (typeof id !== 'string' || id.length > 32) return null;
  const hyphenated = HYPHENATED.exec(id);
  if (hyphenated) {
    return {
      release: hyphenated[1] ?? '',
      kind: hyphenated[2] as TestKind,
      n: Number(hyphenated[3]),
    };
  }
  const spelled = SPELLED.exec(id);
  if (spelled) {
    return {
      release: spelled[1] ?? '',
      kind: spelled[2] === 'Pre-Release' ? 'pre' : 'rc',
      n: Number(spelled[3]),
    };
  }
  return null;
}

/**
 * A version's name for prose and titles: a test version through `words` (each language
 * says it its own way), anything else as its id (`26.3`, `24w14a`, `b1.7.3`).
 */
export function versionName(
  id: string,
  words: (kind: TestKind, release: string, n: string) => string,
): string {
  const test = parseTestVersion(id);
  return test ? words(test.kind, test.release, String(test.n)) : id;
}
