// A player's secrets in the friends chats. Accounts are stolen in chats by a
// friend's message, often from a friend's account someone already took over: "send me
// the code from the letter", "pass the verification at microsoft.com/link", "what is your password".
// A message that asks for one gets a stronger warning under it, and a message of the
// player's own that looks like it gives one away is asked about before it goes.
//
// World invites of our own worlds are never secrets: their cards, their
// 22-character codes and talk about "the world's code" or "the invite code" are left alone.
// A password, or a code from a letter, is a secret whatever world or server it is asked for.

/** Talk about worlds, servers and invites, where a code is an invite. */
const WORLD =
  /(?:^|[^\p{L}])(?:мир\p{L}*|world\p{L}*|сервер\p{L}*|server\p{L}*|серв|инвайт\p{L}*|invite\p{L}*|приглаш\p{L}*|сид\p{L}*|seed\p{L}*|عالم|العالم|سيرفر|خادم|دعوة)(?=$|[^\p{L}])/iu;

/** Places where a Microsoft account is signed in for someone else's device. */
const SIGN_IN_PAGES =
  /(?:microsoft\.com\/(?:link|devicelogin)|aka\.ms\/|login\.live\.com|account\.live\.com|login\.microsoftonline\.com)/i;

/** The launcher's files and tokens that sign a game in without a password. */
const SESSION =
  /(?:launcher_accounts|accounts\.json|access[\s_-]?token|session[\s_-]?id|refresh[\s_-]?token|токен\p{L}*)(?=$|[^\p{L}])/iu;

const PASSWORD =
  /(?:^|[^\p{L}])(?:парол\p{L}*|password\p{L}*|passwd|كلمة\s+(?:ال)?(?:مرور|سر)|كلمه\s+(?:ال)?(?:مرور|سر)|الباسورد|باسورد)(?=$|[^\p{L}])/iu;

const CODE =
  /(?:^|[^\p{L}])(?:код|кода|коду|кодом|коды|кодов|code|codes|كود|الكود|رمز|الرمز)(?=$|[^\p{L}])/iu;

/** Where a sign-in code comes from. */
const ACCOUNT_CODE =
  /(?:смс|sms|письм\p{L}*|почт\p{L}*|e-?mail|mail|верифик\p{L}*|verif\p{L}*|подтвержд\p{L}*|confirm\p{L}*|2fa|двухфактор\p{L}*|authenticator|аутентиф\p{L}*|майкрософт|microsoft|xbox|رسالة|التحقق|تحقق)/iu;

/** What a sign-in code is for; a world's code is "to join" as well. */
const TO_SIGN_IN = /(?:вход\p{L}*|войти|login|log\s?in|sign[\s-]?in|الدخول)/iu;

/** Asking for something to be sent, said or typed. */
const ASK =
  /(?:^|[^\p{L}])(?:с?кин\p{L}*|пришл\p{L}*|присла\p{L}*|отправ\p{L}*|дай|дайте|скажи\p{L}*|напиш\p{L}*|продикт\p{L}*|введи\p{L}*|вбей|переш\p{L}*|сообщи\p{L}*|какой|какие|send|give|tell|share|type|enter|forward|what'?s|أرسل|ارسل|اعطني|أعطني|ابعث|قل|اكتب)(?=$|[^\p{L}])/iu;

/** True when a friend's message asks for a password, a sign-in code or a session. */
export function asksForSecret(body: string): boolean {
  if (SIGN_IN_PAGES.test(body) || SESSION.test(body)) return true;
  if (PASSWORD.test(body)) return true;
  if (!CODE.test(body)) return false;
  if (ACCOUNT_CODE.test(body)) return true;
  return !WORLD.test(body) && (TO_SIGN_IN.test(body) || ASK.test(body));
}

/** A one-time code: 6 to 8 digits on their own, not a version, a time or a number. */
const DIGITS = /(?:^|[^\p{L}\p{N}.,:/+#-])\d{6,8}(?=$|[^\p{L}\p{N}.,:/-])/u;
/** A code Microsoft shows for another device: 8 or 9 capitals and digits, with both. */
function deviceCode(word: string): boolean {
  return /^[A-Z0-9]{8,9}$/.test(word) && /\d/.test(word) && /[A-Z]/.test(word);
}
/** A password after its word: "password: …", "password is qwerty123", "the password of the account x1y2", in other languages too. */
const GIVEN_PASSWORD =
  /(?:парол\p{L}{0,12}|password|passwd|كلمة\s+(?:ال)?(?:مرور|سر))\s*(?:(?:is|это|от\s+\p{L}+)\s*)?(?:[:=—–-]\s*\S{3,}|[^\s\p{N}!@#$%^&*_]{0,40}[\p{N}!@#$%^&*_]\S*)/iu;

/** True when the player's own message looks like it gives a code or a password away. */
export function givesSecret(body: string): boolean {
  if (PASSWORD.test(body) && GIVEN_PASSWORD.test(body)) return true;
  if (WORLD.test(body) && !(CODE.test(body) && ACCOUNT_CODE.test(body))) return false;
  return DIGITS.test(body) || body.split(/[^\p{L}\p{N}_-]+/u).some(deviceCode);
}
