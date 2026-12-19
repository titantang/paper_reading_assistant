import { describe, expect, it, vi } from "vitest";
import { ActivePageSet, type PageSessionHandle } from "./pageLifecycle";

function makeSession() {
  return {
    cancel: vi.fn(),
    cleanup: vi.fn().mockResolvedValue(undefined),
  } satisfies PageSessionHandle;
}

describe("ActivePageSet page virtualization lifecycle", () => {
  it("creates only pages in the visible prefetch window and disposes pages that leave", async () => {
    const created: number[] = [];
    const sessions = new Map<number, ReturnType<typeof makeSession>>();
    const set = new ActivePageSet({
      create: async (index) => {
        created.push(index);
        const session = makeSession();
        sessions.set(index, session);
        return session;
      },
    });

    set.sync([1, 2]);
    await set.whenIdle();
    expect(created).toEqual([1, 2]);
    expect(set.activeIndices()).toEqual([1, 2]);

    set.sync([2, 3]);
    await set.whenIdle();
    expect(created).toEqual([1, 2, 3]);
    expect(set.activeIndices()).toEqual([2, 3]);
    expect(sessions.get(1)!.cancel).toHaveBeenCalledOnce();
    expect(sessions.get(1)!.cleanup).toHaveBeenCalledOnce();
    expect(sessions.get(2)!.cancel).not.toHaveBeenCalled();
    expect(sessions.get(3)!.cancel).not.toHaveBeenCalled();
  });

  it("cancels and cleans up a page that resolves after leaving the window", async () => {
    let resolveCreate!: (session: PageSessionHandle) => void;
    const session = makeSession();
    const other = makeSession();
    const disposed: number[] = [];
    const set = new ActivePageSet({
      create: (index) => {
        if (index === 4) {
          return new Promise<PageSessionHandle>((resolve) => {
            resolveCreate = resolve;
          });
        }
        return Promise.resolve(other);
      },
      onDispose: (index) => disposed.push(index),
    });

    set.sync([4]);
    set.sync([5]);
    expect(disposed).toEqual([4]);
    resolveCreate(session);
    await set.whenIdle();
    expect(session.cancel).toHaveBeenCalledOnce();
    expect(session.cleanup).toHaveBeenCalledOnce();
    expect(other.cancel).not.toHaveBeenCalled();
    expect(set.activeIndices()).toEqual([5]);
  });

  it("waits for an offscreen page cleanup before rendering the same page again", async () => {
    const events: string[] = [];
    let releaseCleanup!: () => void;
    const first = makeSession();
    first.cleanup.mockImplementation(
      () => new Promise<void>((resolve) => { releaseCleanup = resolve; }),
    );
    let count = 0;
    const set = new ActivePageSet({
      create: async (index) => {
        count += 1;
        events.push(`create-${index}-${count}`);
        return count === 1 ? first : makeSession();
      },
    });

    set.sync([1]);
    await set.whenIdle();
    set.sync([]);
    set.sync([1]);
    await Promise.resolve();
    expect(events).toEqual(["create-1-1"]);
    releaseCleanup();
    await set.whenIdle();
    expect(events).toEqual(["create-1-1", "create-1-2"]);
    expect(first.cleanup).toHaveBeenCalledOnce();
  });

  it("clear cancels and cleans up every active page and ignores null sessions", async () => {
    const sessions = new Map<number, ReturnType<typeof makeSession>>();
    const errors: unknown[] = [];
    const set = new ActivePageSet({
      create: async (index) => {
        if (index === 2) return null;
        const session = makeSession();
        sessions.set(index, session);
        return session;
      },
      onError: (_index, error) => errors.push(error),
    });
    set.sync([0, 1, 2]);
    await set.whenIdle();
    expect(set.activeIndices()).toEqual([0, 1]);
    set.clear();
    await set.whenIdle();
    expect(sessions.get(0)!.cancel).toHaveBeenCalledOnce();
    expect(sessions.get(0)!.cleanup).toHaveBeenCalledOnce();
    expect(sessions.get(1)!.cancel).toHaveBeenCalledOnce();
    expect(sessions.get(1)!.cleanup).toHaveBeenCalledOnce();
    expect(set.activeIndices()).toEqual([]);
    expect(errors).toEqual([]);
  });
});
