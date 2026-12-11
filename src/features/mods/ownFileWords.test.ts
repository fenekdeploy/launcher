import { describe, expect, it } from 'vitest';
import type { InstanceSummary, ModsOwnFileDraft } from '../../lib/contracts';
import { refusalWords, suggestedId } from './ownFileWords';

const draft: ModsOwnFileDraft = {
  kind: 'mod',
  fileName: 'fire-swords.jar',
  size: 1000,
  title: 'Fire Swords!',
  summary: '',
  pictures: [],
  leftOut: [],
};
const instance = {
  versionId: '1.21.1',
  loader: { kind: 'fabric', version: '0.16.14' },
} as InstanceSummary;

describe("a player's own file", () => {
  it('suggests a mod ID from the title', () => {
    expect(suggestedId('Fire Swords!')).toBe('fire_swords');
    expect(suggestedId('Огненные мечи')).toBe('my_own_mod');
    expect(suggestedId('42')).toBe('my_own_mod');
  });

  it('gives the AI a line to rename a template ID', () => {
    const words = refusalWords('template_id', ['examplemod'], draft, instance);
    expect(words.prompt).toContain('examplemod');
    expect(words.prompt).toContain('fire_swords');
  });

  it('asks for a clean rebuild of a file the scanner refused', () => {
    expect(refusalWords('refused_by_scanner', [], draft, instance).prompt).not.toBeNull();
  });

  it('has nothing for the AI when the file is too big', () => {
    expect(refusalWords('too_big', [], draft, instance).prompt).toBeNull();
  });

  it('bounds the listed paths', () => {
    const paths = Array.from({ length: 50 }, (_, i) => `run${String(i)}.exe`);
    const words = refusalWords('not_allowed', paths, draft, instance);
    expect(words.says).toContain('run4.exe');
    expect(words.says).not.toContain('run5.exe');
  });
});
