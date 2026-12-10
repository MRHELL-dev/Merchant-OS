export interface DatabaseStatusDisplay {
  label: string;
  isReady: boolean;
  tooltip: string;
}

const CONNECTED_TOOLTIP =
  "Merchant OS stores sales, inventory, and shop records in your local database so POS and business operations work offline.";
const UNAVAILABLE_TOOLTIP =
  "The local database connection is currently unavailable. Check local storage permissions or restart Merchant OS.";

/**
 * Formats raw backend systemStatus.database values for user-facing header telemetry
 * while preserving underlying IPC contracts and disconnected/error diagnostics.
 */
export function formatDatabaseStatusDisplay(
  rawStatus: string | null | undefined
): DatabaseStatusDisplay {
  const normalized = (rawStatus ?? "").trim();
  const lower = normalized.toLowerCase();

  if (!normalized) {
    return {
      label: "Local Database — Checking",
      isReady: false,
      tooltip: CONNECTED_TOOLTIP,
    };
  }

  if (
    lower.includes("disconnected") ||
    lower.includes("unavailable") ||
    lower.includes("error") ||
    lower.includes("failed") ||
    lower.includes("offline")
  ) {
    return {
      label: "Local Database — Unavailable",
      isReady: false,
      tooltip: UNAVAILABLE_TOOLTIP,
    };
  }

  if (lower.includes("connected") || lower.includes("ready")) {
    return {
      label: "Local Database — Ready",
      isReady: true,
      tooltip: CONNECTED_TOOLTIP,
    };
  }

  return {
    label: normalized,
    isReady: true,
    tooltip: CONNECTED_TOOLTIP,
  };
}
