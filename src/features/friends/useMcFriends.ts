import { useEffect, useState } from 'react';
import type { McFriendsView } from '../../lib/contracts';
import { ipc, onMcFriendsState } from '../../lib/ipc';

/** The last view read this run: the tab draws it at once while it asks anew. */
let last: McFriendsView | null = null;

/** Forgets the view read this run (tests start afresh). */
export function forgetMcFriendsView() {
  last = null;
}

/** Keeps a view a command answered, so the tab draws it again at once. */
export function keepMcFriendsView(view: McFriendsView) {
  last = view;
}

/**
 * Minecraft's own friends as the core keeps them; null until read. While a
 * screen uses it, the core keeps the list up to date at the game's pace.
 */
export function useMcFriends(): McFriendsView | null {
  const [view, setView] = useState<McFriendsView | null>(last);
  useEffect(() => {
    let live = true;
    let heard = false;
    const stop = onMcFriendsState((next) => {
      heard = true;
      last = next;
      if (live) setView(next);
    });
    void ipc.mcFriendsOpen(true).catch(() => undefined);
    void ipc
      .mcFriendsState()
      .then((first) => {
        if (heard) return;
        last = first;
        if (live) setView(first);
      })
      .catch(() => undefined);
    return () => {
      live = false;
      stop();
      void ipc.mcFriendsOpen(false).catch(() => undefined);
    };
  }, []);
  return view;
}

/**
 * Minecraft's own friends as the core has them, without asking the service for anything
 * or keeping the list up to date: for the rail's badge and the tab's label.
 */
export function useMcPeek(): McFriendsView | null {
  const [view, setView] = useState<McFriendsView | null>(last);
  useEffect(() => {
    let live = true;
    let heard = false;
    const stop = onMcFriendsState((next) => {
      heard = true;
      if (live) setView(next);
    });
    void ipc
      .mcFriendsState()
      .then((first) => {
        if (live && !heard) setView(first);
      })
      .catch(() => undefined);
    return () => {
      live = false;
      stop();
    };
  }, []);
  return view;
}

/** Requests waiting in Minecraft's list. */
export function mcWaitingIn(view: McFriendsView | null): number {
  return view?.shown === 'ready' ? view.incoming.length : 0;
}

/** True when the tab has something of its own to show: not turned off, an account saved. */
export function mcShown(view: McFriendsView | null): boolean {
  return view !== null && view.shown !== 'off' && view.shown !== 'noAccount';
}
