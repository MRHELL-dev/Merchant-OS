/**
 * WhatsApp Ordering IPC Service
 * 
 * Provides typed operations for retrieving WhatsApp ordering settings,
 * saving configuration, generating sovereign offline order links (wa.me),
 * parsing customer WhatsApp messages against catalog products, and creating
 * draft customer orders from WhatsApp messages.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  WhatsAppConfigDto,
  SaveWhatsAppConfigInput,
  WhatsAppOrderingLinkRequest,
  WhatsAppOrderingLinkResponse,
  ParseWhatsAppMessageInput,
  WhatsAppOrderParseResult,
  CreateOrderFromWhatsAppInput,
  CustomerOrderDetail,
} from "@merchant-os/shared";

/**
 * Retrieves the current WhatsApp ordering configuration.
 * Maps to Tauri command: `whatsapp_get_config`
 */
export async function getWhatsAppConfig(): Promise<WhatsAppConfigDto> {
  return invoke<WhatsAppConfigDto>("whatsapp_get_config");
}

/**
 * Saves the WhatsApp ordering configuration (Admin only).
 * Maps to Tauri command: `whatsapp_save_config`
 */
export async function saveWhatsAppConfig(
  input: SaveWhatsAppConfigInput
): Promise<WhatsAppConfigDto> {
  return invoke<WhatsAppConfigDto>("whatsapp_save_config", { input });
}

/**
 * Generates an offline sovereign WhatsApp ordering link (wa.me).
 * Maps to Tauri command: `whatsapp_generate_ordering_link`
 */
export async function generateWhatsAppOrderingLink(
  req: WhatsAppOrderingLinkRequest
): Promise<WhatsAppOrderingLinkResponse> {
  return invoke<WhatsAppOrderingLinkResponse>("whatsapp_generate_ordering_link", { req });
}

/**
 * Parses raw customer WhatsApp text against the authoritative local product catalog.
 * Maps to Tauri command: `whatsapp_parse_message`
 */
export async function parseWhatsAppMessage(
  input: ParseWhatsAppMessageInput
): Promise<WhatsAppOrderParseResult> {
  return invoke<WhatsAppOrderParseResult>("whatsapp_parse_message", { input });
}

/**
 * Creates a DRAFT customer order from a parsed WhatsApp order intake.
 * Maps to Tauri command: `whatsapp_create_order_from_message`
 */
export async function createOrderFromWhatsApp(
  input: CreateOrderFromWhatsAppInput
): Promise<CustomerOrderDetail> {
  return invoke<CustomerOrderDetail>("whatsapp_create_order_from_message", { input });
}

