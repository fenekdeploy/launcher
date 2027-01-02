import type { CrashDiagnosis, CrashKind, CrashNote } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { crashValues, type CrashValues } from './crashValues';

type Values = CrashValues;
type Message = string | ((values: Values) => string);
interface KindTexts {
  title: Message;
  cause: Message;
  fix: Message;
}

function say(message: Message, details: Record<string, string>): string {
  return typeof message === 'string' ? message : message(crashValues(details));
}

function texts(kind: CrashKind, details: Record<string, string>): KindTexts {
  if (kind === 'mod_failed_to_load') {
    if (details.area === 'android_native') {
      return strings.crash.phoneModNative as unknown as KindTexts;
    }
    if (details.area === 'android_align') {
      return strings.crash.phoneModAlign as unknown as KindTexts;
    }
    if (details.area === 'macos_arch') {
      return strings.crash.macModArch as unknown as KindTexts;
    }
    if (details.area === 'platform_native') {
      return strings.crash.platformModNative as unknown as KindTexts;
    }
  }
  if (kind === 'game_crash' && details.area === 'loader_mod_list') {
    return strings.crash.loaderModList as unknown as KindTexts;
  }
  if (kind === 'not_responding' && details.area === 'loading') {
    return strings.crash.windowLoading;
  }
  if (kind === 'native_crash' && details.area === 'macos_window') {
    return strings.crash.macWindow;
  }
  if (kind === 'broken_installation' && details.area === 'labymod_guard') {
    return strings.crash.labymodGuard;
  }
  return strings.crash.kinds[kind] as unknown as KindTexts;
}

/** The short name of a cause, such as "The game ran out of memory". */
export function crashTitle(kind: CrashKind, details: Record<string, string> = {}): string {
  return say(texts(kind, details).title, details);
}

/** What happened and what to do, in the current language. */
export function crashText(note: CrashNote & Pick<CrashDiagnosis, 'skinsEased'>): {
  title: string;
  cause: string;
  fix: string;
} {
  const message =
    note.skinsEased === undefined
      ? texts(note.kind, note.details)
      : note.skinsEased === 'looks'
        ? strings.crash.skinsLooks
        : strings.crash.skinsAway;
  return {
    title: say(message.title, note.details),
    cause: say(message.cause, note.details),
    fix: say(message.fix, note.details),
  };
}
