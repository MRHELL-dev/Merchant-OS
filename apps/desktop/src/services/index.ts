/**
 * Frontend Service Layer Entry Point
 */

export * as backupService from "./backup.service";
export {
  getBackupStatus,
  toggleAutoBackup,
  createManualBackup,
  triggerAutoBackup,
  validateBackup,
  restoreBackup,
} from "./backup.service";

export * as catalogService from "./catalog.service";
export * as productService from "./catalog.service";
export {
  getCatalogProducts,
  getCatalogProduct,
  createProductBatch,
  updateProductCatalog,
  createProduct,
  listProducts,
  updateProduct,
} from "./catalog.service";

export * as salesService from "./sales.service";
export {
  getSalesFormData,
  resolveBarcodeForSale,
  prepareSale,
  confirmSale,
  createCustomerForSale,
  getSaleDetail,
} from "./sales.service";

export * as purchasesService from "./purchases.service";
export * as purchaseService from "./purchases.service";
export {
  getPurchaseFormData,
  resolveBarcodeForPurchase,
  preparePurchase,
  confirmPurchase,
  createSupplierForPurchase,
  getPurchaseDetail,
} from "./purchases.service";

export * as stockCorrectionsService from "./stock-corrections.service";
export {
  getStockCorrectionsFormData,
  getStockCorrectionsSummary,
  prepareStockCorrection,
  confirmStockCorrection,
} from "./stock-corrections.service";

export * as ordersService from "./orders.service";
export * as orderService from "./orders.service";
export {
  getCustomerOrdersFormData,
  getCustomerOrdersSummary,
  getCustomerOrderDetail,
  createCustomerOrder,
  updateCustomerOrder,
  cancelCustomerOrder,
  prepareOrderConversion,
  confirmOrderConversion,
} from "./orders.service";

export * as creditsService from "./credits.service";
export * as creditService from "./credits.service";
export {
  getCustomerCreditsSummary,
  getCustomerLedgerHistory,
  prepareCustomerPayment,
  confirmCustomerPayment,
} from "./credits.service";

export * as supplierPaymentsService from "./supplier-payments.service";
export * as supplierPaymentService from "./supplier-payments.service";
export {
  getSuppliersSummary,
  getSupplierLedgerHistory,
  prepareSupplierPayment,
  confirmSupplierPayment,
} from "./supplier-payments.service";

export * as expensesService from "./expenses.service";
export * as expenseService from "./expenses.service";
export {
  getExpensesSummary,
  prepareExpense,
  confirmExpense,
} from "./expenses.service";

export * as returnsService from "./returns.service";
export * as returnService from "./returns.service";
export {
  getReturnsFormData,
  getReturnsSummary,
  getReturnDetail,
  prepareCustomerReturn,
  confirmCustomerReturn,
  prepareSupplierReturn,
  confirmSupplierReturn,
} from "./returns.service";

export * as unifiedHistoryService from "./unified-history.service";
export {
  getUnifiedTransactions,
} from "./unified-history.service";

export * as authService from "./auth.service";
export {
  getAuthState,
  getCurrentUserPermissions,
  createInitialAdmin,
  login,
  logout,
} from "./auth.service";

export * as staffService from "./staff.service";
export {
  getEmployees,
  createEmployee,
  setEmployeeStatus,
  grantPermission,
  revokePermission,
} from "./staff.service";

export * as businessProfileService from "./business-profile.service";
export {
  getBusinessProfile,
  saveBusinessProfile,
} from "./business-profile.service";

export * as dashboardService from "./dashboard.service";
export {
  getDashboardSummary,
} from "./dashboard.service";

export * as systemService from "./system.service";
export {
  getSystemStatus,
} from "./system.service";

export * as reportsService from "./reports.service";
export {
  getDailyReport,
} from "./reports.service";

export * as aiService from "./ai.service";
export {
  queryAi,
} from "./ai.service";

export * as deviceIdentityService from "./device-identity.service";
export {
  registerDevice,
  getDevice,
  listDevices,
  updateDeviceStatus,
} from "./device-identity.service";

export * as devicePairingService from "./device-pairing.service";
export {
  createPairingRequest,
  getPairingRequest,
  approvePairingRequest,
  consumePairingRequest,
  revokePairingRequest,
  revokeDevice,
  checkDeviceEntitlement,
  listMerchantDevices,
} from "./device-pairing.service";

export * as subscriptionService from "./subscription.service";
export {
  getSubscriptionOverview,
  listSubscriptionPlans,
  createSubscription,
  activateSubscription,
  startSubscriptionTrial,
  cancelSubscription,
  evaluateSubscriptionAccess,
  checkSubscriptionEntitlement,
} from "./subscription.service";

export * as licenseService from "./license.service";
export {
  getLicenseOverview,
  importLicense,
  activateLicenseDevice,
  revokeLicense,
  revokeLicenseGrant,
  evaluateLicenseAccess,
} from "./license.service";

export * as syncService from "./sync.service";
export {
  getSyncWorkerStatus,
  getDeviceSyncStatuses,
  listSyncConflicts,
  tickSyncWorkerNow,
  retryFailedSyncEvents,
  setSyncWorkerOnline,
  resolveSyncConflict,
  getMerchantSyncObservability,
  startSyncWorker,
  stopSyncWorker,
  getSyncStatus,
} from "./sync.service";

export * as controlCenterService from "./control-center.service";
export {
  login as loginPlatformAdmin,
  logout as logoutPlatformAdmin,
  getDashboard as getControlCenterDashboard,
  listMerchants,
  getMerchantDetail,
  updateMerchantStatus,
  listAuditLogs,
} from "./control-center.service";

export * as whatsappService from "./whatsapp.service";
export {
  getWhatsAppConfig,
  saveWhatsAppConfig,
  generateWhatsAppOrderingLink,
  parseWhatsAppMessage,
  createOrderFromWhatsApp,
} from "./whatsapp.service";

export * as notificationService from "./notification.service";
export {
  getNotifications,
  markNotificationAsRead,
  markAllNotificationsAsRead,
  dismissNotification,
} from "./notification.service";















