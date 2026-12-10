/**
 * Customer Orders & Sales Conversion IPC Service
 * 
 * Provides typed operations for retrieving customer orders form data,
 * querying order summaries, fetching detailed order records, creating/updating/cancelling
 * draft orders, preparing conversion quotes, and converting orders into completed sales
 * via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  CustomerOrdersFormData,
  CustomerOrderSummaryItem,
  CustomerOrderDetail,
  CreateCustomerOrderIpcInput,
  UpdateCustomerOrderIpcInput,
  PrepareOrderConversionIpcInput,
  PreparedOrderConversionQuote,
  ConfirmOrderConversionIpcInput,
  SaleReceipt,
} from "@merchant-os/shared";

/**
 * Retrieves reference form data needed for creating and editing customer orders,
 * including customers and available sale products.
 * 
 * Maps to Tauri command: `get_customer_orders_form_data`
 */
export async function getCustomerOrdersFormData(): Promise<CustomerOrdersFormData> {
  return invoke<CustomerOrdersFormData>("get_customer_orders_form_data");
}

/**
 * Retrieves customer orders summaries with optional status filtering.
 * 
 * Accepts either an optional status string (or null/undefined) or an object
 * containing `{ statusFilter?: string | null }`.
 * 
 * Maps to Tauri command: `get_customer_orders_summary`
 */
export async function getCustomerOrdersSummary(
  filterOrStatus?: string | null | { statusFilter?: string | null }
): Promise<CustomerOrderSummaryItem[]> {
  const statusFilter =
    typeof filterOrStatus === "object" && filterOrStatus !== null
      ? (filterOrStatus.statusFilter ?? null)
      : (filterOrStatus ?? null);

  return invoke<CustomerOrderSummaryItem[]>("get_customer_orders_summary", {
    statusFilter,
  });
}

/**
 * Retrieves the complete detail of a specific customer order including line items
 * and current stock levels.
 * 
 * Maps to Tauri command: `get_customer_order_detail`
 */
export async function getCustomerOrderDetail(orderId: string): Promise<CustomerOrderDetail> {
  return invoke<CustomerOrderDetail>("get_customer_order_detail", { orderId });
}

/**
 * Creates a new customer order in DRAFT status with the specified items and notes.
 * 
 * Maps to Tauri command: `create_customer_order`
 */
export async function createCustomerOrder(
  input: CreateCustomerOrderIpcInput
): Promise<CustomerOrderDetail> {
  return invoke<CustomerOrderDetail>("create_customer_order", { input });
}

/**
 * Updates an existing DRAFT customer order's customer, items, or notes.
 * 
 * Maps to Tauri command: `update_customer_order`
 */
export async function updateCustomerOrder(
  input: UpdateCustomerOrderIpcInput
): Promise<CustomerOrderDetail> {
  return invoke<CustomerOrderDetail>("update_customer_order", { input });
}

/**
 * Cancels an existing DRAFT customer order.
 * 
 * Maps to Tauri command: `cancel_customer_order`
 */
export async function cancelCustomerOrder(orderId: string): Promise<void> {
  return invoke<void>("cancel_customer_order", { orderId });
}

/**
 * Prepares and validates an order conversion quote (validates inventory availability,
 * calculates totals, verifies settlement mode, and generates a single-use token).
 * 
 * Maps to Tauri command: `prepare_order_conversion`
 */
export async function prepareOrderConversion(
  input: PrepareOrderConversionIpcInput
): Promise<PreparedOrderConversionQuote> {
  return invoke<PreparedOrderConversionQuote>("prepare_order_conversion", { input });
}

/**
 * Confirms and executes an atomic order conversion into a completed sale,
 * deducting stock, updating order status to CONVERTED, and generating a sale receipt.
 * 
 * Maps to Tauri command: `confirm_order_conversion`
 */
export async function confirmOrderConversion(
  input: ConfirmOrderConversionIpcInput
): Promise<SaleReceipt> {
  return invoke<SaleReceipt>("confirm_order_conversion", { input });
}

export const ordersService = {
  getCustomerOrdersFormData,
  getCustomerOrdersSummary,
  getCustomerOrderDetail,
  createCustomerOrder,
  updateCustomerOrder,
  cancelCustomerOrder,
  prepareOrderConversion,
  confirmOrderConversion,
};

