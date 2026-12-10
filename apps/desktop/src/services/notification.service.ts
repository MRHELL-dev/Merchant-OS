/**
 * In-App Order Notification IPC Service
 * 
 * Provides typed operations for retrieving persistent in-app notifications,
 * unread badges, marking notifications as read, and dismissing notifications.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  NotificationSummaryResponse,
  MarkNotificationReadInput,
  DismissNotificationInput,
} from "@merchant-os/shared";

/**
 * Retrieves unread count and active notifications.
 * Maps to Tauri command: `get_notifications`
 */
export async function getNotifications(limit?: number): Promise<NotificationSummaryResponse> {
  return invoke<NotificationSummaryResponse>("get_notifications", { limit });
}

/**
 * Marks a notification as read.
 * Maps to Tauri command: `mark_notification_as_read`
 */
export async function markNotificationAsRead(input: MarkNotificationReadInput): Promise<boolean> {
  return invoke<boolean>("mark_notification_as_read", { input });
}

/**
 * Marks all notifications as read.
 * Maps to Tauri command: `mark_all_notifications_as_read`
 */
export async function markAllNotificationsAsRead(): Promise<number> {
  return invoke<number>("mark_all_notifications_as_read");
}

/**
 * Dismisses a notification without altering the underlying order.
 * Maps to Tauri command: `dismiss_notification`
 */
export async function dismissNotification(input: DismissNotificationInput): Promise<boolean> {
  return invoke<boolean>("dismiss_notification", { input });
}

