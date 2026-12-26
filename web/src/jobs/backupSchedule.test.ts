import { describe, expect, it } from "vitest";

import { hourLabel } from "./backupSchedule";

describe("scheduled backups", () => {
  it("shows the hour in UTC and here", () => {
    expect(hourLabel(3, 0)).toBe("03:00 UTC");
    expect(hourLabel(3, 60)).toBe("03:00 UTC (04:00 here)");
    expect(hourLabel(23, 90)).toBe("23:00 UTC (00:30 here)");
    expect(hourLabel(1, -300)).toBe("01:00 UTC (20:00 here)");
  });
});
