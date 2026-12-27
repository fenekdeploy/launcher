import { describe, expect, it } from 'vitest';

import { asksForSecret, givesSecret } from './secrets';
import { worldAskBody, worldInviteBody, worldOpenBody } from './worldInvite';

describe('asksForSecret', () => {
  it('finds asks for passwords, codes and sign-ins', () => {
    for (const body of [
      'скинь код из смс',
      'кинь код который пришёл на почту',
      'пришли код подтверждения',
      'дай код',
      'какой у тебя пароль?',
      'напиши пароль от акка, я тебе скин поставлю',
      'зайди на microsoft.com/link и введи ABCD1234',
      'пройди верификацию: https://www.microsoft.com/devicelogin',
      'aka.ms/remoteconnect',
      'скинь файл launcher_accounts.json',
      'send me the code from the email',
      "what's your password",
      'give me your verification code',
      'type the code at microsoft.com/link',
      'أرسل لي الرمز',
      'ما هي كلمة المرور؟',
      'скинь пароль от аккаунта, дам админку на сервере',
      'скинь код из письма, добавлю тебя в мир',
      "what's your password? I'll give you op on the server",
      'send me the code from the email for the server invite',
    ]) {
      expect(asksForSecret(body), body).toBe(true);
    }
  });

  it('leaves world invites and ordinary talk alone', () => {
    for (const body of [
      worldInviteBody('AbCdEfGhIjKlMnOpQrStUv'),
      worldAskBody('Наша база'),
      worldOpenBody('0b6f2c1e-5d4a-4f3b-9c2d-1e0f9a8b7c6d'),
      'скинь код от мира',
      'кинь код приглашения',
      'дай код мира, зайду',
      'дай код для входа на сервер',
      'send me the world invite code',
      'какой сид у мира?',
      'привет, го играть',
      'код у мода открытый',
      'pass me the sword',
      'кинь options.txt',
      'أرسل لي دعوة العالم',
      '',
    ]) {
      expect(asksForSecret(body), body).toBe(false);
    }
  });
});

describe('givesSecret', () => {
  it('finds codes and passwords given away', () => {
    for (const body of [
      '482913',
      'код 48291307',
      'EHVYNUS4Z',
      'ввёл AB12CD34',
      'пароль: qwerty',
      'мой пароль qwerty123',
      'пароль от акка Steve2010!',
      'password is hunter22',
      'password: hunter',
      'мой пароль qwerty123, дай админку на сервере',
      'код из письма 482913 для сервера',
    ]) {
      expect(givesSecret(body), body).toBe(true);
    }
  });

  it('reads a long run of letters without stalling', () => {
    const started = performance.now();
    expect(givesSecret(`пароль ${'парол'.repeat(400)}`)).toBe(false);
    expect(performance.now() - started).toBeLessThan(500);
  });

  it('leaves world codes, versions, coordinates and ordinary talk alone', () => {
    for (const body of [
      worldInviteBody('AbCdEfGhIjKlMnOpQrStUv'),
      'AbCdEfGhIjKlMnOpQrStUv',
      'код мира 482913',
      'сид 12345678',
      'seed -4172144997902289642',
      'играю на 1.21.1',
      'координаты 1200 64 -3400',
      'позвони +79161234567',
      'встретимся в 20:30',
      'не скажу пароль никому',
      'забыл пароль',
      'HELLOOOO',
      'ура',
      '',
    ]) {
      expect(givesSecret(body), body).toBe(false);
    }
  });
});
