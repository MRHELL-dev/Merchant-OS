import React, { useState } from "react";
import type { OrderNotificationItem } from "@merchant-os/shared";
import {
  markNotificationAsRead,
  markAllNotificationsAsRead,
  dismissNotification,
} from "../services";
import { formatCurrencyInr } from "../utils/currency-display";

interface NotificationCenterModalProps {
  isOpen: boolean;
  onClose: () => void;
  notifications: OrderNotificationItem[];
  unreadCount: number;
  onRefresh: () => Promise<void>;
  onNavigateToOrder: (orderId: string) => void;
  showNotification: (msg: string, type: "success" | "error" | "info") => void;
}

export const NotificationCenterModal: React.FC<NotificationCenterModalProps> = ({
  isOpen,
  onClose,
  notifications,
  unreadCount,
  onRefresh,
  onNavigateToOrder,
  showNotification,
}) => {
  const [filterUnreadOnly, setFilterUnreadOnly] = useState(false);
  const [processingId, setProcessingId] = useState<string | null>(null);
  const [markingAll, setMarkingAll] = useState(false);

  if (!isOpen) return null;

  const filtered = filterUnreadOnly
    ? notifications.filter((n) => n.status === "UNREAD")
    : notifications;

  const handleMarkAsRead = async (notifId: string, e?: React.MouseEvent) => {
    if (e) e.stopPropagation();
    try {
      setProcessingId(notifId);
      await markNotificationAsRead({ notificationId: notifId });
      await onRefresh();
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to mark as read", "error");
    } finally {
      setProcessingId(null);
    }
  };

  const handleMarkAllRead = async () => {
    try {
      setMarkingAll(true);
      const count = await markAllNotificationsAsRead();
      await onRefresh();
      showNotification(`Marked ${count} notification(s) as read`, "success");
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to mark all as read", "error");
    } finally {
      setMarkingAll(false);
    }
  };

  const handleDismiss = async (notifId: string, e?: React.MouseEvent) => {
    if (e) e.stopPropagation();
    try {
      setProcessingId(notifId);
      await dismissNotification({ notificationId: notifId });
      await onRefresh();
      showNotification("Notification dismissed (order preserved)", "info");
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to dismiss notification", "error");
    } finally {
      setProcessingId(null);
    }
  };

  const handleOpenOrder = async (notif: OrderNotificationItem) => {
    try {
      if (notif.status === "UNREAD") {
        await markNotificationAsRead({ notificationId: notif.id });
        void onRefresh();
      }
      onClose();
      onNavigateToOrder(notif.entityId);
    } catch {
      onClose();
      onNavigateToOrder(notif.entityId);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose} style={{ zIndex: 1100 }}>
      <div
        className="modal-card"
        style={{
          maxWidth: "680px",
          width: "95%",
          maxHeight: "85vh",
          display: "flex",
          flexDirection: "column",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Modal Header */}
        <div className="modal-header notification-center-header">
          <div style={{ display: "flex", alignItems: "center", gap: "0.6rem", minWidth: 0, flex: "1 1 220px" }}>
            <span style={{ fontSize: "1.4rem", flexShrink: 0 }}>🔔</span>
            <div style={{ minWidth: 0 }}>
              <div style={{ display: "flex", alignItems: "center", gap: "0.5rem", flexWrap: "wrap" }}>
                <h3 className="modal-title" style={{ margin: 0 }}>Order Notifications</h3>
                {unreadCount > 0 && (
                  <span
                    className="tab-badge"
                    style={{
                      background: "#FEE2E2",
                      color: "#B91C1C",
                      fontSize: "0.75rem",
                      padding: "2px 8px",
                      borderRadius: "12px",
                      fontWeight: 700,
                    }}
                  >
                    {unreadCount} UNREAD
                  </span>
                )}
              </div>
              <p className="modal-subtitle">
                Informs you when new customer orders arrive via WhatsApp or local store intake.
              </p>
            </div>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: "0.5rem", flexShrink: 0 }}>
            {unreadCount > 0 && (
              <button
                type="button"
                className="btn btn-secondary"
                style={{ fontSize: "0.78rem", padding: "4px 10px" }}
                onClick={handleMarkAllRead}
                disabled={markingAll}
              >
                {markingAll ? "Marking..." : "Mark All Read"}
              </button>
            )}
            <button
              type="button"
              className="btn-modal-close"
              aria-label="Close notifications"
              onClick={onClose}
            >
              ✕
            </button>
          </div>
        </div>

        <div className="modal-body">
        {/* Filter Controls */}
        <div
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            flexWrap: "wrap",
            gap: "0.5rem",
            flexShrink: 0,
          }}
        >
          <div style={{ display: "flex", gap: "0.5rem" }}>
            <button
              type="button"
              className={`filter-pill-btn ${!filterUnreadOnly ? "active" : ""}`}
              onClick={() => setFilterUnreadOnly(false)}
              style={{ fontSize: "0.8rem", padding: "4px 12px" }}
            >
              All ({notifications.length})
            </button>
            <button
              type="button"
              className={`filter-pill-btn ${filterUnreadOnly ? "active" : ""}`}
              onClick={() => setFilterUnreadOnly(true)}
              style={{ fontSize: "0.8rem", padding: "4px 12px" }}
            >
              Unread ({unreadCount})
            </button>
          </div>

          <span style={{ fontSize: "0.78rem", color: "var(--text-secondary)" }}>
            Dismissing a notification preserves the customer order intact.
          </span>
        </div>

        {/* Notification List Body */}
        <div
          style={{
            overflowY: "auto",
            flex: 1,
            display: "flex",
            flexDirection: "column",
            gap: "0.75rem",
            paddingRight: "0.25rem",
          }}
        >
          {filtered.length === 0 ? (
            <div
              style={{
                textAlign: "center",
                padding: "3rem 1rem",
                color: "var(--text-secondary)",
                background: "#F8FAFC",
                borderRadius: "8px",
                border: "1px dashed var(--border-medium)",
              }}
            >
              <div style={{ fontSize: "2.5rem", marginBottom: "0.5rem" }}>🎉</div>
              <h4 style={{ margin: "0 0 0.25rem 0", color: "var(--text-primary)" }}>
                {filterUnreadOnly ? "No unread notifications" : "No notifications yet"}
              </h4>
              <p style={{ margin: 0, fontSize: "0.85rem" }}>
                When customer orders arrive through WhatsApp or local order workflows, they will appear here.
              </p>
            </div>
          ) : (
            filtered.map((item) => {
              const isUnread = item.status === "UNREAD";
              const isWhatsApp = item.orderSource === "WHATSAPP";
              const dateFormatted = new Date(item.createdAt).toLocaleString(undefined, {
                dateStyle: "medium",
                timeStyle: "short",
              });

              return (
                <div
                  key={item.id}
                  style={{
                    background: isUnread ? "#F0F9FF" : "#FFFFFF",
                    border: isUnread
                      ? "1px solid #BAE6FD"
                      : "1px solid var(--border-subtle)",
                    borderRadius: "8px",
                    padding: "0.9rem",
                    display: "flex",
                    flexDirection: "column",
                    gap: "0.5rem",
                    transition: "all 0.2s ease",
                  }}
                >
                  {/* Top Bar of Card */}
                  <div
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "flex-start",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: "0.5rem", flexWrap: "wrap" }}>
                      <span
                        style={{
                          fontWeight: 700,
                          fontSize: "0.95rem",
                          color: "var(--text-primary)",
                        }}
                      >
                        {item.orderNumber}
                      </span>

                      {isWhatsApp ? (
                        <span
                          style={{
                            background: "#DCFCE7",
                            color: "#15803D",
                            padding: "2px 8px",
                            borderRadius: "12px",
                            fontSize: "0.72rem",
                            fontWeight: 700,
                            display: "inline-flex",
                            alignItems: "center",
                            gap: "3px",
                          }}
                        >
                          💬 WhatsApp
                        </span>
                      ) : (
                        <span
                          style={{
                            background: "#DBEAFE",
                            color: "#1D4ED8",
                            padding: "2px 8px",
                            borderRadius: "12px",
                            fontSize: "0.72rem",
                            fontWeight: 700,
                            display: "inline-flex",
                            alignItems: "center",
                            gap: "3px",
                          }}
                        >
                          🏪 Local Entry
                        </span>
                      )}

                      {isUnread && (
                        <span
                          style={{
                            background: "#0284c7",
                            color: "#ffffff",
                            fontSize: "0.68rem",
                            padding: "1px 6px",
                            borderRadius: "10px",
                            fontWeight: 800,
                            letterSpacing: "0.5px",
                          }}
                        >
                          NEW
                        </span>
                      )}
                    </div>

                    <div style={{ display: "flex", alignItems: "center", gap: "0.5rem" }}>
                      <span
                        style={{
                          fontSize: "0.75rem",
                          color: "var(--text-secondary)",
                          whiteSpace: "nowrap",
                        }}
                      >
                        {dateFormatted}
                      </span>
                      <button
                        type="button"
                        onClick={(e) => handleDismiss(item.id, e)}
                        disabled={processingId === item.id}
                        title="Dismiss notification (preserves order)"
                        style={{
                          background: "transparent",
                          border: "none",
                          color: "var(--text-secondary)",
                          cursor: "pointer",
                          padding: "2px 6px",
                          fontSize: "0.95rem",
                          lineHeight: 1,
                        }}
                      >
                        ✕
                      </button>
                    </div>
                  </div>

                  {/* Customer Info & Message */}
                  <div
                    style={{
                      display: "flex",
                      flexDirection: "column",
                      gap: "0.3rem",
                      fontSize: "0.85rem",
                    }}
                  >
                    <div style={{ display: "flex", gap: "1rem", flexWrap: "wrap" }}>
                      <span>
                        <strong style={{ color: "var(--text-secondary)" }}>Customer: </strong>
                        <span style={{ color: "var(--text-primary)", fontWeight: 600 }}>
                          {item.customerName || "Walk-in Customer"}
                        </span>
                      </span>

                      {item.customerPhone && (
                        <span>
                          <strong style={{ color: "var(--text-secondary)" }}>Phone: </strong>
                          <span style={{ color: "var(--accent-blue)" }}>{item.customerPhone}</span>
                        </span>
                      )}

                      <span>
                        <strong style={{ color: "var(--text-secondary)" }}>Total: </strong>
                        <span style={{ color: "#15803D", fontWeight: 700 }}>
                          {formatCurrencyInr(item.totalAmountCents)}
                        </span>
                      </span>
                    </div>

                    {/* Products & Units requested */}
                    <div
                      style={{
                        background: "#F1F5F9",
                        border: "1px solid var(--border-subtle)",
                        padding: "0.5rem 0.65rem",
                        borderRadius: "6px",
                        fontSize: "0.82rem",
                        color: "var(--text-primary)",
                      }}
                    >
                      <strong style={{ color: "var(--text-secondary)" }}>Requested Items: </strong>
                      {item.itemsSummary}
                    </div>
                  </div>

                  {/* Actions Bar */}
                  <div
                    style={{
                      display: "flex",
                      justifyContent: "flex-end",
                      alignItems: "center",
                      gap: "0.5rem",
                      marginTop: "0.25rem",
                      paddingTop: "0.5rem",
                      borderTop: "1px solid var(--border-subtle)",
                    }}
                  >
                    {isUnread && (
                      <button
                        type="button"
                        className="btn btn-secondary"
                        style={{ fontSize: "0.75rem", padding: "3px 10px" }}
                        onClick={(e) => handleMarkAsRead(item.id, e)}
                        disabled={processingId === item.id}
                      >
                        Mark as Read
                      </button>
                    )}

                    <button
                      type="button"
                      className="btn btn-primary"
                      style={{
                        fontSize: "0.8rem",
                        padding: "4px 12px",
                        fontWeight: 600,
                        display: "inline-flex",
                        alignItems: "center",
                        gap: "4px",
                      }}
                      onClick={() => handleOpenOrder(item)}
                    >
                      <span>Open Order</span>
                      <span>→</span>
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
        </div>
      </div>
    </div>
  );
};

