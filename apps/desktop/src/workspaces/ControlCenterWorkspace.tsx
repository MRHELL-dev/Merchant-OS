import { useState, useEffect, useCallback } from "react";
import { syncService, controlCenterService } from "../services";
import {
  PlatformAdmin,
  ControlCenterDashboardDto,
  MerchantDirectoryItemDto,
  MerchantDetailDto,
  CloudAuditLogDto,
  CloudMerchantAccountStatus,
  MerchantSyncObservabilityDto,
} from "@merchant-os/shared";

interface ControlCenterWorkspaceProps {
  onExitControlCenter: () => void;
}

export default function ControlCenterWorkspace({
  onExitControlCenter,
}: ControlCenterWorkspaceProps) {
  // Session & Authentication State
  const [adminToken, setAdminToken] = useState<string | null>(() => {
    return sessionStorage.getItem("cc_admin_token");
  });
  const [currentAdmin, setCurrentAdmin] = useState<PlatformAdmin | null>(() => {
    const saved = sessionStorage.getItem("cc_admin_profile");
    if (saved) {
      try {
        return JSON.parse(saved);
      } catch {
        return null;
      }
    }
    return null;
  });

  // Admin Existence State
  const [hasPlatformAdmin, setHasPlatformAdmin] = useState<boolean | null>(null);

  // Login Form State (Two-Stage Mandatory MFA)
  const [usernameInput, setUsernameInput] = useState("");
  const [passwordInput, setPasswordInput] = useState("");
  const [pendingPreauthToken, setPendingPreauthToken] = useState<string | null>(null);
  const [totpCodeInput, setTotpCodeInput] = useState("");
  const [loginLoading, setLoginLoading] = useState(false);
  const [loginError, setLoginError] = useState<string | null>(null);

  // Check if platform administrator exists
  const checkAdminStatus = useCallback(async () => {
    try {
      const exists = await controlCenterService.hasAdmin();
      setHasPlatformAdmin(exists);
    } catch {
      setHasPlatformAdmin(true);
    }
  }, []);

  useEffect(() => {
    checkAdminStatus();
  }, [checkAdminStatus]);

  // Active Navigation Tab
  const [activeTab, setActiveTab] = useState<"dashboard" | "directory" | "detail" | "audit">("dashboard");

  // Dashboard State
  const [dashboardMetrics, setDashboardMetrics] = useState<ControlCenterDashboardDto | null>(null);
  const [loadingDashboard, setLoadingDashboard] = useState(false);
  const [dashboardError, setDashboardError] = useState<string | null>(null);

  // Merchant Directory State
  const [directoryItems, setDirectoryItems] = useState<MerchantDirectoryItemDto[]>([]);
  const [directoryTotal, setDirectoryTotal] = useState(0);
  const [directoryPage, setDirectoryPage] = useState(1);
  const [directoryTotalPages, setDirectoryTotalPages] = useState(1);
  const [directoryLoading, setDirectoryLoading] = useState(false);
  const [directoryError, setDirectoryError] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState("");
  const [statusFilter, setStatusFilter] = useState<CloudMerchantAccountStatus | "ALL">("ALL");

  // Merchant Detail State
  const [selectedMerchantId, setSelectedMerchantId] = useState<string | null>(null);
  const [merchantDetail, setMerchantDetail] = useState<MerchantDetailDto | null>(null);
  const [syncObservability, setSyncObservability] = useState<MerchantSyncObservabilityDto | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);

  // Account Status Update Modal
  const [showStatusModal, setShowStatusModal] = useState(false);
  const [statusActionTarget, setStatusActionTarget] = useState<"ACTIVE" | "SUSPENDED" | null>(null);
  const [statusReason, setStatusReason] = useState("");
  const [statusUpdating, setStatusUpdating] = useState(false);
  const [statusActionError, setStatusActionError] = useState<string | null>(null);

  // Platform Audit State
  const [auditLogs, setAuditLogs] = useState<CloudAuditLogDto[]>([]);
  const [auditTotal, setAuditTotal] = useState(0);
  const [auditLoading, setAuditLoading] = useState(false);
  const [auditError, setAuditError] = useState<string | null>(null);
  const [auditFilterAccount, setAuditFilterAccount] = useState("");
  const [auditFilterAction, setAuditFilterAction] = useState("");

  // -----------------------------------------------------------------------------------------------
  // 1. AUTHENTICATION HANDLERS
  // -----------------------------------------------------------------------------------------------

  const handleLogin = async (e?: React.FormEvent) => {
    if (e) e.preventDefault();
    if (!usernameInput.trim() || !passwordInput.trim() || loginLoading) return;

    setLoginLoading(true);
    setLoginError(null);

    try {
      const preauth = await controlCenterService.login({
        username: usernameInput.trim(),
        password: passwordInput,
      });

      setPendingPreauthToken(preauth.preauthToken);
      setPasswordInput("");
      setTotpCodeInput("");
    } catch (err: unknown) {
      setLoginError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoginLoading(false);
    }
  };

  const handleTotpVerify = async (e?: React.FormEvent) => {
    if (e) e.preventDefault();
    if (!pendingPreauthToken || !totpCodeInput.trim() || loginLoading) return;

    setLoginLoading(true);
    setLoginError(null);

    try {
      const res = await controlCenterService.totpLogin({
        preauthToken: pendingPreauthToken,
        code: totpCodeInput.trim(),
      });

      setAdminToken(res.token);
      setCurrentAdmin(res.admin);
      sessionStorage.setItem("cc_admin_token", res.token);
      sessionStorage.setItem("cc_admin_profile", JSON.stringify(res.admin));
      setPendingPreauthToken(null);
      setTotpCodeInput("");
    } catch (err: unknown) {
      setLoginError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoginLoading(false);
    }
  };

  const handleLogout = async () => {
    if (adminToken) {
      try {
        await controlCenterService.logout(adminToken);
      } catch {
        // ignore logout network errors
      }
    }
    setAdminToken(null);
    setCurrentAdmin(null);
    sessionStorage.removeItem("cc_admin_token");
    sessionStorage.removeItem("cc_admin_profile");
  };

  // -----------------------------------------------------------------------------------------------
  // 2. DASHBOARD DATA LOADER
  // -----------------------------------------------------------------------------------------------

  const loadDashboard = useCallback(async () => {
    if (!adminToken) return;
    setLoadingDashboard(true);
    setDashboardError(null);

    try {
      const res = await controlCenterService.getDashboard(adminToken);
      setDashboardMetrics(res);
    } catch (err: unknown) {
      setDashboardError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingDashboard(false);
    }
  }, [adminToken]);

  // -----------------------------------------------------------------------------------------------
  // 3. DIRECTORY DATA LOADER
  // -----------------------------------------------------------------------------------------------

  const loadDirectory = useCallback(
    async (page = 1) => {
      if (!adminToken) return;
      setDirectoryLoading(true);
      setDirectoryError(null);

      try {
        const res = await controlCenterService.listMerchants(adminToken, {
          page,
          pageSize: 15,
          search: searchQuery.trim() || null,
          status: statusFilter === "ALL" ? null : statusFilter,
          sortBy: "createdAt",
          sortOrder: "desc",
        });

        setDirectoryItems(res.items);
        setDirectoryTotal(res.totalCount);
        setDirectoryPage(res.page);
        setDirectoryTotalPages(res.totalPages || 1);
      } catch (err: unknown) {
        setDirectoryError(err instanceof Error ? err.message : String(err));
      } finally {
        setDirectoryLoading(false);
      }
    },
    [adminToken, searchQuery, statusFilter]
  );

  // -----------------------------------------------------------------------------------------------
  // 4. MERCHANT DETAIL LOADER
  // -----------------------------------------------------------------------------------------------

  const loadMerchantDetail = useCallback(
    async (merchantId: string) => {
      if (!adminToken) return;
      setDetailLoading(true);
      setDetailError(null);

      try {
        const res = await controlCenterService.getMerchantDetail(adminToken, merchantId);
        setMerchantDetail(res);

        try {
          const syncRes = await syncService.getMerchantSyncObservability(
            adminToken,
            merchantId
          );
          setSyncObservability(syncRes);
        } catch {
          setSyncObservability(null);
        }
      } catch (err: unknown) {
        setDetailError(err instanceof Error ? err.message : String(err));
      } finally {
        setDetailLoading(false);
      }
    },
    [adminToken]
  );

  // -----------------------------------------------------------------------------------------------
  // 5. ACCOUNT STATUS UPDATE HANDLER
  // -----------------------------------------------------------------------------------------------

  const handleUpdateStatus = async () => {
    if (!adminToken || !selectedMerchantId || !statusActionTarget || statusUpdating) return;

    if (!statusReason.trim()) {
      setStatusActionError("A mandatory administrative reason is required for status changes");
      return;
    }

    setStatusUpdating(true);
    setStatusActionError(null);

    try {
      await controlCenterService.updateMerchantStatus(adminToken, selectedMerchantId, {
        status: statusActionTarget,
        reason: statusReason.trim(),
      });

      setShowStatusModal(false);
      setStatusReason("");
      setStatusActionTarget(null);

      // Refresh detail and directory
      await loadMerchantDetail(selectedMerchantId);
      loadDirectory(directoryPage);
      loadDashboard();
    } catch (err: unknown) {
      setStatusActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setStatusUpdating(false);
    }
  };

  // -----------------------------------------------------------------------------------------------
  // 6. PLATFORM AUDIT LOADER
  // -----------------------------------------------------------------------------------------------

  const loadAuditLogs = useCallback(async () => {
    if (!adminToken) return;
    setAuditLoading(true);
    setAuditError(null);

    try {
      const res = await controlCenterService.listAuditLogs(adminToken, {
        merchantAccountId: auditFilterAccount.trim() || null,
        action: auditFilterAction.trim() || null,
        limit: 50,
        offset: 0,
      });
      setAuditLogs(res.logs);
      setAuditTotal(res.totalCount);
    } catch (err: unknown) {
      setAuditError(err instanceof Error ? err.message : String(err));
    } finally {
      setAuditLoading(false);
    }
  }, [adminToken, auditFilterAccount, auditFilterAction]);

  // Load active tab data on navigation
  useEffect(() => {
    if (!adminToken) return;
    if (activeTab === "dashboard") {
      loadDashboard();
    } else if (activeTab === "directory") {
      loadDirectory(1);
    } else if (activeTab === "detail" && selectedMerchantId) {
      loadMerchantDetail(selectedMerchantId);
    } else if (activeTab === "audit") {
      loadAuditLogs();
    }
  }, [adminToken, activeTab, selectedMerchantId, loadDashboard, loadDirectory, loadMerchantDetail, loadAuditLogs]);

  // -----------------------------------------------------------------------------------------------
  // RENDER: UNAUTHENTICATED STATE
  // -----------------------------------------------------------------------------------------------

  if (!adminToken || !currentAdmin) {
    return (
      <div
        style={{
          minHeight: "100vh",
          backgroundColor: "#0f172a",
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          padding: "24px",
          fontFamily: "Inter, system-ui, sans-serif",
          color: "#f8fafc",
        }}
      >
        <div
          style={{
            width: "100%",
            maxWidth: "460px",
            backgroundColor: "#1e293b",
            border: "1px solid #334155",
            borderRadius: "12px",
            padding: "32px",
            boxShadow: "0 20px 25px -5px rgba(0, 0, 0, 0.5), 0 8px 10px -6px rgba(0, 0, 0, 0.5)",
          }}
        >
          {/* Header */}
          <div style={{ textAlign: "center", marginBottom: "28px" }}>
            <div
              style={{
                display: "inline-flex",
                alignItems: "center",
                justifyContent: "center",
                width: "48px",
                height: "48px",
                borderRadius: "10px",
                backgroundColor: "#2563eb",
                color: "#ffffff",
                fontSize: "24px",
                marginBottom: "16px",
              }}
            >
              🛡️
            </div>
            <h1 style={{ fontSize: "20px", fontWeight: "700", margin: "0 0 6px 0", letterSpacing: "-0.01em" }}>
              Merchant OS Control Center
            </h1>
            <p style={{ fontSize: "13px", color: "#94a3b8", margin: 0 }}>
              Platform Administrator Authentication
            </p>
          </div>

          {/* Error Banner */}
          {loginError && (
            <div
              style={{
                backgroundColor: "rgba(239, 68, 68, 0.15)",
                border: "1px solid #ef4444",
                borderRadius: "6px",
                padding: "10px 14px",
                fontSize: "13px",
                color: "#fca5a5",
                marginBottom: "20px",
              }}
            >
              ⚠️ {loginError}
            </div>
          )}

          {hasPlatformAdmin === false ? (
            /* Informational Banner: Platform Administrator must be provisioned via server CLI */
            <div style={{ textAlign: "center", padding: "10px 0" }}>
              <div
                style={{
                  backgroundColor: "rgba(245, 158, 11, 0.12)",
                  border: "1px solid #f59e0b",
                  borderRadius: "8px",
                  padding: "16px",
                  marginBottom: "20px",
                  textAlign: "left",
                }}
              >
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: "8px",
                    marginBottom: "8px",
                    color: "#fbbf24",
                    fontWeight: "600",
                    fontSize: "14px",
                  }}
                >
                  <span>🔒</span> Server-Side Provisioning Required
                </div>
                <p style={{ fontSize: "13px", color: "#e2e8f0", margin: "0 0 12px 0", lineHeight: "1.5" }}>
                  No platform administrator has been provisioned yet. To ensure platform security and identity isolation, initial administrator provisioning is restricted to the server-side CLI.
                </p>
                <p style={{ fontSize: "13px", color: "#e2e8f0", margin: "0 0 8px 0", lineHeight: "1.5" }}>
                  Run the provisioning command out-of-band on your server infrastructure:
                </p>
                <code
                  style={{
                    display: "block",
                    backgroundColor: "#0f172a",
                    border: "1px solid #334155",
                    borderRadius: "6px",
                    padding: "10px 12px",
                    fontSize: "12px",
                    fontFamily: "monospace",
                    color: "#38bdf8",
                    wordBreak: "break-all",
                    marginBottom: "12px",
                  }}
                >
                  merchant-os-cloud --bootstrap-admin &lt;USERNAME&gt;
                </code>
                <p style={{ fontSize: "12px", color: "#94a3b8", margin: 0, lineHeight: "1.4" }}>
                  This command requires a one-time setup secret (min 32 chars) and establishes the root administrator with emergency recovery codes.
                </p>
              </div>

              <button
                type="button"
                onClick={checkAdminStatus}
                style={{
                  width: "100%",
                  backgroundColor: "#2563eb",
                  color: "#ffffff",
                  border: "none",
                  borderRadius: "6px",
                  padding: "12px",
                  fontSize: "14px",
                  fontWeight: "600",
                  cursor: "pointer",
                  transition: "background 0.15s ease",
                }}
              >
                🔄 Refresh Status
              </button>
            </div>
          ) : pendingPreauthToken ? (
            /* Stage B: Mandatory TOTP MFA Verification */
            <form onSubmit={handleTotpVerify}>
              <div style={{ marginBottom: "16px" }}>
                <label
                  style={{
                    display: "block",
                    fontSize: "12px",
                    fontWeight: "600",
                    color: "#cbd5e1",
                    marginBottom: "6px",
                    textTransform: "uppercase",
                    letterSpacing: "0.05em",
                  }}
                >
                  6-Digit Authenticator Code (TOTP MFA)
                </label>
                <input
                  type="text"
                  inputMode="numeric"
                  maxLength={6}
                  value={totpCodeInput}
                  onChange={(e) => setTotpCodeInput(e.target.value)}
                  placeholder="000000"
                  disabled={loginLoading}
                  autoFocus
                  style={{
                    width: "100%",
                    boxSizing: "border-box",
                    backgroundColor: "#0f172a",
                    border: "1px solid #334155",
                    borderRadius: "6px",
                    padding: "10px 12px",
                    fontSize: "14px",
                    color: "#f8fafc",
                    outline: "none",
                  }}
                />
              </div>

              <button
                type="submit"
                disabled={loginLoading || totpCodeInput.trim().length < 6}
                style={{
                  width: "100%",
                  backgroundColor: loginLoading ? "#475569" : "#2563eb",
                  color: "#ffffff",
                  border: "none",
                  borderRadius: "6px",
                  padding: "12px",
                  fontSize: "14px",
                  fontWeight: "600",
                  cursor: loginLoading ? "not-allowed" : "pointer",
                  marginBottom: "10px",
                }}
              >
                {loginLoading ? "Verifying MFA..." : "Verify MFA Code"}
              </button>

              <button
                type="button"
                onClick={() => {
                  setPendingPreauthToken(null);
                  setTotpCodeInput("");
                  setLoginError(null);
                }}
                style={{
                  width: "100%",
                  background: "none",
                  border: "1px solid #334155",
                  borderRadius: "6px",
                  padding: "10px",
                  color: "#cbd5e1",
                  fontSize: "13px",
                  cursor: "pointer",
                }}
              >
                Cancel &amp; Restart Sign-In
              </button>
            </form>
          ) : (
            /* Stage A: Password Verification Form */
            <form onSubmit={handleLogin}>
              <div style={{ marginBottom: "16px" }}>
                <label
                  style={{
                    display: "block",
                    fontSize: "12px",
                    fontWeight: "600",
                    color: "#cbd5e1",
                    marginBottom: "6px",
                    textTransform: "uppercase",
                    letterSpacing: "0.05em",
                  }}
                >
                  Platform Username
                </label>
                <input
                  type="text"
                  value={usernameInput}
                  onChange={(e) => setUsernameInput(e.target.value)}
                  placeholder="e.g. superadmin"
                  disabled={loginLoading}
                  autoFocus
                  style={{
                    width: "100%",
                    boxSizing: "border-box",
                    backgroundColor: "#0f172a",
                    border: "1px solid #334155",
                    borderRadius: "6px",
                    padding: "10px 12px",
                    fontSize: "14px",
                    color: "#f8fafc",
                    outline: "none",
                  }}
                />
              </div>

              <div style={{ marginBottom: "24px" }}>
                <label
                  style={{
                    display: "block",
                    fontSize: "12px",
                    fontWeight: "600",
                    color: "#cbd5e1",
                    marginBottom: "6px",
                    textTransform: "uppercase",
                    letterSpacing: "0.05em",
                  }}
                >
                  Password
                </label>
                <input
                  type="password"
                  value={passwordInput}
                  onChange={(e) => setPasswordInput(e.target.value)}
                  placeholder="••••••••••••"
                  disabled={loginLoading}
                  style={{
                    width: "100%",
                    boxSizing: "border-box",
                    backgroundColor: "#0f172a",
                    border: "1px solid #334155",
                    borderRadius: "6px",
                    padding: "10px 12px",
                    fontSize: "14px",
                    color: "#f8fafc",
                    outline: "none",
                  }}
                />
              </div>

              <button
                type="submit"
                disabled={loginLoading || !usernameInput.trim() || !passwordInput.trim()}
                style={{
                  width: "100%",
                  backgroundColor: loginLoading ? "#475569" : "#2563eb",
                  color: "#ffffff",
                  border: "none",
                  borderRadius: "6px",
                  padding: "12px",
                  fontSize: "14px",
                  fontWeight: "600",
                  cursor: loginLoading ? "not-allowed" : "pointer",
                  transition: "background 0.15s ease",
                }}
              >
                {loginLoading ? "Authenticating..." : "Authenticate Platform Session"}
              </button>
            </form>
          )}

          {/* Surface Exit */}
          <div style={{ marginTop: "24px", paddingTop: "16px", borderTop: "1px solid #334155", textAlign: "center" }}>
            <button
              onClick={onExitControlCenter}
              type="button"
              style={{
                background: "none",
                border: "none",
                color: "#94a3b8",
                fontSize: "13px",
                cursor: "pointer",
                textDecoration: "underline",
              }}
            >
              ← Return to Merchant Shop Application
            </button>
          </div>

          {/* Security Boundary Notice */}
          <div
            style={{
              marginTop: "20px",
              backgroundColor: "rgba(30, 41, 59, 0.7)",
              border: "1px dashed #475569",
              borderRadius: "6px",
              padding: "10px",
              fontSize: "11px",
              color: "#64748b",
              lineHeight: "1.4",
            }}
          >
            🔒 <strong>Platform Boundary Notice:</strong> Control Center sessions manage platform accounts and metadata only. Platform administrators do not gain access to merchant operational transaction ledgers or inventories.
          </div>
        </div>
      </div>
    );
  }

  // -----------------------------------------------------------------------------------------------
  // RENDER: AUTHENTICATED CONTROL CENTER APPLICATION
  // -----------------------------------------------------------------------------------------------

  return (
    <div
      style={{
        minHeight: "100vh",
        backgroundColor: "#0b1324",
        color: "#f1f5f9",
        fontFamily: "Inter, system-ui, sans-serif",
        display: "flex",
        flexDirection: "column",
      }}
    >
      {/* Platform Header */}
      <header
        style={{
          backgroundColor: "#111c34",
          borderBottom: "1px solid #1e293b",
          padding: "14px 28px",
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: "16px" }}>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: "10px",
              fontWeight: "700",
              fontSize: "16px",
              letterSpacing: "-0.01em",
            }}
          >
            <span style={{ fontSize: "20px" }}>🛡️</span>
            <span>MERCHANT OS <span style={{ color: "#38bdf8", fontWeight: "400" }}>CONTROL CENTER</span></span>
          </div>

          <div
            style={{
              backgroundColor: "#1e293b",
              color: "#94a3b8",
              fontSize: "11px",
              fontWeight: "600",
              padding: "4px 8px",
              borderRadius: "4px",
              textTransform: "uppercase",
              letterSpacing: "0.05em",
            }}
          >
            PLATFORM ADMIN
          </div>
        </div>

        {/* Admin Profile & Actions */}
        <div style={{ display: "flex", alignItems: "center", gap: "16px" }}>
          <div style={{ textAlign: "right" }}>
            <div style={{ fontSize: "13px", fontWeight: "600", color: "#f8fafc" }}>
              {currentAdmin.fullName}
            </div>
            <div style={{ fontSize: "11px", color: currentAdmin.role === "PLATFORM_ADMIN" ? "#38bdf8" : "#fbbf24" }}>
              {currentAdmin.role}
            </div>
          </div>

          <button
            onClick={onExitControlCenter}
            title="Switch back to sovereign merchant shop operational workspace"
            style={{
              backgroundColor: "#1e293b",
              color: "#cbd5e1",
              border: "1px solid #334155",
              borderRadius: "6px",
              padding: "7px 12px",
              fontSize: "12px",
              fontWeight: "500",
              cursor: "pointer",
            }}
          >
            🏪 Exit to Merchant Shop
          </button>

          <button
            onClick={handleLogout}
            style={{
              backgroundColor: "rgba(239, 68, 68, 0.15)",
              color: "#fca5a5",
              border: "1px solid rgba(239, 68, 68, 0.3)",
              borderRadius: "6px",
              padding: "7px 12px",
              fontSize: "12px",
              fontWeight: "500",
              cursor: "pointer",
            }}
          >
            Sign Out
          </button>
        </div>
      </header>

      {/* Main Workspace Body */}
      <div style={{ display: "flex", flex: 1 }}>
        {/* Navigation Sidebar */}
        <nav
          style={{
            width: "220px",
            backgroundColor: "#0d1629",
            borderRight: "1px solid #1e293b",
            padding: "20px 12px",
            display: "flex",
            flexDirection: "column",
            gap: "6px",
          }}
        >
          <button
            onClick={() => setActiveTab("dashboard")}
            style={{
              display: "flex",
              alignItems: "center",
              gap: "10px",
              width: "100%",
              padding: "10px 14px",
              borderRadius: "6px",
              fontSize: "13px",
              fontWeight: activeTab === "dashboard" ? "600" : "500",
              color: activeTab === "dashboard" ? "#ffffff" : "#94a3b8",
              backgroundColor: activeTab === "dashboard" ? "#1e293b" : "transparent",
              border: "none",
              cursor: "pointer",
              textAlign: "left",
            }}
          >
            📊 Dashboard
          </button>

          <button
            onClick={() => {
              setActiveTab("directory");
              loadDirectory(1);
            }}
            style={{
              display: "flex",
              alignItems: "center",
              gap: "10px",
              width: "100%",
              padding: "10px 14px",
              borderRadius: "6px",
              fontSize: "13px",
              fontWeight: activeTab === "directory" ? "600" : "500",
              color: activeTab === "directory" ? "#ffffff" : "#94a3b8",
              backgroundColor: activeTab === "directory" ? "#1e293b" : "transparent",
              border: "none",
              cursor: "pointer",
              textAlign: "left",
            }}
          >
            🏢 Merchant Directory
          </button>

          {selectedMerchantId && (
            <button
              onClick={() => setActiveTab("detail")}
              style={{
                display: "flex",
                alignItems: "center",
                gap: "10px",
                width: "100%",
                padding: "10px 14px",
                borderRadius: "6px",
                fontSize: "13px",
                fontWeight: activeTab === "detail" ? "600" : "500",
                color: activeTab === "detail" ? "#ffffff" : "#94a3b8",
                backgroundColor: activeTab === "detail" ? "#1e293b" : "transparent",
                border: "none",
                cursor: "pointer",
                textAlign: "left",
              }}
            >
              📄 Account Detail
            </button>
          )}

          <button
            onClick={() => {
              setActiveTab("audit");
              loadAuditLogs();
            }}
            style={{
              display: "flex",
              alignItems: "center",
              gap: "10px",
              width: "100%",
              padding: "10px 14px",
              borderRadius: "6px",
              fontSize: "13px",
              fontWeight: activeTab === "audit" ? "600" : "500",
              color: activeTab === "audit" ? "#ffffff" : "#94a3b8",
              backgroundColor: activeTab === "audit" ? "#1e293b" : "transparent",
              border: "none",
              cursor: "pointer",
              textAlign: "left",
            }}
          >
            📜 Platform Audit
          </button>
        </nav>

        {/* Content Canvas */}
        <main style={{ flex: 1, padding: "28px 36px", overflowY: "auto" }}>
          {/* TAB 1: DASHBOARD */}
          {activeTab === "dashboard" && (
            <div>
              <div style={{ marginBottom: "24px" }}>
                <h2 style={{ fontSize: "20px", fontWeight: "700", margin: "0 0 6px 0" }}>
                  Platform Overview & Metrics
                </h2>
                <p style={{ fontSize: "13px", color: "#94a3b8", margin: 0 }}>
                  Real backend counts for merchant accounts, businesses, devices, and subscriptions.
                </p>
              </div>

              {dashboardError && (
                <div
                  style={{
                    backgroundColor: "rgba(239, 68, 68, 0.15)",
                    border: "1px solid #ef4444",
                    borderRadius: "6px",
                    padding: "12px 16px",
                    color: "#fca5a5",
                    fontSize: "13px",
                    marginBottom: "20px",
                  }}
                >
                  ⚠️ Error loading dashboard metrics: {dashboardError}
                </div>
              )}

              {loadingDashboard ? (
                <div style={{ color: "#94a3b8", fontSize: "14px", padding: "40px 0" }}>
                  Retrieving platform metrics...
                </div>
              ) : dashboardMetrics ? (
                <div
                  style={{
                    display: "grid",
                    gridTemplateColumns: "repeat(auto-fill, minmax(260px, 1fr))",
                    gap: "18px",
                  }}
                >
                  {/* Metric Card: Merchant Accounts */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <div style={{ fontSize: "12px", color: "#94a3b8", fontWeight: "600", textTransform: "uppercase" }}>
                      Merchant Accounts
                    </div>
                    <div style={{ fontSize: "28px", fontWeight: "700", margin: "10px 0 6px 0", color: "#f8fafc" }}>
                      {dashboardMetrics.totalMerchantAccounts}
                    </div>
                    <div style={{ fontSize: "12px", color: "#64748b", display: "flex", gap: "12px" }}>
                      <span style={{ color: "#4ade80" }}>● {dashboardMetrics.activeMerchantAccounts} Active</span>
                      <span style={{ color: "#f87171" }}>● {dashboardMetrics.suspendedMerchantAccounts} Suspended</span>
                    </div>
                  </div>

                  {/* Metric Card: Businesses */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <div style={{ fontSize: "12px", color: "#94a3b8", fontWeight: "600", textTransform: "uppercase" }}>
                      Total Businesses
                    </div>
                    <div style={{ fontSize: "28px", fontWeight: "700", margin: "10px 0 6px 0", color: "#f8fafc" }}>
                      {dashboardMetrics.totalBusinesses}
                    </div>
                    <div style={{ fontSize: "12px", color: "#64748b" }}>
                      Across all registered merchant accounts
                    </div>
                  </div>

                  {/* Metric Card: Users */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <div style={{ fontSize: "12px", color: "#94a3b8", fontWeight: "600", textTransform: "uppercase" }}>
                      Business Users
                    </div>
                    <div style={{ fontSize: "28px", fontWeight: "700", margin: "10px 0 6px 0", color: "#f8fafc" }}>
                      {dashboardMetrics.totalUsers}
                    </div>
                    <div style={{ fontSize: "12px", color: "#64748b" }}>
                      Shop owners and employee accounts
                    </div>
                  </div>

                  {/* Metric Card: Devices */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <div style={{ fontSize: "12px", color: "#94a3b8", fontWeight: "600", textTransform: "uppercase" }}>
                      Authorized Devices
                    </div>
                    <div style={{ fontSize: "28px", fontWeight: "700", margin: "10px 0 6px 0", color: "#f8fafc" }}>
                      {dashboardMetrics.activeDevices}
                    </div>
                    <div style={{ fontSize: "12px", color: "#64748b", display: "flex", gap: "12px" }}>
                      <span style={{ color: "#4ade80" }}>● {dashboardMetrics.activeDevices} Active</span>
                      <span style={{ color: "#f87171" }}>● {dashboardMetrics.revokedDevices} Revoked</span>
                    </div>
                  </div>

                  {/* Metric Card: Subscriptions */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <div style={{ fontSize: "12px", color: "#94a3b8", fontWeight: "600", textTransform: "uppercase" }}>
                      Cloud Subscriptions
                    </div>
                    <div style={{ fontSize: "28px", fontWeight: "700", margin: "10px 0 6px 0", color: "#f8fafc" }}>
                      {dashboardMetrics.activeSubscriptions}
                    </div>
                    <div style={{ fontSize: "12px", color: "#64748b", display: "flex", gap: "12px" }}>
                      <span style={{ color: "#4ade80" }}>● {dashboardMetrics.activeSubscriptions} Active</span>
                      <span style={{ color: "#94a3b8" }}>● {dashboardMetrics.expiredSubscriptions} Expired</span>
                    </div>
                  </div>
                </div>
              ) : (
                <div style={{ color: "#64748b" }}>No metrics recorded.</div>
              )}
            </div>
          )}

          {/* TAB 2: MERCHANT DIRECTORY */}
          {activeTab === "directory" && (
            <div>
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  marginBottom: "20px",
                }}
              >
                <div>
                  <h2 style={{ fontSize: "20px", fontWeight: "700", margin: "0 0 4px 0" }}>
                    Merchant Account Directory
                  </h2>
                  <p style={{ fontSize: "13px", color: "#94a3b8", margin: 0 }}>
                    Manage platform-level merchant accounts, view device counts, and govern lifecycle state.
                  </p>
                </div>

                <button
                  onClick={() => loadDirectory(directoryPage)}
                  style={{
                    backgroundColor: "#1e293b",
                    color: "#cbd5e1",
                    border: "1px solid #334155",
                    borderRadius: "6px",
                    padding: "8px 14px",
                    fontSize: "12px",
                    fontWeight: "500",
                    cursor: "pointer",
                  }}
                >
                  🔄 Refresh
                </button>
              </div>

              {/* Filters & Search */}
              <div
                style={{
                  display: "flex",
                  gap: "12px",
                  marginBottom: "16px",
                  alignItems: "center",
                }}
              >
                <input
                  type="text"
                  placeholder="Search by merchant ID or business name..."
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") loadDirectory(1);
                  }}
                  style={{
                    flex: 1,
                    maxWidth: "360px",
                    backgroundColor: "#111c34",
                    border: "1px solid #1e293b",
                    borderRadius: "6px",
                    padding: "8px 12px",
                    fontSize: "13px",
                    color: "#f8fafc",
                    outline: "none",
                  }}
                />

                <select
                  value={statusFilter}
                  onChange={(e) => {
                    setStatusFilter(e.target.value as CloudMerchantAccountStatus | "ALL");
                  }}
                  style={{
                    backgroundColor: "#111c34",
                    border: "1px solid #1e293b",
                    borderRadius: "6px",
                    padding: "8px 12px",
                    fontSize: "13px",
                    color: "#f8fafc",
                    outline: "none",
                  }}
                >
                  <option value="ALL">All Statuses</option>
                  <option value="ACTIVE">ACTIVE</option>
                  <option value="SUSPENDED">SUSPENDED</option>
                  <option value="CLOSED">CLOSED</option>
                </select>

                <button
                  onClick={() => loadDirectory(1)}
                  style={{
                    backgroundColor: "#2563eb",
                    color: "#ffffff",
                    border: "none",
                    borderRadius: "6px",
                    padding: "8px 16px",
                    fontSize: "13px",
                    fontWeight: "500",
                    cursor: "pointer",
                  }}
                >
                  Filter
                </button>
              </div>

              {directoryError && (
                <div
                  style={{
                    backgroundColor: "rgba(239, 68, 68, 0.15)",
                    border: "1px solid #ef4444",
                    borderRadius: "6px",
                    padding: "10px 14px",
                    color: "#fca5a5",
                    fontSize: "13px",
                    marginBottom: "16px",
                  }}
                >
                  ⚠️ Error: {directoryError}
                </div>
              )}

              {/* Table */}
              <div
                style={{
                  backgroundColor: "#111c34",
                  border: "1px solid #1e293b",
                  borderRadius: "8px",
                  overflow: "hidden",
                }}
              >
                <table style={{ width: "100%", borderCollapse: "collapse", textAlign: "left", fontSize: "13px" }}>
                  <thead>
                    <tr style={{ backgroundColor: "#0d1629", borderBottom: "1px solid #1e293b", color: "#94a3b8" }}>
                      <th style={{ padding: "12px 16px" }}>Merchant Account ID</th>
                      <th style={{ padding: "12px 16px" }}>Shop & Address</th>
                      <th style={{ padding: "12px 16px" }}>Owner & Contact</th>
                      <th style={{ padding: "12px 16px" }}>Status</th>
                      <th style={{ padding: "12px 16px" }}>Subscription Tier</th>
                      <th style={{ padding: "12px 16px" }}>Users / Devices</th>
                      <th style={{ padding: "12px 16px" }}>Registered</th>
                      <th style={{ padding: "12px 16px", textAlign: "right" }}>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {directoryLoading ? (
                      <tr>
                        <td colSpan={8} style={{ padding: "30px", textAlign: "center", color: "#94a3b8" }}>
                          Loading merchant directory...
                        </td>
                      </tr>
                    ) : directoryItems.length === 0 ? (
                      <tr>
                        <td colSpan={8} style={{ padding: "30px", textAlign: "center", color: "#64748b" }}>
                          No merchant accounts found matching query.
                        </td>
                      </tr>
                    ) : (
                      directoryItems.map((item) => (
                        <tr
                          key={item.merchantAccountId}
                          style={{
                            borderBottom: "1px solid #1e293b",
                            transition: "background 0.1s",
                          }}
                        >
                          <td style={{ padding: "12px 16px", fontFamily: "monospace", color: "#38bdf8" }}>
                            {item.merchantAccountId}
                          </td>
                          <td style={{ padding: "12px 16px", color: "#f8fafc" }}>
                            <div style={{ fontWeight: "600" }}>{item.businessName}</div>
                            {item.shopAddress && (
                              <div style={{ fontSize: "11px", color: "#64748b", marginTop: "2px" }}>
                                📍 {item.shopAddress}
                              </div>
                            )}
                          </td>
                          <td style={{ padding: "12px 16px", color: "#cbd5e1" }}>
                            <div>{item.ownerName || "Owner"}</div>
                            {item.mobileNumber ? (
                              <div style={{ fontSize: "11px", color: "#38bdf8", fontFamily: "monospace", marginTop: "2px" }}>
                                📞 {item.mobileNumber}
                              </div>
                            ) : (
                              <div style={{ fontSize: "11px", color: "#64748b", marginTop: "2px" }}>
                                No mobile registered
                              </div>
                            )}
                          </td>
                          <td style={{ padding: "12px 16px" }}>
                            <span
                              style={{
                                display: "inline-block",
                                padding: "2px 8px",
                                borderRadius: "4px",
                                fontSize: "11px",
                                fontWeight: "600",
                                backgroundColor:
                                  item.accountStatus === "ACTIVE"
                                    ? "rgba(34, 197, 94, 0.15)"
                                    : item.accountStatus === "SUSPENDED"
                                      ? "rgba(234, 179, 8, 0.15)"
                                      : "rgba(148, 163, 184, 0.15)",
                                color:
                                  item.accountStatus === "ACTIVE"
                                    ? "#4ade80"
                                    : item.accountStatus === "SUSPENDED"
                                      ? "#facc15"
                                      : "#94a3b8",
                              }}
                            >
                              {item.accountStatus}
                            </span>
                          </td>
                          <td style={{ padding: "12px 16px", color: "#cbd5e1" }}>
                            <div style={{ display: "flex", alignItems: "center", gap: "6px" }}>
                              <span style={{ fontWeight: "600", color: "#f8fafc" }}>{item.subscriptionPlan}</span>
                              {item.isTrial && (
                                <span style={{ padding: "1px 6px", borderRadius: "3px", fontSize: "10px", fontWeight: "700", backgroundColor: "rgba(245, 158, 11, 0.2)", color: "#fbbf24" }}>
                                  TRIAL
                                </span>
                              )}
                              {item.isLegacy && (
                                <span style={{ padding: "1px 6px", borderRadius: "3px", fontSize: "10px", fontWeight: "700", backgroundColor: "rgba(168, 85, 247, 0.2)", color: "#c084fc" }}>
                                  LEGACY
                                </span>
                              )}
                            </div>
                            <div style={{ fontSize: "11px", color: "#94a3b8", marginTop: "2px" }}>
                              Status: {item.subscriptionStatus}
                            </div>
                          </td>
                          <td style={{ padding: "12px 16px", color: "#cbd5e1" }}>
                            <div>{item.usersCount} users</div>
                            <div style={{ fontSize: "11px", color: "#94a3b8", marginTop: "2px" }}>{item.devicesCount} devices</div>
                          </td>
                          <td style={{ padding: "12px 16px", color: "#94a3b8" }}>
                            {item.createdAt.substring(0, 10)}
                          </td>
                          <td style={{ padding: "12px 16px", textAlign: "right" }}>
                            <button
                              onClick={() => {
                                setSelectedMerchantId(item.merchantAccountId);
                                setActiveTab("detail");
                                loadMerchantDetail(item.merchantAccountId);
                              }}
                              style={{
                                backgroundColor: "#1e293b",
                                color: "#38bdf8",
                                border: "1px solid #334155",
                                borderRadius: "4px",
                                padding: "5px 10px",
                                fontSize: "12px",
                                cursor: "pointer",
                              }}
                            >
                              View Detail →
                            </button>
                          </td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>

                {/* Pagination */}
                <div
                  style={{
                    padding: "12px 16px",
                    backgroundColor: "#0d1629",
                    borderTop: "1px solid #1e293b",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    fontSize: "12px",
                    color: "#94a3b8",
                  }}
                >
                  <div>
                    Total: {directoryTotal} accounts (Page {directoryPage} of {directoryTotalPages})
                  </div>
                  <div style={{ display: "flex", gap: "8px" }}>
                    <button
                      disabled={directoryPage <= 1}
                      onClick={() => loadDirectory(directoryPage - 1)}
                      style={{
                        backgroundColor: "#1e293b",
                        color: "#cbd5e1",
                        border: "1px solid #334155",
                        borderRadius: "4px",
                        padding: "4px 10px",
                        fontSize: "12px",
                        cursor: directoryPage <= 1 ? "not-allowed" : "pointer",
                        opacity: directoryPage <= 1 ? 0.5 : 1,
                      }}
                    >
                      Previous
                    </button>
                    <button
                      disabled={directoryPage >= directoryTotalPages}
                      onClick={() => loadDirectory(directoryPage + 1)}
                      style={{
                        backgroundColor: "#1e293b",
                        color: "#cbd5e1",
                        border: "1px solid #334155",
                        borderRadius: "4px",
                        padding: "4px 10px",
                        fontSize: "12px",
                        cursor: directoryPage >= directoryTotalPages ? "not-allowed" : "pointer",
                        opacity: directoryPage >= directoryTotalPages ? 0.5 : 1,
                      }}
                    >
                      Next
                    </button>
                  </div>
                </div>
              </div>
            </div>
          )}

          {/* TAB 3: MERCHANT DETAIL */}
          {activeTab === "detail" && (
            <div>
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  marginBottom: "24px",
                }}
              >
                <div style={{ display: "flex", alignItems: "center", gap: "12px" }}>
                  <button
                    onClick={() => setActiveTab("directory")}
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
                    ← Back to Directory
                  </button>
                  <h2 style={{ fontSize: "20px", fontWeight: "700", margin: 0 }}>
                    Merchant Account Detail
                  </h2>
                </div>

                {merchantDetail && currentAdmin.role === "PLATFORM_ADMIN" && (
                  <div style={{ display: "flex", gap: "10px" }}>
                    {merchantDetail.account.status === "ACTIVE" && (
                      <button
                        onClick={() => {
                          setStatusActionTarget("SUSPENDED");
                          setStatusReason("");
                          setStatusActionError(null);
                          setShowStatusModal(true);
                        }}
                        style={{
                          backgroundColor: "rgba(239, 68, 68, 0.15)",
                          color: "#fca5a5",
                          border: "1px solid rgba(239, 68, 68, 0.4)",
                          borderRadius: "6px",
                          padding: "8px 14px",
                          fontSize: "13px",
                          fontWeight: "600",
                          cursor: "pointer",
                        }}
                      >
                        ⚠️ Suspend Account
                      </button>
                    )}

                    {merchantDetail.account.status === "SUSPENDED" && (
                      <button
                        onClick={() => {
                          setStatusActionTarget("ACTIVE");
                          setStatusReason("");
                          setStatusActionError(null);
                          setShowStatusModal(true);
                        }}
                        style={{
                          backgroundColor: "rgba(34, 197, 94, 0.15)",
                          color: "#4ade80",
                          border: "1px solid rgba(34, 197, 94, 0.4)",
                          borderRadius: "6px",
                          padding: "8px 14px",
                          fontSize: "13px",
                          fontWeight: "600",
                          cursor: "pointer",
                        }}
                      >
                        ✓ Reactivate Account
                      </button>
                    )}

                    {merchantDetail.account.status === "CLOSED" && (
                      <span
                        style={{
                          color: "#94a3b8",
                          fontSize: "12px",
                          fontStyle: "italic",
                          alignSelf: "center",
                        }}
                      >
                        Closed accounts cannot be reactivated
                      </span>
                    )}
                  </div>
                )}
              </div>

              {detailError && (
                <div
                  style={{
                    backgroundColor: "rgba(239, 68, 68, 0.15)",
                    border: "1px solid #ef4444",
                    borderRadius: "6px",
                    padding: "12px 16px",
                    color: "#fca5a5",
                    fontSize: "13px",
                    marginBottom: "20px",
                  }}
                >
                  ⚠️ Error: {detailError}
                </div>
              )}

              {detailLoading ? (
                <div style={{ color: "#94a3b8", fontSize: "14px", padding: "40px 0" }}>
                  Retrieving merchant account details...
                </div>
              ) : merchantDetail ? (
                <div style={{ display: "flex", flexDirection: "column", gap: "24px" }}>
                  {/* SECTION 1: ACCOUNT METADATA */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <h3 style={{ fontSize: "15px", fontWeight: "600", margin: "0 0 16px 0", color: "#38bdf8" }}>
                      1. Account Overview
                    </h3>
                    <div
                      style={{
                        display: "grid",
                        gridTemplateColumns: "repeat(auto-fit, minmax(200px, 1fr))",
                        gap: "16px",
                        fontSize: "13px",
                      }}
                    >
                      <div>
                        <div style={{ color: "#94a3b8", fontSize: "11px", textTransform: "uppercase" }}>Account ID</div>
                        <div style={{ fontFamily: "monospace", color: "#f8fafc", marginTop: "4px" }}>
                          {merchantDetail.account.id}
                        </div>
                      </div>
                      <div>
                        <div style={{ color: "#94a3b8", fontSize: "11px", textTransform: "uppercase" }}>Account Name</div>
                        <div style={{ fontWeight: "600", color: "#f8fafc", marginTop: "4px" }}>
                          {merchantDetail.account.name}
                        </div>
                      </div>
                      <div>
                        <div style={{ color: "#94a3b8", fontSize: "11px", textTransform: "uppercase" }}>Account Status</div>
                        <div style={{ marginTop: "4px" }}>
                          <span
                            style={{
                              display: "inline-block",
                              padding: "2px 8px",
                              borderRadius: "4px",
                              fontSize: "11px",
                              fontWeight: "600",
                              backgroundColor:
                                merchantDetail.account.status === "ACTIVE"
                                  ? "rgba(34, 197, 94, 0.15)"
                                  : merchantDetail.account.status === "SUSPENDED"
                                    ? "rgba(234, 179, 8, 0.15)"
                                    : "rgba(148, 163, 184, 0.15)",
                              color:
                                merchantDetail.account.status === "ACTIVE"
                                  ? "#4ade80"
                                  : merchantDetail.account.status === "SUSPENDED"
                                    ? "#facc15"
                                    : "#94a3b8",
                            }}
                          >
                            {merchantDetail.account.status}
                          </span>
                        </div>
                      </div>
                      <div>
                        <div style={{ color: "#94a3b8", fontSize: "11px", textTransform: "uppercase" }}>Created Date</div>
                        <div style={{ color: "#cbd5e1", marginTop: "4px" }}>
                          {merchantDetail.account.createdAt}
                        </div>
                      </div>
                    </div>
                  </div>

                  {/* SECTION 2: REGISTERED SHOP INFORMATION */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <h3 style={{ fontSize: "15px", fontWeight: "600", margin: "0 0 16px 0", color: "#38bdf8" }}>
                      2. Registered Shop Information ({merchantDetail.businesses.length})
                    </h3>
                    <table style={{ width: "100%", borderCollapse: "collapse", textAlign: "left", fontSize: "13px" }}>
                      <thead>
                        <tr style={{ backgroundColor: "#0d1629", borderBottom: "1px solid #1e293b", color: "#94a3b8" }}>
                          <th style={{ padding: "10px 14px" }}>Shop ID</th>
                          <th style={{ padding: "10px 14px" }}>Shop Name</th>
                          <th style={{ padding: "10px 14px" }}>Registered Address</th>
                          <th style={{ padding: "10px 14px" }}>Contact Phone</th>
                          <th style={{ padding: "10px 14px" }}>Status</th>
                          <th style={{ padding: "10px 14px" }}>Registered Date</th>
                        </tr>
                      </thead>
                      <tbody>
                        {merchantDetail.businesses.map((biz) => (
                          <tr key={biz.id} style={{ borderBottom: "1px solid #1e293b" }}>
                            <td style={{ padding: "10px 14px", fontFamily: "monospace", color: "#cbd5e1" }}>{biz.id}</td>
                            <td style={{ padding: "10px 14px", fontWeight: "500", color: "#f8fafc" }}>{biz.name}</td>
                            <td style={{ padding: "10px 14px", color: "#94a3b8" }}>
                              {merchantDetail.shopInfo?.address || "No address recorded"}
                            </td>
                            <td style={{ padding: "10px 14px", color: "#38bdf8", fontFamily: "monospace" }}>
                              {merchantDetail.shopInfo?.phone || "No phone recorded"}
                            </td>
                            <td style={{ padding: "10px 14px" }}>
                              <span style={{ color: biz.status === "ACTIVE" ? "#4ade80" : "#94a3b8", fontSize: "11px", fontWeight: "600" }}>
                                {biz.status}
                              </span>
                            </td>
                            <td style={{ padding: "10px 14px", color: "#94a3b8" }}>{biz.createdAt.substring(0, 10)}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>

                  {/* SECTION 3: BUSINESS USERS */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <h3 style={{ fontSize: "15px", fontWeight: "600", margin: "0 0 16px 0", color: "#38bdf8" }}>
                      3. Business Users ({merchantDetail.users.length})
                    </h3>
                    <table style={{ width: "100%", borderCollapse: "collapse", textAlign: "left", fontSize: "13px" }}>
                      <thead>
                        <tr style={{ backgroundColor: "#0d1629", borderBottom: "1px solid #1e293b", color: "#94a3b8" }}>
                          <th style={{ padding: "10px 14px" }}>User ID</th>
                          <th style={{ padding: "10px 14px" }}>Business ID</th>
                          <th style={{ padding: "10px 14px" }}>Role</th>
                          <th style={{ padding: "10px 14px" }}>Status</th>
                          <th style={{ padding: "10px 14px" }}>Created</th>
                        </tr>
                      </thead>
                      <tbody>
                        {merchantDetail.users.map((u) => (
                          <tr key={u.id} style={{ borderBottom: "1px solid #1e293b" }}>
                            <td style={{ padding: "10px 14px", fontFamily: "monospace", color: "#cbd5e1" }}>{u.userId}</td>
                            <td style={{ padding: "10px 14px", fontFamily: "monospace", color: "#94a3b8" }}>{u.businessId}</td>
                            <td style={{ padding: "10px 14px", fontWeight: "600", color: u.role === "OWNER" ? "#38bdf8" : "#cbd5e1" }}>
                              {u.role}
                            </td>
                            <td style={{ padding: "10px 14px", color: u.status === "ACTIVE" ? "#4ade80" : "#f87171" }}>
                              {u.status}
                            </td>
                            <td style={{ padding: "10px 14px", color: "#94a3b8" }}>{u.createdAt.substring(0, 10)}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>

                  {/* SECTION 4: DEVICES */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <h3 style={{ fontSize: "15px", fontWeight: "600", margin: "0 0 16px 0", color: "#38bdf8" }}>
                      4. Devices ({merchantDetail.devices.length})
                    </h3>
                    <table style={{ width: "100%", borderCollapse: "collapse", textAlign: "left", fontSize: "13px" }}>
                      <thead>
                        <tr style={{ backgroundColor: "#0d1629", borderBottom: "1px solid #1e293b", color: "#94a3b8" }}>
                          <th style={{ padding: "10px 14px" }}>Device ID</th>
                          <th style={{ padding: "10px 14px" }}>Device Name</th>
                          <th style={{ padding: "10px 14px" }}>Type</th>
                          <th style={{ padding: "10px 14px" }}>Status</th>
                          <th style={{ padding: "10px 14px" }}>Last Authenticated</th>
                          <th style={{ padding: "10px 14px" }}>Last Seen</th>
                        </tr>
                      </thead>
                      <tbody>
                        {merchantDetail.devices.map((d) => (
                          <tr key={d.id} style={{ borderBottom: "1px solid #1e293b" }}>
                            <td style={{ padding: "10px 14px", fontFamily: "monospace", color: "#cbd5e1" }}>{d.id}</td>
                            <td style={{ padding: "10px 14px", fontWeight: "500", color: "#f8fafc" }}>{d.deviceName}</td>
                            <td style={{ padding: "10px 14px", color: "#cbd5e1" }}>{d.deviceType}</td>
                            <td style={{ padding: "10px 14px" }}>
                              <span style={{ color: d.status === "ACTIVE" ? "#4ade80" : "#f87171", fontSize: "11px", fontWeight: "600" }}>
                                {d.status}
                              </span>
                            </td>
                            <td style={{ padding: "10px 14px", color: "#94a3b8" }}>
                              {d.lastAuthenticatedAt ? d.lastAuthenticatedAt.substring(0, 19).replace("T", " ") : "Never"}
                            </td>
                            <td style={{ padding: "10px 14px", color: "#94a3b8" }}>
                              {d.lastSeenAt ? d.lastSeenAt.substring(0, 19).replace("T", " ") : "Never"}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>

                  {/* SECTION 5: SUBSCRIPTION */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <h3 style={{ fontSize: "15px", fontWeight: "600", margin: "0 0 16px 0", color: "#38bdf8" }}>
                      5. Subscription & Entitlement State
                    </h3>
                    {merchantDetail.subscription ? (
                      <div
                        style={{
                          display: "grid",
                          gridTemplateColumns: "repeat(auto-fit, minmax(200px, 1fr))",
                          gap: "16px",
                          fontSize: "13px",
                        }}
                      >
                        <div>
                          <div style={{ color: "#94a3b8", fontSize: "11px", textTransform: "uppercase" }}>Plan & Tier</div>
                          <div style={{ fontWeight: "600", color: "#f8fafc", marginTop: "4px", display: "flex", alignItems: "center", gap: "6px" }}>
                            <span>{merchantDetail.subscription.planCode}</span>
                            {merchantDetail.subscription.planCode === "TRIAL" && (
                              <span style={{ padding: "1px 6px", borderRadius: "3px", fontSize: "10px", fontWeight: "700", backgroundColor: "rgba(245, 158, 11, 0.2)", color: "#fbbf24" }}>
                                EVALUATION
                              </span>
                            )}
                            {merchantDetail.subscription.planCode === "LEGACY_ACCESS" && (
                              <span style={{ padding: "1px 6px", borderRadius: "3px", fontSize: "10px", fontWeight: "700", backgroundColor: "rgba(168, 85, 247, 0.2)", color: "#c084fc" }}>
                                GRANDFATHERED
                              </span>
                            )}
                          </div>
                        </div>
                        <div>
                          <div style={{ color: "#94a3b8", fontSize: "11px", textTransform: "uppercase" }}>Status</div>
                          <div style={{ color: "#4ade80", fontWeight: "600", marginTop: "4px" }}>
                            {merchantDetail.subscription.status}
                          </div>
                        </div>
                        <div>
                          <div style={{ color: "#94a3b8", fontSize: "11px", textTransform: "uppercase" }}>Started At</div>
                          <div style={{ color: "#cbd5e1", marginTop: "4px" }}>
                            {merchantDetail.subscription.startedAt.substring(0, 10)}
                          </div>
                        </div>
                        <div>
                          <div style={{ color: "#94a3b8", fontSize: "11px", textTransform: "uppercase" }}>Expires At</div>
                          <div style={{ color: "#cbd5e1", marginTop: "4px" }}>
                            {merchantDetail.subscription.expiresAt ? merchantDetail.subscription.expiresAt.substring(0, 10) : "Perpetual"}
                          </div>
                        </div>
                      </div>
                    ) : (
                      <div style={{ color: "#64748b", fontSize: "13px" }}>
                        No active cloud subscription recorded for this merchant account.
                      </div>
                    )}
                  </div>

                  {/* SECTION 6: RECENT ACTIVITY */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <h3 style={{ fontSize: "15px", fontWeight: "600", margin: "0 0 16px 0", color: "#38bdf8" }}>
                      6. Recent Account Platform Activity
                    </h3>
                    {merchantDetail.recentActivity.length === 0 ? (
                      <div style={{ color: "#64748b", fontSize: "13px" }}>No platform activity logged yet.</div>
                    ) : (
                      <table style={{ width: "100%", borderCollapse: "collapse", textAlign: "left", fontSize: "13px" }}>
                        <thead>
                          <tr style={{ backgroundColor: "#0d1629", borderBottom: "1px solid #1e293b", color: "#94a3b8" }}>
                            <th style={{ padding: "10px 14px" }}>Timestamp</th>
                            <th style={{ padding: "10px 14px" }}>Action</th>
                            <th style={{ padding: "10px 14px" }}>Actor / Entity</th>
                            <th style={{ padding: "10px 14px" }}>Details</th>
                          </tr>
                        </thead>
                        <tbody>
                          {merchantDetail.recentActivity.map((log) => (
                            <tr key={log.id} style={{ borderBottom: "1px solid #1e293b" }}>
                              <td style={{ padding: "10px 14px", color: "#94a3b8", whiteSpace: "nowrap" }}>
                                {log.createdAt.substring(0, 19).replace("T", " ")}
                              </td>
                              <td style={{ padding: "10px 14px", fontWeight: "600", color: "#38bdf8" }}>
                                {log.action}
                              </td>
                              <td style={{ padding: "10px 14px", fontFamily: "monospace", color: "#cbd5e1" }}>
                                {log.actorUserId || "SYSTEM"} ({log.entityType})
                              </td>
                              <td style={{ padding: "10px 14px", color: "#94a3b8" }}>
                                {log.details || "—"}
                              </td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    )}
                  </div>

                  {/* SECTION 7: CLOUD SYNC OBSERVABILITY (READ-ONLY) */}
                  <div
                    style={{
                      backgroundColor: "#111c34",
                      border: "1px solid #1e293b",
                      borderRadius: "8px",
                      padding: "20px",
                    }}
                  >
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "16px" }}>
                      <h3 style={{ fontSize: "15px", fontWeight: "600", margin: 0, color: "#38bdf8" }}>
                        7. Cloud Sync Engine Observability
                      </h3>
                      <span
                        style={{
                          backgroundColor: "#1e293b",
                          color: "#94a3b8",
                          fontSize: "11px",
                          fontWeight: "600",
                          padding: "3px 8px",
                          borderRadius: "4px",
                          textTransform: "uppercase",
                        }}
                      >
                        Read-Only Admin View
                      </span>
                    </div>

                    <div
                      style={{
                        display: "grid",
                        gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))",
                        gap: "14px",
                      }}
                    >
                      <div style={{ backgroundColor: "#0d1629", border: "1px solid #1e293b", borderRadius: "6px", padding: "14px" }}>
                        <div style={{ fontSize: "11px", color: "#94a3b8", textTransform: "uppercase", fontWeight: "600" }}>
                          Last Sync
                        </div>
                        <div style={{ fontSize: "13px", fontWeight: "600", color: "#f8fafc", marginTop: "6px" }}>
                          {syncObservability?.lastSyncAt || "Never Synced"}
                        </div>
                      </div>

                      <div style={{ backgroundColor: "#0d1629", border: "1px solid #1e293b", borderRadius: "6px", padding: "14px" }}>
                        <div style={{ fontSize: "11px", color: "#94a3b8", textTransform: "uppercase", fontWeight: "600" }}>
                          Device Count
                        </div>
                        <div style={{ fontSize: "20px", fontWeight: "700", color: "#38bdf8", marginTop: "4px" }}>
                          {syncObservability?.deviceCount ?? merchantDetail.devices.length}
                        </div>
                      </div>

                      <div style={{ backgroundColor: "#0d1629", border: "1px solid #1e293b", borderRadius: "6px", padding: "14px" }}>
                        <div style={{ fontSize: "11px", color: "#94a3b8", textTransform: "uppercase", fontWeight: "600" }}>
                          Pending Events
                        </div>
                        <div style={{ fontSize: "20px", fontWeight: "700", color: "#a78bfa", marginTop: "4px" }}>
                          {syncObservability?.pendingEvents ?? 0}
                        </div>
                      </div>

                      <div style={{ backgroundColor: "#0d1629", border: "1px solid #1e293b", borderRadius: "6px", padding: "14px" }}>
                        <div style={{ fontSize: "11px", color: "#94a3b8", textTransform: "uppercase", fontWeight: "600" }}>
                          Failed Events
                        </div>
                        <div
                          style={{
                            fontSize: "20px",
                            fontWeight: "700",
                            color: (syncObservability?.failedEvents ?? 0) > 0 ? "#f87171" : "#10b981",
                            marginTop: "4px",
                          }}
                        >
                          {syncObservability?.failedEvents ?? 0}
                        </div>
                      </div>

                      <div style={{ backgroundColor: "#0d1629", border: "1px solid #1e293b", borderRadius: "6px", padding: "14px" }}>
                        <div style={{ fontSize: "11px", color: "#94a3b8", textTransform: "uppercase", fontWeight: "600" }}>
                          Conflict Count
                        </div>
                        <div
                          style={{
                            fontSize: "20px",
                            fontWeight: "700",
                            color: (syncObservability?.conflictCount ?? 0) > 0 ? "#fbbf24" : "#10b981",
                            marginTop: "4px",
                          }}
                        >
                          {syncObservability?.conflictCount ?? 0}
                        </div>
                      </div>

                      <div style={{ backgroundColor: "#0d1629", border: "1px solid #1e293b", borderRadius: "6px", padding: "14px" }}>
                        <div style={{ fontSize: "11px", color: "#94a3b8", textTransform: "uppercase", fontWeight: "600" }}>
                          Cloud Sequence
                        </div>
                        <div style={{ fontSize: "20px", fontWeight: "700", color: "#34d399", marginTop: "4px" }}>
                          {syncObservability?.lastCloudSequence ?? 0}
                        </div>
                      </div>
                    </div>
                  </div>
                </div>
              ) : null}
            </div>
          )}

          {/* TAB 4: PLATFORM AUDIT */}
          {activeTab === "audit" && (
            <div>
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  marginBottom: "20px",
                }}
              >
                <div>
                  <h2 style={{ fontSize: "20px", fontWeight: "700", margin: "0 0 4px 0" }}>
                    Platform Audit Trail
                  </h2>
                  <p style={{ fontSize: "13px", color: "#94a3b8", margin: 0 }}>
                    Append-only security and administrative governance audit log ({auditTotal} events recorded). Zero sensitive secrets logged.
                  </p>
                </div>

                <button
                  onClick={loadAuditLogs}
                  style={{
                    backgroundColor: "#1e293b",
                    color: "#cbd5e1",
                    border: "1px solid #334155",
                    borderRadius: "6px",
                    padding: "8px 14px",
                    fontSize: "12px",
                    fontWeight: "500",
                    cursor: "pointer",
                  }}
                >
                  🔄 Refresh
                </button>
              </div>

              {/* Filters */}
              <div style={{ display: "flex", gap: "12px", marginBottom: "16px" }}>
                <input
                  type="text"
                  placeholder="Filter by Merchant Account ID..."
                  value={auditFilterAccount}
                  onChange={(e) => setAuditFilterAccount(e.target.value)}
                  style={{
                    backgroundColor: "#111c34",
                    border: "1px solid #1e293b",
                    borderRadius: "6px",
                    padding: "8px 12px",
                    fontSize: "13px",
                    color: "#f8fafc",
                    outline: "none",
                    flex: 1,
                    maxWidth: "280px",
                  }}
                />

                <input
                  type="text"
                  placeholder="Filter by Action (e.g. AUTH, SUSPEND)..."
                  value={auditFilterAction}
                  onChange={(e) => setAuditFilterAction(e.target.value)}
                  style={{
                    backgroundColor: "#111c34",
                    border: "1px solid #1e293b",
                    borderRadius: "6px",
                    padding: "8px 12px",
                    fontSize: "13px",
                    color: "#f8fafc",
                    outline: "none",
                    flex: 1,
                    maxWidth: "280px",
                  }}
                />

                <button
                  onClick={loadAuditLogs}
                  style={{
                    backgroundColor: "#2563eb",
                    color: "#ffffff",
                    border: "none",
                    borderRadius: "6px",
                    padding: "8px 16px",
                    fontSize: "13px",
                    fontWeight: "500",
                    cursor: "pointer",
                  }}
                >
                  Apply Filters
                </button>
              </div>

              {auditError && (
                <div
                  style={{
                    backgroundColor: "rgba(239, 68, 68, 0.15)",
                    border: "1px solid #ef4444",
                    borderRadius: "6px",
                    padding: "10px 14px",
                    color: "#fca5a5",
                    fontSize: "13px",
                    marginBottom: "16px",
                  }}
                >
                  ⚠️ Error: {auditError}
                </div>
              )}

              {/* Table */}
              <div
                style={{
                  backgroundColor: "#111c34",
                  border: "1px solid #1e293b",
                  borderRadius: "8px",
                  overflow: "hidden",
                }}
              >
                <table style={{ width: "100%", borderCollapse: "collapse", textAlign: "left", fontSize: "13px" }}>
                  <thead>
                    <tr style={{ backgroundColor: "#0d1629", borderBottom: "1px solid #1e293b", color: "#94a3b8" }}>
                      <th style={{ padding: "12px 16px" }}>Timestamp</th>
                      <th style={{ padding: "12px 16px" }}>Account ID</th>
                      <th style={{ padding: "12px 16px" }}>Action</th>
                      <th style={{ padding: "12px 16px" }}>Entity</th>
                      <th style={{ padding: "12px 16px" }}>Actor</th>
                      <th style={{ padding: "12px 16px" }}>Details</th>
                    </tr>
                  </thead>
                  <tbody>
                    {auditLoading ? (
                      <tr>
                        <td colSpan={6} style={{ padding: "30px", textAlign: "center", color: "#94a3b8" }}>
                          Loading audit records...
                        </td>
                      </tr>
                    ) : auditLogs.length === 0 ? (
                      <tr>
                        <td colSpan={6} style={{ padding: "30px", textAlign: "center", color: "#64748b" }}>
                          No audit records found.
                        </td>
                      </tr>
                    ) : (
                      auditLogs.map((log) => (
                        <tr key={log.id} style={{ borderBottom: "1px solid #1e293b" }}>
                          <td style={{ padding: "12px 16px", color: "#94a3b8", whiteSpace: "nowrap" }}>
                            {log.createdAt.substring(0, 19).replace("T", " ")}
                          </td>
                          <td style={{ padding: "12px 16px", fontFamily: "monospace", color: "#cbd5e1" }}>
                            {log.merchantAccountId}
                          </td>
                          <td style={{ padding: "12px 16px", fontWeight: "600", color: "#38bdf8" }}>
                            {log.action}
                          </td>
                          <td style={{ padding: "12px 16px", color: "#cbd5e1" }}>
                            {log.entityType}
                          </td>
                          <td style={{ padding: "12px 16px", fontFamily: "monospace", color: "#94a3b8" }}>
                            {log.actorUserId || "SYSTEM"}
                          </td>
                          <td style={{ padding: "12px 16px", color: "#cbd5e1" }}>
                            {log.details || "—"}
                          </td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>
            </div>
          )}
        </main>
      </div>

      {/* STATUS UPDATE MODAL */}
      {showStatusModal && statusActionTarget && (
        <div
          style={{
            position: "fixed",
            top: 0,
            left: 0,
            right: 0,
            bottom: 0,
            backgroundColor: "rgba(0, 0, 0, 0.75)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            padding: "20px",
            zIndex: 9999,
          }}
        >
          <div
            style={{
              backgroundColor: "#1e293b",
              border: "1px solid #334155",
              borderRadius: "10px",
              padding: "24px",
              maxWidth: "460px",
              width: "100%",
            }}
          >
            <h3 style={{ fontSize: "16px", fontWeight: "700", margin: "0 0 12px 0", color: "#f8fafc" }}>
              Confirm Account Status Change
            </h3>

            <p style={{ fontSize: "13px", color: "#cbd5e1", lineHeight: "1.5", margin: "0 0 16px 0" }}>
              Are you sure you want to transition merchant account{" "}
              <strong style={{ color: "#38bdf8", fontFamily: "monospace" }}>{selectedMerchantId}</strong> to{" "}
              <strong style={{ color: statusActionTarget === "ACTIVE" ? "#4ade80" : "#f87171" }}>
                {statusActionTarget}
              </strong>
              ?
            </p>

            {statusActionError && (
              <div
                style={{
                  backgroundColor: "rgba(239, 68, 68, 0.15)",
                  border: "1px solid #ef4444",
                  borderRadius: "6px",
                  padding: "10px",
                  color: "#fca5a5",
                  fontSize: "12px",
                  marginBottom: "14px",
                }}
              >
                ⚠️ {statusActionError}
              </div>
            )}

            <div style={{ marginBottom: "20px" }}>
              <label
                style={{
                  display: "block",
                  fontSize: "12px",
                  fontWeight: "600",
                  color: "#cbd5e1",
                  marginBottom: "6px",
                }}
              >
                Reason for change (Mandatory audit trail):
              </label>
              <textarea
                value={statusReason}
                onChange={(e) => setStatusReason(e.target.value)}
                placeholder="e.g. Account compliance review completed, or merchant requested temporary hold..."
                rows={3}
                style={{
                  width: "100%",
                  boxSizing: "border-box",
                  backgroundColor: "#0f172a",
                  border: "1px solid #334155",
                  borderRadius: "6px",
                  padding: "8px 10px",
                  fontSize: "13px",
                  color: "#f8fafc",
                  outline: "none",
                  resize: "vertical",
                }}
              />
            </div>

            <div style={{ display: "flex", justifyContent: "flex-end", gap: "10px" }}>
              <button
                type="button"
                onClick={() => setShowStatusModal(false)}
                disabled={statusUpdating}
                style={{
                  backgroundColor: "#334155",
                  color: "#cbd5e1",
                  border: "none",
                  borderRadius: "6px",
                  padding: "8px 16px",
                  fontSize: "13px",
                  fontWeight: "500",
                  cursor: "pointer",
                }}
              >
                Cancel
              </button>

              <button
                type="button"
                onClick={handleUpdateStatus}
                disabled={statusUpdating || !statusReason.trim()}
                style={{
                  backgroundColor: statusActionTarget === "ACTIVE" ? "#16a34a" : "#dc2626",
                  color: "#ffffff",
                  border: "none",
                  borderRadius: "6px",
                  padding: "8px 16px",
                  fontSize: "13px",
                  fontWeight: "600",
                  cursor: statusUpdating || !statusReason.trim() ? "not-allowed" : "pointer",
                }}
              >
                {statusUpdating ? "Applying..." : "Confirm & Update"}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
