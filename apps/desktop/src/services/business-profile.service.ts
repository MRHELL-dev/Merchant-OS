/**
 * Business Profile IPC Service
 *
 * Provides typed operations for retrieving and updating the merchant store's
 * business identity, contact details, and physical address via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  BusinessProfileDto,
  SaveBusinessProfileInput,
} from "@merchant-os/shared";

/**
 * Retrieves the currently configured business profile for the merchant,
 * or null if onboarding has not yet been completed.
 */
export async function getBusinessProfile(): Promise<BusinessProfileDto | null> {
  return invoke<BusinessProfileDto | null>("get_business_profile");
}

/**
 * Persists and updates the merchant's business name, phone number, and address.
 */
export async function saveBusinessProfile(
  input: SaveBusinessProfileInput
): Promise<BusinessProfileDto> {
  return invoke<BusinessProfileDto>("save_business_profile", { input });
}

export const businessProfileService = {
  getBusinessProfile,
  saveBusinessProfile,
};

