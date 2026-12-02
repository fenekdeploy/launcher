import { useEffect, useRef } from 'react';
import { onPhone } from '../lib/phone';

/**
 * Priority layers for the phone's system Back: higher layers always close before
 * lower ones regardless of React effect order, and within a layer the last opened closes
 * first.
 */
export type BackLayer = 'view' | 'subscreen' | 'overlay' | 'popup';

const PRIORITY: Record<BackLayer, number> = {
  view: 0,
  subscreen: 1,
  overlay: 2,
  popup: 3,
};

const SENTINEL = { __fenekBack: 1 };

/** Return `false` when Back was blocked or handled without deactivating this entry. */
export type BackHandler = (() => boolean | undefined) | (() => void);

interface BackEntry {
  id: number;
  layer: BackLayer;
  close: BackHandler;
}

const stack: BackEntry[] = [];
let nextId = 1;
/**
 * Single-sentinel history state machine: at most one entry is ever pushed to
 * `window.history` while `stack` is non-empty, avoiding orphan entries when a lower layer
 * unmounts first or multiple layers close together.
 */
let sentinel: 'idle' | 'present' | 'popping' = 'idle';
let listening = false;

function inTopWindow(): boolean {
  try {
    return typeof window !== 'undefined' && window.self === window.top;
  } catch {
    return false;
  }
}

function syncListener() {
  const need = stack.length > 0 || sentinel !== 'idle';
  if (need && !listening) {
    window.addEventListener('popstate', onPop);
    listening = true;
  } else if (!need && listening) {
    window.removeEventListener('popstate', onPop);
    listening = false;
  }
}

function reconcile() {
  if (stack.length > 0) {
    if (sentinel === 'idle') {
      sentinel = 'present';
      syncListener();
      window.history.pushState(SENTINEL, '');
    }
  } else if (sentinel === 'present') {
    sentinel = 'popping';
    syncListener();
    window.history.back();
  } else {
    syncListener();
  }
}

function pickTop(): BackEntry | undefined {
  let best: BackEntry | undefined;
  for (const entry of stack) {
    if (
      best === undefined ||
      PRIORITY[entry.layer] > PRIORITY[best.layer] ||
      (PRIORITY[entry.layer] === PRIORITY[best.layer] && entry.id > best.id)
    ) {
      best = entry;
    }
  }
  return best;
}

function onPop() {
  if (sentinel === 'popping') {
    sentinel = 'idle';
    reconcile();
    return;
  }
  sentinel = 'idle';
  const top = pickTop();
  if (top === undefined) {
    syncListener();
    return;
  }
  const hadMore = stack.length > 1;
  const kept = top.close() === false;
  if (kept || (hadMore && stack.length > 0)) {
    reconcile();
  } else {
    syncListener();
  }
}

/**
 * While a screen, overlay, popup or navigation history is active, the phone's system Back
 * steps through it instead of closing the app. Keeps a single sentinel entry in
 * `window.history` whenever anything is registered, and does nothing inside an iframe.
 */
export function useBackCloses(isOpen: boolean, close: BackHandler, layer: BackLayer = 'overlay') {
  const latest = useRef(close);
  useEffect(() => {
    latest.current = close;
  }, [close]);
  useEffect(() => {
    if (!isOpen || !inTopWindow()) return;
    const entry: BackEntry = {
      id: nextId++,
      layer,
      close: () => latest.current(),
    };
    stack.push(entry);
    reconcile();
    return () => {
      const at = stack.indexOf(entry);
      if (at >= 0) stack.splice(at, 1);
      reconcile();
    };
  }, [isOpen, layer]);
}

/** `useBackCloses` gated on Android (`onPhone()`), leaving desktop and browser demos alone. */
export function usePhoneBack(isOpen: boolean, close: BackHandler, layer: BackLayer = 'overlay') {
  useBackCloses(isOpen && onPhone(), close, layer);
}

/** Tests only: clears registered Back handlers and resets the history sentinel state. */
export function forgetBack(): void {
  stack.length = 0;
  sentinel = 'idle';
  if (listening && typeof window !== 'undefined') {
    window.removeEventListener('popstate', onPop);
    listening = false;
  }
}
