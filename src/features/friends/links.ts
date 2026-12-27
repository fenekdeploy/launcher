// Whether a chat message holds a link (chats). The chat never makes links
// clickable, but a friend, or someone who took over a friend's account, can still ask
// to copy one: "download the mod right here". Such a message gets a warning under it.
//
// What counts: an address with a scheme or `www.`, or a host name whose last part is a
// common top-level domain (`discord.gg/x`, `free-skins.ru`, a national domain). Not file names
// (`options.txt`, `sodium.jar`) or versions (`1.21.1`).

const SCHEME = /(?:^|[^\p{L}\p{N}])(?:https?|ftp):\/\/\S/iu;
const WWW = /(?:^|[^\p{L}\p{N}.])www\.[\p{L}\p{N}-]/iu;

/** Top-level domains seen in links people send: generic, short-link and nearby countries'. */
// prettier-ignore
const TLDS = [
  'com', 'net', 'org', 'info', 'biz', 'xyz', 'top', 'site', 'online', 'store', 'shop',
  'app', 'dev', 'io', 'co', 'me', 'gg', 'ly', 'to', 'cc', 'tk', 'ml', 'ga', 'cf', 'gq',
  'link', 'click', 'live', 'pro', 'fun', 'space', 'website', 'win', 'gift', 'one',
  'ru', 'su', 'рф', 'ua', 'by', 'kz', 'uz', 'am', 'ge', 'az', 'md', 'kg', 'tj',
  'de', 'uk', 'fr', 'pl', 'cz', 'nl', 'eu', 'us', 'tv', 'ws', 'sh',
  'sa', 'ae', 'eg', 'ma', 'dz', 'tn', 'iq', 'jo', 'kw', 'qa',
  'club', 'pw', 'ai', 'gl', 'gd', 'cx', 'li', 'cn', 'jp', 'art', 'icu', 'vip', 'bet',
  'casino', 'xxx', 'sex', 'porn', 'es', 'tr', 'br', 'укр',
];

const HOST = new RegExp(
  // Not part of a longer word, an e-mail's name or a dotted chain before it.
  '(?:^|[^\\p{L}\\p{N}@.\\-])' +
    // One or more labels and a dot each.
    '(?:[\\p{L}\\p{N}](?:[\\p{L}\\p{N}-]{0,61}[\\p{L}\\p{N}])?\\.)+' +
    `(?:${TLDS.join('|')}|xn--[a-z0-9-]{2,59})` +
    // Then the end of the word, whatever sign of whatever writing stands there.
    '(?![\\p{L}\\p{N}])',
  'iu',
);

/** True when `body` looks like it holds an address of a site. */
export function hasLink(body: string): boolean {
  return SCHEME.test(body) || WWW.test(body) || HOST.test(body);
}
