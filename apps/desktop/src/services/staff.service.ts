/**
 * Staff Management & Permissions IPC Service
 *
 * Provides typed operations for employee directory inspection, staff account creation,
 * status activation/suspension, and granular permission assignment via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  EmployeeSummaryDto,
  CreateEmployeeInput,
  SetEmployeeStatusInput,
  SetPermissionInput,
} from "@merchant-os/shared";

/**
 * Retrieves the directory of all merchant employees with their roles and granted permissions.
 */
export async function getEmployees(): Promise<EmployeeSummaryDto[]> {
  return invoke<EmployeeSummaryDto[]>("get_employees");
}

/**
 * Registers a new merchant employee account with credentials.
 */
export async function createEmployee(
  input: CreateEmployeeInput
): Promise<EmployeeSummaryDto> {
  return invoke<EmployeeSummaryDto>("create_employee", { input });
}

/**
 * Updates an employee's active status (enables or suspends account access).
 */
export async function setEmployeeStatus(
  input: SetEmployeeStatusInput
): Promise<EmployeeSummaryDto> {
  return invoke<EmployeeSummaryDto>("set_employee_status", { input });
}

/**
 * Grants a specific operational permission key to an employee.
 */
export async function grantPermission(
  employeeId: string,
  permissionKey: string
): Promise<EmployeeSummaryDto>;
export async function grantPermission(
  input: SetPermissionInput
): Promise<EmployeeSummaryDto>;
export async function grantPermission(
  employeeIdOrInput: string | SetPermissionInput,
  permissionKey?: string
): Promise<EmployeeSummaryDto> {
  const args =
    typeof employeeIdOrInput === "string"
      ? { employeeId: employeeIdOrInput, permissionKey: permissionKey! }
      : {
          employeeId: employeeIdOrInput.employeeId,
          permissionKey: employeeIdOrInput.permissionKey,
        };
  return invoke<EmployeeSummaryDto>("grant_permission", args);
}

/**
 * Revokes a specific operational permission key from an employee.
 */
export async function revokePermission(
  employeeId: string,
  permissionKey: string
): Promise<EmployeeSummaryDto>;
export async function revokePermission(
  input: SetPermissionInput
): Promise<EmployeeSummaryDto>;
export async function revokePermission(
  employeeIdOrInput: string | SetPermissionInput,
  permissionKey?: string
): Promise<EmployeeSummaryDto> {
  const args =
    typeof employeeIdOrInput === "string"
      ? { employeeId: employeeIdOrInput, permissionKey: permissionKey! }
      : {
          employeeId: employeeIdOrInput.employeeId,
          permissionKey: employeeIdOrInput.permissionKey,
        };
  return invoke<EmployeeSummaryDto>("revoke_permission", args);
}

export const staffService = {
  getEmployees,
  createEmployee,
  setEmployeeStatus,
  grantPermission,
  revokePermission,
};

