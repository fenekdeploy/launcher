import { describe, expect, it } from 'vitest';
import { versionPair } from './versionPair';

const pair = (from: string, to: string) => {
  const v = versionPair(from, to, '1.21.1');
  return [v.from, v.to];
};

describe('versionPair', () => {
  it('leaves out the game and the loader', () => {
    expect(pair('0.116.18+1.21.1', '0.116.19+1.21.1')).toEqual(['0.116.18', '0.116.19']);
    expect(pair('mc1.21.1-0.8.14-beta.3-fabric', 'mc1.21.1-0.8.15-fabric')).toEqual([
      '0.8.14-beta.3',
      '0.8.15',
    ]);
    expect(pair('fabric-1.21.1-26.5.0', 'fabric-1.21.1-26.6.0')).toEqual(['26.5.0', '26.6.0']);
    expect(pair('[1.21.1] 2.0', '[1.21.1] 2.1')).toEqual(['2.0', '2.1']);
  });

  it('keeps a version that names neither', () => {
    expect(pair('19.76.1.483', '19.76.1.484')).toEqual(['19.76.1.483', '19.76.1.484']);
    expect(pair('', '1.1')).toEqual(['', '1.1']);
  });

  it('keeps the whole versions when the short ones would say nothing', () => {
    expect(pair('2.0-forge', '2.0-fabric')).toEqual(['2.0-forge', '2.0-fabric']);
    expect(pair('1.0', '1.21.1')).toEqual(['1.0', '1.21.1']);
    expect(pair('mc1.21-2.0', 'mc1.21.1-2.0')).toEqual(['mc1.21-2.0', 'mc1.21.1-2.0']);
  });
});
