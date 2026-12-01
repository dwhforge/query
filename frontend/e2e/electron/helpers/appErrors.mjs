/**
 * Fail-fast on unexpected App ErrorBanner (red plaque).
 *
 * Without this, specs often wait 30–180s for a locator that never appears
 * while a Host/schema error already poisoned the session.
 *
 * Auto-attached by launchApp / launchIsolatedSession. Tests that *expect*
 * a banner must allowlist it: `session.errorGuard.allow([/os error 2/i])`.
 *
 * Observed during live Electron E2E (allow only when the spec asserts them):
 * - HostRpcError: Failed to save project: … Is a directory (os error 21)
 * - HostRpcError: Failed to load project: No such file or directory (os error 2)
 * - infer workspace schemas: Join: left_on/right_on must be non-empty…
 * - missing preview Load path / Preview failed…
 * Electron main-process Pipe RangeError (errno 232) is handled in desktop main,
 * not this banner guard.
 */

/**
 * @param {import('@playwright/test').Page} page
 * @param {{ onUnexpected?: (err: Error) => void | Promise<void> }} [opts]
 * @returns {{
 *   trip: Promise<never>,
 *   failure: Error | null,
 *   allow: (patterns?: Array<string|RegExp>) => void,
 *   clearAllow: () => void,
 *   stop: () => Promise<void>,
 * }}
 */
export function attachAppErrorGuard(page, opts = {}) {
  /** @type {{ patterns: RegExp[], stopped: boolean, failure: Error | null }} */
  const ctrl = { patterns: [], stopped: false, failure: null };
  /** @type {(err: Error) => void} */
  let rejectTrip = () => {};
  const trip = new Promise((_, reject) => {
    rejectTrip = reject;
  });
  // Avoid unhandled rejection when the suite closes a clean session.
  trip.catch(() => {});

  const banner = page.getByTestId("app-error-banner");
  const loop = (async () => {
    while (!ctrl.stopped) {
      if (page.isClosed()) break;
      try {
        await banner.waitFor({ state: "attached", timeout: 400 });
      } catch {
        continue;
      }
      if (ctrl.stopped || page.isClosed()) break;

      let text = "";
      try {
        // Prefer full message (data-error-text) over summarized visible copy.
        text = await banner.evaluate((el) => {
          const full = el.getAttribute("data-error-text");
          return (full && full.trim()) || (el.textContent || "").trim();
        });
        text = text.replace(/\s+/g, " ").trim();
      } catch {
        continue;
      }
      if (!text) continue;

      if (ctrl.patterns.some((re) => re.test(text))) {
        // Short polls so stop()/afterEach stay responsive while an
        // allowlisted banner remains on screen for assertions.
        while (!ctrl.stopped && !page.isClosed()) {
          try {
            await banner.waitFor({ state: "detached", timeout: 400 });
            break;
          } catch {
            /* still visible — keep watching */
          }
        }
        continue;
      }

      const err = new Error(
        `Unexpected app error banner (fail-fast):\n${text}`,
      );
      ctrl.failure = err;
      rejectTrip(err);
      ctrl.stopped = true;
      try {
        await opts.onUnexpected?.(err);
      } catch {
        /* ignore teardown races */
      }
      return;
    }
  })();

  return {
    trip,
    get failure() {
      return ctrl.failure;
    },
    allow(patterns = []) {
      ctrl.patterns = patterns.map((p) =>
        p instanceof RegExp ? p : new RegExp(String(p), "i"),
      );
    },
    clearAllow() {
      ctrl.patterns = [];
    },
    async stop() {
      ctrl.stopped = true;
      await loop.catch(() => {});
    },
  };
}

/**
 * Race any wait/assertion against the session error guard.
 * @template T
 * @param {import('@playwright/test').Page} page
 * @param {Promise<T>} work
 * @returns {Promise<T>}
 */
export function raceAppError(page, work) {
  const guard = /** @type {{ trip?: Promise<never> } | undefined} */ (
    /** @type {any} */ (page).__dwhAppErrorGuard
  );
  if (!guard?.trip) return work;
  return Promise.race([work, guard.trip]);
}
