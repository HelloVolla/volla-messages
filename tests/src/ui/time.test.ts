import { describe, expect, it } from "vitest";
import { formatMessageTime } from "../../../ui/src/lib/time";

describe("formatMessageTime", () => {
  it("uses a 24-hour clock for locales that prefer it", () => {
    const timestamp = new Date(2026, 0, 1, 13, 5).getTime();

    expect(formatMessageTime(timestamp, "en-GB")).toBe("13:05");
  });

  it("uses a 12-hour clock for locales that prefer it", () => {
    const timestamp = new Date(2026, 0, 1, 13, 5).getTime();

    expect(formatMessageTime(timestamp, "en-US")).toBe("1:05 PM");
  });
});
