import test from "node:test";
import assert from "node:assert/strict";
import {
  compareHistoryTimestampsDesc,
  formatHistoryDate,
  formatHistoryDateTime,
  formatHistoryTime,
  matchesHistoryDateFilter,
  parseTransactionTimestamp,
  resolveHistoryTimestamp,
  shiftLocalDateKey,
  toLocalDateKey,
} from "../src/utils/timestamps.ts";

test("UTC ISO instant converts to local date/time without double conversion", () => {
  // 2026-11-29T20:00:00.123Z is:
  // - 2026-11-30 01:30:00.123 in Asia/Kolkata (+05:30) -> localDateKey "2026-11-30"
  // - 2026-11-29 15:00:00.123 in America/New_York (-05:00) -> localDateKey "2026-11-29"
  const iso = "2026-11-29T20:00:00.123Z";
  const parsed = parseTransactionTimestamp(iso);
  assert.ok(parsed);
  assert.equal(parsed.kind, "instant");
  assert.equal(parsed.epochMs, Date.parse(iso));
  assert.equal(parsed.localDateKey, toLocalDateKey(new Date(iso)));

  const dateText = formatHistoryDate(iso);
  const timeText = formatHistoryTime(iso);
  const fullText = formatHistoryDateTime(iso);
  assert.ok(!dateText.includes("Invalid"), `Unexpected dateText: ${dateText}`);
  assert.ok(timeText.length > 0);
  assert.ok(fullText.includes(dateText));
});

test("Midnight boundary filtering uses local calendar day across timezones", () => {
  const tzOffsetMinutes = new Date("2026-11-30T12:00:00Z").getTimezoneOffset();

  // Construct two instants: 23:55 yesterday local and 00:05 today local
  const todayLocalNoon = new Date(2026, 10, 30, 12, 0, 0, 0);
  const today0005Utc = new Date(2026, 10, 30, 0, 5, 0, 0).toISOString();
  const yest2355Utc = new Date(2026, 10, 29, 23, 55, 0, 0).toISOString();

  // Specifically in IST (+05:30, offset -330), 00:05 IST on Nov 30 is 2026-11-29T18:35:00.000Z (previous UTC date!)
  if (tzOffsetMinutes === -330) {
    assert.ok(today0005Utc.startsWith("2026-11-29T18:35"));
  }

  assert.equal(matchesHistoryDateFilter(today0005Utc, "TODAY", undefined, undefined, todayLocalNoon), true);
  assert.equal(matchesHistoryDateFilter(today0005Utc, "YESTERDAY", undefined, undefined, todayLocalNoon), false);
  assert.equal(matchesHistoryDateFilter(yest2355Utc, "TODAY", undefined, undefined, todayLocalNoon), false);
  assert.equal(matchesHistoryDateFilter(yest2355Utc, "YESTERDAY", undefined, undefined, todayLocalNoon), true);

  // LAST_7_DAYS and LAST_30_DAYS
  const sixDaysAgoLocal = new Date(2026, 10, 24, 0, 5, 0, 0).toISOString();
  const eightDaysAgoLocal = new Date(2026, 10, 22, 23, 55, 0, 0).toISOString();
  assert.equal(matchesHistoryDateFilter(sixDaysAgoLocal, "LAST_7_DAYS", undefined, undefined, todayLocalNoon), true);
  assert.equal(matchesHistoryDateFilter(eightDaysAgoLocal, "LAST_7_DAYS", undefined, undefined, todayLocalNoon), false);
  assert.equal(matchesHistoryDateFilter(eightDaysAgoLocal, "LAST_30_DAYS", undefined, undefined, todayLocalNoon), true);

  // CUSTOM local date range must include 00:05 today (even when UTC date differs) and exclude 23:55 yesterday
  assert.equal(matchesHistoryDateFilter(today0005Utc, "CUSTOM", "2026-11-30", "2026-11-30"), true);
  assert.equal(matchesHistoryDateFilter(yest2355Utc, "CUSTOM", "2026-11-30", "2026-11-30"), false);
});

test("Ambiguous date-only legacy records stay on their exact calendar day without fake time", () => {
  const parsed = parseTransactionTimestamp("2026-10-01");
  assert.ok(parsed);
  assert.equal(parsed.kind, "date-only");
  assert.equal(parsed.localDateKey, "2026-10-01");
  assert.equal(formatHistoryTime("2026-10-01"), "Date only");
  assert.ok(formatHistoryDateTime("2026-10-01").includes("(date only)"));
  assert.equal(
    matchesHistoryDateFilter("2026-10-01", "TODAY", undefined, undefined, new Date(2026, 9, 1, 14, 0, 0)),
    true
  );
  assert.equal(
    matchesHistoryDateFilter("2026-10-01", "CUSTOM", "2026-10-01", "2026-10-01"),
    true
  );
});

test("Defensive SystemTime debug parsing and descending chronological sorting work cleanly", () => {
  const winLegacy = "SystemTime { intervals: 134344353312922832 }"; // 2026-09-21T03:35:31.292Z
  const parsedWin = parseTransactionTimestamp(winLegacy);
  assert.ok(parsedWin);
  assert.equal(parsedWin.kind, "instant");
  assert.equal(parsedWin.epochMs, Date.parse("2026-09-21T03:35:31.292Z"));

  const posixLegacy = "SystemTime { tv_sec: 1795968000, tv_nsec: 500000000 }"; // 2026-11-29T16:00:00.500Z
  const parsedPosix = parseTransactionTimestamp(posixLegacy);
  assert.ok(parsedPosix);
  assert.equal(parsedPosix.epochMs, Date.parse("2026-11-29T16:00:00.500Z"));

  // Compare newer POSIX instant vs older Windows instant
  assert.ok(compareHistoryTimestampsDesc(winLegacy, posixLegacy, "pur_win", "sale_posix") > 0);
  assert.ok(compareHistoryTimestampsDesc(posixLegacy, winLegacy, "sale_posix", "pur_win") < 0);

  // Invalid strings do not pass filters or leak Invalid Date
  assert.equal(parseTransactionTimestamp("not-a-date"), null);
  assert.equal(matchesHistoryDateFilter("not-a-date", "LAST_7_DAYS"), false);
  assert.equal(formatHistoryDate("not-a-date"), "—");
  assert.equal(formatHistoryDate("Invalid Date"), "—");
  assert.equal(formatHistoryDate(null), "—");
  assert.equal(formatHistoryDate("   "), "—");
  assert.equal(formatHistoryTime("Invalid Date"), "");
  assert.equal(formatHistoryTime(undefined), "");
  assert.equal(formatHistoryDateTime("bad-value"), "—");
});

test("IST date/time conversion and unified history fallback mapping across all transaction types", () => {
  // Real merchant_os.db Windows SystemTime value -> 2026-11-29T17:26:46.897Z -> IST 2026-11-29 22:56:46
  const legacySale = parseTransactionTimestamp("SystemTime { intervals: 134404468068978407 }");
  assert.ok(legacySale);
  assert.equal(
    new Intl.DateTimeFormat("en-CA", {
      timeZone: "Asia/Kolkata",
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
    }).format(legacySale.date),
    "2026-11-29"
  );
  assert.equal(
    new Intl.DateTimeFormat("en-GB", {
      timeZone: "Asia/Kolkata",
      hour12: false,
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    }).format(legacySale.date),
    "22:56:46"
  );

  // Midnight rollover into next IST day (2026-11-29T18:45:00Z -> 2026-11-30 00:15:00 IST)
  const naiveUtc = parseTransactionTimestamp("2026-11-29T18:45:00");
  assert.ok(naiveUtc);
  assert.equal(naiveUtc.epochMs, Date.parse("2026-11-29T18:45:00Z"));
  assert.equal(
    new Intl.DateTimeFormat("en-CA", {
      timeZone: "Asia/Kolkata",
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
    }).format(naiveUtc.date),
    "2026-11-30"
  );
  assert.equal(
    new Intl.DateTimeFormat("en-GB", {
      timeZone: "Asia/Kolkata",
      hour12: false,
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    }).format(naiveUtc.date),
    "00:15:00"
  );

  // All 5 transaction types surface valid non-"Invalid Date" display & fallback resolution
  const unifiedRows = [
    { transactionType: "SALE", createdAt: "2026-11-29T17:26:46.897Z", transactionDate: "2026-11-29T17:26:45Z" },
    { transactionType: "PURCHASE", createdAt: "2026-11-29T10:00:00Z", transactionDate: "2026-11-29T09:59:00Z" },
    { transactionType: "EXPENSE", createdAt: "   ", transactionDate: "2026-11-29T14:30:00Z" },
    { transactionType: "CUSTOMER_RETURN", createdAt: "2026-11-29T16:15:00Z", transactionDate: "2026-11-29T16:15:00Z" },
    { transactionType: "SUPPLIER_RETURN", createdAt: "2026-11-29T11:20:00Z", transactionDate: "2026-11-29T11:20:00Z" },
  ];

  for (const row of unifiedRows) {
    const resolved = resolveHistoryTimestamp(row.createdAt, row.transactionDate);
    assert.ok(resolved, `Expected resolved timestamp for ${row.transactionType}`);
    const dateDisplay = formatHistoryDate(resolved);
    const timeDisplay = formatHistoryTime(resolved);
    const fullDisplay = formatHistoryDateTime(resolved);
    assert.ok(!dateDisplay.includes("Invalid") && dateDisplay !== "—", dateDisplay);
    assert.ok(!timeDisplay.includes("Invalid") && timeDisplay.length > 0, timeDisplay);
    assert.ok(!fullDisplay.includes("Invalid") && fullDisplay !== "—", fullDisplay);
  }
});

test("shiftLocalDateKey handles Daily Summary Today, Previous Day, month, year, and leap boundaries", () => {
  assert.equal(shiftLocalDateKey("2026-12-01", -1), "2026-11-30");
  assert.equal(shiftLocalDateKey("2026-11-30", 1), "2026-12-01");
  assert.equal(shiftLocalDateKey("2026-01-01", -1), "2025-12-31");
  assert.equal(shiftLocalDateKey("2025-12-31", 1), "2026-01-01");
  assert.equal(shiftLocalDateKey("2024-03-01", -1), "2024-02-29");
  assert.equal(shiftLocalDateKey("invalid", 0), toLocalDateKey(new Date()));
});
