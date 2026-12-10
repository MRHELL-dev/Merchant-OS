import { useState } from "react";
import { syncService } from "../services";
import {
  ConflictDetailDto,
  CustomerSyncPayload,
  ConflictResolutionStatus,
} from "@merchant-os/shared";
import {
  formatCentsForRupeeInput,
  formatConflictCreditBalance,
  parseRupeesInputToCents,
} from "../utils/conflict-display";

interface ConflictCenterProps {
  conflicts: ConflictDetailDto[];
  onConflictResolved: () => void;
}

export default function ConflictCenter({
  conflicts,
  onConflictResolved,
}: ConflictCenterProps) {
  const [selectedConflict, setSelectedConflict] = useState<ConflictDetailDto | null>(
    conflicts.find((c) => c.resolutionStatus === "UNRESOLVED") || conflicts[0] || null
  );

  // Merge form state
  const [isMerging, setIsMerging] = useState<boolean>(false);
  const [mergedName, setMergedName] = useState<string>("");
  const [mergedPhone, setMergedPhone] = useState<string>("");
  const [mergedAddress, setMergedAddress] = useState<string>("");
  const [mergedCreditCents, setMergedCreditCents] = useState<number>(0);
  const [mergedCreditRupeesInput, setMergedCreditRupeesInput] = useState<string>("0.00");
  const [resolving, setResolving] = useState<boolean>(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionSuccess, setActionSuccess] = useState<string | null>(null);

  const startMerge = (conflict: ConflictDetailDto) => {
    const local = conflict.localPayload;
    const remote = conflict.remotePayload;
    const initialCents = local?.currentCreditCents ?? remote?.currentCreditCents ?? 0;

    setMergedName(local?.name || remote?.name || "");
    setMergedPhone(local?.phone || remote?.phone || "");
    setMergedAddress(local?.address || remote?.address || "");
    setMergedCreditCents(initialCents);
    setMergedCreditRupeesInput(formatCentsForRupeeInput(initialCents));
    setIsMerging(true);
    setActionError(null);
  };

  const resolveConflict = async (
    conflictId: string,
    status: ConflictResolutionStatus,
    mergedPayload?: CustomerSyncPayload
  ) => {
    setResolving(true);
    setActionError(null);
    setActionSuccess(null);

    const token =
      sessionStorage.getItem("cloud_session_token") ||
      localStorage.getItem("cloud_session_token") ||
      sessionStorage.getItem("auth_token") ||
      "dev_local_cloud_token";

    try {
      await syncService.resolveSyncConflict(token, {
        conflictId,
        resolutionStatus: status,
        resolutionPayload: mergedPayload ? JSON.stringify(mergedPayload) : null,
        resolvedBy: "admin_user",
      });

      setActionSuccess(`Conflict resolved successfully using ${status}.`);
      setIsMerging(false);
      onConflictResolved();
    } catch (err: unknown) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setResolving(false);
    }
  };

  return (
    <div className="conflict-center-shell">
      <div style={{ marginBottom: "16px" }}>
        <h3 style={{ margin: "0 0 6px", fontSize: "16px", fontWeight: "700" }}>
          Conflict Center
        </h3>
        <p style={{ margin: 0, fontSize: "12px", color: "#9ca3af" }}>
          Resolve concurrency discrepancies between local SQLite database and remote cloud state.
          Merchant OS guarantees zero automatic overwrites.
        </p>
      </div>

      {actionError && (
        <div style={{ backgroundColor: "#450a0a", border: "1px solid #991b1b", color: "#fca5a5", borderRadius: "6px", padding: "10px", marginBottom: "14px", fontSize: "12px" }}>
          ⚠️ {actionError}
        </div>
      )}

      {actionSuccess && (
        <div style={{ backgroundColor: "#064e3b", border: "1px solid #059669", color: "#6ee7b7", borderRadius: "6px", padding: "10px", marginBottom: "14px", fontSize: "12px" }}>
          ✓ {actionSuccess}
        </div>
      )}

      {conflicts.length === 0 ? (
        <div style={{ padding: "32px", textAlign: "center", color: "#9ca3af", fontSize: "13px" }}>
          ✨ No sync conflicts detected. Local database and cloud events are fully synchronized.
        </div>
      ) : (
        <div className="conflict-center-layout">
          {/* Conflict List */}
          <div className="conflict-center-list">
            <div style={{ fontSize: "12px", fontWeight: "600", color: "#9ca3af", textTransform: "uppercase" }}>
              Conflicts ({conflicts.length})
            </div>

            {conflicts.map((c) => {
              const isSelected = selectedConflict?.conflictId === c.conflictId;
              const isResolved = c.resolutionStatus !== "UNRESOLVED";

              return (
                <div
                  key={c.conflictId}
                  onClick={() => {
                    setSelectedConflict(c);
                    setIsMerging(false);
                    setActionError(null);
                    setActionSuccess(null);
                  }}
                  style={{
                    backgroundColor: isSelected ? "#1f2937" : "#0d131f",
                    border: isSelected ? "1px solid #38bdf8" : "1px solid #1e293b",
                    borderRadius: "6px",
                    padding: "10px 12px",
                    cursor: "pointer",
                    transition: "border 0.15s ease",
                  }}
                >
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <div style={{ fontWeight: "600", fontSize: "13px", color: "#f8fafc" }}>
                      {c.customerName}
                    </div>
                    <span
                      style={{
                        fontSize: "10px",
                        fontWeight: "600",
                        padding: "2px 6px",
                        borderRadius: "4px",
                        backgroundColor: isResolved ? "#065f46" : "#78350f",
                        color: isResolved ? "#34d399" : "#fbbf24",
                      }}
                    >
                      {c.resolutionStatus}
                    </span>
                  </div>

                  <div style={{ fontSize: "11px", color: "#94a3b8", marginTop: "4px" }}>
                    Entity: {c.entityType} ({c.entityId})
                  </div>
                  <div style={{ fontSize: "10px", color: "#64748b", marginTop: "2px" }}>
                    {c.detectedAt}
                  </div>
                </div>
              );
            })}
          </div>

          {/* Conflict Detail & Resolution Actions */}
          {selectedConflict ? (
            <div className="conflict-center-detail">
              <div style={{ marginBottom: "16px" }}>
                <h4 style={{ margin: "0 0 4px", fontSize: "15px", fontWeight: "600" }}>
                  Reviewing Conflict: {selectedConflict.customerName}
                </h4>
                <div style={{ fontSize: "12px", color: "#94a3b8", overflowWrap: "anywhere" }}>
                  Detected At: {selectedConflict.detectedAt} • Status: {selectedConflict.resolutionStatus}
                </div>
              </div>

              {/* Side-by-side comparison table */}
              <div className="conflict-comparison-grid">
                {/* Local Change Panel */}
                <div className="conflict-state-card">
                  <div style={{ fontWeight: "600", fontSize: "13px", color: "#38bdf8", marginBottom: "8px" }}>
                    📱 Local SQLite State
                  </div>
                  <div style={{ fontSize: "12px", display: "flex", flexDirection: "column", gap: "6px" }}>
                    <div>
                      <span style={{ color: "#94a3b8" }}>Name: </span>
                      <span style={{ color: "#f8fafc", fontWeight: "500" }}>
                        {selectedConflict.localPayload?.name || "None"}
                      </span>
                    </div>
                    <div>
                      <span style={{ color: "#94a3b8" }}>Phone: </span>
                      <span style={{ color: "#f8fafc", fontWeight: "500" }}>
                        {selectedConflict.localPayload?.phone || "None"}
                      </span>
                    </div>
                    <div>
                      <span style={{ color: "#94a3b8" }}>Address: </span>
                      <span style={{ color: "#f8fafc", fontWeight: "500" }}>
                        {selectedConflict.localPayload?.address || "None"}
                      </span>
                    </div>
                    <div>
                      <span style={{ color: "#94a3b8" }}>Credit Balance: </span>
                      <span style={{ color: "#f8fafc", fontWeight: "600", fontFamily: "var(--font-mono)" }}>
                        {formatConflictCreditBalance(selectedConflict.localPayload?.currentCreditCents)}
                      </span>
                    </div>
                  </div>
                </div>

                {/* Remote Cloud Change Panel */}
                <div className="conflict-state-card">
                  <div style={{ fontWeight: "600", fontSize: "13px", color: "#34d399", marginBottom: "8px" }}>
                    ☁️ Cloud Remote State
                  </div>
                  <div style={{ fontSize: "12px", display: "flex", flexDirection: "column", gap: "6px" }}>
                    <div>
                      <span style={{ color: "#94a3b8" }}>Name: </span>
                      <span style={{ color: "#f8fafc", fontWeight: "500" }}>
                        {selectedConflict.remotePayload?.name || "None"}
                      </span>
                    </div>
                    <div>
                      <span style={{ color: "#94a3b8" }}>Phone: </span>
                      <span style={{ color: "#f8fafc", fontWeight: "500" }}>
                        {selectedConflict.remotePayload?.phone || "None"}
                      </span>
                    </div>
                    <div>
                      <span style={{ color: "#94a3b8" }}>Address: </span>
                      <span style={{ color: "#f8fafc", fontWeight: "500" }}>
                        {selectedConflict.remotePayload?.address || "None"}
                      </span>
                    </div>
                    <div>
                      <span style={{ color: "#94a3b8" }}>Credit Balance: </span>
                      <span style={{ color: "#f8fafc", fontWeight: "600", fontFamily: "var(--font-mono)" }}>
                        {formatConflictCreditBalance(selectedConflict.remotePayload?.currentCreditCents)}
                      </span>
                    </div>
                  </div>
                </div>
              </div>

              {/* Merge Form */}
              {isMerging && (
                <div
                  style={{
                    backgroundColor: "#1e1b4b",
                    border: "1px solid #4338ca",
                    borderRadius: "6px",
                    padding: "16px",
                    marginBottom: "20px",
                  }}
                >
                  <h5 style={{ margin: "0 0 10px", fontSize: "13px", fontWeight: "600", color: "#a5b4fc" }}>
                    Merge Payload Customizer
                  </h5>

                  <div className="conflict-merge-grid" style={{ marginBottom: "12px" }}>
                    <div>
                      <label style={{ display: "block", fontSize: "11px", color: "#c7d2fe", marginBottom: "4px" }}>
                        Customer Name
                      </label>
                      <input
                        type="text"
                        value={mergedName}
                        onChange={(e) => setMergedName(e.target.value)}
                        style={{ width: "100%", padding: "6px 8px", backgroundColor: "#0f172a", border: "1px solid #334155", color: "#fff", borderRadius: "4px", fontSize: "12px" }}
                      />
                    </div>

                    <div>
                      <label style={{ display: "block", fontSize: "11px", color: "#c7d2fe", marginBottom: "4px" }}>
                        Phone
                      </label>
                      <input
                        type="text"
                        value={mergedPhone}
                        onChange={(e) => setMergedPhone(e.target.value)}
                        style={{ width: "100%", padding: "6px 8px", backgroundColor: "#0f172a", border: "1px solid #334155", color: "#fff", borderRadius: "4px", fontSize: "12px" }}
                      />
                    </div>

                    <div>
                      <label style={{ display: "block", fontSize: "11px", color: "#c7d2fe", marginBottom: "4px" }}>
                        Address
                      </label>
                      <input
                        type="text"
                        value={mergedAddress}
                        onChange={(e) => setMergedAddress(e.target.value)}
                        style={{ width: "100%", padding: "6px 8px", backgroundColor: "#0f172a", border: "1px solid #334155", color: "#fff", borderRadius: "4px", fontSize: "12px" }}
                      />
                    </div>

                    <div>
                      <label style={{ display: "block", fontSize: "11px", color: "#c7d2fe", marginBottom: "4px" }}>
                        Credit Balance (₹)
                      </label>
                      <input
                        type="number"
                        step="0.01"
                        value={mergedCreditRupeesInput}
                        onChange={(e) => {
                          const raw = e.target.value;
                          setMergedCreditRupeesInput(raw);
                          setMergedCreditCents(parseRupeesInputToCents(raw));
                        }}
                        style={{ width: "100%", padding: "6px 8px", backgroundColor: "#0f172a", border: "1px solid #334155", color: "#fff", borderRadius: "4px", fontSize: "12px" }}
                      />
                    </div>
                  </div>

                  <div style={{ display: "flex", gap: "10px" }}>
                    <button
                      onClick={() => {
                        const now = new Date().toISOString();
                        const merged: CustomerSyncPayload = {
                          id: selectedConflict.entityId,
                          name: mergedName.trim(),
                          phone: mergedPhone.trim() || null,
                          address: mergedAddress.trim() || null,
                          currentCreditCents: mergedCreditCents,
                          isActive: true,
                          version: 2,
                          createdAt: now,
                          updatedAt: now,
                        };
                        resolveConflict(selectedConflict.conflictId, "RESOLVED_MERGED", merged);
                      }}
                      disabled={resolving || !mergedName.trim()}
                      style={{
                        backgroundColor: "#6366f1",
                        color: "#fff",
                        border: "none",
                        borderRadius: "4px",
                        padding: "6px 14px",
                        fontSize: "12px",
                        fontWeight: "600",
                        cursor: resolving ? "wait" : "pointer",
                      }}
                    >
                      {resolving ? "Saving..." : "Confirm & Apply Merge"}
                    </button>

                    <button
                      onClick={() => setIsMerging(false)}
                      style={{
                        backgroundColor: "transparent",
                        color: "#94a3b8",
                        border: "1px solid #475569",
                        borderRadius: "4px",
                        padding: "6px 12px",
                        fontSize: "12px",
                        cursor: "pointer",
                      }}
                    >
                      Cancel
                    </button>
                  </div>
                </div>
              )}

              {/* Resolution Action Buttons */}
              <div className="conflict-actions-row">
                <button
                  onClick={() => resolveConflict(selectedConflict.conflictId, "RESOLVED_LOCAL")}
                  disabled={resolving}
                  style={{
                    backgroundColor: "#0284c7",
                    color: "#ffffff",
                    border: "none",
                    borderRadius: "6px",
                    padding: "8px 16px",
                    fontSize: "13px",
                    fontWeight: "600",
                    cursor: resolving ? "wait" : "pointer",
                  }}
                >
                  ✓ Use Local
                </button>

                <button
                  onClick={() => resolveConflict(selectedConflict.conflictId, "RESOLVED_REMOTE")}
                  disabled={resolving}
                  style={{
                    backgroundColor: "#059669",
                    color: "#ffffff",
                    border: "none",
                    borderRadius: "6px",
                    padding: "8px 16px",
                    fontSize: "13px",
                    fontWeight: "600",
                    cursor: resolving ? "wait" : "pointer",
                  }}
                >
                  ☁️ Use Cloud
                </button>

                <button
                  onClick={() => startMerge(selectedConflict)}
                  disabled={resolving || isMerging}
                  style={{
                    backgroundColor: "#7c3aed",
                    color: "#ffffff",
                    border: "none",
                    borderRadius: "6px",
                    padding: "8px 16px",
                    fontSize: "13px",
                    fontWeight: "600",
                    cursor: resolving ? "wait" : "pointer",
                  }}
                >
                  🔀 Merge
                </button>
              </div>
            </div>
          ) : (
            <div style={{ padding: "32px", color: "#9ca3af", textAlign: "center" }}>
              Select a conflict from the left list to review and resolve.
            </div>
          )}
        </div>
      )}
    </div>
  );
}
