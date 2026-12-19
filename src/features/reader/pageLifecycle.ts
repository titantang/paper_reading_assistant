export interface PageSessionHandle {
  cancel(): void;
  cleanup(): Promise<void> | void;
}

export interface ActivePageSetOptions {
  create: (pageIndex: number) => Promise<PageSessionHandle | null>;
  onDispose?: (pageIndex: number) => void;
  onError?: (pageIndex: number, error: unknown) => void;
}

interface Entry {
  pageIndex: number;
  active: boolean;
  session: PageSessionHandle | null;
}

/**
 * Keeps active PDF page sessions in sync with the visible page window.
 *
 * - Pages leaving the window are cancelled and cleaned up immediately.
 * - Pages entering are created only after any pending cleanup for the same
 *   page has finished (so an old `page.cleanup()` never tears down a new
 *   render).
 * - A page removed while its `create` promise is still pending is cancelled
 *   and cleaned up as soon as it resolves.
 */
export class ActivePageSet {
  private readonly entries = new Map<number, Entry>();
  private readonly pendingCleanups = new Map<number, Promise<void>>();
  private readonly inFlight = new Set<Promise<void>>();
  private readonly options: ActivePageSetOptions;

  constructor(options: ActivePageSetOptions) {
    this.options = options;
  }

  sync(visibleIndices: readonly number[]): void {
    const next = new Set(
      visibleIndices.filter((index) => Number.isInteger(index) && index >= 0),
    );
    for (const [index, entry] of [...this.entries]) {
      if (!next.has(index)) {
        this.entries.delete(index);
        this.disposeEntry(entry);
      }
    }
    for (const index of next) {
      if (this.entries.has(index)) {
        continue;
      }
      const entry: Entry = { pageIndex: index, active: true, session: null };
      this.entries.set(index, entry);
      this.track(this.activate(index, entry));
    }
  }

  clear(): void {
    const entries = [...this.entries.values()];
    this.entries.clear();
    for (const entry of entries) {
      this.disposeEntry(entry);
    }
  }

  activeIndices(): number[] {
    return [...this.entries.keys()].sort((left, right) => left - right);
  }

  /** Wait for in-flight page creations and cleanups (used by tests and close). */
  async whenIdle(): Promise<void> {
    while (this.inFlight.size > 0) {
      await Promise.all([...this.inFlight]);
    }
  }

  private async activate(index: number, entry: Entry): Promise<void> {
    try {
      const pending = this.pendingCleanups.get(index);
      if (pending) {
        await pending.catch(() => {});
      }
      if (!entry.active || this.entries.get(index) !== entry) {
        return;
      }
      const session = await this.options.create(index);
      if (!session) {
        if (this.entries.get(index) === entry) {
          this.entries.delete(index);
        }
        return;
      }
      if (!entry.active || this.entries.get(index) !== entry) {
        session.cancel();
        this.trackCleanup(index, Promise.resolve().then(() => session.cleanup()));
        return;
      }
      entry.session = session;
    } catch (error) {
      if (this.entries.get(index) === entry) {
        this.entries.delete(index);
      }
      this.options.onError?.(index, error);
    }
  }

  private disposeEntry(entry: Entry): void {
    entry.active = false;
    const session = entry.session;
    entry.session = null;
    if (session) {
      try {
        session.cancel();
      } catch {
        // Cancellation failures must not block cleanup of other pages.
      }
      this.trackCleanup(
        entry.pageIndex,
        Promise.resolve().then(() => session.cleanup()),
      );
    }
    this.options.onDispose?.(entry.pageIndex);
  }

  private trackCleanup(index: number, cleanup: Promise<void>): void {
    const previous = this.pendingCleanups.get(index);
    const chained = (async () => {
      if (previous) {
        await previous.catch(() => {});
      }
      try {
        await cleanup;
      } catch {
        // Cleanup errors are non-fatal; the page DOM is replaced on re-render.
      }
    })();
    this.pendingCleanups.set(index, chained);
    this.track(
      chained.finally(() => {
        if (this.pendingCleanups.get(index) === chained) {
          this.pendingCleanups.delete(index);
        }
      }),
    );
  }

  private track(task: Promise<void>): void {
    this.inFlight.add(task);
    void task.finally(() => {
      this.inFlight.delete(task);
    });
  }
}
