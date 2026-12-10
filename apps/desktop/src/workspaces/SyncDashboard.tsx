import { useState, useEffect, useCallback } from "react";
import { syncService } from "../services";
import {
  SyncWorkerStatusDto,
  DeviceSyncStatusDto,
  ConflictDetailDto,
} from "@merchant-os/shared";
import ConflictCenter from "./ConflictCenter";

interface SyncDashboardProps {
  onClose?: () => void;
}

export default function SyncDashboard({ onClose }: SyncDashboardProps) {
  const [activeTab, setActiveTab] = useState<"overview" | "devices" | "conflicts">("overview");
  const [workerStatus, setWorkerStatus] = useState<SyncWorkerStatusDto | null>(null);
  const [devices, setDevices] = useState<DeviceSyncStatusDto[]>([]);
  const [conflicts, setConflicts] = useState<ConflictDetailDto[]>([]);
  const [loading, setLoading] = useState<boolean>(false);
  const [syncingNow, setSyncingNow] = useState<boolean>(false);
  const [retryingFailed, setRetryingFailed] = useState<boolean>(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [successMessage, setSuccessMessage] = useState<string | null>(null);

  // Retrieve current active cloud session token from storage
  const getSessionToken = (): string => {
    return (
      sessionStorage.getItem("cloud_session_token") ||
      localStorage.getItem("cloud_session_token") ||
      sessionStorage.getItem("auth_token") ||
      "dev_local_cloud_token"
    );
  };

  const loadData = useCallback(async () => {
    setLoading(true);
    setErrorMessage(null);
    const token = getSessionToken();

    try {
      // 1. Get worker status
      const status = await syncService.getSyncWorkerStatus();
      setWorkerStatus(status);

      // 2. Get device statuses
      try {
        const deviceList = await syncService.getDeviceSyncStatuses(token);
        setDevices(deviceList);
      } catch {
        // devices might be empty or fallback if session not established
      }

      // 3. Get conflicts
      try {
        const conflictList = await syncService.listSyncConflicts(token);
        setConflicts(conflictList);
      } catch {
        // conflicts might be empty
      }
    } catch (err: unknown) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    loadData();
    // Auto-refresh status every 4 seconds
    const interval = setInterval(loadData, 4000);
    return () => clearInterval(interval);
  }, [loadData]);

  const handleSyncNow = async () => {
    setSyncingNow(true);
    setErrorMessage(null);
    setSuccessMessage(null);
    try {
      const result = await syncService.tickSyncWorkerNow();

      if (result.isOffline) {
        setErrorMessage("Device is currently OFFLINE. Sync was safely skipped without blocking operations.");
      } else {
        setSuccessMessage(
          `Sync cycle completed: ${result.pushedCount} pushed, ${result.pulledCount} pulled (${result.appliedCount} applied locally).`
        );
      }
      await loadData();
    } catch (err: unknown) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setSyncingNow(false);
    }
  };

  const handleRetryFailed = async () => {
    setRetryingFailed(true);
    setErrorMessage(null);
    setSuccessMessage(null);
    try {
      const token = getSessionToken();
      const count = await syncService.retryFailedSyncEvents(token);
      setSuccessMessage(`Reset ${count} failed event(s) to PENDING for immediate retry.`);
      await loadData();
    } catch (err: unknown) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setRetryingFailed(false);
    }
  };

  const handleToggleOnline = async () => {
    if (!workerStatus) return;
    const newOnline = !workerStatus.isOnline;
    try {
      await syncService.setSyncWorkerOnline(newOnline);
      setSuccessMessage(newOnline ? "Network marked ONLINE." : "Network marked OFFLINE (offline simulation mode active).");
      await loadData();
    } catch (err: unknown) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    }
  };

  const getStatusBadge = (status?: string, isOnline?: boolean) => {
    if (!isOnline || status === "OFFLINE") {
      return (
        <span style={{ backgroundColor: "#475569", color: "#f8fafc", padding: "4px 10px", borderRadius: "12px", fontSize: "12px", fontWeight: "600" }}>
          OFFLINE
        </span>
      );
    }
    switch (status) {
      case "CONNECTED":
        return (
          <span style={{ backgroundColor: "#065f46", color: "#34d399", padding: "4px 10px", borderRadius: "12px", fontSize: "12px", fontWeight: "600" }}>
            CONNECTED
          </span>
        );
      case "SYNCING":
        return (
          <span style={{ backgroundColor: "#1e3a8a", color: "#60a5fa", padding: "4px 10px", borderRadius: "12px", fontSize: "12px", fontWeight: "600" }}>
            SYNCING...
          </span>
        );
      case "FAILED":
        return (
          <span style={{ backgroundColor: "#7f1d1d", color: "#f87171", padding: "4px 10px", borderRadius: "12px", fontSize: "12px", fontWeight: "600" }}>
            FAILED
          </span>
        );
      default:
        return (
          <span style={{ backgroundColor: "#334155", color: "#cbd5e1", padding: "4px 10px", borderRadius: "12px", fontSize: "12px", fontWeight: "600" }}>
            {status || "UNKNOWN"}
          </span>
        );
    }
  };

  return (
    <div
      style={{
        minHeight: "100vh",
        backgroundColor: "#090d16",
        color: "#f1f5f9",
        fontFamily: "Inter, system-ui, -apple-system, sans-serif",
        padding: "24px",
      }}
    >
      {/* Header bar */}
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          borderBottom: "1px solid #1e293b",
          paddingBottom: "16px",
          marginBottom: "24px",
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: "12px" }}>
          <div style={{ fontSize: "24px" }}>🔄</div>
          <div>
            <h1 style={{ margin: 0, fontSize: "20px", fontWeight: "700", letterSpacing: "-0.02em" }}>
              Cloud Sync Dashboard
            </h1>
            <p style={{ margin: "2px 0 0", fontSize: "12px", color: "#94a3b8" }}>
              Background Synchronization Engine
              {loading && <span style={{ color: "#38bdf8", marginLeft: "8px" }}>⟳ Updating...</span>}
            </p>
          </div>
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: "12px" }}>
          {getStatusBadge(workerStatus?.status, workerStatus?.isOnline)}

          <button
            onClick={handleToggleOnline}
            style={{
              backgroundColor: workerStatus?.isOnline ? "#1e293b" : "#0284c7",
              color: "#f8fafc",
              border: "1px solid #334155",
              borderRadius: "6px",
              padding: "6px 12px",
              fontSize: "12px",
              cursor: "pointer",
            }}
          >
            {workerStatus?.isOnline ? "Simulate Offline" : "Go Online"}
          </button>

          <button
            onClick={handleSyncNow}
            disabled={syncingNow}
            style={{
              backgroundColor: syncingNow ? "#0284c7" : "#0ea5e9",
              color: "#ffffff",
              border: "none",
              borderRadius: "6px",
              padding: "6px 14px",
              fontSize: "12px",
              fontWeight: "600",
              cursor: syncingNow ? "wait" : "pointer",
            }}
          >
            {syncingNow ? "Syncing..." : "Sync Now"}
          </button>

          {onClose && (
            <button
              onClick={onClose}
              style={{
                backgroundColor: "#1e293b",
                color: "#94a3b8",
                border: "1px solid #334155",
                borderRadius: "6px",
                padding: "6px 12px",
                fontSize: "12px",
                cursor: "pointer",
              }}
            >
              ✕ Close
            </button>
          )}
        </div>
      </div>

      {/* Notifications */}
      {errorMessage && (
        <div
          style={{
            backgroundColor: "#450a0a",
            border: "1px solid #991b1b",
            color: "#fca5a5",
            borderRadius: "6px",
            padding: "10px 14px",
            marginBottom: "16px",
            fontSize: "13px",
          }}
        >
          ⚠️ {errorMessage}
        </div>
      )}

      {successMessage && (
        <div
          style={{
            backgroundColor: "#064e3b",
            border: "1px solid #059669",
            color: "#6ee7b7",
            borderRadius: "6px",
            padding: "10px 14px",
            marginBottom: "16px",
            fontSize: "13px",
          }}
        >
          ✓ {successMessage}
        </div>
      )}

      {/* Nav Tabs */}
      <div style={{ display: "flex", gap: "8px", borderBottom: "1px solid #1e293b", marginBottom: "20px" }}>
        <button
          onClick={() => setActiveTab("overview")}
          style={{
            backgroundColor: "transparent",
            color: activeTab === "overview" ? "#38bdf8" : "#94a3b8",
            border: "none",
            borderBottom: activeTab === "overview" ? "2px solid #38bdf8" : "2px solid transparent",
            padding: "8px 16px",
            fontSize: "13px",
            fontWeight: "600",
            cursor: "pointer",
          }}
        >
          Overview & Metrics
        </button>

        <button
          onClick={() => setActiveTab("devices")}
          style={{
            backgroundColor: "transparent",
            color: activeTab === "devices" ? "#38bdf8" : "#94a3b8",
            border: "none",
            borderBottom: activeTab === "devices" ? "2px solid #38bdf8" : "2px solid transparent",
            padding: "8px 16px",
            fontSize: "13px",
            fontWeight: "600",
            cursor: "pointer",
          }}
        >
          Device Status ({devices.length})
        </button>

        <button
          onClick={() => setActiveTab("conflicts")}
          style={{
            backgroundColor: "transparent",
            color: activeTab === "conflicts" ? "#f59e0b" : "#94a3b8",
            border: "none",
            borderBottom: activeTab === "conflicts" ? "2px solid #f59e0b" : "2px solid transparent",
            padding: "8px 16px",
            fontSize: "13px",
            fontWeight: "600",
            cursor: "pointer",
          }}
        >
          Conflict Center ({conflicts.filter((c) => c.resolutionStatus === "UNRESOLVED").length})
        </button>
      </div>

      {/* TAB 1: OVERVIEW & METRICS */}
      {activeTab === "overview" && (
        <div>
          {/* Key Metric Tiles */}
          <div
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))",
              gap: "14px",
              marginBottom: "24px",
            }}
          >
            <div style={{ backgroundColor: "#111827", border: "1px solid #1f2937", borderRadius: "8px", padding: "16px" }}>
              <div style={{ fontSize: "11px", color: "#9ca3af", textTransform: "uppercase", fontWeight: "600" }}>
                Pending Events
              </div>
              <div style={{ fontSize: "28px", fontWeight: "700", color: "#38bdf8", marginTop: "4px" }}>
                {workerStatus?.pendingCount ?? 0}
              </div>
              <div style={{ fontSize: "11px", color: "#6b7280", marginTop: "4px" }}>Queued in local outbox</div>
            </div>

            <div style={{ backgroundColor: "#111827", border: "1px solid #1f2937", borderRadius: "8px", padding: "16px" }}>
              <div style={{ fontSize: "11px", color: "#9ca3af", textTransform: "uppercase", fontWeight: "600" }}>
                Failed Events
              </div>
              <div
                style={{
                  fontSize: "28px",
                  fontWeight: "700",
                  color: (workerStatus?.failedCount ?? 0) > 0 ? "#f87171" : "#10b981",
                  marginTop: "4px",
                }}
              >
                {workerStatus?.failedCount ?? 0}
              </div>
              <div style={{ fontSize: "11px", color: "#6b7280", marginTop: "4px" }}>
                {(workerStatus?.failedCount ?? 0) > 0 ? (
                  <button
                    onClick={handleRetryFailed}
                    disabled={retryingFailed}
                    style={{
                      background: "none",
                      border: "none",
                      color: "#f87171",
                      textDecoration: "underline",
                      padding: 0,
                      cursor: "pointer",
                      fontSize: "11px",
                    }}
                  >
                    {retryingFailed ? "Retrying..." : "Retry All Failed"}
                  </button>
                ) : (
                  "All clean"
                )}
              </div>
            </div>

            <div style={{ backgroundColor: "#111827", border: "1px solid #1f2937", borderRadius: "8px", padding: "16px" }}>
              <div style={{ fontSize: "11px", color: "#9ca3af", textTransform: "uppercase", fontWeight: "600" }}>
                Conflicts Count
              </div>
              <div
                style={{
                  fontSize: "28px",
                  fontWeight: "700",
                  color: (workerStatus?.conflictCount ?? 0) > 0 ? "#fbbf24" : "#10b981",
                  marginTop: "4px",
                }}
              >
                {workerStatus?.conflictCount ?? 0}
              </div>
              <div style={{ fontSize: "11px", color: "#6b7280", marginTop: "4px" }}>Unresolved customer conflicts</div>
            </div>

            <div style={{ backgroundColor: "#111827", border: "1px solid #1f2937", borderRadius: "8px", padding: "16px" }}>
              <div style={{ fontSize: "11px", color: "#9ca3af", textTransform: "uppercase", fontWeight: "600" }}>
                Current Cursor
              </div>
              <div style={{ fontSize: "28px", fontWeight: "700", color: "#a78bfa", marginTop: "4px" }}>
                {workerStatus?.currentCursor ?? 0}
              </div>
              <div style={{ fontSize: "11px", color: "#6b7280", marginTop: "4px" }}>Local pull checkpoint</div>
            </div>

            <div style={{ backgroundColor: "#111827", border: "1px solid #1f2937", borderRadius: "8px", padding: "16px" }}>
              <div style={{ fontSize: "11px", color: "#9ca3af", textTransform: "uppercase", fontWeight: "600" }}>
                Cloud Sequence
              </div>
              <div style={{ fontSize: "28px", fontWeight: "700", color: "#34d399", marginTop: "4px" }}>
                {workerStatus?.cloudSequence ?? 0}
              </div>
              <div style={{ fontSize: "11px", color: "#6b7280", marginTop: "4px" }}>Server monotonic watermark</div>
            </div>
          </div>

          {/* Detailed Engine Info Card */}
          <div style={{ backgroundColor: "#111827", border: "1px solid #1f2937", borderRadius: "8px", padding: "18px" }}>
            <h3 style={{ margin: "0 0 14px", fontSize: "15px", fontWeight: "600" }}>
              Engine Status & Invariants
            </h3>
            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "12px", fontSize: "13px" }}>
              <div>
                <span style={{ color: "#9ca3af" }}>Last Sync Run: </span>
                <span style={{ color: "#f3f4f6", fontWeight: "500" }}>
                  {workerStatus?.lastRunAt || "None yet"}
                </span>
              </div>

              <div>
                <span style={{ color: "#9ca3af" }}>Last Success: </span>
                <span style={{ color: "#10b981", fontWeight: "500" }}>
                  {workerStatus?.lastSuccessAt || "None yet"}
                </span>
              </div>

              <div>
                <span style={{ color: "#9ca3af" }}>Worker State: </span>
                <span style={{ color: workerStatus?.isRunning ? "#10b981" : "#9ca3af", fontWeight: "500" }}>
                  {workerStatus?.isRunning ? "RUNNING (tick every 30s)" : "STOPPED"}
                </span>
              </div>

              <div>
                <span style={{ color: "#9ca3af" }}>Stop Reason: </span>
                <span style={{ color: "#f87171", fontWeight: "500" }}>
                  {workerStatus?.stopReason || "None (active)"}
                </span>
              </div>
            </div>

            {workerStatus?.lastError && (
              <div
                style={{
                  marginTop: "14px",
                  padding: "10px",
                  backgroundColor: "#1f1b24",
                  border: "1px solid #7f1d1d",
                  borderRadius: "6px",
                  fontSize: "12px",
                  color: "#fca5a5",
                }}
              >
                Last Engine Error: {workerStatus.lastError}
              </div>
            )}
          </div>
        </div>
      )}

      {/* TAB 2: DEVICE STATUS */}
      {activeTab === "devices" && (
        <div style={{ backgroundColor: "#111827", border: "1px solid #1f2937", borderRadius: "8px", padding: "18px" }}>
          <h3 style={{ margin: "0 0 16px", fontSize: "15px", fontWeight: "600" }}>
            Authorized Merchant Devices
          </h3>
          {devices.length === 0 ? (
            <div style={{ color: "#9ca3af", fontSize: "13px", padding: "16px 0" }}>
              No devices registered or session not initialized yet.
            </div>
          ) : (
            <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
              {devices.map((dev) => (
                <div
                  key={dev.deviceId}
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center",
                    backgroundColor: "#0d131f",
                    border: "1px solid #1e293b",
                    borderRadius: "6px",
                    padding: "12px 16px",
                  }}
                >
                  <div>
                    <div style={{ fontWeight: "600", fontSize: "14px", color: "#f1f5f9" }}>
                      {dev.deviceName}
                    </div>
                    <div style={{ fontSize: "12px", color: "#94a3b8", marginTop: "2px" }}>
                      Type: {dev.deviceType} • ID: {dev.deviceId}
                    </div>
                  </div>

                  <div style={{ textAlign: "right" }}>
                    <div>
                      <span
                        style={{
                          backgroundColor:
                            dev.syncHealth === "HEALTHY"
                              ? "#065f46"
                              : dev.syncHealth === "REVOKED"
                                ? "#7f1d1d"
                                : "#334155",
                          color:
                            dev.syncHealth === "HEALTHY"
                              ? "#34d399"
                              : dev.syncHealth === "REVOKED"
                                ? "#f87171"
                                : "#cbd5e1",
                          padding: "3px 8px",
                          borderRadius: "4px",
                          fontSize: "11px",
                          fontWeight: "600",
                        }}
                      >
                        {dev.syncHealth}
                      </span>
                    </div>
                    <div style={{ fontSize: "11px", color: "#64748b", marginTop: "4px" }}>
                      Last sync: {dev.lastSyncAt ? dev.lastSyncAt : "Never"}
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* TAB 3: CONFLICT CENTER */}
      {activeTab === "conflicts" && (
        <ConflictCenter
          conflicts={conflicts}
          onConflictResolved={loadData}
        />
      )}
    </div>
  );
}
