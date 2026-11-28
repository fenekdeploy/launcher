import { describe, expect, it } from 'vitest';
import { otherLayout } from './keyboardLayout';

describe('otherLayout', () => {
  it('turns a query typed in the other layout back', () => {
    expect(otherLayout('ыщвшгь')).toBe('sodium');
    expect(otherLayout('Ыщвшгь')).toBe('Sodium');
    expect(otherLayout('yfcnhjqrb')).toBe('настройки');
    expect(otherLayout('шкшы ырфвукы')).toBe('iris shaders');
  });

  it('leaves mixed, letterless and junk text alone', () => {
    expect(otherLayout('sodium мод')).toBeNull();
    expect(otherLayout('1.21.4')).toBeNull();
    expect(otherLayout('')).toBeNull();
    expect(otherLayout('<script>')).toBe('<ыскшзе>');
    expect(otherLayout('ü')).toBeNull();
  });
});
