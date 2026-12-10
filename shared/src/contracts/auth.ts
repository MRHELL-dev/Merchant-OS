/**
 * Merchant OS - Authentication, Profile, and Staff Contracts
 */

import type { Role } from "./common.js";


export interface AuthenticatedIdentity {
  userId: string;
  username: string;
  role: Role;
}

export type AuthStateStatus = "FIRST_RUN_ADMIN_SETUP" | "AUTHENTICATED" | "UNAUTHENTICATED";

export interface BusinessProfileDto {
  id: string;
  name: string;
  phone: string;
  address: string;
}

export interface SaveBusinessProfileInput {
  name: string;
  phone: string;
  address: string;
}

export interface AuthStateDto {
  status: AuthStateStatus;
  user: AuthenticatedIdentity | null;
  business?: BusinessProfileDto | null;
}

export interface CreateInitialAdminInput {
  username: string;
  password: string;
  confirmPassword: string;
}

export interface LoginInput {
  username: string;
  password: string;
}


// --- FEATURE 3: STAFF & PERMISSIONS CONTRACTS ---

export interface EmployeeSummaryDto {
  id: string;
  username: string;
  isActive: boolean;
  permissionsCount: number;
  permissions: string[];
  createdAt: string;
}

export interface CreateEmployeeInput {
  username: string;
  password: string;
  confirmPassword: string;
}

export interface SetEmployeeStatusInput {
  employeeId: string;
  isActive: boolean;
}

export interface SetPermissionInput {
  employeeId: string;
  permissionKey: string;
}

