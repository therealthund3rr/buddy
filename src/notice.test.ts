import { describe, expect, it } from "vitest";
import type { BubbleOptions } from "./bubble/bubble";
import { createNoticeQueue } from "./notice";

const notice = (text: string): BubbleOptions => ({ text });

describe("createNoticeQueue", () => {
  it("shows a notice at once when nothing is open", () => {
    const shown: string[] = [];
    const queue = createNoticeQueue(() => false, (o) => shown.push(o.text));
    queue.show(notice("progresso"));
    expect(shown).toEqual(["progresso"]);
  });

  it("holds a notice back while a reminder is open and shows it when released", () => {
    let open = true;
    const shown: string[] = [];
    const queue = createNoticeQueue(() => open, (o) => shown.push(o.text));
    queue.show(notice("calibrazione fatta"));
    expect(shown).toEqual([]);
    queue.release();
    expect(shown, "still open: still held").toEqual([]);
    open = false;
    queue.release();
    expect(shown).toEqual(["calibrazione fatta"]);
    queue.release();
    expect(shown, "shown only once").toEqual(["calibrazione fatta"]);
  });

  it("keeps only the latest waiting notice", () => {
    let open = true;
    const shown: string[] = [];
    const queue = createNoticeQueue(() => open, (o) => shown.push(o.text));
    queue.show(notice("vecchio"));
    queue.show(notice("nuovo"));
    open = false;
    queue.release();
    expect(shown).toEqual(["nuovo"]);
  });
});
