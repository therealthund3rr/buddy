import type { BubbleOptions } from "./bubble/bubble";

/**
 * Keeps a notice (calibration result, water progress) from replacing a reminder that is open in
 * the bubble: while `blocked()` is true the notice waits, and `release()` shows it once the
 * reminder has been answered or withdrawn. Only the latest waiting notice is kept.
 */
export interface NoticeQueue {
  show(options: BubbleOptions): void;
  /** Shows the waiting notice, if there is one and nothing blocks any more. */
  release(): void;
}

export function createNoticeQueue(blocked: () => boolean, display: (options: BubbleOptions) => void): NoticeQueue {
  let waiting: BubbleOptions | null = null;
  return {
    show(options) {
      if (blocked()) waiting = options;
      else display(options);
    },
    release() {
      if (waiting === null || blocked()) return;
      const options = waiting;
      waiting = null;
      display(options);
    },
  };
}
