/**
 * Merchant OS - Order Notifications IPC Contracts
 */

export type NotificationStatus = "UNREAD" | "READ" | "DISMISSED";
export type NotificationType = "ORDER_RECEIVED" | "ORDER_STATUS_CHANGED" | "SYSTEM";

export interface OrderNotificationItem {
  id: string;
  merchantId: string | null;
  userId: string | null;
  title: string;
  message: string;
  notificationType: NotificationType;
  entityType: string;
  entityId: string;
  orderNumber: string;
  customerName: string | null;
  customerPhone: string | null;
  orderSource: string;
  itemsSummary: string;
  totalAmountCents: number;
  status: NotificationStatus;
  createdAt: string;
  readAt: string | null;
  dismissedAt: string | null;
}

export interface NotificationSummaryResponse {
  unreadCount: number;
  notifications: OrderNotificationItem[];
}

export interface MarkNotificationReadInput {
  notificationId: string;
}

export interface DismissNotificationInput {
  notificationId: string;
}

