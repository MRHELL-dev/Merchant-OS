/**
 * Merchant OS Platform Administration Portal - Cloud API Client
 *
 * Centralized API client foundation for communicating with the merchant-os-cloud daemon.
 * Enforces timeout handling, typed request/response boundaries, standard error normalization,
 * HTTP-only cookie credential inclusion, and CSRF defense-in-depth headers.
 *
 * PHASE C2 INTEGRATION POINTS (Documented for subsequent milestone):
 * - POST /api/v1/admin/auth/login
 * - POST /api/v1/admin/auth/totp/login
 * - POST /api/v1/admin/auth/webauthn/login/challenge
 * - POST /api/v1/admin/auth/webauthn/login/verify
 * - POST /api/v1/admin/auth/recovery/verify
 * - POST /api/v1/admin/auth/recovery/complete
 * - GET  /api/v1/admin/auth/session
 * - POST /api/v1/admin/auth/logout
 * - GET  /api/v1/admin/me
 * - GET  /api/v1/admin/dashboard
 * - GET  /api/v1/admin/merchants
 */

export interface ApiClientConfig {
  baseUrl: string;
  timeoutMs: number;
  appEnv: string;
}

/**
 * Safely resolves API configuration across both browser (Vite) and Node.js test runtimes.
 * Never throws on missing environment variables; provides safe defaults.
 */
export function getApiClientConfig(): ApiClientConfig {
  let envBaseUrl: string | undefined;
  let envTimeout: string | undefined;
  let envAppEnv: string | undefined;

  // Browser (Vite import.meta.env)
  if (typeof import.meta !== "undefined" && import.meta.env) {
    envBaseUrl = import.meta.env.VITE_API_BASE_URL;
    envTimeout = import.meta.env.VITE_API_TIMEOUT_MS;
    envAppEnv = import.meta.env.VITE_APP_ENV;
  }

  // Node test runner fallback (process.env)
  if (typeof process !== "undefined" && process.env) {
    envBaseUrl = envBaseUrl || process.env.VITE_API_BASE_URL;
    envTimeout = envTimeout || process.env.VITE_API_TIMEOUT_MS;
    envAppEnv = envAppEnv || process.env.VITE_APP_ENV || process.env.NODE_ENV;
  }

  const baseUrl = (envBaseUrl && envBaseUrl.trim()) || "/api/v1";
  const timeoutMs = envTimeout && !isNaN(Number(envTimeout)) ? Number(envTimeout) : 10000;
  const appEnv = (envAppEnv && envAppEnv.trim()) || "development";

  return {
    baseUrl: baseUrl.replace(/\/+$/, ""), // Trim trailing slash
    timeoutMs,
    appEnv,
  };
}

export type ApiErrorCode =
  | "NETWORK_ERROR"
  | "TIMEOUT_ERROR"
  | "PARSE_ERROR"
  | "UNAUTHORIZED"
  | "FORBIDDEN"
  | "NOT_FOUND"
  | "CONFLICT"
  | "BAD_REQUEST"
  | "SERVER_ERROR"
  | "UNKNOWN_ERROR";

export class ApiClientError extends Error {
  public readonly status: number;
  public readonly code: ApiErrorCode;
  public readonly details?: unknown;

  constructor(status: number, message: string, code: ApiErrorCode, details?: unknown) {
    super(message);
    this.name = "ApiClientError";
    this.status = status;
    this.code = code;
    this.details = details;
    Object.setPrototypeOf(this, ApiClientError.prototype);
  }
}

export interface RequestOptions {
  headers?: Record<string, string>;
  timeoutMs?: number;
  signal?: AbortSignal;
}

/**
 * Maps HTTP status codes to normalized application error codes.
 */
function mapStatusToErrorCode(status: number): ApiErrorCode {
  switch (status) {
    case 400:
      return "BAD_REQUEST";
    case 401:
      return "UNAUTHORIZED";
    case 403:
      return "FORBIDDEN";
    case 404:
      return "NOT_FOUND";
    case 409:
      return "CONFLICT";
    default:
      if (status >= 500) return "SERVER_ERROR";
      return "UNKNOWN_ERROR";
  }
}

/**
 * Centralized HTTP request dispatcher.
 */
export async function apiRequest<T>(
  endpoint: string,
  method: "GET" | "POST" | "PUT" | "DELETE" = "GET",
  body?: unknown,
  options: RequestOptions = {}
): Promise<T> {
  const config = getApiClientConfig();
  const cleanEndpoint = endpoint.startsWith("/") ? endpoint : `/${endpoint}`;
  const fullUrl = `${config.baseUrl}${cleanEndpoint}`;

  const timeoutMs = options.timeoutMs ?? config.timeoutMs;
  const controller = new AbortController();
  const timeoutId = setTimeout(() => controller.abort(), timeoutMs);

  // Link external signal if provided
  if (options.signal) {
    options.signal.addEventListener("abort", () => controller.abort());
  }

  const headers: Record<string, string> = {
    Accept: "application/json",
    // CSRF defense-in-depth header required for administrative endpoints
    "X-Requested-With": "MerchantOS-Admin-Portal",
    ...options.headers,
  };

  let serializedBody: string | undefined;
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
    serializedBody = JSON.stringify(body);
  }

  try {
    const response = await fetch(fullUrl, {
      method,
      headers,
      body: serializedBody,
      signal: controller.signal,
      credentials: "include", // Transport __Host- administrative session cookies
    });

    clearTimeout(timeoutId);

    // Parse response body
    let data: unknown;
    const contentType = response.headers.get("content-type") || "";
    if (contentType.includes("application/json")) {
      try {
        data = await response.json();
      } catch (parseErr) {
        throw new ApiClientError(
          response.status,
          `Failed to parse server response as JSON: ${parseErr instanceof Error ? parseErr.message : String(parseErr)}`,
          "PARSE_ERROR"
        );
      }
    } else {
      data = await response.text();
    }

    if (!response.ok) {
      const errorMessage =
        data && typeof data === "object" && "error" in data && typeof (data as { error: unknown }).error === "string"
          ? (data as { error: string }).error
          : `HTTP ${response.status}: ${response.statusText || "Request failed"}`;

      throw new ApiClientError(
        response.status,
        errorMessage,
        mapStatusToErrorCode(response.status),
        data
      );
    }

    return data as T;
  } catch (err) {
    clearTimeout(timeoutId);

    if (err instanceof ApiClientError) {
      throw err;
    }

    if (err instanceof Error && err.name === "AbortError") {
      throw new ApiClientError(
        0,
        `Request timed out after ${timeoutMs}ms`,
        "TIMEOUT_ERROR"
      );
    }

    throw new ApiClientError(
      0,
      err instanceof Error ? err.message : "Network error occurred",
      "NETWORK_ERROR",
      err
    );
  }
}

/**
 * Standard typed API client instance for future portal operations.
 */
export const apiClient = {
  get: <T>(endpoint: string, options?: RequestOptions) =>
    apiRequest<T>(endpoint, "GET", undefined, options),
  post: <T>(endpoint: string, body?: unknown, options?: RequestOptions) =>
    apiRequest<T>(endpoint, "POST", body, options),
  put: <T>(endpoint: string, body?: unknown, options?: RequestOptions) =>
    apiRequest<T>(endpoint, "PUT", body, options),
  delete: <T>(endpoint: string, options?: RequestOptions) =>
    apiRequest<T>(endpoint, "DELETE", undefined, options),
};

