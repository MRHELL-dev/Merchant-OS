/**
 * AI Intelligence & Natural Language Query IPC Service
 *
 * Provides typed operations for natural language business queries, voice transcription
 * interpretation, and structured intent resolution via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type { AIQueryInput, AIResponseDto } from "@merchant-os/shared";

/**
 * Executes a natural language query against the offline-first deterministic AI interpreter.
 */
export async function queryAi(input: AIQueryInput): Promise<AIResponseDto> {
  return invoke<AIResponseDto>("query_ai", { input });
}

export const aiService = {
  queryAi,
};

