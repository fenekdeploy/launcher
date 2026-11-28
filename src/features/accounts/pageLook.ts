// The launcher's look for the account window's pages (oauth.lapi.sh): the colours of
// the theme shown now, as a code of fixed shape that the server reads again and keeps
// only when every text on it stays readable (services/oauth/src/look.rs).

/** The colours the pages take, in the order of the code. */
export const PAGE_TOKENS = [
  'bg',
  'surface',
  'surface-sunken',
  'border',
  'border-strong',
  'text',
  'text-muted',
  'accent',
  'accent-hover',
  'accent-contrast',
  'accent-text',
  'focus',
  'danger-bg',
  'danger-text',
] as const;

/** Six lowercase hex digits of a computed colour, or null for any other kind of value. */
export function hexOf(computed: string): string | null {
  const m = /^rgba?\((\d{1,3}),\s*(\d{1,3}),\s*(\d{1,3})(?:,\s*(1|1\.0+))?\)$/.exec(
    computed.trim(),
  );
  if (m === null) return null;
  const channels = [m[1], m[2], m[3]].map(Number);
  if (channels.some((c) => c > 255)) return null;
  return channels.map((c) => c.toString(16).padStart(2, '0')).join('');
}

function luminance(hex: string): number {
  const [r, g, b] = [0, 2, 4].map((at) => {
    const s = parseInt(hex.slice(at, at + 2), 16) / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** The code of colours read by `read` (token name → computed colour), or undefined
 * when one cannot be read. */
export function lookCode(read: (token: string) => string): string | undefined {
  const hexes: string[] = [];
  for (const token of PAGE_TOKENS) {
    const hex = hexOf(read(token));
    if (hex === null) return undefined;
    hexes.push(hex);
  }
  const [bg, , , , , text] = hexes as [string, string, string, string, string, string];
  return (luminance(bg) < luminance(text) ? 'd' : 'l') + hexes.join('');
}

/** The code of the look the launcher shows now. */
export function pageLook(): string | undefined {
  const probe = document.createElement('span');
  probe.hidden = true;
  document.body.append(probe);
  try {
    return lookCode((token) => {
      probe.style.color = '';
      probe.style.color = `var(--color-${token})`;
      return getComputedStyle(probe).color;
    });
  } finally {
    probe.remove();
  }
}
