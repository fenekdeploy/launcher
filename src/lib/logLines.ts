import type { ConsoleEntry } from './contracts';

export type LogLevel = ConsoleEntry['level'];

const EVENT_START = '<log4j:Event ';
const EVENT_END = '</log4j:Event>';
const MAX_EVENT_CHARS = 64 * 1024;

/** A thrown error's own line, or one that goes on with its stack. */
export const THROWN =
  /^(?:Exception in thread |(?:[a-z_][A-Za-z0-9_$]*\.)+[A-Z][A-Za-z0-9_$]*(?:Error|Exception|Throwable)(?::|$)|Caused by: |Suppressed: |\.\.\. \d+ (?:more|common frames omitted)$)/;

const FATAL =
  /^(?:Error: |Error occurred during initialization of VM|Could not create the Java Virtual Machine|Invalid (?:initial|maximum) heap size|Unrecognized VM option|There is insufficient memory for the Java Runtime|# A fatal error has been detected|# {2}(?:EXCEPTION_[A-Z_]+|SIG[A-Z]+ |Internal Error|Out of Memory Error)|#@!@# Game crashed!|---- Minecraft Crash Report)/;

function attribute(tag: string, name: string): string | null {
  const marker = ` ${name}="`;
  const start = tag.indexOf(marker);
  if (start < 0) return null;
  const valueStart = start + marker.length;
  const end = tag.indexOf('"', valueStart);
  if (end < 0) return null;
  return tag.slice(valueStart, end);
}

function cdata(event: string, element: string): string | null {
  const open = `<log4j:${element}><![CDATA[`;
  const start = event.indexOf(open);
  if (start < 0) return null;
  const bodyStart = start + open.length;
  const close = `]]></log4j:${element}>`;
  let end = event.indexOf(close, bodyStart);
  if (end < 0) end = event.indexOf(']]>', bodyStart);
  if (end < 0) return null;
  return event.slice(bodyStart, end).replaceAll(']]]]><![CDATA[>', ']]>');
}

function unescapeXml(text: string): string {
  return text
    .replaceAll('&quot;', '"')
    .replaceAll('&apos;', "'")
    .replaceAll('&lt;', '<')
    .replaceAll('&gt;', '>')
    .replaceAll('&amp;', '&');
}

function foldEvent(event: string): string {
  const closeTag = event.indexOf('>');
  const tag = closeTag >= 0 ? event.slice(0, closeTag) : event;
  const level = attribute(tag, 'level');
  const message = cdata(event, 'Message');
  if (level === null || message === null) {
    return event.trimEnd();
  }
  const threadAttr = attribute(tag, 'thread');
  const loggerAttr = attribute(tag, 'logger');
  const thread = threadAttr === null ? '' : unescapeXml(threadAttr);
  const logger = loggerAttr === null ? '' : unescapeXml(loggerAttr);
  let text = `[${thread}/${level}] ${logger}: ${message}`;
  const trace = cdata(event, 'Throwable');
  if (trace !== null) {
    text += `\n${trace.trimEnd()}`;
  }
  return text;
}

/**
 * Folds any raw `<log4j:Event>` XML blocks into console-style lines
 * (`[thread/LEVEL] logger: message`), matching `src-tauri/src/console.rs`.
 * Plain lines pass through unchanged; orphan `</log4j:Event>` lines are dropped.
 */
export function foldLogLines(lines: readonly string[]): string[] {
  const out: string[] = [];
  let pending: string | null = null;
  const pushFolded = (folded: string) => {
    for (const sub of folded.split('\n')) {
      out.push(sub);
    }
  };
  for (const raw of lines) {
    const trimmed = raw.trim();
    if (pending !== null) {
      pending += `${raw}\n`;
      if (trimmed.endsWith(EVENT_END) || pending.length > MAX_EVENT_CHARS) {
        pushFolded(foldEvent(pending));
        pending = null;
      }
      continue;
    }
    if (trimmed === EVENT_END) {
      continue;
    }
    if (trimmed.startsWith(EVENT_START)) {
      if (trimmed.endsWith(EVENT_END)) {
        pushFolded(foldEvent(trimmed));
      } else {
        pending = `${raw}\n`;
      }
      continue;
    }
    out.push(raw);
  }
  if (pending !== null) {
    pushFolded(foldEvent(pending));
  }
  return out;
}

/**
 * Classifies one game log line into `info`, `warn` or `error`, matching
 * `console::game_level` in `src-tauri/src/console.rs`.
 */
export function gameLineLevel(text: string): LogLevel {
  const head = text.slice(0, 160);
  const isFrame =
    (head.startsWith(' ') || head.startsWith('\t')) && head.trimStart().startsWith('at ');
  if (
    head.includes('/ERROR]') ||
    head.includes('/FATAL]') ||
    head.includes('[SEVERE]') ||
    isFrame ||
    THROWN.test(head.trimStart()) ||
    FATAL.test(head.trimStart())
  ) {
    return 'error';
  }
  if (head.includes('/WARN]') || head.includes('[WARNING]')) {
    return 'warn';
  }
  return 'info';
}
