import { describe, expect, it } from 'vitest';
import { actionName, keyFromButton, keyFromCode, keyLabel } from './keyNames';

describe('Key names', () => {
  it('turns the browser’s key codes into the game’s names', () => {
    expect(keyFromCode('KeyB')).toBe('key.keyboard.b');
    expect(keyFromCode('Digit7')).toBe('key.keyboard.7');
    expect(keyFromCode('F12')).toBe('key.keyboard.f12');
    expect(keyFromCode('F19')).toBe('key.keyboard.f19');
    expect(keyFromCode('Numpad4')).toBe('key.keyboard.keypad.4');
    expect(keyFromCode('ShiftLeft')).toBe('key.keyboard.left.shift');
    expect(keyFromCode('BracketLeft')).toBe('key.keyboard.left.bracket');
    expect(keyFromCode('Space')).toBe('key.keyboard.space');
    for (const junk of ['', 'F20', 'Keyb', 'IntlBackslash', 'Fn', '__proto__', 'constructor'])
      expect(keyFromCode(junk), junk).toBeNull();
  });

  it('names the mouse buttons as the game counts them', () => {
    expect(keyFromButton(0)).toBe('key.mouse.left');
    expect(keyFromButton(1)).toBe('key.mouse.middle');
    expect(keyFromButton(2)).toBe('key.mouse.right');
    expect(keyFromButton(3)).toBe('key.mouse.4');
    expect(keyFromButton(7)).toBe('key.mouse.8');
    expect(keyFromButton(8)).toBeNull();
    expect(keyFromButton(-1)).toBeNull();
  });

  it('labels keys as they look', () => {
    expect(keyLabel('key.keyboard.r')).toBe('R');
    expect(keyLabel('key.keyboard.f3')).toBe('F3');
    expect(keyLabel('key.keyboard.r', 'SHIFT')).toBe('Shift + R');
    expect(keyLabel('key.keyboard.keypad.0')).toBe('Num 0');
    expect(keyLabel('key.keyboard.keypad.add')).toBe('Num +');
    expect(keyLabel('key.keyboard.left.control')).toBe('Ctrl (left)');
    expect(keyLabel('key.keyboard.left.bracket')).toBe('[');
    expect(keyLabel('key.keyboard.space')).toBe('Space');
    expect(keyLabel('key.mouse.left')).toBe('Left mouse button');
    expect(keyLabel('key.mouse.5')).toBe('Mouse button 5');
    expect(keyLabel('scancode.12')).toBe('scancode.12');
    expect(keyLabel('key.keyboard.r', 'HYPER')).toBe('R');
    expect(keyLabel('key.keyboard.constructor')).toBe('CONSTRUCTOR');
  });

  it('names the game’s own actions, and a mod’s by its files', () => {
    expect(
      actionName({ id: 'key.saveToolbarActivator', name: null, owner: null, vanilla: true }),
    ).toBe('Save Hotbar Activator');
    expect(actionName({ id: 'key.hotbar.3', name: null, owner: null, vanilla: true })).toBe(
      'Hotbar Slot 3',
    );
    expect(actionName({ id: 'key.toString', name: null, owner: null, vanilla: true })).toBe(
      'key.toString',
    );
    expect(
      actionName({ id: 'key.jei.showRecipe', name: 'Show Recipe', owner: 'JEI', vanilla: false }),
    ).toBe('Show Recipe');
    expect(actionName({ id: 'key.mod.x', name: null, owner: null, vanilla: false })).toBe(
      'key.mod.x',
    );
  });
});
