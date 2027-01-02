import { describe, expect, it } from 'vitest';
import helpGuide from '../../shared/help-guide.json';
import { launcherName, wordHead } from './guide';
import guidePresses from './guidePresses.json';
import { launcherWay, wayWords } from './guideWords';

describe('a guide’s button found by the start of its name', () => {
  it('takes the words before a nick or a count', () => {
    expect(wordHead('friends.friendActions')).toBe('Actions for ');
    expect(wordHead('accounts.skins.wardrobe.actions')).toBe('Actions: ');
  });
  it('takes a word without values whole, and nothing for a key the catalog lacks', () => {
    expect(wordHead('install.play')).toBe('Play');
    expect(wordHead('install.nothing.here')).toBeUndefined();
    expect(wordHead('install')).toBeUndefined();
  });
});

describe('a guide’s way in the launcher', () => {
  const presses = ['details.title'];
  it('leaves out the demo’s optional presses and keeps opening ones', () => {
    expect(
      launcherWay(
        [
          { nav: 'home' },
          { button: 'accounts.launcherSignIn', optional: true },
          { button: 'details.title' },
        ],
        presses,
      ),
    ).toEqual([{ nav: 'home' }, { button: 'details.title' }]);
  });
  it('takes no way that presses, types or picks anything else', () => {
    for (const step of [
      { button: 'install.play' },
      { fill: 'a', value: 'b' },
      { choose: 'a', option: 1 },
      { scene: 'calm' },
      { press: 'mainAction' },
    ] as const)
      expect(launcherWay([{ nav: 'home' }, step], presses)).toBeNull();
  });
  it('names the way and the part in the launcher’s words', () => {
    const words = wayWords(
      [{ nav: 'settings' }],
      { tab: 'settings.sections.language' },
      launcherName,
    );
    expect(words.path).toEqual(['Settings']);
    expect(words.part).toBeTruthy();
  });
  it('has a way to what draws the game on a phone', () => {
    const { open, rings } = helpGuide.screens['instance-settings-renderer'];
    expect(launcherWay(open, guidePresses.presses)).toHaveLength(3);
    expect(wayWords(open, rings.renderer, launcherName)).toEqual({
      path: ['Installations', 'Installation settings'],
      part: 'OpenGL renderer',
    });
  });
});
