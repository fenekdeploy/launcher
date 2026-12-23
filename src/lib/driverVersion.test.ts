import { describe, expect, it } from 'vitest';
import { shownDriverVersion } from './driverVersion';

describe('shownDriverVersion', () => {
  it('names NVIDIA drivers as NVIDIA does and leaves the others as Windows does', () => {
    expect(shownDriverVersion('nvidia', '32.0.15.6094')).toBe('560.94');
    expect(shownDriverVersion('nvidia', '31.0.15.3699')).toBe('536.99');
    expect(shownDriverVersion('nvidia', '32.0.15')).toBe('32.0.15');
    expect(shownDriverVersion('intel', '31.0.101.2111')).toBe('31.0.101.2111');
  });
});
