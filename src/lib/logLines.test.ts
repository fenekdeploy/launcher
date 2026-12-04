import { describe, expect, it } from 'vitest';
import { foldLogLines, gameLineLevel } from './logLines';

describe('foldLogLines', () => {
  it('folds multiline log4j XML events into console-style lines and drops orphan end tags', () => {
    const raw = [
      '</log4j:Event>',
      '<log4j:Event logger="net.minecraft.client.renderer.texture.TextureAtlas" timestamp="1796337619432" level="INFO" thread="Render thread">',
      '  <log4j:Message><![CDATA[Created: 1024x512x0 minecraft:textures/atlas/banner_patterns.png-atlas]]></log4j:Message>',
      '</log4j:Event>',
      '<log4j:Event logger="a &amp; b" timestamp="1" level="ERROR" thread="Render thread">',
      '  <log4j:Message><![CDATA[Boom a]]]]><![CDATA[>b]]></log4j:Message>',
      '  <log4j:Throwable><![CDATA[java.lang.Error: x\n\tat A.b(A.java:1)\n]]></log4j:Throwable>',
      '</log4j:Event>',
      '[Render thread/WARN] net.minecraft.Foo: plain line stays',
    ];
    expect(foldLogLines(raw)).toEqual([
      '[Render thread/INFO] net.minecraft.client.renderer.texture.TextureAtlas: Created: 1024x512x0 minecraft:textures/atlas/banner_patterns.png-atlas',
      '[Render thread/ERROR] a & b: Boom a]]>b',
      'java.lang.Error: x',
      '\tat A.b(A.java:1)',
      '[Render thread/WARN] net.minecraft.Foo: plain line stays',
    ]);
  });

  it('flushes an incomplete trailing log4j event', () => {
    const raw = [
      '<log4j:Event logger="net.minecraft.Main" timestamp="2" level="WARN" thread="main">',
      '  <log4j:Message><![CDATA[Abrupt end]]></log4j:Message>',
    ];
    expect(foldLogLines(raw)).toEqual(['[main/WARN] net.minecraft.Main: Abrupt end']);
  });
});

describe('gameLineLevel', () => {
  it('matches console severity classification for info, warn, error and stack frames', () => {
    expect(gameLineLevel('[Render thread/INFO] net.minecraft.Foo: ok')).toBe('info');
    expect(gameLineLevel('[Render thread/WARN] net.minecraft.Foo: slow')).toBe('warn');
    expect(gameLineLevel('[Render thread/ERROR] net.minecraft.Foo: crash')).toBe('error');
    expect(gameLineLevel('java.lang.OutOfMemoryError: Java heap space')).toBe('error');
    expect(gameLineLevel('\tat net.minecraft.Main.main(Main.java:1)')).toBe('error');
  });
});
