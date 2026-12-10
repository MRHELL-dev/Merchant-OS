/**
 * System Status & Health IPC Service
 *
 * Provides typed operations for checking local application runtime readiness,
 * database connectivity, and backend subsystem health via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type { SystemStatus } from "@merchant-os/shared";

/**
 * Queries the current system runtime status, database connection state,
 * and environment diagnostic details.
 */
export async function getSystemStatus(): Promise<SystemStatus> {
  return invoke<SystemStatus>("get_system_status");
}

export const systemService = {
  getSystemStatus,
};

