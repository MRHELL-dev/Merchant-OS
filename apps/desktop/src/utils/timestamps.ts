/**
 * Deterministic offline-first timestamp parsing, local timezone formatting,
 * and local calendar date filtering for Sales & Purchase History.
 */

export type HistoryDateFilter =
  | "ALL"
  | "TODAY"
  | "YESTERDAY"
  | "LAST_7_DAYS"
  | "LAST_30_DAYS"
  | "CUSTOM";

export interface ParsedTransactionTimestamp {
  kind: "instant" | "date-only";
  /** Calendar date YYYY-MM-DD in the merchant's local timezone */
  localDateKey: string;
  /** Valid local-representing Date (for date-only, local midnight without UTC shift) */
  date: Date;
  /** Epoch milliseconds for chronological ordering */
  epochMs: number;
}

function pad2(n: number): string {
  return n < 10 ? `0${n}` : `${n}`;
}

/** Formats a JS Date into local calendar `YYYY-MM-DD` (never UTC `.toISOString()`). */
export function toLocalDateKey(date: Date): string {
  return `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}`;
}

/** Shifts a `YYYY-MM-DD` calendar date string by `deltaDays` safely in local calendar math. */
export function shiftLocalDateKey(dateKey: string, deltaDays: number): string {
  const match = dateKey.trim().match(/^(\d{4})-(\d{2})-(\d{2})$/);
  const base = match
    ? new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]), 12, 0, 0, 0)
    : new Date();
  base.setDate(base.getDate() + deltaDays);
  return toLocalDateKey(base);
}

function localDaysAgo(now: Date, days: number): Date {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() - days);
}

/**
 * Parses backend UTC ISO-8601 instants, legacy `SystemTime` debug strings,
 * space-separated UTC datetimes, and ambiguous date-only (`YYYY-MM-DD`) values
 * without applying UTC-to-local shift to date-only strings or double-converting.
 */
export function parseTransactionTimestamp(
  raw: string | undefined | null
): ParsedTransactionTimestamp | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;

  // 1. Ambiguous date-only legacy values: preserve exact local calendar date, no fake time
  const dateOnlyMatch = trimmed.match(/^(\d{4})-(\d{2})-(\d{2})$/);
  if (dateOnlyMatch) {
    const year = Number(dateOnlyMatch[1]);
    const month = Number(dateOnlyMatch[2]);
    const day = Number(dateOnlyMatch[3]);
    const localDate = new Date(year, month - 1, day, 0, 0, 0, 0);
    if (
      isNaN(localDate.getTime()) ||
      localDate.getFullYear() !== year ||
      localDate.getMonth() !== month - 1 ||
      localDate.getDate() !== day
    ) {
      return null;
    }
    return {
      kind: "date-only",
      localDateKey: trimmed,
      date: localDate,
      epochMs: localDate.getTime(),
    };
  }

  // 2. Windows FILETIME SystemTime debug fallback
  if (trimmed.includes("intervals:")) {
    const match = trimmed.match(/intervals:\s*(\d+)/);
    if (match && match[1]) {
      try {
        const intervals = BigInt(match[1]);
        if (intervals >= 116444736000000000n) {
          const unixMillis = Number((intervals - 116444736000000000n) / 10000n);
          const d = new Date(unixMillis);
          if (!isNaN(d.getTime())) {
            return {
              kind: "instant",
              localDateKey: toLocalDateKey(d),
              date: d,
              epochMs: d.getTime(),
            };
          }
        }
      } catch {
        // Ignore BigInt parse failures
      }
    }
  }

  // 3. POSIX SystemTime debug fallback
  if (trimmed.includes("tv_sec:")) {
    const secMatch = trimmed.match(/tv_sec:\s*(\d+)/);
    const nsecMatch = trimmed.match(/tv_nsec:\s*(\d+)/);
    if (secMatch && secMatch[1]) {
      const secs = Number(secMatch[1]);
      const nsecs = nsecMatch && nsecMatch[1] ? Number(nsecMatch[1]) : 0;
      const d = new Date(secs * 1000 + Math.floor(nsecs / 1e6));
      if (!isNaN(d.getTime())) {
        return {
          kind: "instant",
          localDateKey: toLocalDateKey(d),
          date: d,
          epochMs: d.getTime(),
        };
      }
    }
  }

  // 4. Space-separated or naive-T SQLite UTC datetime ("YYYY-MM-DD HH:MM[:SS]" or "YYYY-MM-DDTHH:MM[:SS]")
  let normalized = trimmed;
  if (/^\d{4}-\d{2}-\d{2}\s+\d{2}:\d{2}(:\d{2}(\.\d+)?)?(\s*(UTC|GMT))?$/i.test(trimmed)) {
    const withoutZoneLabel = trimmed.replace(/\s*(UTC|GMT)$/i, "").trim();
    normalized = `${withoutZoneLabel.replace(/\s+/, "T")}Z`;
  } else if (/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(:\d{2}(\.\d+)?)?$/.test(trimmed)) {
    normalized = `${trimmed}Z`;
  }

  const parsed = new Date(normalized);
  if (isNaN(parsed.getTime())) {
    return null;
  }

  return {
    kind: "instant",
    localDateKey: toLocalDateKey(parsed),
    date: parsed,
    epochMs: parsed.getTime(),
  };
}

/** Resolves the first parseable timestamp between primary (`createdAt`) and fallback (`transactionDate`). */
export function resolveHistoryTimestamp(
  primary?: string | null,
  fallback?: string | null
): string | null {
  if (parseTransactionTimestamp(primary)) return primary!.trim();
  if (parseTransactionTimestamp(fallback)) return fallback!.trim();
  return null;
}

/** Formats local calendar date cleanly; never surfaces `Invalid Date` for corrupt or missing values. */
export function formatHistoryDate(raw: string | undefined | null): string {
  const parsed = parseTransactionTimestamp(raw);
  if (!parsed) return "—";
  return parsed.date.toLocaleDateString();
}

/** Formats local time with seconds precision; omits fabricated times on date-only or invalid records. */
export function formatHistoryTime(raw: string | undefined | null): string {
  const parsed = parseTransactionTimestamp(raw);
  if (!parsed) return "";
  if (parsed.kind === "date-only") return "Date only";
  return parsed.date.toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

/** Formats full local date and time (preserving seconds) consistently across modals and receipts. */
export function formatHistoryDateTime(raw: string | undefined | null): string {
  const parsed = parseTransactionTimestamp(raw);
  if (!parsed) return "—";
  if (parsed.kind === "date-only") {
    return `${parsed.date.toLocaleDateString()} (date only)`;
  }
  return `${parsed.date.toLocaleDateString()} ${parsed.date.toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  })}`;
}

/** Evaluates History date filters in the merchant's local timezone around midnight boundaries. */
export function matchesHistoryDateFilter(
  rawTimestamp: string | undefined | null,
  filter: HistoryDateFilter,
  customStartDate?: string,
  customEndDate?: string,
  now: Date = new Date()
): boolean {
  if (filter === "ALL") return true;

  const parsed = parseTransactionTimestamp(rawTimestamp);
  if (!parsed) return false;

  const todayKey = toLocalDateKey(now);

  if (filter === "TODAY") {
    return parsed.localDateKey === todayKey;
  }
  if (filter === "YESTERDAY") {
    return parsed.localDateKey === toLocalDateKey(localDaysAgo(now, 1));
  }
  if (filter === "LAST_7_DAYS") {
    const startKey = toLocalDateKey(localDaysAgo(now, 6));
    return parsed.localDateKey >= startKey && parsed.localDateKey <= todayKey;
  }
  if (filter === "LAST_30_DAYS") {
    const startKey = toLocalDateKey(localDaysAgo(now, 29));
    return parsed.localDateKey >= startKey && parsed.localDateKey <= todayKey;
  }
  if (filter === "CUSTOM") {
    if (customStartDate && parsed.localDateKey < customStartDate) return false;
    if (customEndDate && parsed.localDateKey > customEndDate) return false;
    return true;
  }

  return true;
}

/** Formats a device timestamp safely to local date, returning "—" when missing or invalid. */
export function formatDeviceDate(raw: string | undefined | null): string {
  return formatHistoryDate(raw);
}

/**
 * Formats subscription/license lifecycle timestamps using local date & time parsing.
 * Empty/null values return `emptyFallback` (e.g. "Never (Perpetual / Unrestricted)" or "—");
 * corrupt non-empty values return "—".
 */
export function formatSubscriptionTimestamp(
  raw: string | undefined | null,
  emptyFallback: string = "—"
): string {
  if (!raw || !raw.trim()) return emptyFallback;
  return formatHistoryDateTime(raw);
}

/** Comparator for descending chronological order across Sales and Purchase History items. */
export function compareHistoryTimestampsDesc(
  aRaw: string | undefined | null,
  bRaw: string | undefined | null,
  aId: string,
  bId: string
): number {
  const aEpoch = parseTransactionTimestamp(aRaw)?.epochMs ?? Number.NEGATIVE_INFINITY;
  const bEpoch = parseTransactionTimestamp(bRaw)?.epochMs ?? Number.NEGATIVE_INFINITY;
  if (bEpoch !== aEpoch) return bEpoch - aEpoch;
  return bId.localeCompare(aId);
}
