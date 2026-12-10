/**
 * Merchant OS 2.0 - Authentication & Session Foundation (OTP Challenges, Sessions)
 */

// --- MERCHANT OS 2.0 — BUILD 02: AUTHENTICATION & SESSION FOUNDATION CONTRACTS ---

export type OtpChallengeStatus = "PENDING" | "VERIFIED" | "EXPIRED" | "EXHAUSTED" | "INVALIDATED";
export type AuthSessionStatus = "ACTIVE" | "EXPIRED" | "REVOKED";

export interface OtpRequestInput {
  mobileNumber: string;
  deviceId?: string;
}

export interface OtpRequestResultDto {
  challengeId: string;
  mobileNumber: string;
  expiresAt: string;
  cooldownSeconds: number;
  testOtp?: string;
}

export interface VerifyOtpInput {
  mobileNumber: string;
  otp: string;
  deviceId: string;
}

export interface AuthSessionDto {
  id: string;
  merchantAccountId: string;
  deviceId: string;
  businessUserId: string | null;
  userId: string | null;
  status: AuthSessionStatus;
  createdAt: string;
  expiresAt: string;
  lastActivityAt: string;
}

export interface AuthenticatedIdentityContextDto {
  sessionId: string;
  sessionToken: string;
  merchantAccountId: string;
  deviceId: string;
  businessId: string | null;
  businessUserId: string | null;
  userId: string | null;
  role: "OWNER" | "EMPLOYEE" | null;
  status: AuthSessionStatus;
  expiresAt: string;
  permissions: string[];
}

export interface ValidateSessionInput {
  sessionToken: string;
}

export interface RevokeSessionInput {
  sessionId: string;
}

