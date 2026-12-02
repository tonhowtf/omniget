import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const NAV_KEYS: Record<string, string> = { "1": "/", "2": "/downloads", ",": "/settings" };

function nonEmptyList(value: unknown): boolean {
  if (Array.isArray(value)) return value.length > 0;
  if (value && typeof value === "object" && "items" in value) {
    const items = (value as { items?: unknown }).items;
    return Array.isArray(items) && items.length > 0;
  }
  return false;
}

export function createModalTriggers(opts: {
  getPathname: () => string;
  navigate: (href: string) => void;
  wmbEnabled: () => boolean;
  telegramEnabled: () => boolean;
}) {
  const state = $state({
    shortcutsRequested: false,
    shortcutsOpen: false,
    confirmCloseRequested: false,
    confirmCloseCount: 0,
    recoveryRequested: false,
    wmbRequested: false,
    connectRequested: false,
    telegramRequested: false,
    socialRequested: false,
  });

  function start(): () => void {
    let disposed = false;
    const unsubs: (() => void)[] = [];
    const keep = (fn: () => void) => {
      if (disposed) fn();
      else unsubs.push(fn);
    };

    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName?.toLowerCase();
      if (
        tag === "input" ||
        tag === "textarea" ||
        tag === "select" ||
        target?.isContentEditable
      ) {
        return;
      }
      if (
        (e.ctrlKey && !e.altKey && !e.metaKey && (e.key === "?" || e.key === "/")) ||
        (!e.ctrlKey && !e.altKey && !e.metaKey && e.key === "?")
      ) {
        e.preventDefault();
        state.shortcutsRequested = true;
        state.shortcutsOpen = !state.shortcutsOpen;
        return;
      }
      const navTarget = NAV_KEYS[e.key];
      if (
        navTarget &&
        e.ctrlKey &&
        !e.altKey &&
        !e.metaKey &&
        !e.shiftKey &&
        !opts.getPathname().startsWith("/world")
      ) {
        e.preventDefault();
        state.shortcutsOpen = false;
        opts.navigate(navTarget);
      }
    };
    window.addEventListener("keydown", onKey);
    unsubs.push(() => window.removeEventListener("keydown", onKey));

    listen<number>("exit-confirm-required", (ev) => {
      state.confirmCloseCount = typeof ev.payload === "number" ? ev.payload : 0;
      state.confirmCloseRequested = true;
    })
      .then(keep)
      .catch(() => {});

    listen("recovery-available", () => {
      state.recoveryRequested = true;
    })
      .then(keep)
      .catch(() => {});

    listen("washmybelly-approval", () => {
      state.wmbRequested = true;
    })
      .then(keep)
      .catch(() => {});

    listen("connect-request", () => {
      state.connectRequested = true;
    })
      .then(keep)
      .catch(() => {});

    listen("telegram-approval-request", () => {
      state.telegramRequested = true;
    })
      .then(keep)
      .catch(() => {});

    listen("social-approval-request", () => {
      state.socialRequested = true;
    })
      .then(keep)
      .catch(() => {});

    const probe = <T>(cmd: string, onNonEmpty: () => void) => {
      invoke<T>(cmd)
        .then((res) => {
          if (!disposed && nonEmptyList(res)) onNonEmpty();
        })
        .catch(() => {});
    };

    probe("get_recovery_items", () => {
      state.recoveryRequested = true;
    });
    probe("connect_pending", () => {
      state.connectRequested = true;
    });
    if (opts.wmbEnabled()) {
      probe("washmybelly_approvals", () => {
        state.wmbRequested = true;
      });
    }
    if (opts.telegramEnabled()) {
      invoke("telegram_call", { command: "telegram_approval_list", args: {} })
        .then((res) => {
          if (!disposed && nonEmptyList(res)) state.telegramRequested = true;
        })
        .catch(() => {});
    }
    probe("social_approval_list", () => {
      state.socialRequested = true;
    });

    return () => {
      disposed = true;
      for (const fn of unsubs) fn();
    };
  }

  return { state, start };
}
