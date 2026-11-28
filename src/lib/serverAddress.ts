// A Minecraft server address: `host`, `host:port` or `[IPv6]:port`,
// and from Minecraft 26.4 a connection code before it and parameters after it:
//
//   code@play.example.com:25565?key=value&flag
//
// The same rules as the core's `launch/server.rs` (one set of cases for both,
// tests/fixtures/server-addresses.json); the core checks again before anything
// starts. Anything odd is refused whole, nothing is cleaned. The code is the
// player's: the screen shows the host and port, Copy and Join take the whole.

export interface ServerAddress {
  /** `host:port`, the host in lower case: what is shown and older games join. */
  hostPort: string;
  /** The whole address, `code@host:port?k=v`; `hostPort` when it has neither. */
  full: string;
  /** No code and no parameters. */
  plain: boolean;
}

const MAX_FULL = 512;
const MAX_PLAIN = 270;
const MAX_PARAMS = 8;
const CODE_KEY = '_id';
const CODE = /^[A-Za-z0-9._~-]{1,64}$/;
const KEY = /^[A-Za-z0-9._-]{1,32}$/;
const VALUE = /^(?:[A-Za-z0-9._-]|%[0-9A-Fa-f]{2})*$/;
const LABEL = /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/i;
const IPV4 = /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/;
const IPV6 = /^[0-9a-f:.]{2,45}$/i;
/** Visible ASCII but `#`, `\` and `"`. */
const VISIBLE = /^[!$-[\]-~]+$/;

function validIpv6(inner: string): boolean {
  if (!IPV6.test(inner) || !inner.includes(':')) return false;
  try {
    return new URL(`http://[${inner}]/`).hostname !== '';
  } catch {
    return false;
  }
}

function validHost(host: string): boolean {
  if (IPV4.test(host)) return true;
  const name = host.endsWith('.') ? host.slice(0, -1) : host;
  if (name === '' || name.length > 253) return false;
  const labels = name.split('.');
  // A name ends in letters; all digits would be a bad IPv4 address.
  return (
    labels.every((label) => LABEL.test(label)) && /[a-z]/i.test(labels[labels.length - 1] ?? '')
  );
}

function plainPart(text: string): { host: string; port: number } | null {
  if (text === '' || text.length > MAX_PLAIN) return null;
  let host: string;
  let portText: string | null;
  if (text.startsWith('[')) {
    const close = text.indexOf(']');
    if (close < 0) return null;
    const inner = text.slice(1, close);
    const after = text.slice(close + 1);
    if (after !== '' && !after.startsWith(':')) return null;
    if (!validIpv6(inner)) return null;
    host = `[${inner}]`;
    portText = after === '' ? null : after.slice(1);
  } else {
    const at = text.lastIndexOf(':');
    host = at < 0 ? text : text.slice(0, at);
    portText = at < 0 ? null : text.slice(at + 1);
    if (!validHost(host)) return null;
    host = host.toLowerCase();
  }
  let port = 25565;
  if (portText !== null) {
    if (!/^\d{1,5}$/.test(portText)) return null;
    port = Number(portText);
  }
  if (port < 1 || port > 65535) return null;
  return { host, port };
}

/** The address, or null when it is not one. */
export function parseServerAddress(raw: string): ServerAddress | null {
  const text = raw.trim();
  if (text === '' || text.length > MAX_FULL || text.startsWith('-') || !VISIBLE.test(text))
    return null;
  const q = text.indexOf('?');
  const rest = q < 0 ? text : text.slice(0, q);
  const query = q < 0 ? null : text.slice(q + 1);
  const at = rest.indexOf('@');
  let code: string | null = at < 0 ? null : rest.slice(0, at);
  if (code !== null && !CODE.test(code)) return null;
  const plain = plainPart(at < 0 ? rest : rest.slice(at + 1));
  if (plain === null) return null;
  const params: string[] = [];
  if (query !== null) {
    if (query === '') return null;
    const keys = new Set<string>();
    for (const pair of query.split('&')) {
      const eq = pair.indexOf('=');
      const key = eq < 0 ? pair : pair.slice(0, eq);
      const value = eq < 0 ? null : pair.slice(eq + 1);
      if (!KEY.test(key) || keys.has(key)) return null;
      keys.add(key);
      if (key === CODE_KEY) {
        if (value === null || code !== null || !CODE.test(value)) return null;
        code = value;
        continue;
      }
      if (key.startsWith('_')) return null;
      if (value !== null && (value.length > 128 || !VALUE.test(value))) return null;
      params.push(pair);
    }
    if (params.length > MAX_PARAMS) return null;
  }
  const hostPort = `${plain.host}:${String(plain.port)}`;
  const full = `${code === null ? '' : `${code}@`}${hostPort}${params.length === 0 ? '' : `?${params.join('&')}`}`;
  return { hostPort, full, plain: code === null && params.length === 0 };
}

/** Whether the text is a server address. */
export function validServerAddress(text: string): boolean {
  return parseServerAddress(text) !== null;
}

/**
 * What the screen shows of an address: a plain one as written, one with a code
 * as its host (and port, when not the default), never the code or parameters.
 */
export function shownServerAddress(text: string): string {
  const address = parseServerAddress(text);
  if (address === null || address.plain) return text;
  return address.hostPort.endsWith(':25565') ? address.hostPort.slice(0, -6) : address.hostPort;
}
