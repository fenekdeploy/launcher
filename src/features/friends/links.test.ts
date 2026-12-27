import { describe, expect, it } from 'vitest';

import { hasLink } from './links';

describe('hasLink', () => {
  it('finds addresses people send', () => {
    for (const body of [
      'https://example.com',
      'скачай тут: http://free-skins.example/mod',
      'HTTPS://EXAMPLE.ORG/x',
      'www.example-site.net',
      'заходи discord.gg/abcdef',
      'мод на free-skins.ru',
      'смотри мод.рф',
      't.me/somebody',
      'bit.ly/3xYz',
      'site.com.',
      '(example.org)',
      '«skins.top»',
      'xn--80ak6aa92e.com',
      'ftp://files.example',
      'go to sub.domain.example.co/path?x=1',
      '_free-skins.ru_',
      '**skins.vip**',
      'free-skins.ru، تعال',
      'skins.club؟',
      '看example.cn。',
      'free-skins.ru-скачай',
      'skins.icu\u200b',
      'free|skins.top|',
    ]) {
      expect(hasLink(body), body).toBe(true);
    }
  });

  it('leaves ordinary text, files and versions alone', () => {
    for (const body of [
      'привет, го в мир',
      'играю на 1.21.1 с Fabric',
      'кинь options.txt',
      'поставь sodium.jar в mods',
      'мой ник Steve_2',
      'a.b',
      'ну...ок',
      'version 26.3.1-rc1',
      'почта steve@example.com', // an e-mail is not a site
      'папка .minecraft',
      'fabric.mod.json',
      '',
    ]) {
      expect(hasLink(body), body).toBe(false);
    }
  });

  it('is not fooled by a hidden scheme in a longer word', () => {
    expect(hasLink('xhttps://')).toBe(false);
  });
});
