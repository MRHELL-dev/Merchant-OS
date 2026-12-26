import { useEffect, useState, useCallback, useMemo, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { exportBackupExternally, pickBackupExternally } from "./utils/backup-portability";
import AiAssistantWorkspace from "./workspaces/AiAssistantWorkspace";
import ControlCenterWorkspace from "./workspaces/ControlCenterWorkspace";
import SyncDashboard from "./workspaces/SyncDashboard";
import { WhatsAppOrderingModal } from "./components/WhatsAppOrderingModal";
import { NotificationCenterModal } from "./components/NotificationCenterModal";
import { StockAdjustmentsAuditLog } from "./components/StockAdjustmentsAuditLog";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { addProductToPosCart, filterProductsForPosLocal } from "./utils/pos-search";
import { addProductToPurchaseCart } from "./utils/purchase-search";
import {
  formatCatalogStockValue,
  formatPosCardStockLabel,
  formatPosSellingPriceLabel,
  formatProductOptionSuffix,
  formatProductUnitCell,
  formatStockAdjustmentOptionLabel,
  formatStockBadgeInStock,
  formatStockDeltaWithUnit,
  formatStockQuantity,
  formatStockWithUnit,
  formatUnitPriceLabel,
  formatUrgentStockValue,
  getPosCartUnitSuffix,
  shouldAppendUnitToStock,
} from "./utils/stock-display";
import {
  formatCurrencyInr,
  parseExpensePaise,
  formatLineTotalInr,
  formatRupeesInr,
  formatSignedCurrencyInr,
} from "./utils/currency-display";
import { formatDatabaseStatusDisplay } from "./utils/header-status";
import { formatDashboardSubRupeeAmount } from "./utils/dashboard-display";
import { formatCountLabel } from "./utils/text-display";
import {
  compareHistoryTimestampsDesc,
  formatDeviceDate,
  formatHistoryDate,
  formatHistoryDateTime,
  formatHistoryTime,
  formatSubscriptionTimestamp,
  matchesHistoryDateFilter,
  parseTransactionTimestamp,
  resolveHistoryTimestamp,
  shiftLocalDateKey,
  toLocalDateKey,
} from "./utils/timestamps";
import { backupService, catalogService, salesService, purchasesService, stockCorrectionsService, ordersService, creditsService, supplierPaymentsService, expensesService, returnsService, unifiedHistoryService, authService, staffService, businessProfileService, dashboardService, systemService, reportsService, devicePairingService, subscriptionService, licenseService, notificationService } from "./services";
import { ReportsAnalyticsWorkspace, type ReportPresetKey } from "./components/ReportsAnalyticsWorkspace";
import {
  SystemStatus,
  SYSTEM_DEFAULTS,
  AuthenticatedIdentity,
  CreateInitialAdminInput,
  LoginInput,
  BusinessProfileDto,
  SaveBusinessProfileInput,
  SupplierSummary,
  ProductForPurchase,
  CreateSupplierForPurchaseInput,
  PreparePurchaseIpcInput,
  PreparedPurchaseQuote,
  PurchaseReceipt,
  PaymentMethod,
  CustomerSummary,
  ProductForSale,
  CreateCustomerForSaleInput,
  PrepareSaleIpcInput,
  PreparedSaleQuote,
  SaleReceipt,
  CustomerCreditItem,
  CustomerLedgerItem,
  PreparedCustomerPaymentQuote,
  CustomerPaymentReceipt,
  CustomerOrderItemInput,
  CustomerOrderItemDetail,
  CustomerOrderDetail,
  CustomerOrderSummaryItem,
  CustomerOrdersFormData,
  PreparedOrderConversionQuote,
  ReturnType,
  PrepareCustomerReturnIpcInput,
  PreparedCustomerReturnQuote,
  CustomerReturnReceipt,
  PrepareSupplierReturnIpcInput,
  PreparedSupplierReturnQuote,
  SupplierReturnReceipt,
  ReturnSummaryItem,
  ReturnDetail,
  ReturnsFormData,
  ProductForCorrection,
  PrepareStockCorrectionIpcInput,
  PreparedStockCorrectionQuote,
  ConfirmStockCorrectionIpcInput,
  StockCorrectionReceipt,
  StockCorrectionHistoryItem,
  CorrectionReason,
  BackupMetadata,
  BackupSettings,
  BackupValidationResult,
  DashboardSummaryDto,
  ProductCatalogItemDto,
  CreateProductDraftInput,
  CreateProductsBatchInput,
  UpdateProductCatalogInput,
  EmployeeSummaryDto,
  CreateEmployeeInput,
  SetEmployeeStatusInput,
  SupplierItem,
  SuppliersSummary,
  SupplierLedgerItem,
  PreparedSupplierPaymentQuote,
  SupplierPaymentReceipt,
  ExpenseCategory,
  ExpenseItem,
  ExpensesSummary,
  PreparedExpenseQuote,
  ExpenseReceipt,
  UnifiedTransactionItem,
  UnifiedHistorySummary,
  SaleDetail,
  PurchaseDetail,
  DailyReportDto,
  ReportExpenseDetailsResponseDto,
  ReportsAnalyticsDto,
  DeviceWithEntitlementDto,
  PairingRequestCreatedDto,
  DeviceType,
  SubscriptionOverviewDto,
  SubscriptionPlanDto,
  LicenseOverviewDto,
  OrderNotificationItem,
} from "@merchant-os/shared";


interface LocalPurchaseItem {
  id: string; // client temporary row key
  productId: string;
  productName: string;
  productType: "PACKAGED" | "LOOSE";
  unit: string;
  quantityDisplay: string; // e.g. "5" or "2.500"
  quantityMillie: number; // millie-units (scale 1000)
  unitCostRupees: string; // e.g. "175.00"
  unitCostCents: number; // paise/cents
}

interface LocalSaleItem {
  id: string;
  productId: string;
  productName: string;
  productType: "PACKAGED" | "LOOSE";
  unit: string;
  quantityDisplay: string;
  quantityMillie: number;
  sellingPriceCents: number; // Authoritative DB price (cents)
  availableStockMillie: number;
}

interface LocalReturnItem {
  id: string; // client temporary row key
  productId: string;
  productName: string;
  productType: "PACKAGED" | "LOOSE";
  unit: string;
  quantityDisplay: string;
  quantityMillie: number;
  unitPriceCents: number; // selling price for customer returns, cost price for supplier returns
  availableStockMillie: number;
}

const ACTIVITY_MONTH_NAMES = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

export function formatActivityTimestamp(raw: string | undefined | null, now: Date = new Date()): string {
  const parsed = parseTransactionTimestamp(raw);
  if (!parsed) {
    return "";
  }
  if (parsed.kind === "date-only") {
    const day = parsed.date.getDate();
    const month = ACTIVITY_MONTH_NAMES[parsed.date.getMonth()];
    return `${day} ${month}`;
  }
  const d = parsed.date;

  // Format 12-hour time: "09:05 AM", "11:42 PM", "04:30 PM"
  let hours = d.getHours();
  const minutes = d.getMinutes();
  const ampm = hours >= 12 ? "PM" : "AM";
  hours = hours % 12;
  hours = hours ? hours : 12;
  const strHours = hours < 10 ? "0" + hours : "" + hours;
  const strMinutes = minutes < 10 ? "0" + minutes : "" + minutes;
  const timeStr = `${strHours}:${strMinutes} ${ampm}`;

  // Check if activity occurred today in user's local date/time
  const isToday =
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate();

  if (isToday) {
    return timeStr;
  }

  const day = d.getDate();
  const month = ACTIVITY_MONTH_NAMES[d.getMonth()];
  return `${day} ${month} • ${timeStr}`;
}

export interface CanonicalPermissionInfo {
  key: string;
  name: string;
  description: string;
  category: "Core Operations" | "Inventory & Pricing" | "Customer & Khata" | "Telemetry & Analytics" | "Administration";
}

export const CANONICAL_PERMISSIONS: CanonicalPermissionInfo[] = [
  {
    key: "SALES",
    name: "Sales / POS Billing",
    description: "Operate POS cash register, scan barcodes, apply discounts, and generate sales invoices.",
    category: "Core Operations",
  },
  {
    key: "PURCHASES",
    name: "Purchases & Invoicing",
    description: "Record supplier purchase invoices, receive incoming inventory, and track supplier payables.",
    category: "Core Operations",
  },
  {
    key: "RETURNS",
    name: "Returns & Restocking",
    description: "Process customer sales returns and vendor purchase returns with automatic stock and ledger reversal.",
    category: "Core Operations",
  },
  {
    key: "CUSTOMER_ORDERS",
    name: "Customer Orders",
    description: "Book advance customer orders, manage order statuses, and convert fulfilled orders to sales.",
    category: "Core Operations",
  },
  {
    key: "INVENTORY",
    name: "Product Catalog & Stock",
    description: "View and search product inventory, manage catalog details, barcodes, and minimum stock alerts.",
    category: "Inventory & Pricing",
  },
  {
    key: "PRICES",
    name: "Price Management",
    description: "Modify product cost prices and retail selling prices across the catalog.",
    category: "Inventory & Pricing",
  },
  {
    key: "CORRECTION",
    name: "Stock Adjustments",
    description: "Execute manual inventory reconciliation for damaged, lost, or expired stock with audit reason logging.",
    category: "Inventory & Pricing",
  },
  {
    key: "CUSTOMERS",
    name: "Customer Directory",
    description: "Create and maintain customer profiles, contact numbers, and sovereign addresses.",
    category: "Customer & Khata",
  },
  {
    key: "CUSTOMER_CREDITS",
    name: "Customer Credits (Khata)",
    description: "Manage credit ledger balances (udhar), record partial customer repayments, and view statement histories.",
    category: "Customer & Khata",
  },
  {
    key: "SUPPLIERS",
    name: "Supplier Directory",
    description: "Maintain vendor details, trade terms, and outstanding payables balances.",
    category: "Customer & Khata",
  },
  {
    key: "DASHBOARD",
    name: "Executive Dashboard",
    description: "Access today's revenue totals, cash vs credit ratios, real-time inventory warnings, and AI recommendations.",
    category: "Telemetry & Analytics",
  },
  {
    key: "EXPENSES",
    name: "Operating Expenses",
    description: "Log daily shop overheads, utilities, salaries, and operational expenditure categories.",
    category: "Telemetry & Analytics",
  },
  {
    key: "TRANSACTION_HISTORY",
    name: "Transaction History",
    description: "Inspect historical sales bills, purchase invoices, payment receipts, and chronological ledgers.",
    category: "Telemetry & Analytics",
  },
  {
    key: "REPORTS",
    name: "Reports & Financials",
    description: "Generate end-of-day reports, tax summaries, P&L statements, and inventory valuation sheets.",
    category: "Telemetry & Analytics",
  },
  {
    key: "EMPLOYEES",
    name: "Staff Management",
    description: "Create employee accounts, manage activation statuses, and track staff administrative actions.",
    category: "Administration",
  },
  {
    key: "PERMISSIONS",
    name: "Access Control & Permissions",
    description: "Configure granular feature permissions and access rights for employee credentials.",
    category: "Administration",
  },
  {
    key: "BUSINESS_PROFILE",
    name: "Business Profile Settings",
    description: "Update sovereign merchant store name, trade license numbers, phone, and store address headers.",
    category: "Administration",
  },
  {
    key: "BACKUP_RESTORE",
    name: "Backups & System Sync",
    description: "Create encrypted local SQLite snapshots, verify archive integrity, and execute database restores.",
    category: "Administration",
  },
];

export default function App() {
  // Surface View: Merchant OS Shop vs Platform Control Center vs Cloud Sync Dashboard
  const [surfaceView, setSurfaceView] = useState<"shop" | "control_center" | "sync_dashboard">("shop");

  // --- Workspace Tab State ---
  const [activeTab, setActiveTab] = useState<
    | "dashboard"
    | "products"
    | "pos"
    | "purchases"
    | "suppliers"
    | "expenses"
    | "transactions"
    | "credits"
    | "orders"
    | "returns"
    | "corrections"
    | "backups"
    | "reports"
    | "employees"
    | "permissions"
    | "devices"
    | "subscription"
    | "ai"
  >("dashboard");

  // --- BUILD 03: DEVICE AUTHORIZATION & ENTITLEMENTS STATE ---
  const [devicesList, setDevicesList] = useState<DeviceWithEntitlementDto[]>([]);
  const [loadingDevices, setLoadingDevices] = useState(false);
  const [devicesError, setDevicesError] = useState<string | null>(null);
  const [showPairDeviceModal, setShowPairDeviceModal] = useState(false);
  const [pairDeviceName, setPairDeviceName] = useState("");
  const [pairDeviceType, setPairDeviceType] = useState<DeviceType>("DESKTOP");
  const [activePairingResult, setActivePairingResult] = useState<PairingRequestCreatedDto | null>(null);
  const [isCreatingPairing, setIsCreatingPairing] = useState(false);
  const [pairingActionMsg, setPairingActionMsg] = useState<string | null>(null);
  const [approvingPairingId, setApprovingPairingId] = useState<string | null>(null);

  // --- BUILD 04: SUBSCRIPTION & ENTITLEMENTS STATE ---
  const [subscriptionOverview, setSubscriptionOverview] = useState<SubscriptionOverviewDto | null>(null);
  const [subscriptionPlansList, setSubscriptionPlansList] = useState<SubscriptionPlanDto[]>([]);
  const [loadingSubscription, setLoadingSubscription] = useState(false);
  const [subscriptionError, setSubscriptionError] = useState<string | null>(null);

  // --- BUILD 05: LICENSE KEY & OFFLINE ACTIVATION STATE ---
  const [licenseOverview, setLicenseOverview] = useState<LicenseOverviewDto | null>(null);
  const [loadingLicense, setLoadingLicense] = useState(false);
  const [licenseError, setLicenseError] = useState<string | null>(null);
  const [showImportLicenseModal, setShowImportLicenseModal] = useState(false);
  const [licenseInputText, setLicenseInputText] = useState("");
  const [isImportingLicense, setIsImportingLicense] = useState(false);


  // --- BUILD 17 (Package A): DASHBOARD STATE ---
  const [dashboardSummary, setDashboardSummary] = useState<DashboardSummaryDto | null>(null);
  const [loadingDashboard, setLoadingDashboard] = useState(false);
  const [dashboardError, setDashboardError] = useState<string | null>(null);

  // --- PACKAGE A - FEATURE 2: PRODUCT CATALOG STATE ---
  const [catalogProducts, setCatalogProducts] = useState<ProductCatalogItemDto[]>([]);
  const [loadingCatalog, setLoadingCatalog] = useState(false);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [catalogSearch, setCatalogSearch] = useState("");
  const [catalogTypeFilter, setCatalogTypeFilter] = useState<"ALL" | "PACKAGED" | "LOOSE">("ALL");
  const [catalogStockFilter, setCatalogStockFilter] = useState<"ALL" | "LOW_STOCK">("ALL");

  // Multi-Row Draft Batch State
  const [showAddProductsModal, setShowAddProductsModal] = useState(false);
  const createEmptyDraftRow = () => ({
    id: "draft_" + Math.random().toString(36).substring(2, 9),
    name: "",
    productType: "PACKAGED" as "PACKAGED" | "LOOSE",
    unit: "pcs",
    barcode: "",
    costPriceRupees: "0.00",
    sellingPriceRupees: "0.00",
    initialStock: "0",
    minStockLevel: "0",
  });
  const [draftRows, setDraftRows] = useState<Array<{
    id: string;
    name: string;
    productType: "PACKAGED" | "LOOSE";
    unit: string;
    barcode: string;
    costPriceRupees: string;
    sellingPriceRupees: string;
    initialStock: string;
    minStockLevel: string;
  }>>([createEmptyDraftRow()]);
  const [submittingBatch, setSubmittingBatch] = useState(false);

  // Product Details & Edit State
  const [selectedProduct, setSelectedProduct] = useState<ProductCatalogItemDto | null>(null);
  const [isEditingProduct, setIsEditingProduct] = useState(false);
  const [editForm, setEditForm] = useState({
    name: "",
    unit: "",
    barcode: "",
    costPriceRupees: "",
    sellingPriceRupees: "",
    minStockLevel: "",
  });
  const [savingProductEdit, setSavingProductEdit] = useState(false);

  // --- PACKAGE A - FEATURE 3: STAFF & PERMISSIONS STATE ---
  const [currentUserPermissions, setCurrentUserPermissions] = useState<string[]>([]);
  const [employeesList, setEmployeesList] = useState<EmployeeSummaryDto[]>([]);
  const [loadingEmployees, setLoadingEmployees] = useState(false);
  const [selectedEmployeeId, setSelectedEmployeeId] = useState<string | null>(null);

  // Add Employee Modal State
  const [showAddEmployeeModal, setShowAddEmployeeModal] = useState(false);
  const [newEmployeeUsername, setNewEmployeeUsername] = useState("");
  const [newEmployeePassword, setNewEmployeePassword] = useState("");
  const [newEmployeeConfirmPassword, setNewEmployeeConfirmPassword] = useState("");
  const [addEmployeeError, setAddEmployeeError] = useState<string | null>(null);
  const [addEmployeeLoading, setAddEmployeeLoading] = useState(false);

  // Deactivate confirmation modal
  const [deactivatingEmployee, setDeactivatingEmployee] = useState<EmployeeSummaryDto | null>(null);
  const [deactivateLoading, setDeactivateLoading] = useState(false);
  const [permissionActionLoading, setPermissionActionLoading] = useState<string | null>(null);


  // --- System & Telemetry State ---
  const [systemStatus, setSystemStatus] = useState<SystemStatus>({
    status: SYSTEM_DEFAULTS.status,
    database: SYSTEM_DEFAULTS.databaseConnected,
    sqliteVersion: "Bundled",
    internet: SYSTEM_DEFAULTS.internet,
    timestamp: new Date().toISOString(),
  });
  const [isTauri, setIsTauri] = useState(true);

  // --- BUILD 15: Authentication & Onboarding State ---
  const [authState, setAuthState] = useState<"INITIALIZING" | "ERROR" | "FIRST_RUN_ADMIN_SETUP" | "AUTHENTICATED" | "UNAUTHENTICATED">("INITIALIZING");
  const [authInitError, setAuthInitError] = useState<string | null>(null);
  const [currentUser, setCurrentUser] = useState<AuthenticatedIdentity | null>(null);

  // First-Run Admin Setup State
  const [adminUsername, setAdminUsername] = useState("");
  const [adminPassword, setAdminPassword] = useState("");
  const [adminConfirmPassword, setAdminConfirmPassword] = useState("");
  const [creatingAdmin, setCreatingAdmin] = useState(false);
  const [adminSetupError, setAdminSetupError] = useState<string | null>(null);

  // Login State
  const [loginUsername, setLoginUsername] = useState("");
  const [loginPassword, setLoginPassword] = useState("");
  const [loggingIn, setLoggingIn] = useState(false);
  const [loginError, setLoginError] = useState<string | null>(null);

  // Mobile OTP Authentication State (Password is default for offline-first terminal startup)
  const [loginMode, setLoginMode] = useState<"otp" | "password">("password");
  const [otpStep, setOtpStep] = useState<"mobile" | "code">("mobile");
  const [mobileInput, setMobileInput] = useState("");
  const [otpCodeInput, setOtpCodeInput] = useState("");
  const [otpLoading, setOtpLoading] = useState(false);
  const [otpError, setOtpError] = useState<string | null>(null);
  const [otpSuccessMsg, setOtpSuccessMsg] = useState<string | null>(null);
  const [otpCooldown, setOtpCooldown] = useState(0);

  // --- BUILD 16: Business Profile State ---
  const [businessProfile, setBusinessProfile] = useState<BusinessProfileDto | null>(null);
  const [showBusinessOnboarding, setShowBusinessOnboarding] = useState(false);
  const [showEditProfileModal, setShowEditProfileModal] = useState(false);

  // --- TASK 2: Mandatory Subscription Onboarding Gate State ---
  const [subscriptionGateStatus, setSubscriptionGateStatus] = useState<"CHECKING" | "UNLOCKED" | "SELECTION_REQUIRED" | "EXPIRED" | "ERROR">("CHECKING");
  const [isActivatingOnboardingSub, setIsActivatingOnboardingSub] = useState(false);
  const [onboardingSubError, setOnboardingSubError] = useState<string | null>(null);

  // Business Profile Form Inputs
  const [bizName, setBizName] = useState("");
  const [bizPhone, setBizPhone] = useState("");
  const [bizAddress, setBizAddress] = useState("");
  const [savingBizProfile, setSavingBizProfile] = useState(false);
  const [bizProfileError, setBizProfileError] = useState<string | null>(null);

  // --- Notifications / Feedback ---
  const [feedback, setFeedback] = useState<{ message: string; type: "error" | "success" | "info" } | null>(null);
  const showNotification = (message: string, type: "error" | "success" | "info" = "info") => {
    setFeedback({ message, type });
    setTimeout(() => {
      setFeedback(null);
    }, 4500);
  };

  // --- In-App Order Notifications (TASK 4) ---
  const [orderNotifications, setOrderNotifications] = useState<OrderNotificationItem[]>([]);
  const [unreadNotificationsCount, setUnreadNotificationsCount] = useState<number>(0);
  const [isNotificationCenterOpen, setIsNotificationCenterOpen] = useState<boolean>(false);

  const loadNotifications = useCallback(async () => {
    try {
      if (isTauri) {
        const res = await notificationService.getNotifications(50);
        setOrderNotifications(res.notifications);
        setUnreadNotificationsCount(res.unreadCount);
      }
    } catch (err) {
      console.error("[Notifications] Failed to load order notifications:", err);
    }
  }, [isTauri]);

  // ==============================================================================================
  // BUILD 07: SALES / POS STATE
  // ==============================================================================================
  const [posCustomers, setPosCustomers] = useState<CustomerSummary[]>([]);
  const [posProducts, setPosProducts] = useState<ProductForSale[]>([]);
  const [posLoading, setPosLoading] = useState(false);

  // Active POS Cart
  const [posBarcode, setPosBarcode] = useState("");
  const [posSearchResults, setPosSearchResults] = useState<ProductForSale[]>([]);
  const [posSearching, setPosSearching] = useState(false);
  const [posSearchError, setPosSearchError] = useState<string | null>(null);
  const posSearchSeqRef = useRef(0);
  const [posCart, setPosCart] = useState<LocalSaleItem[]>([]);
  const [posSettlementMode, setPosSettlementMode] = useState<"PAID" | "CREDIT">("PAID");
  const [posPaymentMethod, setPosPaymentMethod] = useState<PaymentMethod>("CASH");
  const [posSelectedCustomerId, setPosSelectedCustomerId] = useState<string>("");

  // Customer Modal
  const [showAddCustomerModal, setShowAddCustomerModal] = useState(false);
  const [newCustomerName, setNewCustomerName] = useState("");
  const [newCustomerPhone, setNewCustomerPhone] = useState("");
  const [addingCustomer, setAddingCustomer] = useState(false);

  // Quote & Receipt Modals
  const [preparedSaleQuote, setPreparedSaleQuote] = useState<PreparedSaleQuote | null>(null);
  const [preparingSale, setPreparingSale] = useState(false);
  const [confirmingSale, setConfirmingSale] = useState(false);
  const [completedSaleReceipt, setCompletedSaleReceipt] = useState<SaleReceipt | null>(null);

  // ==============================================================================================
  // BUILD 06: PURCHASES STATE
  // ==============================================================================================
  const [suppliers, setSuppliers] = useState<SupplierSummary[]>([]);
  const [purchaseProducts, setPurchaseProducts] = useState<ProductForPurchase[]>([]);
  const [loadingPurchases, setLoadingPurchases] = useState(false);

  // Active Purchase Form
  const [selectedSupplierId, setSelectedSupplierId] = useState<string>("");
  const [purchaseBarcode, setPurchaseBarcode] = useState("");
  const [purchaseSearchResults, setPurchaseSearchResults] = useState<ProductForPurchase[]>([]);
  const [purchaseSearching, setPurchaseSearching] = useState(false);
  const [purchaseSearchError, setPurchaseSearchError] = useState<string | null>(null);
  const purchaseSearchSeqRef = useRef(0);
  const [purchaseItems, setPurchaseItems] = useState<LocalPurchaseItem[]>([]);
  const [paidAmountRupees, setPaidAmountRupees] = useState("0");
  const [purchasePaymentMethod, setPurchasePaymentMethod] = useState<PaymentMethod>("CASH");

  // Supplier Modal
  const [showAddSupplierModal, setShowAddSupplierModal] = useState(false);
  const [newSupplierName, setNewSupplierName] = useState("");
  const [newSupplierPhone, setNewSupplierPhone] = useState("");
  const [addingSupplier, setAddingSupplier] = useState(false);

  // Purchase Quote & Receipt Modals
  const [preparedPurchaseQuote, setPreparedPurchaseQuote] = useState<PreparedPurchaseQuote | null>(null);
  const [preparingPurchase, setPreparingPurchase] = useState(false);
  const [confirmingPurchase, setConfirmingPurchase] = useState(false);
  const [completedPurchaseReceipt, setCompletedPurchaseReceipt] = useState<PurchaseReceipt | null>(null);

  // ==============================================================================================
  // BUILD 08: CUSTOMER CREDITS & PAYMENTS (KHATA) STATE
  // ==============================================================================================
  const [creditCustomers, setCreditCustomers] = useState<CustomerCreditItem[]>([]);
  const [totalOutstandingCents, setTotalOutstandingCents] = useState<number>(0);
  const [loadingCredits, setLoadingCredits] = useState(false);
  const [creditSearchQuery, setCreditSearchQuery] = useState("");
  const [selectedCreditCustomer, setSelectedCreditCustomer] = useState<CustomerCreditItem | null>(null);
  const [customerLedgerHistory, setCustomerLedgerHistory] = useState<CustomerLedgerItem[]>([]);
  const [loadingLedger, setLoadingLedger] = useState(false);

  // Payment Form & Confirmation State
  const [showRecordPaymentModal, setShowRecordPaymentModal] = useState(false);
  const [paymentAmountRupees, setPaymentAmountRupees] = useState("");
  const [paymentMethod, setPaymentMethod] = useState<PaymentMethod>("CASH");
  const [paymentNotes, setPaymentNotes] = useState("");

  const [preparedCustomerPaymentQuote, setPreparedCustomerPaymentQuote] = useState<PreparedCustomerPaymentQuote | null>(null);
  const [preparingPayment, setPreparingPayment] = useState(false);
  const [confirmingPayment, setConfirmingPayment] = useState(false);
  const [completedCustomerPaymentReceipt, setCompletedCustomerPaymentReceipt] = useState<CustomerPaymentReceipt | null>(null);

  // ==============================================================================================
  // PACKAGE B / FEATURE 1: SUPPLIER PAYMENTS & DIRECTORY STATE
  // ==============================================================================================
  const [suppliersSummary, setSuppliersSummary] = useState<SuppliersSummary | null>(null);
  const [loadingSuppliers, setLoadingSuppliers] = useState(false);
  const [supplierSearchQuery, setSupplierSearchQuery] = useState("");
  const [selectedSupplier, setSelectedSupplier] = useState<SupplierItem | null>(null);
  const [supplierLedgerHistory, setSupplierLedgerHistory] = useState<SupplierLedgerItem[]>([]);
  const [loadingSupplierLedger, setLoadingSupplierLedger] = useState(false);

  // Supplier Payment Form & Confirmation State
  const [showRecordSupplierPaymentModal, setShowRecordSupplierPaymentModal] = useState(false);
  const [supplierPaymentAmountRupees, setSupplierPaymentAmountRupees] = useState("");
  const [supplierPaymentType, setSupplierPaymentType] = useState<"FULL" | "PARTIAL">("FULL");
  const [supplierPaymentMethod, setSupplierPaymentMethod] = useState<PaymentMethod>("CASH");
  const [supplierPaymentNotes, setSupplierPaymentNotes] = useState("");

  const [preparedSupplierPaymentQuote, setPreparedSupplierPaymentQuote] = useState<PreparedSupplierPaymentQuote | null>(null);
  const [preparingSupplierPayment, setPreparingSupplierPayment] = useState(false);
  const [confirmingSupplierPayment, setConfirmingSupplierPayment] = useState(false);
  const [completedSupplierPaymentReceipt, setCompletedSupplierPaymentReceipt] = useState<SupplierPaymentReceipt | null>(null);

  // ==============================================================================================
  // PACKAGE B / FEATURE 2: EXPENSES STATE
  // ==============================================================================================
  const [expensesSummary, setExpensesSummary] = useState<ExpensesSummary | null>(null);
  const [loadingExpenses, setLoadingExpenses] = useState(false);
  const [expenseSearchQuery, setExpenseSearchQuery] = useState("");
  const [expenseCategoryFilter, setExpenseCategoryFilter] = useState<string>("ALL");

  // Add Expense Form & Confirmation State
  const [showAddExpenseModal, setShowAddExpenseModal] = useState(false);
  const [expenseNameInput, setExpenseNameInput] = useState("");
  const [expenseAmountRupees, setExpenseAmountRupees] = useState("");
  const [expenseCategoryInput, setExpenseCategoryInput] = useState<ExpenseCategory>("MISCELLANEOUS");
  const [expenseDateInput, setExpenseDateInput] = useState("");
  const [expenseTimeInput, setExpenseTimeInput] = useState("");
  const [expenseNotesInput, setExpenseNotesInput] = useState("");

  const [preparedExpenseQuote, setPreparedExpenseQuote] = useState<PreparedExpenseQuote | null>(null);
  const [preparingExpense, setPreparingExpense] = useState(false);
  const [confirmingExpense, setConfirmingExpense] = useState(false);
  const [completedExpenseReceipt, setCompletedExpenseReceipt] = useState<ExpenseReceipt | null>(null);

  // ==============================================================================================
  // PACKAGE B / FEATURE 3: UNIFIED TRANSACTION HISTORY STATE
  // ==============================================================================================
  const [unifiedHistorySummary, setUnifiedHistorySummary] = useState<UnifiedHistorySummary | null>(null);
  const [loadingHistory, setLoadingHistory] = useState(false);
  const [historySearchQuery, setHistorySearchQuery] = useState("");
  const [historyTypeFilter, setHistoryTypeFilter] = useState<"ALL" | "SALES" | "PURCHASES" | "EXPENSES" | "RETURNS">("ALL");
  const [historyDateFilter, setHistoryDateFilter] = useState<"ALL" | "TODAY" | "YESTERDAY" | "LAST_7_DAYS" | "LAST_30_DAYS" | "CUSTOM">("ALL");
  const [historyCustomStartDate, setHistoryCustomStartDate] = useState("");
  const [historyCustomEndDate, setHistoryCustomEndDate] = useState("");
  const [historyVisibleCount, setHistoryVisibleCount] = useState(50);

  // Detail Modal State
  const [selectedHistoryItem, setSelectedHistoryItem] = useState<UnifiedTransactionItem | null>(null);
  const [selectedSaleDetail, setSelectedSaleDetail] = useState<SaleDetail | null>(null);
  const [selectedPurchaseDetail, setSelectedPurchaseDetail] = useState<PurchaseDetail | null>(null);
  const [selectedHistoryReturnDetail, setSelectedHistoryReturnDetail] = useState<ReturnDetail | null>(null);
  const [loadingHistoryDetail, setLoadingHistoryDetail] = useState(false);
  const [showHistoryDetailModal, setShowHistoryDetailModal] = useState(false);

  // ==============================================================================================
  // BUILD 09: CUSTOMER ORDERS STATE
  // ==============================================================================================
  const [ordersSummary, setOrdersSummary] = useState<CustomerOrderSummaryItem[]>([]);
  const [ordersLoading, setOrdersLoading] = useState(false);
  const [ordersFilter, setOrdersFilter] = useState<"ALL" | "DRAFT" | "CONVERTED" | "CANCELLED">("ALL");
  const [ordersSearchQuery, setOrdersSearchQuery] = useState("");
  const [selectedOrderId, setSelectedOrderId] = useState<string | null>(null);
  const [selectedOrderDetail, setSelectedOrderDetail] = useState<CustomerOrderDetail | null>(null);
  const [loadingOrderDetail, setLoadingOrderDetail] = useState(false);

  // Orders Form Data (customers & products for order creation/editing)
  const [ordersFormData, setOrdersFormData] = useState<CustomerOrdersFormData | null>(null);
  const [loadingOrdersFormData, setLoadingOrdersFormData] = useState(false);
  const [isWhatsAppModalOpen, setIsWhatsAppModalOpen] = useState(false);

  // Create / Edit Order Modal
  const [showOrderModal, setShowOrderModal] = useState(false);
  const [editingOrderId, setEditingOrderId] = useState<string | null>(null);
  const [orderFormCustomerId, setOrderFormCustomerId] = useState<string>("");
  const [orderFormItems, setOrderFormItems] = useState<
    Array<{ id: string; productId: string; quantityDisplay: string; quantityMillie: number; notes: string }>
  >([]);
  const [orderFormNotes, setOrderFormNotes] = useState("");
  const [savingOrder, setSavingOrder] = useState(false);

  // Convert Order Modal
  const [showConvertOrderModal, setShowConvertOrderModal] = useState(false);
  const [convertOrderTarget, setConvertOrderTarget] = useState<CustomerOrderDetail | null>(null);
  const [convertSettlementMode, setConvertSettlementMode] = useState<"PAID" | "CREDIT">("PAID");
  const [convertPaymentMethod, setConvertPaymentMethod] = useState<PaymentMethod>("CASH");
  const [preparedOrderConversionQuote, setPreparedOrderConversionQuote] =
    useState<PreparedOrderConversionQuote | null>(null);
  const [preparingConversion, setPreparingConversion] = useState(false);
  const [confirmingConversion, setConfirmingConversion] = useState(false);

  // ==============================================================================================
  // BUILD 10: RETURNS & STOCK REVERSAL STATE
  // ==============================================================================================
  const [returnsSummary, setReturnsSummary] = useState<ReturnSummaryItem[]>([]);
  const [returnsLoading, setReturnsLoading] = useState(false);
  const [returnsFilter, setReturnsFilter] = useState<"ALL" | ReturnType>("ALL");
  const [returnsSearchQuery, setReturnsSearchQuery] = useState("");
  const [selectedReturnId, setSelectedReturnId] = useState<string | null>(null);
  const [selectedReturnDetail, setSelectedReturnDetail] = useState<ReturnDetail | null>(null);
  const [loadingReturnDetail, setLoadingReturnDetail] = useState(false);
  const [returnsFormData, setReturnsFormData] = useState<ReturnsFormData | null>(null);

  // Customer Return Form Modal State
  const [showCustomerReturnModal, setShowCustomerReturnModal] = useState(false);
  const [custReturnSaleId, setCustReturnSaleId] = useState<string>("");
  const [custReturnCustomerId, setCustReturnCustomerId] = useState<string>("");
  const [custReturnItems, setCustReturnItems] = useState<LocalReturnItem[]>([]);
  const [custReturnRefundMethod, setCustReturnRefundMethod] = useState<PaymentMethod>("CASH");
  const [preparedCustomerReturnQuote, setPreparedCustomerReturnQuote] = useState<PreparedCustomerReturnQuote | null>(null);
  const [preparingCustReturn, setPreparingCustReturn] = useState(false);
  const [confirmingCustReturn, setConfirmingCustReturn] = useState(false);
  const [completedCustomerReturnReceipt, setCompletedCustomerReturnReceipt] = useState<CustomerReturnReceipt | null>(null);

  // Supplier Return Form Modal State
  const [showSupplierReturnModal, setShowSupplierReturnModal] = useState(false);
  const [suppReturnPurchaseId, setSuppReturnPurchaseId] = useState<string>("");
  const [suppReturnSupplierId, setSuppReturnSupplierId] = useState<string>("");
  const [suppReturnItems, setSuppReturnItems] = useState<LocalReturnItem[]>([]);
  const [suppReturnReason, setSuppReturnReason] = useState<string>("");
  const [preparedSupplierReturnQuote, setPreparedSupplierReturnQuote] = useState<PreparedSupplierReturnQuote | null>(null);
  const [preparingSuppReturn, setPreparingSuppReturn] = useState(false);
  const [confirmingSuppReturn, setConfirmingSuppReturn] = useState(false);
  const [completedSupplierReturnReceipt, setCompletedSupplierReturnReceipt] = useState<SupplierReturnReceipt | null>(null);

  // ==============================================================================================
  // BUILD 11: STOCK CORRECTIONS & PHYSICAL INVENTORY ADJUSTMENT STATE
  // ==============================================================================================
  const [correctionProducts, setCorrectionProducts] = useState<ProductForCorrection[]>([]);
  const [correctionHistory, setCorrectionHistory] = useState<StockCorrectionHistoryItem[]>([]);
  const [_loadingCorrections, setLoadingCorrections] = useState(false);

  // Active Adjustment Form
  const [selectedCorrectionProductId, setSelectedCorrectionProductId] = useState<string>("");
  const [adjustmentMode, setAdjustmentMode] = useState<"PHYSICAL_COUNT" | "MANUAL_DELTA">("PHYSICAL_COUNT");
  const [physicalCountInput, setPhysicalCountInput] = useState<string>("");
  const [manualDeltaInput, setManualDeltaInput] = useState<string>("");
  const [correctionReason, setCorrectionReason] = useState<CorrectionReason>("MISCOUNT");
  const [correctionNote, setCorrectionNote] = useState<string>("");
  const [correctionsSearchQuery, setCorrectionsSearchQuery] = useState<string>("");

  // Modals & Receipts
  const [preparedCorrectionQuote, setPreparedCorrectionQuote] = useState<PreparedStockCorrectionQuote | null>(null);
  const [preparingCorrection, setPreparingCorrection] = useState(false);
  const [confirmingCorrection, setConfirmingCorrection] = useState(false);
  const [completedCorrectionReceipt, setCompletedCorrectionReceipt] = useState<StockCorrectionReceipt | null>(null);

  // ==============================================================================================
  // BUILD 12: OFFLINE SYNC & BACKUP STATE
  // ==============================================================================================
  const [backupSettings, setBackupSettings] = useState<BackupSettings | null>(null);
  const [backupsList, setBackupsList] = useState<BackupMetadata[]>([]);
  const [loadingBackups, setLoadingBackups] = useState(false);
  const [togglingAutoBackup, setTogglingAutoBackup] = useState(false);
  const [creatingBackup, setCreatingBackup] = useState(false);
  const [validatingBackup, setValidatingBackup] = useState(false);
  const [restoringBackup, setRestoringBackup] = useState(false);
  const [exportingBackupFile, setExportingBackupFile] = useState<string | null>(null);
  const [importingBackup, setImportingBackup] = useState(false);
  const [authInitSlow, setAuthInitSlow] = useState(false);
  const backupImportInputRef = useRef<HTMLInputElement | null>(null);
  const [recoveryContentJson, setRecoveryContentJson] = useState<string | null>(null);
  const [recoveryFileName, setRecoveryFileName] = useState<string | null>(null);
  const [recoveryArchiveSha256, setRecoveryArchiveSha256] = useState<string | null>(null);
  const [recoveryValidation, setRecoveryValidation] = useState<BackupValidationResult | null>(null);
  const [recoveryConfirmed, setRecoveryConfirmed] = useState(false);
  const [recoveringStore, setRecoveringStore] = useState(false);
  const [loadingRecoveryPreview, setLoadingRecoveryPreview] = useState(false);

  // Modals & Controls
  const [showCreateBackupModal, setShowCreateBackupModal] = useState(false);
  const [manualBackupNote, setManualBackupNote] = useState("");
  const [backupSearchQuery, setBackupSearchQuery] = useState("");
  const [backupFilter, setBackupFilter] = useState<"ALL" | "MANUAL" | "AUTO">("ALL");

  // Validate Modal
  const [showValidationModal, setShowValidationModal] = useState(false);
  const [selectedBackupForAction, setSelectedBackupForAction] = useState<BackupMetadata | null>(null);
  const [validationReport, setValidationReport] = useState<BackupValidationResult | null>(null);

  // Restore Safety Modal
  const [showRestoreModal, setShowRestoreModal] = useState(false);
  const [restoreCandidate, setRestoreCandidate] = useState<BackupMetadata | null>(null);
  const [restoreValidationReport, setRestoreValidationReport] = useState<BackupValidationResult | null>(null);
  const [loadingRestoreValidation, setLoadingRestoreValidation] = useState(false);
  const [restoreConfirmedCheck, setRestoreConfirmedCheck] = useState(false);

  // --- FEATURE 1: DASHBOARD LOADER ---
  const loadDashboardSummary = useCallback(async () => {
    try {
      setLoadingDashboard(true);
      setDashboardError(null);
      const dashData = await dashboardService.getDashboardSummary();
      setDashboardSummary(dashData);
    } catch (dashErr: any) {
      const msg = typeof dashErr === "string" ? dashErr : dashErr.message || "Failed to load dashboard summary";
      setDashboardError(msg);
    } finally {
      setLoadingDashboard(false);
    }
  }, []);

  // --- PACKAGE C - FEATURE 3: 11 PM DAILY REPORT & PHASE 7.8 REPORTS & ANALYTICS ---
  const [showDailyReportModal, setShowDailyReportModal] = useState(false);
  const [dailyReportDate, setDailyReportDate] = useState(() => toLocalDateKey(new Date()));
  const [dailyReportData, setDailyReportData] = useState<DailyReportDto | null>(null);
  const [loadingDailyReport, setLoadingDailyReport] = useState(false);
  const [dailyReportError, setDailyReportError] = useState<string | null>(null);
  const [showCreditDetailsView, setShowCreditDetailsView] = useState(false);
  const dailyReportRequestRef = useRef(0);

  const [reportsStartDate, setReportsStartDate] = useState(() => toLocalDateKey(new Date()));
  const [reportsEndDate, setReportsEndDate] = useState(() => toLocalDateKey(new Date()));
  const [reportsPreset, setReportsPreset] = useState<ReportPresetKey>("today");
  const [reportsComparePrevious, setReportsComparePrevious] = useState(false);
  const [reportsAnalyticsData, setReportsAnalyticsData] = useState<ReportsAnalyticsDto | null>(null);
  const [loadingReportsAnalytics, setLoadingReportsAnalytics] = useState(false);
  const [reportsAnalyticsError, setReportsAnalyticsError] = useState<string | null>(null);
  const [reportsFilterError, setReportsFilterError] = useState<string | null>(null);
  const [reportExpenseDetails, setReportExpenseDetails] = useState<ReportExpenseDetailsResponseDto | null>(null);
  const [loadingReportExpenseDetails, setLoadingReportExpenseDetails] = useState(false);
  const [reportExpenseDetailsError, setReportExpenseDetailsError] = useState<string | null>(null);
  const reportsRequestRef = useRef(0);
  const reportExpenseRequestRef = useRef(0);

  const validateReportRange = useCallback((start: string, end: string): string | null => {
    if (!start || !end) return "Both start date and end date are required.";
    if (start > end) return "Start date must be on or before end date.";
    return null;
  }, []);

  const computeReportPresetDates = useCallback((preset: Exclude<ReportPresetKey, "custom">) => {
    const now = new Date();
    const today = toLocalDateKey(now);
    if (preset === "today") return { start: today, end: today };
    if (preset === "yesterday") {
      const y = shiftLocalDateKey(today, -1);
      return { start: y, end: y };
    }
    if (preset === "last7") {
      return { start: shiftLocalDateKey(today, -6), end: today };
    }
    if (preset === "last30") {
      return { start: shiftLocalDateKey(today, -29), end: today };
    }
    if (preset === "thisMonth") {
      const firstOfMonth = `${today.slice(0, 8)}01`;
      return { start: firstOfMonth, end: today };
    }
    // prevMonth
    const prevMonthEnd = toLocalDateKey(new Date(now.getFullYear(), now.getMonth(), 0));
    const prevMonthStart = `${prevMonthEnd.slice(0, 8)}01`;
    return { start: prevMonthStart, end: prevMonthEnd };
  }, []);

  const fetchReportsAnalytics = useCallback(
    async (start: string, end: string, compare: boolean) => {
      const validationErr = validateReportRange(start, end);
      reportExpenseRequestRef.current += 1;
      setReportExpenseDetails(null);
      setReportExpenseDetailsError(null);
      setLoadingReportExpenseDetails(false);
      if (validationErr) {
        reportsRequestRef.current += 1;
        setReportsFilterError(validationErr);
        setReportsAnalyticsData(null);
        setReportsAnalyticsError(null);
        setLoadingReportsAnalytics(false);
        return;
      }
      const reqId = ++reportsRequestRef.current;
      setReportsFilterError(null);
      setReportsAnalyticsData(null);
      setReportsAnalyticsError(null);
      setLoadingReportsAnalytics(true);
      try {
        if (isTauri) {
          const data = await reportsService.getReportsAnalytics(start, end, compare);
          if (reqId === reportsRequestRef.current) {
            setReportsAnalyticsData(data);
          }
        } else if (reqId === reportsRequestRef.current) {
          setReportsAnalyticsData(null);
        }
      } catch (err: any) {
        if (reqId === reportsRequestRef.current) {
          const msg = typeof err === "string" ? err : err?.message || "Failed to load reports analytics";
          setReportsAnalyticsData(null);
          setReportsAnalyticsError(msg);
        }
      } finally {
        if (reqId === reportsRequestRef.current) {
          setLoadingReportsAnalytics(false);
        }
      }
    },
    [isTauri, validateReportRange]
  );

  const handleLoadReportExpenseDetails = useCallback(
    async (category: string | null) => {
      const validationErr = validateReportRange(reportsStartDate, reportsEndDate);
      if (validationErr || !isTauri) return;
      const reqId = ++reportExpenseRequestRef.current;
      setLoadingReportExpenseDetails(true);
      setReportExpenseDetailsError(null);
      try {
        const res = await reportsService.getReportExpenseDetails(
          reportsStartDate,
          reportsEndDate,
          category
        );
        if (reqId === reportExpenseRequestRef.current) {
          setReportExpenseDetails(res);
        }
      } catch (err: any) {
        if (reqId === reportExpenseRequestRef.current) {
          const msg = typeof err === "string" ? err : err?.message || "Failed to load expense details";
          setReportExpenseDetails(null);
          setReportExpenseDetailsError(msg);
        }
      } finally {
        if (reqId === reportExpenseRequestRef.current) {
          setLoadingReportExpenseDetails(false);
        }
      }
    },
    [isTauri, reportsStartDate, reportsEndDate, validateReportRange]
  );

  const handleSelectReportPreset = (preset: Exclude<ReportPresetKey, "custom">) => {
    const { start, end } = computeReportPresetDates(preset);
    setReportsPreset(preset);
    setReportsStartDate(start);
    setReportsEndDate(end);
    void fetchReportsAnalytics(start, end, reportsComparePrevious);
  };

  const handleChangeReportStartDate = (nextStart: string) => {
    setReportsPreset("custom");
    setReportsStartDate(nextStart);
    void fetchReportsAnalytics(nextStart, reportsEndDate, reportsComparePrevious);
  };

  const handleChangeReportEndDate = (nextEnd: string) => {
    setReportsPreset("custom");
    setReportsEndDate(nextEnd);
    void fetchReportsAnalytics(reportsStartDate, nextEnd, reportsComparePrevious);
  };

  const handleToggleReportCompare = (nextCompare: boolean) => {
    setReportsComparePrevious(nextCompare);
    void fetchReportsAnalytics(reportsStartDate, reportsEndDate, nextCompare);
  };

  const handleResetReports = () => {
    const { start, end } = computeReportPresetDates("today");
    setReportsPreset("today");
    setReportsStartDate(start);
    setReportsEndDate(end);
    setReportsComparePrevious(false);
    void fetchReportsAnalytics(start, end, false);
  };

  const fetchDailyReport = useCallback(
    async (targetDate: string) => {
      const reqId = ++dailyReportRequestRef.current;
      setLoadingDailyReport(true);
      setDailyReportError(null);
      try {
        if (isTauri) {
          const data = await reportsService.getDailyReport(targetDate);
          if (reqId === dailyReportRequestRef.current) {
            setDailyReportData(data);
          }
        } else if (reqId === dailyReportRequestRef.current) {
          setDailyReportData({
            reportDate: targetDate,
            totalSellingCents: 54000,
            totalCostCents: 35000,
            markupPercentage: 54.29,
            paidAmountCents: 40000,
            creditAmountCents: 14000,
            creditTransactionCount: 1,
            completedSalesCount: 2,
            totalItemsSoldMillie: 5000,
            averageTransactionValueCents: 27000,
            grossMarginPercentage: 35.19,
            hasReliableCost: true,
            cashReceivedCents: 25000,
            upiReceivedCents: 15000,
            bankCardReceivedCents: 0,
            otherPaymentsCents: 0,
            totalCollectedCents: 40000,
            creditSettlementsCollectedCents: 0,
            customerReturnsCount: 0,
            customerReturnsCents: 0,
            customerRefundsCents: 0,
            netSalesCents: 54000,
            topSoldProducts: [
              {
                productId: "mock_prod_1",
                productName: "Basmati Rice 1kg",
                unit: "kg",
                quantitySoldMillie: 2000,
                totalSellingCents: 30000,
                unitSellingPriceCents: 15000,
                totalCostCents: 20000,
                hasReliableCost: true,
                marginPercentage: 33.33,
              },
              {
                productId: "mock_prod_2",
                productName: "Refined Sugar 1kg",
                unit: "kg",
                quantitySoldMillie: 3000,
                totalSellingCents: 24000,
                unitSellingPriceCents: 8000,
                totalCostCents: 15000,
                hasReliableCost: true,
                marginPercentage: 37.5,
              },
            ],
            creditTransactions: [
              {
                saleId: "mock_sale_2",
                saleNumber: "SALE-002",
                customerId: "cust_1",
                customerName: "Amit Sharma",
                creditAmountCents: 14000,
                totalAmountCents: 24000,
                timestamp: `${targetDate}T14:15:00Z`,
              },
            ],
          });
        }
      } catch (err: any) {
        if (reqId === dailyReportRequestRef.current) {
          const msg = typeof err === "string" ? err : err?.message || "Failed to load daily summary";
          setDailyReportError(msg);
        }
      } finally {
        if (reqId === dailyReportRequestRef.current) {
          setLoadingDailyReport(false);
        }
      }
    },
    [isTauri]
  );

  const navigateDailyReportDate = (nextDate: string) => {
    setDailyReportDate(nextDate);
    if (nextDate) {
      void fetchDailyReport(nextDate);
    }
  };

  const handleOpenDailyReport = () => {
    setShowDailyReportModal(true);
    setShowCreditDetailsView(false);
    void fetchDailyReport(dailyReportDate);
  };

  // --- FEATURE 2: PRODUCT CATALOG LOADER & ACTIONS ---
  const loadCatalogProducts = useCallback(async () => {
    try {
      setLoadingCatalog(true);
      setCatalogError(null);
      const prods = await catalogService.getCatalogProducts();
      setCatalogProducts(prods);
      setSelectedProduct((prev) => (prev ? prods.find((p) => p.id === prev.id) ?? prev : null));
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to load product catalog";
      setCatalogError(msg);
    } finally {
      setLoadingCatalog(false);
    }
  }, []);

  const handleConfirmBatch = async () => {
    if (draftRows.length === 0) {
      showNotification("No product drafts to confirm", "error");
      return;
    }
    for (let i = 0; i < draftRows.length; i++) {
      const row = draftRows[i]!;
      if (!row.name.trim()) {
        showNotification(`Row #${i + 1}: Product name is required`, "error");
        return;
      }
      const cost = parseFloat(row.costPriceRupees);
      const selling = parseFloat(row.sellingPriceRupees);
      if (isNaN(cost) || cost < 0) {
        showNotification(`Row #${i + 1}: Invalid cost price`, "error");
        return;
      }
      if (isNaN(selling) || selling < 0) {
        showNotification(`Row #${i + 1}: Invalid selling price`, "error");
        return;
      }
      const stock = parseFloat(row.initialStock);
      if (isNaN(stock) || stock < 0) {
        showNotification(`Row #${i + 1}: Initial stock cannot be negative`, "error");
        return;
      }
      const minStock = parseFloat(row.minStockLevel);
      if (isNaN(minStock) || minStock < 0) {
        showNotification(`Row #${i + 1}: Minimum stock level cannot be negative`, "error");
        return;
      }
    }

    try {
      setSubmittingBatch(true);
      const drafts: CreateProductDraftInput[] = draftRows.map((r) => {
        const costCents = Math.round(parseFloat(r.costPriceRupees || "0") * 100);
        const sellingCents = Math.round(parseFloat(r.sellingPriceRupees || "0") * 100);
        const initStockMillie = Math.round(parseFloat(r.initialStock || "0") * 1000);
        const minStockMillie = Math.round(parseFloat(r.minStockLevel || "0") * 1000);
        return {
          name: r.name.trim(),
          productType: r.productType,
          unit: r.unit.trim(),
          barcode: r.barcode.trim() ? r.barcode.trim() : null,
          costPriceCents: costCents,
          sellingPriceCents: sellingCents,
          initialStockMillie: initStockMillie,
          minStockLevelMillie: minStockMillie,
        };
      });

      const input: CreateProductsBatchInput = { products: drafts };
      const created = await catalogService.createProductBatch(input);
      showNotification(`Successfully created ${created.length} product(s)!`, "success");
      setShowAddProductsModal(false);
      setDraftRows([createEmptyDraftRow()]);
      void loadCatalogProducts();
      void loadDashboardSummary();

      // Refresh Sales & Purchases product lookups
      try {
        const [salesData, purchaseData] = await Promise.all([
          salesService.getSalesFormData(),
          purchasesService.getPurchaseFormData(),
        ]);
        setPosProducts(salesData.products);
        setPurchaseProducts(purchaseData.products);
      } catch {
        // Non-fatal in offline preview
      }
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to create product batch";
      showNotification(msg, "error");
    } finally {
      setSubmittingBatch(false);
    }
  };

  const handleOpenProductDetail = (p: ProductCatalogItemDto, editMode: boolean = false) => {
    setSelectedProduct(p);
    setIsEditingProduct(editMode);
    setEditForm({
      name: p.name,
      unit: p.unit,
      barcode: p.barcode || "",
      costPriceRupees: (p.costPriceCents / 100).toFixed(2),
      sellingPriceRupees: (p.sellingPriceCents / 100).toFixed(2),
      minStockLevel: (p.minStockLevelMillie / 1000).toString(),
    });
  };

  const handleSaveProductEdit = async () => {
    if (!selectedProduct) return;
    if (!editForm.name.trim()) {
      showNotification("Product name is required", "error");
      return;
    }
    const cost = parseFloat(editForm.costPriceRupees);
    const selling = parseFloat(editForm.sellingPriceRupees);
    if (isNaN(cost) || cost < 0) {
      showNotification("Invalid cost price", "error");
      return;
    }
    if (isNaN(selling) || selling < 0) {
      showNotification("Invalid selling price", "error");
      return;
    }
    const minStock = parseFloat(editForm.minStockLevel);
    if (isNaN(minStock) || minStock < 0) {
      showNotification("Minimum stock cannot be negative", "error");
      return;
    }

    try {
      setSavingProductEdit(true);
      const input: UpdateProductCatalogInput = {
        productId: selectedProduct.id,
        name: editForm.name.trim(),
        unit: editForm.unit.trim(),
        barcode: editForm.barcode.trim() ? editForm.barcode.trim() : null,
        costPriceCents: Math.round(cost * 100),
        sellingPriceCents: Math.round(selling * 100),
        minStockLevelMillie: Math.round(minStock * 1000),
      };

      const updated = await catalogService.updateProductCatalog(input);
      showNotification(`Product "${updated.name}" updated successfully!`, "success");
      setSelectedProduct(updated);
      setIsEditingProduct(false);
      void loadCatalogProducts();
      void loadDashboardSummary();

      // Refresh Sales & Purchases product lookups
      try {
        const [salesData, purchaseData] = await Promise.all([
          salesService.getSalesFormData(),
          purchasesService.getPurchaseFormData(),
        ]);
        setPosProducts(salesData.products);
        setPurchaseProducts(purchaseData.products);
      } catch {
        // Non-fatal in offline preview
      }
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to update product";
      showNotification(msg, "error");
    } finally {
      setSavingProductEdit(false);
    }
  };

  const activeConfirmTokensRef = useRef<Set<string>>(new Set());

  const loadPosProducts = useCallback(async () => {
    setPosLoading(true);
    try {
      const salesData = await salesService.getSalesFormData();
      setPosCustomers(salesData.customers);
      setPosProducts(salesData.products);
      const freshById = new Map(salesData.products.map((p) => [p.id, p]));
      setPosCart((prev) =>
        prev.length === 0
          ? prev
          : prev.map((item) => {
            const fresh = freshById.get(item.productId);
            return fresh
              ? {
                ...item,
                productName: fresh.name,
                unit: fresh.unit,
                sellingPriceCents: fresh.sellingPriceCents,
                availableStockMillie: fresh.currentQuantity,
              }
              : item;
          })
      );
    } catch {
      // Caller may lack SALES permission or be in preview mode
    } finally {
      setPosLoading(false);
    }
  }, []);

  const loadPurchaseProducts = useCallback(async () => {
    setLoadingPurchases(true);
    try {
      const purchaseData = await purchasesService.getPurchaseFormData();
      setSuppliers(purchaseData.suppliers);
      setPurchaseProducts(purchaseData.products);
      setSelectedSupplierId((prev) =>
        prev && purchaseData.suppliers.some((s) => s.id === prev)
          ? prev
          : purchaseData.suppliers[0]?.id ?? ""
      );
    } catch {
      // Caller may lack PURCHASES permission or be in preview mode
    } finally {
      setLoadingPurchases(false);
    }
  }, []);

  // --- Initial Data Loader ---
  const loadInitialData = useCallback(async () => {
    try {
      const statusRes = await systemService.getSystemStatus();
      setSystemStatus(statusRes);
      setIsTauri(true);

      // Refresh each permission-gated workspace independently so partial employee permissions
      // never abort sibling inventory refreshes or trigger preview mock fallbacks.
      void loadDashboardSummary();
      void loadNotifications();
      void loadCatalogProducts();
      void loadPosProducts();
      void loadPurchaseProducts();

      setLoadingCredits(true);
      void creditsService
        .getCustomerCreditsSummary()
        .then((creditsData) => {
          setCreditCustomers(creditsData.customers);
          setTotalOutstandingCents(creditsData.totalOutstandingCents);
        })
        .catch(() => { })
        .finally(() => setLoadingCredits(false));

      setOrdersLoading(true);
      void ordersService
        .getCustomerOrdersSummary(null)
        .then((ordersData) => setOrdersSummary(ordersData))
        .catch(() => { })
        .finally(() => setOrdersLoading(false));

      setReturnsLoading(true);
      void returnsService
        .getReturnsSummary(null)
        .then((returnsData) => setReturnsSummary(returnsData))
        .catch(() => { })
        .finally(() => setReturnsLoading(false));

      setLoadingCorrections(true);
      void Promise.all([
        stockCorrectionsService.getStockCorrectionsFormData(),
        stockCorrectionsService.getStockCorrectionsSummary(),
      ])
        .then(([corrData, corrSummary]) => {
          setCorrectionProducts(corrData.products);
          setCorrectionHistory(corrSummary.corrections);
        })
        .catch(() => { })
        .finally(() => setLoadingCorrections(false));

      setLoadingBackups(true);
      void backupService
        .getBackupStatus()
        .then((backupData) => {
          setBackupSettings(backupData.settings);
          setBackupsList(backupData.backups);
        })
        .catch(() => { })
        .finally(() => setLoadingBackups(false));
    } catch (err: any) {
      const hasTauriRuntime = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
      if (hasTauriRuntime) {
        console.warn("Failed to load initial desktop status:", err);
        return;
      }
      console.warn("Operating in web preview mode or IPC unavailable:", err);
      setIsTauri(false);
      // Fallback mock data for web browser preview only
      const mockCustomers: CustomerSummary[] = [
        { id: "cust_1", name: "Ramesh Sharma", phone: "+919811100001", currentBalanceCents: 45000 },
        { id: "cust_2", name: "Sunita Verma", phone: "+919822200002", currentBalanceCents: 0 },
      ];
      const mockProducts: ProductForSale[] = [
        { id: "p1", name: "Basmati Rice 25kg Bag", productType: "PACKAGED", unit: "pcs", costPriceCents: 180000, sellingPriceCents: 220000, currentQuantity: 10000 },
        { id: "p2", name: "Mustard Oil Pure", productType: "LOOSE", unit: "litre", costPriceCents: 14000, sellingPriceCents: 17500, currentQuantity: 25000 },
        { id: "p3", name: "Chana Dal Premium", productType: "LOOSE", unit: "kg", costPriceCents: 7500, sellingPriceCents: 9500, currentQuantity: 40000 },
        { id: "p4", name: "Tata Salt 1kg", productType: "PACKAGED", unit: "pcs", costPriceCents: 2200, sellingPriceCents: 2800, currentQuantity: 50000 },
      ];
      setPosCustomers(mockCustomers);
      setPosProducts(mockProducts);
      setSuppliers([
        { id: "supp_1", name: "Grain Traders Co", phone: "+919999900001", address: "Delhi Wholesale Yard", currentOutstandingCents: 150000 },
      ]);
      setPurchaseProducts(mockProducts);
      const mockCreditCustomers: CustomerCreditItem[] = [
        { id: "cust_1", name: "Ramesh Sharma", phone: "+919811100001", address: "Sector 4, Noida", currentCreditCents: 45000, isActive: 1, createdAt: "2026-09-13T10:00:00Z", updatedAt: "2026-09-13T10:00:00Z" },
        { id: "cust_2", name: "Sunita Verma", phone: "+919822200002", address: "Connaught Place, Delhi", currentCreditCents: 120000, isActive: 1, createdAt: "2026-09-13T10:05:00Z", updatedAt: "2026-09-13T10:05:00Z" },
      ];
      setCreditCustomers(mockCreditCustomers);
      setTotalOutstandingCents(165000);
      setOrdersSummary([
        {
          id: "ord_1",
          orderNumber: "ORD-20260913-7F2A01",
          customerId: "cust_1",
          customerName: "Ramesh Sharma",
          customerPhone: "+919811100001",
          status: "DRAFT",
          itemCount: 2,
          totalAmountCents: 52000,
          convertedSaleId: null,
          notes: "Call before packing",
          createdAt: "2026-09-13T12:00:00Z",
          updatedAt: "2026-09-13T12:00:00Z",
        },
      ]);
      setReturnsSummary([
        {
          id: "ret_1",
          returnNumber: "RET-20260914-A1B2C3",
          returnType: "CUSTOMER_RETURN",
          counterpartyName: "Ramesh Sharma",
          itemCount: 1,
          totalAmountCents: 220000,
          reason: "Damaged packaging",
          createdAt: "2026-09-14T00:10:00Z",
        },
      ]);
      setBackupSettings({
        autoBackupEnabled: true,
        retentionLimit: 7,
        lastBackupAt: new Date().toISOString(),
        lastAutoBackupAt: null,
        isInternetAvailable: true,
        totalBackupsCount: 0,
        autoBackupsCount: 0,
        manualBackupsCount: 0,
      });
      setBackupsList([]);
    }
  }, [loadCatalogProducts, loadDashboardSummary, loadNotifications, loadPosProducts, loadPurchaseProducts]);

  // --- TASK 2: Mandatory Subscription Selection Gate Evaluator ---
  const evaluateSubscriptionGate = useCallback(async () => {
    try {
      setLoadingSubscription(true);
      setOnboardingSubError(null);
      const overview = await subscriptionService.getSubscriptionOverview("");
      setSubscriptionOverview(overview);

      const canAccess = overview.canAccess ?? (overview as any).can_access;
      const status = overview.effectiveSubscriptionStatus ?? (overview as any).effective_subscription_status;

      if (canAccess) {
        setSubscriptionGateStatus("UNLOCKED");
        setActiveTab("dashboard");
        await loadInitialData();
      } else {
        if (status === "EXPIRED") {
          setSubscriptionGateStatus("EXPIRED");
        } else {
          setSubscriptionGateStatus("SELECTION_REQUIRED");
        }
        try {
          const plans = await subscriptionService.listSubscriptionPlans(true);
          setSubscriptionPlansList(plans || []);
        } catch (planErr) {
          console.error("Failed to load subscription plans for onboarding gate:", planErr);
        }
      }
    } catch (err: any) {
      console.warn("Failed to evaluate subscription gate:", err);
      const hasTauriRuntime = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
      const rawMsg = typeof err === "string" ? err : err?.message || "";
      const isNonTauriInvokeError =
        !hasTauriRuntime &&
        (!rawMsg || rawMsg.includes("invoke") || err instanceof TypeError);
      const msg = isNonTauriInvokeError
        ? "Desktop runtime bridge is unavailable in standalone browser preview. Launch via the Tauri desktop runner to verify local subscription status."
        : rawMsg || "Failed to verify subscription and local database schema";
      setOnboardingSubError(msg);
      if (hasTauriRuntime) {
        setSubscriptionGateStatus("ERROR");
      } else {
        setSubscriptionGateStatus("SELECTION_REQUIRED");
        try {
          const plans = await subscriptionService.listSubscriptionPlans(true);
          setSubscriptionPlansList(plans || []);
        } catch { }
      }
    } finally {
      setLoadingSubscription(false);
    }
  }, [loadInitialData]);

  const handleOnboardingActivatePlan = async (planCode: string) => {
    try {
      setIsActivatingOnboardingSub(true);
      setOnboardingSubError(null);
      const savedToken = localStorage.getItem("merchant_session_token") || "";

      if (planCode === "TRIAL") {
        await subscriptionService.startSubscriptionTrial({
          sessionToken: savedToken,
          durationDays: 14,
        });
        showNotification("14-Day Free Trial activated! Welcome to Merchant OS.", "success");
      } else if (planCode === "FREE") {
        await subscriptionService.activateSubscription({
          sessionToken: savedToken,
          planCodeOrId: "FREE",
          durationDays: undefined,
        });
        showNotification("Free Sovereign Plan activated! Welcome to Merchant OS.", "success");
      } else {
        setOnboardingSubError(`Plan "${planCode}" is a commercial tier. Please activate the 14-day Free Trial for instant access, or import a signed license key.`);
        return;
      }

      await evaluateSubscriptionGate();
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to activate subscription plan";
      setOnboardingSubError(msg);
      showNotification(msg, "error");
    } finally {
      setIsActivatingOnboardingSub(false);
    }
  };

  // --- BUILD 15 & 16: Auth & Business Profile Initialization & Lifecycle ---
  const checkAuthAndInit = useCallback(async () => {
    try {
      setAuthInitError(null);
      let state;
      const maxStartupRetries = 12;
      for (let attempt = 0; ; attempt++) {
        try {
          // On Android Tauri 2, the initial WebView IPC call made before setup() completes app.manage(db)
          // can either reject with "state not managed for field" or remain unsettled indefinitely.
          // Bound each startup probe with a short timeout and retry ONLY transient startup-readiness races.
          state = await Promise.race([
            authService.getAuthState(),
            new Promise<never>((_, reject) =>
              setTimeout(() => reject(new Error("STARTUP_IPC_TIMEOUT")), 1500)
            ),
          ]);
          break;
        } catch (startupErr: any) {
          const msg = typeof startupErr === "string" ? startupErr : startupErr?.message || "";
          const isTransientStartupRace =
            msg === "STARTUP_IPC_TIMEOUT" ||
            msg.includes("state not managed for field") ||
            msg.includes("Command get_auth_state not found");
          if (isTransientStartupRace && attempt < maxStartupRetries) {
            await new Promise((r) => setTimeout(r, 250));
            continue;
          }
          if (msg === "STARTUP_IPC_TIMEOUT") {
            throw new Error("Timed out waiting for local database initialization.");
          }
          throw startupErr;
        }
      }
      if (state.status === "FIRST_RUN_ADMIN_SETUP") {
        setAuthState("FIRST_RUN_ADMIN_SETUP");
        setCurrentUser(null);
        setBusinessProfile(null);
        setShowBusinessOnboarding(false);
        setSubscriptionGateStatus("CHECKING");
      } else if (state.status === "AUTHENTICATED") {
        setAuthState("AUTHENTICATED");
        setCurrentUser(state.user);
        try {
          const perms = await authService.getCurrentUserPermissions();
          setCurrentUserPermissions(perms || []);
          if (state.user?.role === "ADMIN") {
            const emps = await staffService.getEmployees();
            setEmployeesList(emps || []);
            if (emps && emps.length > 0 && emps[0] && !selectedEmployeeId) {
              setSelectedEmployeeId(emps[0].id);
            }
          }
        } catch (pe) {
          console.error("Failed to load user permissions on auth check", pe);
        }
        if (state.business) {
          setBusinessProfile(state.business);
          setShowBusinessOnboarding(false);
          await evaluateSubscriptionGate();
        } else {
          setBusinessProfile(null);
          setShowBusinessOnboarding(true);
          setSubscriptionGateStatus("CHECKING");
        }

      } else {
        const savedToken = localStorage.getItem("merchant_session_token");
        let validatedCtx = null;
        if (savedToken) {
          try {
            const ctx = await authService.validateSession({ sessionToken: savedToken });
            if (ctx && ctx.status === "ACTIVE") {
              validatedCtx = ctx;
            }
          } catch {
            localStorage.removeItem("merchant_session_token");
          }
        }

        if (validatedCtx) {
          const userObj: AuthenticatedIdentity = {
            userId: validatedCtx.userId || validatedCtx.merchantAccountId,
            username: validatedCtx.userId || "Merchant Owner",
            role: validatedCtx.role === "EMPLOYEE" ? "EMPLOYEE" : "ADMIN",
          };
          setAuthState("AUTHENTICATED");
          setCurrentUser(userObj);
          setCurrentUserPermissions(validatedCtx.permissions || []);
          if (state.business) {
            setBusinessProfile(state.business);
            setShowBusinessOnboarding(false);
            await evaluateSubscriptionGate();
          } else {
            setBusinessProfile(null);
            setShowBusinessOnboarding(true);
            setSubscriptionGateStatus("CHECKING");
          }
        } else {
          setAuthState("UNAUTHENTICATED");
          setCurrentUser(null);
          setBusinessProfile(state.business ?? null);
          setShowBusinessOnboarding(false);
          setSubscriptionGateStatus("CHECKING");
        }
      }
    } catch (err: any) {
      const hasTauriRuntime = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
      if (hasTauriRuntime) {
        const msg = typeof err === "string" ? err : err?.message || "Failed to initialize authentication and local database schema";
        console.error("Auth initialization failed in desktop runtime:", msg);
        setAuthInitError(msg);
        setAuthState("ERROR");
        return;
      }
      console.warn("Failed to check auth state, defaulting to preview:", err);
      setAuthState("AUTHENTICATED");
      await evaluateSubscriptionGate();
    }
  }, [evaluateSubscriptionGate]);

  useEffect(() => {
    void checkAuthAndInit();
  }, [checkAuthAndInit]);

  useEffect(() => {
    if (authState !== "INITIALIZING") {
      setAuthInitSlow(false);
      return;
    }
    const timer = setTimeout(() => setAuthInitSlow(true), 15000);
    return () => clearTimeout(timer);
  }, [authState]);

  useEffect(() => {
    if (currentUser) {
      void loadNotifications();
      const interval = setInterval(() => {
        void loadNotifications();
      }, 10000);
      return () => clearInterval(interval);
    }
    return undefined;
  }, [currentUser, loadNotifications]);

  const handleCreateInitialAdmin = async (e: React.FormEvent) => {
    e.preventDefault();
    setAdminSetupError(null);

    const trimmedUser = adminUsername.trim();
    if (!trimmedUser) {
      setAdminSetupError("Admin Username cannot be empty");
      return;
    }
    if (!adminPassword) {
      setAdminSetupError("Admin Password cannot be empty");
      return;
    }
    if (adminPassword !== adminConfirmPassword) {
      setAdminSetupError("Confirm Password does not match Admin Password");
      return;
    }

    try {
      setCreatingAdmin(true);
      const payload: CreateInitialAdminInput = {
        username: trimmedUser,
        password: adminPassword,
        confirmPassword: adminConfirmPassword,
      };
      const user = await authService.createInitialAdmin(payload);
      setCurrentUser(user);
      setAuthState("AUTHENTICATED");
      // Required flow: No Admin -> Admin Setup -> authenticated session -> Business Profile onboarding
      setShowBusinessOnboarding(true);
      showNotification(`Administrator "${user.username}" established! Please configure your business profile.`, "success");
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to create Admin account";
      setAdminSetupError(msg);
    } finally {
      setCreatingAdmin(false);
    }
  };

  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoginError(null);

    const trimmedUser = loginUsername.trim();
    if (!trimmedUser) {
      setLoginError("Username cannot be empty");
      return;
    }
    if (!loginPassword) {
      setLoginError("Password cannot be empty");
      return;
    }

    try {
      setLoggingIn(true);
      const payload: LoginInput = {
        username: trimmedUser,
        password: loginPassword,
      };
      const user = await authService.login(payload);
      setCurrentUser(user);
      setAuthState("AUTHENTICATED");

      try {
        const perms = await authService.getCurrentUserPermissions();
        setCurrentUserPermissions(perms || []);
        if (user.role === "ADMIN") {
          const emps = await staffService.getEmployees();
          setEmployeesList(emps || []);
          if (emps && emps.length > 0 && emps[0] && !selectedEmployeeId) {
            setSelectedEmployeeId(emps[0].id);
          }
        }
      } catch (pe) {
        console.error("Failed to load user permissions on login", pe);
      }

      // Check if valid business profile exists
      const profile = await businessProfileService.getBusinessProfile();
      if (profile) {
        setBusinessProfile(profile);
        setShowBusinessOnboarding(false);
        showNotification(`Welcome back, ${user.username}!`, "success");
        await evaluateSubscriptionGate();
      } else {
        // Admin exists + no valid business profile -> Business Profile onboarding
        setBusinessProfile(null);
        setShowBusinessOnboarding(true);
        setSubscriptionGateStatus("CHECKING");
      }
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Invalid username or password";
      setLoginError(msg);
    } finally {
      setLoggingIn(false);
    }
  };

  const expenseEpoch = useRef(0);
  const expenseRequest = useRef(0);
  const expenseBusy = useRef(false);

  const clearExpenseSession = useCallback(() => {
    expenseEpoch.current++;
    expenseRequest.current++;
    expenseBusy.current = false;
    setShowAddExpenseModal(false);
    setPreparedExpenseQuote(null);
    setCompletedExpenseReceipt(null);
    setExpensesSummary(null);
    setExpenseSearchQuery("");
    setExpenseCategoryFilter("ALL");
    setExpenseNameInput("");
    setExpenseAmountRupees("");
    setExpenseCategoryInput("MISCELLANEOUS");
    setExpenseDateInput("");
    setExpenseTimeInput("");
    setExpenseNotesInput("");
    setLoadingExpenses(false);
    setPreparingExpense(false);
    setConfirmingExpense(false);
    setUnifiedHistorySummary(null);
    setSelectedHistoryItem(null);
    setLoadingHistory(false);
  }, []);

  useEffect(clearExpenseSession, [currentUser, clearExpenseSession]);

  const clearReportsSession = useCallback(() => {
    reportsRequestRef.current += 1;
    dailyReportRequestRef.current += 1;
    reportExpenseRequestRef.current += 1;
    setReportsAnalyticsData(null);
    setReportsAnalyticsError(null);
    setReportsFilterError(null);
    setLoadingReportsAnalytics(false);
    setReportExpenseDetails(null);
    setReportExpenseDetailsError(null);
    setLoadingReportExpenseDetails(false);
    setDailyReportData(null);
    setDailyReportError(null);
    setLoadingDailyReport(false);
    setShowDailyReportModal(false);
    setShowCreditDetailsView(false);
  }, []);

  useEffect(clearReportsSession, [currentUser, currentUserPermissions, clearReportsSession]);

  const clearBackupSession = useCallback(() => {
    setBackupSettings(null);
    setBackupsList([]);
    setLoadingBackups(false);
    setTogglingAutoBackup(false);
    setCreatingBackup(false);
    setValidatingBackup(false);
    setRestoringBackup(false);
    setExportingBackupFile(null);
    setImportingBackup(false);
    setShowCreateBackupModal(false);
    setManualBackupNote("");
    setBackupSearchQuery("");
    setBackupFilter("ALL");
    setShowValidationModal(false);
    setSelectedBackupForAction(null);
    setValidationReport(null);
    setShowRestoreModal(false);
    setRestoreCandidate(null);
    setRestoreValidationReport(null);
    setLoadingRestoreValidation(false);
    setRestoreConfirmedCheck(false);
  }, []);

  const handleLogout = async () => {
    clearExpenseSession();
    clearReportsSession();
    clearBackupSession();
    setActiveTab("dashboard");
    try {
      const savedToken = localStorage.getItem("merchant_session_token");
      if (savedToken) {
        try {
          await authService.revokeSession({ sessionId: savedToken });
        } catch (revokeErr) {
          console.warn("Failed to revoke session on server:", revokeErr);
        }
        localStorage.removeItem("merchant_session_token");
      }
      await authService.logout();
    } catch (e) {
      console.warn("Logout error:", e);
    }
    setCurrentUser(null);
    setCurrentUserPermissions([]);
    setEmployeesList([]);
    setSelectedEmployeeId(null);
    setAuthState("UNAUTHENTICATED");
    setLoginPassword("");
    setOtpStep("mobile");
    setOtpCodeInput("");
    setOtpError(null);
    setOtpSuccessMsg(null);
    setShowBusinessOnboarding(false);
    setShowEditProfileModal(false);
    setSubscriptionGateStatus("CHECKING");
    setSubscriptionOverview(null);
    setOnboardingSubError(null);
    showNotification("Logged out successfully", "info");
  };

  // OTP Resend Cooldown Timer
  useEffect(() => {
    if (otpCooldown <= 0) return;
    const timer = setInterval(() => {
      setOtpCooldown((prev) => (prev > 0 ? prev - 1 : 0));
    }, 1000);
    return () => clearInterval(timer);
  }, [otpCooldown]);

  const handleRequestOtp = async (e?: React.FormEvent) => {
    if (e) e.preventDefault();
    const cleanMobile = mobileInput.trim();
    if (!cleanMobile) {
      setOtpError("Mobile number cannot be empty");
      return;
    }
    setOtpLoading(true);
    setOtpError(null);
    setOtpSuccessMsg(null);
    try {
      const res = await authService.requestOtp({
        mobileNumber: cleanMobile,
        deviceId: "desktop-main",
      });
      setOtpStep("code");
      setOtpCooldown(res.cooldownSeconds || 60);
      setOtpSuccessMsg(
        res.testOtp
          ? `Verification code sent! (Test OTP: ${res.testOtp})`
          : `Verification code sent to ${res.mobileNumber}`
      );
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to send verification code";
      setOtpError(msg);
    } finally {
      setOtpLoading(false);
    }
  };

  const handleVerifyOtp = async (e?: React.FormEvent) => {
    if (e) e.preventDefault();
    const cleanOtp = otpCodeInput.trim();
    if (!cleanOtp) {
      setOtpError("Please enter the 6-digit code");
      return;
    }
    setOtpLoading(true);
    setOtpError(null);
    try {
      let targetDeviceId = "desktop-main";
      try {
        const ks = await invoke<{ deviceId?: string; isEnrolled?: boolean }>("keystore_get_status");
        if (ks && ks.deviceId) {
          targetDeviceId = ks.deviceId;
        }
      } catch {
        // Fallback to desktop-main which backend keystore resolves
      }

      const ctx = await authService.verifyOtp({
        mobileNumber: mobileInput.trim(),
        otp: cleanOtp,
        deviceId: targetDeviceId,
      });
      if (ctx.sessionToken) {
        localStorage.setItem("merchant_session_token", ctx.sessionToken);
      }
      const userObj: AuthenticatedIdentity = {
        userId: ctx.userId || ctx.merchantAccountId,
        username: ctx.userId || mobileInput.trim(),
        role: ctx.role === "EMPLOYEE" ? "EMPLOYEE" : "ADMIN",
      };
      setCurrentUser(userObj);
      setAuthState("AUTHENTICATED");
      setCurrentUserPermissions(ctx.permissions || []);

      if (userObj.role === "ADMIN") {
        try {
          const emps = await staffService.getEmployees();
          setEmployeesList(emps || []);
          if (emps && emps.length > 0 && emps[0] && !selectedEmployeeId) {
            setSelectedEmployeeId(emps[0].id);
          }
        } catch {
          // ignore
        }
      }

      // Check business profile
      const profile = await businessProfileService.getBusinessProfile();
      if (profile) {
        setBusinessProfile(profile);
        setShowBusinessOnboarding(false);
        showNotification("Welcome back!", "success");
        await evaluateSubscriptionGate();
      } else {
        setBusinessProfile(null);
        setShowBusinessOnboarding(true);
        setSubscriptionGateStatus("CHECKING");
      }
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to verify code";
      setOtpError(msg);
    } finally {
      setOtpLoading(false);
    }
  };

  // --- Feature 3: Staff & Permission Handlers ---
  const isPermitted = useCallback(
    (permKey: string): boolean => {
      if (!currentUser) return false;
      if (currentUser.role === "ADMIN") return true;
      return currentUserPermissions.includes(permKey);
    },
    [currentUser, currentUserPermissions]
  );

  const loadEmployees = useCallback(async () => {
    if (currentUser?.role !== "ADMIN") return;
    setLoadingEmployees(true);
    try {
      const res = await staffService.getEmployees();
      setEmployeesList(res || []);
      if (res && res.length > 0 && res[0] && !selectedEmployeeId) {
        setSelectedEmployeeId(res[0].id);
      }
    } catch (e: any) {
      console.error("Failed to load employees", e);
      showNotification("Failed to load employee directory", "error");
    } finally {
      setLoadingEmployees(false);
    }
  }, [currentUser, selectedEmployeeId]);

  const handleAddEmployeeSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setAddEmployeeError(null);

    const trimmedUser = newEmployeeUsername.trim();
    if (!trimmedUser) {
      setAddEmployeeError("Username cannot be empty");
      return;
    }
    if (!newEmployeePassword) {
      setAddEmployeeError("Password cannot be empty");
      return;
    }
    if (newEmployeePassword.length < 6) {
      setAddEmployeeError("Password must be at least 6 characters long");
      return;
    }
    if (newEmployeePassword !== newEmployeeConfirmPassword) {
      setAddEmployeeError("Passwords do not match");
      return;
    }

    try {
      setAddEmployeeLoading(true);
      const payload: CreateEmployeeInput = {
        username: trimmedUser,
        password: newEmployeePassword,
        confirmPassword: newEmployeeConfirmPassword,
      };
      const created = await staffService.createEmployee(payload);
      setEmployeesList((prev) => [...prev, created]);
      setSelectedEmployeeId(created.id);
      setShowAddEmployeeModal(false);
      setNewEmployeeUsername("");
      setNewEmployeePassword("");
      setNewEmployeeConfirmPassword("");
      showNotification(`Employee "${created.username}" successfully registered!`, "success");
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to create employee";
      setAddEmployeeError(msg);
    } finally {
      setAddEmployeeLoading(false);
    }
  };

  const handleEnableEmployee = async (emp: EmployeeSummaryDto) => {
    try {
      const payload: SetEmployeeStatusInput = {
        employeeId: emp.id,
        isActive: true,
      };
      const updated = await staffService.setEmployeeStatus(payload);
      setEmployeesList((prev) => prev.map((item) => (item.id === updated.id ? updated : item)));
      showNotification(`Employee "${updated.username}" account enabled.`, "success");
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to enable employee";
      showNotification(msg, "error");
    }
  };

  const handleConfirmDeactivate = async () => {
    if (!deactivatingEmployee) return;
    try {
      setDeactivateLoading(true);
      const payload: SetEmployeeStatusInput = {
        employeeId: deactivatingEmployee.id,
        isActive: false,
      };
      const updated = await staffService.setEmployeeStatus(payload);
      setEmployeesList((prev) => prev.map((item) => (item.id === updated.id ? updated : item)));
      setDeactivatingEmployee(null);
      showNotification(`Employee "${updated.username}" account suspended.`, "info");
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to disable employee";
      showNotification(msg, "error");
    } finally {
      setDeactivateLoading(false);
    }
  };

  const handleTogglePermission = async (employeeId: string, permissionKey: string, currentlyGranted: boolean) => {
    try {
      setPermissionActionLoading(permissionKey);
      let updated: EmployeeSummaryDto;
      if (currentlyGranted) {
        updated = await staffService.revokePermission(employeeId, permissionKey);
        showNotification(`Permission "${permissionKey}" revoked.`, "info");
      } else {
        updated = await staffService.grantPermission(employeeId, permissionKey);
        showNotification(`Permission "${permissionKey}" granted.`, "success");
      }
      setEmployeesList((prev) => prev.map((item) => (item.id === updated.id ? updated : item)));
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to update permission";
      showNotification(msg, "error");
    } finally {
      setPermissionActionLoading(null);
    }
  };

  // --- BUILD 03: Device Authorization & Entitlement Handlers ---
  const loadDevices = useCallback(async () => {
    try {
      setLoadingDevices(true);
      setDevicesError(null);
      const devs = await devicePairingService.listMerchantDevices({ merchantAccountId: "" });
      setDevicesList(devs || []);
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to load devices";
      setDevicesError(msg);
    } finally {
      setLoadingDevices(false);
    }
  }, []);

  const handleCreatePairingRequest = async () => {
    if (!pairDeviceName.trim()) {
      showNotification("Please provide a device name", "info");
      return;
    }
    try {
      setIsCreatingPairing(true);
      setPairingActionMsg(null);
      const res = await devicePairingService.createPairingRequest({
        merchantAccountId: "",
        targetDeviceName: pairDeviceName.trim(),
        targetDeviceType: pairDeviceType,
      });
      setActivePairingResult(res);
      showNotification("Pairing request initiated successfully!", "success");
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to initiate pairing request";
      showNotification(msg, "error");
    } finally {
      setIsCreatingPairing(false);
    }
  };

  const handleApprovePairing = async (pairingRequestId: string, pin: string) => {
    try {
      setApprovingPairingId(pairingRequestId);
      await devicePairingService.approvePairingRequest({
        sessionToken: "",
        pairingRequestId,
        pairingPin: pin || undefined,
      });
      showNotification("Device pairing request approved!", "success");
      setPairingActionMsg("Pairing request is now APPROVED. Target device can now complete activation.");
      void loadDevices();
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to approve pairing";
      showNotification(msg, "error");
    } finally {
      setApprovingPairingId(null);
    }
  };

  const handleRevokeDevice = async (deviceId: string, deviceName: string) => {
    if (!window.confirm(`Are you sure you want to revoke authorization for "${deviceName}"?\n\nThis will immediately disconnect all active sessions on this device.`)) {
      return;
    }
    try {
      await devicePairingService.revokeDevice({
        sessionToken: "",
        deviceId,
      });
      showNotification(`Device "${deviceName}" has been revoked.`, "info");
      void loadDevices();
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to revoke device";
      showNotification(msg, "error");
    }
  };

  // --- BUILD 04: Subscription & Entitlement Handlers ---
  const loadSubscriptionOverview = useCallback(async () => {
    try {
      setLoadingSubscription(true);
      setSubscriptionError(null);
      const overview = await subscriptionService.getSubscriptionOverview("");
      setSubscriptionOverview(overview);

      const plans = await subscriptionService.listSubscriptionPlans(true);
      setSubscriptionPlansList(plans || []);
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to load subscription details";
      setSubscriptionError(msg);
    } finally {
      setLoadingSubscription(false);
    }
  }, []);

  const handleActivatePlan = async (planCode: string) => {
    try {
      setLoadingSubscription(true);
      const savedToken = localStorage.getItem("merchant_session_token") || "";
      await subscriptionService.activateSubscription({
        sessionToken: savedToken,
        planCodeOrId: planCode,
        durationDays: 365,
      });
      showNotification(`Activated ${planCode} plan successfully!`, "success");
      void loadSubscriptionOverview();
      void loadDevices();
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to activate plan";
      showNotification(msg, "error");
    } finally {
      setLoadingSubscription(false);
    }
  };

  const handleStartTrial = async () => {
    try {
      setLoadingSubscription(true);
      const savedToken = localStorage.getItem("merchant_session_token") || "";
      await subscriptionService.startSubscriptionTrial({
        sessionToken: savedToken,
        durationDays: 14,
      });
      showNotification("14-Day Trial activated successfully!", "success");
      void loadSubscriptionOverview();
      void loadDevices();
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to start trial";
      showNotification(msg, "error");
    } finally {
      setLoadingSubscription(false);
    }
  };

  const handleCancelSubscription = async () => {
    if (!window.confirm("Are you sure you want to cancel the active subscription?\n\nThis will immediately revoke account entitlement and terminate operational access.")) {
      return;
    }
    try {
      setLoadingSubscription(true);
      const savedToken = localStorage.getItem("merchant_session_token") || "";
      await subscriptionService.cancelSubscription({
        sessionToken: savedToken,
        reason: "Voluntary administrative cancellation",
      });
      showNotification("Subscription cancelled.", "info");
      void loadSubscriptionOverview();
      void loadDevices();
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to cancel subscription";
      showNotification(msg, "error");
    } finally {
      setLoadingSubscription(false);
    }
  };

  // --- BUILD 05: License & Offline Activation Handlers ---
  const loadLicenseOverview = useCallback(async () => {
    try {
      setLoadingLicense(true);
      setLicenseError(null);
      const overview = await licenseService.getLicenseOverview(null, null);
      setLicenseOverview(overview);
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to load license details";
      setLicenseError(msg);
    } finally {
      setLoadingLicense(false);
    }
  }, []);

  const handleImportLicense = async () => {
    if (!licenseInputText.trim()) {
      showNotification("Please paste a valid signed license JSON or token.", "error");
      return;
    }
    try {
      setIsImportingLicense(true);
      const savedToken = localStorage.getItem("merchant_session_token") || "";
      await licenseService.importLicense({
        sessionToken: savedToken,
        licenseTokenOrJson: licenseInputText.trim(),
      });
      showNotification("Cryptographic license imported and verified successfully!", "success");
      setShowImportLicenseModal(false);
      setLicenseInputText("");
      void loadLicenseOverview();
      if (subscriptionGateStatus !== "UNLOCKED") {
        await evaluateSubscriptionGate();
      }
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "License verification failed";
      showNotification(`License import rejected: ${msg}`, "error");
    } finally {
      setIsImportingLicense(false);
    }
  };

  const handleActivateThisDevice = async () => {
    try {
      setLoadingLicense(true);
      const savedToken = localStorage.getItem("merchant_session_token") || "";
      await licenseService.activateLicenseDevice({
        sessionToken: savedToken,
        licenseGrantId: licenseOverview?.license?.id || undefined,
        deviceId: undefined,
      });
      showNotification("Physical device seat activated locally!", "success");
      void loadLicenseOverview();
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Device activation failed";
      showNotification(`Device activation failed: ${msg}`, "error");
    } finally {
      setLoadingLicense(false);
    }
  };

  // Redirect unauthorized tab access for employees
  useEffect(() => {
    if (!currentUser || currentUser.role === "ADMIN") return;

    const tabPermMap: Record<string, string> = {
      dashboard: "DASHBOARD",
      products: "INVENTORY",
      pos: "SALES",
      purchases: "PURCHASES",
      suppliers: "SUPPLIERS",
      expenses: "EXPENSES",
      transactions: "TRANSACTION_HISTORY",
      credits: "CUSTOMER_CREDITS",
      orders: "CUSTOMER_ORDERS",
      returns: "RETURNS",
      corrections: "CORRECTION",
      backups: "BACKUP_RESTORE",
      reports: "REPORTS",
      employees: "EMPLOYEES",
      permissions: "PERMISSIONS",
      ai: "REPORTS",
    };

    const requiredPerm = tabPermMap[activeTab];
    if (requiredPerm && !currentUserPermissions.includes(requiredPerm)) {
      const candidateTabs: Array<
        | "dashboard"
        | "products"
        | "pos"
        | "purchases"
        | "suppliers"
        | "expenses"
        | "transactions"
        | "credits"
        | "orders"
        | "returns"
        | "corrections"
        | "backups"
        | "reports"
        | "ai"
      > = [
          "dashboard",
          "products",
          "pos",
          "purchases",
          "suppliers",
          "expenses",
          "transactions",
          "credits",
          "orders",
          "returns",
          "corrections",
          "backups",
          "reports",
          "ai",
        ];
      const nextTab = candidateTabs.find((t) => {
        const perm = tabPermMap[t];
        return Boolean(perm && currentUserPermissions.includes(perm));
      });
      if (nextTab) {
        setActiveTab(nextTab);
      }
    }
  }, [currentUser, currentUserPermissions, activeTab]);


  const handleSaveBusinessProfile = async (e: React.FormEvent) => {
    e.preventDefault();
    setBizProfileError(null);

    const trimmedName = bizName.trim();
    if (!trimmedName) {
      setBizProfileError("Shop / Business Name cannot be empty");
      return;
    }
    const trimmedPhone = bizPhone.trim();
    if (!trimmedPhone) {
      setBizProfileError("Phone Number cannot be empty");
      return;
    }
    const trimmedAddress = bizAddress.trim();
    if (!trimmedAddress) {
      setBizProfileError("Address cannot be empty");
      return;
    }

    try {
      setSavingBizProfile(true);
      const payload: SaveBusinessProfileInput = {
        name: trimmedName,
        phone: trimmedPhone,
        address: trimmedAddress,
      };
      const profile = await businessProfileService.saveBusinessProfile(payload);
      setBusinessProfile(profile);
      setShowBusinessOnboarding(false);
      setShowEditProfileModal(false);
      showNotification(`Business profile "${profile.name}" saved successfully!`, "success");
      await evaluateSubscriptionGate();
    } catch (err: any) {
      const msg = typeof err === "string" ? err : err.message || "Failed to save business profile";
      setBizProfileError(msg);
    } finally {
      setSavingBizProfile(false);
    }
  };

  // ==============================================================================================
  // BUILD 07: POS WORKFLOW HANDLERS
  // ==============================================================================================

  const runPosProductSearch = useCallback(
    async (rawQuery: string) => {
      const trimmed = rawQuery.trim();
      const requestSeq = ++posSearchSeqRef.current;

      if (!trimmed) {
        setPosSearchResults([]);
        setPosSearching(false);
        setPosSearchError(null);
        return;
      }

      if (!isTauri) {
        setPosSearchResults(filterProductsForPosLocal(posProducts, trimmed, 50));
        setPosSearching(false);
        setPosSearchError(null);
        return;
      }

      setPosSearching(true);
      setPosSearchError(null);
      try {
        const matches = await salesService.searchProductsForSale(trimmed, 50);
        if (posSearchSeqRef.current === requestSeq) {
          setPosSearchResults(matches);
        }
      } catch (err: any) {
        if (posSearchSeqRef.current === requestSeq) {
          setPosSearchResults([]);
          setPosSearchError(err?.toString() || "Failed to search products");
        }
      } finally {
        if (posSearchSeqRef.current === requestSeq) {
          setPosSearching(false);
        }
      }
    },
    [isTauri, posProducts]
  );

  useEffect(() => {
    const trimmed = posBarcode.trim();
    if (!trimmed) {
      posSearchSeqRef.current += 1;
      setPosSearchResults([]);
      setPosSearching(false);
      setPosSearchError(null);
      return;
    }

    const timer = window.setTimeout(() => {
      void runPosProductSearch(trimmed);
    }, 120);

    return () => {
      window.clearTimeout(timer);
    };
  }, [posBarcode, runPosProductSearch]);

  const addProductToPos = (prod: ProductForSale) => {
    const result = addProductToPosCart(posCart, prod);
    if (!result.ok) {
      showNotification(result.error, "error");
      return;
    }
    setPosCart(result.cart);
    showNotification(result.message, "info");
  };

  const handlePosBarcodeSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const query = posBarcode.trim();
    if (!query) return;

    const submitSeq = ++posSearchSeqRef.current;
    setPosSearchError(null);

    try {
      if (isTauri) {
        try {
          const exactBarcodeMatch = await salesService.resolveBarcodeForSale(query);
          if (posSearchSeqRef.current !== submitSeq) return;
          addProductToPos(exactBarcodeMatch);
          setPosBarcode("");
          return;
        } catch {
          // Fall back to case-insensitive name or partial barcode search
        }

        setPosSearching(true);
        const matches = await salesService.searchProductsForSale(query, 50);
        if (posSearchSeqRef.current !== submitSeq) return;
        setPosSearchResults(matches);

        if (matches.length === 1) {
          addProductToPos(matches[0]!);
          setPosBarcode("");
        } else if (matches.length > 1) {
          showNotification(
            `${matches.length} products match "${query}". Select the exact item below.`,
            "info"
          );
        } else {
          showNotification(`No active product found matching "${query}"`, "error");
        }
      } else {
        const matches = filterProductsForPosLocal(posProducts, query, 50);
        setPosSearchResults(matches);
        const exactBarcodeMatch = matches.find((p) => (p.barcode ?? "").trim() === query);
        if (exactBarcodeMatch) {
          addProductToPos(exactBarcodeMatch);
          setPosBarcode("");
          return;
        }

        if (matches.length === 1) {
          addProductToPos(matches[0]!);
          setPosBarcode("");
        } else if (matches.length > 1) {
          showNotification(
            `${matches.length} products match "${query}". Select the exact item below.`,
            "info"
          );
        } else {
          showNotification(`No active product found matching "${query}"`, "error");
        }
      }
    } catch (err: any) {
      if (posSearchSeqRef.current === submitSeq) {
        const msg = err?.toString() || `Failed to search products for "${query}"`;
        setPosSearchError(msg);
        showNotification(msg, "error");
      }
    } finally {
      if (posSearchSeqRef.current === submitSeq) {
        setPosSearching(false);
      }
    }
  };

  const handlePosQuantityChange = (id: string, value: string) => {
    const parsed = parseFloat(value);
    const milli = isNaN(parsed) || parsed < 0 ? 0 : Math.round(parsed * 1000);
    setPosCart((prev) =>
      prev.map((item) => {
        if (item.id !== id) return item;
        return {
          ...item,
          quantityDisplay: value,
          quantityMillie: milli,
        };
      })
    );
  };

  const removePosItem = (id: string) => {
    setPosCart((prev) => prev.filter((item) => item.id !== id));
  };

  // Calculate Live POS Cart Total
  const posCartTotalCents = posCart.reduce((acc, item) => {
    const lineTotal = Math.round((item.quantityMillie * item.sellingPriceCents) / 1000);
    return acc + lineTotal;
  }, 0);

  // POS Prepare Sale
  const handlePrepareSale = async () => {
    if (posCart.length === 0) {
      showNotification("Cart is empty! Add products before checkout.", "error");
      return;
    }

    // Validate quantities and stock
    for (const item of posCart) {
      if (item.quantityMillie <= 0) {
        showNotification(`Item "${item.productName}" must have a quantity greater than zero.`, "error");
        return;
      }
      if (item.quantityMillie > item.availableStockMillie) {
        showNotification(
          `Stock exceeded for "${item.productName}": requesting ${formatStockWithUnit(item.quantityMillie, item.unit)}, available ${formatStockWithUnit(item.availableStockMillie, item.unit)}.`,
          "error"
        );
        return;
      }
    }

    // Binary settlement validation
    if (posSettlementMode === "CREDIT" && !posSelectedCustomerId) {
      showNotification("Credit sale requires a registered customer identity.", "error");
      return;
    }

    setPreparingSale(true);
    const input: PrepareSaleIpcInput = {
      customerId: posSelectedCustomerId ? posSelectedCustomerId : undefined,
      items: posCart.map((it) => ({
        productId: it.productId,
        quantity: it.quantityMillie,
      })),
      settlementMode: posSettlementMode,
      paymentMethod: posSettlementMode === "PAID" ? posPaymentMethod : undefined,
    };

    try {
      if (isTauri) {
        const quote = await salesService.prepareSale(input);
        setPreparedSaleQuote(quote);
      } else {
        // Mock Quote
        const quote: PreparedSaleQuote = {
          preparationToken: `prep_mock_${Date.now()}`,
          saleId: `sale_mock_${Date.now()}`,
          saleNumber: `INV-${Date.now().toString().slice(-4)}`,
          customerId: posSelectedCustomerId || null,
          customerName: posCustomers.find((c) => c.id === posSelectedCustomerId)?.name || null,
          items: posCart.map((i) => ({
            productId: i.productId,
            productName: i.productName,
            unit: i.unit,
            quantity: i.quantityMillie,
            unitPriceCents: i.sellingPriceCents,
            lineTotalCents: Math.round((i.quantityMillie * i.sellingPriceCents) / 1000),
          })),
          totalAmountCents: posCartTotalCents,
          paidAmountCents: posSettlementMode === "PAID" ? posCartTotalCents : 0,
          creditAmountCents: posSettlementMode === "CREDIT" ? posCartTotalCents : 0,
          settlementMode: posSettlementMode,
          paymentMethod: posSettlementMode === "PAID" ? posPaymentMethod : null,
          preparedAt: new Date().toISOString(),
        };
        setPreparedSaleQuote(quote);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to prepare sale quote", "error");
    } finally {
      setPreparingSale(false);
    }
  };

  // POS Confirm Sale
  const handleConfirmSale = async () => {
    if (!preparedSaleQuote || confirmingSale) return;
    const token = preparedSaleQuote.preparationToken;
    if (activeConfirmTokensRef.current.has(token)) return;
    activeConfirmTokensRef.current.add(token);
    setConfirmingSale(true);

    try {
      if (isTauri) {
        const receipt = await salesService.confirmSale({
          preparationToken: token,
        });
        setCompletedSaleReceipt(receipt);
      } else {
        // Mock Receipt
        const receipt: SaleReceipt = {
          saleId: preparedSaleQuote.saleId,
          saleNumber: preparedSaleQuote.saleNumber,
          customerId: preparedSaleQuote.customerId,
          customerName: preparedSaleQuote.customerName,
          customerPhone: "+919811100001",
          items: preparedSaleQuote.items.map((i) => ({
            productId: i.productId,
            productName: i.productName,
            unit: i.unit,
            quantity: i.quantity,
            unitPriceCents: i.unitPriceCents,
            totalCents: i.lineTotalCents,
          })),
          totalAmountCents: preparedSaleQuote.totalAmountCents,
          paidAmountCents: preparedSaleQuote.paidAmountCents,
          creditAmountCents: preparedSaleQuote.creditAmountCents,
          settlementMode: preparedSaleQuote.settlementMode,
          paymentMethod: preparedSaleQuote.paymentMethod,
          saleDate: new Date().toISOString(),
          createdAt: new Date().toISOString(),
        };
        setCompletedSaleReceipt(receipt);
      }

      setPreparedSaleQuote(null);
      setPosCart([]);
      showNotification("Sale confirmed successfully!", "success");
      void loadInitialData();
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to confirm sale", "error");
    } finally {
      activeConfirmTokensRef.current.delete(token);
      setConfirmingSale(false);
    }
  };

  // Inline Create Customer
  const handleCreateCustomer = async (e: React.FormEvent) => {
    e.preventDefault();
    const name = newCustomerName.trim();
    if (!name) {
      showNotification("Customer name is required", "error");
      return;
    }

    setAddingCustomer(true);
    const input: CreateCustomerForSaleInput = {
      name,
      phone: newCustomerPhone.trim() || undefined,
    };

    try {
      let created: CustomerSummary;
      if (isTauri) {
        created = await salesService.createCustomerForSale(input);
      } else {
        created = {
          id: `cust_${Date.now()}`,
          name: input.name,
          phone: input.phone || null,
          currentBalanceCents: 0,
        };
      }

      setPosCustomers((prev) => [created, ...prev]);
      setPosSelectedCustomerId(created.id);
      setShowAddCustomerModal(false);
      setNewCustomerName("");
      setNewCustomerPhone("");
      showNotification(`Customer "${created.name}" registered successfully!`, "success");
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to register customer", "error");
    } finally {
      setAddingCustomer(false);
    }
  };

  // Keyboard shortcuts
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "F2" && activeTab === "pos" && !preparedSaleQuote && !completedSaleReceipt && !showAddCustomerModal) {
        e.preventDefault();
        void handlePrepareSale();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [activeTab, posCart, posSettlementMode, posSelectedCustomerId, posPaymentMethod, preparedSaleQuote, completedSaleReceipt, showAddCustomerModal]);

  // ==============================================================================================
  // BUILD 06: PURCHASES WORKFLOW HANDLERS
  // ==============================================================================================

  const runPurchaseProductSearch = useCallback(
    async (rawQuery: string) => {
      const trimmed = rawQuery.trim();
      const requestSeq = ++purchaseSearchSeqRef.current;

      if (!trimmed) {
        setPurchaseSearchResults([]);
        setPurchaseSearching(false);
        setPurchaseSearchError(null);
        return;
      }

      if (!isTauri) {
        setPurchaseSearchResults(filterProductsForPosLocal(purchaseProducts, trimmed, 50));
        setPurchaseSearching(false);
        setPurchaseSearchError(null);
        return;
      }

      setPurchaseSearching(true);
      setPurchaseSearchError(null);
      try {
        const matches = await purchasesService.searchProductsForPurchase(trimmed, 50);
        if (purchaseSearchSeqRef.current === requestSeq) {
          setPurchaseSearchResults(matches);
        }
      } catch (err: any) {
        if (purchaseSearchSeqRef.current === requestSeq) {
          setPurchaseSearchResults([]);
          setPurchaseSearchError(err?.toString() || "Failed to search products");
        }
      } finally {
        if (purchaseSearchSeqRef.current === requestSeq) {
          setPurchaseSearching(false);
        }
      }
    },
    [isTauri, purchaseProducts]
  );

  useEffect(() => {
    const trimmed = purchaseBarcode.trim();
    if (!trimmed) {
      purchaseSearchSeqRef.current += 1;
      setPurchaseSearchResults([]);
      setPurchaseSearching(false);
      setPurchaseSearchError(null);
      return;
    }

    const timer = window.setTimeout(() => {
      void runPurchaseProductSearch(trimmed);
    }, 120);

    return () => {
      window.clearTimeout(timer);
    };
  }, [purchaseBarcode, runPurchaseProductSearch]);

  const addProductToPurchase = (prod: ProductForPurchase) => {
    const result = addProductToPurchaseCart(purchaseItems, prod);
    setPurchaseItems(result.cart);
    showNotification(result.message, "info");
  };

  const handlePurchaseBarcodeSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const query = purchaseBarcode.trim();
    if (!query) return;

    const submitSeq = ++purchaseSearchSeqRef.current;
    setPurchaseSearchError(null);

    try {
      if (isTauri) {
        try {
          const exactBarcodeMatch = await purchasesService.resolveBarcodeForPurchase(query);
          if (purchaseSearchSeqRef.current !== submitSeq) return;
          addProductToPurchase(exactBarcodeMatch);
          setPurchaseBarcode("");
          return;
        } catch {
          // Fall back to case-insensitive partial name or partial barcode search
        }

        setPurchaseSearching(true);
        const matches = await purchasesService.searchProductsForPurchase(query, 50);
        if (purchaseSearchSeqRef.current !== submitSeq) return;
        setPurchaseSearchResults(matches);

        if (matches.length === 1) {
          addProductToPurchase(matches[0]!);
          setPurchaseBarcode("");
        } else if (matches.length > 1) {
          showNotification(
            `${matches.length} products match "${query}". Select the exact item below.`,
            "info"
          );
        } else {
          showNotification(`No active product found matching "${query}"`, "error");
        }
      } else {
        const matches = filterProductsForPosLocal(purchaseProducts, query, 50);
        setPurchaseSearchResults(matches);
        const exactBarcodeMatch = matches.find((p) => (p.barcode ?? "").trim() === query);
        if (exactBarcodeMatch) {
          addProductToPurchase(exactBarcodeMatch);
          setPurchaseBarcode("");
          return;
        }

        if (matches.length === 1) {
          addProductToPurchase(matches[0]!);
          setPurchaseBarcode("");
        } else if (matches.length > 1) {
          showNotification(
            `${matches.length} products match "${query}". Select the exact item below.`,
            "info"
          );
        } else {
          showNotification(`No active product found matching "${query}"`, "error");
        }
      }
    } catch (err: any) {
      if (purchaseSearchSeqRef.current === submitSeq) {
        const msg = err?.toString() || `Failed to search products for "${query}"`;
        setPurchaseSearchError(msg);
        showNotification(msg, "error");
      }
    } finally {
      if (purchaseSearchSeqRef.current === submitSeq) {
        setPurchaseSearching(false);
      }
    }
  };

  const handlePurchaseQuantityChange = (id: string, value: string) => {
    const parsed = parseFloat(value);
    const milli = isNaN(parsed) || parsed < 0 ? 0 : Math.round(parsed * 1000);
    setPurchaseItems((prev) =>
      prev.map((item) => (item.id === id ? { ...item, quantityDisplay: value, quantityMillie: milli } : item))
    );
  };

  const handlePurchaseUnitCostChange = (id: string, value: string) => {
    const parsed = parseFloat(value);
    const cents = isNaN(parsed) || parsed < 0 ? 0 : Math.round(parsed * 100);
    setPurchaseItems((prev) =>
      prev.map((item) => (item.id === id ? { ...item, unitCostRupees: value, unitCostCents: cents } : item))
    );
  };

  const removePurchaseItem = (id: string) => {
    setPurchaseItems((prev) => prev.filter((item) => item.id !== id));
  };

  const estimatedPurchaseSubtotalCents = purchaseItems.reduce((acc, item) => {
    const lineTotal = Math.round((item.quantityMillie * item.unitCostCents) / 1000);
    return acc + lineTotal;
  }, 0);

  const purchasePaidCents = Math.round((parseFloat(paidAmountRupees) || 0) * 100);
  const estimatedPurchaseDueCents = Math.max(0, estimatedPurchaseSubtotalCents - purchasePaidCents);

  const handlePreparePurchase = async () => {
    if (!selectedSupplierId) {
      showNotification("Please select a supplier", "error");
      return;
    }
    if (purchaseItems.length === 0) {
      showNotification("Purchase must contain at least one item", "error");
      return;
    }
    for (const item of purchaseItems) {
      if (item.quantityMillie <= 0) {
        showNotification(`Quantity for ${item.productName} must be positive`, "error");
        return;
      }
      if (item.unitCostCents <= 0) {
        showNotification(`Buying cost for ${item.productName} must be positive`, "error");
        return;
      }
    }
    if (purchasePaidCents > estimatedPurchaseSubtotalCents) {
      showNotification("Overpayment rejected: paid amount cannot exceed total purchase amount", "error");
      return;
    }

    setPreparingPurchase(true);
    const input: PreparePurchaseIpcInput = {
      supplierId: selectedSupplierId,
      items: purchaseItems.map((i) => ({
        productId: i.productId,
        quantity: i.quantityMillie,
        unitCostCents: i.unitCostCents,
      })),
      paidAmountCents: purchasePaidCents,
      paymentMethod: purchasePaidCents > 0 ? purchasePaymentMethod : undefined,
    };

    try {
      if (isTauri) {
        const quote = await purchasesService.preparePurchase(input);
        setPreparedPurchaseQuote(quote);
      } else {
        const quote: PreparedPurchaseQuote = {
          preparationToken: `prep_mock_${Date.now()}`,
          purchaseId: `pur_mock_${Date.now()}`,
          purchaseNumber: `PO-${Date.now().toString().slice(-4)}`,
          supplierId: selectedSupplierId,
          supplierName: suppliers.find((s) => s.id === selectedSupplierId)?.name || "Supplier",
          items: purchaseItems.map((i) => ({
            productId: i.productId,
            productName: i.productName,
            unit: i.unit,
            quantity: i.quantityMillie,
            unitCostCents: i.unitCostCents,
            lineTotalCents: Math.round((i.quantityMillie * i.unitCostCents) / 1000),
          })),
          totalAmountCents: estimatedPurchaseSubtotalCents,
          paidAmountCents: purchasePaidCents,
          creditAmountCents: estimatedPurchaseDueCents,
          paymentStatus: purchasePaidCents === 0 ? "CREDIT" : purchasePaidCents === estimatedPurchaseSubtotalCents ? "PAID" : "PARTIAL",
          paymentMethod: purchasePaidCents > 0 ? purchasePaymentMethod : null,
          purchaseDate: new Date().toISOString(),
          preparedAt: new Date().toISOString(),
        };
        setPreparedPurchaseQuote(quote);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to prepare purchase", "error");
    } finally {
      setPreparingPurchase(false);
    }
  };

  const handleConfirmPurchase = async () => {
    if (!preparedPurchaseQuote || confirmingPurchase) return;
    const token = preparedPurchaseQuote.preparationToken;
    if (activeConfirmTokensRef.current.has(token)) return;
    activeConfirmTokensRef.current.add(token);
    setConfirmingPurchase(true);

    try {
      if (isTauri) {
        const receipt = await purchasesService.confirmPurchase({
          preparationToken: token,
        });
        setCompletedPurchaseReceipt(receipt);
      } else {
        const receipt: PurchaseReceipt = {
          purchaseId: preparedPurchaseQuote.purchaseId,
          purchaseNumber: preparedPurchaseQuote.purchaseNumber,
          supplierId: preparedPurchaseQuote.supplierId,
          supplierName: preparedPurchaseQuote.supplierName,
          supplierPhone: "+919999900001",
          items: preparedPurchaseQuote.items.map((i) => ({
            productId: i.productId,
            productName: i.productName,
            unit: i.unit,
            quantity: i.quantity,
            unitCostCents: i.unitCostCents,
            totalCents: i.lineTotalCents,
          })),
          totalAmountCents: preparedPurchaseQuote.totalAmountCents,
          paidAmountCents: preparedPurchaseQuote.paidAmountCents,
          creditAmountCents: preparedPurchaseQuote.creditAmountCents,
          paymentStatus: preparedPurchaseQuote.paymentStatus,
          paymentMethod: preparedPurchaseQuote.paymentMethod,
          purchaseDate: preparedPurchaseQuote.purchaseDate,
          createdAt: new Date().toISOString(),
        };
        setCompletedPurchaseReceipt(receipt);
      }

      setPreparedPurchaseQuote(null);
      setPurchaseItems([]);
      setPaidAmountRupees("0");
      showNotification("Purchase completed and inventory updated!", "success");
      void loadInitialData();
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to confirm purchase", "error");
    } finally {
      activeConfirmTokensRef.current.delete(token);
      setConfirmingPurchase(false);
    }
  };

  const handleCreateSupplier = async (e: React.FormEvent) => {
    e.preventDefault();
    const name = newSupplierName.trim();
    if (!name) {
      showNotification("Supplier name is required", "error");
      return;
    }

    setAddingSupplier(true);
    const input: CreateSupplierForPurchaseInput = {
      name,
      phone: newSupplierPhone.trim() || undefined,
    };

    try {
      let created: SupplierSummary;
      if (isTauri) {
        created = await purchasesService.createSupplierForPurchase(input);
      } else {
        created = {
          id: `supp_${Date.now()}`,
          name: input.name,
          phone: input.phone || null,
          address: null,
          currentOutstandingCents: 0,
        };
      }

      setSuppliers((prev) => [created, ...prev]);
      setSelectedSupplierId(created.id);
      setShowAddSupplierModal(false);
      setNewSupplierName("");
      setNewSupplierPhone("");
      showNotification(`Supplier "${created.name}" created!`, "success");
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to create supplier", "error");
    } finally {
      setAddingSupplier(false);
    }
  };

  // ==============================================================================================
  // BUILD 08: CUSTOMER CREDITS (KHATA) WORKFLOW HANDLERS
  // ==============================================================================================

  const loadCustomerCredits = useCallback(async () => {
    setLoadingCredits(true);
    try {
      if (isTauri) {
        const summary = await creditsService.getCustomerCreditsSummary();
        setCreditCustomers(summary.customers);
        setTotalOutstandingCents(summary.totalOutstandingCents);
        if (selectedCreditCustomer) {
          const updated = summary.customers.find((c) => c.id === selectedCreditCustomer.id);
          if (updated) setSelectedCreditCustomer(updated);
        }
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to load customer credits", "error");
    } finally {
      setLoadingCredits(false);
    }
  }, [isTauri, selectedCreditCustomer]);

  const loadCustomerHistory = useCallback(async (customerId: string) => {
    setLoadingLedger(true);
    try {
      if (isTauri) {
        const history = await creditsService.getCustomerLedgerHistory(customerId);
        setSelectedCreditCustomer(history.customer);
        setCustomerLedgerHistory(history.entries);
      } else {
        const cust = creditCustomers.find((c) => c.id === customerId) || null;
        setSelectedCreditCustomer(cust);
        setCustomerLedgerHistory([
          {
            id: "cleg_sample_1",
            customerId,
            entryType: "SALE_CREDIT",
            amountCents: cust ? cust.currentCreditCents : 45000,
            balanceBeforeCents: 0,
            balanceAfterCents: cust ? cust.currentCreditCents : 45000,
            referenceType: "SALE",
            referenceId: "INV-1001",
            notes: "Previous credit sale grocery supplies",
            userId: "usr_admin",
            userName: "Admin",
            createdAt: new Date().toISOString(),
          },
        ]);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to load customer ledger history", "error");
    } finally {
      setLoadingLedger(false);
    }
  }, [isTauri, creditCustomers]);

  const handleSelectCustomer = (customer: CustomerCreditItem) => {
    setSelectedCreditCustomer(customer);
    void loadCustomerHistory(customer.id);
  };

  const handleOpenPaymentModal = () => {
    if (!selectedCreditCustomer) return;
    if (selectedCreditCustomer.currentCreditCents <= 0) {
      showNotification("Customer has no outstanding credit due to settle.", "info");
      return;
    }
    setPaymentAmountRupees((selectedCreditCustomer.currentCreditCents / 100).toFixed(2));
    setPaymentMethod("CASH");
    setPaymentNotes("");
    setShowRecordPaymentModal(true);
  };

  const handlePreparePayment = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedCreditCustomer) return;

    const parsedRupees = parseFloat(paymentAmountRupees);
    if (isNaN(parsedRupees) || parsedRupees <= 0) {
      showNotification("Please enter a valid payment amount greater than zero", "error");
      return;
    }

    const amountCents = Math.round(parsedRupees * 100);
    if (amountCents > selectedCreditCustomer.currentCreditCents) {
      showNotification(
        `Payment amount (${formatRupeesInr(parsedRupees)}) cannot exceed outstanding due (${formatCurrencyInr(selectedCreditCustomer.currentCreditCents)})`,
        "error"
      );
      return;
    }

    setPreparingPayment(true);
    try {
      if (isTauri) {
        const quote = await creditsService.prepareCustomerPayment({
          customerId: selectedCreditCustomer.id,
          amountCents,
          paymentMethod,
          notes: paymentNotes.trim() ? paymentNotes.trim() : null,
        });
        setPreparedCustomerPaymentQuote(quote);
        setShowRecordPaymentModal(false);
      } else {
        const balBefore = selectedCreditCustomer.currentCreditCents;
        const balAfter = balBefore - amountCents;
        setPreparedCustomerPaymentQuote({
          preparationToken: `prep_mock_${Date.now()}`,
          paymentId: `pmt_mock_${Date.now()}`,
          customerId: selectedCreditCustomer.id,
          customerName: selectedCreditCustomer.name,
          customerPhone: selectedCreditCustomer.phone,
          amountCents,
          balanceBeforeCents: balBefore,
          balanceAfterCents: balAfter,
          paymentMethod,
          notes: paymentNotes.trim() ? paymentNotes.trim() : null,
          preparedAt: new Date().toISOString(),
        });
        setShowRecordPaymentModal(false);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to prepare payment quote", "error");
    } finally {
      setPreparingPayment(false);
    }
  };

  const handleConfirmPayment = async () => {
    if (!preparedCustomerPaymentQuote || confirmingPayment) return;
    const token = preparedCustomerPaymentQuote.preparationToken;
    if (activeConfirmTokensRef.current.has(token)) return;
    activeConfirmTokensRef.current.add(token);
    setConfirmingPayment(true);
    try {
      if (isTauri) {
        const receipt = await creditsService.confirmCustomerPayment({
          preparationToken: token,
        });
        setCompletedCustomerPaymentReceipt(receipt);
        setPreparedCustomerPaymentQuote(null);
        showNotification(`Payment of ${formatCurrencyInr(receipt.amountCents)} recorded and settled!`, "success");
        void loadCustomerCredits();
        void loadCustomerHistory(receipt.customerId);
      } else {
        const receipt: CustomerPaymentReceipt = {
          paymentId: preparedCustomerPaymentQuote.paymentId,
          customerId: preparedCustomerPaymentQuote.customerId,
          customerName: preparedCustomerPaymentQuote.customerName,
          customerPhone: preparedCustomerPaymentQuote.customerPhone,
          amountCents: preparedCustomerPaymentQuote.amountCents,
          balanceBeforeCents: preparedCustomerPaymentQuote.balanceBeforeCents,
          balanceAfterCents: preparedCustomerPaymentQuote.balanceAfterCents,
          paymentMethod: preparedCustomerPaymentQuote.paymentMethod,
          notes: preparedCustomerPaymentQuote.notes,
          paymentDate: new Date().toISOString(),
          createdAt: new Date().toISOString(),
        };
        setCompletedCustomerPaymentReceipt(receipt);
        setPreparedCustomerPaymentQuote(null);
        showNotification("Payment recorded in preview mode!", "success");
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Payment confirmation failed", "error");
    } finally {
      setConfirmingPayment(false);
    }
  };

  // ==============================================================================================
  // PACKAGE B / FEATURE 1: SUPPLIER PAYMENTS & DIRECTORY OPERATIONS
  // ==============================================================================================

  const loadSuppliersDirectory = useCallback(async () => {
    setLoadingSuppliers(true);
    try {
      if (isTauri) {
        const summary = await supplierPaymentsService.getSuppliersSummary();
        setSuppliersSummary(summary);
        if (summary.suppliers.length > 0) {
          setSelectedSupplier((prev) => {
            if (prev) {
              const updated = summary.suppliers.find((s) => s.id === prev.id);
              return updated || summary.suppliers[0]!;
            }
            return summary.suppliers[0]!;
          });
        }
      } else {
        const mockSummary: SuppliersSummary = {
          suppliers: suppliers.map((s) => ({
            id: s.id,
            name: s.name,
            phone: s.phone || null,
            address: "108 Wholesale Yard, Market Road",
            currentOutstandingCents: s.currentOutstandingCents,
            isActive: 1,
            createdAt: new Date().toISOString(),
            updatedAt: new Date().toISOString(),
          })),
          totalOutstandingCents: suppliers.reduce((sum, s) => sum + s.currentOutstandingCents, 0),
        };
        setSuppliersSummary(mockSummary);
        if (mockSummary.suppliers.length > 0) {
          setSelectedSupplier((prev) => prev || mockSummary.suppliers[0]!);
        }
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to load suppliers summary", "error");
    } finally {
      setLoadingSuppliers(false);
    }
  }, [isTauri, suppliers]);

  const loadSupplierLedger = useCallback(async (supplierId: string) => {
    setLoadingSupplierLedger(true);
    try {
      if (isTauri) {
        const history = await supplierPaymentsService.getSupplierLedgerHistory(supplierId);
        setSupplierLedgerHistory(history.entries);
        setSelectedSupplier(history.supplier);
      } else {
        setSupplierLedgerHistory([
          {
            id: "sleg_mock_1",
            supplierId,
            entryType: "PURCHASE_CREDIT",
            amountCents: 500000,
            balanceBeforeCents: 0,
            balanceAfterCents: 500000,
            referenceType: "PURCHASE",
            referenceId: "po_mock_001",
            notes: "Initial inventory restock",
            userId: "usr_admin",
            userName: "admin",
            createdAt: new Date(Date.now() - 86400000 * 3).toISOString(),
          },
        ]);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to load supplier ledger history", "error");
    } finally {
      setLoadingSupplierLedger(false);
    }
  }, [isTauri]);

  const handleSelectSupplier = (supplier: SupplierItem) => {
    setSelectedSupplier(supplier);
    void loadSupplierLedger(supplier.id);
  };

  const handleOpenSupplierPaymentModal = () => {
    if (!selectedSupplier) return;
    if (selectedSupplier.currentOutstandingCents <= 0) {
      showNotification("Supplier has no outstanding balance due to settle.", "info");
      return;
    }
    setSupplierPaymentType("FULL");
    setSupplierPaymentAmountRupees((selectedSupplier.currentOutstandingCents / 100).toFixed(2));
    setSupplierPaymentMethod("CASH");
    setSupplierPaymentNotes("");
    setShowRecordSupplierPaymentModal(true);
  };

  const handlePrepareSupplierPayment = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedSupplier) return;

    const parsedRupees = parseFloat(supplierPaymentAmountRupees);
    if (isNaN(parsedRupees) || parsedRupees <= 0) {
      showNotification("Please enter a valid payment amount greater than zero", "error");
      return;
    }

    const amountCents = Math.round(parsedRupees * 100);
    if (amountCents > selectedSupplier.currentOutstandingCents) {
      showNotification(
        `Payment amount (${formatRupeesInr(parsedRupees)}) cannot exceed outstanding due (${formatCurrencyInr(selectedSupplier.currentOutstandingCents)})`,
        "error"
      );
      return;
    }

    setPreparingSupplierPayment(true);
    try {
      if (isTauri) {
        const quote = await supplierPaymentsService.prepareSupplierPayment({
          supplierId: selectedSupplier.id,
          amountCents,
          paymentMethod: supplierPaymentMethod,
          notes: supplierPaymentNotes.trim() ? supplierPaymentNotes.trim() : null,
        });
        setPreparedSupplierPaymentQuote(quote);
        setShowRecordSupplierPaymentModal(false);
      } else {
        const balBefore = selectedSupplier.currentOutstandingCents;
        const balAfter = balBefore - amountCents;
        setPreparedSupplierPaymentQuote({
          preparationToken: `prep_supp_mock_${Date.now()}`,
          paymentId: `pmt_supp_mock_${Date.now()}`,
          supplierId: selectedSupplier.id,
          supplierName: selectedSupplier.name,
          supplierPhone: selectedSupplier.phone,
          amountCents,
          balanceBeforeCents: balBefore,
          balanceAfterCents: balAfter,
          paymentMethod: supplierPaymentMethod,
          notes: supplierPaymentNotes.trim() ? supplierPaymentNotes.trim() : null,
          preparedAt: new Date().toISOString(),
        });
        setShowRecordSupplierPaymentModal(false);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to prepare supplier payment quote", "error");
    } finally {
      setPreparingSupplierPayment(false);
    }
  };

  const handleConfirmSupplierPayment = async () => {
    if (!preparedSupplierPaymentQuote) return;
    setConfirmingSupplierPayment(true);
    try {
      if (isTauri) {
        const receipt = await supplierPaymentsService.confirmSupplierPayment({
          preparationToken: preparedSupplierPaymentQuote.preparationToken,
        });
        setCompletedSupplierPaymentReceipt(receipt);
        setPreparedSupplierPaymentQuote(null);
        showNotification(`Payment of ${formatCurrencyInr(receipt.amountCents)} recorded and settled!`, "success");
        void loadSuppliersDirectory();
        void loadSupplierLedger(receipt.supplierId);
      } else {
        const receipt: SupplierPaymentReceipt = {
          paymentId: preparedSupplierPaymentQuote.paymentId,
          supplierId: preparedSupplierPaymentQuote.supplierId,
          supplierName: preparedSupplierPaymentQuote.supplierName,
          supplierPhone: preparedSupplierPaymentQuote.supplierPhone,
          amountCents: preparedSupplierPaymentQuote.amountCents,
          balanceBeforeCents: preparedSupplierPaymentQuote.balanceBeforeCents,
          balanceAfterCents: preparedSupplierPaymentQuote.balanceAfterCents,
          paymentMethod: preparedSupplierPaymentQuote.paymentMethod,
          notes: preparedSupplierPaymentQuote.notes,
          paymentDate: new Date().toISOString(),
          createdAt: new Date().toISOString(),
        };
        setCompletedSupplierPaymentReceipt(receipt);
        setPreparedSupplierPaymentQuote(null);
        showNotification("Supplier payment recorded in preview mode!", "success");
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Supplier payment confirmation failed", "error");
    } finally {
      setConfirmingSupplierPayment(false);
    }
  };

  // ==============================================================================================
  // PACKAGE B / FEATURE 2: EXPENSES OPERATIONS
  // ==============================================================================================

  const loadExpensesSummary = useCallback(async () => {
    const request = ++expenseRequest.current;
    setLoadingExpenses(true);
    try {
      if (isTauri) {
        const summary = await expensesService.getExpensesSummary();
        if (request === expenseRequest.current) setExpensesSummary(summary);
      } else {
        setExpensesSummary({
          expenses: [
            {
              id: "exp_mock_1",
              expenseName: "Store Monthly Rent",
              amountCents: 1500000,
              category: "RENT",
              expenseDate: "2026-10-01",
              expenseTime: "10:00",
              notes: "October rent payment",
              userId: "usr_admin",
              userName: "admin",
              createdAt: new Date().toISOString(),
            },
          ],
          totalExpenseCents: 1500000,
          totalCount: 1,
          totalAmountCents: 1500000,
          categories: [
            "RENT", "ELECTRICITY", "WATER", "INTERNET", "TRANSPORT", "SALARY",
            "MAINTENANCE", "PACKAGING", "MISCELLANEOUS", "UTILITIES", "TEA_SNACKS", "OTHER",
          ],
        });
      }
    } catch (err: any) {
      if (request === expenseRequest.current) showNotification(err?.toString() || "Failed to load expenses summary", "error");
    } finally {
      if (request === expenseRequest.current) setLoadingExpenses(false);
    }
  }, [isTauri]);

  const handleOpenAddExpenseModal = () => {
    const now = new Date();
    const yyyy = now.getFullYear();
    const mm = String(now.getMonth() + 1).padStart(2, "0");
    const dd = String(now.getDate()).padStart(2, "0");
    const hh = String(now.getHours()).padStart(2, "0");
    const min = String(now.getMinutes()).padStart(2, "0");

    setExpenseNameInput("");
    setExpenseAmountRupees("");
    setExpenseCategoryInput("MISCELLANEOUS");
    setExpenseDateInput(`${yyyy}-${mm}-${dd}`);
    setExpenseTimeInput(`${hh}:${min}`);
    setExpenseNotesInput("");
    setShowAddExpenseModal(true);
  };

  const handlePrepareExpense = async (e: React.FormEvent) => {
    e.preventDefault();

    if (expenseBusy.current) return;
    const epoch = expenseEpoch.current;
    const trimmedName = expenseNameInput.trim();
    if (!trimmedName) {
      showNotification("Expense name cannot be empty", "error");
      return;
    }

    const amountCents = parseExpensePaise(expenseAmountRupees);
    if (amountCents === null) {
      showNotification("Enter a positive rupee amount with up to two decimal places.", "error");
      return;
    }

    if (!expenseDateInput) {
      showNotification("Please enter a valid expense date", "error");
      return;
    }

    if (!expenseTimeInput) {
      showNotification("Please enter a valid expense time", "error");
      return;
    }

    expenseBusy.current = true;
    setPreparingExpense(true);
    try {
      if (isTauri) {
        const quote = await expensesService.prepareExpense({
          expenseName: trimmedName,
          amountCents,
          category: expenseCategoryInput,
          expenseDate: expenseDateInput,
          expenseTime: expenseTimeInput,
          notes: expenseNotesInput.trim() ? expenseNotesInput.trim() : null,
        });
        if (epoch !== expenseEpoch.current) return;
        setPreparedExpenseQuote(quote);
        setShowAddExpenseModal(false);
      } else {
        setPreparedExpenseQuote({
          preparationToken: `prep_exp_mock_${Date.now()}`,
          expenseId: `exp_mock_${Date.now()}`,
          expenseName: trimmedName,
          amountCents,
          category: expenseCategoryInput,
          expenseDate: expenseDateInput,
          expenseTime: expenseTimeInput,
          notes: expenseNotesInput.trim() ? expenseNotesInput.trim() : null,
          preparedAt: new Date().toISOString(),
        });
        setShowAddExpenseModal(false);
      }
    } catch (err: any) {
      if (epoch === expenseEpoch.current) showNotification(err?.toString() || "Failed to prepare expense quote", "error");
    } finally {
      if (epoch === expenseEpoch.current) {
        expenseBusy.current = false;
        setPreparingExpense(false);
      }
    }
  };

  const discardExpense = () => {
    if (!preparedExpenseQuote || expenseBusy.current) return;
    const epoch = expenseEpoch.current;
    if (isTauri) {
      void expensesService.cancelExpense({ preparationToken: preparedExpenseQuote.preparationToken })
        .catch(() => {
          if (epoch === expenseEpoch.current) showNotification("Could not discard the pending review. Sign out to clear it.", "error");
        });
    }
    setPreparedExpenseQuote(null);
  };

  const handleConfirmExpense = async () => {
    if (!preparedExpenseQuote || expenseBusy.current) return;
    const epoch = expenseEpoch.current;
    expenseBusy.current = true;
    setConfirmingExpense(true);
    try {
      if (isTauri) {
        const receipt = await expensesService.confirmExpense({
          preparationToken: preparedExpenseQuote.preparationToken,
        });
        if (epoch !== expenseEpoch.current) return;
        setCompletedExpenseReceipt(receipt);
        setPreparedExpenseQuote(null);
        showNotification(`Expense "${receipt.expenseName}" for ${formatCurrencyInr(receipt.amountCents)} recorded successfully!`, "success");
        void loadExpensesSummary();
      } else {
        const receipt: ExpenseReceipt = {
          expenseId: preparedExpenseQuote.expenseId,
          expenseName: preparedExpenseQuote.expenseName,
          amountCents: preparedExpenseQuote.amountCents,
          category: preparedExpenseQuote.category,
          expenseDate: preparedExpenseQuote.expenseDate,
          expenseTime: preparedExpenseQuote.expenseTime,
          notes: preparedExpenseQuote.notes,
          userId: currentUser?.userId || "usr_admin",
          userName: currentUser?.username || "admin",
          createdAt: new Date().toISOString(),
        };
        setCompletedExpenseReceipt(receipt);
        setPreparedExpenseQuote(null);
        showNotification("Expense recorded in preview mode!", "success");
      }
    } catch (err: any) {
      if (epoch !== expenseEpoch.current) return;
      setPreparedExpenseQuote(null);
      void loadExpensesSummary();
      showNotification("Check the ledger before trying again. " + String(err), "error");
    } finally {
      if (epoch === expenseEpoch.current) {
        expenseBusy.current = false;
        setConfirmingExpense(false);
      }
    }
  };

  // ==============================================================================================
  // PACKAGE B / FEATURE 3: UNIFIED SALES & PURCHASE HISTORY OPERATIONS
  // ==============================================================================================

  const loadUnifiedHistory = useCallback(async () => {
    const epoch = expenseEpoch.current;
    setLoadingHistory(true);
    try {
      if (isTauri) {
        const summary = await unifiedHistoryService.getUnifiedTransactions();
        if (epoch === expenseEpoch.current) setUnifiedHistorySummary(summary);
      } else {
        setUnifiedHistorySummary({
          transactions: [],
          totalSalesCents: 0,
          totalPurchasesCents: 0,
          totalExpensesCents: 0,
          totalReturnsCents: 0,
          netCashflowCents: 0,
        });
      }
    } catch (err: any) {
      if (epoch === expenseEpoch.current) showNotification(err?.toString() || "Failed to load transaction history", "error");
    } finally {
      if (epoch === expenseEpoch.current) setLoadingHistory(false);
    }
  }, [isTauri]);

  const handleOpenTransactionDetail = async (item: UnifiedTransactionItem) => {
    setSelectedHistoryItem(item);
    setSelectedSaleDetail(null);
    setSelectedPurchaseDetail(null);
    setSelectedHistoryReturnDetail(null);
    setShowHistoryDetailModal(true);
    setLoadingHistoryDetail(true);

    try {
      if (isTauri) {
        if (item.transactionType === "SALE") {
          const detail = await salesService.getSaleDetail(item.id);
          setSelectedSaleDetail(detail);
        } else if (item.transactionType === "PURCHASE") {
          const detail = await purchasesService.getPurchaseDetail(item.id);
          setSelectedPurchaseDetail(detail);
        } else if (item.transactionType === "CUSTOMER_RETURN" || item.transactionType === "SUPPLIER_RETURN") {
          const detail = await returnsService.getReturnDetail(item.id);
          setSelectedHistoryReturnDetail(detail);
        }
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to load transaction detail", "error");
    } finally {
      setLoadingHistoryDetail(false);
    }
  };

  const filteredHistoryTransactions = useMemo(() => {
    if (!unifiedHistorySummary?.transactions) return [];

    return unifiedHistorySummary.transactions
      .filter((tx) => {
        // Type Filter
        if (historyTypeFilter === "SALES" && tx.transactionType !== "SALE") return false;
        if (historyTypeFilter === "PURCHASES" && tx.transactionType !== "PURCHASE") return false;
        if (historyTypeFilter === "EXPENSES" && tx.transactionType !== "EXPENSE") return false;
        if (historyTypeFilter === "RETURNS" && tx.transactionType !== "CUSTOMER_RETURN" && tx.transactionType !== "SUPPLIER_RETURN") return false;

        // Date Filter (evaluated in merchant's local timezone around midnight boundaries)
        const txTimestamp = resolveHistoryTimestamp(tx.createdAt, tx.transactionDate);
        if (
          !matchesHistoryDateFilter(
            txTimestamp,
            historyDateFilter,
            historyCustomStartDate,
            historyCustomEndDate
          )
        ) {
          return false;
        }

        // Search Query
        if (historySearchQuery.trim()) {
          const q = historySearchQuery.toLowerCase().trim();
          const matchRef = tx.referenceNumber.toLowerCase().includes(q);
          const matchEntity = tx.entityName?.toLowerCase().includes(q) ?? false;
          const matchCounterparty = tx.counterpartyName?.toLowerCase().includes(q) ?? false;
          const matchUser = tx.userName?.toLowerCase().includes(q) ?? false;
          const matchPaymentMethod = tx.paymentMethod?.toLowerCase().includes(q) ?? false;
          const matchStatus = tx.paymentStatus?.toLowerCase().includes(q) ?? false;
          if (!matchRef && !matchEntity && !matchCounterparty && !matchUser && !matchPaymentMethod && !matchStatus) {
            return false;
          }
        }

        return true;
      })
      .sort((a, b) =>
        compareHistoryTimestampsDesc(
          resolveHistoryTimestamp(a.createdAt, a.transactionDate),
          resolveHistoryTimestamp(b.createdAt, b.transactionDate),
          a.id,
          b.id
        )
      );
  }, [
    unifiedHistorySummary,
    historyTypeFilter,
    historyDateFilter,
    historyCustomStartDate,
    historyCustomEndDate,
    historySearchQuery,
  ]);

  // ==============================================================================================
  // BUILD 09: CUSTOMER ORDERS OPERATIONS
  // ==============================================================================================

  const loadCustomerOrders = useCallback(async (filter?: string) => {
    setOrdersLoading(true);
    try {
      if (isTauri) {
        const filterVal = (filter || ordersFilter) === "ALL" ? null : (filter || ordersFilter);
        const data = await ordersService.getCustomerOrdersSummary(filterVal);
        setOrdersSummary(data);
        void loadNotifications();
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to load orders summary", "error");
    } finally {
      setOrdersLoading(false);
    }
  }, [isTauri, ordersFilter]);

  const loadOrderDetail = useCallback(async (orderId: string) => {
    setLoadingOrderDetail(true);
    try {
      if (isTauri) {
        const detail = await ordersService.getCustomerOrderDetail(orderId);
        setSelectedOrderDetail(detail);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to load order detail", "error");
    } finally {
      setLoadingOrderDetail(false);
    }
  }, [isTauri]);

  const loadOrdersFormData = useCallback(async () => {
    setLoadingOrdersFormData(true);
    try {
      if (isTauri) {
        const data = await ordersService.getCustomerOrdersFormData();
        setOrdersFormData(data);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to load order form data", "error");
    } finally {
      setLoadingOrdersFormData(false);
    }
  }, [isTauri]);

  const openCreateOrderModal = async () => {
    setEditingOrderId(null);
    setOrderFormCustomerId("");
    setOrderFormNotes("");
    setOrderFormItems([]);
    setShowOrderModal(true);
    void loadOrdersFormData();
  };

  const openEditOrderModal = (order: CustomerOrderDetail) => {
    if (order.status !== "DRAFT") {
      showNotification("Only DRAFT orders can be modified.", "error");
      return;
    }
    setEditingOrderId(order.id);
    setOrderFormCustomerId(order.customerId || "");
    setOrderFormNotes(order.notes || "");
    setOrderFormItems(
      order.items.map((it) => ({
        id: it.id,
        productId: it.productId,
        quantityDisplay: (it.quantity / 1000).toString(),
        quantityMillie: it.quantity,
        notes: it.notes || "",
      }))
    );
    setShowOrderModal(true);
    void loadOrdersFormData();
  };

  const addOrderFormItem = (productId: string) => {
    if (!productId) return;
    setOrderFormItems((prev) => {
      const existing = prev.find((x) => x.productId === productId);
      if (existing) {
        return prev.map((x) =>
          x.productId === productId
            ? {
              ...x,
              quantityMillie: x.quantityMillie + 1000,
              quantityDisplay: ((x.quantityMillie + 1000) / 1000).toString(),
            }
            : x
        );
      }
      return [
        ...prev,
        {
          id: `item_${Date.now()}_${Math.random()}`,
          productId,
          quantityDisplay: "1",
          quantityMillie: 1000,
          notes: "",
        },
      ];
    });
  };

  const removeOrderFormItem = (itemId: string) => {
    setOrderFormItems((prev) => prev.filter((x) => x.id !== itemId));
  };

  const handleSaveOrder = async () => {
    if (orderFormItems.length === 0) {
      showNotification("Please add at least one item to the order", "error");
      return;
    }
    for (const it of orderFormItems) {
      if (it.quantityMillie <= 0) {
        showNotification("All item quantities must be greater than zero", "error");
        return;
      }
    }
    setSavingOrder(true);
    try {
      if (isTauri) {
        const payloadItems: CustomerOrderItemInput[] = orderFormItems.map((it) => ({
          productId: it.productId,
          quantity: it.quantityMillie,
          notes: it.notes.trim() ? it.notes.trim() : null,
        }));

        if (editingOrderId) {
          const updated = await ordersService.updateCustomerOrder({
            orderId: editingOrderId,
            customerId: orderFormCustomerId.trim() ? orderFormCustomerId.trim() : null,
            items: payloadItems,
            notes: orderFormNotes.trim() ? orderFormNotes.trim() : null,
          });
          setSelectedOrderDetail(updated);
          showNotification(`Order ${updated.orderNumber} updated successfully!`, "success");
        } else {
          const created = await ordersService.createCustomerOrder({
            customerId: orderFormCustomerId.trim() ? orderFormCustomerId.trim() : null,
            items: payloadItems,
            notes: orderFormNotes.trim() ? orderFormNotes.trim() : null,
          });
          setSelectedOrderId(created.id);
          setSelectedOrderDetail(created);
          showNotification(`Draft order ${created.orderNumber} created!`, "success");
        }
        setShowOrderModal(false);
        void loadCustomerOrders();
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to save order", "error");
    } finally {
      setSavingOrder(false);
    }
  };

  const handleCancelOrder = async (orderId: string) => {
    if (!window.confirm("Are you sure you want to cancel this order? This action cannot be undone.")) {
      return;
    }
    try {
      if (isTauri) {
        await ordersService.cancelCustomerOrder(orderId);
        showNotification("Order cancelled successfully.", "info");
        void loadCustomerOrders();
        void loadOrderDetail(orderId);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to cancel order", "error");
    }
  };

  const openConvertOrderModal = (order: CustomerOrderDetail) => {
    if (order.status !== "DRAFT") {
      showNotification("Only DRAFT orders can be converted to sales.", "error");
      return;
    }
    setConvertOrderTarget(order);
    setConvertSettlementMode(order.customerId ? "PAID" : "PAID");
    setConvertPaymentMethod("CASH");
    setShowConvertOrderModal(true);
  };

  const handlePrepareConversion = async () => {
    if (!convertOrderTarget) return;
    if (convertSettlementMode === "CREDIT" && !convertOrderTarget.customerId) {
      showNotification("Credit conversion requires a registered customer identity on the order.", "error");
      return;
    }
    setPreparingConversion(true);
    try {
      if (isTauri) {
        const quote = await ordersService.prepareOrderConversion({
          orderId: convertOrderTarget.id,
          settlementMode: convertSettlementMode,
          paymentMethod: convertSettlementMode === "PAID" ? convertPaymentMethod : null,
        });
        setPreparedOrderConversionQuote(quote);
        setShowConvertOrderModal(false);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to prepare order conversion quote", "error");
    } finally {
      setPreparingConversion(false);
    }
  };

  const handleConfirmConversion = async () => {
    if (!preparedOrderConversionQuote || confirmingConversion) return;
    const token = preparedOrderConversionQuote.preparationToken;
    if (activeConfirmTokensRef.current.has(token)) return;
    activeConfirmTokensRef.current.add(token);
    setConfirmingConversion(true);
    try {
      if (isTauri) {
        const receipt = await ordersService.confirmOrderConversion({
          preparationToken: token,
        });
        setCompletedSaleReceipt(receipt);
        setPreparedOrderConversionQuote(null);
        showNotification(`Order converted successfully! Invoice #${receipt.saleNumber}`, "success");
        void loadCustomerOrders();
        if (selectedOrderId) {
          void loadOrderDetail(selectedOrderId);
        }
        void loadInitialData();
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Order conversion failed", "error");
    } finally {
      activeConfirmTokensRef.current.delete(token);
      setConfirmingConversion(false);
    }
  };

  const filteredOrders = ordersSummary.filter((order) => {
    const matchesFilter = ordersFilter === "ALL" || order.status === ordersFilter;
    if (!matchesFilter) return false;
    if (!ordersSearchQuery.trim()) return true;
    const q = ordersSearchQuery.toLowerCase();
    return (
      order.orderNumber.toLowerCase().includes(q) ||
      (order.customerName && order.customerName.toLowerCase().includes(q)) ||
      (order.customerPhone && order.customerPhone.includes(q)) ||
      (order.notes && order.notes.toLowerCase().includes(q))
    );
  });

  // ==============================================================================================
  // BUILD 10: RETURNS & STOCK REVERSAL WORKFLOW HANDLERS
  // ==============================================================================================

  const loadReturnsData = useCallback(async (filterType?: ReturnType | null) => {
    setReturnsLoading(true);
    try {
      if (isTauri) {
        const data = await returnsService.getReturnsSummary(
          filterType === "CUSTOMER_RETURN" ? "CUSTOMER" : filterType === "SUPPLIER_RETURN" ? "SUPPLIER" : null
        );
        setReturnsSummary(data);
      }
    } catch (err: any) {
      console.error("Failed to load returns summary:", err);
      showNotification("Failed to load returns: " + (err?.toString() || ""), "error");
    } finally {
      setReturnsLoading(false);
    }
  }, [isTauri]);

  const loadReturnDetail = useCallback(async (returnId: string) => {
    setLoadingReturnDetail(true);
    try {
      if (isTauri) {
        const detail = await returnsService.getReturnDetail(returnId);
        setSelectedReturnDetail(detail);
      }
    } catch (err: any) {
      console.error("Failed to load return detail:", err);
      showNotification("Failed to load return details: " + (err?.toString() || ""), "error");
    } finally {
      setLoadingReturnDetail(false);
    }
  }, [isTauri]);

  const fetchReturnsFormData = async () => {
    try {
      if (isTauri) {
        const data = await returnsService.getReturnsFormData();
        setReturnsFormData(data);
        return data;
      }
    } catch (err: any) {
      console.error("Failed to load returns form data:", err);
      showNotification("Failed to load products/parties for returns: " + (err?.toString() || ""), "error");
    }
    return null;
  };

  // --- Customer Return Actions ---
  const openCustomerReturnModal = async () => {
    await fetchReturnsFormData();
    setCustReturnSaleId("");
    setCustReturnCustomerId("");
    setCustReturnItems([]);
    setCustReturnRefundMethod("CASH");
    setShowCustomerReturnModal(true);
  };

  const addCustomerReturnProduct = (productId: string) => {
    if (!returnsFormData) return;
    const selectedSale = custReturnSaleId
      ? returnsFormData.sales?.find((s) => s.id === custReturnSaleId)
      : undefined;
    const saleItem = selectedSale?.items.find((it) => it.productId === productId);
    const prod = returnsFormData.products.find((p) => p.id === productId);
    if (!prod && !saleItem) return;

    const unitPriceCents = saleItem ? saleItem.unitPriceCents : (prod?.sellingPriceCents ?? 0);
    const maxReturnable = saleItem ? saleItem.remainingReturnableQuantity : Number.MAX_SAFE_INTEGER;
    const pType = saleItem?.productType ?? prod!.productType;
    const pName = saleItem?.productName ?? prod!.name;
    const pUnit = saleItem?.unit ?? prod!.unit;
    const pStock = prod?.currentQuantity ?? 0;

    if (saleItem && maxReturnable <= 0) {
      showNotification(`All sold quantities of "${pName}" on ${selectedSale?.saleNumber} have already been returned.`, "error");
      return;
    }

    const existingIdx = custReturnItems.findIndex((i) => i.productId === productId);
    if (existingIdx >= 0) {
      const updated = [...custReturnItems];
      const it = updated[existingIdx]!;
      const step = it.productType === "LOOSE" ? 500 : 1000;
      if (saleItem && it.quantityMillie + step > maxReturnable) {
        showNotification(`Cannot exceed remaining returnable quantity (${formatStockWithUnit(maxReturnable, pUnit)})`, "error");
        return;
      }
      it.quantityMillie += step;
      it.quantityDisplay = (it.quantityMillie / 1000).toString();
      setCustReturnItems(updated);
    } else {
      const defaultStep = pType === "LOOSE" ? 500 : 1000;
      const initialQty = saleItem ? Math.min(defaultStep, maxReturnable) : defaultStep;
      setCustReturnItems([
        ...custReturnItems,
        {
          id: `cr_${Date.now()}_${Math.random().toString(36).substring(2, 7)}`,
          productId,
          productName: pName,
          productType: pType,
          unit: pUnit,
          quantityDisplay: (initialQty / 1000).toString(),
          quantityMillie: initialQty,
          unitPriceCents,
          availableStockMillie: saleItem ? maxReturnable : pStock,
        },
      ]);
    }
  };

  const handleCustomerReturnQtyChange = (itemId: string, val: string) => {
    const updated = custReturnItems.map((item) => {
      if (item.id !== itemId) return item;
      const num = parseFloat(val);
      const millie = isNaN(num) || num < 0 ? 0 : Math.round(num * 1000);
      return {
        ...item,
        quantityDisplay: val,
        quantityMillie: millie,
      };
    });
    setCustReturnItems(updated);
  };

  const removeCustomerReturnItem = (itemId: string) => {
    setCustReturnItems(custReturnItems.filter((i) => i.id !== itemId));
  };

  const handlePrepareCustomerReturn = async () => {
    if (custReturnItems.length === 0) {
      showNotification("Please add at least one product to return.", "error");
      return;
    }
    for (const item of custReturnItems) {
      if (item.quantityMillie <= 0) {
        showNotification(`Quantity for ${item.productName} must be greater than zero.`, "error");
        return;
      }
      if (custReturnSaleId && item.quantityMillie > item.availableStockMillie) {
        showNotification(
          `Return quantity for "${item.productName}" exceeds remaining returnable quantity (${formatStockWithUnit(item.availableStockMillie, item.unit)}).`,
          "error"
        );
        return;
      }
    }

    setPreparingCustReturn(true);
    try {
      if (isTauri) {
        const input: PrepareCustomerReturnIpcInput = {
          customerId: custReturnCustomerId.trim() ? custReturnCustomerId : null,
          referenceSaleId: custReturnSaleId.trim() ? custReturnSaleId : null,
          items: custReturnItems.map((it) => ({
            productId: it.productId,
            quantity: it.quantityMillie,
          })),
          reason: "Customer goods return",
          refundPaymentMethod: custReturnRefundMethod,
        };
        const quote = await returnsService.prepareCustomerReturn(input);
        setPreparedCustomerReturnQuote(quote);
        setShowCustomerReturnModal(false);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to prepare customer return", "error");
    } finally {
      setPreparingCustReturn(false);
    }
  };

  const handleConfirmCustomerReturn = async () => {
    if (!preparedCustomerReturnQuote || confirmingCustReturn) return;
    const token = preparedCustomerReturnQuote.preparationToken;
    if (activeConfirmTokensRef.current.has(token)) return;
    activeConfirmTokensRef.current.add(token);
    setConfirmingCustReturn(true);
    try {
      if (isTauri) {
        const receipt = await returnsService.confirmCustomerReturn({
          preparationToken: token,
        });
        setCompletedCustomerReturnReceipt(receipt);
        setPreparedCustomerReturnQuote(null);
        showNotification(`Customer return confirmed! Receipt #${receipt.returnNumber}`, "success");
        void loadReturnsData(returnsFilter === "ALL" ? null : returnsFilter);
        void fetchReturnsFormData();
        void loadInitialData();
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Customer return confirmation failed", "error");
    } finally {
      activeConfirmTokensRef.current.delete(token);
      setConfirmingCustReturn(false);
    }
  };

  // --- Supplier Return Actions ---
  const openSupplierReturnModal = async () => {
    const data = await fetchReturnsFormData();
    if (data && data.suppliers.length > 0) {
      setSuppReturnSupplierId(data.suppliers[0]!.id);
    } else {
      setSuppReturnSupplierId("");
    }
    setSuppReturnPurchaseId("");
    setSuppReturnItems([]);
    setSuppReturnReason("");
    setShowSupplierReturnModal(true);
  };

  const addSupplierReturnProduct = (productId: string) => {
    if (!returnsFormData) return;
    const selectedPurchase = suppReturnPurchaseId
      ? returnsFormData.purchases?.find((pur) => pur.id === suppReturnPurchaseId)
      : undefined;
    const purItem = selectedPurchase?.items.find((it) => it.productId === productId);
    const prod = returnsFormData.products.find((p) => p.id === productId);
    if (!prod && !purItem) return;

    const currentStock = prod?.currentQuantity ?? 0;
    const pName = purItem?.productName ?? prod!.name;
    const pType = purItem?.productType ?? prod!.productType;
    const pUnit = purItem?.unit ?? prod!.unit;
    const unitCostCents = purItem ? purItem.unitPriceCents : (prod?.costPriceCents ?? 0);

    if (currentStock <= 0) {
      showNotification(`"${pName}" has zero inventory stock. Cannot return to supplier.`, "error");
      return;
    }

    const maxEligible = purItem
      ? Math.min(currentStock, purItem.remainingReturnableQuantity)
      : currentStock;
    if (purItem && purItem.remainingReturnableQuantity <= 0) {
      showNotification(`All purchased quantities of "${pName}" on ${selectedPurchase?.purchaseNumber} have already been returned.`, "error");
      return;
    }

    const existingIdx = suppReturnItems.findIndex((i) => i.productId === productId);
    if (existingIdx >= 0) {
      const updated = [...suppReturnItems];
      const it = updated[existingIdx]!;
      const step = it.productType === "LOOSE" ? 500 : 1000;
      if (it.quantityMillie + step > maxEligible) {
        showNotification(`Cannot exceed eligible stock (${formatStockWithUnit(maxEligible, pUnit)})`, "error");
        return;
      }
      it.quantityMillie += step;
      it.quantityDisplay = (it.quantityMillie / 1000).toString();
      setSuppReturnItems(updated);
    } else {
      const initialQty = Math.min(maxEligible, pType === "LOOSE" ? 500 : 1000);
      setSuppReturnItems([
        ...suppReturnItems,
        {
          id: `sr_${Date.now()}_${Math.random().toString(36).substring(2, 7)}`,
          productId,
          productName: pName,
          productType: pType,
          unit: pUnit,
          quantityDisplay: (initialQty / 1000).toString(),
          quantityMillie: initialQty,
          unitPriceCents: unitCostCents,
          availableStockMillie: maxEligible,
        },
      ]);
    }
  };

  const handleSupplierReturnQtyChange = (itemId: string, val: string) => {
    const updated = suppReturnItems.map((item) => {
      if (item.id !== itemId) return item;
      const num = parseFloat(val);
      const millie = isNaN(num) || num < 0 ? 0 : Math.round(num * 1000);
      return {
        ...item,
        quantityDisplay: val,
        quantityMillie: millie,
      };
    });
    setSuppReturnItems(updated);
  };

  const removeSupplierReturnItem = (itemId: string) => {
    setSuppReturnItems(suppReturnItems.filter((i) => i.id !== itemId));
  };

  const handlePrepareSupplierReturn = async () => {
    if (!suppReturnSupplierId) {
      showNotification("Please select a supplier.", "error");
      return;
    }
    if (suppReturnItems.length === 0) {
      showNotification("Please add at least one product to return to the supplier.", "error");
      return;
    }
    for (const item of suppReturnItems) {
      if (item.quantityMillie <= 0) {
        showNotification(`Quantity for ${item.productName} must be greater than zero.`, "error");
        return;
      }
      if (item.quantityMillie > item.availableStockMillie) {
        showNotification(`Requested return for "${item.productName}" exceeds available inventory (${formatStockWithUnit(item.availableStockMillie, item.unit)}).`, "error");
        return;
      }
    }

    setPreparingSuppReturn(true);
    try {
      if (isTauri) {
        const input: PrepareSupplierReturnIpcInput = {
          supplierId: suppReturnSupplierId,
          referencePurchaseId: suppReturnPurchaseId.trim() ? suppReturnPurchaseId : null,
          items: suppReturnItems.map((it) => ({
            productId: it.productId,
            quantity: it.quantityMillie,
          })),
          reason: suppReturnReason.trim() ? suppReturnReason.trim() : "Supplier goods return",
        };
        const quote = await returnsService.prepareSupplierReturn(input);
        setPreparedSupplierReturnQuote(quote);
        setShowSupplierReturnModal(false);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to prepare supplier return", "error");
    } finally {
      setPreparingSuppReturn(false);
    }
  };

  const handleConfirmSupplierReturn = async () => {
    if (!preparedSupplierReturnQuote || confirmingSuppReturn) return;
    const token = preparedSupplierReturnQuote.preparationToken;
    if (activeConfirmTokensRef.current.has(token)) return;
    activeConfirmTokensRef.current.add(token);
    setConfirmingSuppReturn(true);
    try {
      if (isTauri) {
        const receipt = await returnsService.confirmSupplierReturn({
          preparationToken: token,
        });
        setCompletedSupplierReturnReceipt(receipt);
        setPreparedSupplierReturnQuote(null);
        showNotification(`Supplier return confirmed! Receipt #${receipt.returnNumber}`, "success");
        void loadReturnsData(returnsFilter === "ALL" ? null : returnsFilter);
        void fetchReturnsFormData();
        void loadInitialData();
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Supplier return confirmation failed", "error");
    } finally {
      activeConfirmTokensRef.current.delete(token);
      setConfirmingSuppReturn(false);
    }
  };

  const filteredReturns = returnsSummary.filter((ret) => {
    const matchesFilter = returnsFilter === "ALL" || ret.returnType === returnsFilter;
    if (!matchesFilter) return false;
    if (!returnsSearchQuery.trim()) return true;
    const q = returnsSearchQuery.toLowerCase();
    return (
      ret.returnNumber.toLowerCase().includes(q) ||
      (ret.counterpartyName && ret.counterpartyName.toLowerCase().includes(q)) ||
      (ret.reason && ret.reason.toLowerCase().includes(q))
    );
  });

  // ==============================================================================================
  // BUILD 11: STOCK CORRECTIONS HANDLERS
  // ==============================================================================================

  const loadCorrectionsData = useCallback(async () => {
    setLoadingCorrections(true);
    try {
      if (isTauri) {
        const formData = await stockCorrectionsService.getStockCorrectionsFormData();
        setCorrectionProducts(formData.products);
        const summary = await stockCorrectionsService.getStockCorrectionsSummary();
        setCorrectionHistory(summary.corrections);
      }
    } catch (err: any) {
      showNotification(`Failed to load corrections: ${String(err)}`, "error");
    } finally {
      setLoadingCorrections(false);
    }
  }, [isTauri]);

  const handlePrepareStockCorrection = async () => {
    if (!selectedCorrectionProductId) {
      showNotification("Please select a product for stock adjustment", "error");
      return;
    }
    const product = correctionProducts.find((p) => p.id === selectedCorrectionProductId);
    if (!product) {
      showNotification("Selected product not found", "error");
      return;
    }

    let deltaMillie = 0;
    if (adjustmentMode === "PHYSICAL_COUNT") {
      if (!physicalCountInput.trim() || isNaN(Number(physicalCountInput)) || Number(physicalCountInput) < 0) {
        showNotification("Please enter a valid non-negative physical count", "error");
        return;
      }
      const targetMillie = Math.round(Number(physicalCountInput) * 1000);
      deltaMillie = targetMillie - product.currentQuantity;
    } else {
      if (!manualDeltaInput.trim() || isNaN(Number(manualDeltaInput)) || Number(manualDeltaInput) === 0) {
        showNotification("Please enter a non-zero adjustment delta", "error");
        return;
      }
      deltaMillie = Math.round(Number(manualDeltaInput) * 1000);
    }

    if (deltaMillie === 0) {
      showNotification("Physical count matches current inventory. No adjustment delta required.", "info");
      return;
    }

    if (product.currentQuantity + deltaMillie < 0) {
      showNotification(
        `Adjustment would cause negative inventory (${formatStockWithUnit(product.currentQuantity + deltaMillie, product.unit)}). Minimum possible stock is 0.`,
        "error"
      );
      return;
    }

    if (!correctionNote.trim()) {
      showNotification("An audit note explaining the discrepancy is required", "error");
      return;
    }

    setPreparingCorrection(true);
    try {
      if (isTauri) {
        const payload: PrepareStockCorrectionIpcInput = {
          productId: selectedCorrectionProductId,
          quantityChange: deltaMillie,
          reason: correctionReason,
          note: correctionNote.trim(),
        };
        const quote = await stockCorrectionsService.prepareStockCorrection(payload);
        setPreparedCorrectionQuote(quote);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Stock correction preparation failed", "error");
    } finally {
      setPreparingCorrection(false);
    }
  };

  const handleConfirmStockCorrection = async () => {
    if (!preparedCorrectionQuote || confirmingCorrection) return;
    const token = preparedCorrectionQuote.preparationToken;
    if (activeConfirmTokensRef.current.has(token)) return;
    activeConfirmTokensRef.current.add(token);
    setConfirmingCorrection(true);
    try {
      if (isTauri) {
        const payload: ConfirmStockCorrectionIpcInput = {
          preparationToken: token,
        };
        const receipt = await stockCorrectionsService.confirmStockCorrection(payload);
        setCompletedCorrectionReceipt(receipt);
        setPreparedCorrectionQuote(null);
        setSelectedCorrectionProductId("");
        setPhysicalCountInput("");
        setManualDeltaInput("");
        setCorrectionNote("");
        showNotification(`Stock adjustment committed! Receipt #${receipt.correctionId.slice(0, 16)}`, "success");
        void loadCorrectionsData();
        void loadInitialData();
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Stock correction confirmation failed", "error");
    } finally {
      activeConfirmTokensRef.current.delete(token);
      setConfirmingCorrection(false);
    }
  };

  const filteredCorrectionHistory = correctionHistory.filter((c) => {
    if (!correctionsSearchQuery.trim()) return true;
    const q = correctionsSearchQuery.toLowerCase();
    return (
      c.productName.toLowerCase().includes(q) ||
      c.reason.toLowerCase().includes(q) ||
      c.note.toLowerCase().includes(q) ||
      c.adminUsername.toLowerCase().includes(q)
    );
  });

  // ==============================================================================================
  // BUILD 12: OFFLINE SYNC & BACKUP HANDLERS
  // ==============================================================================================

  const loadBackupStatus = useCallback(async () => {
    setLoadingBackups(true);
    try {
      if (isTauri) {
        const res = await backupService.getBackupStatus();
        setBackupSettings(res.settings);
        setBackupsList(res.backups);
      }
    } catch (err: any) {
      showNotification(`Failed to load backups: ${String(err)}`, "error");
    } finally {
      setLoadingBackups(false);
    }
  }, [isTauri]);

  const handleToggleAutoBackup = async (newEnabled: boolean) => {
    setTogglingAutoBackup(true);
    try {
      if (isTauri) {
        const updated = await backupService.toggleAutoBackup({ enabled: newEnabled });
        setBackupSettings(updated);
        showNotification(
          `Auto-backup ${updated.autoBackupEnabled ? "enabled (retains 7 latest backups)" : "disabled"}`,
          "success"
        );
      } else {
        setBackupSettings((prev) => (prev ? { ...prev, autoBackupEnabled: newEnabled } : null));
        showNotification(`Auto-backup ${newEnabled ? "enabled" : "disabled"} (preview)`, "info");
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to update auto backup setting", "error");
    } finally {
      setTogglingAutoBackup(false);
    }
  };

  const handleCreateManualBackup = async () => {
    setCreatingBackup(true);
    try {
      if (isTauri) {
        const meta = await backupService.createManualBackup({
          note: manualBackupNote.trim() || undefined,
        });
        showNotification(`Manual backup snapshot created: ${meta.fileName}`, "success");
        setShowCreateBackupModal(false);
        setManualBackupNote("");
        void loadBackupStatus();
      } else {
        showNotification("Manual backup simulated in preview mode", "success");
        setShowCreateBackupModal(false);
        setManualBackupNote("");
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to create manual backup", "error");
    } finally {
      setCreatingBackup(false);
    }
  };

  const handleValidateBackup = async (backup: BackupMetadata) => {
    setSelectedBackupForAction(backup);
    setValidatingBackup(true);
    setValidationReport(null);
    setShowValidationModal(true);
    try {
      if (isTauri) {
        const report = await backupService.validateBackup({
          fileName: backup.fileName,
        });
        setValidationReport(report);
      } else {
        setValidationReport({
          isValid: true,
          manifest: null,
          integrityCheckPassed: true,
          foreignKeyCheckPassed: true,
          schemaTablesPassed: true,
          businessInvariantsPassed: true,
          tablesFound: ["businesses", "users", "products", "inventory", "sales", "audit_logs"],
          compatibilityStatus: "COMPATIBLE",
          errors: [],
        });
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Backup validation failed", "error");
    } finally {
      setValidatingBackup(false);
    }
  };

  const handleOpenRestoreModal = async (backup: BackupMetadata) => {
    setRestoreCandidate(backup);
    setRestoreConfirmedCheck(false);
    setShowRestoreModal(true);
    setLoadingRestoreValidation(true);
    setRestoreValidationReport(null);
    try {
      if (isTauri) {
        const report = await backupService.validateBackup({
          fileName: backup.fileName,
        });
        setRestoreValidationReport(report);
      } else {
        setRestoreValidationReport({
          isValid: true,
          manifest: null,
          integrityCheckPassed: true,
          foreignKeyCheckPassed: true,
          schemaTablesPassed: true,
          businessInvariantsPassed: true,
          tablesFound: ["businesses", "users", "products", "inventory", "sales", "audit_logs"],
          compatibilityStatus: "COMPATIBLE",
          errors: [],
        });
      }
    } catch (err: any) {
      showNotification(`Pre-restore validation error: ${String(err)}`, "error");
    } finally {
      setLoadingRestoreValidation(false);
    }
  };

  const formatBackupTimestamp = (raw?: string | null): string => {
    if (!raw) return "—";
    const d = new Date(raw);
    return Number.isNaN(d.getTime()) ? raw : d.toLocaleString();
  };

  const handleExportBackup = async (backup: BackupMetadata) => {
    if (currentUser?.role !== "ADMIN") {
      showNotification("Only an Admin can export backups", "error");
      return;
    }
    setExportingBackupFile(backup.fileName);
    try {
      if (!isTauri) {
        showNotification("Backup export simulated in preview mode", "info");
        return;
      }
      const exported = await backupService.exportBackup({ fileName: backup.fileName });
      const outcome = await exportBackupExternally(exported.fileName, exported.contentJson);
      if (outcome.status === "SAVED") {
        showNotification(
          `Backup saved & verified: ${outcome.fileName} (Archive SHA-256: ${outcome.archiveSha256.slice(0, 12)}...)`,
          "success"
        );
      } else if (outcome.status === "CANCELLED") {
        showNotification("Backup export cancelled. No external file was saved.", "info");
      } else if (outcome.status === "DOWNLOAD_INITIATED") {
        showNotification(
          `Download initiated for ${outcome.fileName}. Verify the file was saved in your Downloads folder.`,
          "info"
        );
      } else if (outcome.status === "PERMISSION_DENIED") {
        showNotification(`Export permission denied: ${outcome.error}`, "error");
      } else if (outcome.status === "INSUFFICIENT_STORAGE") {
        showNotification(`Export failed (insufficient storage): ${outcome.error}`, "error");
      } else if (outcome.status === "UNSUPPORTED") {
        showNotification(`External export unavailable: ${outcome.error}`, "error");
      } else {
        showNotification(`Export failed: ${outcome.error}`, "error");
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to export backup", "error");
    } finally {
      setExportingBackupFile(null);
    }
  };

  const handleImportBackupFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    if (currentUser?.role !== "ADMIN") {
      showNotification("Only an Admin can import backups", "error");
      return;
    }
    if (file.size === 0) {
      showNotification("Selected backup file is empty.", "error");
      return;
    }
    if (file.size > 100 * 1024 * 1024) {
      showNotification("Selected backup file exceeds the 100 MB limit.", "error");
      return;
    }
    setImportingBackup(true);
    try {
      const contentJson = await file.text();
      if (isTauri) {
        const imported = await backupService.importBackup({ contentJson });
        showNotification(`Backup imported & validated: ${imported.fileName}`, "success");
        await loadBackupStatus();
      } else {
        showNotification("Backup import simulated in preview mode", "info");
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to import backup archive", "error");
    } finally {
      setImportingBackup(false);
    }
  };

  const handleImportBackupClick = async () => {
    if (currentUser?.role !== "ADMIN") {
      showNotification("Only an Admin can import backups", "error");
      return;
    }
    setImportingBackup(true);
    try {
      const picked = await pickBackupExternally();
      if (picked.status === "CANCELLED") {
        showNotification("Backup import cancelled.", "info");
        return;
      }
      if (picked.status === "UNSUPPORTED") {
        setImportingBackup(false);
        backupImportInputRef.current?.click();
        return;
      }
      if (picked.status === "PERMISSION_DENIED" || picked.status === "FAILED") {
        showNotification(`Import failed: ${picked.error}`, "error");
        return;
      }
      if (isTauri) {
        const imported = await backupService.importBackup({ contentJson: picked.contentJson });
        showNotification(`Backup imported & validated: ${imported.fileName}`, "success");
        await loadBackupStatus();
      } else {
        showNotification("Backup import simulated in preview mode", "info");
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to import backup archive", "error");
    } finally {
      setImportingBackup(false);
    }
  };

  const handlePickRecoveryBackup = async () => {
    setLoadingRecoveryPreview(true);
    setRecoveryConfirmed(false);
    setRecoveryValidation(null);
    setRecoveryContentJson(null);
    setRecoveryFileName(null);
    setRecoveryArchiveSha256(null);
    try {
      const picked = await pickBackupExternally();
      if (picked.status === "CANCELLED") {
        showNotification("Store recovery cancelled.", "info");
        return;
      }
      if (picked.status === "UNSUPPORTED") {
        document.getElementById("onboarding-recovery-file-input")?.click();
        return;
      }
      if (picked.status === "PERMISSION_DENIED" || picked.status === "FAILED") {
        showNotification(`Unable to read backup: ${picked.error}`, "error");
        return;
      }
      const val = await backupService.validateRecoveryBackup({ contentJson: picked.contentJson });
      setRecoveryContentJson(picked.contentJson);
      setRecoveryFileName(picked.fileName);
      setRecoveryArchiveSha256(picked.archiveSha256);
      setRecoveryValidation(val);
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to validate selected backup archive", "error");
    } finally {
      setLoadingRecoveryPreview(false);
    }
  };

  const handleRecoveryFileInputFallback = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    if (file.size === 0) {
      showNotification("Selected backup file is empty.", "error");
      return;
    }
    setLoadingRecoveryPreview(true);
    setRecoveryConfirmed(false);
    try {
      const contentJson = await file.text();
      const val = await backupService.validateRecoveryBackup({ contentJson });
      setRecoveryContentJson(contentJson);
      setRecoveryFileName(file.name);
      setRecoveryArchiveSha256(null);
      setRecoveryValidation(val);
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to validate selected backup archive", "error");
    } finally {
      setLoadingRecoveryPreview(false);
    }
  };

  const handleConfirmFirstRunRecovery = async () => {
    if (!recoveryContentJson || !recoveryValidation?.isValid || !recoveryConfirmed) return;
    setRecoveringStore(true);
    try {
      const res = await backupService.recoverStoreFromBackup({ contentJson: recoveryContentJson });
      setRecoveryContentJson(null);
      setRecoveryFileName(null);
      setRecoveryArchiveSha256(null);
      setRecoveryValidation(null);
      setRecoveryConfirmed(false);
      setCurrentUser(null);
      setAuthState("UNAUTHENTICATED");
      showNotification(
        `Store recovered (${res.totalRecords} records). Sign in with your recovered administrator account.`,
        "success"
      );
    } catch (err: any) {
      showNotification(err?.toString() || "Store recovery failed.", "error");
    } finally {
      setRecoveringStore(false);
    }
  };

  const handleExecuteRestore = async () => {
    if (!restoreCandidate) return;
    if (!restoreConfirmedCheck) {
      showNotification("Please check the confirmation box to authorize database restoration", "error");
      return;
    }
    setRestoringBackup(true);
    try {
      if (isTauri) {
        const res = await backupService.restoreBackup({
          fileName: restoreCandidate.fileName,
        });
        try {
          localStorage.removeItem("merchant_session_token");
        } catch {
          // ignore storage errors
        }
        clearExpenseSession();
        clearReportsSession();
        clearBackupSession();
        setCurrentUser(null);
        setCurrentUserPermissions([]);
        setEmployeesList([]);
        setSelectedEmployeeId(null);
        setActiveTab("dashboard");
        setAuthState("UNAUTHENTICATED");
        setLoginPassword("");
        setSubscriptionGateStatus("CHECKING");
        setSubscriptionOverview(null);
        showNotification(
          `Database restored and verified (${res.totalRecords} records). Please sign in again to continue.`,
          "success"
        );
      } else {
        showNotification("Restore simulated in preview mode", "success");
        setShowRestoreModal(false);
        setRestoreCandidate(null);
        setRestoreConfirmedCheck(false);
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Database restoration failed. Active database preserved.", "error");
    } finally {
      setRestoringBackup(false);
    }
  };

  const filteredBackups = backupsList.filter((b) => {
    if (backupFilter === "MANUAL" && b.backupType !== "MANUAL") return false;
    if (backupFilter === "AUTO" && b.backupType !== "AUTO") return false;
    if (!backupSearchQuery.trim()) return true;
    const q = backupSearchQuery.toLowerCase();
    return (
      b.fileName.toLowerCase().includes(q) ||
      b.backupType.toLowerCase().includes(q) ||
      b.createdAt.toLowerCase().includes(q) ||
      b.checksumSha256.toLowerCase().includes(q)
    );
  });

  const renderImportLicenseModal = () =>
    showImportLicenseModal ? (
      <div className="modal-backdrop">
        <div className="modal-content" style={{ maxWidth: "560px", width: "90%" }}>
          <div className="modal-header">
            <h3 style={{ margin: 0, fontSize: "1.1rem" }}>Import Cryptographic License</h3>
            <button
              type="button"
              className="btn-icon"
              aria-label="Close modal"
              onClick={() => {
                setShowImportLicenseModal(false);
                setLicenseInputText("");
              }}
            >
              ✕
            </button>
          </div>
          <div className="modal-body" style={{ display: "flex", flexDirection: "column", gap: "1rem" }}>
            <p style={{ margin: 0, fontSize: "0.85rem", color: "var(--text-secondary)", lineHeight: 1.5 }}>
              Paste the signed JSON license grant or compact license token issued for this merchant account. The license will be verified offline using the embedded Ed25519 public key.
            </p>
            <textarea
              value={licenseInputText}
              onChange={(e) => setLicenseInputText(e.target.value)}
              placeholder='{"license_id":"lic_...","merchant_account_id":"...","signature":"..."}'
              rows={8}
              style={{
                width: "100%",
                fontFamily: "var(--font-mono)",
                fontSize: "0.8rem",
                padding: "0.75rem",
                borderRadius: "6px",
                border: "1px solid var(--border-medium)",
                background: "var(--bg-input)",
                color: "var(--text-primary)",
                resize: "vertical",
              }}
            />
          </div>
          <div className="modal-footer" style={{ display: "flex", justifyContent: "flex-end", gap: "0.6rem" }}>
            <button
              type="button"
              className="btn btn-secondary"
              disabled={isImportingLicense}
              onClick={() => {
                setShowImportLicenseModal(false);
                setLicenseInputText("");
              }}
            >
              Cancel
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={isImportingLicense || !licenseInputText.trim()}
              onClick={() => void handleImportLicense()}
            >
              {isImportingLicense ? "Verifying..." : "Verify & Activate License"}
            </button>
          </div>
        </div>
      </div>
    ) : null;

  // ==============================================================================================
  // RENDER UI
  // ==============================================================================================

  if (surfaceView === "control_center") {
    return (
      <ErrorBoundary
        scopeLabel="Platform Control Center"
        resetKeys={[surfaceView]}
        onReturnToSafeWorkspace={() => setSurfaceView("shop")}
        safeWorkspaceLabel="Return to Store Workspace"
      >
        <ControlCenterWorkspace onExitControlCenter={() => setSurfaceView("shop")} />
      </ErrorBoundary>
    );
  }

  if (surfaceView === "sync_dashboard") {
    return (
      <ErrorBoundary
        scopeLabel="Sync Dashboard"
        resetKeys={[surfaceView]}
        onReturnToSafeWorkspace={() => setSurfaceView("shop")}
        safeWorkspaceLabel="Return to Store Workspace"
      >
        <SyncDashboard onClose={() => setSurfaceView("shop")} />
      </ErrorBoundary>
    );
  }

  if (authState === "INITIALIZING") {
    return (
      <div className="viewport-container onboarding-center">
        <div className="ambient-grid" />
        <div className="onboarding-card" style={{ textAlign: "center", padding: "40px" }}>
          <div className="brand-logo-badge" style={{ margin: "0 auto 16px" }}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" style={{ width: 28, height: 28 }}>
              <path strokeLinecap="round" strokeLinejoin="round" d="M13 10V3L4 14h7v7l9-11h-7z" />
            </svg>
          </div>
          <div className="onboarding-title">Merchant OS</div>
          <div className="onboarding-subtitle">
            {authInitSlow
              ? "Local database initialization is taking longer than expected."
              : "Initializing sovereign database..."}
          </div>
          {authInitSlow && (
            <button
              id="init-retry-btn"
              type="button"
              className="onboarding-submit-btn"
              style={{ marginTop: "16px" }}
              onClick={() => {
                setAuthInitSlow(false);
                void checkAuthAndInit();
              }}
            >
              Retry Initialization
            </button>
          )}
        </div>
      </div>
    );
  }

  if (authState === "ERROR") {
    return (
      <div className="viewport-container onboarding-center">
        <div className="ambient-grid" />
        <div className="onboarding-card" style={{ maxWidth: "520px" }}>
          <div className="onboarding-header">
            <div className="onboarding-badge" style={{ background: "rgba(239, 68, 68, 0.15)", color: "var(--accent-rose)" }}>
              STARTUP ERROR
            </div>
            <h1 className="onboarding-title">Unable to Initialize Store</h1>
            <p className="onboarding-subtitle">
              Merchant OS could not verify the local database or authentication state. Access remains locked to protect store integrity.
            </p>
          </div>
          {authInitError && (
            <div className="onboarding-error-alert">
              <span>⚠️</span>
              <span>{authInitError}</span>
            </div>
          )}
          <button
            type="button"
            className="onboarding-submit-btn"
            onClick={() => {
              setAuthState("INITIALIZING");
              void checkAuthAndInit();
            }}
          >
            Retry Initialization
          </button>
        </div>
      </div>
    );
  }

  if (authState === "FIRST_RUN_ADMIN_SETUP") {
    return (
      <div className="viewport-container onboarding-center">
        <div className="ambient-grid" />
        <div className="onboarding-card">
          <div className="onboarding-header">
            <div className="onboarding-badge">WELCOME</div>
            <h1 className="onboarding-title">Set up Merchant OS</h1>
            <p className="onboarding-subtitle">Create the primary administrator account to secure your local store data.</p>
          </div>

          {adminSetupError && (
            <div className="onboarding-error-alert">
              <span>⚠️</span>
              <span>{adminSetupError}</span>
            </div>
          )}

          <form onSubmit={handleCreateInitialAdmin}>
            <div className="onboarding-field">
              <label htmlFor="admin-username">Admin Username</label>
              <input
                id="admin-username"
                type="text"
                value={adminUsername}
                onChange={(e) => setAdminUsername(e.target.value)}
                placeholder="e.g. admin"
                autoFocus
                disabled={creatingAdmin}
              />
            </div>

            <div className="onboarding-field">
              <label htmlFor="admin-password">Admin Password</label>
              <input
                id="admin-password"
                type="password"
                value={adminPassword}
                onChange={(e) => setAdminPassword(e.target.value)}
                placeholder="Enter secure password"
                disabled={creatingAdmin}
              />
            </div>

            <div className="onboarding-field">
              <label htmlFor="admin-confirm-password">Confirm Password</label>
              <input
                id="admin-confirm-password"
                type="password"
                value={adminConfirmPassword}
                onChange={(e) => setAdminConfirmPassword(e.target.value)}
                placeholder="Confirm password"
                disabled={creatingAdmin}
              />
            </div>

            <button
              type="submit"
              className="onboarding-submit-btn"
              disabled={creatingAdmin}
            >
              {creatingAdmin ? "Creating Admin..." : "Create Admin"}
            </button>
          </form>
          <div style={{ marginTop: "16px", paddingTop: "14px", borderTop: "1px solid var(--border-subtle)", textAlign: "center" }}>
            <input
              id="onboarding-recovery-file-input"
              type="file"
              accept=".mosbackup,.json,application/json"
              style={{ display: "none" }}
              onChange={(e) => void handleRecoveryFileInputFallback(e)}
            />
            <div style={{ fontSize: "0.78rem", color: "var(--text-muted)", marginBottom: "8px" }}>
              Replacing a device or restoring a saved backup?
            </div>
            <button
              id="onboarding-recover-backup-btn"
              type="button"
              className="btn btn-secondary"
              style={{ width: "100%", padding: "0.6rem 0.9rem", fontSize: "0.85rem" }}
              disabled={loadingRecoveryPreview || recoveringStore}
              onClick={() => void handlePickRecoveryBackup()}
            >
              {loadingRecoveryPreview ? "Inspecting Backup..." : "Recover Existing Store from Backup"}
            </button>
          </div>
          {recoveryValidation && (
            <div className="modal-backdrop">
              <div className="modal-card" style={{ maxWidth: "520px" }}>
                <div className="modal-header">
                  <h3 className="modal-title">Recover Store from Backup</h3>
                  <button
                    type="button"
                    className="modal-close"
                    onClick={() => {
                      setRecoveryValidation(null);
                      setRecoveryContentJson(null);
                      setRecoveryFileName(null);
                      setRecoveryArchiveSha256(null);
                      setRecoveryConfirmed(false);
                    }}
                  >
                    &times;
                  </button>
                </div>
                <div className="modal-body" style={{ display: "flex", flexDirection: "column", gap: "0.75rem" }}>
                  <div style={{ fontSize: "0.82rem", wordBreak: "break-all" }}>
                    <strong>File:</strong> <span className="font-mono">{recoveryFileName}</span>
                  </div>
                  {recoveryValidation.manifest && (
                    <div style={{ fontSize: "0.78rem", color: "var(--text-secondary)", lineHeight: 1.5 }}>
                      <div><strong>Business:</strong> {recoveryValidation.manifest.businessName}</div>
                      <div><strong>Captured:</strong> {formatBackupTimestamp(recoveryValidation.manifest.createdAt)} • {recoveryValidation.manifest.totalRecords} records</div>
                      <div style={{ wordBreak: "break-all" }}><strong>Embedded Snapshot SHA-256:</strong> <span className="font-mono">{recoveryValidation.manifest.checksumSha256}</span></div>
                      {recoveryArchiveSha256 && (
                        <div style={{ wordBreak: "break-all" }}><strong>Complete Archive SHA-256:</strong> <span className="font-mono">{recoveryArchiveSha256}</span></div>
                      )}
                    </div>
                  )}
                  <div style={{ fontSize: "0.78rem", fontWeight: 600, color: recoveryValidation.isValid ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                    {recoveryValidation.isValid
                      ? "✓ Backup archive validated (SQLite integrity, foreign keys, schema, admin invariant)."
                      : `✗ Invalid backup: ${recoveryValidation.errors.join("; ")}`}
                  </div>
                  <div style={{ fontSize: "0.72rem", color: "var(--text-muted)", padding: "0.55rem 0.7rem", borderRadius: "0.4rem", background: "rgba(245, 158, 11, 0.1)", border: "1px solid rgba(245, 158, 11, 0.25)" }}>
                    Security note: Backup archives contain sensitive store data (including hashed passwords). Base64 and SHA-256 verify integrity only — they are not encryption.
                  </div>
                  {recoveryValidation.isValid && (
                    <label style={{ display: "flex", alignItems: "flex-start", gap: "0.5rem", fontSize: "0.78rem", cursor: "pointer" }}>
                      <input
                        id="onboarding-recovery-confirm-check"
                        type="checkbox"
                        checked={recoveryConfirmed}
                        onChange={(e) => setRecoveryConfirmed(e.target.checked)}
                      />
                      <span>I confirm recovering this store onto this device and signing in with the recovered administrator account.</span>
                    </label>
                  )}
                </div>
                <div className="modal-footer" style={{ flexWrap: "wrap", gap: "0.5rem" }}>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    disabled={recoveringStore}
                    onClick={() => {
                      setRecoveryValidation(null);
                      setRecoveryContentJson(null);
                      setRecoveryFileName(null);
                      setRecoveryArchiveSha256(null);
                      setRecoveryConfirmed(false);
                    }}
                  >
                    Cancel
                  </button>
                  <button
                    id="onboarding-recovery-execute-btn"
                    type="button"
                    className="btn btn-primary"
                    disabled={!recoveryValidation.isValid || !recoveryConfirmed || recoveringStore}
                    onClick={() => void handleConfirmFirstRunRecovery()}
                  >
                    {recoveringStore ? "Recovering Store..." : "Recover Store & Continue"}
                  </button>
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    );
  }

  if (authState === "UNAUTHENTICATED") {
    return (
      <div className="viewport-container onboarding-center">
        <div className="ambient-grid" />
        <div className="onboarding-card">
          <div className="onboarding-header">
            <div className="onboarding-badge">MERCHANT OS</div>
            <h1 className="onboarding-title">Welcome</h1>
            <p className="onboarding-subtitle">Sign in to your merchant terminal.</p>
          </div>

          {/* Mode Switcher Tabs */}
          <div className="onboarding-nav-tabs">
            <button
              type="button"
              className={`onboarding-nav-tab ${loginMode === "otp" ? "active" : ""}`}
              onClick={() => {
                setLoginMode("otp");
                setLoginError(null);
                setOtpError(null);
              }}
            >
              📱 Mobile OTP
            </button>
            <button
              type="button"
              className={`onboarding-nav-tab ${loginMode === "password" ? "active" : ""}`}
              onClick={() => {
                setLoginMode("password");
                setLoginError(null);
                setOtpError(null);
              }}
            >
              🔑 Password
            </button>
          </div>

          {loginMode === "otp" ? (
            <div>
              {otpError && (
                <div className="onboarding-error-alert">
                  <span>⚠️</span>
                  <span>{otpError}</span>
                </div>
              )}
              {otpSuccessMsg && (
                <div className="onboarding-success-alert">
                  <span>✉️</span>
                  <span>{otpSuccessMsg}</span>
                </div>
              )}

              {otpStep === "mobile" ? (
                <form onSubmit={handleRequestOtp}>
                  <div className="onboarding-field">
                    <label htmlFor="login-mobile">Registered Mobile Number</label>
                    <input
                      id="login-mobile"
                      type="tel"
                      value={mobileInput}
                      onChange={(e) => setMobileInput(e.target.value)}
                      placeholder="+91 98765 43210"
                      autoFocus
                      disabled={otpLoading}
                    />
                    <small style={{ color: "#94a3b8", fontSize: "11px", marginTop: "4px", display: "block" }}>
                      Supports Indian 10-digit mobile or international format (+E.164).
                    </small>
                  </div>

                  <button
                    type="submit"
                    className="onboarding-submit-btn"
                    disabled={otpLoading || !mobileInput.trim()}
                  >
                    {otpLoading ? "Sending OTP..." : "Send Verification Code"}
                  </button>
                </form>
              ) : (
                <form onSubmit={handleVerifyOtp}>
                  <div className="onboarding-field">
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "6px" }}>
                      <label htmlFor="login-otp">6-Digit Code</label>
                      <button
                        type="button"
                        onClick={() => {
                          setOtpStep("mobile");
                          setOtpCodeInput("");
                          setOtpError(null);
                          setOtpSuccessMsg(null);
                        }}
                        style={{
                          background: "none",
                          border: "none",
                          color: "#2563eb",
                          fontSize: "12px",
                          cursor: "pointer",
                          padding: 0,
                          fontWeight: 500,
                        }}
                      >
                        Change Number
                      </button>
                    </div>
                    <input
                      id="login-otp"
                      type="text"
                      maxLength={6}
                      value={otpCodeInput}
                      onChange={(e) => setOtpCodeInput(e.target.value.replace(/\D/g, "").slice(0, 6))}
                      placeholder="• • • • • •"
                      className="otp-code-input"
                      autoFocus
                      disabled={otpLoading}
                      autoComplete="one-time-code"
                    />
                  </div>

                  <div className="onboarding-resend-row">
                    {otpCooldown > 0 ? (
                      <span style={{ color: "#94a3b8", fontSize: "12px" }}>
                        Resend code in {otpCooldown}s
                      </span>
                    ) : (
                      <button
                        type="button"
                        onClick={handleRequestOtp}
                        disabled={otpLoading}
                        style={{
                          background: "none",
                          border: "none",
                          color: "#2563eb",
                          fontSize: "12px",
                          cursor: "pointer",
                          padding: 0,
                          fontWeight: 600,
                        }}
                      >
                        Resend Code
                      </button>
                    )}
                  </div>

                  <button
                    type="submit"
                    className="onboarding-submit-btn"
                    disabled={otpLoading || otpCodeInput.trim().length !== 6}
                  >
                    {otpLoading ? "Verifying..." : "Verify & Sign In"}
                  </button>
                </form>
              )}
            </div>
          ) : (
            <div>
              {loginError && (
                <div className="onboarding-error-alert">
                  <span>⚠️</span>
                  <span>{loginError}</span>
                </div>
              )}

              <form onSubmit={handleLogin}>
                <div className="onboarding-field">
                  <label htmlFor="login-username">Username</label>
                  <input
                    id="login-username"
                    type="text"
                    value={loginUsername}
                    onChange={(e) => setLoginUsername(e.target.value)}
                    placeholder="Username"
                    autoFocus
                    disabled={loggingIn}
                  />
                </div>

                <div className="onboarding-field">
                  <label htmlFor="login-password">Password</label>
                  <input
                    id="login-password"
                    type="password"
                    value={loginPassword}
                    onChange={(e) => setLoginPassword(e.target.value)}
                    placeholder="Password"
                    disabled={loggingIn}
                  />
                </div>

                <button
                  type="submit"
                  className="onboarding-submit-btn"
                  disabled={loggingIn}
                >
                  {loggingIn ? "Signing In..." : "Sign In"}
                </button>
              </form>
            </div>
          )}

          <div style={{ marginTop: "16px", textAlign: "center" }}>
            <button
              type="button"
              onClick={() => setSurfaceView("control_center")}
              style={{
                background: "none",
                border: "none",
                color: "#94a3b8",
                fontSize: "12px",
                cursor: "pointer",
                textDecoration: "underline",
              }}
            >
              🛡️ Platform Control Center Access
            </button>
          </div>
        </div>
      </div>
    );
  }

  if (authState === "AUTHENTICATED" && showBusinessOnboarding) {
    return (
      <div className="viewport-container onboarding-center">
        <div className="ambient-grid" />
        <div className="onboarding-card">
          <div className="onboarding-header">
            <div className="onboarding-badge">STORE SETUP</div>
            <h1 className="onboarding-title">Business Profile</h1>
            <p className="onboarding-subtitle">Configure your store details for invoices, inventory, and local operations.</p>
          </div>

          {bizProfileError && (
            <div className="onboarding-error-alert">
              <span>⚠️</span>
              <span>{bizProfileError}</span>
            </div>
          )}

          <form onSubmit={handleSaveBusinessProfile}>
            <div className="onboarding-field">
              <label htmlFor="biz-name">Shop / Business Name</label>
              <input
                id="biz-name"
                type="text"
                value={bizName}
                onChange={(e) => setBizName(e.target.value)}
                placeholder="e.g. Bharat Kirana & General Store"
                autoFocus
                disabled={savingBizProfile}
              />
            </div>

            <div className="onboarding-field">
              <label htmlFor="biz-phone">Phone Number</label>
              <input
                id="biz-phone"
                type="text"
                value={bizPhone}
                onChange={(e) => setBizPhone(e.target.value)}
                placeholder="e.g. +91 98765 43210"
                disabled={savingBizProfile}
              />
            </div>

            <div className="onboarding-field">
              <label htmlFor="biz-address">Address</label>
              <input
                id="biz-address"
                type="text"
                value={bizAddress}
                onChange={(e) => setBizAddress(e.target.value)}
                placeholder="e.g. Shop 4, Market Complex, Delhi"
                disabled={savingBizProfile}
              />
            </div>

            <button
              id="save-biz-profile-btn"
              type="submit"
              className="onboarding-submit-btn"
              disabled={savingBizProfile}
            >
              {savingBizProfile ? "Saving Profile..." : "Save Business Profile"}
            </button>
          </form>
        </div>
      </div>
    );
  }

  // --- TASK 2: Mandatory Subscription Selection Onboarding Gate ---
  if (authState === "AUTHENTICATED" && !showBusinessOnboarding && subscriptionGateStatus !== "UNLOCKED") {
    const isEmployee = currentUser?.role === "EMPLOYEE";
    const isExpired = subscriptionGateStatus === "EXPIRED";
    const isGateError = subscriptionGateStatus === "ERROR";
    const isTrialEligible = subscriptionOverview?.isTrialEligible !== false;

    return (
      <div className="viewport-container onboarding-center" style={{ minHeight: "100vh", overflowY: "auto", padding: "2rem 1rem" }}>
        <div className="ambient-grid" />
        <div className="onboarding-card" style={{ maxWidth: "820px", width: "100%", margin: "auto" }}>

          <div className="onboarding-header" style={{ marginBottom: "1.5rem" }}>
            <div className="onboarding-badge" style={{ background: (isExpired || isGateError) ? "rgba(239, 68, 68, 0.15)" : "rgba(16, 185, 129, 0.15)", color: (isExpired || isGateError) ? "var(--accent-rose)" : "var(--accent-emerald)" }}>
              {isGateError ? "VERIFICATION ERROR" : isExpired ? "SUBSCRIPTION EXPIRED" : "STEP 3 OF 3: SUBSCRIPTION MANDATORY"}
            </div>
            <h1 className="onboarding-title" style={{ fontSize: "1.6rem", marginTop: "0.5rem" }}>
              {isGateError ? "Unable to Verify Store License" : isExpired ? "Renew Store Subscription" : "Choose Your Store Plan"}
            </h1>
            <p className="onboarding-subtitle" style={{ maxWidth: "600px", margin: "0.5rem auto 0" }}>
              {isGateError
                ? "A local database or backend error prevented entitlement verification. Resolve or retry verification below to continue safely."
                : isExpired
                  ? "Your active subscription period has concluded. Select an available plan, activate the Free offline tier, or import an authorized license to restore store operations."
                  : "A plan or evaluation trial selection is required before accessing the Merchant OS terminal dashboard. Choose your preferred plan below to complete store onboarding."}
            </p>
          </div>

          {onboardingSubError && (
            <div className="onboarding-error-alert" style={{ marginBottom: "1.25rem" }}>
              <span>⚠️</span>
              <span>{onboardingSubError}</span>
            </div>
          )}

          {isGateError ? (
            <div style={{ textAlign: "center", padding: "1.5rem", background: "var(--bg-secondary)", borderRadius: "8px", border: "1px solid var(--border-subtle)", display: "flex", justifyContent: "center", gap: "0.75rem", flexWrap: "wrap" }}>
              <button
                type="button"
                className="btn btn-primary"
                disabled={loadingSubscription}
                onClick={() => void evaluateSubscriptionGate()}
                style={{ padding: "0.65rem 1.5rem", fontWeight: 600 }}
              >
                {loadingSubscription ? "Retrying..." : "Retry Verification"}
              </button>
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => void handleLogout()}
                style={{ padding: "0.65rem 1.5rem" }}
              >
                Sign Out
              </button>
            </div>
          ) : isEmployee ? (
            <div style={{ textAlign: "center", padding: "2rem 1.5rem", background: "var(--bg-secondary)", borderRadius: "8px", border: "1px solid var(--border-subtle)" }}>
              <div style={{ fontSize: "2.5rem", marginBottom: "0.75rem" }}>🔒</div>
              <h3 style={{ margin: "0 0 0.5rem 0", color: "var(--text-primary)" }}>Terminal Access Restricted</h3>
              <p style={{ margin: "0 0 1.5rem 0", color: "var(--text-secondary)", fontSize: "0.9rem", lineHeight: 1.5 }}>
                Your merchant account currently requires active subscription selection or renewal.
                As an employee, subscription management is reserved for the store administrator or business owner.
                Please contact your store owner to complete plan selection.
              </p>
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => void handleLogout()}
                style={{ padding: "0.6rem 1.5rem", fontSize: "0.9rem" }}
              >
                Sign Out & Switch Account
              </button>
            </div>
          ) : (
            <div>
              {/* Store Summary Banner */}
              <div style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                padding: "0.75rem 1rem",
                background: "var(--bg-secondary)",
                borderRadius: "6px",
                border: "1px solid var(--border-subtle)",
                marginBottom: "1.5rem",
                fontSize: "0.85rem",
              }}>
                <div>
                  <span style={{ color: "var(--text-secondary)" }}>Configured Store: </span>
                  <span style={{ fontWeight: 600, color: "var(--text-primary)" }}>{businessProfile?.name || "Local Retail Store"}</span>
                </div>
                <div>
                  <span style={{ color: "var(--text-secondary)" }}>Administrator: </span>
                  <span style={{ fontWeight: 600, color: "var(--text-primary)" }}>{currentUser?.username || "Admin"}</span>
                </div>
              </div>

              {/* Plans Grid */}
              <div style={{
                display: "grid",
                gridTemplateColumns: "repeat(auto-fit, minmax(230px, 1fr))",
                gap: "1.25rem",
                marginBottom: "1.5rem",
              }}>
                {/* 1. Free Sovereign Plan */}
                <div style={{
                  background: "var(--bg-secondary)",
                  border: "1px solid var(--border-subtle)",
                  borderRadius: "8px",
                  padding: "1.25rem",
                  display: "flex",
                  flexDirection: "column",
                  justifyContent: "space-between",
                }}>
                  <div>
                    <div style={{ fontSize: "0.75rem", fontWeight: 700, color: "var(--text-secondary)", textTransform: "uppercase", letterSpacing: "0.05em" }}>
                      SOVEREIGN CORE
                    </div>
                    <h3 style={{ margin: "0.3rem 0 0.5rem", fontSize: "1.2rem", color: "var(--text-primary)" }}>Free Plan</h3>
                    <div style={{ fontSize: "1.4rem", fontWeight: 700, color: "var(--accent-emerald)", marginBottom: "0.75rem" }}>
                      ₹0 <span style={{ fontSize: "0.8rem", fontWeight: 400, color: "var(--text-secondary)" }}>/ Forever</span>
                    </div>
                    <ul style={{ margin: "0 0 1.25rem 0", paddingLeft: "1.1rem", fontSize: "0.82rem", color: "var(--text-secondary)", lineHeight: 1.6 }}>
                      <li>Full sovereign offline POS</li>
                      <li>Local inventory & catalog</li>
                      <li>Customer ledger & credit</li>
                      <li>Local encrypted backups</li>
                    </ul>
                  </div>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    disabled={isActivatingOnboardingSub}
                    onClick={() => void handleOnboardingActivatePlan("FREE")}
                    style={{ width: "100%", padding: "0.65rem", fontWeight: 600 }}
                  >
                    {isActivatingOnboardingSub ? "Activating..." : "Activate Free Tier"}
                  </button>
                </div>

                {/* 2. 14-Day Free Trial (Recommended) */}
                <div style={{
                  background: "linear-gradient(180deg, rgba(16, 185, 129, 0.08) 0%, var(--bg-secondary) 100%)",
                  border: "2px solid var(--accent-emerald)",
                  borderRadius: "8px",
                  padding: "1.25rem",
                  display: "flex",
                  flexDirection: "column",
                  justifyContent: "space-between",
                  position: "relative",
                }}>
                  <div style={{
                    position: "absolute",
                    top: "-11px",
                    right: "12px",
                    background: "var(--accent-emerald)",
                    color: "#0f172a",
                    fontWeight: 800,
                    fontSize: "0.7rem",
                    padding: "2px 8px",
                    borderRadius: "4px",
                    letterSpacing: "0.05em",
                    textTransform: "uppercase",
                  }}>
                    RECOMMENDED
                  </div>
                  <div>
                    <div style={{ fontSize: "0.75rem", fontWeight: 700, color: "var(--accent-emerald)", textTransform: "uppercase", letterSpacing: "0.05em" }}>
                      FULL ACCESS EVALUATION
                    </div>
                    <h3 style={{ margin: "0.3rem 0 0.5rem", fontSize: "1.2rem", color: "var(--text-primary)" }}>14-Day Free Trial</h3>
                    <div style={{ fontSize: "1.4rem", fontWeight: 700, color: "var(--text-primary)", marginBottom: "0.75rem" }}>
                      Free <span style={{ fontSize: "0.8rem", fontWeight: 400, color: "var(--text-secondary)" }}>/ 14 Days</span>
                    </div>
                    <ul style={{ margin: "0 0 1.25rem 0", paddingLeft: "1.1rem", fontSize: "0.82rem", color: "var(--text-secondary)", lineHeight: 1.6 }}>
                      <li>Everything in Free tier</li>
                      <li>Multi-device terminal pairing</li>
                      <li>Offline cloud sync engine</li>
                      <li>No payment method required</li>
                    </ul>
                  </div>
                  {isTrialEligible ? (
                    <button
                      type="button"
                      className="btn btn-primary"
                      disabled={isActivatingOnboardingSub}
                      onClick={() => void handleOnboardingActivatePlan("TRIAL")}
                      style={{ width: "100%", padding: "0.65rem", fontWeight: 600 }}
                    >
                      {isActivatingOnboardingSub ? "Starting Trial..." : "🚀 Start 14-Day Free Trial"}
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="btn btn-secondary"
                      disabled
                      style={{ width: "100%", padding: "0.65rem", opacity: 0.6 }}
                    >
                      Trial Already Utilized
                    </button>
                  )}
                </div>

                {/* 3. Professional Commercial Tier */}
                <div style={{
                  background: "var(--bg-secondary)",
                  border: "1px solid var(--border-subtle)",
                  borderRadius: "8px",
                  padding: "1.25rem",
                  display: "flex",
                  flexDirection: "column",
                  justifyContent: "space-between",
                }}>
                  <div>
                    <div style={{ fontSize: "0.75rem", fontWeight: 700, color: "var(--text-secondary)", textTransform: "uppercase", letterSpacing: "0.05em" }}>
                      HIGH-THROUGHPUT
                    </div>
                    <h3 style={{ margin: "0.3rem 0 0.5rem", fontSize: "1.2rem", color: "var(--text-primary)" }}>Pro Plan</h3>
                    <div style={{ fontSize: "1.4rem", fontWeight: 700, color: "var(--text-primary)", marginBottom: "0.75rem" }}>
                      ₹999 <span style={{ fontSize: "0.8rem", fontWeight: 400, color: "var(--text-secondary)" }}>/ Month</span>
                    </div>
                    <ul style={{ margin: "0 0 1.25rem 0", paddingLeft: "1.1rem", fontSize: "0.82rem", color: "var(--text-secondary)", lineHeight: 1.6 }}>
                      <li>Advanced stock intelligence</li>
                      <li>Multi-workstation sync</li>
                      <li>Control Center access</li>
                      <li>Priority cloud backups</li>
                    </ul>
                  </div>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    disabled={isActivatingOnboardingSub}
                    onClick={() => void handleOnboardingActivatePlan("PRO")}
                    style={{ width: "100%", padding: "0.65rem" }}
                  >
                    Select Pro Plan
                  </button>
                </div>
              </div>

              {/* License Import and Alternate Options */}
              <div style={{
                textAlign: "center",
                padding: "0.75rem",
                borderTop: "1px solid var(--border-subtle)",
                fontSize: "0.85rem",
                color: "var(--text-secondary)",
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                flexWrap: "wrap",
                gap: "0.75rem",
              }}>
                <div>
                  Already have a cryptographically signed license?{" "}
                  <button
                    type="button"
                    onClick={() => setShowImportLicenseModal(true)}
                    style={{ background: "none", border: "none", color: "var(--accent-emerald)", cursor: "pointer", fontWeight: 600, textDecoration: "underline" }}
                  >
                    Import License Key
                  </button>
                </div>
                <button
                  type="button"
                  onClick={() => void handleLogout()}
                  style={{ background: "none", border: "none", color: "var(--text-secondary)", cursor: "pointer", fontSize: "0.8rem" }}
                >
                  Log Out
                </button>
              </div>
            </div>
          )}
        </div>
        {renderImportLicenseModal()}
      </div>
    );
  }

  return (
    <div className="viewport-container">
      <div className="ambient-grid" />

      {/* Notification Toast */}
      {feedback && (
        <div className={`notification-toast toast-${feedback.type}`}>
          {feedback.message}
        </div>
      )}

      {/* Top Header & Navigation */}
      <header className="app-top-header">
        <div className="header-brand">
          <div className="brand-logo-badge">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5">
              <path strokeLinecap="round" strokeLinejoin="round" d="M13 10V3L4 14h7v7l9-11h-7z" />
            </svg>
          </div>
          <div className="header-brand-text">
            <div className="header-title">Merchant OS</div>
            <div className="header-subtitle">Local Sovereign POS & Business Engine</div>
          </div>
        </div>

        {/* Navigation Tabs */}
        <div className="header-nav-tabs">
          {isPermitted("DASHBOARD") && (
            <button
              className={`nav-tab-btn ${activeTab === "dashboard" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("dashboard");
                void loadDashboardSummary();
              }}
            >
              <span>Dashboard</span>
              {dashboardSummary && dashboardSummary.stockAlerts.totalAlertsCount > 0 && (
                <span className="tab-badge" style={{ background: "rgba(239, 68, 68, 0.2)", color: "#f87171" }}>
                  {dashboardSummary.stockAlerts.totalAlertsCount}
                </span>
              )}
            </button>
          )}

          {isPermitted("INVENTORY") && (
            <button
              className={`nav-tab-btn ${activeTab === "products" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("products");
                void loadCatalogProducts();
              }}
            >
              <span>Products</span>
              {catalogProducts.length > 0 && (
                <span className="tab-badge" style={{ background: "rgba(56, 189, 248, 0.2)", color: "#38bdf8" }}>
                  {catalogProducts.length}
                </span>
              )}
            </button>
          )}

          {isPermitted("SALES") && (
            <button
              className={`nav-tab-btn ${activeTab === "pos" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("pos");
                void loadPosProducts();
              }}
            >
              <span>Sales / POS</span>
              <span className="tab-badge">{posLoading ? "..." : "F2"}</span>
            </button>
          )}

          {isPermitted("PURCHASES") && (
            <button
              className={`nav-tab-btn ${activeTab === "purchases" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("purchases");
                void loadPurchaseProducts();
              }}
            >
              <span>Purchases</span>
              {loadingPurchases && <span className="tab-badge">...</span>}
            </button>
          )}

          {isPermitted("SUPPLIERS") && (
            <button
              className={`nav-tab-btn ${activeTab === "suppliers" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("suppliers");
                void loadSuppliersDirectory();
              }}
            >
              <span>Suppliers</span>
              {suppliersSummary && suppliersSummary.suppliers.filter((s) => s.currentOutstandingCents > 0).length > 0 && (
                <span className="tab-badge" style={{ background: "rgba(239, 68, 68, 0.2)", color: "#f87171" }}>
                  {suppliersSummary.suppliers.filter((s) => s.currentOutstandingCents > 0).length} Due
                </span>
              )}
            </button>
          )}

          {isPermitted("EXPENSES") && (
            <button
              className={`nav-tab-btn ${activeTab === "expenses" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("expenses");
                void loadExpensesSummary();
              }}
            >
              <span>Expenses</span>
              {expensesSummary && expensesSummary.expenses.length > 0 && (
                <span className="tab-badge" style={{ background: "rgba(236, 72, 153, 0.2)", color: "#f472b6" }}>
                  {expensesSummary.expenses.length}
                </span>
              )}
            </button>
          )}

          {isPermitted("TRANSACTION_HISTORY") && (
            <button
              className={`nav-tab-btn ${activeTab === "transactions" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("transactions");
                void loadUnifiedHistory();
              }}
            >
              <span>📜 History</span>
              {unifiedHistorySummary && unifiedHistorySummary.transactions.length > 0 && (
                <span className="tab-badge" style={{ background: "rgba(99, 102, 241, 0.2)", color: "#818cf8" }}>
                  {unifiedHistorySummary.transactions.length}
                </span>
              )}
            </button>
          )}

          {isPermitted("CUSTOMER_CREDITS") && (
            <button
              className={`nav-tab-btn ${activeTab === "credits" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("credits");
                void loadCustomerCredits();
              }}
            >
              <span>Customer Credits (Khata)</span>
              {creditCustomers.filter((c) => c.currentCreditCents > 0).length > 0 && (
                <span className="tab-badge" style={{ background: "rgba(245, 158, 11, 0.2)", color: "#fbbf24" }}>
                  {creditCustomers.filter((c) => c.currentCreditCents > 0).length} Due
                </span>
              )}
            </button>
          )}

          {isPermitted("CUSTOMER_ORDERS") && (
            <button
              className={`nav-tab-btn ${activeTab === "orders" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("orders");
                void loadCustomerOrders();
              }}
            >
              <span>Orders</span>
              {ordersSummary.filter((o) => o.status === "DRAFT").length > 0 && (
                <span className="tab-badge" style={{ background: "rgba(59, 130, 246, 0.2)", color: "#60a5fa" }}>
                  {ordersSummary.filter((o) => o.status === "DRAFT").length} Draft
                </span>
              )}
            </button>
          )}

          {isPermitted("RETURNS") && (
            <button
              className={`nav-tab-btn ${activeTab === "returns" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("returns");
                void loadReturnsData();
              }}
            >
              <span>Returns & Stock Reversal</span>
              {returnsSummary.length > 0 && (
                <span className="tab-badge" style={{ background: "rgba(16, 185, 129, 0.2)", color: "#34d399" }}>
                  {returnsSummary.length}
                </span>
              )}
            </button>
          )}

          {isPermitted("CORRECTION") && (
            <button
              className={`nav-tab-btn ${activeTab === "corrections" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("corrections");
                void loadCorrectionsData();
              }}
            >
              <span>Stock Adjustments</span>
              {correctionHistory.length > 0 && (
                <span className="tab-badge" style={{ background: "rgba(245, 158, 11, 0.2)", color: "#fbbf24" }}>
                  {correctionHistory.length}
                </span>
              )}
            </button>
          )}

          {isPermitted("BACKUP_RESTORE") && (
            <button
              id="nav-tab-backups"
              className={`nav-tab-btn ${activeTab === "backups" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("backups");
                void loadBackupStatus();
              }}
            >
              <span>Backups & Sync</span>
              {backupsList.length > 0 && (
                <span className="tab-badge" style={{ background: "rgba(99, 102, 241, 0.2)", color: "#a5b4fc" }}>
                  {backupsList.length}
                </span>
              )}
            </button>
          )}

          {isPermitted("REPORTS") && (
            <button
              id="nav-tab-reports"
              className={`nav-tab-btn ${activeTab === "reports" ? "active" : ""}`}
              onClick={() => {
                setActiveTab("reports");
                void fetchReportsAnalytics(reportsStartDate, reportsEndDate, reportsComparePrevious);
              }}
            >
              <span>📊 Reports</span>
            </button>
          )}

          {isPermitted("REPORTS") && (
            <button
              id="nav-tab-ai"
              className={`nav-tab-btn ${activeTab === "ai" ? "active" : ""}`}
              onClick={() => setActiveTab("ai")}
            >
              <span>🤖 AI Assistant</span>
              <span className="tab-badge" style={{ background: "rgba(56, 189, 248, 0.2)", color: "#38bdf8" }}>
                AI
              </span>
            </button>
          )}

          {currentUser?.role === "ADMIN" && (
            <>
              <button
                className={`nav-tab-btn ${activeTab === "employees" ? "active" : ""}`}
                onClick={() => {
                  setActiveTab("employees");
                  void loadEmployees();
                }}
              >
                <span>Employees</span>
                <span className="tab-badge" style={{ background: "rgba(168, 85, 247, 0.2)", color: "#c084fc" }}>
                  {employeesList.length}
                </span>
              </button>

              <button
                className={`nav-tab-btn ${activeTab === "permissions" ? "active" : ""}`}
                onClick={() => {
                  setActiveTab("permissions");
                  void loadEmployees();
                }}
              >
                <span>Permissions</span>
                <span className="tab-badge" style={{ background: "rgba(236, 72, 153, 0.2)", color: "#f472b6" }}>
                  18
                </span>
              </button>

              <button
                className={`nav-tab-btn ${activeTab === "devices" ? "active" : ""}`}
                onClick={() => {
                  setActiveTab("devices");
                  void loadDevices();
                }}
              >
                <span>Devices</span>
                <span className="tab-badge" style={{ background: "rgba(59, 130, 246, 0.2)", color: "#60a5fa" }}>
                  {devicesList.length}
                </span>
              </button>

              <button
                className={`nav-tab-btn ${activeTab === "subscription" ? "active" : ""}`}
                onClick={() => {
                  setActiveTab("subscription");
                  void loadSubscriptionOverview();
                  void loadLicenseOverview();
                }}
              >
                <span>Subscription</span>
                <span className="tab-badge" style={{ background: "rgba(16, 185, 129, 0.2)", color: "#34d399" }}>
                  {subscriptionOverview?.effectiveSubscriptionStatus || "PRO"}
                </span>
              </button>
            </>
          )}
        </div>


        {/* System Telemetry Badges */}
        <div className="header-status-group">
          {businessProfile && (
            <div className="status-pill-biz" title={`Shop: ${businessProfile.name}\nPhone: ${businessProfile.phone}\nAddress: ${businessProfile.address}`}>
              <span>🏪 {businessProfile.name}</span>
              {currentUser?.role === "ADMIN" && (
                <button
                  type="button"
                  onClick={() => {
                    setBizName(businessProfile.name);
                    setBizPhone(businessProfile.phone);
                    setBizAddress(businessProfile.address);
                    setBizProfileError(null);
                    setShowEditProfileModal(true);
                  }}
                  className="edit-profile-header-btn"
                  title="Edit Business Profile"
                >
                  Edit
                </button>
              )}
            </div>
          )}
          <div className="build-badge">Merchant OS v0.1.0</div>
          <button
            type="button"
            onClick={() => setSurfaceView("sync_dashboard")}
            className="header-action-btn"
            title="Open Cloud Sync Engine & Health Dashboard"
          >
            <svg
              className="header-action-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
              <path d="M3 3v5h5" />
              <path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16" />
              <path d="M16 16h5v5" />
            </svg>
            <span>Sync Dashboard</span>
          </button>
          <button
            type="button"
            onClick={() => setSurfaceView("control_center")}
            className="header-action-btn"
            title="Switch to Merchant OS Platform Control Center (Platform Admins Only)"
          >
            <svg
              className="header-action-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
            </svg>
            <span>Platform Control Center</span>
          </button>
          <button
            type="button"
            onClick={() => {
              setIsNotificationCenterOpen(true);
              void loadNotifications();
            }}
            className="header-action-btn"
            title="Customer Order Notifications (Customer Orders arrived via WhatsApp or Local Store)"
          >
            <svg
              className="header-action-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9" />
              <path d="M13.73 21a2 2 0 0 1-3.46 0" />
            </svg>
            <span>Notifications</span>
            {unreadNotificationsCount > 0 && (
              <span className="header-notify-count">
                {unreadNotificationsCount}
              </span>
            )}
          </button>
          {(() => {
            const dbStatus = formatDatabaseStatusDisplay(systemStatus.database);
            return (
              <div
                className={`status-pill ${dbStatus.isReady ? "status-pill-sqlite" : "status-pill-error"}`}
                title={dbStatus.tooltip}
              >
                <span className="pulse-dot" />
                <span>{dbStatus.label}</span>
              </div>
            );
          })()}
          <div
            className="status-pill status-pill-offline"
            title="Merchant OS works offline-first using local shop storage without requiring an internet connection"
          >
            <span>OFFLINE-FIRST</span>
          </div>
          {currentUser && (
            <div className="status-pill-user" title={`Logged in as ${currentUser.username} (${currentUser.role})`}>
              <span>👤 {currentUser.username}</span>
              <button
                type="button"
                onClick={handleLogout}
                className="logout-header-btn"
                title="Sign out of Merchant OS"
              >
                Sign out
              </button>
            </div>
          )}
        </div>
      </header>

      {/* ======================================================================================== */}
      {/* FEATURE 1: DASHBOARD WORKSPACE */}
      {/* ======================================================================================== */}
      <ErrorBoundary
        scopeLabel="Store Workspace"
        resetKeys={[activeTab]}
        onReturnToSafeWorkspace={() => {
          const fallbackTab = isPermitted("DASHBOARD")
            ? "dashboard"
            : isPermitted("SALES")
              ? "pos"
              : "products";
          setActiveTab(fallbackTab);
        }}
        safeWorkspaceLabel="Return to Safe Workspace"
      >
      {activeTab === "dashboard" && (
        <main className="dashboard-workspace">
          {/* Header Bar */}
          <div className="dashboard-header-bar">
            <div>
              <h1 className="dashboard-title">Store Operations &amp; Intelligence</h1>
              <p className="dashboard-subtitle">Authoritative SQLite telemetry • Real-time sales, inventory safety &amp; debt balances</p>
            </div>
            <div className="dashboard-header-actions">
              {isPermitted("REPORTS") && (
                <button
                  id="open-daily-report-btn"
                  type="button"
                  className="btn btn-primary"
                  onClick={handleOpenDailyReport}
                  style={{ display: "inline-flex", alignItems: "center", gap: "0.5rem" }}
                  title="Generate authoritative 11 PM daily sales report"
                >
                  <span>📊 11 PM Daily Report</span>
                </button>
              )}
              <button
                type="button"
                className="btn btn-secondary dashboard-refresh-btn"
                onClick={() => void loadDashboardSummary()}
                disabled={loadingDashboard}
              >
                <span className={loadingDashboard ? "spinner-inline" : ""}>↻</span> Refresh Metrics
              </button>
            </div>
          </div>

          {/* Error / Access Denied Banner */}
          {dashboardError && (
            <div className={`panel-card ${dashboardError.toLowerCase().includes("permission") || dashboardError.toLowerCase().includes("denied") ? "dashboard-restricted-card" : "dashboard-error-card"}`}>
              <div style={{ display: "flex", alignItems: "center", gap: "1rem" }}>
                <div style={{ fontSize: "1.75rem" }}>
                  {dashboardError.toLowerCase().includes("permission") || dashboardError.toLowerCase().includes("denied") ? "🔒" : "⚠️"}
                </div>
                <div style={{ flex: 1 }}>
                  <h3 style={{ color: "var(--accent-rose)", margin: "0 0 0.25rem 0", fontSize: "1.05rem" }}>
                    {dashboardError.toLowerCase().includes("permission") || dashboardError.toLowerCase().includes("denied")
                      ? "Dashboard Access Restricted"
                      : "Telemetry Query Failed"}
                  </h3>
                  <p style={{ margin: 0, color: "var(--text-secondary)", fontSize: "0.85rem" }}>
                    {dashboardError.toLowerCase().includes("permission") || dashboardError.toLowerCase().includes("denied")
                      ? "Your current employee role does not have the 'DASHBOARD' permission. Contact your store administrator to unlock business analytics."
                      : dashboardError}
                  </p>
                </div>
                {dashboardError.toLowerCase().includes("permission") || dashboardError.toLowerCase().includes("denied") ? (
                  <button type="button" className="btn btn-primary" onClick={() => setActiveTab("pos")}>
                    Go to Sales / POS
                  </button>
                ) : (
                  <button type="button" className="btn btn-secondary" onClick={() => void loadDashboardSummary()}>
                    Retry
                  </button>
                )}
              </div>
            </div>
          )}

          {/* Quick Actions Bar */}
          <div className="dashboard-actions-bar">
            <span className="actions-bar-label">⚡ Quick Actions:</span>
            {isPermitted("REPORTS") && (
              <button
                type="button"
                className="quick-action-btn"
                onClick={handleOpenDailyReport}
                style={{ borderColor: "rgba(56, 189, 248, 0.4)", color: "var(--accent-cyan)" }}
                title="View 11 PM Daily Report"
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2">
                  <path strokeLinecap="round" strokeLinejoin="round" d="M9 19v-6a2 2 0 00-2-2H5a2 2 0 00-2 2v6a2 2 0 002 2h2a2 2 0 002-2zm0 0V9a2 2 0 012-2h2a2 2 0 012 2v10m-6 0a2 2 0 002 2h2a2 2 0 002-2m0 0V5a2 2 0 012-2h2a2 2 0 012 2v14a2 2 0 01-2 2h-2a2 2 0 01-2-2z" />
                </svg>
                <span>Daily Report</span>
              </button>
            )}
            <button
              type="button"
              className="quick-action-btn action-scan"
              onClick={() => {
                setActiveTab("pos");
                setTimeout(() => {
                  const el = document.querySelector<HTMLInputElement>(".barcode-input");
                  if (el) el.focus();
                }, 100);
              }}
            >
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2">
                <path strokeLinecap="round" strokeLinejoin="round" d="M3 7V5a2 2 0 012-2h2m10 0h2a2 2 0 012 2v2m0 10v2a2 2 0 01-2 2h-2m-10 0H5a2 2 0 01-2-2v-2M7 9v6m4-6v6m4-6v6" />
              </svg>
              <span>Scan Barcode</span>
            </button>
            <button
              type="button"
              className="quick-action-btn action-sale"
              onClick={() => setActiveTab("pos")}
            >
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2">
                <path strokeLinecap="round" strokeLinejoin="round" d="M12 4v16m8-8H4" />
              </svg>
              <span>New Sale (F2)</span>
            </button>
            <button
              type="button"
              className="quick-action-btn action-purchase"
              onClick={() => setActiveTab("purchases")}
            >
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2">
                <path strokeLinecap="round" strokeLinejoin="round" d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-8l-4-4m0 0L8 8m4-4v12" />
              </svg>
              <span>New Purchase</span>
            </button>
            <button
              type="button"
              className="quick-action-btn action-order"
              onClick={() => {
                setActiveTab("orders");
                setShowOrderModal(true);
              }}
            >
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2">
                <path strokeLinecap="round" strokeLinejoin="round" d="M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2" />
              </svg>
              <span>Customer Order</span>
            </button>
          </div>

          {/* Hero KPI Cards */}
          {dashboardSummary && (
            <div className="dashboard-kpi-grid">
              {/* Card 1: Today's Sales */}
              <div className="panel-card dashboard-kpi-card kpi-sales">
                <div className="kpi-card-header">
                  <span className="kpi-title">TODAY'S SALES</span>
                  <div className="kpi-icon-pill icon-emerald">📈</div>
                </div>
                <div className="kpi-primary-val">
                  ₹{(dashboardSummary.todaySales.totalSalesCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                </div>
                <div className="kpi-meta-row">
                  <span className="kpi-meta-item">{dashboardSummary.todaySales.totalSalesCount} order{dashboardSummary.todaySales.totalSalesCount === 1 ? "" : "s"}</span>
                  <span className="kpi-meta-sep">•</span>
                  <span className="kpi-meta-item text-emerald">{formatDashboardSubRupeeAmount(dashboardSummary.todaySales.paidAmountCents)} paid</span>
                  {dashboardSummary.todaySales.creditAmountCents > 0 && (
                    <>
                      <span className="kpi-meta-sep">•</span>
                      <span className="kpi-meta-item text-amber">{formatDashboardSubRupeeAmount(dashboardSummary.todaySales.creditAmountCents)} credit</span>
                    </>
                  )}
                </div>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "0.5rem", flexWrap: "wrap" }}>
                  <button type="button" className="kpi-quick-link" onClick={() => setActiveTab("pos")}>
                    Open Register &rarr;
                  </button>
                  {isPermitted("REPORTS") && (
                    <button type="button" className="kpi-quick-link" onClick={handleOpenDailyReport}>
                      Daily Summary &rarr;
                    </button>
                  )}
                </div>
              </div>

              {/* Card 2: Stock Alerts */}
              <div className="panel-card dashboard-kpi-card kpi-inventory">
                <div className="kpi-card-header">
                  <span className="kpi-title">STOCK ALERTS</span>
                  <div className={`kpi-icon-pill ${dashboardSummary.stockAlerts.totalAlertsCount > 0 ? "icon-rose" : "icon-emerald"}`}>
                    {dashboardSummary.stockAlerts.totalAlertsCount > 0 ? "⚠️" : "✓"}
                  </div>
                </div>
                <div className={`kpi-primary-val ${dashboardSummary.stockAlerts.totalAlertsCount > 0 ? "text-rose" : "text-emerald"}`}>
                  {dashboardSummary.stockAlerts.totalAlertsCount}
                  <span className="kpi-unit-label"> {dashboardSummary.stockAlerts.totalAlertsCount === 1 ? "alert" : "alerts"}</span>
                </div>
                <div className="kpi-meta-row">
                  <span className="kpi-meta-item text-rose font-medium">{dashboardSummary.stockAlerts.outOfStockCount} Out of Stock</span>
                  <span className="kpi-meta-sep">•</span>
                  <span className="kpi-meta-item text-amber font-medium">{dashboardSummary.stockAlerts.lowStockCount} Low Stock</span>
                </div>
                <button
                  type="button"
                  className="kpi-quick-link"
                  onClick={() => {
                    setActiveTab("corrections");
                    void loadCorrectionsData();
                  }}
                >
                  Manage Stock &rarr;
                </button>
              </div>

              {/* Card 3: Pending Customer Orders */}
              <div className="panel-card dashboard-kpi-card kpi-orders">
                <div className="kpi-card-header">
                  <span className="kpi-title">CUSTOMER ORDERS</span>
                  <div className="kpi-icon-pill icon-blue">📦</div>
                </div>
                <div className="kpi-primary-val text-blue">
                  {dashboardSummary.pendingOrders.pendingOrdersCount}
                  <span className="kpi-unit-label"> pending</span>
                </div>
                <div className="kpi-meta-row">
                  <span className="kpi-meta-item font-mono">
                    ₹{(dashboardSummary.pendingOrders.pendingOrdersTotalCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })} total
                  </span>
                  <span className="kpi-meta-sep">•</span>
                  <span className="kpi-meta-item text-muted">Awaiting fulfillment</span>
                </div>
                <button type="button" className="kpi-quick-link" onClick={() => setActiveTab("orders")}>
                  View Orders &rarr;
                </button>
              </div>

              {/* Card 4: Money Due / Khata */}
              <div className="panel-card dashboard-kpi-card kpi-money">
                <div className="kpi-card-header">
                  <span className="kpi-title">MONEY DUE / KHATA</span>
                  <div className="kpi-icon-pill icon-amber">💳</div>
                </div>
                <div className="kpi-primary-val text-amber">
                  <span>
                    ₹{(dashboardSummary.moneyDue.customerOutstandingCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                  </span>
                  <span className="kpi-unit-label" style={{ fontSize: "0.75rem", color: "var(--text-muted)" }}>
                    Due from Customers
                  </span>
                </div>
                <div className="kpi-meta-row">
                  <span className="kpi-meta-item">
                    Supplier: ₹{(dashboardSummary.moneyDue.supplierOutstandingCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                  </span>
                  <span className="kpi-meta-sep">•</span>
                  <span className={`kpi-meta-item font-medium ${dashboardSummary.moneyDue.netReceivableCents >= 0 ? "text-emerald" : "text-rose"}`}>
                    Net: ₹{(Math.abs(dashboardSummary.moneyDue.netReceivableCents) / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })} {dashboardSummary.moneyDue.netReceivableCents >= 0 ? "Rec" : "Pay"}
                  </span>
                </div>
                <button type="button" className="kpi-quick-link" onClick={() => setActiveTab("credits")}>
                  Khata Ledger &rarr;
                </button>
              </div>
            </div>
          )}

          {/* Main 2-Column Intelligence & Activity Section */}
          {dashboardSummary && (
            <div className="dashboard-content-grid">
              {/* Left Column: Urgent Stock & Important Alerts */}
              <div className="dashboard-column">
                {/* Urgent Stock Table */}
                <div className="panel-card dashboard-section-card">
                  <div className="panel-header" style={{ marginBottom: "0.75rem" }}>
                    <div>
                      <h2 className="panel-title">Morning Stock Alert</h2>
                      <p className="panel-desc">Top 5 urgent products ranked by time until stockout</p>
                    </div>
                    <span className="dashboard-top-badge">
                      Top {dashboardSummary.urgentStock.length}
                    </span>
                  </div>

                  {dashboardSummary.urgentStock.length === 0 ? (
                    <div className="empty-state-container" style={{ padding: "2rem 1rem" }}>
                      <span className="empty-icon">🛡️</span>
                      <p className="empty-title">All Stock Healthy</p>
                      <p className="empty-desc">No products have breached minimum safety thresholds.</p>
                    </div>
                  ) : (
                    <div className="table-responsive-container" style={{ maxHeight: "280px" }}>
                      <table className="data-table morning-stock-table">
                        <thead>
                          <tr>
                            <th className="col-product">Product</th>
                            <th className="col-num" style={{ textAlign: "right" }}>Current</th>
                            <th className="col-num" style={{ textAlign: "right" }}>Min Stock</th>
                            <th className="col-days" style={{ textAlign: "center" }}>Days Left</th>
                            <th className="col-num" style={{ textAlign: "right" }}>Reorder</th>
                            <th className="col-action" style={{ textAlign: "center" }}>Action</th>
                          </tr>
                        </thead>
                        <tbody>
                          {dashboardSummary.urgentStock.map((rec) => (
                            <tr key={rec.productId}>
                              <td className="col-product">
                                <div style={{ fontWeight: 600, color: "var(--text-primary)" }}>{rec.productName}</div>
                                {rec.suggestedSupplierName && (
                                  <div style={{ fontSize: "0.72rem", color: "var(--text-muted)" }}>
                                    Supplier: {rec.suggestedSupplierName}
                                  </div>
                                )}
                              </td>
                              <td className="col-num" style={{ textAlign: "right", fontFamily: "var(--font-mono)", color: rec.currentStockMillie <= 0 ? "var(--accent-rose)" : "var(--accent-amber)", fontWeight: 600 }}>
                                {formatUrgentStockValue(rec.currentStockMillie, rec.unit)}
                              </td>
                              <td className="col-num" style={{ textAlign: "right", fontFamily: "var(--font-mono)", color: "var(--text-secondary)" }}>
                                {formatUrgentStockValue(rec.minStockLevelMillie, rec.unit)}
                              </td>
                              <td className="col-days" style={{ textAlign: "center" }}>
                                {rec.estimatedDaysToStockout !== null ? (
                                  <span className={`status-pill ${rec.estimatedDaysToStockout <= 1 ? "status-pill-offline" : "status-pill-sqlite"}`}>
                                    {rec.estimatedDaysToStockout === 0 ? "Today" : `${rec.estimatedDaysToStockout}d`}
                                  </span>
                                ) : (
                                  <span style={{ fontSize: "0.75rem", color: "var(--text-muted)" }}>—</span>
                                )}
                              </td>
                              <td className="col-num" style={{ textAlign: "right", fontFamily: "var(--font-mono)", color: "var(--accent-cyan)", fontWeight: 600 }}>
                                {formatUrgentStockValue(rec.recommendedReorderMillie, rec.unit)}
                              </td>
                              <td className="col-action" style={{ textAlign: "center" }}>
                                <button
                                  type="button"
                                  className="btn btn-secondary morning-restock-btn"
                                  onClick={() => {
                                    if (rec.suggestedSupplierId) {
                                      setSelectedSupplierId(rec.suggestedSupplierId);
                                    }
                                    setActiveTab("purchases");
                                  }}
                                >
                                  Restock
                                </button>
                              </td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  )}
                </div>

                {/* Important Alerts */}
                <div className="panel-card dashboard-section-card" style={{ marginTop: "1.25rem" }}>
                  <div className="panel-header" style={{ marginBottom: "0.75rem" }}>
                    <div>
                      <h2 className="panel-title">Important Alerts</h2>
                      <p className="panel-desc">Operational, inventory and credit status warnings</p>
                    </div>
                  </div>

                  {dashboardSummary.importantAlerts.length === 0 ? (
                    <div className="empty-state-container" style={{ padding: "1.5rem 1rem" }}>
                      <span className="empty-icon">✓</span>
                      <p className="empty-title">All Systems Operational</p>
                      <p className="empty-desc">No active warnings or critical business alerts.</p>
                    </div>
                  ) : (
                    <div className="dashboard-alerts-list">
                      {dashboardSummary.importantAlerts.map((alert) => (
                        <div key={alert.id} className={`dashboard-alert-card alert-${alert.level.toLowerCase()}`}>
                          <div className="alert-card-header">
                            <span className={`alert-level-badge badge-${alert.level.toLowerCase()}`}>
                              {alert.level}
                            </span>
                            <span className="alert-title">{alert.title}</span>
                          </div>
                          <p className="alert-message">{alert.message}</p>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </div>

              {/* Right Column: Today's Activity Feed */}
              <div className="dashboard-column">
                <div className="panel-card dashboard-section-card" style={{ height: "100%" }}>
                  <div className="panel-header" style={{ marginBottom: "0.75rem" }}>
                    <div>
                      <h2 className="panel-title">Today's Activity</h2>
                      <p className="panel-desc">Authoritative audit log of recent store transactions</p>
                    </div>
                    <span className="status-pill status-pill-offline" style={{ fontSize: "0.7rem" }}>
                      Real-time
                    </span>
                  </div>

                  {dashboardSummary.recentActivity.length === 0 ? (
                    <div className="empty-state-container" style={{ padding: "3rem 1rem" }}>
                      <span className="empty-icon">📋</span>
                      <p className="empty-title">No Activity Yet Today</p>
                      <p className="empty-desc">New sales, purchases, and inventory updates will appear here automatically.</p>
                    </div>
                  ) : (
                    <div className="activity-timeline-feed">
                      {dashboardSummary.recentActivity.map((act) => {
                        let actionLabel = act.action.replace(/_/g, " ");
                        let actionBadgeClass = "badge-info";
                        if (act.action.includes("SALE")) actionBadgeClass = "badge-emerald";
                        else if (act.action.includes("PURCHASE")) actionBadgeClass = "badge-cyan";
                        else if (act.action.includes("RETURN")) actionBadgeClass = "badge-rose";
                        else if (act.action.includes("CORRECTION")) actionBadgeClass = "badge-amber";

                        const timeFormatted = formatActivityTimestamp(act.timestamp);

                        return (
                          <div key={act.id} className="activity-timeline-item">
                            <div className="activity-item-top">
                              <span className={`activity-action-tag ${actionBadgeClass}`}>{actionLabel}</span>
                              <span className="activity-time">{timeFormatted}</span>
                            </div>
                            <div className="activity-details">{act.details}</div>
                            <div className="activity-meta">
                              <span>User: {act.userId}</span>
                              <span>•</span>
                              <span>ID: {act.entityId}</span>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}
        </main>
      )}

      {/* ======================================================================================== */}
      {/* 2. PRODUCT CATALOG WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "products" && (
        <main className="catalog-workspace">
          {/* Header & Controls */}
          <div className="catalog-header-row">
            <div>
              <h1 className="catalog-title">Product Catalog</h1>
              <p className="catalog-subtitle">
                Centralized inventory reference, pricing & stock monitoring
              </p>
            </div>
            <div className="catalog-header-actions">
              <button
                type="button"
                className="btn btn-secondary catalog-refresh-btn"
                onClick={() => void loadCatalogProducts()}
                disabled={loadingCatalog}
              >
                <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2">
                  <path strokeLinecap="round" strokeLinejoin="round" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15" />
                </svg>
                <span>{loadingCatalog ? "Refreshing..." : "Refresh"}</span>
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => {
                  setDraftRows([createEmptyDraftRow()]);
                  setShowAddProductsModal(true);
                }}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2">
                  <path strokeLinecap="round" strokeLinejoin="round" d="M12 4v16m8-8H4" />
                </svg>
                <span>Add Products</span>
              </button>
            </div>
          </div>

          {/* Error Banner */}
          {catalogError && (
            <div className="panel-card" style={{ borderLeft: "4px solid #ef4444", background: "rgba(239, 68, 68, 0.08)" }}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                <span style={{ color: "#f87171", fontSize: "0.85rem" }}>{catalogError}</span>
                <button type="button" className="btn btn-secondary" style={{ padding: "3px 8px", fontSize: "0.75rem" }} onClick={() => void loadCatalogProducts()}>
                  Retry
                </button>
              </div>
            </div>
          )}

          {/* KPI Cards */}
          <div className="catalog-kpi-grid">
            <div className="kpi-card">
              <div className="kpi-card-header">
                <span className="kpi-card-title">Total Products</span>
                <div className="kpi-card-icon" style={{ background: "rgba(56, 189, 248, 0.15)", color: "#38bdf8" }}>
                  📦
                </div>
              </div>
              <div className="kpi-card-value">{catalogProducts.length}</div>
              <div className="kpi-card-meta">
                <span className="kpi-meta-item">products in catalog</span>
              </div>
            </div>

            <div className="kpi-card">
              <div className="kpi-card-header">
                <span className="kpi-card-title">In Stock</span>
                <div className="kpi-card-icon" style={{ background: "rgba(16, 185, 129, 0.15)", color: "#10b981" }}>
                  ✓
                </div>
              </div>
              <div className="kpi-card-value text-emerald">
                {catalogProducts.filter((p) => p.currentStockMillie > 0).length}
              </div>
              <div className="kpi-card-meta">
                <span className="kpi-meta-item text-emerald">Available for sale</span>
              </div>
            </div>

            <div className="kpi-card">
              <div className="kpi-card-header">
                <span className="kpi-card-title">Low Stock Alerts</span>
                <div className="kpi-card-icon" style={{ background: "rgba(239, 68, 68, 0.15)", color: "#f87171" }}>
                  ⚠️
                </div>
              </div>
              <div className={`kpi-card-value ${catalogProducts.filter((p) => p.stockStatus === "LOW_STOCK").length > 0 ? "text-rose" : ""}`}>
                {catalogProducts.filter((p) => p.stockStatus === "LOW_STOCK").length}
              </div>
              <div className="kpi-card-meta">
                <span className="kpi-meta-item text-rose">Below reorder threshold</span>
              </div>
            </div>

            <div className="kpi-card">
              <div className="kpi-card-header">
                <span className="kpi-card-title">Packaged Products</span>
                <div className="kpi-card-icon" style={{ background: "rgba(99, 102, 241, 0.15)", color: "#818cf8" }}>
                  🏷️
                </div>
              </div>
              <div className="kpi-card-value">
                {catalogProducts.filter((p) => p.productType === "PACKAGED").length}
              </div>
              <div className="kpi-card-meta">
                <span className="kpi-meta-item">Discrete barcoded units</span>
              </div>
            </div>

            <div className="kpi-card">
              <div className="kpi-card-header">
                <span className="kpi-card-title">Loose Products</span>
                <div className="kpi-card-icon" style={{ background: "rgba(245, 158, 11, 0.15)", color: "#fbbf24" }}>
                  ⚖️
                </div>
              </div>
              <div className="kpi-card-value">
                {catalogProducts.filter((p) => p.productType === "LOOSE").length}
              </div>
              <div className="kpi-card-meta">
                <span className="kpi-meta-item">Weighed / bulk items</span>
              </div>
            </div>
          </div>

          {/* Search & Filter Toolbar */}
          <div className="panel-card catalog-toolbar-card">
            <div className="catalog-search-wrap">
              <span className="catalog-search-icon">🔍</span>
              <input
                type="text"
                className="catalog-search-input"
                placeholder="Search products by name or barcode..."
                value={catalogSearch}
                onChange={(e) => setCatalogSearch(e.target.value)}
              />
            </div>

            <div className="catalog-filter-group">
              <span className="catalog-filter-label">Type:</span>
              <select
                className="catalog-select"
                value={catalogTypeFilter}
                onChange={(e) => setCatalogTypeFilter(e.target.value as "ALL" | "PACKAGED" | "LOOSE")}
              >
                <option value="ALL">All Types</option>
                <option value="PACKAGED">Packaged</option>
                <option value="LOOSE">Loose / Bulk</option>
              </select>
            </div>

            <div className="catalog-filter-group">
              <span className="catalog-filter-label">Stock:</span>
              <select
                className="catalog-select"
                value={catalogStockFilter}
                onChange={(e) => setCatalogStockFilter(e.target.value as "ALL" | "LOW_STOCK")}
              >
                <option value="ALL">All Stock</option>
                <option value="LOW_STOCK">Low Stock Only</option>
              </select>
            </div>

            {(catalogSearch || catalogTypeFilter !== "ALL" || catalogStockFilter !== "ALL") && (
              <button
                type="button"
                className="btn btn-secondary catalog-clear-btn"
                onClick={() => {
                  setCatalogSearch("");
                  setCatalogTypeFilter("ALL");
                  setCatalogStockFilter("ALL");
                }}
              >
                Clear Filters
              </button>
            )}
          </div>

          {/* Catalog Data Table */}
          <div className="panel-card catalog-table-card">
            {catalogProducts.filter((p) => {
              if (catalogSearch.trim()) {
                const q = catalogSearch.trim().toLowerCase();
                const matchName = p.name.toLowerCase().includes(q);
                const matchBarcode = p.barcode ? p.barcode.toLowerCase().includes(q) : false;
                if (!matchName && !matchBarcode) return false;
              }
              if (catalogTypeFilter !== "ALL" && p.productType !== catalogTypeFilter) {
                return false;
              }
              if (catalogStockFilter === "LOW_STOCK" && p.stockStatus !== "LOW_STOCK") {
                return false;
              }
              return true;
            }).length === 0 ? (
              <div className="empty-table-state">
                <div className="empty-state-icon">📦</div>
                <div className="empty-state-title">No products found</div>
                <div className="empty-state-desc">
                  {catalogProducts.length === 0
                    ? "Your catalog is currently empty. Click 'Add Products' to register your inventory items."
                    : "No products matched the active search and filter criteria."}
                </div>
                {catalogProducts.length === 0 && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ marginTop: "1rem" }}
                    onClick={() => {
                      setDraftRows([createEmptyDraftRow()]);
                      setShowAddProductsModal(true);
                    }}
                  >
                    + Add Your First Products
                  </button>
                )}
              </div>
            ) : (
              <div style={{ overflowX: "auto" }}>
                <table className="catalog-table">
                  <thead>
                    <tr>
                      <th>Product Name</th>
                      <th>Type</th>
                      <th>Unit</th>
                      <th>Barcode</th>
                      <th>Cost Price</th>
                      <th>Selling Price</th>
                      <th>Current Stock</th>
                      <th>Min Stock</th>
                      <th>Status</th>
                      <th style={{ textAlign: "right" }}>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {catalogProducts
                      .filter((p) => {
                        if (catalogSearch.trim()) {
                          const q = catalogSearch.trim().toLowerCase();
                          const matchName = p.name.toLowerCase().includes(q);
                          const matchBarcode = p.barcode ? p.barcode.toLowerCase().includes(q) : false;
                          if (!matchName && !matchBarcode) return false;
                        }
                        if (catalogTypeFilter !== "ALL" && p.productType !== catalogTypeFilter) {
                          return false;
                        }
                        if (catalogStockFilter === "LOW_STOCK" && p.stockStatus !== "LOW_STOCK") {
                          return false;
                        }
                        return true;
                      })
                      .map((p) => {
                        const qtyFormatted = formatCatalogStockValue(
                          p.currentStockMillie,
                          p.productType,
                          p.unit
                        );
                        const minFormatted = formatCatalogStockValue(
                          p.minStockLevelMillie,
                          p.productType,
                          p.unit
                        );

                        return (
                          <tr key={p.id} className="catalog-row">
                            <td style={{ fontWeight: 600, color: "var(--text-primary)" }}>{p.name}</td>
                            <td>
                              <span className={`type-pill ${p.productType === "PACKAGED" ? "pill-packaged" : "pill-loose"}`}>
                                {p.productType}
                              </span>
                            </td>
                            <td>{formatProductUnitCell(p.unit)}</td>
                            <td>
                              {p.barcode ? (
                                <span className="barcode-badge">{p.barcode}</span>
                              ) : (
                                <span style={{ color: "var(--text-muted)", fontSize: "0.75rem" }}>—</span>
                              )}
                            </td>
                            <td style={{ fontFamily: "var(--font-mono)" }}>{formatCurrencyInr(p.costPriceCents)}</td>
                            <td style={{ fontFamily: "var(--font-mono)", fontWeight: 600, color: "var(--accent-cyan)" }}>
                              {formatCurrencyInr(p.sellingPriceCents)}
                            </td>
                            <td style={{ fontFamily: "var(--font-mono)", fontWeight: 600 }}>
                              {qtyFormatted}
                            </td>
                            <td style={{ fontFamily: "var(--font-mono)", color: "var(--text-muted)" }}>
                              {minFormatted}
                            </td>
                            <td>
                              <span
                                className={`stock-badge ${p.stockStatus === "NORMAL"
                                  ? "badge-normal"
                                  : p.stockStatus === "LOW_STOCK"
                                    ? "badge-low"
                                    : "badge-out"
                                  }`}
                              >
                                {p.stockStatus}
                              </span>
                            </td>
                            <td style={{ textAlign: "right" }}>
                              <div style={{ display: "inline-flex", gap: "0.4rem" }}>
                                <button
                                  type="button"
                                  className="btn btn-secondary catalog-action-btn"
                                  onClick={() => handleOpenProductDetail(p, false)}
                                >
                                  View
                                </button>
                                <button
                                  type="button"
                                  className="btn btn-secondary catalog-action-btn edit-action-btn"
                                  onClick={() => handleOpenProductDetail(p, true)}
                                >
                                  Edit
                                </button>
                              </div>
                            </td>
                          </tr>
                        );
                      })}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* 1. SALES / POS WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "pos" && (
        <main className="purchase-workspace">
          <div className="purchase-layout-grid">
            {/* Left Column: Barcode Scan, Catalog Shelf & Cart Table */}
            <section className="panel-card">
              <div className="panel-header">
                <div>
                  <h2 className="panel-title">Point of Sale (POS) Checkout</h2>
                  <p className="panel-desc">Scan barcode or select items below. Press F2 to review & checkout.</p>
                </div>
              </div>

              {/* Barcode Search Form */}
              <form onSubmit={handlePosBarcodeSubmit} className="barcode-search-form" style={{ marginBottom: "0.75rem" }}>
                <input
                  type="text"
                  placeholder="Scan barcode or type product name... [Enter to add]"
                  value={posBarcode}
                  onChange={(e) => setPosBarcode(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Escape" && posBarcode) {
                      e.preventDefault();
                      setPosBarcode("");
                    }
                  }}
                  className="input-field barcode-input"
                  autoFocus
                />
                <button type="submit" className="btn btn-secondary">
                  Add Item
                </button>
              </form>

              {(() => {
                const hasPosQuery = posBarcode.trim().length > 0;
                const livePosProductMap = new Map(posProducts.map((prod) => [prod.id, prod]));
                const visiblePosProducts = (hasPosQuery ? posSearchResults : posProducts.slice(0, 50)).map(
                  (prod) => livePosProductMap.get(prod.id) ?? prod
                );

                return (
                  <>
                    {hasPosQuery && (
                      <div
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          gap: "0.5rem",
                          marginBottom: "0.5rem",
                          fontSize: "0.82rem",
                          color: posSearchError ? "#b91c1c" : "#64748b",
                        }}
                      >
                        <span>
                          {posSearching
                            ? "Searching products..."
                            : posSearchError
                              ? `Search failed: ${posSearchError}`
                              : posSearchResults.length === 0
                                ? `No active products found for "${posBarcode.trim()}".`
                                : `${posSearchResults.length} matching ${posSearchResults.length === 1 ? "product" : "products"
                                } (click to add)`}
                        </span>
                        <div style={{ display: "flex", gap: "0.5rem" }}>
                          {posSearchError && (
                            <button
                              type="button"
                              className="btn btn-secondary"
                              style={{ padding: "0.15rem 0.5rem", fontSize: "0.75rem" }}
                              onClick={() => void runPosProductSearch(posBarcode)}
                            >
                              Retry
                            </button>
                          )}
                          <button
                            type="button"
                            className="btn btn-secondary"
                            style={{ padding: "0.15rem 0.5rem", fontSize: "0.75rem" }}
                            onClick={() => setPosBarcode("")}
                          >
                            Clear
                          </button>
                        </div>
                      </div>
                    )}

                    {!hasPosQuery && posProducts.length > 50 && (
                      <div style={{ marginBottom: "0.4rem", fontSize: "0.78rem", color: "#64748b" }}>
                        Showing first 50 of {posProducts.length} active products. Type a name or barcode to search all items.
                      </div>
                    )}

                    {/* Quick Products Shelf Chips */}
                    <div className="catalog-shelf-container">
                      {visiblePosProducts.length === 0 ? (
                        <div style={{ padding: "0.75rem", color: "#64748b", fontSize: "0.85rem" }}>
                          {hasPosQuery
                            ? posSearching
                              ? "Searching catalog..."
                              : posSearchError
                                ? "Unable to load matching products."
                                : "No matching products found."
                            : posLoading
                              ? "Loading products..."
                              : "No active products available."}
                        </div>
                      ) : (
                        visiblePosProducts.map((p) => {
                          const isLow = p.currentQuantity <= 5000;
                          const isOut = p.currentQuantity <= 0;
                          return (
                            <div
                              key={p.id}
                              className="catalog-chip pos-catalog-chip"
                              onClick={() => addProductToPos(p)}
                              title={`Add ${p.name}`}
                            >
                              <span className="chip-title">{p.name}</span>
                              <div className="chip-meta pos-chip-meta">
                                <span className={`chip-stock ${isOut ? "stock-out" : isLow ? "stock-low" : "stock-in"}`}>
                                  {formatPosCardStockLabel(p.currentQuantity, p.unit)}
                                </span>
                                <span className="chip-price">
                                  {formatPosSellingPriceLabel(p.sellingPriceCents, p.productType, p.unit)}
                                </span>
                              </div>
                            </div>
                          );
                        })
                      )}
                    </div>
                  </>
                );
              })()}

              {/* POS Cart Items Table */}
              <div className="items-table-container">
                <table className="items-table">
                  <thead>
                    <tr>
                      <th style={{ width: "38%" }}>Product &amp; Stock</th>
                      <th style={{ width: "24%" }}>Quantity</th>
                      <th style={{ width: "18%" }}>Price (₹)</th>
                      <th style={{ width: "14%" }}>Total (₹)</th>
                      <th style={{ width: "6%", textAlign: "center" }}></th>
                    </tr>
                  </thead>
                  <tbody>
                    {posCart.length === 0 ? (
                      <tr>
                        <td colSpan={5} className="empty-table-state">
                          <div className="empty-text">Cart is empty</div>
                          <div className="empty-hint">Scan a barcode or click a product chip above</div>
                        </td>
                      </tr>
                    ) : (
                      posCart.map((item) => {
                        const lineTotal = formatLineTotalInr(item.quantityMillie, item.sellingPriceCents);
                        const availableStockText = formatStockWithUnit(item.availableStockMillie, item.unit);
                        const unitSuffix = getPosCartUnitSuffix(item.unit);
                        const isExceeded = item.quantityMillie > item.availableStockMillie;

                        return (
                          <tr key={item.id} className={isExceeded ? "row-error" : ""}>
                            <td>
                              <div className="item-name-cell">
                                <span className="item-name">{item.productName}</span>
                                <div className="item-badges">
                                  <span className="type-badge">{item.productType}</span>
                                  <span className={`stock-badge ${isExceeded ? "badge-danger" : ""}`}>
                                    Stock: {availableStockText}
                                  </span>
                                </div>
                              </div>
                            </td>
                            <td>
                              <div className="pos-qty-cell">
                                <div className="qty-input-group">
                                  <input
                                    type="number"
                                    step={item.productType === "LOOSE" ? "0.05" : "1"}
                                    min="0"
                                    value={item.quantityDisplay}
                                    onChange={(e) => handlePosQuantityChange(item.id, e.target.value)}
                                    className={`qty-input ${isExceeded ? "input-error" : ""}`}
                                  />
                                  {unitSuffix && <span className="qty-unit">{unitSuffix}</span>}
                                </div>
                                <span className={`pos-qty-avail ${isExceeded ? "is-exceeded" : ""}`}>
                                  Available: {availableStockText}
                                </span>
                              </div>
                            </td>
                            <td>
                              <span className="readonly-price">
                                {formatCurrencyInr(item.sellingPriceCents)}
                              </span>
                            </td>
                            <td>
                              <span className="line-total">{lineTotal}</span>
                            </td>
                            <td className="draft-row-remove-cell" style={{ textAlign: "center" }}>
                              <button
                                type="button"
                                className="delete-row-btn"
                                onClick={() => removePosItem(item.id)}
                                title="Remove item"
                              >
                                &times;
                              </button>
                            </td>
                          </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
              </div>
            </section>

            {/* Right Column: Settlement & Checkout Card */}
            <section className="panel-card settlement-card">
              <div className="panel-header">
                <div>
                  <h2 className="panel-title">Cart Settlement</h2>
                  <p className="panel-desc">Strict binary settlement: PAID vs CREDIT</p>
                </div>
              </div>

              {/* Big Cart Total */}
              <div className="total-display-banner" style={{ marginBottom: "1.25rem" }}>
                <span className="total-caption">Total Cart Amount</span>
                <span className="total-figure">{formatCurrencyInr(posCartTotalCents)}</span>
                <span className="total-items-badge">{posCart.length} item{posCart.length === 1 ? "" : "s"} in cart</span>
              </div>

              {/* Settlement Mode Pill Switch */}
              <div className="settlement-mode-switch">
                <button
                  type="button"
                  className={`mode-btn ${posSettlementMode === "PAID" ? "active-paid" : ""}`}
                  onClick={() => setPosSettlementMode("PAID")}
                >
                  <span>PAID (Full)</span>
                </button>
                <button
                  type="button"
                  className={`mode-btn ${posSettlementMode === "CREDIT" ? "active-credit" : ""}`}
                  onClick={() => setPosSettlementMode("CREDIT")}
                >
                  <span>CREDIT (Khata)</span>
                </button>
              </div>

              {/* Mode-Specific Settlement Form */}
              <div className="settlement-controls" style={{ flex: 1, display: "flex", flexDirection: "column", gap: "1rem" }}>
                {posSettlementMode === "PAID" ? (
                  <>
                    <div className="form-group">
                      <label className="field-label">Payment Method</label>
                      <select
                        value={posPaymentMethod}
                        onChange={(e) => setPosPaymentMethod(e.target.value as PaymentMethod)}
                        className="select-field"
                      >
                        <option value="CASH">CASH (Physical Currency)</option>
                        <option value="UPI">UPI (GPay / PhonePe / Paytm)</option>
                        <option value="CARD">Debit / Credit Card</option>
                        <option value="BANK_TRANSFER">Bank IMPS / NEFT</option>
                        <option value="OTHER">Other Method</option>
                      </select>
                    </div>

                    <div className="form-group">
                      <label className="field-label">
                        Customer Account <span className="label-optional">(Optional)</span>
                      </label>
                      <div className="supplier-select-row">
                        <select
                          value={posSelectedCustomerId}
                          onChange={(e) => setPosSelectedCustomerId(e.target.value)}
                          className="select-field"
                        >
                          <option value="">Walk-in Customer (No Khata)</option>
                          {posCustomers.map((c) => (
                            <option key={c.id} value={c.id}>
                              {c.name} {c.phone ? `(${c.phone})` : ""}
                            </option>
                          ))}
                        </select>
                        <button
                          type="button"
                          className="btn-icon"
                          onClick={() => setShowAddCustomerModal(true)}
                          title="Register New Customer"
                        >
                          +
                        </button>
                      </div>
                    </div>
                  </>
                ) : (
                  <>
                    <div className="form-group">
                      <label className="field-label" style={{ color: "var(--accent-amber)" }}>
                        Customer Khata <span className="label-required">* Mandatory</span>
                      </label>
                      <div className="supplier-select-row">
                        <select
                          value={posSelectedCustomerId}
                          onChange={(e) => setPosSelectedCustomerId(e.target.value)}
                          className="select-field"
                          style={{ borderColor: "rgba(245, 158, 11, 0.4)" }}
                        >
                          <option value="">-- Select Customer for Credit Due --</option>
                          {posCustomers.map((c) => (
                            <option key={c.id} value={c.id}>
                              {c.name} {c.phone ? `(${c.phone})` : ""} — Due: {formatCurrencyInr(c.currentBalanceCents)}
                            </option>
                          ))}
                        </select>
                        <button
                          type="button"
                          className="btn-icon"
                          onClick={() => setShowAddCustomerModal(true)}
                          title="Register New Customer"
                        >
                          +
                        </button>
                      </div>
                    </div>

                    <div className="alert-box-info" style={{ background: "rgba(245, 158, 11, 0.1)", borderColor: "var(--accent-amber)", color: "#fde68a" }}>
                      <strong>Credit Sale Notice:</strong> {formatCurrencyInr(posCartTotalCents)} will be debited to the customer's ledger. Payment method is disabled.
                    </div>
                  </>
                )}
              </div>

              {/* Action Buttons */}
              <div className="panel-actions" style={{ marginTop: "auto", display: "flex", gap: "0.75rem" }}>
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => setPosCart([])}
                  disabled={posCart.length === 0}
                >
                  Clear Cart
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={handlePrepareSale}
                  disabled={posCart.length === 0 || preparingSale}
                  style={{ flex: 1 }}
                >
                  {preparingSale ? "Calculating..." : "Review & Checkout (F2)"}
                </button>
              </div>
            </section>
          </div>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* 2. PURCHASES WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "purchases" && (
        <main className="purchase-workspace">
          <div className="purchase-layout-grid">
            {/* Left Column: Supplier & Items */}
            <section className="panel-card">
              <div className="panel-header">
                <div>
                  <h2 className="panel-title">Purchase Order Details</h2>
                  <p className="panel-desc">Record inbound goods, inventory restock, and supplier payable.</p>
                </div>
              </div>

              {/* Supplier Selector */}
              <div className="form-group" style={{ marginBottom: "1.25rem" }}>
                <label className="field-label">Supplier Entity</label>
                <div className="supplier-select-row">
                  <select
                    value={selectedSupplierId}
                    onChange={(e) => setSelectedSupplierId(e.target.value)}
                    className="select-field"
                  >
                    {suppliers.map((s) => (
                      <option key={s.id} value={s.id}>
                        {s.name} {s.phone ? `(${s.phone})` : ""} — Outstanding: {formatCurrencyInr(s.currentOutstandingCents)}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={() => setShowAddSupplierModal(true)}
                  >
                    + New Supplier
                  </button>
                </div>
              </div>

              {/* Barcode Search Form */}
              <form onSubmit={handlePurchaseBarcodeSubmit} className="purchase-search-form" style={{ marginBottom: "0.75rem" }}>
                <input
                  type="text"
                  placeholder="Scan barcode or type product name... [Enter to add]"
                  value={purchaseBarcode}
                  onChange={(e) => setPurchaseBarcode(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Escape" && purchaseBarcode) {
                      e.preventDefault();
                      setPurchaseBarcode("");
                    }
                  }}
                  className="purchase-search-input"
                />
                <button type="submit" className="btn btn-secondary">
                  Add Item
                </button>
              </form>

              {(() => {
                const hasPurchaseQuery = purchaseBarcode.trim().length > 0;
                const visiblePurchaseProducts = hasPurchaseQuery
                  ? purchaseSearchResults
                  : purchaseProducts.slice(0, 50);

                return (
                  <>
                    {hasPurchaseQuery && (
                      <div
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          gap: "0.5rem",
                          marginBottom: "0.5rem",
                          fontSize: "0.82rem",
                          color: purchaseSearchError ? "#b91c1c" : "#64748b",
                        }}
                      >
                        <span>
                          {purchaseSearching
                            ? "Searching products..."
                            : purchaseSearchError
                              ? `Search failed: ${purchaseSearchError}`
                              : purchaseSearchResults.length === 0
                                ? `No active products found for "${purchaseBarcode.trim()}".`
                                : `${purchaseSearchResults.length} matching ${purchaseSearchResults.length === 1 ? "product" : "products"
                                } (click or press Enter to add)`}
                        </span>
                        <div style={{ display: "flex", gap: "0.5rem" }}>
                          {purchaseSearchError && (
                            <button
                              type="button"
                              className="btn btn-secondary"
                              style={{ padding: "0.15rem 0.5rem", fontSize: "0.75rem" }}
                              onClick={() => void runPurchaseProductSearch(purchaseBarcode)}
                            >
                              Retry
                            </button>
                          )}
                          <button
                            type="button"
                            className="btn btn-secondary"
                            style={{ padding: "0.15rem 0.5rem", fontSize: "0.75rem" }}
                            onClick={() => setPurchaseBarcode("")}
                          >
                            Clear
                          </button>
                        </div>
                      </div>
                    )}

                    {!hasPurchaseQuery && purchaseProducts.length > 50 && (
                      <div style={{ marginBottom: "0.4rem", fontSize: "0.78rem", color: "#64748b" }}>
                        Showing first 50 of {purchaseProducts.length} active products. Type a name or barcode to search all items.
                      </div>
                    )}

                    {/* Products Fast Shelf */}
                    <div className="catalog-shelf-container">
                      {visiblePurchaseProducts.length === 0 ? (
                        <div style={{ padding: "0.75rem", color: "#64748b", fontSize: "0.85rem" }}>
                          {hasPurchaseQuery
                            ? purchaseSearching
                              ? "Searching catalog..."
                              : purchaseSearchError
                                ? "Unable to load matching products."
                                : "No matching products found."
                            : loadingPurchases
                              ? "Loading products..."
                              : "No active products available."}
                        </div>
                      ) : (
                        visiblePurchaseProducts.map((p) => {
                          const stockDisplay = formatStockWithUnit(p.currentQuantity, p.unit);
                          const isLow = p.currentQuantity <= 5000;
                          const isOut = p.currentQuantity <= 0;
                          return (
                            <div
                              key={p.id}
                              role="button"
                              tabIndex={0}
                              className="catalog-chip"
                              onClick={() => addProductToPurchase(p)}
                              onKeyDown={(e) => {
                                if (e.key === "Enter" || e.key === " ") {
                                  e.preventDefault();
                                  addProductToPurchase(p);
                                }
                              }}
                              title={`Add ${p.name}${p.barcode ? ` (${p.barcode})` : ""}`}
                            >
                              <span className="chip-title">{p.name}</span>
                              {p.barcode && (
                                <span
                                  style={{
                                    fontSize: "0.72rem",
                                    color: "#64748b",
                                    fontFamily: "monospace",
                                    display: "block",
                                  }}
                                >
                                  {p.barcode}
                                </span>
                              )}
                              <div className="chip-meta">
                                <span className="chip-price">
                                  Cost: {formatUnitPriceLabel(p.costPriceCents, p.unit, p.productType)}
                                </span>
                                <span className={`chip-stock ${isOut ? "stock-out" : isLow ? "stock-low" : "stock-in"}`}>
                                  {isOut ? "OUT" : stockDisplay}
                                </span>
                              </div>
                            </div>
                          );
                        })
                      )}
                    </div>
                  </>
                );
              })()}

              {/* Purchase Items Table */}
              <div className="items-table-container">
                <table className="items-table">
                  <thead>
                    <tr>
                      <th style={{ width: "38%" }}>Product</th>
                      <th style={{ width: "22%" }}>Quantity</th>
                      <th style={{ width: "22%" }}>Buying Price (₹)</th>
                      <th style={{ width: "12%" }}>Total (₹)</th>
                      <th style={{ width: "6%", textAlign: "center" }}></th>
                    </tr>
                  </thead>
                  <tbody>
                    {purchaseItems.length === 0 ? (
                      <tr>
                        <td colSpan={5} className="empty-table-state">
                          <div className="empty-text">No items in purchase order</div>
                          <div className="empty-hint">Scan barcode or click a product above</div>
                        </td>
                      </tr>
                    ) : (
                      purchaseItems.map((item) => {
                        const lineTotal = formatLineTotalInr(item.quantityMillie, item.unitCostCents);
                        const purchaseUnitSuffix = getPosCartUnitSuffix(item.unit);
                        return (
                          <tr key={item.id}>
                            <td>
                              <div className="item-name-cell">
                                <span className="item-name">{item.productName}</span>
                                <span className="type-badge">{item.productType}</span>
                              </div>
                            </td>
                            <td>
                              <div className="qty-input-group">
                                <input
                                  type="number"
                                  step="0.001"
                                  min="0.001"
                                  value={item.quantityDisplay}
                                  onChange={(e) => handlePurchaseQuantityChange(item.id, e.target.value)}
                                  className="qty-input"
                                />
                                {purchaseUnitSuffix && <span className="qty-unit">{purchaseUnitSuffix}</span>}
                              </div>
                            </td>
                            <td>
                              <input
                                type="number"
                                step="0.01"
                                min="0.01"
                                value={item.unitCostRupees}
                                onChange={(e) => handlePurchaseUnitCostChange(item.id, e.target.value)}
                                className="cost-input"
                              />
                            </td>
                            <td>
                              <span className="line-total">{lineTotal}</span>
                            </td>
                            <td className="draft-row-remove-cell" style={{ textAlign: "center" }}>
                              <button
                                type="button"
                                className="delete-row-btn"
                                onClick={() => removePurchaseItem(item.id)}
                              >
                                &times;
                              </button>
                            </td>
                          </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
              </div>
            </section>

            {/* Right Column: Purchase Settlement Card */}
            <section className="panel-card settlement-card">
              <div className="panel-header">
                <div>
                  <h2 className="panel-title">Payment & Ledger</h2>
                  <p className="panel-desc">Record cash/bank outflow or supplier credit payable.</p>
                </div>
              </div>

              <div className="totals-summary-card">
                <div className="totals-row">
                  <span className="totals-label">Order Subtotal</span>
                  <span className="totals-value">{formatCurrencyInr(estimatedPurchaseSubtotalCents)}</span>
                </div>
                <div className="totals-row">
                  <span className="totals-label">Amount Paid</span>
                  <span className="totals-value text-emerald">{formatCurrencyInr(purchasePaidCents)}</span>
                </div>
                <div className="totals-divider" />
                <div className="totals-row totals-highlight">
                  <span className="totals-label">Payable Credit Due</span>
                  <span className="totals-value text-amber">{formatCurrencyInr(estimatedPurchaseDueCents)}</span>
                </div>
              </div>

              <div className="settlement-controls">
                <div className="form-group">
                  <label className="field-label">Amount Paid Now (₹)</label>
                  <input
                    type="number"
                    step="0.01"
                    min="0"
                    value={paidAmountRupees}
                    onChange={(e) => setPaidAmountRupees(e.target.value)}
                    className="input-field"
                  />
                </div>

                {purchasePaidCents > 0 && (
                  <div className="form-group">
                    <label className="field-label">Payment Method</label>
                    <select
                      value={purchasePaymentMethod}
                      onChange={(e) => setPurchasePaymentMethod(e.target.value as PaymentMethod)}
                      className="select-field"
                    >
                      <option value="CASH">CASH (Physical Currency)</option>
                      <option value="UPI">UPI (Online Direct)</option>
                      <option value="BANK_TRANSFER">BANK TRANSFER (IMPS / NEFT)</option>
                      <option value="CARD">CARD (Debit / Credit)</option>
                      <option value="OTHER">OTHER</option>
                    </select>
                  </div>
                )}
              </div>

              <div className="panel-actions" style={{ marginTop: "auto" }}>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={handlePreparePurchase}
                  disabled={purchaseItems.length === 0 || preparingPurchase}
                  style={{ width: "100%" }}
                >
                  {preparingPurchase ? "Validating..." : "Review & Prepare Purchase"}
                </button>
              </div>
            </section>
          </div>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE B / FEATURE 1: SUPPLIERS DIRECTORY & SUPPLIER PAYMENTS WORKSPACE                 */}
      {/* ======================================================================================== */}
      {activeTab === "suppliers" && (
        <main className="purchase-workspace">
          <div className="master-detail-layout-grid">
            {/* Left Column: Supplier Directory & Search */}
            <section className="panel-card" style={{ display: "flex", flexDirection: "column" }}>
              <div className="panel-header">
                <div>
                  <h2 className="panel-title">Supplier Directory</h2>
                  <p className="panel-desc">Maintain vendor profiles, track outstanding payables, and record settlements.</p>
                </div>
                <div style={{ display: "flex", gap: "0.5rem" }}>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    style={{ fontSize: "0.8rem", padding: "0.35rem 0.75rem" }}
                    onClick={() => void loadSuppliersDirectory()}
                    disabled={loadingSuppliers}
                  >
                    {loadingSuppliers ? "Refreshing..." : "Refresh"}
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ fontSize: "0.8rem", padding: "0.35rem 0.75rem" }}
                    onClick={() => setShowAddSupplierModal(true)}
                  >
                    + New Supplier
                  </button>
                </div>
              </div>

              {/* Total Store-wide Supplier Outstanding Metric Banner */}
              <div className="khata-summary-banner suppliers-summary-banner">
                <div className="banner-metric">
                  <span className="banner-label">Total Supplier Payables Outstanding</span>
                  <div className="banner-amount">
                    ₹{((suppliersSummary?.totalOutstandingCents ?? 0) / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                  </div>
                </div>
                <div className="banner-badge-group">
                  <div className="banner-sub-pill">
                    {(suppliersSummary?.suppliers ?? []).filter((s) => s.currentOutstandingCents > 0).length} Due Accounts
                  </div>
                  <div className="banner-sub-pill">
                    {(suppliersSummary?.suppliers ?? []).length} Total Suppliers
                  </div>
                </div>
              </div>

              {/* Search Bar */}
              <div style={{ marginBottom: "1rem" }}>
                <input
                  type="text"
                  placeholder="Search suppliers by name or phone..."
                  value={supplierSearchQuery}
                  onChange={(e) => setSupplierSearchQuery(e.target.value)}
                  className="input-search"
                />
              </div>

              {/* Supplier Cards List */}
              <div className="khata-list-container" style={{ flex: 1, overflowY: "auto", display: "flex", flexDirection: "column", gap: "0.6rem" }}>
                {(suppliersSummary?.suppliers ?? [])
                  .filter((s) => {
                    const q = supplierSearchQuery.toLowerCase().trim();
                    if (!q) return true;
                    return (
                      s.name.toLowerCase().includes(q) ||
                      (s.phone && s.phone.toLowerCase().includes(q))
                    );
                  })
                  .map((supplier) => {
                    const isSelected = selectedSupplier?.id === supplier.id;
                    const hasDue = supplier.currentOutstandingCents > 0;
                    return (
                      <div
                        key={supplier.id}
                        className={`khata-customer-card ${isSelected ? "active-card" : ""}`}
                        onClick={() => handleSelectSupplier(supplier)}
                      >
                        <div className="khata-card-header">
                          <span className="khata-customer-name">{supplier.name}</span>
                          <span className={`khata-status-badge ${hasDue ? "badge-due" : "badge-settled"}`}>
                            {hasDue ? "PAYABLE DUE" : "SETTLED"}
                          </span>
                        </div>
                        <div className="khata-card-meta">
                          {supplier.phone && <span className="khata-phone">📞 {supplier.phone}</span>}
                          {supplier.address && <span className="khata-address">📍 {supplier.address}</span>}
                        </div>
                        <div className="khata-card-footer">
                          <span className="khata-balance-label">Outstanding Payable:</span>
                          <span className={`khata-balance-amount ${hasDue ? "text-due" : "text-settled"}`}>
                            ₹{(supplier.currentOutstandingCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                          </span>
                        </div>
                      </div>
                    );
                  })}
                {(!suppliersSummary || suppliersSummary.suppliers.length === 0) && !loadingSuppliers && (
                  <div className="empty-table-state">
                    <div className="empty-text">No Suppliers Found</div>
                    <div className="empty-hint">Registered trade suppliers and purchase vendors will appear here</div>
                  </div>
                )}
              </div>
            </section>

            {/* Right Column: Supplier Detail & Deterministic Ledger History */}
            <section className="panel-card" style={{ display: "flex", flexDirection: "column" }}>
              {!selectedSupplier ? (
                <div className="khata-empty-selection">
                  <div className="khata-empty-icon">🏢</div>
                  <h3 className="panel-title" style={{ fontSize: "1.15rem", marginBottom: "0.4rem" }}>
                    Select a Supplier Account
                  </h3>
                  <p className="panel-desc" style={{ maxWidth: "380px", textAlign: "center" }}>
                    Click on any supplier from the directory on the left to inspect their ledger history and record payments against outstanding balances.
                  </p>
                </div>
              ) : (
                <>
                  {/* Selected Supplier Header Banner */}
                  <div className="khata-detail-header">
                    <div>
                      <div style={{ display: "flex", alignItems: "center", gap: "0.5rem" }}>
                        <h2 className="panel-title" style={{ fontSize: "1.35rem" }}>
                          {selectedSupplier.name}
                        </h2>
                        <span className={`khata-status-badge ${selectedSupplier.currentOutstandingCents > 0 ? "badge-due" : "badge-settled"}`}>
                          {selectedSupplier.currentOutstandingCents > 0 ? "PAYABLE DUE" : "SETTLED"}
                        </span>
                      </div>
                      <div className="panel-desc" style={{ marginTop: "0.2rem" }}>
                        {selectedSupplier.phone && <span>Phone: {selectedSupplier.phone} • </span>}
                        {selectedSupplier.address && <span>Address: {selectedSupplier.address}</span>}
                      </div>
                    </div>

                    <div className="khata-header-action-block">
                      <div className="khata-balance-summary-box">
                        <span className="balance-box-label">Current Outstanding Balance</span>
                        <div className="balance-box-val" style={{ color: selectedSupplier.currentOutstandingCents > 0 ? "#f87171" : "#34d399" }}>
                          ₹{(selectedSupplier.currentOutstandingCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                        </div>
                      </div>
                      <button
                        type="button"
                        className="btn btn-primary"
                        onClick={handleOpenSupplierPaymentModal}
                        disabled={selectedSupplier.currentOutstandingCents <= 0}
                        style={{ height: "42px", padding: "0 1.25rem", whiteSpace: "nowrap", flexShrink: 0 }}
                      >
                        + Record Payment
                      </button>
                    </div>
                  </div>

                  {/* Ledger Table Section */}
                  <div style={{ marginTop: "1rem", flex: 1, display: "flex", flexDirection: "column", minHeight: 0 }}>
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "0.5rem" }}>
                      <span className="form-section-title" style={{ fontSize: "0.85rem", textTransform: "uppercase", letterSpacing: "0.05em", color: "var(--text-secondary)" }}>
                        Deterministic Supplier Ledger Audit Trail ({formatCountLabel(supplierLedgerHistory.length, "entry", "entries")})
                      </span>
                      {loadingSupplierLedger && <span style={{ fontSize: "0.75rem", color: "var(--accent-cyan)" }}>Loading ledger...</span>}
                    </div>

                    <div className="items-table-container" style={{ flex: 1, overflowY: "auto" }}>
                      <table className="items-table ledger-items-table">
                        <thead>
                          <tr>
                            <th style={{ minWidth: "110px" }}>Date &amp; Time</th>
                            <th style={{ minWidth: "120px" }}>Type</th>
                            <th style={{ minWidth: "110px" }}>Reference</th>
                            <th className="col-num" style={{ textAlign: "right", minWidth: "105px" }}>Payable (+)</th>
                            <th className="col-num" style={{ textAlign: "right", minWidth: "105px" }}>Settled (-)</th>
                            <th className="col-num" style={{ textAlign: "right", minWidth: "110px" }}>Balance</th>
                            <th style={{ minWidth: "170px" }}>Notes / Actor</th>
                          </tr>
                        </thead>
                        <tbody>
                          {supplierLedgerHistory.length === 0 ? (
                            <tr>
                              <td colSpan={7} className="empty-table-state">
                                <div className="empty-text">No Ledger Records</div>
                                <div className="empty-hint">Ledger entries will appear as purchases, returns, or payments occur</div>
                              </td>
                            </tr>
                          ) : (
                            supplierLedgerHistory.map((entry) => {
                              const isPayableIncrease = entry.entryType === "PURCHASE_CREDIT";
                              const isPayableReduction = entry.entryType === "PAYMENT_MADE" || entry.entryType === "RETURN_DEBIT";
                              const formattedDate = formatHistoryDate(entry.createdAt);
                              const formattedTime = formatHistoryTime(entry.createdAt);

                              return (
                                <tr key={entry.id}>
                                  <td>
                                    <div style={{ fontWeight: 600 }}>{formattedDate}</div>
                                    <div style={{ fontSize: "0.75rem", color: "var(--text-tertiary)" }}>{formattedTime}</div>
                                  </td>
                                  <td>
                                    <span
                                      className={`badge ${entry.entryType === "PAYMENT_MADE"
                                        ? "badge-success"
                                        : entry.entryType === "PURCHASE_CREDIT"
                                          ? "badge-warning"
                                          : "badge-info"
                                        }`}
                                      style={{ fontSize: "0.7rem", padding: "0.2rem 0.5rem" }}
                                    >
                                      {entry.entryType === "PAYMENT_MADE"
                                        ? "PAYMENT MADE"
                                        : entry.entryType === "PURCHASE_CREDIT"
                                          ? "PURCHASE INVOICE"
                                          : "PURCHASE RETURN"}
                                    </span>
                                  </td>
                                  <td>
                                    <span style={{ fontFamily: "var(--font-mono)", fontSize: "0.75rem", color: "var(--text-secondary)" }}>
                                      {entry.referenceType}: {entry.referenceId.slice(-8)}
                                    </span>
                                  </td>
                                  <td className="col-num" style={{ textAlign: "right", fontFamily: "var(--font-mono)", color: isPayableIncrease ? "#f87171" : "var(--text-tertiary)" }}>
                                    {isPayableIncrease ? `+${formatCurrencyInr(entry.amountCents)}` : "—"}
                                  </td>
                                  <td className="col-num" style={{ textAlign: "right", fontFamily: "var(--font-mono)", color: isPayableReduction ? "#34d399" : "var(--text-tertiary)" }}>
                                    {isPayableReduction ? `-${formatCurrencyInr(entry.amountCents)}` : "—"}
                                  </td>
                                  <td className="col-num" style={{ textAlign: "right", fontFamily: "var(--font-mono)", fontWeight: 700 }}>
                                    {formatCurrencyInr(entry.balanceAfterCents)}
                                  </td>
                                  <td>
                                    <div style={{ fontSize: "0.8rem", color: "var(--text-primary)" }}>
                                      {entry.notes || <span style={{ color: "var(--text-tertiary)", fontStyle: "italic" }}>No notes</span>}
                                    </div>
                                    <div style={{ fontSize: "0.7rem", color: "var(--text-secondary)", overflowWrap: "anywhere" }}>
                                      By: {entry.userName || entry.userId}
                                    </div>
                                  </td>
                                </tr>
                              );
                            })
                          )}
                        </tbody>
                      </table>
                    </div>
                  </div>
                </>
              )}
            </section>
          </div>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE B / FEATURE 2: EXPENSES WORKSPACE                                                */}
      {/* ======================================================================================== */}
      {activeTab === "expenses" && (
        <main className="purchase-workspace workspace-scrollable expenses-workspace">
          <div style={{ display: "flex", flexDirection: "column", gap: "1.25rem", width: "100%", minWidth: 0 }}>
            {/* Header with Title, Description, and Actions */}
            <div className="panel-card" style={{ marginBottom: 0 }}>
              <div className="panel-header" style={{ marginBottom: 0, paddingBottom: 0, borderBottom: "none" }}>
                <div>
                  <h1 className="panel-title" style={{ fontSize: "1.4rem", display: "flex", alignItems: "center", gap: "0.5rem" }}>
                    <span>💳</span> Business Expenses
                  </h1>
                  <p className="panel-desc">
                    Record, categorize, and audit merchant operating expenses, utility bills, and business overheads.
                  </p>
                </div>
                <div style={{ display: "flex", gap: "0.6rem" }}>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={() => void loadExpensesSummary()}
                    disabled={loadingExpenses}
                  >
                    {loadingExpenses ? "Refreshing..." : "↻ Refresh"}
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ background: "linear-gradient(135deg, #ec4899 0%, #be185d 100%)", borderColor: "#f472b6" }}
                    onClick={handleOpenAddExpenseModal}
                  >
                    + Record Expense
                  </button>
                </div>
              </div>
            </div>

            {!expensesSummary ? (
              <div className="panel-card" role="status">
                {loadingExpenses ? "Loading expenses…" : "Expenses unavailable. Select Refresh to try again."}
              </div>
            ) : (
            <>
            <div className="khata-summary-banner expenses-summary-banner">
              <div className="banner-metric">
                <span className="banner-label">Total expenses · All records</span>
                <div className="banner-amount">
                  {formatCurrencyInr(expensesSummary?.totalExpenseCents ?? expensesSummary?.totalAmountCents)}
                </div>
              </div>
              <div className="banner-badge-group">
                <div className="banner-sub-pill">
                  {formatCountLabel(expensesSummary.expenses.length, "recorded voucher", "recorded vouchers")}
                </div>
                <div className="banner-sub-pill">
                  {(expensesSummary?.categories ?? []).length} Categories Available
                </div>
              </div>
            </div>

            {/* Controls: Filter by Category & Search */}
            <div className="panel-card" style={{ padding: "0.85rem 1rem" }}>
              <div style={{ display: "flex", gap: "1rem", alignItems: "center", flexWrap: "wrap" }}>
                <div style={{ flex: 1, minWidth: "220px" }}>
                  <input
                    type="text"
                    placeholder="Search by expense title, notes, or actor..."
                    value={expenseSearchQuery}
                    onChange={(e) => setExpenseSearchQuery(e.target.value)}
                    className="input-field"
                    style={{ margin: 0 }}
                  />
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: "0.5rem" }}>
                  <label style={{ fontSize: "0.8rem", color: "var(--text-secondary)", whiteSpace: "nowrap" }}>
                    Category:
                  </label>
                  <select
                    value={expenseCategoryFilter}
                    onChange={(e) => setExpenseCategoryFilter(e.target.value)}
                    className="select-field"
                    style={{ margin: 0, minWidth: "160px" }}
                  >
                    <option value="ALL">All Categories</option>
                    {(expensesSummary?.categories ?? [
                      "RENT", "ELECTRICITY", "WATER", "INTERNET", "TRANSPORT", "SALARY",
                      "MAINTENANCE", "PACKAGING", "MISCELLANEOUS", "UTILITIES", "TEA_SNACKS", "OTHER",
                    ]).map((cat: string) => (
                      <option key={cat} value={cat}>
                        {cat.replace("_", " ")}
                      </option>
                    ))}
                  </select>
                </div>
                {expenseSearchQuery || expenseCategoryFilter !== "ALL" ? (
                  <button
                    type="button"
                    className="btn btn-secondary"
                    style={{ fontSize: "0.75rem", padding: "0.35rem 0.6rem" }}
                    onClick={() => {
                      setExpenseSearchQuery("");
                      setExpenseCategoryFilter("ALL");
                    }}
                  >
                    Clear Filters
                  </button>
                ) : null}
              </div>
            </div>

            {/* Expenses List Table */}
            <section className="panel-card" style={{ flex: 1 }}>
              <div className="panel-header">
                <h3 className="panel-title" style={{ fontSize: "1.1rem" }}>Expense Ledger &amp; Audit Trail</h3>
                <span style={{ fontSize: "0.8rem", color: "var(--text-secondary)" }}>
                  Showing{" "}
                  {formatCountLabel(
                    (expensesSummary?.expenses ?? []).filter((e) => {
                      const matchesCat = expenseCategoryFilter === "ALL" || e.category === expenseCategoryFilter;
                      const q = expenseSearchQuery.toLowerCase().trim();
                      const matchesSearch =
                        !q ||
                        e.expenseName.toLowerCase().includes(q) ||
                        (e.notes && e.notes.toLowerCase().includes(q)) ||
                        (e.userName && e.userName.toLowerCase().includes(q));
                      return matchesCat && matchesSearch;
                    }).length,
                    "entry",
                    "entries"
                  )}
                </span>
              </div>

              <div className="table-container">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th style={{ minWidth: "110px" }}>Date &amp; Time</th>
                      <th style={{ minWidth: "180px" }}>Expense Name</th>
                      <th style={{ minWidth: "110px" }}>Category</th>
                      <th style={{ textAlign: "right", minWidth: "115px" }}>Amount (₹)</th>
                      <th style={{ minWidth: "135px" }}>Recorded By</th>
                      <th style={{ minWidth: "220px" }}>Notes / Reference</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(() => {
                      const filtered = (expensesSummary?.expenses ?? []).filter((e) => {
                        const matchesCat = expenseCategoryFilter === "ALL" || e.category === expenseCategoryFilter;
                        const q = expenseSearchQuery.toLowerCase().trim();
                        const matchesSearch =
                          !q ||
                          e.expenseName.toLowerCase().includes(q) ||
                          (e.notes && e.notes.toLowerCase().includes(q)) ||
                          (e.userName && e.userName.toLowerCase().includes(q));
                        return matchesCat && matchesSearch;
                      });

                      if (filtered.length === 0) {
                        return (
                          <tr>
                            <td colSpan={6} style={{ textAlign: "center", padding: "3rem", color: "var(--text-tertiary)" }}>
                              <div style={{ fontSize: "2rem", marginBottom: "0.5rem" }}>💳</div>
                              <div style={{ fontSize: "0.95rem", color: "var(--text-secondary)", marginBottom: "0.25rem" }}>
                                {expenseSearchQuery || expenseCategoryFilter !== "ALL"
                                  ? "No expenses matched your filter criteria."
                                  : "No business expenses recorded yet."}
                              </div>
                              {!expenseSearchQuery && expenseCategoryFilter === "ALL" && (
                                <div style={{ fontSize: "0.8rem" }}>
                                  Select <strong>+ Record Expense</strong> above to record your first expense.
                                </div>
                              )}
                            </td>
                          </tr>
                        );
                      }

                      return filtered.map((item: ExpenseItem) => (
                        <tr key={item.id}>
                          <td style={{ fontFamily: "var(--font-mono)", fontSize: "0.8rem", color: "var(--text-secondary)", whiteSpace: "nowrap" }}>
                            <div>{item.expenseDate}</div>
                            {item.expenseTime && (
                              <div style={{ fontSize: "0.72rem", color: "var(--text-tertiary)" }}>{item.expenseTime}</div>
                            )}
                          </td>
                          <td>
                            <div style={{ fontWeight: 600, color: "var(--text-primary)" }}>
                              {item.expenseName}
                            </div>
                            <div style={{ fontSize: "0.7rem", fontFamily: "var(--font-mono)", color: "var(--text-tertiary)" }}>
                              ID: {item.id}
                            </div>
                          </td>
                          <td>
                            <span
                              className="badge"
                              style={{
                                background: "#FDF2F8",
                                color: "#9D174D",
                                border: "1px solid #FBCFE8",
                                fontSize: "0.7rem",
                                padding: "0.2rem 0.5rem",
                              }}
                            >
                              {item.category.replace("_", " ")}
                            </span>
                          </td>
                          <td style={{ textAlign: "right", fontFamily: "var(--font-mono)", fontSize: "0.95rem", fontWeight: 700, color: "#BE185D", whiteSpace: "nowrap" }}>
                            {formatCurrencyInr(item.amountCents)}
                          </td>
                          <td>
                            <div style={{ fontSize: "0.82rem", color: "var(--text-primary)", whiteSpace: "nowrap" }}>
                              👤 {item.userName || item.userId}
                            </div>
                            <div style={{ fontSize: "0.7rem", color: "var(--text-tertiary)", fontFamily: "var(--font-mono)", overflowWrap: "anywhere" }}>
                              {item.userId}
                            </div>
                          </td>
                          <td style={{ fontSize: "0.8rem", color: "var(--text-secondary)" }}>
                            {item.notes ? (
                              <span>{item.notes}</span>
                            ) : (
                              <span style={{ color: "var(--text-tertiary)", fontStyle: "italic" }}>—</span>
                            )}
                          </td>
                        </tr>
                      ));
                    })()}
                  </tbody>
                </table>
              </div>
            </section>
            </>
            )}
          </div>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE B / FEATURE 3: UNIFIED SALES & PURCHASE HISTORY WORKSPACE                       */}
      {/* ======================================================================================== */}
      {activeTab === "transactions" && (
        <main className="purchase-workspace workspace-scrollable">
          <div style={{ display: "flex", flexDirection: "column", gap: "1.25rem", width: "100%", minWidth: 0 }}>
            {/* Header with Title, Description, and Actions */}
            <div className="panel-card" style={{ marginBottom: 0 }}>
              <div className="panel-header" style={{ marginBottom: 0, paddingBottom: 0, borderBottom: "none" }}>
                <div>
                  <h1 className="panel-title" style={{ fontSize: "1.4rem", display: "flex", alignItems: "center", gap: "0.5rem" }}>
                    <span>📜</span> Transaction History
                  </h1>
                  <p className="panel-desc">
                    Unified audit trail across sales, purchases, operating expenses, and customer/supplier returns.
                  </p>
                </div>
                <div style={{ display: "flex", gap: "0.6rem" }}>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={() => void loadUnifiedHistory()}
                    disabled={loadingHistory}
                  >
                    {loadingHistory ? "Refreshing..." : "↻ Refresh"}
                  </button>
                </div>
              </div>
            </div>

            {/* Metric KPI Banner */}
            <div
              className="khata-summary-banner"
              style={{
                display: "grid",
                gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))",
                gap: "1rem",
                background: "linear-gradient(135deg, rgba(99, 102, 241, 0.12) 0%, rgba(13, 20, 36, 0.85) 100%)",
                borderColor: "rgba(99, 102, 241, 0.3)",
              }}
            >
              <div className="banner-metric">
                <span className="banner-label" style={{ color: "#34d399" }}>Total Sales</span>
                <div className="banner-amount" style={{ color: "#10b981", fontSize: "1.25rem" }}>
                  {formatCurrencyInr(unifiedHistorySummary?.totalSalesCents)}
                </div>
              </div>

              <div className="banner-metric">
                <span className="banner-label" style={{ color: "#60a5fa" }}>Total Purchases</span>
                <div className="banner-amount" style={{ color: "#3b82f6", fontSize: "1.25rem" }}>
                  {formatCurrencyInr(unifiedHistorySummary?.totalPurchasesCents)}
                </div>
              </div>

              <div className="banner-metric">
                <span className="banner-label" style={{ color: "#f472b6" }}>Total Expenses</span>
                <div className="banner-amount" style={{ color: "#ec4899", fontSize: "1.25rem" }}>
                  {formatCurrencyInr(unifiedHistorySummary?.totalExpensesCents)}
                </div>
              </div>

              <div className="banner-metric">
                <span className="banner-label" style={{ color: "#fbbf24" }}>Total Returns</span>
                <div className="banner-amount" style={{ color: "#f59e0b", fontSize: "1.25rem" }}>
                  {formatCurrencyInr(unifiedHistorySummary?.totalReturnsCents)}
                </div>
              </div>

              <div className="banner-metric">
                <span className="banner-label" style={{ color: (unifiedHistorySummary?.netCashflowCents || 0) >= 0 ? "#a7f3d0" : "#fca5a5" }}>
                  Net Cashflow
                </span>
                <div
                  className="banner-amount"
                  style={{
                    color: (unifiedHistorySummary?.netCashflowCents || 0) >= 0 ? "#10b981" : "#ef4444",
                    fontSize: "1.25rem",
                  }}
                >
                  {formatSignedCurrencyInr(unifiedHistorySummary?.netCashflowCents)}
                </div>
              </div>
            </div>

            {/* Filter & Search Bar */}
            <div className="panel-card" style={{ display: "flex", flexDirection: "column", gap: "0.85rem" }}>
              <div style={{ display: "flex", flexWrap: "wrap", gap: "0.75rem", alignItems: "center", justifyContent: "space-between" }}>
                {/* Search Input */}
                <div style={{ flex: "1 1 260px", maxWidth: "420px" }}>
                  <input
                    type="text"
                    className="input-search"
                    placeholder="Search by ref #, counterparty, description, staff..."
                    value={historySearchQuery}
                    onChange={(e) => {
                      setHistorySearchQuery(e.target.value);
                      setHistoryVisibleCount(50);
                    }}
                    style={{ width: "100%" }}
                  />
                </div>

                {/* Type Filter Pills */}
                <div style={{ display: "flex", gap: "0.4rem", flexWrap: "wrap" }}>
                  {(["ALL", "SALES", "PURCHASES", "EXPENSES", "RETURNS"] as const).map((t) => (
                    <button
                      key={t}
                      type="button"
                      className={`filter-pill ${historyTypeFilter === t ? "active" : ""}`}
                      onClick={() => {
                        setHistoryTypeFilter(t);
                        setHistoryVisibleCount(50);
                      }}
                      style={{
                        padding: "0.35rem 0.75rem",
                        fontSize: "0.8rem",
                        borderRadius: "9999px",
                        fontWeight: 600,
                        cursor: "pointer",
                      }}
                    >
                      {t === "ALL" ? "All Types" : t}
                    </button>
                  ))}
                </div>
              </div>

              {/* Period / Date Filter */}
              <div style={{ display: "flex", flexWrap: "wrap", gap: "0.5rem", alignItems: "center" }}>
                <span style={{ fontSize: "0.75rem", color: "var(--text-tertiary)", fontWeight: 600, textTransform: "uppercase" }}>
                  Period:
                </span>
                {(["ALL", "TODAY", "YESTERDAY", "LAST_7_DAYS", "LAST_30_DAYS", "CUSTOM"] as const).map((d) => (
                  <button
                    key={d}
                    type="button"
                    className={`filter-pill ${historyDateFilter === d ? "active" : ""}`}
                    onClick={() => {
                      setHistoryDateFilter(d);
                      setHistoryVisibleCount(50);
                    }}
                    style={{
                      padding: "0.25rem 0.65rem",
                      fontSize: "0.75rem",
                      borderRadius: "6px",
                      cursor: "pointer",
                    }}
                  >
                    {d.replace(/_/g, " ")}
                  </button>
                ))}

                {historyDateFilter === "CUSTOM" && (
                  <div style={{ display: "flex", gap: "0.5rem", alignItems: "center", marginLeft: "0.5rem" }}>
                    <input
                      type="date"
                      value={historyCustomStartDate}
                      onChange={(e) => {
                        setHistoryCustomStartDate(e.target.value);
                        setHistoryVisibleCount(50);
                      }}
                      style={{
                        padding: "0.25rem 0.5rem",
                        fontSize: "0.75rem",
                        background: "rgba(15, 23, 42, 0.6)",
                        border: "1px solid var(--border-medium)",
                        borderRadius: "4px",
                        color: "var(--text-primary)",
                      }}
                    />
                    <span style={{ fontSize: "0.75rem", color: "var(--text-tertiary)" }}>to</span>
                    <input
                      type="date"
                      value={historyCustomEndDate}
                      onChange={(e) => {
                        setHistoryCustomEndDate(e.target.value);
                        setHistoryVisibleCount(50);
                      }}
                      style={{
                        padding: "0.25rem 0.5rem",
                        fontSize: "0.75rem",
                        background: "rgba(15, 23, 42, 0.6)",
                        border: "1px solid var(--border-medium)",
                        borderRadius: "4px",
                        color: "var(--text-primary)",
                      }}
                    />
                  </div>
                )}
              </div>
            </div>

            {/* Transactions Table Panel */}
            <section className="panel-card" style={{ display: "flex", flexDirection: "column" }}>
              <div className="table-responsive">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th style={{ width: "135px" }}>Date &amp; Time</th>
                      <th style={{ width: "130px" }}>Type</th>
                      <th style={{ width: "130px" }}>Reference #</th>
                      <th>Description</th>
                      <th>Counterparty</th>
                      <th style={{ textAlign: "right", width: "110px" }}>Amount</th>
                      <th style={{ textAlign: "center", width: "130px" }}>Payment</th>
                      <th style={{ width: "100px" }}>Recorded By</th>
                      <th style={{ textAlign: "center", width: "80px" }}>Action</th>
                    </tr>
                  </thead>
                  <tbody>
                    {loadingHistory && (!unifiedHistorySummary || unifiedHistorySummary.transactions.length === 0) ? (
                      <tr>
                        <td colSpan={9} style={{ textAlign: "center", padding: "2.5rem", color: "var(--text-secondary)" }}>
                          Loading transaction history...
                        </td>
                      </tr>
                    ) : filteredHistoryTransactions.length === 0 ? (
                      <tr>
                        <td colSpan={9} style={{ textAlign: "center", padding: "2.5rem", color: "var(--text-secondary)" }}>
                          No transactions found matching your search or filters.
                        </td>
                      </tr>
                    ) : (
                      filteredHistoryTransactions.slice(0, historyVisibleCount).map((tx) => {
                        let typeBadgeColor = "#3b82f6";
                        let typeBadgeBg = "rgba(59, 130, 246, 0.15)";
                        let typeLabel: string = tx.transactionType;

                        if (tx.transactionType === "SALE") {
                          typeBadgeColor = "#10b981";
                          typeBadgeBg = "rgba(16, 185, 129, 0.15)";
                          typeLabel = "SALE";
                        } else if (tx.transactionType === "PURCHASE") {
                          typeBadgeColor = "#3b82f6";
                          typeBadgeBg = "rgba(59, 130, 246, 0.15)";
                          typeLabel = "PURCHASE";
                        } else if (tx.transactionType === "EXPENSE") {
                          typeBadgeColor = "#ec4899";
                          typeBadgeBg = "rgba(236, 72, 153, 0.15)";
                          typeLabel = "EXPENSE";
                        } else if (tx.transactionType === "CUSTOMER_RETURN") {
                          typeBadgeColor = "#f59e0b";
                          typeBadgeBg = "rgba(245, 158, 11, 0.15)";
                          typeLabel = "CUST RETURN";
                        } else if (tx.transactionType === "SUPPLIER_RETURN") {
                          typeBadgeColor = "#8b5cf6";
                          typeBadgeBg = "rgba(139, 92, 246, 0.15)";
                          typeLabel = "SUPP RETURN";
                        }

                        let statusColor = "#10b981";
                        if (tx.paymentStatus === "UNPAID" || tx.paymentStatus === "PENDING") {
                          statusColor = "#ef4444";
                        } else if (tx.paymentStatus === "PARTIAL") {
                          statusColor = "#f59e0b";
                        }

                        const txTimestamp = resolveHistoryTimestamp(tx.createdAt, tx.transactionDate);
                        return (
                          <tr
                            key={`${tx.transactionType}_${tx.id}`}
                            style={{ cursor: "pointer" }}
                            onClick={() => void handleOpenTransactionDetail(tx)}
                          >
                            <td style={{ fontSize: "0.8rem", whiteSpace: "nowrap" }}>
                              {formatHistoryDate(txTimestamp)}
                              <span style={{ display: "block", fontSize: "0.7rem", color: "var(--text-tertiary)" }}>
                                {formatHistoryTime(txTimestamp)}
                              </span>
                            </td>
                            <td>
                              <span
                                style={{
                                  display: "inline-block",
                                  padding: "0.2rem 0.5rem",
                                  borderRadius: "4px",
                                  fontSize: "0.75rem",
                                  fontWeight: 700,
                                  color: typeBadgeColor,
                                  background: typeBadgeBg,
                                  border: `1px solid ${typeBadgeColor}40`,
                                }}
                              >
                                {typeLabel}
                              </span>
                            </td>
                            <td style={{ fontFamily: "monospace", fontWeight: 600, fontSize: "0.85rem" }}>
                              {tx.referenceNumber}
                            </td>
                            <td style={{ fontWeight: 500 }}>
                              {tx.entityName || "—"}
                            </td>
                            <td>
                              {tx.counterpartyName ? (
                                <span style={{ fontWeight: 600 }}>{tx.counterpartyName}</span>
                              ) : (
                                <span style={{ color: "var(--text-tertiary)", fontStyle: "italic" }}>—</span>
                              )}
                            </td>
                            <td style={{ textAlign: "right", fontWeight: 700, whiteSpace: "nowrap" }}>
                              {formatCurrencyInr(tx.totalAmountCents)}
                            </td>
                            <td className="draft-row-remove-cell" style={{ textAlign: "center" }}>
                              <span
                                style={{
                                  display: "inline-block",
                                  padding: "0.15rem 0.45rem",
                                  borderRadius: "3px",
                                  fontSize: "0.72rem",
                                  fontWeight: 700,
                                  color: statusColor,
                                }}
                              >
                                {tx.paymentStatus}
                              </span>
                              {tx.paymentMethod && (
                                <span style={{ display: "block", fontSize: "0.68rem", color: "var(--text-tertiary)" }}>
                                  {tx.paymentMethod}
                                </span>
                              )}
                            </td>
                            <td style={{ fontSize: "0.8rem", color: "var(--text-secondary)" }}>
                              {tx.userName}
                            </td>
                            <td className="draft-row-remove-cell" style={{ textAlign: "center" }}>
                              <button
                                type="button"
                                className="btn btn-secondary"
                                style={{ padding: "0.2rem 0.5rem", fontSize: "0.75rem" }}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  void handleOpenTransactionDetail(tx);
                                }}
                              >
                                View
                              </button>
                            </td>
                          </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
              </div>

              {/* Pagination Controls */}
              {filteredHistoryTransactions.length > 0 && (
                <div
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center",
                    padding: "0.85rem 1rem",
                    borderTop: "1px solid var(--border-subtle)",
                    fontSize: "0.85rem",
                    color: "var(--text-secondary)",
                  }}
                >
                  <div>
                    Showing {Math.min(historyVisibleCount, filteredHistoryTransactions.length)} of {filteredHistoryTransactions.length} transactions
                  </div>
                  {filteredHistoryTransactions.length > historyVisibleCount && (
                    <button
                      type="button"
                      className="btn btn-secondary"
                      style={{ padding: "0.35rem 0.85rem", fontSize: "0.8rem" }}
                      onClick={() => setHistoryVisibleCount((prev) => prev + 50)}
                    >
                      Load More (+50)
                    </button>
                  )}
                </div>
              )}
            </section>
          </div>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* 3. CUSTOMER CREDITS (KHATA) WORKSPACE (BUILD 08) */}
      {/* ======================================================================================== */}
      {activeTab === "credits" && (
        <main className="purchase-workspace">
          <div className="master-detail-layout-grid">
            {/* Left Column: Customer Khata Directory & Search */}
            <section className="panel-card" style={{ display: "flex", flexDirection: "column" }}>
              <div className="panel-header">
                <div>
                  <h2 className="panel-title">Customer Credits (Khata) Directory</h2>
                  <p className="panel-desc">Track customer balances, credit sales, and record settlements.</p>
                </div>
                <button
                  type="button"
                  className="btn btn-secondary"
                  style={{ fontSize: "0.8rem", padding: "0.35rem 0.75rem" }}
                  onClick={() => void loadCustomerCredits()}
                  disabled={loadingCredits}
                >
                  {loadingCredits ? "Refreshing..." : "Refresh"}
                </button>
              </div>

              {/* Total Store-wide Outstanding Metric Banner */}
              <div className="khata-summary-banner">
                <div className="banner-metric">
                  <span className="banner-label">Total Store Khata Outstanding</span>
                  <div className="banner-amount">
                    ₹{(totalOutstandingCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                  </div>
                </div>
                <div className="banner-badge-group">
                  <div className="banner-sub-pill">
                    {creditCustomers.filter((c) => c.currentCreditCents > 0).length} Due Accounts
                  </div>
                  <div className="banner-sub-pill">
                    {creditCustomers.length} Total Accounts
                  </div>
                </div>
              </div>

              {/* Search Bar */}
              <div style={{ marginBottom: "1rem" }}>
                <input
                  type="text"
                  placeholder="Search customers by name or phone..."
                  value={creditSearchQuery}
                  onChange={(e) => setCreditSearchQuery(e.target.value)}
                  className="input-search"
                />
              </div>

              {/* Customer Cards List */}
              <div className="khata-list-container" style={{ flex: 1, overflowY: "auto", display: "flex", flexDirection: "column", gap: "0.6rem" }}>
                {creditCustomers
                  .filter((c) => {
                    const q = creditSearchQuery.toLowerCase().trim();
                    if (!q) return true;
                    return (
                      c.name.toLowerCase().includes(q) ||
                      (c.phone && c.phone.toLowerCase().includes(q))
                    );
                  })
                  .map((customer) => {
                    const isSelected = selectedCreditCustomer?.id === customer.id;
                    const hasDue = customer.currentCreditCents > 0;
                    return (
                      <div
                        key={customer.id}
                        className={`khata-customer-card ${isSelected ? "active-card" : ""}`}
                        onClick={() => handleSelectCustomer(customer)}
                      >
                        <div className="khata-card-header">
                          <span className="khata-customer-name">{customer.name}</span>
                          <span className={`khata-status-badge ${hasDue ? "badge-due" : "badge-settled"}`}>
                            {hasDue ? "DUE" : "SETTLED"}
                          </span>
                        </div>
                        <div className="khata-card-meta">
                          {customer.phone && <span className="khata-phone">{customer.phone}</span>}
                          {customer.address && <span className="khata-address">{customer.address}</span>}
                        </div>
                        <div className="khata-card-footer">
                          <span className="khata-balance-label">Balance Due:</span>
                          <span className={`khata-balance-amount ${hasDue ? "text-due" : "text-settled"}`}>
                            ₹{(customer.currentCreditCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                          </span>
                        </div>
                      </div>
                    );
                  })}
                {creditCustomers.length === 0 && !loadingCredits && (
                  <div className="empty-table-state">
                    <div className="empty-text">No Customers Found</div>
                    <div className="empty-hint">Customers with credit or activity will appear here</div>
                  </div>
                )}
              </div>
            </section>

            {/* Right Column: Customer Detail & Deterministic Ledger History */}
            <section className="panel-card" style={{ display: "flex", flexDirection: "column" }}>
              {!selectedCreditCustomer ? (
                <div className="khata-empty-selection">
                  <div className="khata-empty-icon">📖</div>
                  <h3 className="panel-title" style={{ fontSize: "1.15rem", marginBottom: "0.4rem" }}>
                    Select a Customer Khata Account
                  </h3>
                  <p className="panel-desc" style={{ maxWidth: "380px", textAlign: "center" }}>
                    Click on any customer from the left directory to inspect their complete append-only ledger history and record settlements.
                  </p>
                </div>
              ) : (
                <>
                  {/* Selected Customer Header Banner */}
                  <div className="khata-detail-header">
                    <div>
                      <div style={{ display: "flex", alignItems: "center", gap: "0.5rem" }}>
                        <h2 className="panel-title" style={{ fontSize: "1.35rem" }}>
                          {selectedCreditCustomer.name}
                        </h2>
                        <span className={`khata-status-badge ${selectedCreditCustomer.currentCreditCents > 0 ? "badge-due" : "badge-settled"}`}>
                          {selectedCreditCustomer.currentCreditCents > 0 ? "DUE" : "SETTLED"}
                        </span>
                      </div>
                      <div className="panel-desc" style={{ marginTop: "0.2rem" }}>
                        {selectedCreditCustomer.phone && <span>Phone: {selectedCreditCustomer.phone} • </span>}
                        {selectedCreditCustomer.address && <span>Address: {selectedCreditCustomer.address}</span>}
                      </div>
                    </div>

                    <div className="khata-header-action-block">
                      <div className="khata-balance-summary-box">
                        <span className="balance-box-label">Current Outstanding Due</span>
                        <div className="balance-box-val">
                          ₹{(selectedCreditCustomer.currentCreditCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                        </div>
                      </div>
                      <button
                        type="button"
                        className="btn btn-primary"
                        onClick={handleOpenPaymentModal}
                        disabled={selectedCreditCustomer.currentCreditCents <= 0}
                        style={{ height: "42px", padding: "0 1.25rem", whiteSpace: "nowrap", flexShrink: 0 }}
                      >
                        + Record Payment
                      </button>
                    </div>
                  </div>

                  {/* Ledger Table Section */}
                  <div style={{ marginTop: "1rem", flex: 1, display: "flex", flexDirection: "column", minHeight: 0 }}>
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "0.5rem" }}>
                      <span className="form-section-title" style={{ fontSize: "0.85rem", textTransform: "uppercase", letterSpacing: "0.05em", color: "var(--text-secondary)" }}>
                        Deterministic Ledger Audit Trail ({formatCountLabel(customerLedgerHistory.length, "entry", "entries")})
                      </span>
                      {loadingLedger && <span style={{ fontSize: "0.75rem", color: "var(--accent-cyan)" }}>Loading ledger...</span>}
                    </div>

                    <div className="items-table-container" style={{ flex: 1, overflowY: "auto" }}>
                      <table className="items-table ledger-items-table">
                        <thead>
                          <tr>
                            <th style={{ minWidth: "110px" }}>Date &amp; Time</th>
                            <th style={{ minWidth: "100px" }}>Type</th>
                            <th style={{ minWidth: "120px" }}>Reference</th>
                            <th className="col-num" style={{ textAlign: "right", minWidth: "105px" }}>Debit (+)</th>
                            <th className="col-num" style={{ textAlign: "right", minWidth: "105px" }}>Credit (-)</th>
                            <th className="col-num" style={{ textAlign: "right", minWidth: "110px" }}>Balance</th>
                            <th style={{ minWidth: "170px" }}>Notes / Actor</th>
                          </tr>
                        </thead>
                        <tbody>
                          {customerLedgerHistory.length === 0 ? (
                            <tr>
                              <td colSpan={7} className="empty-table-state">
                                <div className="empty-text">No Ledger Records</div>
                                <div className="empty-hint">Ledger records will appear as credit sales or payments occur</div>
                              </td>
                            </tr>
                          ) : (
                            customerLedgerHistory.map((entry) => {
                              const isDebit = entry.entryType === "SALE_CREDIT";
                              const isCredit = entry.entryType === "PAYMENT_RECEIVED";
                              const formattedDate = formatHistoryDate(entry.createdAt);
                              const formattedTime = formatHistoryTime(entry.createdAt);

                              return (
                                <tr key={entry.id}>
                                  <td>
                                    <div style={{ fontSize: "0.8rem", color: "var(--text-primary)" }}>{formattedDate}</div>
                                    <div style={{ fontSize: "0.7rem", color: "var(--text-muted)" }}>{formattedTime}</div>
                                  </td>
                                  <td>
                                    <span className={`ledger-type-badge ${isCredit ? "badge-payment" : "badge-sale"}`}>
                                      {entry.entryType === "SALE_CREDIT" ? "Sale Credit" : entry.entryType === "PAYMENT_RECEIVED" ? "Payment" : entry.entryType}
                                    </span>
                                  </td>
                                  <td>
                                    <span className="font-mono" style={{ fontSize: "0.78rem" }}>{entry.referenceId}</span>
                                    <div style={{ fontSize: "0.68rem", color: "var(--text-muted)" }}>{entry.referenceType}</div>
                                  </td>
                                  <td className="col-num" style={{ textAlign: "right" }}>
                                    {isDebit ? (
                                      <span className="ledger-debit-text">
                                        +{formatCurrencyInr(entry.amountCents)}
                                      </span>
                                    ) : (
                                      <span style={{ color: "var(--text-muted)" }}>—</span>
                                    )}
                                  </td>
                                  <td className="col-num" style={{ textAlign: "right" }}>
                                    {isCredit ? (
                                      <span className="ledger-credit-text">
                                        -{formatCurrencyInr(entry.amountCents)}
                                      </span>
                                    ) : (
                                      <span style={{ color: "var(--text-muted)" }}>—</span>
                                    )}
                                  </td>
                                  <td className="col-num" style={{ textAlign: "right" }}>
                                    <span className="font-mono" style={{ fontWeight: 600 }}>
                                      {formatCurrencyInr(entry.balanceAfterCents)}
                                    </span>
                                  </td>
                                  <td>
                                    <div style={{ fontSize: "0.78rem", color: "var(--text-secondary)" }}>{entry.notes || "—"}</div>
                                    {entry.userName && <div style={{ fontSize: "0.68rem", color: "var(--text-muted)" }}>By: {entry.userName}</div>}
                                  </td>
                                </tr>
                              );
                            })
                          )}
                        </tbody>
                      </table>
                    </div>
                  </div>
                </>
              )}
            </section>
          </div>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* 4. CUSTOMER ORDERS WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "orders" && (
        <main className="purchase-workspace">
          <div className="master-detail-layout-grid">
            {/* Left Column: Orders List & Filter */}
            <section className="panel-card">
              <div className="panel-header">
                <div>
                  <h2 className="panel-title">Customer Orders Management</h2>
                  <p className="panel-desc">Record, edit, and track customer intent before converting to finalized sales.</p>
                </div>
                <div style={{ display: "flex", gap: "0.5rem" }}>
                  <button
                    type="button"
                    className="btn btn-whatsapp"
                    onClick={() => {
                      if (!ordersFormData) {
                        void loadOrdersFormData();
                      }
                      setIsWhatsAppModalOpen(true);
                    }}
                  >
                    💬 WhatsApp Hub
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={openCreateOrderModal}
                  >
                    + New Order
                  </button>
                </div>
              </div>

              {/* Status Filter Pills */}
              <div className="order-filter-pills">
                {(["ALL", "DRAFT", "CONVERTED", "CANCELLED"] as const).map((status) => {
                  const count = status === "ALL" ? ordersSummary.length : ordersSummary.filter((o) => o.status === status).length;
                  return (
                    <button
                      key={status}
                      type="button"
                      className={`filter-pill-btn ${ordersFilter === status ? "active" : ""}`}
                      onClick={() => {
                        setOrdersFilter(status);
                        void loadCustomerOrders(status);
                      }}
                    >
                      {status} ({count})
                    </button>
                  );
                })}
              </div>

              {/* Search Bar */}
              <div style={{ marginBottom: "0.85rem" }}>
                <input
                  type="text"
                  placeholder="Search by order number or customer name/phone..."
                  value={ordersSearchQuery}
                  onChange={(e) => setOrdersSearchQuery(e.target.value)}
                  className="input-field"
                />
              </div>

              {/* Orders List Cards */}
              <div className="khata-customer-list">
                {ordersLoading ? (
                  <div className="khata-empty-state">Loading customer orders...</div>
                ) : filteredOrders.length === 0 ? (
                  <div className="khata-empty-state">
                    <p>No orders found matching criteria.</p>
                    <button
                      type="button"
                      className="btn btn-secondary"
                      style={{ marginTop: "0.5rem" }}
                      onClick={openCreateOrderModal}
                    >
                      Create First Order
                    </button>
                  </div>
                ) : (
                  filteredOrders.map((order) => {
                    const isSelected = selectedOrderId === order.id;
                    const dateFormatted = new Date(order.createdAt).toLocaleDateString();
                    return (
                      <div
                        key={order.id}
                        className={`order-card ${isSelected ? "active-card" : ""}`}
                        onClick={() => {
                          setSelectedOrderId(order.id);
                          void loadOrderDetail(order.id);
                        }}
                      >
                        <div className="order-card-header">
                          <div style={{ display: "flex", alignItems: "center", gap: "0.4rem" }}>
                            <span className="order-number-title">{order.orderNumber}</span>
                            {order.source === "WHATSAPP" && (
                              <span className="badge-whatsapp">💬 WA</span>
                            )}
                          </div>
                          <span
                            className={`ledger-type-badge ${order.status === "DRAFT"
                              ? "badge-order-draft"
                              : order.status === "CONVERTED"
                                ? "badge-order-converted"
                                : "badge-order-cancelled"
                              }`}
                          >
                            {order.status}
                          </span>
                        </div>
                        <div className="order-card-meta">
                          <span>{order.customerName ? order.customerName : "Walk-in Customer"}</span>
                          <span>{dateFormatted}</span>
                        </div>
                        <div className="order-card-footer">
                          <span className="order-items-count">
                            {order.itemCount} {order.itemCount === 1 ? "item" : "items"}
                          </span>
                          {order.notes && (
                            <span style={{ fontSize: "0.72rem", color: "var(--text-muted)", maxWidth: "160px", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                              {order.notes}
                            </span>
                          )}
                        </div>
                      </div>
                    );
                  })
                )}
              </div>
            </section>

            {/* Right Column: Order Detail & Actions */}
            <section className="panel-card khata-detail-pane">
              {loadingOrderDetail ? (
                <div className="khata-empty-state">Loading order details...</div>
              ) : !selectedOrderDetail ? (
                <div className="khata-empty-state">
                  <div style={{ fontSize: "2rem", marginBottom: "0.5rem" }}>📋</div>
                  <h3>No Order Selected</h3>
                  <p>Select an order from the list on the left or create a new order to view items, customer information, and conversion options.</p>
                </div>
              ) : (
                <>
                  <div className="khata-detail-header">
                    <div>
                      <div style={{ display: "flex", alignItems: "center", gap: "0.75rem", marginBottom: "0.25rem" }}>
                        <h2 className="panel-title font-mono">{selectedOrderDetail.orderNumber}</h2>
                        {selectedOrderDetail.source === "WHATSAPP" && (
                          <span className="badge-whatsapp">💬 WhatsApp Order</span>
                        )}
                        <span
                          className={`ledger-type-badge ${selectedOrderDetail.status === "DRAFT"
                            ? "badge-order-draft"
                            : selectedOrderDetail.status === "CONVERTED"
                              ? "badge-order-converted"
                              : "badge-order-cancelled"
                            }`}
                        >
                          {selectedOrderDetail.status}
                        </span>
                      </div>
                      <p className="panel-desc">
                        Created {new Date(selectedOrderDetail.createdAt).toLocaleString()}
                        {selectedOrderDetail.updatedAt !== selectedOrderDetail.createdAt && (
                          <span> &bull; Updated {new Date(selectedOrderDetail.updatedAt).toLocaleString()}</span>
                        )}
                      </p>
                    </div>

                    {/* Action Buttons */}
                    <div style={{ display: "flex", gap: "0.5rem", flexWrap: "wrap" }}>
                      {selectedOrderDetail.status === "DRAFT" && (
                        <>
                          <button
                            type="button"
                            className="btn btn-secondary"
                            onClick={() => openEditOrderModal(selectedOrderDetail)}
                          >
                            Edit Draft
                          </button>
                          <button
                            type="button"
                            className="btn btn-danger"
                            onClick={() => handleCancelOrder(selectedOrderDetail.id)}
                          >
                            Cancel Order
                          </button>
                          <button
                            type="button"
                            className="btn btn-primary"
                            onClick={() => openConvertOrderModal(selectedOrderDetail)}
                          >
                            Convert to Sale &rarr;
                          </button>
                        </>
                      )}
                      {selectedOrderDetail.status === "CONVERTED" && selectedOrderDetail.convertedSaleId && (
                        <div style={{ display: "flex", alignItems: "center", gap: "0.5rem" }}>
                          <span className="badge-order-converted" style={{ padding: "0.4rem 0.75rem", borderRadius: "0.5rem", fontSize: "0.82rem" }}>
                            &check; Converted to Sale: <span className="font-mono">{selectedOrderDetail.convertedSaleId}</span>
                          </span>
                        </div>
                      )}
                      {selectedOrderDetail.status === "CANCELLED" && (
                        <span className="badge-order-cancelled" style={{ padding: "0.4rem 0.75rem", borderRadius: "0.5rem", fontSize: "0.82rem" }}>
                          &cross; Order Cancelled
                        </span>
                      )}
                    </div>
                  </div>

                  {/* Customer Information Card */}
                  <div style={{ margin: "1rem 0", padding: "0.85rem 1rem", background: "var(--bg-card-hover)", borderRadius: "0.5rem", border: "1px solid var(--border-subtle)", display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "0.75rem" }}>
                    <div>
                      <div style={{ fontSize: "0.72rem", textTransform: "uppercase", color: "var(--text-muted)", letterSpacing: "0.05em" }}>Customer Information</div>
                      <div style={{ fontWeight: 600, fontSize: "0.95rem", color: "var(--text-primary)", marginTop: "0.2rem" }}>
                        {selectedOrderDetail.customerName || "Walk-in Customer (Unregistered)"}
                      </div>
                      {selectedOrderDetail.customerPhone && (
                        <div style={{ fontSize: "0.8rem", color: "var(--text-secondary)" }}>{selectedOrderDetail.customerPhone}</div>
                      )}
                    </div>
                    {selectedOrderDetail.customerId && (
                      <div style={{ textAlign: "right" }}>
                        <div style={{ fontSize: "0.72rem", textTransform: "uppercase", color: "var(--text-muted)" }}>Registered Khata Customer</div>
                        <div className="font-mono" style={{ fontWeight: 600, color: "var(--accent-cyan)", fontSize: "0.85rem" }}>
                          ID: {selectedOrderDetail.customerId.slice(0, 12)}...
                        </div>
                      </div>
                    )}
                  </div>

                  {/* Order Items Table */}
                  <div className="khata-ledger-card" style={{ flex: "1 0 auto", minWidth: 0 }}>
                    <div style={{ padding: "0.75rem 1rem", borderBottom: "1px solid var(--border-subtle)", display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "0.5rem" }}>
                      <h3 style={{ margin: 0, fontSize: "0.9rem", fontWeight: 600 }}>Order Items ({selectedOrderDetail.items.length})</h3>
                      <span style={{ fontSize: "0.75rem", color: "var(--text-muted)" }}>Stock levels shown are current catalog inventory</span>
                    </div>

                    <div className="items-table-container">
                      <table className="items-table">
                        <thead>
                          <tr>
                            <th style={{ width: "35%" }}>Product</th>
                            <th style={{ width: "20%" }}>Ordered Quantity</th>
                            <th style={{ width: "25%" }}>Catalog Price & Stock</th>
                            <th style={{ width: "20%" }}>Item Notes</th>
                          </tr>
                        </thead>
                        <tbody>
                          {selectedOrderDetail.items.map((item: CustomerOrderItemDetail) => {
                            const qtyDisplay = formatStockWithUnit(item.quantity, item.unit);
                            const stockAvailable = item.availableStock;
                            const hasEnoughStock = stockAvailable >= item.quantity;
                            const isOut = stockAvailable <= 0;

                            return (
                              <tr key={item.id}>
                                <td>
                                  <div className="item-name-cell">
                                    <span className="item-name">{item.productName}</span>
                                    <span className="type-badge">{item.productType}</span>
                                  </div>
                                </td>
                                <td>
                                  <span className="font-mono" style={{ fontWeight: 600 }}>
                                    {qtyDisplay}
                                  </span>
                                </td>
                                <td>
                                  <div style={{ display: "flex", flexDirection: "column", gap: "0.2rem" }}>
                                    <span style={{ fontSize: "0.85rem", fontWeight: 600, color: "var(--accent-cyan)" }}>
                                      {formatUnitPriceLabel(item.unitPriceCents, item.unit, item.productType)}
                                    </span>
                                    <span
                                      className={`stock-badge ${isOut
                                        ? "stock-badge-outstock"
                                        : !hasEnoughStock
                                          ? "stock-badge-lowstock"
                                          : "stock-badge-instock"
                                        }`}
                                    >
                                      {isOut
                                        ? "Out of Stock"
                                        : formatStockBadgeInStock(stockAvailable, item.unit)}
                                    </span>
                                  </div>
                                </td>
                                <td>
                                  <span style={{ fontSize: "0.8rem", color: "var(--text-secondary)" }}>
                                    {item.notes || "—"}
                                  </span>
                                </td>
                              </tr>
                            );
                          })}
                        </tbody>
                      </table>
                    </div>
                  </div>

                  {/* Order-level Notes */}
                  {selectedOrderDetail.notes && (
                    <div style={{ marginTop: "0.85rem", padding: "0.75rem 1rem", background: "rgba(255,255,255,0.02)", borderRadius: "0.5rem", border: "1px solid var(--border-subtle)" }}>
                      <span style={{ fontSize: "0.72rem", textTransform: "uppercase", color: "var(--text-muted)", fontWeight: 600 }}>Internal Notes: </span>
                      <span style={{ fontSize: "0.85rem", color: "var(--text-secondary)" }}>{selectedOrderDetail.notes}</span>
                    </div>
                  )}
                </>
              )}
            </section>
          </div>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* 5. RETURNS & STOCK REVERSAL WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "returns" && (
        <main className="purchase-workspace">
          <div className="master-detail-layout-grid">
            {/* Left Column: Returns List & Actions */}
            <section className="panel-card">
              <div className="panel-header">
                <div>
                  <h2 className="panel-title">Returns & Stock Reversal</h2>
                  <p className="panel-desc">Manage customer return refunds and supplier stock reversal credit notes.</p>
                </div>
                <div style={{ display: "flex", gap: "0.5rem" }}>
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ background: "linear-gradient(135deg, #059669 0%, #10b981 100%)", borderColor: "#10b981" }}
                    onClick={openCustomerReturnModal}
                  >
                    + Customer Return
                  </button>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    style={{ borderColor: "rgba(245, 158, 11, 0.4)", color: "#fbbf24" }}
                    onClick={openSupplierReturnModal}
                  >
                    + Supplier Return
                  </button>
                </div>
              </div>

              {/* Status Filter Pills */}
              <div className="order-filter-pills">
                {(["ALL", "CUSTOMER_RETURN", "SUPPLIER_RETURN"] as const).map((filterVal) => {
                  const count =
                    filterVal === "ALL"
                      ? returnsSummary.length
                      : returnsSummary.filter((r) => r.returnType === filterVal).length;
                  const label =
                    filterVal === "ALL"
                      ? "ALL"
                      : filterVal === "CUSTOMER_RETURN"
                        ? "Customer Returns"
                        : "Supplier Returns";
                  return (
                    <button
                      key={filterVal}
                      type="button"
                      className={`filter-pill-btn ${returnsFilter === filterVal ? "active" : ""}`}
                      onClick={() => {
                        setReturnsFilter(filterVal);
                        void loadReturnsData(filterVal === "ALL" ? null : filterVal);
                      }}
                    >
                      {label} ({count})
                    </button>
                  );
                })}
              </div>

              {/* Search Bar */}
              <div style={{ marginBottom: "0.85rem" }}>
                <input
                  type="text"
                  placeholder="Search returns by number, party, or reason..."
                  value={returnsSearchQuery}
                  onChange={(e) => setReturnsSearchQuery(e.target.value)}
                  className="input-field"
                />
              </div>

              {/* Returns List Cards */}
              <div className="khata-customer-list">
                {returnsLoading ? (
                  <div className="khata-empty-state">Loading returns history...</div>
                ) : filteredReturns.length === 0 ? (
                  <div className="khata-empty-state">
                    <p>No returns found matching criteria.</p>
                    <div style={{ display: "flex", gap: "0.5rem", justifyContent: "center", marginTop: "0.75rem" }}>
                      <button
                        type="button"
                        className="btn btn-secondary"
                        onClick={openCustomerReturnModal}
                      >
                        New Customer Return
                      </button>
                      <button
                        type="button"
                        className="btn btn-secondary"
                        onClick={openSupplierReturnModal}
                      >
                        New Supplier Return
                      </button>
                    </div>
                  </div>
                ) : (
                  filteredReturns.map((ret) => {
                    const isSelected = selectedReturnId === ret.id;
                    const dateFormatted = formatHistoryDate(ret.createdAt);
                    const partyName =
                      ret.counterpartyName ||
                      (ret.returnType === "CUSTOMER_RETURN" ? "Walk-in Customer" : "Supplier");

                    return (
                      <div
                        key={ret.id}
                        className={`return-card ${isSelected ? "active-card" : ""}`}
                        onClick={() => {
                          setSelectedReturnId(ret.id);
                          void loadReturnDetail(ret.id);
                        }}
                      >
                        <div className="return-card-header">
                          <span className="font-mono" style={{ fontWeight: 700, fontSize: "0.92rem", color: "var(--text-primary)" }}>
                            {ret.returnNumber}
                          </span>
                          <span
                            className={
                              ret.returnType === "CUSTOMER_RETURN"
                                ? "badge-return-customer"
                                : "badge-return-supplier"
                            }
                          >
                            {ret.returnType === "CUSTOMER_RETURN" ? "Customer Return" : "Supplier Return"}
                          </span>
                        </div>
                        <div className="return-card-meta">
                          <span>{partyName}</span>
                          <span>{dateFormatted}</span>
                        </div>
                        <div className="return-card-footer">
                          <span className="order-items-count">
                            {ret.itemCount} {ret.itemCount === 1 ? "item" : "items"}
                          </span>
                          <span className="font-mono" style={{ fontWeight: 700, color: ret.returnType === "CUSTOMER_RETURN" ? "var(--accent-emerald)" : "var(--accent-amber)" }}>
                            {formatCurrencyInr(ret.totalAmountCents)}
                          </span>
                        </div>
                        {ret.reason && (
                          <div style={{ fontSize: "0.72rem", color: "var(--text-muted)", marginTop: "0.15rem", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                            Reason: {ret.reason}
                          </div>
                        )}
                      </div>
                    );
                  })
                )}
              </div>
            </section>

            {/* Right Column: Return Detail Pane */}
            <section className="panel-card khata-detail-pane">
              {loadingReturnDetail ? (
                <div className="khata-empty-state">Loading return details...</div>
              ) : !selectedReturnDetail ? (
                <div className="khata-empty-state">
                  <div style={{ fontSize: "2.5rem", marginBottom: "0.5rem" }}>🔄</div>
                  <h3>No Return Selected</h3>
                  <p>Select a return from the list on the left to inspect returned items, inventory adjustments, and authoritative financial balances.</p>
                </div>
              ) : (
                <>
                  <div className="khata-detail-header">
                    <div>
                      <div style={{ display: "flex", alignItems: "center", gap: "0.75rem", marginBottom: "0.25rem" }}>
                        <h2 className="panel-title font-mono">{selectedReturnDetail.returnNumber}</h2>
                        <span
                          className={
                            selectedReturnDetail.returnType === "CUSTOMER_RETURN"
                              ? "badge-return-customer"
                              : "badge-return-supplier"
                          }
                        >
                          {selectedReturnDetail.returnType === "CUSTOMER_RETURN" ? "Customer Return" : "Supplier Return"}
                        </span>
                      </div>
                      <p className="panel-desc">
                        Processed {formatHistoryDateTime(selectedReturnDetail.createdAt)}
                        {selectedReturnDetail.reason && (
                          <span> &bull; Reason: <em>{selectedReturnDetail.reason}</em></span>
                        )}
                      </p>
                    </div>
                  </div>

                  {/* Counterparty Information Card */}
                  <div style={{ margin: "1rem 0", padding: "0.85rem 1rem", background: "var(--bg-card-hover)", borderRadius: "0.5rem", border: "1px solid var(--border-subtle)", display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "0.75rem" }}>
                    <div>
                      <div style={{ fontSize: "0.72rem", textTransform: "uppercase", color: "var(--text-muted)", letterSpacing: "0.05em" }}>
                        {selectedReturnDetail.returnType === "CUSTOMER_RETURN" ? "Customer Information" : "Supplier Information"}
                      </div>
                      <div style={{ fontWeight: 600, fontSize: "0.95rem", color: "var(--text-primary)", marginTop: "0.2rem" }}>
                        {selectedReturnDetail.returnType === "CUSTOMER_RETURN"
                          ? selectedReturnDetail.customerName || "Walk-in Customer (Unregistered)"
                          : selectedReturnDetail.supplierName || "Supplier"}
                      </div>
                    </div>
                    {selectedReturnDetail.customerId ? (
                      <div style={{ textAlign: "right" }}>
                        <div style={{ fontSize: "0.72rem", textTransform: "uppercase", color: "var(--text-muted)" }}>Khata Customer</div>
                        <div className="font-mono" style={{ fontWeight: 600, color: "var(--accent-cyan)", fontSize: "0.85rem" }}>
                          ID: {selectedReturnDetail.customerId.slice(0, 12)}...
                        </div>
                      </div>
                    ) : selectedReturnDetail.supplierId ? (
                      <div style={{ textAlign: "right" }}>
                        <div style={{ fontSize: "0.72rem", textTransform: "uppercase", color: "var(--text-muted)" }}>Supplier Account</div>
                        <div className="font-mono" style={{ fontWeight: 600, color: "var(--accent-amber)", fontSize: "0.85rem" }}>
                          ID: {selectedReturnDetail.supplierId.slice(0, 12)}...
                        </div>
                      </div>
                    ) : null}
                  </div>

                  {/* Returned Items Table */}
                  <div className="khata-ledger-card" style={{ flex: "1 0 auto", marginBottom: "1rem", minWidth: 0 }}>
                    <div style={{ padding: "0.75rem 1rem", borderBottom: "1px solid var(--border-subtle)", display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "0.5rem" }}>
                      <h3 style={{ margin: 0, fontSize: "0.9rem", fontWeight: 600 }}>Returned Items ({selectedReturnDetail.items.length})</h3>
                      <span style={{ fontSize: "0.75rem", color: "var(--text-muted)" }}>
                        {selectedReturnDetail.returnType === "CUSTOMER_RETURN" ? "Inventory restocked upon return" : "Inventory reversed & deducted"}
                      </span>
                    </div>

                    <div className="items-table-container">
                      <table className="items-table">
                        <thead>
                          <tr>
                            <th style={{ width: "40%" }}>Product</th>
                            <th style={{ width: "20%" }}>Returned Qty</th>
                            <th style={{ width: "20%" }}>Unit Rate</th>
                            <th style={{ width: "20%", textAlign: "right" }}>Line Total</th>
                          </tr>
                        </thead>
                        <tbody>
                          {selectedReturnDetail.items.map((item) => {
                            const qtyDisplay = formatStockWithUnit(item.quantity, item.unit);
                            return (
                              <tr key={item.productId}>
                                <td>
                                  <div className="item-name-cell">
                                    <span className="item-name">{item.productName}</span>
                                    <span className="type-badge">{item.productType}</span>
                                  </div>
                                </td>
                                <td>
                                  <span className="font-mono" style={{ fontWeight: 600 }}>
                                    {qtyDisplay}
                                  </span>
                                </td>
                                <td>
                                  <span style={{ fontSize: "0.85rem", color: "var(--text-secondary)" }}>
                                    {formatCurrencyInr(item.unitPriceCents)}
                                  </span>
                                </td>
                                <td style={{ textAlign: "right" }}>
                                  <span className="font-mono" style={{ fontWeight: 600 }}>
                                    {formatCurrencyInr(item.totalCents)}
                                  </span>
                                </td>
                              </tr>
                            );
                          })}
                        </tbody>
                      </table>
                    </div>
                  </div>

                  {/* Financial Settlement Breakdown Card */}
                  <div style={{ padding: "1rem", background: "rgba(255,255,255,0.03)", borderRadius: "0.65rem", border: "1px solid var(--border-subtle)", marginBottom: "0.75rem" }}>
                    <div style={{ fontSize: "0.8rem", textTransform: "uppercase", color: "var(--text-muted)", fontWeight: 700, marginBottom: "0.6rem" }}>
                      Financial Settlement Breakdown
                    </div>

                    <div className="returns-settlement-grid">
                      <div className="returns-settlement-card">
                        <span style={{ fontSize: "0.75rem", color: "var(--text-muted)", display: "block" }}>Total Return Value</span>
                        <strong className="font-mono" style={{ fontSize: "1.1rem", color: "var(--text-primary)" }}>
                          {formatCurrencyInr(selectedReturnDetail.totalAmountCents)}
                        </strong>
                      </div>
                      <div className="returns-settlement-card">
                        <span style={{ fontSize: "0.75rem", color: "var(--text-muted)", display: "block" }}>Returned Item Count</span>
                        <strong className="font-mono" style={{ fontSize: "1.1rem", color: "var(--accent-cyan)" }}>
                          {formatCountLabel(selectedReturnDetail.items.length, "product")}
                        </strong>
                      </div>
                      <div className="returns-settlement-card">
                        <span style={{ fontSize: "0.75rem", color: "var(--text-muted)", display: "block" }}>Reversal Classification</span>
                        <strong className="font-mono" style={{ fontSize: "0.95rem", color: selectedReturnDetail.returnType === "CUSTOMER_RETURN" ? "var(--accent-emerald)" : "var(--accent-amber)" }}>
                          {selectedReturnDetail.returnType === "CUSTOMER_RETURN" ? "Restock & Refund/Khata" : "Stock Reversal & Debit Note"}
                        </strong>
                      </div>
                    </div>
                  </div>

                  {/* Guardrail Guarantees Notice */}
                  <div className="guardrail-notice-box">
                    {selectedReturnDetail.returnType === "CUSTOMER_RETURN" ? (
                      <div>
                        <strong>Guardrail 3 Validated:</strong> Authoritative live database revalidation confirmed catalog selling prices and customer Khata debt before committing. Inventory restocked atomically.
                      </div>
                    ) : (
                      <div>
                        <strong>Guardrails 1 & 2 Enforced:</strong> Atomic conditional inventory decrement (<code>WHERE current_quantity &gt;= ?1</code>) prevented negative stock. Signed trade balance accurately records credit notes without artificial zero-clamping.
                      </div>
                    )}
                  </div>
                </>
              )}
            </section>
          </div>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* 6. BUILD 11: STOCK CORRECTIONS & PHYSICAL INVENTORY ADJUSTMENT WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "corrections" && (
        <main className="purchase-workspace stock-corrections-workspace">
          <div className="stock-corrections-layout-grid">
            {/* Left Column: Stock Adjustment Form */}
            <section className="panel-card">
              <div className="panel-header">
                <div>
                  <h2 className="panel-title">Physical Stock Adjustment</h2>
                  <p className="panel-desc">
                    Reconcile physical stock discrepancies (miscount, shrinkage, damage, spoilage). Generates immutable audit movements.
                  </p>
                </div>
              </div>

              {/* Product Selection */}
              <div style={{ marginBottom: "1rem" }}>
                <label className="form-label" style={{ display: "block", marginBottom: "0.4rem", fontWeight: 600, fontSize: "0.85rem" }}>
                  Select Inventory Item:
                </label>
                <select
                  className="form-control"
                  style={{ width: "100%", padding: "0.6rem 0.8rem", borderRadius: "0.45rem", background: "var(--bg-input)", color: "var(--text-primary)", border: "1px solid var(--border-subtle)" }}
                  value={selectedCorrectionProductId}
                  onChange={(e) => {
                    setSelectedCorrectionProductId(e.target.value);
                    setPhysicalCountInput("");
                    setManualDeltaInput("");
                  }}
                >
                  <option value="">-- Choose Product --</option>
                  {correctionProducts.map((p) => (
                    <option key={p.id} value={p.id}>
                      {formatStockAdjustmentOptionLabel(p.name, p.currentQuantity, p.unit)}
                    </option>
                  ))}
                </select>
              </div>

              {/* Selected Product Informational Banner */}
              {selectedCorrectionProductId && (() => {
                const product = correctionProducts.find((p) => p.id === selectedCorrectionProductId);
                if (!product) return null;

                let deltaMillie = 0;
                let resultingMillie = product.currentQuantity;

                if (adjustmentMode === "PHYSICAL_COUNT" && physicalCountInput.trim() && !isNaN(Number(physicalCountInput))) {
                  const targetMillie = Math.round(Number(physicalCountInput) * 1000);
                  deltaMillie = targetMillie - product.currentQuantity;
                  resultingMillie = targetMillie;
                } else if (adjustmentMode === "MANUAL_DELTA" && manualDeltaInput.trim() && !isNaN(Number(manualDeltaInput))) {
                  deltaMillie = Math.round(Number(manualDeltaInput) * 1000);
                  resultingMillie = product.currentQuantity + deltaMillie;
                }

                const isDeltaPositive = deltaMillie > 0;
                const isDeltaNegative = deltaMillie < 0;

                return (
                  <div style={{ padding: "0.85rem", background: "rgba(255,255,255,0.03)", borderRadius: "0.5rem", border: "1px solid var(--border-subtle)", marginBottom: "1rem" }}>
                    <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr 1fr", gap: "0.5rem", textAlign: "center" }}>
                      <div>
                        <div style={{ fontSize: "0.72rem", textTransform: "uppercase", color: "var(--text-muted)" }}>Current Stock</div>
                        <div className="font-mono" style={{ fontSize: "1.1rem", fontWeight: 700, color: "var(--text-primary)" }}>
                          {formatStockWithUnit(product.currentQuantity, product.unit)}
                        </div>
                      </div>
                      <div>
                        <div style={{ fontSize: "0.72rem", textTransform: "uppercase", color: "var(--text-muted)" }}>Adjustment Delta</div>
                        <div
                          className="font-mono"
                          style={{
                            fontSize: "1.1rem",
                            fontWeight: 700,
                            color: isDeltaPositive ? "var(--accent-emerald)" : isDeltaNegative ? "var(--accent-rose)" : "var(--text-secondary)",
                          }}
                        >
                          {formatStockDeltaWithUnit(deltaMillie, product.unit)}
                        </div>
                      </div>
                      <div>
                        <div style={{ fontSize: "0.72rem", textTransform: "uppercase", color: "var(--text-muted)" }}>Resulting Stock</div>
                        <div className="font-mono" style={{ fontSize: "1.1rem", fontWeight: 700, color: "var(--accent-cyan)" }}>
                          {formatStockWithUnit(resultingMillie, product.unit)}
                        </div>
                      </div>
                    </div>
                  </div>
                );
              })()}

              {/* Adjustment Mode Switcher */}
              <div style={{ marginBottom: "1rem" }}>
                <label className="form-label" style={{ display: "block", marginBottom: "0.4rem", fontWeight: 600, fontSize: "0.85rem" }}>
                  Adjustment Method:
                </label>
                <div style={{ display: "flex", gap: "0.5rem" }}>
                  <button
                    type="button"
                    className={`filter-pill-btn ${adjustmentMode === "PHYSICAL_COUNT" ? "active" : ""}`}
                    onClick={() => setAdjustmentMode("PHYSICAL_COUNT")}
                    style={{ flex: 1, padding: "0.5rem" }}
                  >
                    Physical Count (Stocktake)
                  </button>
                  <button
                    type="button"
                    className={`filter-pill-btn ${adjustmentMode === "MANUAL_DELTA" ? "active" : ""}`}
                    onClick={() => setAdjustmentMode("MANUAL_DELTA")}
                    style={{ flex: 1, padding: "0.5rem" }}
                  >
                    Manual Adjustment (+ / -)
                  </button>
                </div>
              </div>

              {/* Quantity Inputs */}
              {adjustmentMode === "PHYSICAL_COUNT" ? (
                <div style={{ marginBottom: "1rem" }}>
                  <label className="form-label" style={{ display: "block", marginBottom: "0.4rem", fontWeight: 600, fontSize: "0.85rem" }}>
                    Actual Physical Count on Shelf:
                  </label>
                  <input
                    type="number"
                    step="any"
                    min="0"
                    placeholder="e.g. 15.000"
                    value={physicalCountInput}
                    onChange={(e) => setPhysicalCountInput(e.target.value)}
                    className="form-control font-mono"
                    style={{ width: "100%", padding: "0.6rem 0.8rem", borderRadius: "0.45rem", background: "var(--bg-input)", color: "var(--text-primary)", border: "1px solid var(--border-subtle)" }}
                  />
                  <span style={{ fontSize: "0.72rem", color: "var(--text-muted)", marginTop: "0.2rem", display: "block" }}>
                    Enter total measured stock. The system calculates the exact difference from recorded inventory.
                  </span>
                </div>
              ) : (
                <div style={{ marginBottom: "1rem" }}>
                  <label className="form-label" style={{ display: "block", marginBottom: "0.4rem", fontWeight: 600, fontSize: "0.85rem" }}>
                    Signed Delta (+ to add, - to remove):
                  </label>
                  <input
                    type="number"
                    step="any"
                    placeholder="e.g. -2 for damage, or +5 for found"
                    value={manualDeltaInput}
                    onChange={(e) => setManualDeltaInput(e.target.value)}
                    className="form-control font-mono"
                    style={{ width: "100%", padding: "0.6rem 0.8rem", borderRadius: "0.45rem", background: "var(--bg-input)", color: "var(--text-primary)", border: "1px solid var(--border-subtle)" }}
                  />
                </div>
              )}

              {/* Reason Selector */}
              <div style={{ marginBottom: "1rem" }}>
                <label className="form-label" style={{ display: "block", marginBottom: "0.4rem", fontWeight: 600, fontSize: "0.85rem" }}>
                  Discrepancy Classification (Reason):
                </label>
                <select
                  className="form-control"
                  style={{ width: "100%", padding: "0.6rem 0.8rem", borderRadius: "0.45rem", background: "var(--bg-input)", color: "var(--text-primary)", border: "1px solid var(--border-subtle)" }}
                  value={correctionReason}
                  onChange={(e) => setCorrectionReason(e.target.value as CorrectionReason)}
                >
                  <option value="MISCOUNT">MISCOUNT — Count discrepancy / Physical audit adjustment</option>
                  <option value="DAMAGED">DAMAGED — Broken, dented, packaging tear, spilled</option>
                  <option value="EXPIRED">EXPIRED — Past expiration date / spoiled perishable</option>
                  <option value="LOST">LOST — Shrinkage, theft, missing in storage</option>
                </select>
              </div>

              {/* Explanatory Audit Note */}
              <div style={{ marginBottom: "1.25rem" }}>
                <label className="form-label" style={{ display: "block", marginBottom: "0.4rem", fontWeight: 600, fontSize: "0.85rem" }}>
                  Audit Explanation (Mandatory):
                </label>
                <textarea
                  rows={2}
                  placeholder="Provide audit justification (e.g. Broken jar during unloading / Monthly stocktake variance)"
                  value={correctionNote}
                  onChange={(e) => setCorrectionNote(e.target.value)}
                  className="form-control"
                  style={{ width: "100%", padding: "0.6rem 0.8rem", borderRadius: "0.45rem", background: "var(--bg-input)", color: "var(--text-primary)", border: "1px solid var(--border-subtle)", resize: "none" }}
                />
              </div>

              {/* Prepare Action Button */}
              <button
                type="button"
                className="btn btn-primary"
                style={{ width: "100%", padding: "0.75rem", background: "linear-gradient(135deg, #d97706 0%, #f59e0b 100%)", borderColor: "#f59e0b", fontWeight: 600 }}
                onClick={handlePrepareStockCorrection}
                disabled={preparingCorrection || !selectedCorrectionProductId}
              >
                {preparingCorrection ? "Preparing Adjustment Quote..." : "Prepare Stock Adjustment"}
              </button>
            </section>

            {/* Right Column: Historical Audit Trail & Movement History */}
            <StockAdjustmentsAuditLog
              totalCount={correctionHistory.length}
              items={filteredCorrectionHistory}
              searchQuery={correctionsSearchQuery}
              onSearchQueryChange={setCorrectionsSearchQuery}
            />
          </div>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* BUILD 12: OFFLINE SYNC & BACKUP WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "backups" && (
        <main className="purchase-workspace">
          <input
            ref={backupImportInputRef}
            id="backup-import-file-input"
            type="file"
            accept=".mosbackup,.json,application/json"
            style={{ display: "none" }}
            onChange={(e) => void handleImportBackupFile(e)}
          />
          {/* App-Private Storage Disclosure */}
          <div
            id="backup-storage-notice"
            style={{
              padding: "0.75rem 1rem",
              marginBottom: "1rem",
              borderRadius: "0.5rem",
              background: "rgba(245, 158, 11, 0.1)",
              border: "1px solid rgba(245, 158, 11, 0.3)",
              fontSize: "0.78rem",
              color: "var(--text-primary)",
              lineHeight: 1.45,
            }}
          >
            <strong>App-Private Local Storage:</strong> Backups are stored privately inside this device&apos;s app data directory (100% offline). Uninstalling Merchant OS or replacing the device permanently removes app-private backups unless you <strong>Export</strong> a copy to external storage. Exported <code>.mosbackup</code> archives contain sensitive business data (including hashed passwords and ledgers); Base64 and SHA-256 verify integrity only and are <strong>not encryption</strong>. Store exported backups securely.
            {(backupSettings?.corruptedFilesCount ?? 0) > 0 && (
              <div style={{ marginTop: "0.35rem", color: "var(--accent-rose)", fontWeight: 600 }}>
                ⚠ {backupSettings?.corruptedFilesCount} unreadable or corrupted .mosbackup file(s) detected in backup storage and excluded from restoration.
              </div>
            )}
          </div>
          {/* Top Metrics Cards */}
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))", gap: "1rem", marginBottom: "1.25rem" }}>
            {/* Auto Backup Card */}
            <div className="panel-card" style={{ padding: "1.2rem", display: "flex", flexDirection: "column", justifyContent: "space-between" }}>
              <div>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "0.5rem" }}>
                  <span className="panel-tag">On-Demand Policy</span>
                  <span
                    className="font-mono"
                    style={{
                      fontSize: "0.72rem",
                      fontWeight: 700,
                      padding: "0.2rem 0.5rem",
                      borderRadius: "0.3rem",
                      background: backupSettings?.autoBackupEnabled ? "rgba(16, 185, 129, 0.15)" : "rgba(148, 163, 184, 0.15)",
                      color: backupSettings?.autoBackupEnabled ? "var(--accent-emerald)" : "var(--text-muted)",
                    }}
                  >
                    {backupSettings?.autoBackupEnabled ? "ENABLED" : "PAUSED"}
                  </span>
                </div>
                <div style={{ fontSize: "1.1rem", fontWeight: 700, color: "var(--text-primary)", marginBottom: "0.25rem" }}>
                  Auto-Backup
                </div>
                <div style={{ fontSize: "0.78rem", color: "var(--text-muted)", marginBottom: "0.85rem" }}>
                  Runs when triggered while enabled &amp; online (no background OS service). Keeps up to 7 newest auto-backups (max 1 per day).
                </div>
              </div>
              <button
                id="backup-toggle-auto-btn"
                type="button"
                className={`btn ${backupSettings?.autoBackupEnabled ? "btn-secondary" : "btn-primary"}`}
                style={{ width: "100%", padding: "0.5rem", fontSize: "0.82rem" }}
                disabled={togglingAutoBackup || currentUser?.role !== "ADMIN"}
                onClick={() => void handleToggleAutoBackup(!backupSettings?.autoBackupEnabled)}
              >
                {currentUser?.role !== "ADMIN"
                  ? "Admin Only Setting"
                  : togglingAutoBackup
                  ? "Updating..."
                  : backupSettings?.autoBackupEnabled
                  ? "Disable Auto-Backup"
                  : "Enable Auto-Backup"}
              </button>
            </div>

            {/* Catalog Breakdown Card */}
            <div className="panel-card" style={{ padding: "1.2rem", display: "flex", flexDirection: "column", justifyContent: "space-between" }}>
              <div>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "0.5rem" }}>
                  <span className="panel-tag">Snapshot Archives</span>
                  <span className="font-mono" style={{ fontSize: "0.72rem", color: "var(--accent-cyan)", fontWeight: 700 }}>
                    {backupsList.length} Total
                  </span>
                </div>
                <div style={{ fontSize: "1.1rem", fontWeight: 700, color: "var(--text-primary)", marginBottom: "0.25rem" }}>
                  {backupSettings?.manualBackupsCount ?? 0} Manual <span style={{ color: "var(--text-muted)", fontWeight: 400, fontSize: "0.9rem" }}>/</span> {backupSettings?.autoBackupsCount ?? 0} Auto
                </div>
                <div style={{ fontSize: "0.78rem", color: "var(--text-muted)" }}>
                  Manual &amp; imported checkpoints are never purged by retention policies.
                </div>
              </div>
              <div style={{ fontSize: "0.75rem", color: "var(--text-secondary)", marginTop: "0.85rem" }}>
                Retention: <strong style={{ color: "var(--text-primary)" }}>7 auto-snapshots</strong> max
              </div>
            </div>

            {/* Latest Backup Card */}
            <div className="panel-card" style={{ padding: "1.2rem", display: "flex", flexDirection: "column", justifyContent: "space-between" }}>
              <div>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "0.5rem" }}>
                  <span className="panel-tag">Freshness Check</span>
                  <span className="font-mono" style={{ fontSize: "0.72rem", color: "var(--accent-emerald)" }}>LIVE</span>
                </div>
                <div style={{ fontSize: "1.1rem", fontWeight: 700, color: "var(--text-primary)", marginBottom: "0.25rem" }}>
                  {backupSettings?.lastBackupAt ? formatBackupTimestamp(backupSettings.lastBackupAt) : "No Backups Yet"}
                </div>
                <div style={{ fontSize: "0.78rem", color: "var(--text-muted)" }}>
                  {backupSettings?.lastBackupAt ? "Latest manual checkpoint" : "Create a baseline snapshot"}
                </div>
              </div>
              <div style={{ fontSize: "0.75rem", color: "var(--text-secondary)", marginTop: "0.85rem" }}>
                Auto Cycle: <strong style={{ color: "var(--text-primary)" }}>{backupSettings?.lastAutoBackupAt ? formatBackupTimestamp(backupSettings.lastAutoBackupAt) : "None Recorded"}</strong>
              </div>
            </div>

            {/* Architecture Sovereignty Card */}
            <div className="panel-card" style={{ padding: "1.2rem", display: "flex", flexDirection: "column", justifyContent: "space-between" }}>
              <div>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "0.5rem" }}>
                  <span className="panel-tag">Security & Integrity</span>
                  <span className="font-mono" style={{ fontSize: "0.72rem", color: "var(--accent-emerald)" }}>SHA-256</span>
                </div>
                <div style={{ fontSize: "1.1rem", fontWeight: 700, color: "var(--accent-emerald)", marginBottom: "0.25rem" }}>
                  100% Offline Sovereign
                </div>
                <div style={{ fontSize: "0.78rem", color: "var(--text-muted)" }}>
                  Atomic page snapshotting via SQLite Online Backup API. Zero cloud data leaks.
                </div>
              </div>
              <div style={{ fontSize: "0.75rem", color: "var(--accent-cyan)", marginTop: "0.85rem" }}>
                Durable Rollback Safe
              </div>
            </div>
          </div>

          {/* Backup Catalog Section */}
          <section className="panel-card" style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
            <div className="panel-header" style={{ marginBottom: "0.75rem", flexWrap: "wrap", gap: "0.75rem" }}>
              <div>
                <h2 className="panel-title">Backup Catalog &amp; Disaster Recovery</h2>
                <p className="panel-desc" style={{ fontSize: "0.78rem", color: "var(--text-muted)" }}>
                  Auditable SQLite database checkpoints. Each archive is verified with SHA-256, schema checks, and foreign keys before restore.
                </p>
              </div>
              <div style={{ display: "flex", gap: "0.5rem", alignItems: "center", flexWrap: "wrap" }}>
                <button
                  id="backup-refresh-btn"
                  type="button"
                  className="filter-pill-btn"
                  style={{ padding: "0.45rem 0.85rem", fontSize: "0.8rem" }}
                  onClick={() => void loadBackupStatus()}
                >
                  {loadingBackups ? "Loading..." : "↻ Refresh"}
                </button>
                {currentUser?.role === "ADMIN" && (
                  <button
                    id="backup-import-btn"
                    type="button"
                    className="btn btn-secondary"
                    style={{ padding: "0.5rem 0.85rem", fontSize: "0.82rem" }}
                    disabled={importingBackup}
                    onClick={() => void handleImportBackupClick()}
                  >
                    {importingBackup ? "Importing..." : "Import Backup"}
                  </button>
                )}
                <button
                  id="backup-create-btn"
                  type="button"
                  className="btn btn-primary"
                  style={{ padding: "0.5rem 1rem", fontSize: "0.85rem", display: "inline-flex", alignItems: "center", gap: "0.4rem" }}
                  onClick={() => setShowCreateBackupModal(true)}
                >
                  <span>+</span> Create Backup Now
                </button>
              </div>
            </div>

            {/* Filter & Search Toolbar */}
            <div style={{ display: "flex", gap: "0.75rem", marginBottom: "0.85rem", alignItems: "center" }}>
              <div style={{ display: "flex", gap: "0.35rem" }}>
                <button
                  type="button"
                  className={`filter-pill-btn ${backupFilter === "ALL" ? "active" : ""}`}
                  onClick={() => setBackupFilter("ALL")}
                >
                  All ({backupsList.length})
                </button>
                <button
                  type="button"
                  className={`filter-pill-btn ${backupFilter === "MANUAL" ? "active" : ""}`}
                  onClick={() => setBackupFilter("MANUAL")}
                >
                  Manual ({backupsList.filter((b) => b.backupType === "MANUAL").length})
                </button>
                <button
                  type="button"
                  className={`filter-pill-btn ${backupFilter === "AUTO" ? "active" : ""}`}
                  onClick={() => setBackupFilter("AUTO")}
                >
                  Auto ({backupsList.filter((b) => b.backupType === "AUTO").length})
                </button>
              </div>
              <div style={{ flex: 1 }}>
                <input
                  type="text"
                  className="form-control"
                  placeholder="Search by file name, date, checksum..."
                  value={backupSearchQuery}
                  onChange={(e) => setBackupSearchQuery(e.target.value)}
                  style={{ width: "100%", padding: "0.45rem 0.75rem", fontSize: "0.82rem", borderRadius: "0.4rem", background: "var(--bg-input)", border: "1px solid var(--border-subtle)", color: "var(--text-primary)" }}
                />
              </div>
            </div>

            {/* Backups Table */}
            <div style={{ flex: 1, overflowY: "auto", overflowX: "auto", minHeight: 0, border: "1px solid var(--border-subtle)", borderRadius: "0.5rem" }}>
              {filteredBackups.length === 0 ? (
                <div style={{ padding: "3rem 1.5rem", textAlign: "center", color: "var(--text-muted)" }}>
                  <div style={{ fontSize: "1.1rem", fontWeight: 600, color: "var(--text-secondary)", marginBottom: "0.4rem" }}>
                    No Backup Snapshots Found
                  </div>
                  <div style={{ fontSize: "0.82rem" }}>
                    {backupSearchQuery
                      ? "No backups matched your search query."
                      : "Create your first manual backup snapshot or turn on automatic protection."}
                  </div>
                </div>
              ) : (
                <table id="backup-catalog-table" className="items-table" style={{ width: "100%", minWidth: "640px", borderCollapse: "collapse" }}>
                  <thead>
                    <tr style={{ background: "rgba(255,255,255,0.02)", textAlign: "left", fontSize: "0.75rem", color: "var(--text-muted)", textTransform: "uppercase" }}>
                      <th style={{ padding: "0.75rem 1rem" }}>Snapshot / File</th>
                      <th style={{ padding: "0.75rem 0.75rem" }}>Type</th>
                      <th style={{ padding: "0.75rem 0.75rem" }}>Size & Records</th>
                      <th style={{ padding: "0.75rem 0.75rem" }}>SHA-256 Checksum</th>
                      <th style={{ padding: "0.75rem 1rem", textAlign: "right" }}>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {filteredBackups.map((b) => {
                      const isManual = b.backupType === "MANUAL";
                      const sizeKb = (b.fileSizeBytes / 1024).toFixed(1);
                      const dateStr = formatBackupTimestamp(b.createdAt);

                      return (
                        <tr key={b.id} style={{ borderTop: "1px solid var(--border-subtle)", fontSize: "0.82rem" }}>
                          <td style={{ padding: "0.75rem 1rem", maxWidth: "260px" }}>
                            <div className="font-mono" style={{ fontWeight: 600, color: "var(--text-primary)", fontSize: "0.8rem", wordBreak: "break-all" }}>
                              {b.fileName}
                            </div>
                            <div style={{ fontSize: "0.72rem", color: "var(--text-muted)" }}>{dateStr}</div>
                          </td>
                          <td style={{ padding: "0.75rem 0.75rem" }}>
                            <span
                              style={{
                                padding: "0.2rem 0.55rem",
                                borderRadius: "0.3rem",
                                fontSize: "0.7rem",
                                fontWeight: 700,
                                background: isManual ? "rgba(16, 185, 129, 0.15)" : "rgba(99, 102, 241, 0.15)",
                                color: isManual ? "#34d399" : "#a5b4fc",
                              }}
                            >
                              {b.backupType}
                            </span>
                          </td>
                          <td style={{ padding: "0.75rem 0.75rem" }}>
                            <div className="font-mono" style={{ color: "var(--text-primary)" }}>{sizeKb} KB</div>
                            <div style={{ fontSize: "0.72rem", color: "var(--text-muted)" }}>{b.totalRecords} records</div>
                          </td>
                          <td style={{ padding: "0.75rem 0.75rem" }}>
                            <span className="font-mono" style={{ fontSize: "0.75rem", color: "var(--text-secondary)" }} title={b.checksumSha256}>
                              {b.checksumSha256.slice(0, 16)}...
                            </span>
                          </td>
                          <td style={{ padding: "0.75rem 1rem", textAlign: "right" }}>
                            <div style={{ display: "inline-flex", gap: "0.5rem" }}>
                              <button
                                type="button"
                                className="btn btn-secondary"
                                style={{ padding: "0.35rem 0.65rem", fontSize: "0.75rem" }}
                                onClick={() => void handleValidateBackup(b)}
                              >
                                Inspect
                              </button>
                              {currentUser?.role === "ADMIN" && (
                                <>
                                  <button
                                    type="button"
                                    className="btn btn-secondary"
                                    style={{ padding: "0.35rem 0.65rem", fontSize: "0.75rem" }}
                                    disabled={exportingBackupFile === b.fileName}
                                    onClick={() => void handleExportBackup(b)}
                                  >
                                    {exportingBackupFile === b.fileName ? "Exporting..." : "Export"}
                                  </button>
                                  <button
                                    type="button"
                                    className="btn"
                                    style={{
                                      padding: "0.35rem 0.65rem",
                                      fontSize: "0.75rem",
                                      background: "rgba(239, 68, 68, 0.12)",
                                      color: "#f87171",
                                      border: "1px solid rgba(239, 68, 68, 0.25)",
                                    }}
                                    onClick={() => void handleOpenRestoreModal(b)}
                                  >
                                    Restore
                                  </button>
                                </>
                              )}
                            </div>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              )}
            </div>
          </section>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* FEATURE 3: STAFF MANAGEMENT WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "employees" && (
        <main className="purchase-workspace workspace-scrollable">
          {/* Top KPI Metrics Cards */}
          <div className="product-kpi-bar" style={{ gridTemplateColumns: "repeat(3, 1fr)" }}>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Total Staff</span>
              <span className="product-kpi-val cyan">{employeesList.length}</span>
              <span className="product-kpi-sub">Registered Staff Accounts</span>
            </div>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Active Staff</span>
              <span className="product-kpi-val emerald">
                {employeesList.filter((e) => e.isActive).length}
              </span>
              <span className="product-kpi-sub">Authorized to Sign In</span>
            </div>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Suspended Staff</span>
              <span className="product-kpi-val rose">
                {employeesList.filter((e) => !e.isActive).length}
              </span>
              <span className="product-kpi-sub">Login Disabled</span>
            </div>
          </div>

          {/* Action Header & List */}
          <section className="product-table-section">
            <div className="product-filter-bar">
              <div style={{ display: "flex", alignItems: "center", gap: "0.75rem" }}>
                <span style={{ fontWeight: 600, color: "var(--text-primary)", fontSize: "0.95rem" }}>
                  Staff Directory
                </span>
                <span className="tab-badge" style={{ background: "rgba(168, 85, 247, 0.2)", color: "#c084fc" }}>
                  {employeesList.length} Accounts
                </span>
              </div>
              <div style={{ display: "flex", gap: "0.6rem" }}>
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => void loadEmployees()}
                  disabled={loadingEmployees}
                  style={{ fontSize: "0.8rem", padding: "0.4rem 0.8rem" }}
                >
                  {loadingEmployees ? "Refreshing..." : "↻ Refresh"}
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => {
                    setNewEmployeeUsername("");
                    setNewEmployeePassword("");
                    setNewEmployeeConfirmPassword("");
                    setAddEmployeeError(null);
                    setShowAddEmployeeModal(true);
                  }}
                  style={{ fontSize: "0.8rem", padding: "0.4rem 0.9rem" }}
                >
                  + Add Employee
                </button>
              </div>
            </div>

            {/* Employees Table */}
            <div className="catalog-table-container">
              {employeesList.length === 0 ? (
                <div className="catalog-empty-box">
                  <div className="catalog-empty-title">No Employees Found</div>
                  <div className="catalog-empty-sub">
                    Click "+ Add Employee" to create credentials for your first staff member.
                  </div>
                </div>
              ) : (
                <table className="catalog-table">
                  <thead>
                    <tr>
                      <th>Employee</th>
                      <th>Account Role</th>
                      <th>Status</th>
                      <th>Active Permissions</th>
                      <th>Created</th>
                      <th style={{ textAlign: "right" }}>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {employeesList.map((emp) => (
                      <tr key={emp.id}>
                        <td>
                          <div style={{ display: "flex", alignItems: "center", gap: "0.5rem" }}>
                            <span style={{ fontSize: "1.1rem" }}>👤</span>
                            <div>
                              <div style={{ fontWeight: 600, color: "var(--text-primary)" }}>{emp.username}</div>
                              <div className="font-mono" style={{ fontSize: "0.7rem", color: "var(--text-muted)" }}>{emp.id}</div>
                            </div>
                          </div>
                        </td>
                        <td>
                          <span className="role-badge employee">EMPLOYEE</span>
                        </td>
                        <td>
                          {emp.isActive ? (
                            <span className="status-badge active">● ACTIVE</span>
                          ) : (
                            <span className="status-badge disabled">✕ DISABLED</span>
                          )}
                        </td>
                        <td>
                          <span
                            className="font-mono"
                            style={{
                              fontSize: "0.78rem",
                              fontWeight: 600,
                              color: emp.permissionsCount > 0 ? "var(--accent-cyan)" : "var(--text-muted)",
                            }}
                          >
                            {emp.permissionsCount} / 18 Granted
                          </span>
                        </td>
                        <td style={{ fontSize: "0.78rem", color: "var(--text-muted)" }}>
                          {formatActivityTimestamp(emp.createdAt)}
                        </td>
                        <td style={{ textAlign: "right" }}>
                          <div style={{ display: "inline-flex", gap: "0.45rem", justifyContent: "flex-end" }}>
                            <button
                              type="button"
                              className="btn btn-secondary"
                              style={{ padding: "0.25rem 0.65rem", fontSize: "0.72rem" }}
                              onClick={() => {
                                setSelectedEmployeeId(emp.id);
                                setActiveTab("permissions");
                              }}
                            >
                              Manage Permissions
                            </button>
                            {emp.isActive ? (
                              <button
                                type="button"
                                className="btn"
                                style={{
                                  padding: "0.25rem 0.65rem",
                                  fontSize: "0.72rem",
                                  background: "rgba(239, 68, 68, 0.12)",
                                  color: "#f87171",
                                  border: "1px solid rgba(239, 68, 68, 0.25)",
                                }}
                                onClick={() => setDeactivatingEmployee(emp)}
                              >
                                Disable
                              </button>
                            ) : (
                              <button
                                type="button"
                                className="btn"
                                style={{
                                  padding: "0.25rem 0.65rem",
                                  fontSize: "0.72rem",
                                  background: "rgba(16, 185, 129, 0.12)",
                                  color: "#34d399",
                                  border: "1px solid rgba(16, 185, 129, 0.25)",
                                }}
                                onClick={() => void handleEnableEmployee(emp)}
                              >
                                Enable
                              </button>
                            )}
                          </div>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>
          </section>
        </main>
      )}

      {/* ======================================================================================== */}
      {/* FEATURE 3: PERMISSION CONTROL WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "permissions" && (() => {
        const selectedEmployee =
          employeesList.find((e) => e.id === selectedEmployeeId) ||
          (employeesList.length > 0 ? employeesList[0] : null);

        return (
          <main className="purchase-workspace workspace-scrollable">
            {/* Employee Picker Banner */}
            <div className="panel-card" style={{ padding: "1.2rem", marginBottom: "0.25rem", flexShrink: 0 }}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "1rem" }}>
                <div>
                  <span className="panel-tag">Security &amp; Access Matrix</span>
                  <h3 style={{ fontSize: "1.1rem", fontWeight: 700, margin: "0.3rem 0 0.2rem 0", color: "var(--text-primary)", lineHeight: 1.3 }}>
                    Employee Capability Matrix
                  </h3>
                  <p style={{ margin: 0, fontSize: "0.78rem", color: "var(--text-secondary)" }}>
                    Authoritative backend security. Granted permissions enable features and tabs immediately.
                  </p>
                </div>

                {/* Selected Employee Dropdown */}
                {employeesList.length > 0 && (
                  <div style={{ display: "flex", alignItems: "center", gap: "0.6rem" }}>
                    <span style={{ fontSize: "0.8rem", color: "var(--text-muted)", fontWeight: 600 }}>Employee:</span>
                    <select
                      className="form-control"
                      style={{ minWidth: "240px", fontSize: "0.85rem", padding: "0.45rem 0.75rem", background: "var(--bg-input)", border: "1px solid var(--border-medium)" }}
                      value={selectedEmployee?.id || ""}
                      onChange={(e) => setSelectedEmployeeId(e.target.value)}
                    >
                      {employeesList.map((e) => (
                        <option key={e.id} value={e.id}>
                          {e.username} {e.isActive ? "(Active)" : "(Disabled)"} — {e.permissionsCount}/18
                        </option>
                      ))}
                    </select>
                  </div>
                )}
              </div>

              {/* Selected Employee Detail Banner */}
              {selectedEmployee && (
                <div
                  style={{
                    marginTop: "1rem",
                    padding: "0.75rem 1rem",
                    borderRadius: "0.5rem",
                    background: "var(--bg-card-hover)",
                    border: "1px solid var(--border-subtle)",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    flexWrap: "wrap",
                    gap: "0.75rem",
                  }}
                >
                  <div style={{ display: "flex", alignItems: "center", gap: "0.75rem" }}>
                    <span style={{ fontSize: "1.3rem" }}>👤</span>
                    <div>
                      <span style={{ fontWeight: 700, color: "var(--text-primary)", fontSize: "0.95rem" }}>
                        {selectedEmployee.username}
                      </span>
                      <span className="font-mono" style={{ fontSize: "0.72rem", color: "var(--text-muted)", marginLeft: "0.6rem" }}>
                        {selectedEmployee.id}
                      </span>
                    </div>
                    {selectedEmployee.isActive ? (
                      <span className="status-badge active" style={{ marginLeft: "0.5rem" }}>● ACTIVE</span>
                    ) : (
                      <span className="status-badge disabled" style={{ marginLeft: "0.5rem" }}>✕ DISABLED</span>
                    )}
                  </div>
                  <div style={{ display: "flex", alignItems: "center", gap: "0.8rem" }}>
                    <span className="font-mono" style={{ fontSize: "0.85rem", fontWeight: 700, color: "var(--accent-cyan)" }}>
                      {selectedEmployee.permissionsCount} of 18 Features Enabled
                    </span>
                    <button
                      type="button"
                      className="btn btn-secondary"
                      style={{ fontSize: "0.75rem", padding: "0.3rem 0.65rem" }}
                      onClick={() => setActiveTab("employees")}
                    >
                      ← Back to Staff List
                    </button>
                  </div>
                </div>
              )}
            </div>

            {/* Permissions Matrix Grouped by Domain */}
            {!selectedEmployee ? (
              <div className="catalog-empty-box" style={{ padding: "3rem" }}>
                <div className="catalog-empty-title">No Employees Configured</div>
                <div className="catalog-empty-sub">
                  Create your first employee account in the Staff Directory to configure granular permissions.
                </div>
              </div>
            ) : (
              <div style={{ display: "flex", flexDirection: "column", gap: "1.25rem" }}>
                {(["Core Operations", "Inventory & Pricing", "Customer & Khata", "Telemetry & Analytics", "Administration"] as const).map((category) => {
                  const categoryPerms = CANONICAL_PERMISSIONS.filter((p) => p.category === category);
                  const activeCount = categoryPerms.filter((p) => selectedEmployee.permissions.includes(p.key)).length;
                  return (
                    <div key={category} className="panel-card" style={{ padding: "1.1rem" }}>
                      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "0.85rem", borderBottom: "1px solid var(--border-subtle)", paddingBottom: "0.5rem" }}>
                        <span style={{ fontSize: "0.85rem", fontWeight: 700, textTransform: "uppercase", letterSpacing: "0.05em", color: "var(--accent-cyan)" }}>
                          {category}
                        </span>
                        <span className="font-mono" style={{ fontSize: "0.72rem", color: "var(--text-muted)" }}>
                          {activeCount} / {categoryPerms.length} Active
                        </span>
                      </div>

                      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(260px, 1fr))", gap: "0.85rem" }}>
                        {categoryPerms.map((perm) => {
                          const isGranted = selectedEmployee.permissions.includes(perm.key);
                          const isLoading = permissionActionLoading === perm.key;
                          return (
                            <div
                              key={perm.key}
                              style={{
                                background: isGranted ? "#EFF6FF" : "var(--bg-card-hover)",
                                border: isGranted ? "1px solid #BFDBFE" : "1px solid var(--border-subtle)",
                                borderRadius: "0.5rem",
                                padding: "0.85rem",
                                display: "flex",
                                flexDirection: "column",
                                justifyContent: "space-between",
                                gap: "0.6rem",
                              }}
                            >
                              <div>
                                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", marginBottom: "0.3rem" }}>
                                  <span style={{ fontWeight: 700, fontSize: "0.88rem", color: "var(--text-primary)" }}>
                                    {perm.name}
                                  </span>
                                  <span className="font-mono" style={{ fontSize: "0.68rem", color: "var(--text-muted)" }}>
                                    {perm.key}
                                  </span>
                                </div>
                                <p style={{ margin: 0, fontSize: "0.75rem", color: "var(--text-secondary)", lineHeight: 1.35 }}>
                                  {perm.description}
                                </p>
                              </div>

                              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", paddingTop: "0.4rem", borderTop: "1px solid rgba(255, 255, 255, 0.05)" }}>
                                <span
                                  style={{
                                    fontSize: "0.72rem",
                                    fontWeight: 700,
                                    color: isGranted ? "var(--accent-emerald)" : "var(--text-muted)",
                                  }}
                                >
                                  {isGranted ? "✓ GRANTED" : "✕ REVOKED"}
                                </span>
                                <button
                                  type="button"
                                  disabled={isLoading}
                                  className={`cyber-switch-btn ${isGranted ? "on" : "off"}`}
                                  onClick={() => void handleTogglePermission(selectedEmployee.id, perm.key, isGranted)}
                                >
                                  {isLoading ? "..." : isGranted ? "REVOKE" : "GRANT"}
                                </button>
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </main>
        );
      })()}

      {/* ======================================================================================== */}
      {/* BUILD 03: DEVICE AUTHORIZATION & ENTITLEMENT WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "devices" && (
        <main className="purchase-workspace workspace-scrollable">
          {/* Top KPI Metrics Cards */}
          <div className="product-kpi-bar" style={{ gridTemplateColumns: "repeat(4, 1fr)" }}>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Account Entitlement</span>
              <span className={`product-kpi-val ${subscriptionOverview?.effectiveEntitlementState === "ACTIVE" ? "emerald" : "rose"}`}>
                {subscriptionOverview?.effectiveEntitlementState || "ACTIVE"}
              </span>
              <span className="product-kpi-sub">{subscriptionOverview?.plan?.name || "Commercial Tier"}</span>
            </div>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Authorized Devices</span>
              <span className="product-kpi-val cyan">{devicesList.length}</span>
              <span className="product-kpi-sub">Total Registered Devices</span>
            </div>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Active Devices</span>
              <span className="product-kpi-val emerald">
                {devicesList.filter((d) => d.status === "ACTIVE").length}
              </span>
              <span className="product-kpi-sub">Hardware Authorized</span>
            </div>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Revoked Devices</span>
              <span className="product-kpi-val rose">
                {devicesList.filter((d) => d.status === "REVOKED").length}
              </span>
              <span className="product-kpi-sub">Access Terminated</span>
            </div>
          </div>

          {/* Action Header & List */}
          <section className="product-table-section">
            <div className="product-filter-bar">
              <div style={{ display: "flex", alignItems: "center", gap: "0.75rem" }}>
                <span style={{ fontWeight: 600, color: "var(--text-primary)", fontSize: "0.95rem" }}>
                  Device Authorization & Entitlements
                </span>
                <span className="tab-badge" style={{ background: "rgba(59, 130, 246, 0.2)", color: "#60a5fa" }}>
                  {devicesList.length} Devices
                </span>
              </div>
              <div style={{ display: "flex", gap: "0.6rem" }}>
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => void loadDevices()}
                  disabled={loadingDevices}
                  style={{ fontSize: "0.8rem", padding: "0.4rem 0.8rem" }}
                >
                  {loadingDevices ? "Refreshing..." : "↻ Refresh"}
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => {
                    setShowPairDeviceModal(true);
                    setActivePairingResult(null);
                    setPairDeviceName("");
                    setPairingActionMsg(null);
                  }}
                  style={{ fontSize: "0.8rem", padding: "0.4rem 0.8rem", display: "flex", alignItems: "center", gap: "0.4rem" }}
                >
                  <span>+ Pair New Device</span>
                </button>
              </div>
            </div>

            {devicesError && (
              <div className="error-banner" style={{ margin: "1rem" }}>
                ⚠️ {devicesError}
              </div>
            )}

            {/* Devices Table */}
            <div className="product-table-wrapper">
              <table className="product-table">
                <thead>
                  <tr>
                    <th>Device Name</th>
                    <th>Type</th>
                    <th>Status</th>
                    <th>Entitlement</th>
                    <th>Device ID</th>
                    <th>Registered</th>
                    <th>Last Seen</th>
                    <th style={{ textAlign: "right" }}>Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {devicesList.length === 0 ? (
                    <tr>
                      <td colSpan={8} style={{ textAlign: "center", padding: "3rem 1rem", color: "var(--text-muted)" }}>
                        {loadingDevices ? "Loading devices..." : "No devices paired yet. Click '+ Pair New Device' to authorize a workstation, tablet, or terminal."}
                      </td>
                    </tr>
                  ) : (
                    devicesList.map((dev) => {
                      const isActive = dev.status === "ACTIVE";
                      const isEntitled = dev.entitlementState === "ACTIVE";
                      return (
                        <tr key={dev.id} style={{ opacity: isActive ? 1 : 0.65 }}>
                          <td style={{ fontWeight: 600, color: "var(--text-primary)" }}>
                            {dev.deviceName}
                          </td>
                          <td>
                            <span className="badge badge-secondary" style={{ fontSize: "0.75rem", textTransform: "capitalize" }}>
                              {dev.deviceType}
                            </span>
                          </td>
                          <td>
                            <span
                              className="tab-badge"
                              style={{
                                background: isActive ? "rgba(16, 185, 129, 0.15)" : "rgba(239, 68, 68, 0.15)",
                                color: isActive ? "#34d399" : "#f87171",
                                fontWeight: 600,
                              }}
                            >
                              {dev.status}
                            </span>
                          </td>
                          <td>
                            <span
                              className="tab-badge"
                              style={{
                                background: isEntitled ? "rgba(16, 185, 129, 0.15)" : "rgba(245, 158, 11, 0.15)",
                                color: isEntitled ? "#34d399" : "#fbbf24",
                                fontWeight: 600,
                              }}
                            >
                              {dev.entitlementState}
                            </span>
                          </td>
                          <td style={{ fontFamily: "monospace", fontSize: "0.78rem", color: "var(--text-muted)" }}>
                            {dev.id}
                          </td>
                          <td style={{ fontSize: "0.8rem", color: "var(--text-muted)" }}>
                            {formatDeviceDate(dev.registeredAt)}
                          </td>
                          <td style={{ fontSize: "0.8rem", color: "var(--text-muted)" }}>
                            {formatDeviceDate(dev.lastSeenAt)}
                          </td>
                          <td style={{ textAlign: "right" }}>
                            {isActive ? (
                              <button
                                type="button"
                                className="btn btn-danger"
                                onClick={() => void handleRevokeDevice(dev.id, dev.deviceName)}
                                style={{ fontSize: "0.75rem", padding: "0.25rem 0.6rem" }}
                              >
                                Revoke
                              </button>
                            ) : (
                              <span style={{ fontSize: "0.75rem", color: "var(--text-muted)" }}>
                                Revoked
                              </span>
                            )}
                          </td>
                        </tr>
                      );
                    })
                  )}
                </tbody>
              </table>
            </div>
          </section>

          {/* PAIR DEVICE MODAL */}
          {showPairDeviceModal && (
            <div className="modal-backdrop" onClick={() => setShowPairDeviceModal(false)}>
              <div className="modal-card" style={{ maxWidth: "560px", width: "90%" }} onClick={(e) => e.stopPropagation()}>
                <div className="modal-header">
                  <h3 className="modal-title">
                    Pair New Device
                  </h3>
                  <button
                    type="button"
                    className="btn-modal-close"
                    aria-label="Close modal"
                    onClick={() => setShowPairDeviceModal(false)}
                  >
                    ✕
                  </button>
                </div>

                {!activePairingResult ? (
                  <>
                    <div className="modal-body">
                      <p style={{ margin: 0, fontSize: "0.85rem", color: "var(--text-secondary)" }}>
                        Create a cryptographically secure pairing challenge for a new terminal, tablet, or workstation.
                      </p>

                      <div>
                        <label style={{ display: "block", fontSize: "0.8rem", fontWeight: 600, marginBottom: "0.35rem" }}>
                          Target Device Name *
                        </label>
                        <input
                          type="text"
                          className="form-input"
                          placeholder="e.g. Counter Tablet B, Warehouse Scanner 1"
                          value={pairDeviceName}
                          onChange={(e) => setPairDeviceName(e.target.value)}
                          autoFocus
                        />
                      </div>

                      <div>
                        <label style={{ display: "block", fontSize: "0.8rem", fontWeight: 600, marginBottom: "0.35rem" }}>
                          Target Device Type
                        </label>
                        <select
                          className="form-input"
                          value={pairDeviceType}
                          onChange={(e) => setPairDeviceType(e.target.value as DeviceType)}
                        >
                          <option value="DESKTOP">Desktop Workstation</option>
                          <option value="MOBILE">Mobile Phone</option>
                          <option value="TABLET">Tablet</option>
                        </select>
                      </div>
                    </div>
                    <div className="modal-footer">
                      <button
                        type="button"
                        className="btn btn-secondary"
                        onClick={() => setShowPairDeviceModal(false)}
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        className="btn btn-primary"
                        onClick={() => void handleCreatePairingRequest()}
                        disabled={isCreatingPairing || !pairDeviceName.trim()}
                      >
                        {isCreatingPairing ? "Generating..." : "Generate Pairing Challenge"}
                      </button>
                    </div>
                  </>
                ) : (
                  <>
                    <div className="modal-body">
                      <div style={{ background: "#EFF6FF", border: "1px solid #BFDBFE", borderRadius: "8px", padding: "1rem" }}>
                        <span style={{ fontSize: "0.75rem", fontWeight: 700, textTransform: "uppercase", color: "var(--accent-blue)" }}>
                          Pairing PIN (6 Digits)
                        </span>
                        <div style={{ fontSize: "2rem", fontWeight: 800, letterSpacing: "0.35em", color: "#1D4ED8", marginTop: "0.25rem", fontFamily: "monospace" }}>
                          {activePairingResult.pairingPin}
                        </div>
                        <span style={{ fontSize: "0.78rem", color: "var(--text-muted)" }}>
                          Valid for 10 minutes • Expires: {activePairingResult.expiresAt}
                        </span>
                      </div>

                      <div>
                        <label style={{ display: "block", fontSize: "0.8rem", fontWeight: 600, marginBottom: "0.35rem" }}>
                          QR Payload / Transport Token
                        </label>
                        <textarea
                          readOnly
                          rows={3}
                          className="form-input"
                          style={{ fontFamily: "monospace", fontSize: "0.75rem", resize: "none" }}
                          value={activePairingResult.qrPayload}
                        />
                      </div>

                      {pairingActionMsg && (
                        <div style={{ background: "#F0FDF4", border: "1px solid #BBF7D0", borderRadius: "6px", padding: "0.75rem", color: "#15803D", fontSize: "0.82rem" }}>
                          ✓ {pairingActionMsg}
                        </div>
                      )}
                    </div>
                    <div className="modal-footer" style={{ justifyContent: "space-between" }}>
                      <button
                        type="button"
                        className="btn btn-secondary"
                        onClick={() => setShowPairDeviceModal(false)}
                      >
                        Close
                      </button>
                      <button
                        type="button"
                        className="btn btn-primary"
                        disabled={approvingPairingId === activePairingResult.pairingRequestId}
                        onClick={() => void handleApprovePairing(activePairingResult.pairingRequestId, activePairingResult.pairingPin)}
                      >
                        {approvingPairingId === activePairingResult.pairingRequestId ? "Approving..." : "Approve Pairing Now"}
                      </button>
                    </div>
                  </>
                )}
              </div>
            </div>
          )}
        </main>
      )}

      {/* ======================================================================================== */}
      {/* BUILD 04: SUBSCRIPTION & ENTITLEMENT FOUNDATION WORKSPACE */}
      {/* ======================================================================================== */}
      {activeTab === "subscription" && (
        <main className="purchase-workspace workspace-scrollable">
          {/* Top KPI Metrics Cards */}
          <div className="product-kpi-bar" style={{ gridTemplateColumns: "repeat(4, 1fr)" }}>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Current Plan</span>
              <span className="product-kpi-val cyan">
                {subscriptionOverview?.plan?.code || "PRO"}
              </span>
              <span className="product-kpi-sub">
                {subscriptionOverview?.plan?.name || "Professional Tier"}
              </span>
            </div>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Subscription Status</span>
              <span className={`product-kpi-val ${subscriptionOverview?.effectiveSubscriptionStatus === "ACTIVE" || subscriptionOverview?.effectiveSubscriptionStatus === "TRIAL"
                ? "emerald"
                : "rose"
                }`}>
                {subscriptionOverview?.effectiveSubscriptionStatus || "ACTIVE"}
              </span>
              <span className="product-kpi-sub">
                {subscriptionOverview?.subscription?.expiresAt ? `Expires: ${subscriptionOverview.subscription.expiresAt.substring(0, 10)}` : "Perpetual / Active"}
              </span>
            </div>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Account Entitlement</span>
              <span className={`product-kpi-val ${subscriptionOverview?.effectiveEntitlementState === "ACTIVE" ? "emerald" : "rose"
                }`}>
                {subscriptionOverview?.effectiveEntitlementState || "ACTIVE"}
              </span>
              <span className="product-kpi-sub">Commercial Access State</span>
            </div>
            <div className="product-kpi-card">
              <span className="product-kpi-label">Effective Access</span>
              <span className={`product-kpi-val ${subscriptionOverview?.canAccess !== false ? "emerald" : "rose"}`}>
                {subscriptionOverview?.canAccess !== false ? "GRANTED" : "DENIED"}
              </span>
              <span className="product-kpi-sub">Operations Authorized</span>
            </div>
          </div>

          {/* Subscription Details & Foundation Actions */}
          <section className="product-table-section">
            <div className="product-filter-bar">
              <div style={{ display: "flex", alignItems: "center", gap: "0.75rem" }}>
                <span style={{ fontWeight: 600, color: "var(--text-primary)", fontSize: "0.95rem" }}>
                  Subscription & Entitlement Details
                </span>
                <span className="tab-badge" style={{ background: "rgba(16, 185, 129, 0.2)", color: "#34d399" }}>
                  Foundation Status: Authoritative
                </span>
              </div>
              <div style={{ display: "flex", gap: "0.6rem" }}>
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => void loadSubscriptionOverview()}
                  disabled={loadingSubscription}
                  style={{ fontSize: "0.8rem", padding: "0.4rem 0.8rem" }}
                >
                  {loadingSubscription ? "Refreshing..." : "↻ Refresh"}
                </button>
              </div>
            </div>

            {subscriptionError && (
              <div className="error-banner" style={{ margin: "1rem" }}>
                ⚠️ {subscriptionError}
              </div>
            )}

            <div className="subscription-two-col-grid">
              {/* Subscription Overview Card */}
              <div style={{ background: "var(--bg-secondary)", borderRadius: "8px", padding: "1.25rem", border: "1px solid var(--border-subtle)" }}>
                <h4 style={{ margin: "0 0 1rem 0", color: "var(--text-primary)", fontSize: "0.95rem" }}>Active Subscription Overview</h4>
                <div style={{ display: "flex", flexDirection: "column", gap: "0.75rem", fontSize: "0.85rem" }}>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Plan Name:</span>
                    <span style={{ fontWeight: 600, color: "var(--text-primary)" }}>{subscriptionOverview?.plan?.name || "Pro Tier"} ({subscriptionOverview?.plan?.code || "PRO"})</span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Description:</span>
                    <span style={{ color: "var(--text-primary)" }}>{subscriptionOverview?.plan?.description || "High-throughput retail operations"}</span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Subscription ID:</span>
                    <span style={{ fontFamily: "var(--font-mono)", fontSize: "0.78rem", overflowWrap: "anywhere" }}>{subscriptionOverview?.subscription?.id || "sub_active_primary"}</span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Started At:</span>
                    <span>{formatSubscriptionTimestamp(subscriptionOverview?.subscription?.startedAt)}</span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Expires At:</span>
                    <span>{formatSubscriptionTimestamp(subscriptionOverview?.subscription?.expiresAt, "Never (Perpetual / Unrestricted)")}</span>
                  </div>
                  {subscriptionOverview?.subscription?.cancelledAt && (
                    <div className="subscription-kv-row" style={{ color: "var(--accent-rose)" }}>
                      <span>Cancelled At:</span>
                      <span>{formatSubscriptionTimestamp(subscriptionOverview.subscription.cancelledAt)}</span>
                    </div>
                  )}
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Account Entitlement:</span>
                    <span style={{ fontWeight: 600, color: subscriptionOverview?.effectiveEntitlementState === "ACTIVE" ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                      {subscriptionOverview?.effectiveEntitlementState || "ACTIVE"}
                    </span>
                  </div>
                </div>
              </div>

              {/* Administrative Foundation Controls */}
              <div style={{ background: "var(--bg-secondary)", borderRadius: "8px", padding: "1.25rem", border: "1px solid var(--border-subtle)" }}>
                <h4 style={{ margin: "0 0 0.5rem 0", color: "var(--text-primary)", fontSize: "0.95rem" }}>Admin Subscription Management</h4>
                <p style={{ margin: "0 0 1rem 0", color: "var(--text-secondary)", fontSize: "0.8rem", lineHeight: 1.4 }}>
                  Manage evaluation trials, active plans, and local subscription entitlements for this workspace.
                </p>
                <div style={{ display: "flex", flexDirection: "column", gap: "0.6rem" }}>
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={loadingSubscription}
                    onClick={() => void handleStartTrial()}
                    style={{ fontSize: "0.82rem", padding: "0.5rem 0.8rem", textAlign: "left" }}
                  >
                    🚀 Start 14-Day Evaluation Trial
                  </button>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    disabled={loadingSubscription}
                    onClick={() => void handleActivatePlan("PRO")}
                    style={{ fontSize: "0.82rem", padding: "0.5rem 0.8rem", textAlign: "left" }}
                  >
                    ⭐ Activate Professional Tier (1 Year)
                  </button>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    disabled={loadingSubscription}
                    onClick={() => void handleActivatePlan("BUSINESS")}
                    style={{ fontSize: "0.82rem", padding: "0.5rem 0.8rem", textAlign: "left" }}
                  >
                    🏢 Activate Business Tier (1 Year)
                  </button>
                  <button
                    type="button"
                    className="btn btn-danger"
                    disabled={loadingSubscription}
                    onClick={() => void handleCancelSubscription()}
                    style={{ fontSize: "0.82rem", padding: "0.5rem 0.8rem", textAlign: "left", marginTop: "0.5rem" }}
                  >
                    ✕ Cancel Active Subscription (Revoke Entitlement)
                  </button>
                </div>

                {subscriptionPlansList.length > 0 && (
                  <div style={{ marginTop: "1rem", paddingTop: "0.75rem", borderTop: "1px dashed var(--border-subtle)" }}>
                    <span style={{ fontSize: "0.75rem", color: "var(--text-tertiary)", display: "block", marginBottom: "0.4rem" }}>
                      Registered Offering Plans ({subscriptionPlansList.length}):
                    </span>
                    <div style={{ display: "flex", flexWrap: "wrap", gap: "0.4rem" }}>
                      {subscriptionPlansList.map((p) => (
                        <span key={p.id} className="tab-badge" style={{ fontSize: "0.72rem", background: "var(--bg-tertiary)", color: "var(--text-secondary)" }}>
                          {p.code}: {p.name}
                        </span>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            </div>
          </section>

          {/* BUILD 05: Cryptographic License & Offline Activation */}
          <section className="product-table-section" style={{ marginTop: "1.5rem" }}>
            <div className="product-filter-bar">
              <div style={{ display: "flex", alignItems: "center", gap: "0.75rem" }}>
                <span style={{ fontWeight: 600, color: "var(--text-primary)", fontSize: "0.95rem" }}>
                  Cryptographic License & Offline Activation
                </span>
                <span
                  className="tab-badge"
                  style={{
                    background: licenseOverview?.isValid ? "rgba(16, 185, 129, 0.2)" : "rgba(244, 63, 94, 0.2)",
                    color: licenseOverview?.isValid ? "#34d399" : "#fb7185",
                  }}
                >
                  Status: {licenseOverview?.license?.status || (licenseOverview?.hasLicense ? "ACTIVE" : "NO LICENSE")}
                </span>
              </div>
              <div style={{ display: "flex", gap: "0.6rem" }}>
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => void loadLicenseOverview()}
                  disabled={loadingLicense}
                  style={{ fontSize: "0.8rem", padding: "0.4rem 0.8rem" }}
                >
                  {loadingLicense ? "Checking..." : "↻ Verify License"}
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => setShowImportLicenseModal(true)}
                  style={{ fontSize: "0.8rem", padding: "0.4rem 0.8rem" }}
                >
                  🔑 Import License
                </button>
              </div>
            </div>

            {licenseError && (
              <div className="error-banner" style={{ margin: "1rem" }}>
                ⚠️ {licenseError}
              </div>
            )}

            <div className="subscription-two-col-grid">
              {/* License Details Card */}
              <div style={{ background: "var(--bg-secondary)", borderRadius: "8px", padding: "1.25rem", border: "1px solid var(--border-subtle)" }}>
                <h4 style={{ margin: "0 0 1rem 0", color: "var(--text-primary)", fontSize: "0.95rem" }}>Cryptographic License Grant</h4>
                <div style={{ display: "flex", flexDirection: "column", gap: "0.75rem", fontSize: "0.85rem" }}>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>License ID:</span>
                    <span style={{ fontFamily: "var(--font-mono)", fontSize: "0.78rem", overflowWrap: "anywhere" }}>{licenseOverview?.license?.id || "N/A"}</span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Plan Code:</span>
                    <span style={{ fontWeight: 600, color: "var(--text-primary)" }}>{licenseOverview?.license?.planCode || "PRO"}</span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Valid From:</span>
                    <span>{formatSubscriptionTimestamp(licenseOverview?.license?.validFrom)}</span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Expires At:</span>
                    <span style={{ color: licenseOverview?.isExpired ? "var(--accent-rose)" : "inherit" }}>
                      {formatSubscriptionTimestamp(licenseOverview?.license?.expiresAt, "Never (Perpetual / Unrestricted)")}
                    </span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Signature Algorithm:</span>
                    <span style={{ fontFamily: "var(--font-mono)", fontSize: "0.78rem", color: "var(--text-secondary)" }}>Ed25519 (Asymmetric Public Key)</span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Cryptographic Verification:</span>
                    <span style={{ fontWeight: 600, color: licenseOverview?.isValid ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                      {licenseOverview?.isValid ? "✓ Cryptographically Verified (Local Offline)" : "✗ Unverified or Expired"}
                    </span>
                  </div>
                </div>
              </div>

              {/* Device Seat & Offline Activation Card */}
              <div style={{ background: "var(--bg-secondary)", borderRadius: "8px", padding: "1.25rem", border: "1px solid var(--border-subtle)" }}>
                <h4 style={{ margin: "0 0 0.5rem 0", color: "var(--text-primary)", fontSize: "0.95rem" }}>Device Seat & Offline Activation</h4>
                <p style={{ margin: "0 0 1rem 0", color: "var(--text-secondary)", fontSize: "0.8rem", lineHeight: 1.4 }}>
                  Merchant OS operates fully offline after local cryptographic activation. Device seats are governed by the license grant tier limit.
                </p>
                <div style={{ display: "flex", flexDirection: "column", gap: "0.75rem", fontSize: "0.85rem" }}>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Device Seat Limit:</span>
                    <span style={{ fontWeight: 600 }}>{licenseOverview?.deviceLimit && licenseOverview.deviceLimit < 9999 ? formatCountLabel(licenseOverview.deviceLimit, "Device") : "Unlimited Seats"}</span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Active Device Activations:</span>
                    <span style={{ fontWeight: 600 }}>{formatCountLabel(licenseOverview?.activationsCount ?? 0, "seat")} used</span>
                  </div>
                  <div className="subscription-kv-row">
                    <span style={{ color: "var(--text-secondary)" }}>Current Device Activation:</span>
                    <span style={{ fontWeight: 600, color: licenseOverview?.currentDeviceActivated ? "var(--accent-emerald)" : "var(--accent-amber)" }}>
                      {licenseOverview?.currentDeviceActivated ? "✓ Device Activated Locally" : "Pending Activation"}
                    </span>
                  </div>
                  {!licenseOverview?.currentDeviceActivated && (
                    <button
                      type="button"
                      className="btn btn-secondary"
                      disabled={loadingLicense}
                      onClick={() => void handleActivateThisDevice()}
                      style={{ fontSize: "0.82rem", padding: "0.5rem 0.8rem", marginTop: "0.5rem" }}
                    >
                      💻 Activate This Physical Device Seat
                    </button>
                  )}
                </div>
              </div>
            </div>
          </section>

          {/* Import License Modal */}
          {renderImportLicenseModal()}
        </main>
      )}

      {activeTab === "reports" && isPermitted("REPORTS") && (
        <ReportsAnalyticsWorkspace
          report={reportsAnalyticsData}
          loading={loadingReportsAnalytics}
          error={reportsAnalyticsError}
          filterValidationError={reportsFilterError}
          startDate={reportsStartDate}
          endDate={reportsEndDate}
          activePreset={reportsPreset}
          comparePrevious={reportsComparePrevious}
          canViewExpenseDetails={isPermitted("EXPENSES")}
          expenseDetails={reportExpenseDetails}
          loadingExpenseDetails={loadingReportExpenseDetails}
          expenseDetailsError={reportExpenseDetailsError}
          onSelectPreset={handleSelectReportPreset}
          onChangeStartDate={handleChangeReportStartDate}
          onChangeEndDate={handleChangeReportEndDate}
          onToggleCompare={handleToggleReportCompare}
          onRefresh={() =>
            void fetchReportsAnalytics(reportsStartDate, reportsEndDate, reportsComparePrevious)
          }
          onReset={handleResetReports}
          onOpenDailyReport={handleOpenDailyReport}
          onLoadExpenseDetails={(cat) => void handleLoadReportExpenseDetails(cat)}
          onClearExpenseDetails={() => {
            reportExpenseRequestRef.current += 1;
            setReportExpenseDetails(null);
            setReportExpenseDetailsError(null);
          }}
        />
      )}

      {activeTab === "ai" && (
        <AiAssistantWorkspace
          currentUser={currentUser}
          onNavigateTab={(tab) => {
            if (
              [
                "dashboard",
                "products",
                "pos",
                "purchases",
                "suppliers",
                "expenses",
                "transactions",
                "credits",
                "orders",
                "returns",
                "corrections",
                "backups",
              ].includes(tab)
            ) {
              setActiveTab(tab as any);
            }
          }}
        />
      )}
      </ErrorBoundary>


      {/* ======================================================================================== */}
      {/* 4. MODALS: SALE QUOTE CONFIRMATION */}
      {/* ======================================================================================== */}
      {preparedSaleQuote && (
        <div className="modal-backdrop">
          <div
            className="modal-dialog sale-quote-modal-dialog"
            role="dialog"
            aria-modal="true"
            aria-labelledby="confirm-sale-modal-title"
          >
            <div className="modal-header">
              <div>
                <h3 id="confirm-sale-modal-title" className="modal-title">
                  Confirm Sale &amp; Generate Invoice
                </h3>
                <div className="modal-subtitle">Pre-Commit Inventory &amp; Settlement Review</div>
              </div>
              <button
                type="button"
                className="btn-modal-close"
                aria-label="Close modal"
                onClick={() => setPreparedSaleQuote(null)}
                disabled={confirmingSale}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="quote-metadata-banner">
                <div className="quote-meta-item">
                  <span className="meta-label">Invoice:</span>
                  <span className="meta-val font-mono">{preparedSaleQuote.saleNumber}</span>
                </div>
                <div className="quote-meta-item">
                  <span className="meta-label">Customer:</span>
                  <span className="meta-val">{preparedSaleQuote.customerName || "Walk-in Customer"}</span>
                </div>
                <div className="quote-meta-item">
                  <span className="meta-label">Preparation Token:</span>
                  <span className="meta-token">{preparedSaleQuote.preparationToken.slice(0, 16)}...</span>
                </div>
              </div>

              <div className="quote-items-preview">
                <table className="items-table sale-quote-table">
                  <thead>
                    <tr>
                      <th>Product</th>
                      <th className="num">Quantity</th>
                      <th className="num">Selling Price</th>
                      <th className="num">Line Total</th>
                    </tr>
                  </thead>
                  <tbody>
                    {preparedSaleQuote.items.map((it) => (
                      <tr key={it.productId}>
                        <td className="sale-quote-product-cell">{it.productName}</td>
                        <td className="num font-mono">{formatStockWithUnit(it.quantity, it.unit)}</td>
                        <td className="num font-mono">{formatCurrencyInr(it.unitPriceCents)}</td>
                        <td className="num font-mono">{formatCurrencyInr(it.lineTotalCents)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="quote-totals-grid">
                <div className="quote-total-box">
                  <span className="box-title">Total Sale</span>
                  <span className="box-amount">{formatCurrencyInr(preparedSaleQuote.totalAmountCents)}</span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Settlement Mode</span>
                  <span
                    className="box-amount"
                    style={{
                      color:
                        preparedSaleQuote.settlementMode === "PAID"
                          ? "var(--accent-emerald)"
                          : "var(--accent-amber)",
                    }}
                  >
                    {preparedSaleQuote.settlementMode}
                  </span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">
                    {preparedSaleQuote.settlementMode === "PAID" ? "Method" : "Khata Balance"}
                  </span>
                  <span className="box-amount">
                    {preparedSaleQuote.settlementMode === "PAID"
                      ? preparedSaleQuote.paymentMethod || "CASH"
                      : `Due: ${formatCurrencyInr(preparedSaleQuote.creditAmountCents)}`}
                  </span>
                </div>
              </div>

              <div className="alert-box-info">
                <strong>Zero Oversell Stock Protection:</strong> Confirming this sale executes an atomic conditional stock decrement on SQLite and immediately commits the transaction.
              </div>
            </div>

            <div className="modal-footer sale-modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setPreparedSaleQuote(null)}
                disabled={confirmingSale}
              >
                Back to Cart
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleConfirmSale}
                disabled={confirmingSale}
              >
                {confirmingSale ? "Committing..." : "Confirm & Issue Receipt"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 4. MODALS: SALE COMPLETED RECEIPT */}
      {/* ======================================================================================== */}
      {completedSaleReceipt && (
        <div className="modal-backdrop">
          <div
            className="modal-dialog sale-receipt-modal-dialog"
            role="dialog"
            aria-modal="true"
            aria-labelledby="sale-complete-modal-title"
          >
            <div className="modal-header">
              <div className="receipt-header">
                <div className="receipt-check-icon" style={{ flexShrink: 0 }}>
                  &#10003;
                </div>
                <div style={{ minWidth: 0 }}>
                  <h3 id="sale-complete-modal-title" className="modal-title">
                    Sale Complete &amp; Committed
                  </h3>
                  <div className="modal-subtitle">Invoice #{completedSaleReceipt.saleNumber}</div>
                </div>
              </div>
              <button
                type="button"
                className="btn-modal-close"
                aria-label="Close modal"
                onClick={() => setCompletedSaleReceipt(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="receipt-paper">
                <div style={{ textAlign: "center", marginBottom: "0.75rem" }}>
                  <strong style={{ fontSize: "1rem" }}>MERCHANT OS STORE</strong>
                  <div style={{ fontSize: "0.7rem", color: "#64748b" }}>Local Sovereign Retail Outlet</div>
                  <div style={{ fontSize: "0.7rem", color: "#64748b" }}>Tax Invoice / Bill of Sale</div>
                </div>

                <div className="divider-dashed" />

                <div className="receipt-row">
                  <span>Invoice No:</span>
                  <strong>{completedSaleReceipt.saleNumber}</strong>
                </div>
                <div className="receipt-row">
                  <span>Date:</span>
                  <span>{formatHistoryDateTime(completedSaleReceipt.createdAt || completedSaleReceipt.saleDate)}</span>
                </div>
                {completedSaleReceipt.customerName && (
                  <div className="receipt-row">
                    <span>Customer:</span>
                    <span>{completedSaleReceipt.customerName} {completedSaleReceipt.customerPhone || ""}</span>
                  </div>
                )}
                <div className="receipt-row">
                  <span>Settlement:</span>
                  <strong>
                    {completedSaleReceipt.settlementMode}{" "}
                    {completedSaleReceipt.paymentMethod ? `(${completedSaleReceipt.paymentMethod})` : ""}
                  </strong>
                </div>

                <div className="divider-dashed" />

                <div className="receipt-items-list">
                  {completedSaleReceipt.items.map((it) => (
                    <div key={it.productId} className="receipt-item-line">
                      <div>
                        <div>{it.productName}</div>
                        <span className="receipt-sub">
                          {formatStockWithUnit(it.quantity, it.unit)} &times; {formatCurrencyInr(it.unitPriceCents)}
                        </span>
                      </div>
                      <div>{formatCurrencyInr(it.totalCents)}</div>
                    </div>
                  ))}
                </div>

                <div className="divider-dashed" />

                <div className="receipt-row receipt-total-row">
                  <span>TOTAL AMOUNT:</span>
                  <span>{formatCurrencyInr(completedSaleReceipt.totalAmountCents)}</span>
                </div>
                <div className="receipt-row">
                  <span>Paid:</span>
                  <span>{formatCurrencyInr(completedSaleReceipt.paidAmountCents)}</span>
                </div>
                {completedSaleReceipt.creditAmountCents > 0 && (
                  <div className="receipt-row" style={{ color: "#d97706" }}>
                    <span>Khata Due:</span>
                    <span>{formatCurrencyInr(completedSaleReceipt.creditAmountCents)}</span>
                  </div>
                )}

                <div className="divider-dashed" />
                <div style={{ textAlign: "center", fontSize: "0.7rem", color: "#64748b" }}>
                  Thank You for Your Business!
                </div>
              </div>
            </div>

            <div className="modal-footer sale-modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => window.print()}
              >
                Print Receipt
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => setCompletedSaleReceipt(null)}
              >
                New Sale
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 5. MODALS: INLINE CREATE CUSTOMER */}
      {/* ======================================================================================== */}
      {showAddCustomerModal && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "420px" }}>
            <div className="modal-header">
              <h3 className="modal-title">Register Customer</h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => setShowAddCustomerModal(false)}
              >
                &times;
              </button>
            </div>

            <form onSubmit={handleCreateCustomer}>
              <div className="modal-body">
                <div className="form-group">
                  <label className="field-label">Customer Name *</label>
                  <input
                    type="text"
                    required
                    placeholder="e.g. Ramesh Sharma"
                    value={newCustomerName}
                    onChange={(e) => setNewCustomerName(e.target.value)}
                    className="input-field"
                    autoFocus
                  />
                </div>
                <div className="form-group">
                  <label className="field-label">Phone Number (Optional)</label>
                  <input
                    type="text"
                    placeholder="+919811100001"
                    value={newCustomerPhone}
                    onChange={(e) => setNewCustomerPhone(e.target.value)}
                    className="input-field"
                  />
                </div>
              </div>

              <div className="modal-footer">
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => setShowAddCustomerModal(false)}
                  disabled={addingCustomer}
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  className="btn btn-primary"
                  disabled={addingCustomer}
                >
                  {addingCustomer ? "Saving..." : "Create & Select"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 6. MODALS: PURCHASE QUOTE CONFIRMATION */}
      {/* ======================================================================================== */}
      {preparedPurchaseQuote && (
        <div className="modal-backdrop">
          <div className="modal-card">
            <div className="modal-header">
              <h3 className="modal-title">Review & Confirm Inbound Purchase</h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => setPreparedPurchaseQuote(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="quote-metadata-banner">
                <div>
                  <span className="meta-label">PO Number:</span>
                  <span className="meta-val font-mono">{preparedPurchaseQuote.purchaseNumber}</span>
                </div>
                <div>
                  <span className="meta-label">Supplier:</span>
                  <span className="meta-val">{preparedPurchaseQuote.supplierName}</span>
                </div>
                <div>
                  <span className="meta-label">Preparation Token:</span>
                  <span className="meta-token">{preparedPurchaseQuote.preparationToken.slice(0, 16)}...</span>
                </div>
              </div>

              <div className="quote-items-preview">
                <table className="items-table">
                  <thead>
                    <tr>
                      <th>Product</th>
                      <th>Quantity</th>
                      <th>Buying Cost</th>
                      <th>Total</th>
                    </tr>
                  </thead>
                  <tbody>
                    {preparedPurchaseQuote.items.map((it) => (
                      <tr key={it.productId}>
                        <td>{it.productName}</td>
                        <td>{formatStockWithUnit(it.quantity, it.unit)}</td>
                        <td>{formatCurrencyInr(it.unitCostCents)}</td>
                        <td>{formatCurrencyInr(it.lineTotalCents)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="quote-totals-grid">
                <div className="quote-total-box">
                  <span className="box-title">Total PO Amount</span>
                  <span className="box-amount">{formatCurrencyInr(preparedPurchaseQuote.totalAmountCents)}</span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Paid Amount</span>
                  <span className="box-amount text-emerald">{formatCurrencyInr(preparedPurchaseQuote.paidAmountCents)}</span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Supplier Payable Due</span>
                  <span className="box-amount text-amber">{formatCurrencyInr(preparedPurchaseQuote.creditAmountCents)}</span>
                </div>
              </div>

              <div className="alert-box-info">
                <strong>Two-Stage Confirmation:</strong> Stock quantities and supplier accounts will only be updated after confirmation.
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setPreparedPurchaseQuote(null)}
                disabled={confirmingPurchase}
              >
                Back to Edit
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleConfirmPurchase}
                disabled={confirmingPurchase}
              >
                {confirmingPurchase ? "Committing..." : "Confirm & Update Inventory"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 7. MODALS: PURCHASE COMPLETED RECEIPT */}
      {/* ======================================================================================== */}
      {completedPurchaseReceipt && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "480px" }}>
            <div className="modal-header">
              <div className="receipt-header">
                <div className="receipt-check-icon">&#10003;</div>
                <div>
                  <h3 className="modal-title">Purchase Order Committed</h3>
                  <div className="header-subtitle">PO #{completedPurchaseReceipt.purchaseNumber}</div>
                </div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setCompletedPurchaseReceipt(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="receipt-paper">
                <div style={{ textAlign: "center", marginBottom: "0.75rem" }}>
                  <strong style={{ fontSize: "1rem" }}>MERCHANT OS GOODS INWARD</strong>
                  <div style={{ fontSize: "0.7rem", color: "#64748b" }}>Inventory Receipt & Stock Voucher</div>
                </div>

                <div className="divider-dashed" />

                <div className="receipt-row">
                  <span>PO Number:</span>
                  <strong>{completedPurchaseReceipt.purchaseNumber}</strong>
                </div>
                <div className="receipt-row">
                  <span>Date:</span>
                  <span>{formatHistoryDateTime(completedPurchaseReceipt.createdAt || completedPurchaseReceipt.purchaseDate)}</span>
                </div>
                <div className="receipt-row">
                  <span>Supplier:</span>
                  <span>{completedPurchaseReceipt.supplierName}</span>
                </div>
                <div className="receipt-row">
                  <span>Status:</span>
                  <strong>{completedPurchaseReceipt.paymentStatus}</strong>
                </div>

                <div className="divider-dashed" />

                <div className="receipt-items-list">
                  {completedPurchaseReceipt.items.map((it) => (
                    <div key={it.productId} className="receipt-item-line">
                      <div>
                        <div>{it.productName}</div>
                        <span className="receipt-sub">
                          {formatStockWithUnit(it.quantity, it.unit)} &times; {formatCurrencyInr(it.unitCostCents)}
                        </span>
                      </div>
                      <div>{formatCurrencyInr(it.totalCents)}</div>
                    </div>
                  ))}
                </div>

                <div className="divider-dashed" />

                <div className="receipt-row receipt-total-row">
                  <span>TOTAL COST:</span>
                  <span>{formatCurrencyInr(completedPurchaseReceipt.totalAmountCents)}</span>
                </div>
                <div className="receipt-row">
                  <span>Amount Paid:</span>
                  <span>{formatCurrencyInr(completedPurchaseReceipt.paidAmountCents)}</span>
                </div>
                <div className="receipt-row">
                  <span>Payable Due:</span>
                  <span>{formatCurrencyInr(completedPurchaseReceipt.creditAmountCents)}</span>
                </div>
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => window.print()}
              >
                Print Voucher
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => setCompletedPurchaseReceipt(null)}
              >
                Close & New Order
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 8. MODALS: INLINE CREATE SUPPLIER */}
      {/* ======================================================================================== */}
      {showAddSupplierModal && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "420px" }}>
            <div className="modal-header">
              <h3 className="modal-title">Create New Supplier</h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => setShowAddSupplierModal(false)}
              >
                &times;
              </button>
            </div>

            <form onSubmit={handleCreateSupplier}>
              <div className="modal-body">
                <div className="form-group">
                  <label className="field-label">Supplier Name *</label>
                  <input
                    type="text"
                    required
                    placeholder="e.g. Punjab Agro Wholesalers"
                    value={newSupplierName}
                    onChange={(e) => setNewSupplierName(e.target.value)}
                    className="input-field"
                    autoFocus
                  />
                </div>
                <div className="form-group">
                  <label className="field-label">Phone Number (Optional)</label>
                  <input
                    type="text"
                    placeholder="+919811122233"
                    value={newSupplierPhone}
                    onChange={(e) => setNewSupplierPhone(e.target.value)}
                    className="input-field"
                  />
                </div>
              </div>

              <div className="modal-footer">
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => setShowAddSupplierModal(false)}
                  disabled={addingSupplier}
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  className="btn btn-primary"
                  disabled={addingSupplier}
                >
                  {addingSupplier ? "Creating..." : "Save Supplier"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 9. MODALS: RECORD CUSTOMER PAYMENT (BUILD 08) */}
      {/* ======================================================================================== */}
      {showRecordPaymentModal && selectedCreditCustomer && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "460px" }}>
            <div className="modal-header">
              <div>
                <h3 className="modal-title">Record Khata Payment</h3>
                <div className="header-subtitle">{selectedCreditCustomer.name} {selectedCreditCustomer.phone ? `(${selectedCreditCustomer.phone})` : ""}</div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setShowRecordPaymentModal(false)}
              >
                &times;
              </button>
            </div>

            <form onSubmit={handlePreparePayment}>
              <div className="modal-body">
                {/* Current Outstanding Due Notice Box */}
                <div className="alert-box-info" style={{ background: "#FFFBEB", borderLeft: "3px solid #D97706", color: "#92400E", marginBottom: "1rem" }}>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <span>Current Outstanding Khata Due:</span>
                    <strong style={{ fontSize: "1.05rem" }}>
                      ₹{(selectedCreditCustomer.currentCreditCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                    </strong>
                  </div>
                </div>

                {/* Amount Input */}
                <div className="form-group">
                  <label className="field-label">
                    Settlement Amount (₹) <span className="label-required">* Mandatory</span>
                  </label>
                  <input
                    type="number"
                    step="0.01"
                    min="0.01"
                    max={(selectedCreditCustomer.currentCreditCents / 100).toFixed(2)}
                    required
                    placeholder="0.00"
                    value={paymentAmountRupees}
                    onChange={(e) => setPaymentAmountRupees(e.target.value)}
                    className="input-field"
                    style={{ fontSize: "1.2rem", fontWeight: 700 }}
                    autoFocus
                  />
                </div>

                {/* Preset Amount Buttons */}
                <div style={{ display: "flex", gap: "0.4rem", flexWrap: "wrap", marginBottom: "1rem" }}>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    style={{ fontSize: "0.75rem", padding: "0.25rem 0.6rem" }}
                    onClick={() => setPaymentAmountRupees((selectedCreditCustomer.currentCreditCents / 100).toFixed(2))}
                  >
                    Full Due ({formatCurrencyInr(selectedCreditCustomer.currentCreditCents)})
                  </button>
                  {[500, 1000, 2000].map((preset) => {
                    const presetCents = preset * 100;
                    if (presetCents >= selectedCreditCustomer.currentCreditCents) return null;
                    return (
                      <button
                        key={preset}
                        type="button"
                        className="btn btn-secondary"
                        style={{ fontSize: "0.75rem", padding: "0.25rem 0.6rem" }}
                        onClick={() => setPaymentAmountRupees(preset.toFixed(2))}
                      >
                        ₹{preset.toLocaleString("en-IN")}
                      </button>
                    );
                  })}
                </div>

                {/* Payment Method */}
                <div className="form-group">
                  <label className="field-label">Payment Method *</label>
                  <select
                    value={paymentMethod}
                    onChange={(e) => setPaymentMethod(e.target.value as PaymentMethod)}
                    className="select-field"
                  >
                    <option value="CASH">CASH (Physical Currency)</option>
                    <option value="UPI">UPI (Google Pay, PhonePe, Paytm)</option>
                    <option value="BANK_TRANSFER">BANK TRANSFER (IMPS / NEFT)</option>
                    <option value="CARD">CARD (Debit / Credit POS)</option>
                  </select>
                </div>

                {/* Free-text Merchant Notes */}
                <div className="form-group">
                  <label className="field-label">Merchant Note (Optional)</label>
                  <input
                    type="text"
                    placeholder="e.g. GPay ref #9123847, Paid in shop by brother"
                    value={paymentNotes}
                    onChange={(e) => setPaymentNotes(e.target.value)}
                    className="input-field"
                  />
                </div>
              </div>

              <div className="modal-footer">
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => setShowRecordPaymentModal(false)}
                  disabled={preparingPayment}
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  className="btn btn-primary"
                  disabled={preparingPayment || !paymentAmountRupees || parseFloat(paymentAmountRupees) <= 0}
                >
                  {preparingPayment ? "Preparing Quote..." : "Review Settlement"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 10. MODALS: REVIEW CUSTOMER PAYMENT QUOTE (CONFIRMATION BOUNDARY) */}
      {/* ======================================================================================== */}
      {preparedCustomerPaymentQuote && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "480px" }}>
            <div className="modal-header">
              <div>
                <h3 className="modal-title">Confirm Khata Settlement</h3>
                <div className="header-subtitle">Authoritative Merchant Confirmation Boundary</div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setPreparedCustomerPaymentQuote(null)}
                disabled={confirmingPayment}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="quote-metadata-banner">
                <div>
                  <span className="meta-label">Customer:</span>
                  <span className="meta-val">{preparedCustomerPaymentQuote.customerName}</span>
                </div>
                {preparedCustomerPaymentQuote.customerPhone && (
                  <div>
                    <span className="meta-label">Phone:</span>
                    <span className="meta-val">{preparedCustomerPaymentQuote.customerPhone}</span>
                  </div>
                )}
                <div>
                  <span className="meta-label">Token:</span>
                  <span className="meta-token font-mono">{preparedCustomerPaymentQuote.preparationToken.slice(0, 16)}...</span>
                </div>
              </div>

              <div className="quote-totals-grid" style={{ gridTemplateColumns: "1fr 1fr", margin: "1rem 0" }}>
                <div className="quote-total-box">
                  <span className="box-title">Balance Before</span>
                  <span className="box-amount" style={{ color: "var(--accent-amber)" }}>
                    {formatCurrencyInr(preparedCustomerPaymentQuote.balanceBeforeCents)}
                  </span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Settlement Amount</span>
                  <span className="box-amount" style={{ color: "var(--accent-emerald)" }}>
                    {formatCurrencyInr(preparedCustomerPaymentQuote.amountCents)}
                  </span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Balance After (Remaining)</span>
                  <span className="box-amount" style={{ color: preparedCustomerPaymentQuote.balanceAfterCents === 0 ? "var(--accent-emerald)" : "var(--accent-amber)" }}>
                    {formatCurrencyInr(preparedCustomerPaymentQuote.balanceAfterCents)}
                  </span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Payment Method</span>
                  <span className="box-amount">
                    {preparedCustomerPaymentQuote.paymentMethod}
                  </span>
                </div>
              </div>

              {preparedCustomerPaymentQuote.notes && (
                <div style={{ padding: "0.6rem 0.8rem", background: "#F8FAFC", borderRadius: "0.5rem", border: "1px solid var(--border-subtle)", marginBottom: "1rem", fontSize: "0.82rem" }}>
                  <span style={{ color: "var(--text-muted)" }}>Merchant Note: </span>
                  <span>{preparedCustomerPaymentQuote.notes}</span>
                </div>
              )}

              <div className="alert-box-info">
                <strong>Atomic Conditional Decrement:</strong> Confirming this payment will atomically decrement the customer's credit balance in SQLite and append an immutable entry to the customer ledger.
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => {
                  setPreparedCustomerPaymentQuote(null);
                  setShowRecordPaymentModal(true);
                }}
                disabled={confirmingPayment}
              >
                Back to Edit
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleConfirmPayment}
                disabled={confirmingPayment}
              >
                {confirmingPayment ? "Committing..." : "Confirm & Commit Payment"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 11. MODALS: COMPLETED PAYMENT RECEIPT */}
      {/* ======================================================================================== */}
      {completedCustomerPaymentReceipt && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "440px" }}>
            <div className="modal-header">
              <div className="receipt-header">
                <div className="receipt-check-icon">&#10003;</div>
                <div>
                  <h3 className="modal-title">Payment Settled</h3>
                  <div className="header-subtitle">Voucher #{completedCustomerPaymentReceipt.paymentId}</div>
                </div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setCompletedCustomerPaymentReceipt(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="receipt-paper">
                <div style={{ textAlign: "center", marginBottom: "0.75rem" }}>
                  <strong style={{ fontSize: "1rem" }}>MERCHANT OS STORE</strong>
                  <div style={{ fontSize: "0.7rem", color: "#64748b" }}>Local Sovereign Retail Outlet</div>
                  <div style={{ fontSize: "0.75rem", fontWeight: 600, color: "#0f172a", marginTop: "0.2rem" }}>KHATA PAYMENT RECEIPT</div>
                </div>

                <div className="divider-dashed" />

                <div className="receipt-row">
                  <span>Payment ID:</span>
                  <strong className="font-mono">{completedCustomerPaymentReceipt.paymentId}</strong>
                </div>
                <div className="receipt-row">
                  <span>Date & Time:</span>
                  <span>{new Date(completedCustomerPaymentReceipt.paymentDate).toLocaleDateString()} {new Date(completedCustomerPaymentReceipt.paymentDate).toLocaleTimeString()}</span>
                </div>
                <div className="receipt-row">
                  <span>Customer:</span>
                  <span>{completedCustomerPaymentReceipt.customerName} {completedCustomerPaymentReceipt.customerPhone || ""}</span>
                </div>
                <div className="receipt-row">
                  <span>Method:</span>
                  <strong>{completedCustomerPaymentReceipt.paymentMethod}</strong>
                </div>
                {completedCustomerPaymentReceipt.notes && (
                  <div className="receipt-row">
                    <span>Note:</span>
                    <span>{completedCustomerPaymentReceipt.notes}</span>
                  </div>
                )}

                <div className="divider-dashed" />

                <div className="receipt-row">
                  <span>Previous Balance Due:</span>
                  <span>{formatCurrencyInr(completedCustomerPaymentReceipt.balanceBeforeCents)}</span>
                </div>
                <div className="receipt-row receipt-total-row">
                  <span>AMOUNT RECEIVED:</span>
                  <span style={{ color: "var(--accent-emerald)" }}>{formatCurrencyInr(completedCustomerPaymentReceipt.amountCents)}</span>
                </div>
                <div className="receipt-row" style={{ fontWeight: 600 }}>
                  <span>Remaining Due:</span>
                  <span style={{ color: completedCustomerPaymentReceipt.balanceAfterCents === 0 ? "#10b981" : "#d97706" }}>
                    {formatCurrencyInr(completedCustomerPaymentReceipt.balanceAfterCents)}
                  </span>
                </div>

                <div className="divider-dashed" />
                <div style={{ textAlign: "center", fontSize: "0.7rem", color: "#64748b" }}>
                  Payment Received with Thanks!
                </div>
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => window.print()}
              >
                Print Receipt
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => setCompletedCustomerPaymentReceipt(null)}
              >
                Done
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE B / FEATURE 1: MODALS - RECORD SUPPLIER PAYMENT                                 */}
      {/* ======================================================================================== */}
      {showRecordSupplierPaymentModal && selectedSupplier && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "460px" }}>
            <div className="modal-header">
              <div>
                <h3 className="modal-title">Record Supplier Payment</h3>
                <div className="header-subtitle">{selectedSupplier.name} {selectedSupplier.phone ? `(${selectedSupplier.phone})` : ""}</div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setShowRecordSupplierPaymentModal(false)}
              >
                &times;
              </button>
            </div>

            <form onSubmit={handlePrepareSupplierPayment}>
              <div className="modal-body">
                {/* Current Outstanding Due Notice Box */}
                <div className="alert-box-info" style={{ background: "#EEF2FF", borderLeft: "3px solid #4F46E5", color: "#3730A3", marginBottom: "1rem" }}>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <span>Current Outstanding Payable:</span>
                    <strong style={{ fontSize: "1.05rem", color: "#4338CA" }}>
                      ₹{(selectedSupplier.currentOutstandingCents / 100).toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}
                    </strong>
                  </div>
                </div>

                {/* Payment Type: Full or Partial */}
                <div className="form-group" style={{ marginBottom: "1rem" }}>
                  <label className="field-label">Payment Type</label>
                  <div style={{ display: "flex", gap: "0.5rem" }}>
                    <button
                      type="button"
                      className={`btn ${supplierPaymentType === "FULL" ? "btn-primary" : "btn-secondary"}`}
                      style={{ flex: 1 }}
                      onClick={() => {
                        setSupplierPaymentType("FULL");
                        setSupplierPaymentAmountRupees((selectedSupplier.currentOutstandingCents / 100).toFixed(2));
                      }}
                    >
                      Full Payment
                    </button>
                    <button
                      type="button"
                      className={`btn ${supplierPaymentType === "PARTIAL" ? "btn-primary" : "btn-secondary"}`}
                      style={{ flex: 1 }}
                      onClick={() => {
                        setSupplierPaymentType("PARTIAL");
                        setSupplierPaymentAmountRupees("");
                      }}
                    >
                      Partial Payment
                    </button>
                  </div>
                </div>

                {/* Amount Input */}
                <div className="form-group">
                  <label className="field-label">
                    Payment Amount (₹) <span className="label-required">* Mandatory</span>
                  </label>
                  <input
                    type="number"
                    step="0.01"
                    min="0.01"
                    max={(selectedSupplier.currentOutstandingCents / 100).toFixed(2)}
                    required
                    placeholder="0.00"
                    value={supplierPaymentAmountRupees}
                    onChange={(e) => setSupplierPaymentAmountRupees(e.target.value)}
                    className="input-field"
                    style={{ fontSize: "1.2rem", fontWeight: 700 }}
                    autoFocus
                  />
                </div>

                {/* Preset Amount Buttons (for Partial) */}
                {supplierPaymentType === "PARTIAL" && (
                  <div style={{ display: "flex", gap: "0.4rem", flexWrap: "wrap", marginBottom: "1rem" }}>
                    {[1000, 5000, 10000, 25000].map((preset) => {
                      const presetCents = preset * 100;
                      if (presetCents >= selectedSupplier.currentOutstandingCents) return null;
                      return (
                        <button
                          key={preset}
                          type="button"
                          className="btn btn-secondary"
                          style={{ fontSize: "0.75rem", padding: "0.25rem 0.6rem" }}
                          onClick={() => setSupplierPaymentAmountRupees(preset.toFixed(2))}
                        >
                          ₹{preset.toLocaleString("en-IN")}
                        </button>
                      );
                    })}
                  </div>
                )}

                {/* Payment Method */}
                <div className="form-group">
                  <label className="field-label">Payment Method *</label>
                  <select
                    value={supplierPaymentMethod}
                    onChange={(e) => setSupplierPaymentMethod(e.target.value as PaymentMethod)}
                    className="select-field"
                  >
                    <option value="CASH">CASH (Physical Currency)</option>
                    <option value="UPI">UPI (Google Pay, PhonePe, Paytm)</option>
                    <option value="BANK_TRANSFER">BANK TRANSFER (IMPS / NEFT)</option>
                    <option value="CARD">CARD (Debit / Credit POS)</option>
                    <option value="OTHER">OTHER (Cheque / Trade Credit)</option>
                  </select>
                </div>

                {/* Free-text Merchant Notes */}
                <div className="form-group">
                  <label className="field-label">Merchant Note (Optional)</label>
                  <input
                    type="text"
                    placeholder="e.g. Bank Ref #9123847, Part payment for Batch #04"
                    value={supplierPaymentNotes}
                    onChange={(e) => setSupplierPaymentNotes(e.target.value)}
                    className="input-field"
                  />
                </div>
              </div>

              <div className="modal-footer">
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => setShowRecordSupplierPaymentModal(false)}
                  disabled={preparingSupplierPayment}
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  className="btn btn-primary"
                  disabled={preparingSupplierPayment || !supplierPaymentAmountRupees || parseFloat(supplierPaymentAmountRupees) <= 0}
                >
                  {preparingSupplierPayment ? "Preparing Quote..." : "Review Payment"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE B / FEATURE 1: MODALS - REVIEW SUPPLIER PAYMENT QUOTE                            */}
      {/* ======================================================================================== */}
      {preparedSupplierPaymentQuote && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "480px" }}>
            <div className="modal-header">
              <div>
                <h3 className="modal-title">Review Supplier Payment</h3>
                <div className="header-subtitle">Quote Verification &amp; Confirmation Boundary</div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setPreparedSupplierPaymentQuote(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="alert-box-info" style={{ background: "#F0F9FF", borderLeft: "3px solid #0284C7", color: "#075985", marginBottom: "1.25rem" }}>
                <p style={{ margin: 0, fontSize: "0.82rem", lineHeight: 1.5 }}>
                  Review quote details before final confirmation. No database changes have been applied.
                </p>
              </div>

              <div className="quote-summary-card">
                <div className="quote-row">
                  <span className="quote-label">Supplier Entity</span>
                  <span className="quote-val" style={{ fontWeight: 700 }}>
                    {preparedSupplierPaymentQuote.supplierName}
                  </span>
                </div>
                {preparedSupplierPaymentQuote.supplierPhone && (
                  <div className="quote-row">
                    <span className="quote-label">Contact</span>
                    <span className="quote-val">{preparedSupplierPaymentQuote.supplierPhone}</span>
                  </div>
                )}
                <div className="quote-row">
                  <span className="quote-label">Payment Method</span>
                  <span className="quote-val badge badge-info">{preparedSupplierPaymentQuote.paymentMethod}</span>
                </div>
                {preparedSupplierPaymentQuote.notes && (
                  <div className="quote-row">
                    <span className="quote-label">Note</span>
                    <span className="quote-val">{preparedSupplierPaymentQuote.notes}</span>
                  </div>
                )}

                <div className="divider-dashed" style={{ margin: "0.75rem 0" }} />

                <div className="quote-row">
                  <span className="quote-label">Current Outstanding Payable:</span>
                  <span className="quote-val">{formatCurrencyInr(preparedSupplierPaymentQuote.balanceBeforeCents)}</span>
                </div>
                <div className="quote-row" style={{ fontSize: "1.05rem", fontWeight: 700 }}>
                  <span className="quote-label" style={{ color: "var(--text-primary)" }}>Payment Amount:</span>
                  <span className="quote-val" style={{ color: "var(--accent-emerald)" }}>
                    -{formatCurrencyInr(preparedSupplierPaymentQuote.amountCents)}
                  </span>
                </div>
                <div className="quote-row" style={{ fontSize: "1.05rem", fontWeight: 700 }}>
                  <span className="quote-label" style={{ color: "var(--text-primary)" }}>New Outstanding Balance:</span>
                  <span className="quote-val" style={{ color: preparedSupplierPaymentQuote.balanceAfterCents === 0 ? "var(--accent-emerald)" : "#f87171" }}>
                    {formatCurrencyInr(preparedSupplierPaymentQuote.balanceAfterCents)}
                  </span>
                </div>
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setPreparedSupplierPaymentQuote(null)}
                disabled={confirmingSupplierPayment}
              >
                Cancel &amp; Dismiss
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleConfirmSupplierPayment}
                disabled={confirmingSupplierPayment}
              >
                {confirmingSupplierPayment ? "Settling..." : "Confirm & Record Payment"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE B / FEATURE 1: MODALS - COMPLETED SUPPLIER PAYMENT RECEIPT                       */}
      {/* ======================================================================================== */}
      {completedSupplierPaymentReceipt && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "440px" }}>
            <div className="modal-header">
              <div className="receipt-header">
                <div className="receipt-check-icon">&#10003;</div>
                <div>
                  <h3 className="modal-title">Supplier Payment Settled</h3>
                  <div className="header-subtitle">Voucher #{completedSupplierPaymentReceipt.paymentId}</div>
                </div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setCompletedSupplierPaymentReceipt(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="receipt-paper">
                <div className="receipt-title">PAYMENT VOUCHER</div>
                <div className="receipt-sub">Authoritative Supplier Disbursement</div>
                <div className="divider-dashed" />

                <div className="receipt-row">
                  <span>Supplier:</span>
                  <span style={{ fontWeight: 700 }}>{completedSupplierPaymentReceipt.supplierName}</span>
                </div>
                {completedSupplierPaymentReceipt.supplierPhone && (
                  <div className="receipt-row">
                    <span>Phone:</span>
                    <span>{completedSupplierPaymentReceipt.supplierPhone}</span>
                  </div>
                )}
                <div className="receipt-row">
                  <span>Method:</span>
                  <span>{completedSupplierPaymentReceipt.paymentMethod}</span>
                </div>
                <div className="receipt-row">
                  <span>Date &amp; Time:</span>
                  <span>{new Date(completedSupplierPaymentReceipt.paymentDate).toLocaleString("en-IN")}</span>
                </div>
                {completedSupplierPaymentReceipt.notes && (
                  <div className="receipt-row">
                    <span>Note:</span>
                    <span>{completedSupplierPaymentReceipt.notes}</span>
                  </div>
                )}

                <div className="divider-dashed" />

                <div className="receipt-row">
                  <span>Previous Payable Due:</span>
                  <span>{formatCurrencyInr(completedSupplierPaymentReceipt.balanceBeforeCents)}</span>
                </div>
                <div className="receipt-row receipt-total-row">
                  <span>AMOUNT DISBURSED:</span>
                  <span style={{ color: "var(--accent-emerald)" }}>{formatCurrencyInr(completedSupplierPaymentReceipt.amountCents)}</span>
                </div>
                <div className="receipt-row" style={{ fontWeight: 600 }}>
                  <span>Remaining Payable:</span>
                  <span style={{ color: completedSupplierPaymentReceipt.balanceAfterCents === 0 ? "#10b981" : "#f87171" }}>
                    {formatCurrencyInr(completedSupplierPaymentReceipt.balanceAfterCents)}
                  </span>
                </div>

                <div className="divider-dashed" />
                <div style={{ textAlign: "center", fontSize: "0.7rem", color: "#64748b" }}>
                  Disbursement Executed • Ledger &amp; Audit Trail Updated
                </div>
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => window.print()}
              >
                Print Voucher
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => setCompletedSupplierPaymentReceipt(null)}
              >
                Done
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE B / FEATURE 2: MODALS - ADD EXPENSE FORM                                         */}
      {/* ======================================================================================== */}
      {showAddExpenseModal && (
        <div className="modal-backdrop expense-overlay">
          <div className="modal-dialog expense-modal-dialog" style={{ maxWidth: "520px" }}>
            <div className="modal-header">
              <div>
                <h3 className="modal-title">Record Operating Expense</h3>
                <div className="modal-subtitle">Record authorized store expenditure with audit trail</div>
              </div>
              <button
                type="button"
                className="btn-modal-close"
                aria-label="Close modal"
                onClick={() => setShowAddExpenseModal(false)}
                disabled={preparingExpense}
              >
                &times;
              </button>
            </div>

            <form onSubmit={handlePrepareExpense} className="expense-modal-form">
              <div className="modal-body">
                {/* Expense Name */}
                <div className="form-group">
                  <label className="field-label">
                    Expense Title / Name <span className="label-required">* Mandatory</span>
                  </label>
                  <input
                    type="text"
                    required
                    placeholder="e.g. Shop Rent, Electricity Bill, Packaging Materials"
                    value={expenseNameInput}
                    onChange={(e) => setExpenseNameInput(e.target.value)}
                    className="input-field"
                    autoFocus
                  />
                </div>

                {/* Amount and Category Grid */}
                <div className="expense-modal-grid">
                  <div className="form-group">
                    <label className="field-label">
                      Amount (₹) <span className="label-required">* Mandatory</span>
                    </label>
                    <input
                      type="text"
                      inputMode="decimal"
                      aria-label="Amount in rupees"
                      required
                      placeholder="0.00"
                      value={expenseAmountRupees}
                      onChange={(e) => setExpenseAmountRupees(e.target.value)}
                      className="input-field"
                      style={{ fontSize: "1.1rem", fontWeight: 700 }}
                    />
                  </div>

                  <div className="form-group">
                    <label className="field-label">
                      Category <span className="label-required">* Mandatory</span>
                    </label>
                    <select
                      value={expenseCategoryInput}
                      onChange={(e) => setExpenseCategoryInput(e.target.value as ExpenseCategory)}
                      className="select-field"
                    >
                      <option value="RENT">Rent</option>
                      <option value="ELECTRICITY">Electricity</option>
                      <option value="WATER">Water</option>
                      <option value="INTERNET">Internet</option>
                      <option value="TRANSPORT">Transport</option>
                      <option value="SALARY">Salary</option>
                      <option value="MAINTENANCE">Maintenance</option>
                      <option value="PACKAGING">Packaging</option>
                      <option value="UTILITIES">Utilities</option>
                      <option value="TEA_SNACKS">Tea &amp; Snacks</option>
                      <option value="MISCELLANEOUS">Miscellaneous</option>
                      <option value="OTHER">Other</option>
                    </select>
                  </div>
                </div>

                {/* Date and Time Grid */}
                <div className="expense-modal-grid">
                  <div className="form-group">
                    <label className="field-label">
                      Date <span className="label-required">* Mandatory</span>
                    </label>
                    <input
                      type="date"
                      required
                      value={expenseDateInput}
                      onChange={(e) => setExpenseDateInput(e.target.value)}
                      className="input-field"
                    />
                  </div>

                  <div className="form-group">
                    <label className="field-label">
                      Time <span className="label-required">* Mandatory</span>
                    </label>
                    <input
                      type="time"
                      required
                      value={expenseTimeInput}
                      onChange={(e) => setExpenseTimeInput(e.target.value)}
                      className="input-field"
                    />
                  </div>
                </div>

                {/* Notes */}
                <div className="form-group">
                  <label className="field-label">Notes / Justification (Optional)</label>
                  <textarea
                    rows={2}
                    placeholder="e.g. Receipt #7821, Paid via Cash, Delivered by vendor"
                    value={expenseNotesInput}
                    onChange={(e) => setExpenseNotesInput(e.target.value)}
                    className="input-field"
                    style={{ resize: "vertical" }}
                  />
                </div>
              </div>

              <div className="modal-footer">
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => setShowAddExpenseModal(false)}
                  disabled={preparingExpense}
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  className="btn btn-primary"
                  style={{ background: "linear-gradient(135deg, #ec4899 0%, #be185d 100%)", borderColor: "#f472b6" }}
                  disabled={preparingExpense || !expenseNameInput.trim() || !expenseAmountRupees.trim()}
                >
                  {preparingExpense ? "Preparing..." : "Review Expense →"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE B / FEATURE 2: MODALS - REVIEW EXPENSE QUOTE BOUNDARY                            */}
      {/* ======================================================================================== */}
      {preparedExpenseQuote && (
        <div className="modal-backdrop expense-overlay">
          <div className="modal-dialog expense-modal-dialog" style={{ maxWidth: "480px" }}>
            <div className="modal-header">
              <div>
                <h3 className="modal-title">Review Business Expense</h3>
                <div className="modal-subtitle">Quote Verification &amp; Confirmation Boundary</div>
              </div>
              <button
                type="button"
                className="btn-modal-close"
                aria-label="Close modal"
                onClick={discardExpense}
                disabled={confirmingExpense}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              {/* Critical Review Boundary Alert */}
              <div className="alert-box-info expense-review-warning">
                <p>
                  ⚠️ <strong>Review Boundary:</strong> This expense has <strong>NOT</strong> been recorded yet. Canceling produces zero changes to the database.
                </p>
              </div>

              <div className="expense-review-summary">
                <div className="expense-review-row">
                  <span className="expense-review-label">Expense Title</span>
                  <span className="expense-review-val" style={{ fontWeight: 700 }}>
                    {preparedExpenseQuote.expenseName}
                  </span>
                </div>
                <div className="expense-review-row">
                  <span className="expense-review-label">Category</span>
                  <span className="expense-review-category-badge">
                    {preparedExpenseQuote.category.replace("_", " ")}
                  </span>
                </div>
                <div className="expense-review-row">
                  <span className="expense-review-label">Date &amp; Time</span>
                  <span className="expense-review-val is-mono">
                    {preparedExpenseQuote.expenseDate} {preparedExpenseQuote.expenseTime}
                  </span>
                </div>
                {preparedExpenseQuote.notes && (
                  <div className="expense-review-row">
                    <span className="expense-review-label">Note</span>
                    <span className="expense-review-val">{preparedExpenseQuote.notes}</span>
                  </div>
                )}

                <div className="divider-dashed" />

                <div className="expense-review-total-row">
                  <span className="expense-review-total-label">Total Expense Amount</span>
                  <span className="expense-review-total-val">
                    {formatCurrencyInr(preparedExpenseQuote.amountCents)}
                  </span>
                </div>
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={discardExpense}
                disabled={confirmingExpense}
              >
                Cancel &amp; Discard
              </button>
              <button
                type="button"
                className="btn btn-primary"
                style={{ background: "linear-gradient(135deg, #ec4899 0%, #be185d 100%)", borderColor: "#f472b6" }}
                onClick={handleConfirmExpense}
                disabled={confirmingExpense}
              >
                {confirmingExpense ? "Recording Expense..." : "Confirm Expense"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE B / FEATURE 2: MODALS - COMPLETED EXPENSE RECEIPT                                */}
      {/* ======================================================================================== */}
      {completedExpenseReceipt && (
        <div className="modal-backdrop expense-overlay">
          <div className="modal-dialog expense-modal-dialog" style={{ maxWidth: "460px" }}>
            <div className="modal-header">
              <div className="receipt-header">
                <div className="receipt-check-icon" style={{ flexShrink: 0 }}>
                  &#10003;
                </div>
                <div style={{ minWidth: 0 }}>
                  <h3 className="modal-title">Expense Recorded</h3>
                  <div className="modal-subtitle" style={{ wordBreak: "break-all" }}>
                    Voucher #{completedExpenseReceipt.expenseId}
                  </div>
                </div>
              </div>
              <button
                type="button"
                className="btn-modal-close"
                aria-label="Close modal"
                onClick={() => setCompletedExpenseReceipt(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="expense-voucher-card">
                <div className="expense-voucher-heading">
                  <div className="expense-voucher-title">EXPENSE VOUCHER</div>
                  <div className="expense-voucher-sub">Authoritative Store Disbursement</div>
                </div>

                <div className="divider-dashed" />

                <div className="expense-review-row">
                  <span className="expense-review-label">Expense Title</span>
                  <span className="expense-review-val" style={{ fontWeight: 700 }}>
                    {completedExpenseReceipt.expenseName}
                  </span>
                </div>
                <div className="expense-review-row">
                  <span className="expense-review-label">Category</span>
                  <span className="expense-review-category-badge">
                    {completedExpenseReceipt.category.replace("_", " ")}
                  </span>
                </div>
                <div className="expense-review-row">
                  <span className="expense-review-label">Date &amp; Time</span>
                  <span className="expense-review-val is-mono">
                    {completedExpenseReceipt.expenseDate} {completedExpenseReceipt.expenseTime}
                  </span>
                </div>
                <div className="expense-review-row">
                  <span className="expense-review-label">Recorded By</span>
                  <span className="expense-review-val">
                    {completedExpenseReceipt.userName || completedExpenseReceipt.userId}
                  </span>
                </div>
                {completedExpenseReceipt.notes && (
                  <div className="expense-review-row">
                    <span className="expense-review-label">Note</span>
                    <span className="expense-review-val">{completedExpenseReceipt.notes}</span>
                  </div>
                )}

                <div className="divider-dashed" />

                <div className="expense-voucher-amount-row">
                  <span className="expense-voucher-amount-label">Amount Disbursed</span>
                  <span className="expense-voucher-amount-val">
                    {formatCurrencyInr(completedExpenseReceipt.amountCents)}
                  </span>
                </div>

                <div className="divider-dashed" />

                <div className="expense-voucher-audit-note">
                  Disbursement Executed • Audit Trail &amp; Financial Ledger Committed
                </div>
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => window.print()}
              >
                Print Voucher
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => setCompletedExpenseReceipt(null)}
              >
                Done
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE B / FEATURE 3: READ-ONLY TRANSACTION DETAIL MODAL                                */}
      {/* ======================================================================================== */}
      {showHistoryDetailModal && selectedHistoryItem && (() => {
        const item = selectedHistoryItem;
        return (
          <div className="modal-backdrop">
            <div className="modal-card" style={{ maxWidth: "680px", maxHeight: "90vh", display: "flex", flexDirection: "column" }}>
              <div className="modal-header">
                <div style={{ display: "flex", alignItems: "center", gap: "0.75rem" }}>
                  <span
                    style={{
                      padding: "0.25rem 0.6rem",
                      borderRadius: "4px",
                      fontSize: "0.75rem",
                      fontWeight: 700,
                      color:
                        item.transactionType === "SALE"
                          ? "#15803D"
                          : item.transactionType === "PURCHASE"
                            ? "#1D4ED8"
                            : item.transactionType === "EXPENSE"
                              ? "#BE185D"
                              : "#B45309",
                      background:
                        item.transactionType === "SALE"
                          ? "#DCFCE7"
                          : item.transactionType === "PURCHASE"
                            ? "#DBEAFE"
                            : item.transactionType === "EXPENSE"
                              ? "#FCE7F3"
                              : "#FEF3C7",
                    }}
                  >
                    {item.transactionType.replace("_", " ")}
                  </span>
                  <div>
                    <h3 className="modal-title" style={{ fontSize: "1.15rem" }}>
                      {item.referenceNumber}
                    </h3>
                    <div className="modal-subtitle">
                      Authoritative Ledger Record • Read-Only
                    </div>
                  </div>
                </div>
                <button
                  type="button"
                  className="modal-close"
                  aria-label="Close modal"
                  onClick={() => setShowHistoryDetailModal(false)}
                >
                  &times;
                </button>
              </div>

              <div className="modal-body">
                {loadingHistoryDetail ? (
                  <div style={{ textAlign: "center", padding: "3rem", color: "var(--text-secondary)" }}>
                    Loading details...
                  </div>
                ) : item.transactionType === "SALE" ? (
                  <div>
                    {/* Sale Header Info */}
                    <div style={{ display: "grid", gridTemplateColumns: "repeat(2, 1fr)", gap: "0.75rem", marginBottom: "1rem", fontSize: "0.85rem" }}>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Sale #: </span>
                        <strong style={{ fontFamily: "monospace" }}>{selectedSaleDetail?.saleNumber || item.referenceNumber}</strong>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Date &amp; Time: </span>
                        <span>
                          {formatHistoryDateTime(
                            resolveHistoryTimestamp(
                              selectedSaleDetail?.createdAt,
                              resolveHistoryTimestamp(item.createdAt, item.transactionDate)
                            )
                          )}
                        </span>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Customer: </span>
                        <strong>{selectedSaleDetail?.customerName || item.counterpartyName || "Walk-in / Cash Customer"}</strong>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Cashier / User: </span>
                        <strong>{selectedSaleDetail?.userName || item.userName}</strong>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Payment Method: </span>
                        <span>{selectedSaleDetail?.paymentMethod || item.paymentMethod || "CASH"}</span>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Status: </span>
                        <strong style={{ color: (selectedSaleDetail?.paymentStatus || item.paymentStatus) === "PAID" ? "#10b981" : "#ef4444" }}>
                          {selectedSaleDetail?.paymentStatus || item.paymentStatus}
                        </strong>
                      </div>
                    </div>

                    {/* Items Table */}
                    <div style={{ border: "1px solid var(--border-subtle)", borderRadius: "6px", overflowX: "auto", marginBottom: "1rem" }}>
                      <table className="data-table" style={{ margin: 0 }}>
                        <thead>
                          <tr>
                            <th>Item</th>
                            <th style={{ textAlign: "right" }}>Qty</th>
                            <th style={{ textAlign: "right" }}>Historical Price</th>
                            <th style={{ textAlign: "right" }}>Total</th>
                          </tr>
                        </thead>
                        <tbody>
                          {selectedSaleDetail?.items && selectedSaleDetail.items.length > 0 ? (
                            selectedSaleDetail.items.map((it) => (
                              <tr key={it.id}>
                                <td>
                                  <div style={{ fontWeight: 600 }}>{it.productName}</div>
                                  {shouldAppendUnitToStock(it.unit) && (
                                    <div style={{ fontSize: "0.7rem", color: "var(--text-tertiary)" }}>Unit: {it.unit}</div>
                                  )}
                                </td>
                                <td style={{ textAlign: "right" }}>{formatStockWithUnit(it.quantity, it.unit)}</td>
                                <td style={{ textAlign: "right" }}>{formatCurrencyInr(it.unitPriceCents)}</td>
                                <td style={{ textAlign: "right", fontWeight: 600 }}>{formatCurrencyInr(it.totalCents)}</td>
                              </tr>
                            ))
                          ) : (
                            <tr>
                              <td colSpan={4} style={{ textAlign: "center", color: "var(--text-secondary)", padding: "1rem" }}>
                                No line item breakdown available
                              </td>
                            </tr>
                          )}
                        </tbody>
                      </table>
                    </div>

                    {/* Financial Breakdown */}
                    <div className="receipt-voucher-card">
                      <div className="receipt-row">
                        <span>Total Amount:</span>
                        <strong style={{ fontSize: "1rem" }}>{formatCurrencyInr(selectedSaleDetail?.totalAmountCents ?? item.totalAmountCents)}</strong>
                      </div>
                      <div className="receipt-row">
                        <span>Amount Paid:</span>
                        <span style={{ color: "#10b981" }}>{formatCurrencyInr(selectedSaleDetail?.paidAmountCents ?? item.paidAmountCents ?? 0)}</span>
                      </div>
                      {(((selectedSaleDetail?.creditAmountCents ?? item.creditAmountCents ?? 0)) > 0) && (
                        <div className="receipt-row">
                          <span style={{ color: "#f87171" }}>Customer Credit / Due:</span>
                          <strong style={{ color: "#ef4444" }}>{formatCurrencyInr(selectedSaleDetail?.creditAmountCents ?? item.creditAmountCents ?? 0)}</strong>
                        </div>
                      )}
                    </div>
                  </div>
                ) : item.transactionType === "PURCHASE" ? (
                  <div>
                    {/* Purchase Header Info */}
                    <div style={{ display: "grid", gridTemplateColumns: "repeat(2, 1fr)", gap: "0.75rem", marginBottom: "1rem", fontSize: "0.85rem" }}>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Purchase #: </span>
                        <strong style={{ fontFamily: "monospace" }}>{selectedPurchaseDetail?.purchaseNumber || item.referenceNumber}</strong>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Date &amp; Time: </span>
                        <span>
                          {formatHistoryDateTime(
                            resolveHistoryTimestamp(
                              selectedPurchaseDetail?.createdAt,
                              resolveHistoryTimestamp(item.createdAt, item.transactionDate)
                            )
                          )}
                        </span>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Supplier: </span>
                        <strong>{selectedPurchaseDetail?.supplierName || item.counterpartyName || "Direct / Cash Purchase"}</strong>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Recorded By: </span>
                        <strong>{selectedPurchaseDetail?.userName || item.userName}</strong>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Payment Method: </span>
                        <span>{selectedPurchaseDetail?.paymentMethod || item.paymentMethod || "CASH"}</span>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Status: </span>
                        <strong style={{ color: item.paymentStatus === "PAID" ? "#10b981" : "#ef4444" }}>
                          {item.paymentStatus}
                        </strong>
                      </div>
                    </div>

                    {/* Items Table */}
                    <div style={{ border: "1px solid var(--border-subtle)", borderRadius: "6px", overflowX: "auto", marginBottom: "1rem" }}>
                      <table className="data-table" style={{ margin: 0 }}>
                        <thead>
                          <tr>
                            <th>Item</th>
                            <th style={{ textAlign: "right" }}>Qty</th>
                            <th style={{ textAlign: "right" }}>Historical Cost</th>
                            <th style={{ textAlign: "right" }}>Total</th>
                          </tr>
                        </thead>
                        <tbody>
                          {selectedPurchaseDetail?.items && selectedPurchaseDetail.items.length > 0 ? (
                            selectedPurchaseDetail.items.map((it) => (
                              <tr key={it.id}>
                                <td>
                                  <div style={{ fontWeight: 600 }}>{it.productName}</div>
                                  {shouldAppendUnitToStock(it.unit) && (
                                    <div style={{ fontSize: "0.7rem", color: "var(--text-tertiary)" }}>Unit: {it.unit}</div>
                                  )}
                                </td>
                                <td style={{ textAlign: "right" }}>{formatStockWithUnit(it.quantity, it.unit)}</td>
                                <td style={{ textAlign: "right" }}>{formatCurrencyInr(it.unitCostCents)}</td>
                                <td style={{ textAlign: "right", fontWeight: 600 }}>{formatCurrencyInr(it.totalCents)}</td>
                              </tr>
                            ))
                          ) : (
                            <tr>
                              <td colSpan={4} style={{ textAlign: "center", color: "var(--text-secondary)", padding: "1rem" }}>
                                No line item breakdown available
                              </td>
                            </tr>
                          )}
                        </tbody>
                      </table>
                    </div>

                    {/* Financial Breakdown */}
                    <div className="receipt-voucher-card">
                      <div className="receipt-row">
                        <span>Total Invoice:</span>
                        <strong style={{ fontSize: "1rem" }}>{formatCurrencyInr(selectedPurchaseDetail?.totalAmountCents ?? item.totalAmountCents)}</strong>
                      </div>
                      <div className="receipt-row">
                        <span>Amount Paid:</span>
                        <span style={{ color: "#15803D" }}>{formatCurrencyInr(selectedPurchaseDetail?.paidAmountCents ?? item.paidAmountCents ?? 0)}</span>
                      </div>
                      {(((selectedPurchaseDetail?.creditAmountCents ?? item.creditAmountCents ?? 0)) > 0) && (
                        <div className="receipt-row">
                          <span style={{ color: "#B91C1C" }}>Supplier Balance / Due:</span>
                          <strong style={{ color: "#DC2626" }}>{formatCurrencyInr(selectedPurchaseDetail?.creditAmountCents ?? item.creditAmountCents ?? 0)}</strong>
                        </div>
                      )}
                    </div>
                  </div>
                ) : item.transactionType === "EXPENSE" ? (
                  <div className="receipt-voucher-card" style={{ borderColor: "#FBCFE8" }}>
                    <div className="receipt-title" style={{ color: "#BE185D", fontWeight: 700 }}>EXPENSE VOUCHER</div>
                    <div className="receipt-sub">Authoritative Store Operating Overhead</div>
                    <div className="divider-dashed" />

                    <div className="receipt-row">
                      <span>Expense Title:</span>
                      <strong style={{ color: "var(--text-primary)" }}>{item.entityName}</strong>
                    </div>
                    <div className="receipt-row">
                      <span>Reference / ID:</span>
                      <span style={{ fontFamily: "monospace" }}>#{item.id}</span>
                    </div>
                    <div className="receipt-row">
                      <span>Date &amp; Time:</span>
                      <span>{formatHistoryDateTime(resolveHistoryTimestamp(item.createdAt, item.transactionDate))}</span>
                    </div>
                    <div className="receipt-row">
                      <span>Recorded By:</span>
                      <span>{item.userName}</span>
                    </div>

                    <div className="divider-dashed" />

                    <div className="receipt-row receipt-total-row">
                      <span>AMOUNT DISBURSED:</span>
                      <span style={{ color: "#ec4899", fontSize: "1.2rem" }}>{formatCurrencyInr(item.totalAmountCents)}</span>
                    </div>
                  </div>
                ) : (
                  /* CUSTOMER_RETURN or SUPPLIER_RETURN */
                  <div>
                    <div style={{ display: "grid", gridTemplateColumns: "repeat(2, 1fr)", gap: "0.75rem", marginBottom: "1rem", fontSize: "0.85rem" }}>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Return #: </span>
                        <strong style={{ fontFamily: "monospace" }}>{selectedHistoryReturnDetail?.returnNumber || item.referenceNumber}</strong>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Date &amp; Time: </span>
                        <span>
                          {formatHistoryDateTime(
                            resolveHistoryTimestamp(
                              selectedHistoryReturnDetail?.createdAt,
                              resolveHistoryTimestamp(item.createdAt, item.transactionDate)
                            )
                          )}
                        </span>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Counterparty: </span>
                        <strong>
                          {selectedHistoryReturnDetail?.customerName ||
                            selectedHistoryReturnDetail?.supplierName ||
                            item.counterpartyName ||
                            "—"}
                        </strong>
                      </div>
                      <div>
                        <span style={{ color: "var(--text-tertiary)" }}>Authorized By: </span>
                        <strong>{selectedHistoryReturnDetail?.adminUserName || item.userName}</strong>
                      </div>
                      <div style={{ gridColumn: "span 2" }}>
                        <span style={{ color: "var(--text-tertiary)" }}>Reason: </span>
                        <em>{selectedHistoryReturnDetail?.reason || "Stock Reversal / Return"}</em>
                      </div>
                    </div>

                    {/* Return Items Table */}
                    <div style={{ border: "1px solid var(--border-subtle)", borderRadius: "6px", overflowX: "auto", marginBottom: "1rem" }}>
                      <table className="data-table" style={{ margin: 0 }}>
                        <thead>
                          <tr>
                            <th>Item</th>
                            <th style={{ textAlign: "right" }}>Qty</th>
                            <th style={{ textAlign: "right" }}>Price / Unit</th>
                            <th style={{ textAlign: "right" }}>Total</th>
                          </tr>
                        </thead>
                        <tbody>
                          {selectedHistoryReturnDetail?.items && selectedHistoryReturnDetail.items.length > 0 ? (
                            selectedHistoryReturnDetail.items.map((it, idx) => (
                              <tr key={idx}>
                                <td>
                                  <div style={{ fontWeight: 600 }}>{it.productName}</div>
                                  {shouldAppendUnitToStock(it.unit) && (
                                    <div style={{ fontSize: "0.7rem", color: "var(--text-tertiary)" }}>Unit: {it.unit}</div>
                                  )}
                                </td>
                                <td style={{ textAlign: "right" }}>{formatStockWithUnit(it.quantity, it.unit)}</td>
                                <td style={{ textAlign: "right" }}>{formatCurrencyInr(it.unitPriceCents)}</td>
                                <td style={{ textAlign: "right", fontWeight: 600 }}>{formatCurrencyInr(it.totalCents)}</td>
                              </tr>
                            ))
                          ) : (
                            <tr>
                              <td colSpan={4} style={{ textAlign: "center", color: "var(--text-secondary)", padding: "1rem" }}>
                                No item details available
                              </td>
                            </tr>
                          )}
                        </tbody>
                      </table>
                    </div>

                    <div className="receipt-voucher-card">
                      <div className="receipt-row receipt-total-row">
                        <span>TOTAL RETURN AMOUNT:</span>
                        <strong style={{ color: "#D97706", fontSize: "1.1rem" }}>
                          {formatCurrencyInr(selectedHistoryReturnDetail?.totalAmountCents ?? item.totalAmountCents)}
                        </strong>
                      </div>
                    </div>
                  </div>
                )}
              </div>

              <div className="modal-footer" style={{ justifyContent: "space-between" }}>
                <div style={{ fontSize: "0.72rem", color: "var(--text-tertiary)" }}>
                  Read-Only Audit Record • No modifications permitted
                </div>
                <div style={{ display: "flex", gap: "0.6rem" }}>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={() => window.print()}
                  >
                    Print
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={() => setShowHistoryDetailModal(false)}
                  >
                    Close
                  </button>
                </div>
              </div>
            </div>
          </div>
        );
      })()}

      {/* ======================================================================================== */}
      {/* 9. MODALS: CREATE / EDIT CUSTOMER ORDER */}
      {/* ======================================================================================== */}
      {showOrderModal && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "640px" }}>
            <div className="modal-header">
              <h3 className="modal-title">
                {editingOrderId ? "Edit Draft Customer Order" : "Create New Customer Order"}
              </h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => setShowOrderModal(false)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              {/* Customer Selector */}
              <div className="form-group" style={{ marginBottom: "1rem" }}>
                <label className="field-label">Customer (Optional)</label>
                <select
                  value={orderFormCustomerId}
                  onChange={(e) => setOrderFormCustomerId(e.target.value)}
                  className="select-field"
                  disabled={loadingOrdersFormData}
                >
                  <option value="">Walk-in / Unregistered Customer</option>
                  {ordersFormData?.customers.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name} {c.phone ? `(${c.phone})` : ""} {c.currentBalanceCents > 0 ? `— Due: ${formatCurrencyInr(c.currentBalanceCents)}` : ""}
                    </option>
                  ))}
                </select>
                <span style={{ fontSize: "0.72rem", color: "var(--text-muted)", marginTop: "0.2rem", display: "block" }}>
                  Orders can be created for walk-in shoppers or registered Khata customers.
                </span>
              </div>

              {/* Add Product Selector */}
              <div className="form-group" style={{ marginBottom: "1rem" }}>
                <label className="field-label">Add Product to Order</label>
                <select
                  onChange={(e) => {
                    if (e.target.value) {
                      addOrderFormItem(e.target.value);
                      e.target.value = "";
                    }
                  }}
                  className="select-field"
                  defaultValue=""
                  disabled={loadingOrdersFormData}
                >
                  <option value="" disabled>-- Select a product to add --</option>
                  {ordersFormData?.products.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}{formatProductOptionSuffix(p.unit)} — {formatCurrencyInr(p.sellingPriceCents)} | Stock: {formatStockWithUnit(p.currentQuantity, p.unit)}
                    </option>
                  ))}
                </select>
              </div>

              {/* Order Items Table */}
              <div className="items-table-container" style={{ maxHeight: "240px", overflowY: "auto", marginBottom: "1rem" }}>
                <table className="items-table">
                  <thead>
                    <tr>
                      <th style={{ width: "40%" }}>Product</th>
                      <th style={{ width: "25%" }}>Quantity</th>
                      <th style={{ width: "25%" }}>Notes</th>
                      <th style={{ width: "10%", textAlign: "center" }}></th>
                    </tr>
                  </thead>
                  <tbody>
                    {orderFormItems.length === 0 ? (
                      <tr>
                        <td colSpan={4} style={{ textAlign: "center", color: "var(--text-muted)", padding: "1.5rem" }}>
                          No products added yet. Select a product above to add to this order.
                        </td>
                      </tr>
                    ) : (
                      orderFormItems.map((item) => {
                        const prod = ordersFormData?.products.find((p) => p.id === item.productId);
                        const unitName = prod?.unit || "units";
                        return (
                          <tr key={item.id}>
                            <td>
                              <div className="item-name-cell">
                                <span className="item-name">{prod?.name || item.productId}</span>
                                {prod && <span className="type-badge">{prod.productType}</span>}
                              </div>
                            </td>
                            <td>
                              <div className="qty-input-group">
                                <input
                                  type="number"
                                  step={prod?.productType === "LOOSE" ? "0.001" : "1"}
                                  min="0.001"
                                  value={item.quantityDisplay}
                                  onChange={(e) => {
                                    const val = e.target.value;
                                    const parsed = parseFloat(val);
                                    const milli = isNaN(parsed) || parsed <= 0 ? 0 : Math.round(parsed * 1000);
                                    setOrderFormItems((prev) =>
                                      prev.map((x) => (x.id === item.id ? { ...x, quantityDisplay: val, quantityMillie: milli } : x))
                                    );
                                  }}
                                  className="qty-input"
                                />
                                <span className="qty-unit">{unitName}</span>
                              </div>
                            </td>
                            <td>
                              <input
                                type="text"
                                placeholder="Special instruction..."
                                value={item.notes}
                                onChange={(e) => {
                                  const val = e.target.value;
                                  setOrderFormItems((prev) =>
                                    prev.map((x) => (x.id === item.id ? { ...x, notes: val } : x))
                                  );
                                }}
                                className="input-field"
                                style={{ padding: "0.3rem 0.5rem", fontSize: "0.8rem" }}
                              />
                            </td>
                            <td className="draft-row-remove-cell" style={{ textAlign: "center" }}>
                              <button
                                type="button"
                                className="delete-row-btn"
                                onClick={() => removeOrderFormItem(item.id)}
                              >
                                &times;
                              </button>
                            </td>
                          </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
              </div>

              {/* Order Notes */}
              <div className="form-group">
                <label className="field-label">Order Notes (Optional)</label>
                <textarea
                  rows={2}
                  placeholder="e.g., Hold for pickup at 5 PM, deliver to door..."
                  value={orderFormNotes}
                  onChange={(e) => setOrderFormNotes(e.target.value)}
                  className="input-field"
                />
              </div>

              <div className="alert-box-info" style={{ marginTop: "0.75rem" }}>
                <strong>Non-Mutating Draft Guarantee:</strong> Creating or editing an order does NOT mutate stock inventory, record a sale, or affect customer khata balance until converted.
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setShowOrderModal(false)}
                disabled={savingOrder}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleSaveOrder}
                disabled={savingOrder || orderFormItems.length === 0}
              >
                {savingOrder ? "Saving..." : editingOrderId ? "Update Order" : "Create Draft Order"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 9. MODALS: CONVERT ORDER SETTLEMENT SELECTION */}
      {/* ======================================================================================== */}
      {showConvertOrderModal && convertOrderTarget && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "500px" }}>
            <div className="modal-header">
              <h3 className="modal-title">Convert Order to Sale</h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => setShowConvertOrderModal(false)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="quote-metadata-banner" style={{ marginBottom: "1rem" }}>
                <div>
                  <span className="meta-label">Order:</span>
                  <span className="meta-val font-mono">{convertOrderTarget.orderNumber}</span>
                </div>
                <div>
                  <span className="meta-label">Customer:</span>
                  <span className="meta-val">{convertOrderTarget.customerName || "Walk-in Customer"}</span>
                </div>
              </div>

              {/* Settlement Mode Selection */}
              <div className="form-group" style={{ marginBottom: "1rem" }}>
                <label className="field-label">Settlement Mode</label>
                <div className="mode-toggle-group">
                  <div
                    className={`mode-card ${convertSettlementMode === "PAID" ? "active-mode" : ""}`}
                    onClick={() => setConvertSettlementMode("PAID")}
                  >
                    <div className="mode-card-title">PAID (Full Settlement)</div>
                    <div className="mode-card-desc">Customer pays immediately via Cash/UPI/Card</div>
                  </div>
                  <div
                    className={`mode-card ${convertSettlementMode === "CREDIT" ? "active-mode" : ""} ${!convertOrderTarget.customerId ? "disabled-mode" : ""
                      }`}
                    onClick={() => {
                      if (convertOrderTarget.customerId) {
                        setConvertSettlementMode("CREDIT");
                      }
                    }}
                    style={{
                      opacity: convertOrderTarget.customerId ? 1 : 0.4,
                      cursor: convertOrderTarget.customerId ? "pointer" : "not-allowed",
                    }}
                  >
                    <div className="mode-card-title">CREDIT (Khata Due)</div>
                    <div className="mode-card-desc">
                      {convertOrderTarget.customerId ? "Charge full amount to customer khata ledger" : "Requires registered customer"}
                    </div>
                  </div>
                </div>
              </div>

              {convertSettlementMode === "PAID" && (
                <div className="form-group" style={{ marginBottom: "1rem" }}>
                  <label className="field-label">Payment Method</label>
                  <select
                    value={convertPaymentMethod}
                    onChange={(e) => setConvertPaymentMethod(e.target.value as PaymentMethod)}
                    className="select-field"
                  >
                    <option value="CASH">CASH (Physical Currency)</option>
                    <option value="UPI">UPI (QR / Digital Payment)</option>
                    <option value="CARD">CARD (Debit / Credit Terminal)</option>
                    <option value="BANK_TRANSFER">BANK TRANSFER (Direct Ledger / IMPS)</option>
                  </select>
                </div>
              )}

              <div className="alert-box-info">
                <strong>Price Authority:</strong> Conversion locks in current catalog pricing from the database and verifies stock availability across all line items.
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setShowConvertOrderModal(false)}
                disabled={preparingConversion}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handlePrepareConversion}
                disabled={preparingConversion}
              >
                {preparingConversion ? "Preparing Quote..." : "Review Quote & Convert \u2192"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 9. MODALS: REVIEW & CONFIRM ORDER CONVERSION QUOTE */}
      {/* ======================================================================================== */}
      {preparedOrderConversionQuote && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "600px" }}>
            <div className="modal-header">
              <h3 className="modal-title">Confirm Order Conversion</h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => setPreparedOrderConversionQuote(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="quote-metadata-banner">
                <div>
                  <span className="meta-label">Order:</span>
                  <span className="meta-val font-mono">{preparedOrderConversionQuote.orderNumber}</span>
                </div>
                <div>
                  <span className="meta-label">Customer:</span>
                  <span className="meta-val">{preparedOrderConversionQuote.customerName || "Walk-in Customer"}</span>
                </div>
                <div>
                  <span className="meta-label">Session Token:</span>
                  <span className="meta-token font-mono">{preparedOrderConversionQuote.preparationToken.slice(0, 16)}...</span>
                </div>
              </div>

              <div className="quote-items-preview">
                <table className="items-table">
                  <thead>
                    <tr>
                      <th>Product</th>
                      <th>Quantity</th>
                      <th>Catalog Price</th>
                      <th>Line Total</th>
                    </tr>
                  </thead>
                  <tbody>
                    {preparedOrderConversionQuote.items.map((it) => (
                      <tr key={it.productId}>
                        <td>{it.productName}</td>
                        <td>{formatStockWithUnit(it.quantity, it.unit)}</td>
                        <td>{formatCurrencyInr(it.unitPriceCents)}</td>
                        <td>{formatCurrencyInr(it.lineTotalCents)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="quote-totals-grid">
                <div className="quote-total-box">
                  <span className="box-title">Total Sale</span>
                  <span className="box-amount">{formatCurrencyInr(preparedOrderConversionQuote.totalAmountCents)}</span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Settlement Mode</span>
                  <span className="box-amount" style={{ color: preparedOrderConversionQuote.settlementMode === "PAID" ? "var(--accent-emerald)" : "var(--accent-amber)" }}>
                    {preparedOrderConversionQuote.settlementMode}
                  </span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">{preparedOrderConversionQuote.settlementMode === "PAID" ? "Method" : "Khata Balance"}</span>
                  <span className="box-amount">
                    {preparedOrderConversionQuote.settlementMode === "PAID" ? (preparedOrderConversionQuote.paymentMethod || "CASH") : `Due: ${formatCurrencyInr(preparedOrderConversionQuote.creditAmountCents)}`}
                  </span>
                </div>
              </div>

              <div className="alert-box-info" style={{ marginTop: "0.85rem" }}>
                <strong>Atomic Single-Execution Guarantee:</strong> Confirming executes an atomic conditional status transition (WHERE status = 'DRAFT'), decrements inventory, creates the sale invoice, and links the order. Cannot be converted twice.
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setPreparedOrderConversionQuote(null)}
                disabled={confirmingConversion}
              >
                Back
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleConfirmConversion}
                disabled={confirmingConversion}
              >
                {confirmingConversion ? "Converting & Committing..." : "Confirm & Finalize Sale"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 10. MODALS: NEW CUSTOMER RETURN */}
      {/* ======================================================================================== */}
      {showCustomerReturnModal && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "720px" }}>
            <div className="modal-header">
              <div>
                <h3 className="modal-title">New Customer Return</h3>
                <div className="header-subtitle">Restock goods and apply Khata debt reduction or cash refund</div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setShowCustomerReturnModal(false)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              {/* Original Sale Reference Row */}
              <div className="form-group" style={{ marginBottom: "1rem" }}>
                <label className="field-label">Original Sale Invoice (Recommended)</label>
                <select
                  value={custReturnSaleId}
                  onChange={(e) => {
                    const saleId = e.target.value;
                    setCustReturnSaleId(saleId);
                    setCustReturnItems([]);
                    if (saleId) {
                      const sale = returnsFormData?.sales?.find((s) => s.id === saleId);
                      setCustReturnCustomerId(sale?.customerId ?? "");
                    }
                  }}
                  className="select-field"
                >
                  <option value="">-- Standalone Return (No Sale Reference) --</option>
                  {returnsFormData?.sales?.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.saleNumber} — {s.customerName || "Walk-in"} — {formatCurrencyInr(s.totalAmountCents)}
                    </option>
                  ))}
                </select>
              </div>

              {/* Customer Selection Row */}
              <div className="form-group" style={{ marginBottom: "1rem" }}>
                <label className="field-label">Customer Account</label>
                <select
                  value={custReturnCustomerId}
                  onChange={(e) => setCustReturnCustomerId(e.target.value)}
                  disabled={Boolean(custReturnSaleId)}
                  className="select-field"
                >
                  <option value="">Walk-in Customer (No Khata — Direct Cash/UPI Refund)</option>
                  {returnsFormData?.customers.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name} {c.phone ? `(${c.phone})` : ""} — Due: {formatCurrencyInr(c.currentBalanceCents)}
                    </option>
                  ))}
                </select>
              </div>

              {/* Live Customer Debt Banner */}
              {custReturnCustomerId && (() => {
                const c = returnsFormData?.customers.find((cust) => cust.id === custReturnCustomerId);
                if (!c) return null;
                return (
                  <div
                    className="alert-box-info"
                    style={{
                      background: c.currentBalanceCents > 0 ? "rgba(245, 158, 11, 0.12)" : "rgba(16, 185, 129, 0.12)",
                      borderColor: c.currentBalanceCents > 0 ? "rgba(245, 158, 11, 0.3)" : "rgba(16, 185, 129, 0.3)",
                      color: c.currentBalanceCents > 0 ? "#fbbf24" : "#34d399",
                      marginBottom: "1rem",
                    }}
                  >
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                      <span>
                        Current Khata Outstanding Debt: <strong>{formatCurrencyInr(c.currentBalanceCents)}</strong>
                      </span>
                      <span style={{ fontSize: "0.78rem" }}>
                        {c.currentBalanceCents > 0
                          ? "Return value automatically offsets debt first"
                          : "Zero debt — full amount paid out"}
                      </span>
                    </div>
                  </div>
                );
              })()}

              {/* Add Products Section */}
              <div style={{ marginBottom: "1rem", padding: "0.85rem", background: "var(--bg-card)", borderRadius: "0.5rem", border: "1px solid var(--border-subtle)" }}>
                <label className="field-label" style={{ marginBottom: "0.4rem" }}>Select Product to Return</label>
                <div style={{ display: "flex", gap: "0.5rem" }}>
                  <select
                    id="customer-return-prod-select"
                    className="select-field"
                    style={{ flex: 1 }}
                    defaultValue=""
                    onChange={(e) => {
                      if (e.target.value) {
                        addCustomerReturnProduct(e.target.value);
                        e.target.value = "";
                      }
                    }}
                  >
                    <option value="">
                      {custReturnSaleId ? "-- Choose product from selected sale --" : "-- Choose product from catalog --"}
                    </option>
                    {custReturnSaleId
                      ? returnsFormData?.sales
                          ?.find((s) => s.id === custReturnSaleId)
                          ?.items.map((it) => (
                            <option
                              key={it.productId}
                              value={it.productId}
                              disabled={it.remainingReturnableQuantity <= 0}
                            >
                              {it.productName} — Remaining: {formatStockWithUnit(it.remainingReturnableQuantity, it.unit)} / {formatStockWithUnit(it.originalQuantity, it.unit)} — {formatCurrencyInr(it.unitPriceCents)}
                            </option>
                          ))
                      : returnsFormData?.products.map((p) => (
                          <option key={p.id} value={p.id}>
                            {p.name}{formatProductOptionSuffix(p.unit)} — {formatCurrencyInr(p.sellingPriceCents)}
                          </option>
                        ))}
                  </select>
                </div>
              </div>

              {/* Returned Items Table */}
              <div className="items-table-container" style={{ maxHeight: "240px", overflowY: "auto", marginBottom: "1rem" }}>
                <table className="items-table">
                  <thead>
                    <tr>
                      <th style={{ width: "38%" }}>Product</th>
                      <th style={{ width: "22%" }}>Return Quantity</th>
                      <th style={{ width: "18%" }}>Catalog Price</th>
                      <th style={{ width: "16%" }}>Line Total</th>
                      <th style={{ width: "6%", textAlign: "center" }}></th>
                    </tr>
                  </thead>
                  <tbody>
                    {custReturnItems.length === 0 ? (
                      <tr>
                        <td colSpan={5} className="empty-table-state">
                          <div className="empty-text">No items added to return</div>
                          <div className="empty-hint">Select a product from the catalog dropdown above</div>
                        </td>
                      </tr>
                    ) : (
                      custReturnItems.map((item) => {
                        const lineTotal = formatLineTotalInr(item.quantityMillie, item.unitPriceCents);
                        const returnUnitSuffix = getPosCartUnitSuffix(item.unit);
                        return (
                          <tr key={item.id}>
                            <td>
                              <div className="item-name-cell">
                                <span className="item-name">{item.productName}</span>
                                <span className="type-badge">{item.productType}</span>
                              </div>
                            </td>
                            <td>
                              <div className="qty-input-group">
                                <input
                                  type="number"
                                  step={item.productType === "LOOSE" ? "0.05" : "1"}
                                  min="0"
                                  value={item.quantityDisplay}
                                  onChange={(e) => handleCustomerReturnQtyChange(item.id, e.target.value)}
                                  className="qty-input"
                                />
                                {returnUnitSuffix && <span className="qty-unit">{returnUnitSuffix}</span>}
                              </div>
                            </td>
                            <td>
                              <span className="readonly-price">{formatCurrencyInr(item.unitPriceCents)}</span>
                            </td>
                            <td>
                              <span className="readonly-price" style={{ color: "var(--accent-emerald)" }}>{lineTotal}</span>
                            </td>
                            <td className="draft-row-remove-cell" style={{ textAlign: "center" }}>
                              <button
                                type="button"
                                className="btn-table-del"
                                onClick={() => removeCustomerReturnItem(item.id)}
                                title="Remove item"
                              >
                                &times;
                              </button>
                            </td>
                          </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
              </div>

              {/* Payout Refund Method */}
              <div className="form-group" style={{ marginBottom: "1rem" }}>
                <label className="field-label">Refund Payment Method (for cash/digital payout)</label>
                <select
                  value={custReturnRefundMethod}
                  onChange={(e) => setCustReturnRefundMethod(e.target.value as PaymentMethod)}
                  className="select-field"
                >
                  <option value="CASH">CASH (Physical Currency)</option>
                  <option value="UPI">UPI (GPay / PhonePe / Paytm)</option>
                  <option value="CARD">Debit / Credit Card</option>
                  <option value="BANK_TRANSFER">Bank IMPS / NEFT</option>
                  <option value="OTHER">Other Method</option>
                </select>
              </div>

              {/* Estimated Totals Preview */}
              {(() => {
                const selectedCust = returnsFormData?.customers.find((c) => c.id === custReturnCustomerId);
                const custDebtCents = selectedCust ? selectedCust.currentBalanceCents : 0;
                const totalCents = custReturnItems.reduce(
                  (sum, it) => sum + Math.round((it.quantityMillie * it.unitPriceCents) / 1000),
                  0
                );
                const debtOffsetCents = Math.min(custDebtCents, totalCents);
                const cashRefundCents = Math.max(0, totalCents - debtOffsetCents);

                return (
                  <div className="quote-totals-grid" style={{ marginBottom: "0.5rem" }}>
                    <div className="quote-total-box">
                      <span className="box-title">Estimated Total</span>
                      <span className="box-amount">{formatCurrencyInr(totalCents)}</span>
                    </div>
                    <div className="quote-total-box">
                      <span className="box-title">Debt Offset</span>
                      <span className="box-amount" style={{ color: "var(--accent-cyan)" }}>
                        {formatCurrencyInr(debtOffsetCents)}
                      </span>
                    </div>
                    <div className="quote-total-box">
                      <span className="box-title">Payout Refund</span>
                      <span className="box-amount" style={{ color: "var(--accent-emerald)" }}>
                        {formatCurrencyInr(cashRefundCents)}
                      </span>
                    </div>
                  </div>
                );
              })()}
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setShowCustomerReturnModal(false)}
                disabled={preparingCustReturn}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handlePrepareCustomerReturn}
                disabled={preparingCustReturn || custReturnItems.length === 0}
              >
                {preparingCustReturn ? "Preparing Quote..." : "Review Quote & Prepare Return \u2192"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 11. MODALS: REVIEW & CONFIRM CUSTOMER RETURN QUOTE */}
      {/* ======================================================================================== */}
      {preparedCustomerReturnQuote && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "620px" }}>
            <div className="modal-header">
              <h3 className="modal-title">Confirm Customer Return</h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => setPreparedCustomerReturnQuote(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="quote-metadata-banner">
                <div>
                  <span className="meta-label">Customer:</span>
                  <span className="meta-val">{preparedCustomerReturnQuote.customerName || "Walk-in Customer"}</span>
                </div>
                <div>
                  <span className="meta-label">Session Token:</span>
                  <span className="meta-token font-mono">{preparedCustomerReturnQuote.preparationToken.slice(0, 16)}...</span>
                </div>
              </div>

              <div className="quote-items-preview">
                <table className="items-table">
                  <thead>
                    <tr>
                      <th>Product</th>
                      <th>Quantity</th>
                      <th>Catalog Selling Price</th>
                      <th>Line Total</th>
                    </tr>
                  </thead>
                  <tbody>
                    {preparedCustomerReturnQuote.items.map((it) => (
                      <tr key={it.productId}>
                        <td>{it.productName}</td>
                        <td>{formatStockWithUnit(it.quantity, it.unit)}</td>
                        <td>{formatCurrencyInr(it.unitPriceCents)}</td>
                        <td>{formatCurrencyInr(it.lineTotalCents)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="quote-totals-grid">
                <div className="quote-total-box">
                  <span className="box-title">Total Return Value</span>
                  <span className="box-amount">{formatCurrencyInr(preparedCustomerReturnQuote.totalAmountCents)}</span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Khata Debt Reduced</span>
                  <span className="box-amount" style={{ color: "var(--accent-cyan)" }}>
                    {formatCurrencyInr(preparedCustomerReturnQuote.debtReductionCents)}
                  </span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Refund Payout</span>
                  <span className="box-amount" style={{ color: "var(--accent-emerald)" }}>
                    {formatCurrencyInr(preparedCustomerReturnQuote.refundAmountCents)}
                  </span>
                  <span style={{ fontSize: "0.68rem", color: "var(--text-muted)" }}>
                    via {preparedCustomerReturnQuote.refundPaymentMethod || "CASH"}
                  </span>
                </div>
              </div>

              <div className="alert-box-info" style={{ marginTop: "0.85rem" }}>
                <strong>Guardrail 3 Revalidation Guarantee:</strong> The prepared quote is an interim review snapshot. When confirming, the backend revalidates live catalog prices, active customer status, and live customer debt. Client quotes are never stored blindly.
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setPreparedCustomerReturnQuote(null)}
                disabled={confirmingCustReturn}
              >
                Back
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleConfirmCustomerReturn}
                disabled={confirmingCustReturn}
              >
                {confirmingCustReturn ? "Confirming & Restocking..." : "Confirm & Finalize Return"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 12. MODALS: CUSTOMER RETURN RECEIPT */}
      {/* ======================================================================================== */}
      {completedCustomerReturnReceipt && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "480px" }}>
            <div className="modal-header">
              <div className="receipt-header">
                <div className="receipt-check-icon">&#10003;</div>
                <div>
                  <h3 className="modal-title">Customer Return Processed</h3>
                  <div className="header-subtitle">Voucher #{completedCustomerReturnReceipt.returnNumber}</div>
                </div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setCompletedCustomerReturnReceipt(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="receipt-paper">
                <div style={{ textAlign: "center", marginBottom: "0.75rem" }}>
                  <strong style={{ fontSize: "1rem" }}>MERCHANT OS STORE</strong>
                  <div style={{ fontSize: "0.7rem", color: "#64748b" }}>Local Sovereign Retail Outlet</div>
                  <div style={{ fontSize: "0.7rem", color: "#64748b" }}>Customer Return Credit Voucher</div>
                </div>

                <div className="divider-dashed" />

                <div className="receipt-row">
                  <span>Voucher No:</span>
                  <strong>{completedCustomerReturnReceipt.returnNumber}</strong>
                </div>
                <div className="receipt-row">
                  <span>Date:</span>
                  <span>{formatHistoryDateTime(completedCustomerReturnReceipt.createdAt)}</span>
                </div>
                {completedCustomerReturnReceipt.customerName && (
                  <div className="receipt-row">
                    <span>Customer:</span>
                    <span>{completedCustomerReturnReceipt.customerName}</span>
                  </div>
                )}

                <div className="divider-dashed" />

                <div className="receipt-items-list">
                  {completedCustomerReturnReceipt.items.map((it) => (
                    <div key={it.productId} className="receipt-item-line">
                      <div>
                        <div>{it.productName}</div>
                        <span className="receipt-sub">
                          {formatStockWithUnit(it.quantity, it.unit)} &times; {formatCurrencyInr(it.unitPriceCents)}
                        </span>
                      </div>
                      <div>{formatCurrencyInr(it.lineTotalCents)}</div>
                    </div>
                  ))}
                </div>

                <div className="divider-dashed" />

                <div className="receipt-row receipt-total-row">
                  <span>TOTAL RETURN VALUE:</span>
                  <span>{formatCurrencyInr(completedCustomerReturnReceipt.totalAmountCents)}</span>
                </div>
                {completedCustomerReturnReceipt.debtReductionCents > 0 && (
                  <div className="receipt-row" style={{ color: "#38bdf8" }}>
                    <span>Khata Debt Reduced:</span>
                    <span>-{formatCurrencyInr(completedCustomerReturnReceipt.debtReductionCents)}</span>
                  </div>
                )}
                {completedCustomerReturnReceipt.refundAmountCents > 0 && (
                  <div className="receipt-row" style={{ color: "#10b981" }}>
                    <span>Refund Payout ({completedCustomerReturnReceipt.refundPaymentMethod || "CASH"}):</span>
                    <span>{formatCurrencyInr(completedCustomerReturnReceipt.refundAmountCents)}</span>
                  </div>
                )}

                <div className="divider-dashed" />
                <div style={{ textAlign: "center", fontSize: "0.7rem", color: "#64748b" }}>
                  Goods Restocked to Sovereign Inventory
                </div>
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => window.print()}
              >
                Print Voucher
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => setCompletedCustomerReturnReceipt(null)}
              >
                Done
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 13. MODALS: NEW SUPPLIER RETURN */}
      {/* ======================================================================================== */}
      {showSupplierReturnModal && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "720px" }}>
            <div className="modal-header">
              <div>
                <h3 className="modal-title">New Supplier Return</h3>
                <div className="header-subtitle">Reverse stock back to vendor and create Supplier Credit Note</div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setShowSupplierReturnModal(false)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              {/* Original Purchase Reference Row */}
              <div className="form-group" style={{ marginBottom: "1rem" }}>
                <label className="field-label">Original Purchase Order (Recommended)</label>
                <select
                  value={suppReturnPurchaseId}
                  onChange={(e) => {
                    const purId = e.target.value;
                    setSuppReturnPurchaseId(purId);
                    setSuppReturnItems([]);
                    if (purId) {
                      const pur = returnsFormData?.purchases?.find((p) => p.id === purId);
                      if (pur) setSuppReturnSupplierId(pur.supplierId);
                    }
                  }}
                  className="select-field"
                >
                  <option value="">-- Standalone Return (No Purchase Reference) --</option>
                  {returnsFormData?.purchases?.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.purchaseNumber} — {p.supplierName} — {formatCurrencyInr(p.totalAmountCents)}
                    </option>
                  ))}
                </select>
              </div>

              {/* Supplier Selection Row */}
              <div className="form-group" style={{ marginBottom: "1rem" }}>
                <label className="field-label">
                  Supplier Account <span className="label-required">* Mandatory</span>
                </label>
                <select
                  value={suppReturnSupplierId}
                  onChange={(e) => setSuppReturnSupplierId(e.target.value)}
                  disabled={Boolean(suppReturnPurchaseId)}
                  className="select-field"
                >
                  <option value="">-- Select Supplier --</option>
                  {returnsFormData?.suppliers.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name} {s.phone ? `(${s.phone})` : ""} — Balance: {formatCurrencyInr(s.currentOutstandingCents)}
                    </option>
                  ))}
                </select>
              </div>

              {/* Live Supplier Balance Banner */}
              {suppReturnSupplierId && (() => {
                const s = returnsFormData?.suppliers.find((supp) => supp.id === suppReturnSupplierId);
                if (!s) return null;
                const bal = s.currentOutstandingCents;
                return (
                  <div
                    className="alert-box-info"
                    style={{
                      background: bal < 0 ? "rgba(99, 102, 241, 0.12)" : "rgba(245, 158, 11, 0.12)",
                      borderColor: bal < 0 ? "rgba(99, 102, 241, 0.3)" : "rgba(245, 158, 11, 0.3)",
                      color: bal < 0 ? "#a5b4fc" : "#fbbf24",
                      marginBottom: "1rem",
                    }}
                  >
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                      <span>
                        Current Trade Balance:{" "}
                        <strong>
                          {bal < 0
                            ? `Credit Note / Advance: ${formatCurrencyInr(bal)}`
                            : `Due to Supplier: ${formatCurrencyInr(bal)}`}
                        </strong>
                      </span>
                      <span style={{ fontSize: "0.78rem" }}>
                        Guardrail 2: Signed balance allowed without clamping
                      </span>
                    </div>
                  </div>
                );
              })()}

              {/* Add Products Section */}
              <div style={{ marginBottom: "1rem", padding: "0.85rem", background: "var(--bg-card)", borderRadius: "0.5rem", border: "1px solid var(--border-subtle)" }}>
                <label className="field-label" style={{ marginBottom: "0.4rem" }}>Select Product from Inventory</label>
                <div style={{ display: "flex", gap: "0.5rem" }}>
                  <select
                    id="supplier-return-prod-select"
                    className="select-field"
                    style={{ flex: 1 }}
                    defaultValue=""
                    onChange={(e) => {
                      if (e.target.value) {
                        addSupplierReturnProduct(e.target.value);
                        e.target.value = "";
                      }
                    }}
                  >
                    <option value="">
                      {suppReturnPurchaseId ? "-- Choose product from selected purchase --" : "-- Choose in-stock product from catalog --"}
                    </option>
                    {suppReturnPurchaseId
                      ? returnsFormData?.purchases
                          ?.find((pur) => pur.id === suppReturnPurchaseId)
                          ?.items.map((it) => {
                            const prod = returnsFormData.products.find((p) => p.id === it.productId);
                            const stockQty = prod?.currentQuantity ?? 0;
                            const eligibleQty = Math.min(stockQty, it.remainingReturnableQuantity);
                            return (
                              <option
                                key={it.productId}
                                value={it.productId}
                                disabled={eligibleQty <= 0}
                              >
                                {it.productName} — Remaining: {formatStockWithUnit(it.remainingReturnableQuantity, it.unit)} / {formatStockWithUnit(it.originalQuantity, it.unit)} — Stock: {formatStockWithUnit(stockQty, it.unit)} — Cost: {formatCurrencyInr(it.unitPriceCents)}
                              </option>
                            );
                          })
                      : returnsFormData?.products.map((p) => (
                          <option key={p.id} value={p.id} disabled={p.currentQuantity <= 0}>
                            {p.name} — Stock: {formatStockWithUnit(p.currentQuantity, p.unit)} — Cost: {formatCurrencyInr(p.costPriceCents)}
                          </option>
                        ))}
                  </select>
                </div>
              </div>

              {/* Return Items Table */}
              <div className="items-table-container" style={{ maxHeight: "240px", overflowY: "auto", marginBottom: "1rem" }}>
                <table className="items-table">
                  <thead>
                    <tr>
                      <th style={{ width: "36%" }}>Product & Stock</th>
                      <th style={{ width: "24%" }}>Return Quantity</th>
                      <th style={{ width: "18%" }}>Cost Price</th>
                      <th style={{ width: "16%" }}>Line Total</th>
                      <th style={{ width: "6%", textAlign: "center" }}></th>
                    </tr>
                  </thead>
                  <tbody>
                    {suppReturnItems.length === 0 ? (
                      <tr>
                        <td colSpan={5} className="empty-table-state">
                          <div className="empty-text">No items added to supplier return</div>
                          <div className="empty-hint">Select an in-stock product from the dropdown above</div>
                        </td>
                      </tr>
                    ) : (
                      suppReturnItems.map((item) => {
                        const lineTotal = formatLineTotalInr(item.quantityMillie, item.unitPriceCents);
                        const suppUnitSuffix = getPosCartUnitSuffix(item.unit);
                        const isExceeded = item.quantityMillie > item.availableStockMillie;
                        return (
                          <tr key={item.id} className={isExceeded ? "row-error" : ""}>
                            <td>
                              <div className="item-name-cell">
                                <span className="item-name">{item.productName}</span>
                                <div className="item-badges">
                                  <span className="type-badge">{item.productType}</span>
                                  <span className={`stock-badge ${isExceeded ? "badge-danger" : ""}`}>
                                    Available: {formatStockWithUnit(item.availableStockMillie, item.unit)}
                                  </span>
                                </div>
                              </div>
                            </td>
                            <td>
                              <div className="qty-input-group">
                                <input
                                  type="number"
                                  step={item.productType === "LOOSE" ? "0.05" : "1"}
                                  min="0"
                                  max={(item.availableStockMillie / 1000).toString()}
                                  value={item.quantityDisplay}
                                  onChange={(e) => handleSupplierReturnQtyChange(item.id, e.target.value)}
                                  className={`qty-input ${isExceeded ? "input-error" : ""}`}
                                />
                                {suppUnitSuffix && <span className="qty-unit">{suppUnitSuffix}</span>}
                              </div>
                            </td>
                            <td>
                              <span className="readonly-price">{formatCurrencyInr(item.unitPriceCents)}</span>
                            </td>
                            <td>
                              <span className="readonly-price" style={{ color: "var(--accent-amber)" }}>{lineTotal}</span>
                            </td>
                            <td className="draft-row-remove-cell" style={{ textAlign: "center" }}>
                              <button
                                type="button"
                                className="btn-table-del"
                                onClick={() => removeSupplierReturnItem(item.id)}
                                title="Remove item"
                              >
                                &times;
                              </button>
                            </td>
                          </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
              </div>

              {/* Return Reason Field */}
              <div className="form-group" style={{ marginBottom: "1rem" }}>
                <label className="field-label">Reason / Return Notes (Optional)</label>
                <input
                  type="text"
                  placeholder="e.g. Expired batch, packaging defect, vendor recall..."
                  value={suppReturnReason}
                  onChange={(e) => setSuppReturnReason(e.target.value)}
                  className="input-field"
                />
              </div>

              {/* Estimated Totals Preview */}
              {(() => {
                const selectedSupp = returnsFormData?.suppliers.find((s) => s.id === suppReturnSupplierId);
                const balBefore = selectedSupp ? selectedSupp.currentOutstandingCents : 0;
                const totalCents = suppReturnItems.reduce(
                  (sum, it) => sum + Math.round((it.quantityMillie * it.unitPriceCents) / 1000),
                  0
                );
                const balAfter = balBefore - totalCents;

                return (
                  <div className="quote-totals-grid" style={{ marginBottom: "0.5rem" }}>
                    <div className="quote-total-box">
                      <span className="box-title">Total Return Value</span>
                      <span className="box-amount">{formatCurrencyInr(totalCents)}</span>
                    </div>
                    <div className="quote-total-box">
                      <span className="box-title">Balance Before</span>
                      <span className="box-amount">{formatCurrencyInr(balBefore)}</span>
                    </div>
                    <div className="quote-total-box">
                      <span className="box-title">Resulting Balance</span>
                      <span className="box-amount" style={{ color: balAfter < 0 ? "var(--accent-indigo)" : "var(--accent-amber)" }}>
                        {formatCurrencyInr(balAfter)}
                      </span>
                    </div>
                  </div>
                );
              })()}
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setShowSupplierReturnModal(false)}
                disabled={preparingSuppReturn}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handlePrepareSupplierReturn}
                disabled={preparingSuppReturn || suppReturnItems.length === 0 || !suppReturnSupplierId}
              >
                {preparingSuppReturn ? "Preparing Quote..." : "Review Quote & Prepare Return \u2192"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 14. MODALS: REVIEW & CONFIRM SUPPLIER RETURN QUOTE */}
      {/* ======================================================================================== */}
      {preparedSupplierReturnQuote && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "620px" }}>
            <div className="modal-header">
              <h3 className="modal-title">Confirm Supplier Return & Stock Reversal</h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => setPreparedSupplierReturnQuote(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="quote-metadata-banner">
                <div>
                  <span className="meta-label">Supplier:</span>
                  <span className="meta-val">{preparedSupplierReturnQuote.supplierName}</span>
                </div>
                <div>
                  <span className="meta-label">Session Token:</span>
                  <span className="meta-token font-mono">{preparedSupplierReturnQuote.preparationToken.slice(0, 16)}...</span>
                </div>
              </div>

              <div className="quote-items-preview">
                <table className="items-table">
                  <thead>
                    <tr>
                      <th>Product</th>
                      <th>Quantity</th>
                      <th>Catalog Cost Price</th>
                      <th>Line Total</th>
                    </tr>
                  </thead>
                  <tbody>
                    {preparedSupplierReturnQuote.items.map((it) => (
                      <tr key={it.productId}>
                        <td>{it.productName}</td>
                        <td>{formatStockWithUnit(it.quantity, it.unit)}</td>
                        <td>{formatCurrencyInr(it.unitCostCents)}</td>
                        <td>{formatCurrencyInr(it.lineTotalCents)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="quote-totals-grid">
                <div className="quote-total-box">
                  <span className="box-title">Total Return Value</span>
                  <span className="box-amount">{formatCurrencyInr(preparedSupplierReturnQuote.totalAmountCents)}</span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Balance Before</span>
                  <span className="box-amount">{formatCurrencyInr(preparedSupplierReturnQuote.balanceBeforeCents)}</span>
                </div>
                <div className="quote-total-box">
                  <span className="box-title">Balance After</span>
                  {preparedSupplierReturnQuote.balanceAfterCents < 0 ? (
                    <span className="credit-note-pill" style={{ marginTop: "0.25rem" }}>
                      Credit Note: {formatCurrencyInr(Math.abs(preparedSupplierReturnQuote.balanceAfterCents))}
                    </span>
                  ) : (
                    <span className="box-amount" style={{ color: "var(--accent-amber)" }}>
                      {formatCurrencyInr(preparedSupplierReturnQuote.balanceAfterCents)}
                    </span>
                  )}
                </div>
              </div>

              <div className="alert-box-info" style={{ marginTop: "0.85rem" }}>
                <strong>Guardrails 1 & 2 Guarantees:</strong> Inventory will be atomically decremented with strict conditional protection (<code>WHERE current_quantity &gt;= ?1</code>). Negative supplier balance represents an authoritative Credit Note that naturally offsets future credit purchases.
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setPreparedSupplierReturnQuote(null)}
                disabled={confirmingSuppReturn}
              >
                Back
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleConfirmSupplierReturn}
                disabled={confirmingSuppReturn}
              >
                {confirmingSuppReturn ? "Decrementing Stock..." : "Confirm & Reverse Stock"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 15. MODALS: SUPPLIER RETURN RECEIPT */}
      {/* ======================================================================================== */}
      {completedSupplierReturnReceipt && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "480px" }}>
            <div className="modal-header">
              <div className="receipt-header">
                <div className="receipt-check-icon">&#10003;</div>
                <div>
                  <h3 className="modal-title">Supplier Return Finalized</h3>
                  <div className="header-subtitle">Debit Note #{completedSupplierReturnReceipt.returnNumber}</div>
                </div>
              </div>
              <button
                type="button"
                className="modal-close"
                onClick={() => setCompletedSupplierReturnReceipt(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="receipt-paper">
                <div style={{ textAlign: "center", marginBottom: "0.75rem" }}>
                  <strong style={{ fontSize: "1rem" }}>MERCHANT OS STORE</strong>
                  <div style={{ fontSize: "0.7rem", color: "#64748b" }}>Local Sovereign Retail Outlet</div>
                  <div style={{ fontSize: "0.7rem", color: "#64748b" }}>Supplier Return Debit Note</div>
                </div>

                <div className="divider-dashed" />

                <div className="receipt-row">
                  <span>Debit Note No:</span>
                  <strong>{completedSupplierReturnReceipt.returnNumber}</strong>
                </div>
                <div className="receipt-row">
                  <span>Date:</span>
                  <span>{formatHistoryDateTime(completedSupplierReturnReceipt.createdAt)}</span>
                </div>
                <div className="receipt-row">
                  <span>Supplier:</span>
                  <span>{completedSupplierReturnReceipt.supplierName}</span>
                </div>
                {completedSupplierReturnReceipt.reason && (
                  <div className="receipt-row">
                    <span>Reason:</span>
                    <span>{completedSupplierReturnReceipt.reason}</span>
                  </div>
                )}

                <div className="divider-dashed" />

                <div className="receipt-items-list">
                  {completedSupplierReturnReceipt.items.map((it) => (
                    <div key={it.productId} className="receipt-item-line">
                      <div>
                        <div>{it.productName}</div>
                        <span className="receipt-sub">
                          {formatStockWithUnit(it.quantity, it.unit)} &times; {formatCurrencyInr(it.unitCostCents)}
                        </span>
                      </div>
                      <div>{formatCurrencyInr(it.lineTotalCents)}</div>
                    </div>
                  ))}
                </div>

                <div className="divider-dashed" />

                <div className="receipt-row receipt-total-row">
                  <span>TOTAL RETURN VALUE:</span>
                  <span>{formatCurrencyInr(completedSupplierReturnReceipt.totalAmountCents)}</span>
                </div>
                <div className="receipt-row">
                  <span>Balance Before:</span>
                  <span>{formatCurrencyInr(completedSupplierReturnReceipt.balanceBeforeCents)}</span>
                </div>
                <div className="receipt-row" style={{ color: completedSupplierReturnReceipt.balanceAfterCents < 0 ? "#818cf8" : "#fbbf24" }}>
                  <span>Trade Balance After:</span>
                  <span>
                    {completedSupplierReturnReceipt.balanceAfterCents < 0
                      ? `Credit Note: ${formatCurrencyInr(completedSupplierReturnReceipt.balanceAfterCents)}`
                      : `Due: ${formatCurrencyInr(completedSupplierReturnReceipt.balanceAfterCents)}`}
                  </span>
                </div>

                <div className="divider-dashed" />
                <div style={{ textAlign: "center", fontSize: "0.7rem", color: "#64748b" }}>
                  Inventory Stock Decremented Atomically
                </div>
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => window.print()}
              >
                Print Debit Note
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => setCompletedSupplierReturnReceipt(null)}
              >
                Done
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 16. MODALS: BUILD 11 STOCK CORRECTION QUOTE CONFIRMATION */}
      {/* ======================================================================================== */}
      {preparedCorrectionQuote && (
        <div className="modal-backdrop">
          <div
            className="modal-dialog stock-correction-modal-dialog"
            role="dialog"
            aria-modal="true"
            aria-labelledby="authorize-stock-adjustment-title"
          >
            <div className="modal-header">
              <div>
                <h3 id="authorize-stock-adjustment-title" className="modal-title">
                  Authorize Stock Adjustment
                </h3>
                <div className="modal-subtitle">Admin Confirmation Boundary</div>
              </div>
              <button
                type="button"
                className="btn-modal-close"
                aria-label="Close modal"
                onClick={() => setPreparedCorrectionQuote(null)}
                disabled={confirmingCorrection}
              >
                &times;
              </button>
            </div>

            <div className="stock-correction-warning-wrap">
              <div className="stock-correction-warning-banner">
                <span className="stock-correction-warning-title">
                  ADMINISTRATIVE AUDIT MANDATE
                </span>
                <p className="stock-correction-warning-text">
                  Confirming this quote permanently updates SQLite inventory, records a signed movement entry in <code>stock_movements</code>, and logs an immutable record in <code>audit_logs</code>.
                </p>
              </div>
            </div>

            <div className="modal-body">
              <div className="stock-correction-summary">
                <div className="stock-correction-row">
                  <span className="stock-correction-label">Product</span>
                  <strong className="stock-correction-val">{preparedCorrectionQuote.productName}</strong>
                </div>
                <div className="stock-correction-row">
                  <span className="stock-correction-label">Category / Type</span>
                  <span className="stock-correction-val">{preparedCorrectionQuote.productType}</span>
                </div>
                <div className="stock-correction-row">
                  <span className="stock-correction-label">Reason</span>
                  <span className="stock-correction-reason-badge">{preparedCorrectionQuote.reason}</span>
                </div>
                <div className="stock-correction-row">
                  <span className="stock-correction-label">Authorized By</span>
                  <span className="stock-correction-val">
                    {preparedCorrectionQuote.adminUsername} (Administrator)
                  </span>
                </div>

                <div className="divider-dashed" />

                <div className="stock-correction-row">
                  <span className="stock-correction-label">Recorded Stock Before</span>
                  <span className="stock-correction-val is-mono">
                    {formatStockWithUnit(preparedCorrectionQuote.quantityBefore, preparedCorrectionQuote.unit)}
                  </span>
                </div>
                <div className="stock-correction-row">
                  <span className="stock-correction-label">Adjustment Delta</span>
                  <span
                    className={`stock-correction-val is-mono stock-correction-delta ${preparedCorrectionQuote.quantityChange > 0
                      ? "is-positive"
                      : preparedCorrectionQuote.quantityChange < 0
                        ? "is-negative"
                        : "is-neutral"
                      }`}
                  >
                    {formatStockDeltaWithUnit(preparedCorrectionQuote.quantityChange, preparedCorrectionQuote.unit)}
                  </span>
                </div>
                <div className="stock-correction-total-row">
                  <span className="stock-correction-total-label">RESULTING NEW STOCK</span>
                  <span className="stock-correction-total-val is-mono">
                    {formatStockWithUnit(preparedCorrectionQuote.quantityAfter, preparedCorrectionQuote.unit)}
                  </span>
                </div>

                <div className="divider-dashed" />

                <div className="stock-correction-note-block">
                  <div className="stock-correction-note-label">Audit Note</div>
                  <div className="stock-correction-note-text">
                    &ldquo;{preparedCorrectionQuote.note}&rdquo;
                  </div>
                </div>
              </div>
            </div>

            <div className="modal-footer stock-correction-modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setPreparedCorrectionQuote(null)}
                disabled={confirmingCorrection}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary stock-correction-confirm-btn"
                onClick={handleConfirmStockCorrection}
                disabled={confirmingCorrection}
              >
                {confirmingCorrection ? "Committing to Database..." : "Confirm & Commit to Inventory"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 17. MODALS: BUILD 11 STOCK CORRECTION RECEIPT */}
      {/* ======================================================================================== */}
      {completedCorrectionReceipt && (
        <div className="modal-backdrop">
          <div
            className="modal-dialog stock-correction-modal-dialog"
            role="dialog"
            aria-modal="true"
            aria-labelledby="stock-adjustment-applied-title"
          >
            <div className="modal-header">
              <div className="receipt-header">
                <div className="receipt-check-icon" style={{ flexShrink: 0 }}>
                  &#10003;
                </div>
                <div style={{ minWidth: 0 }}>
                  <h3 id="stock-adjustment-applied-title" className="modal-title">
                    Stock Adjustment Applied
                  </h3>
                  <div className="modal-subtitle">
                    Movement #{completedCorrectionReceipt.correctionId.slice(0, 18)}
                  </div>
                </div>
              </div>
              <button
                type="button"
                className="btn-modal-close"
                aria-label="Close modal"
                onClick={() => setCompletedCorrectionReceipt(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <div className="stock-correction-summary stock-correction-receipt-card">
                <div className="stock-correction-receipt-heading">
                  <strong className="stock-correction-receipt-store">MERCHANT OS STORE</strong>
                  <div className="stock-correction-receipt-sub">
                    Inventory Audit &amp; Reconciliation Slip
                  </div>
                </div>

                <div className="divider-dashed" />

                <div className="stock-correction-row">
                  <span className="stock-correction-label">Correction ID</span>
                  <span className="stock-correction-val is-mono">
                    {completedCorrectionReceipt.correctionId.slice(0, 16)}
                  </span>
                </div>
                <div className="stock-correction-row">
                  <span className="stock-correction-label">Product</span>
                  <strong className="stock-correction-val">{completedCorrectionReceipt.productName}</strong>
                </div>
                <div className="stock-correction-row">
                  <span className="stock-correction-label">Reason</span>
                  <span className="stock-correction-reason-badge">{completedCorrectionReceipt.reason}</span>
                </div>
                <div className="stock-correction-row">
                  <span className="stock-correction-label">Admin User</span>
                  <span className="stock-correction-val">{completedCorrectionReceipt.adminUsername}</span>
                </div>
                <div className="stock-correction-row">
                  <span className="stock-correction-label">Timestamp</span>
                  <span className="stock-correction-val is-mono">
                    {completedCorrectionReceipt.createdAt
                      ? formatHistoryDateTime(completedCorrectionReceipt.createdAt)
                      : `${new Date().toLocaleDateString()} ${new Date().toLocaleTimeString()}`}
                  </span>
                </div>

                <div className="divider-dashed" />

                <div className="stock-correction-row">
                  <span className="stock-correction-label">Stock Before</span>
                  <span className="stock-correction-val is-mono">
                    {formatStockWithUnit(completedCorrectionReceipt.quantityBefore, completedCorrectionReceipt.unit)}
                  </span>
                </div>
                <div className="stock-correction-row">
                  <span className="stock-correction-label">Adjustment Applied</span>
                  <strong
                    className={`stock-correction-val is-mono stock-correction-delta ${completedCorrectionReceipt.quantityChange > 0
                      ? "is-positive"
                      : completedCorrectionReceipt.quantityChange < 0
                        ? "is-negative"
                        : "is-neutral"
                      }`}
                  >
                    {formatStockDeltaWithUnit(completedCorrectionReceipt.quantityChange, completedCorrectionReceipt.unit)}
                  </strong>
                </div>
                <div className="stock-correction-total-row">
                  <span className="stock-correction-total-label">CURRENT INVENTORY</span>
                  <span className="stock-correction-total-val is-mono">
                    {formatStockWithUnit(completedCorrectionReceipt.quantityAfter, completedCorrectionReceipt.unit)}
                  </span>
                </div>

                <div className="divider-dashed" />

                <div className="stock-correction-note-block">
                  <div className="stock-correction-note-label">Audit Note</div>
                  <div className="stock-correction-note-text">
                    {completedCorrectionReceipt.note || "—"}
                  </div>
                </div>

                <div className="stock-correction-receipt-confirm">
                  Atomic movement logged in SQLite <code>stock_movements</code>.
                </div>
              </div>
            </div>

            <div className="modal-footer stock-correction-modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => window.print()}
              >
                Print Slip
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => setCompletedCorrectionReceipt(null)}
              >
                Done
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* BUILD 12: CREATE MANUAL BACKUP MODAL */}
      {/* ======================================================================================== */}
      {showCreateBackupModal && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "500px" }}>
            <div className="modal-header">
              <h3 className="modal-title">Create Manual Backup Snapshot</h3>
              <button type="button" className="modal-close" onClick={() => setShowCreateBackupModal(false)}>
                &times;
              </button>
            </div>

            <div className="modal-body">
              <p style={{ fontSize: "0.82rem", color: "var(--text-muted)", marginBottom: "1rem" }}>
                Creates a point-in-time snapshot of the authoritative SQLite database. Manual snapshots are permanent and excluded from automatic rotation limits.
              </p>

              <div style={{ marginBottom: "1rem" }}>
                <label className="form-label" style={{ display: "block", marginBottom: "0.4rem", fontWeight: 600, fontSize: "0.85rem" }}>
                  Optional Audit Note:
                </label>
                <input
                  type="text"
                  className="form-control"
                  placeholder="e.g. Pre-stocktake baseline, month-end close..."
                  value={manualBackupNote}
                  onChange={(e) => setManualBackupNote(e.target.value)}
                  style={{ width: "100%", padding: "0.6rem 0.8rem", borderRadius: "0.45rem", background: "var(--bg-input)", color: "var(--text-primary)", border: "1px solid var(--border-subtle)" }}
                />
              </div>

              <div className="alert-box-info" style={{ fontSize: "0.78rem" }}>
                <strong>Zero Downtime:</strong> The snapshot is generated using the SQLite Online Backup API, ensuring active POS operations remain uninterrupted.
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setShowCreateBackupModal(false)}
                disabled={creatingBackup}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => void handleCreateManualBackup()}
                disabled={creatingBackup}
              >
                {creatingBackup ? "Generating Snapshot..." : "Create Snapshot Now"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* BUILD 12: BACKUP INSPECTION & VALIDATION REPORT MODAL */}
      {/* ======================================================================================== */}
      {showValidationModal && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "600px" }}>
            <div className="modal-header">
              <h3 className="modal-title">Backup Integrity Inspection</h3>
              <button type="button" className="modal-close" onClick={() => setShowValidationModal(false)}>
                &times;
              </button>
            </div>

            <div className="modal-body">
              {validatingBackup || !validationReport ? (
                <div style={{ padding: "2rem", textAlign: "center", color: "var(--text-muted)" }}>
                  <div>Inspecting archive and computing SHA-256 checksums...</div>
                </div>
              ) : (
                <>
                  <div style={{ marginBottom: "1rem" }}>
                    <div style={{ fontSize: "0.72rem", color: "var(--text-muted)", textTransform: "uppercase" }}>Inspected Target</div>
                    <div className="font-mono" style={{ fontWeight: 700, fontSize: "0.95rem", color: "var(--text-primary)", wordBreak: "break-all" }}>
                      {selectedBackupForAction?.fileName}
                    </div>
                  </div>

                  {/* Verification Grid */}
                  <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "0.6rem", marginBottom: "1.25rem" }}>
                    <div style={{ padding: "0.75rem", borderRadius: "0.45rem", background: "rgba(255,255,255,0.02)", border: "1px solid var(--border-subtle)" }}>
                      <div style={{ fontSize: "0.7rem", color: "var(--text-muted)" }}>SQLite Integrity Check</div>
                      <div style={{ fontWeight: 700, fontSize: "0.85rem", color: validationReport.integrityCheckPassed ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                        {validationReport.integrityCheckPassed ? "✓ MATCHED & INTACT" : "✗ CORRUPTED"}
                      </div>
                    </div>

                    <div style={{ padding: "0.75rem", borderRadius: "0.45rem", background: "rgba(255,255,255,0.02)", border: "1px solid var(--border-subtle)" }}>
                      <div style={{ fontSize: "0.7rem", color: "var(--text-muted)" }}>Foreign Key Constraints</div>
                      <div style={{ fontWeight: 700, fontSize: "0.85rem", color: validationReport.foreignKeyCheckPassed ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                        {validationReport.foreignKeyCheckPassed ? "✓ CONSTRAINTS SATISFIED" : "✗ ORPHANS DETECTED"}
                      </div>
                    </div>

                    <div style={{ padding: "0.75rem", borderRadius: "0.45rem", background: "rgba(255,255,255,0.02)", border: "1px solid var(--border-subtle)" }}>
                      <div style={{ fontSize: "0.7rem", color: "var(--text-muted)" }}>Foundational Schema Tables</div>
                      <div style={{ fontWeight: 700, fontSize: "0.85rem", color: validationReport.schemaTablesPassed ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                        {validationReport.schemaTablesPassed ? "✓ ALL TABLES VERIFIED" : "✗ MISSING CORE TABLES"}
                      </div>
                    </div>

                    <div style={{ padding: "0.75rem", borderRadius: "0.45rem", background: "rgba(255,255,255,0.02)", border: "1px solid var(--border-subtle)" }}>
                      <div style={{ fontSize: "0.7rem", color: "var(--text-muted)" }}>Compatibility & Invariants</div>
                      <div style={{ fontWeight: 700, fontSize: "0.85rem", color: validationReport.compatibilityStatus === "COMPATIBLE" ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                        {validationReport.compatibilityStatus === "COMPATIBLE" ? "✓ FULLY COMPATIBLE" : "✗ INCOMPATIBLE"}
                      </div>
                    </div>
                  </div>

                  {/* Tables Found List */}
                  {validationReport.manifest?.tableCounts && (
                    <div style={{ marginBottom: "1rem" }}>
                      <div style={{ fontSize: "0.75rem", fontWeight: 600, color: "var(--text-secondary)", marginBottom: "0.4rem" }}>
                        Archive Record Breakdown:
                      </div>
                      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(140px, 1fr))", gap: "0.4rem" }}>
                        {Object.entries(validationReport.manifest.tableCounts).map(([tbl, cnt]) => (
                          <div key={tbl} style={{ padding: "0.4rem 0.6rem", background: "#F1F5F9", border: "1px solid var(--border-subtle)", borderRadius: "0.3rem", fontSize: "0.72rem" }}>
                            <span style={{ color: "var(--text-muted)" }}>{tbl}:</span>{" "}
                            <strong className="font-mono" style={{ color: "var(--text-primary)" }}>{cnt}</strong>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {validationReport.errors.length > 0 && (
                    <div className="alert-box-error" style={{ fontSize: "0.78rem", color: "var(--accent-rose)", background: "rgba(244,63,94,0.1)", padding: "0.6rem", borderRadius: "0.4rem" }}>
                      {validationReport.errors.map((err, i) => (
                        <div key={i}>• {err}</div>
                      ))}
                    </div>
                  )}
                </>
              )}
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setShowValidationModal(false)}
              >
                Close
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* BUILD 12: AUTHORITATIVE DATABASE RESTORE MODAL (WITH SAFETY GUARD) */}
      {/* ======================================================================================== */}
      {showRestoreModal && restoreCandidate && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "620px" }}>
            <div className="modal-header">
              <h3 className="modal-title" style={{ color: "var(--accent-rose)" }}>
                Authoritative Database Restoration
              </h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => {
                  setShowRestoreModal(false);
                  setRestoreCandidate(null);
                  setRestoreConfirmedCheck(false);
                }}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              {/* Target Snapshot Details */}
              <div style={{ padding: "0.85rem", background: "#F8FAFC", borderRadius: "0.5rem", border: "1px solid var(--border-subtle)", marginBottom: "1rem" }}>
                <div style={{ display: "flex", justifyContent: "space-between", marginBottom: "0.25rem" }}>
                  <span style={{ fontSize: "0.72rem", color: "var(--text-muted)" }}>RESTORING SNAPSHOT:</span>
                  <span className="font-mono" style={{ fontSize: "0.75rem", color: "var(--accent-cyan)" }}>
                    {restoreCandidate.backupType}
                  </span>
                </div>
                <div className="font-mono" style={{ fontWeight: 700, fontSize: "0.95rem", color: "var(--text-primary)", marginBottom: "0.25rem", wordBreak: "break-all" }}>
                  {restoreCandidate.fileName}
                </div>
                <div style={{ fontSize: "0.75rem", color: "var(--text-muted)" }}>
                  Captured: {formatBackupTimestamp(restoreCandidate.createdAt)} • {restoreCandidate.totalRecords} total records
                </div>
              </div>

              {/* Requirement 8: Pre-Restore Integrity Checklist */}
              <div style={{ marginBottom: "1rem" }}>
                <div style={{ fontSize: "0.75rem", fontWeight: 600, color: "var(--text-secondary)", marginBottom: "0.4rem" }}>
                  Pre-Flight Sandbox Validation:
                </div>
                {loadingRestoreValidation ? (
                  <div style={{ padding: "0.75rem", textAlign: "center", color: "var(--text-muted)", fontSize: "0.8rem" }}>
                    Validating SHA-256 checksum and foreign key invariants...
                  </div>
                ) : restoreValidationReport ? (
                  <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "0.5rem" }}>
                    <div style={{ padding: "0.5rem 0.75rem", borderRadius: "0.4rem", background: "#F8FAFC", border: "1px solid var(--border-subtle)", fontSize: "0.75rem" }}>
                      <span style={{ color: "var(--text-muted)" }}>Validation Status: </span>
                      <strong style={{ color: restoreValidationReport.isValid ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                        {restoreValidationReport.isValid ? "VALID" : "INVALID"}
                      </strong>
                    </div>
                    <div style={{ padding: "0.5rem 0.75rem", borderRadius: "0.4rem", background: "#F8FAFC", border: "1px solid var(--border-subtle)", fontSize: "0.75rem" }}>
                      <span style={{ color: "var(--text-muted)" }}>Integrity / Checksum: </span>
                      <strong style={{ color: restoreValidationReport.integrityCheckPassed ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                        {restoreValidationReport.integrityCheckPassed ? "PASSED" : "FAILED"}
                      </strong>
                    </div>
                    <div style={{ padding: "0.5rem 0.75rem", borderRadius: "0.4rem", background: "#F8FAFC", border: "1px solid var(--border-subtle)", fontSize: "0.75rem" }}>
                      <span style={{ color: "var(--text-muted)" }}>Foreign-Key Check: </span>
                      <strong style={{ color: restoreValidationReport.foreignKeyCheckPassed ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                        {restoreValidationReport.foreignKeyCheckPassed ? "PASSED" : "FAILED"}
                      </strong>
                    </div>
                    <div style={{ padding: "0.5rem 0.75rem", borderRadius: "0.4rem", background: "#F8FAFC", border: "1px solid var(--border-subtle)", fontSize: "0.75rem" }}>
                      <span style={{ color: "var(--text-muted)" }}>Compatibility: </span>
                      <strong style={{ color: restoreValidationReport.compatibilityStatus === "COMPATIBLE" ? "var(--accent-emerald)" : "var(--accent-rose)" }}>
                        {restoreValidationReport.compatibilityStatus}
                      </strong>
                    </div>
                  </div>
                ) : null}
              </div>

              {/* Requirement 8: Warning that restore replaces current business data */}
              <div
                style={{
                  padding: "0.85rem",
                  borderRadius: "0.5rem",
                  background: "#FEF2F2",
                  border: "1px solid #FECACA",
                  marginBottom: "1rem",
                }}
              >
                <div style={{ fontWeight: 700, fontSize: "0.82rem", color: "#DC2626", marginBottom: "0.3rem" }}>
                  ⚠️ Critical Warning: Current Business Data Will Be Replaced
                </div>
                <div style={{ fontSize: "0.75rem", color: "#991B1B", lineHeight: 1.5 }}>
                  Restoring will atomically replace active SQLite database pages with the snapshot state. Transactions, sales, inventory adjustments, or khata payments recorded after this snapshot was created will be overwritten.
                </div>
                <div style={{ fontSize: "0.72rem", color: "var(--text-muted)", marginTop: "0.4rem" }}>
                  (The engine automatically retains a rollback checkpoint and rolls back immediately if post-replacement verification fails.)
                </div>
              </div>

              {/* Requirement 8: Explicit Confirmation Checkbox */}
              <label
                style={{
                  display: "flex",
                  alignItems: "flex-start",
                  gap: "0.6rem",
                  padding: "0.65rem 0.8rem",
                  borderRadius: "0.45rem",
                  background: "#F8FAFC",
                  border: "1px solid var(--border-subtle)",
                  cursor: "pointer",
                  fontSize: "0.78rem",
                  color: "var(--text-primary)",
                }}
              >
                <input
                  type="checkbox"
                  checked={restoreConfirmedCheck}
                  onChange={(e) => setRestoreConfirmedCheck(e.target.checked)}
                  style={{ marginTop: "0.15rem" }}
                />
                <span style={{ minWidth: 0, overflowWrap: "anywhere" }}>
                  I explicitly authorize the replacement of the current store database with the <strong style={{ wordBreak: "break-all" }}>{restoreCandidate.fileName}</strong> snapshot.
                </span>
              </label>
            </div>

            {/* Requirement 8: Cancellation with zero side effects */}
            <div className="modal-footer" style={{ flexWrap: "wrap", gap: "0.6rem" }}>
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => {
                  setShowRestoreModal(false);
                  setRestoreCandidate(null);
                  setRestoreConfirmedCheck(false);
                }}
                disabled={restoringBackup}
              >
                Cancel (Zero Side Effects)
              </button>
              <button
                type="button"
                className="btn"
                style={{
                  background: restoreConfirmedCheck && restoreValidationReport?.isValid ? "#ef4444" : "rgba(239, 68, 68, 0.4)",
                  color: "#fff",
                  fontWeight: 700,
                  padding: "0.55rem 1rem",
                  borderRadius: "0.45rem",
                  cursor: restoreConfirmedCheck && restoreValidationReport?.isValid ? "pointer" : "not-allowed",
                }}
                onClick={() => void handleExecuteRestore()}
                disabled={!restoreConfirmedCheck || !restoreValidationReport?.isValid || restoringBackup}
              >
                {restoringBackup ? "Restoring Database Pages..." : "Execute Authoritative Restore"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* BUILD 16: EDIT BUSINESS PROFILE MODAL (ADMIN ONLY)                                      */}
      {/* ======================================================================================== */}
      {showEditProfileModal && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: 460 }}>
            <div className="modal-header">
              <div>
                <h3 className="modal-title">Edit Business Profile</h3>
                <p className="modal-desc">Update authoritative store details in SQLite.</p>
              </div>
              <button
                type="button"
                className="btn-modal-close"
                aria-label="Close modal"
                onClick={() => setShowEditProfileModal(false)}
                disabled={savingBizProfile}
              >
                ✕
              </button>
            </div>

            <form onSubmit={handleSaveBusinessProfile}>
              <div className="modal-body">
                {bizProfileError && (
                  <div className="onboarding-error-alert" style={{ margin: 0 }}>
                    <span>⚠️</span>
                    <span>{bizProfileError}</span>
                  </div>
                )}

                <div className="onboarding-field">
                  <label htmlFor="modal-biz-name">Shop / Business Name</label>
                  <input
                    id="modal-biz-name"
                    type="text"
                    value={bizName}
                    onChange={(e) => setBizName(e.target.value)}
                    placeholder="Shop / Business Name"
                    disabled={savingBizProfile}
                  />
                </div>

                <div className="onboarding-field">
                  <label htmlFor="modal-biz-phone">Phone Number</label>
                  <input
                    id="modal-biz-phone"
                    type="text"
                    value={bizPhone}
                    onChange={(e) => setBizPhone(e.target.value)}
                    placeholder="Phone Number"
                    disabled={savingBizProfile}
                  />
                </div>

                <div className="onboarding-field">
                  <label htmlFor="modal-biz-address">Address</label>
                  <input
                    id="modal-biz-address"
                    type="text"
                    value={bizAddress}
                    onChange={(e) => setBizAddress(e.target.value)}
                    placeholder="Address"
                    disabled={savingBizProfile}
                  />
                </div>
              </div>

              <div className="modal-footer">
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => setShowEditProfileModal(false)}
                  disabled={savingBizProfile}
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  className="btn btn-primary"
                  disabled={savingBizProfile}
                >
                  {savingBizProfile ? "Saving..." : "Save Changes"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* ADD PRODUCTS MULTI-ROW DRAFT BATCH MODAL */}
      {/* ======================================================================================== */}
      {showAddProductsModal && (
        <div className="modal-backdrop">
          <div className="modal-card draft-batch-modal">
            <div className="modal-header">
              <div>
                <h3 className="modal-title">Add Products (Multi-Row Draft Creator)</h3>
                <p style={{ margin: 0, color: "var(--text-secondary)", fontSize: "0.78rem" }}>
                  Enter one or more product drafts. All items are committed atomically when confirmed.
                </p>
              </div>
              <button
                type="button"
                className="btn-modal-close"
                aria-label="Close modal"
                onClick={() => {
                  if (!submittingBatch) setShowAddProductsModal(false);
                }}
                disabled={submittingBatch}
              >
                ✕
              </button>
            </div>

            <div className="draft-table-wrapper">
              <table className="draft-products-table">
                <thead>
                  <tr>
                    <th style={{ width: "25px" }}>#</th>
                    <th style={{ width: "22%" }}>Product Name *</th>
                    <th style={{ width: "13%" }}>Type</th>
                    <th style={{ width: "16%" }}>Unit *</th>
                    <th style={{ width: "15%" }}>Barcode</th>
                    <th style={{ width: "11%" }}>Cost (₹)</th>
                    <th style={{ width: "11%" }}>Sell (₹)</th>
                    <th style={{ width: "11%" }}>Initial Qty</th>
                    <th style={{ width: "11%" }}>Min Stock</th>
                    <th style={{ width: "30px" }}></th>
                  </tr>
                </thead>
                <tbody>
                  {draftRows.map((row, idx) => (
                    <tr key={row.id}>
                      <td className="draft-row-index-cell" style={{ color: "var(--text-muted)", fontSize: "0.75rem", paddingTop: "0.6rem" }}>
                        {idx + 1}
                      </td>
                      <td data-label="Product Name *">
                        <input
                          type="text"
                          className="draft-input"
                          placeholder="e.g. Basmati Rice 5kg"
                          value={row.name}
                          onChange={(e) => {
                            const val = e.target.value;
                            setDraftRows((prev) =>
                              prev.map((r) => (r.id === row.id ? { ...r, name: val } : r))
                            );
                          }}
                          disabled={submittingBatch}
                        />
                      </td>
                      <td data-label="Type">
                        <select
                          className="draft-select"
                          value={row.productType}
                          onChange={(e) => {
                            const val = e.target.value as "PACKAGED" | "LOOSE";
                            setDraftRows((prev) =>
                              prev.map((r) =>
                                r.id === row.id
                                  ? {
                                    ...r,
                                    productType: val,
                                    unit: val === "LOOSE" && r.unit === "pcs" ? "kg" : r.unit,
                                  }
                                  : r
                              )
                            );
                          }}
                          disabled={submittingBatch}
                        >
                          <option value="PACKAGED">PACKAGED</option>
                          <option value="LOOSE">LOOSE</option>
                        </select>
                      </td>
                      <td data-label="Unit *">
                        <input
                          type="text"
                          className="draft-input"
                          placeholder="Unit (e.g. pcs, kg)"
                          value={row.unit}
                          onChange={(e) => {
                            const val = e.target.value;
                            setDraftRows((prev) =>
                              prev.map((r) => (r.id === row.id ? { ...r, unit: val } : r))
                            );
                          }}
                          disabled={submittingBatch}
                        />
                        <div className="unit-presets" style={{ marginTop: "3px" }}>
                          {["packet", "kg", "litre", "pcs"].map((u) => (
                            <button
                              key={u}
                              type="button"
                              className="unit-preset-btn"
                              onClick={() => {
                                setDraftRows((prev) =>
                                  prev.map((r) => (r.id === row.id ? { ...r, unit: u } : r))
                                );
                              }}
                              disabled={submittingBatch}
                            >
                              {u}
                            </button>
                          ))}
                        </div>
                      </td>
                      <td data-label="Barcode">
                        <input
                          type="text"
                          className="draft-input mono-input"
                          placeholder="Barcode (optional)"
                          value={row.barcode}
                          onChange={(e) => {
                            const val = e.target.value;
                            setDraftRows((prev) =>
                              prev.map((r) => (r.id === row.id ? { ...r, barcode: val } : r))
                            );
                          }}
                          disabled={submittingBatch}
                        />
                      </td>
                      <td data-label="Cost (₹)">
                        <input
                          type="number"
                          step="0.01"
                          min="0"
                          className="draft-input mono-input"
                          placeholder="0.00"
                          value={row.costPriceRupees}
                          onChange={(e) => {
                            const val = e.target.value;
                            setDraftRows((prev) =>
                              prev.map((r) => (r.id === row.id ? { ...r, costPriceRupees: val } : r))
                            );
                          }}
                          disabled={submittingBatch}
                        />
                      </td>
                      <td data-label="Sell (₹)">
                        <input
                          type="number"
                          step="0.01"
                          min="0"
                          className="draft-input mono-input"
                          placeholder="0.00"
                          value={row.sellingPriceRupees}
                          onChange={(e) => {
                            const val = e.target.value;
                            setDraftRows((prev) =>
                              prev.map((r) => (r.id === row.id ? { ...r, sellingPriceRupees: val } : r))
                            );
                          }}
                          disabled={submittingBatch}
                        />
                      </td>
                      <td data-label="Initial Qty">
                        <input
                          type="number"
                          step={row.productType === "LOOSE" ? "0.001" : "1"}
                          min="0"
                          className="draft-input mono-input"
                          placeholder="0"
                          value={row.initialStock}
                          onChange={(e) => {
                            const val = e.target.value;
                            setDraftRows((prev) =>
                              prev.map((r) => (r.id === row.id ? { ...r, initialStock: val } : r))
                            );
                          }}
                          disabled={submittingBatch}
                        />
                      </td>
                      <td data-label="Min Stock">
                        <input
                          type="number"
                          step={row.productType === "LOOSE" ? "0.001" : "1"}
                          min="0"
                          className="draft-input mono-input"
                          placeholder="0"
                          value={row.minStockLevel}
                          onChange={(e) => {
                            const val = e.target.value;
                            setDraftRows((prev) =>
                              prev.map((r) => (r.id === row.id ? { ...r, minStockLevel: val } : r))
                            );
                          }}
                          disabled={submittingBatch}
                        />
                      </td>
                      <td className="draft-row-remove-cell" style={{ textAlign: "center" }}>
                        <button
                          type="button"
                          className="draft-delete-row-btn"
                          title="Remove Row"
                          onClick={() => {
                            if (draftRows.length > 1) {
                              setDraftRows((prev) => prev.filter((r) => r.id !== row.id));
                            }
                          }}
                          disabled={draftRows.length <= 1 || submittingBatch}
                        >
                          ×
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>

            <div className="draft-modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setDraftRows((prev) => [...prev, createEmptyDraftRow()])}
                disabled={submittingBatch}
              >
                + Add Row
              </button>

              <div style={{ display: "flex", gap: "0.6rem" }}>
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => setShowAddProductsModal(false)}
                  disabled={submittingBatch}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => void handleConfirmBatch()}
                  disabled={submittingBatch}
                >
                  {submittingBatch ? "Committing..." : `Confirm All (${draftRows.length})`}
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* PRODUCT DETAILS & EDIT MODAL */}
      {/* ======================================================================================== */}
      {selectedProduct && (
        <div className="modal-backdrop">
          <div className="modal-card product-detail-modal">
            <div className="modal-header">
              <div>
                <h3 className="modal-title">
                  {isEditingProduct ? "Edit Product Reference" : "Product Details"}
                </h3>
                <p style={{ margin: 0, color: "var(--text-secondary)", fontSize: "0.78rem" }}>
                  {isEditingProduct
                    ? "Update reference pricing, name, unit, and threshold"
                    : "Comprehensive SKU inventory and pricing specification"}
                </p>
              </div>
              <button
                type="button"
                className="btn-modal-close"
                aria-label="Close modal"
                onClick={() => {
                  if (!savingProductEdit) setSelectedProduct(null);
                }}
                disabled={savingProductEdit}
              >
                ✕
              </button>
            </div>

            <div className="product-detail-body">
              {/* Product Hero Box */}
              <div className="detail-hero-box">
                <div>
                  <div className="detail-product-name">{selectedProduct.name}</div>
                  <div className="detail-id-text">ID: {selectedProduct.id}</div>
                </div>
                <div>
                  <span
                    className={`stock-badge ${selectedProduct.stockStatus === "NORMAL"
                      ? "badge-normal"
                      : selectedProduct.stockStatus === "LOW_STOCK"
                        ? "badge-low"
                        : "badge-out"
                      }`}
                  >
                    {selectedProduct.stockStatus}
                  </span>
                </div>
              </div>

              {/* CRITICAL: Stock Immutability & Lock Notice */}
              <div className="stock-lock-notice">
                <span className="lock-icon">🔒</span>
                <div>
                  <div className="stock-lock-title">Stock Immutability Enforced</div>
                  <div className="stock-lock-desc">
                    Current stock is strictly read-only. Stock is updated only through Purchases, Sales, Returns, and Stock Corrections.
                  </div>
                </div>
              </div>

              {/* Form / Details Grid */}
              <div className="detail-fields-grid">
                {/* Product Name */}
                <div className="detail-field">
                  <label>Product Name</label>
                  {isEditingProduct ? (
                    <input
                      type="text"
                      className="form-input"
                      value={editForm.name}
                      onChange={(e) => setEditForm({ ...editForm, name: e.target.value })}
                      disabled={savingProductEdit}
                    />
                  ) : (
                    <div className="detail-readonly-val">{selectedProduct.name}</div>
                  )}
                </div>

                {/* Product Type (Read-Only) */}
                <div className="detail-field">
                  <label>Product Type</label>
                  <div className="detail-readonly-val">
                    <span className={`type-pill ${selectedProduct.productType === "PACKAGED" ? "pill-packaged" : "pill-loose"}`}>
                      {selectedProduct.productType}
                    </span>
                  </div>
                </div>

                {/* Unit */}
                <div className="detail-field">
                  <label>Unit</label>
                  {isEditingProduct ? (
                    <input
                      type="text"
                      className="form-input"
                      value={editForm.unit}
                      onChange={(e) => setEditForm({ ...editForm, unit: e.target.value })}
                      disabled={savingProductEdit}
                    />
                  ) : (
                    <div className="detail-readonly-val">{formatProductUnitCell(selectedProduct.unit)}</div>
                  )}
                </div>

                {/* Barcode */}
                <div className="detail-field">
                  <label>Barcode</label>
                  {isEditingProduct ? (
                    <input
                      type="text"
                      className="form-input mono-input"
                      placeholder="Optional barcode"
                      value={editForm.barcode}
                      onChange={(e) => setEditForm({ ...editForm, barcode: e.target.value })}
                      disabled={savingProductEdit}
                    />
                  ) : (
                    <div className="detail-readonly-val mono-val">
                      {selectedProduct.barcode || "None"}
                    </div>
                  )}
                </div>

                {/* Cost Price */}
                <div className="detail-field">
                  <label>Cost Price (₹)</label>
                  {isEditingProduct ? (
                    <div className="input-rupee-group">
                      <span>₹</span>
                      <input
                        type="number"
                        step="0.01"
                        min="0"
                        className="form-input mono-input"
                        value={editForm.costPriceRupees}
                        onChange={(e) => setEditForm({ ...editForm, costPriceRupees: e.target.value })}
                        disabled={savingProductEdit}
                      />
                    </div>
                  ) : (
                    <div className="detail-readonly-val mono-val">
                      {formatCurrencyInr(selectedProduct.costPriceCents)}
                    </div>
                  )}
                </div>

                {/* Selling Price */}
                <div className="detail-field">
                  <label>Selling Price (₹)</label>
                  {isEditingProduct ? (
                    <div className="input-rupee-group">
                      <span>₹</span>
                      <input
                        type="number"
                        step="0.01"
                        min="0"
                        className="form-input mono-input"
                        value={editForm.sellingPriceRupees}
                        onChange={(e) => setEditForm({ ...editForm, sellingPriceRupees: e.target.value })}
                        disabled={savingProductEdit}
                      />
                    </div>
                  ) : (
                    <div className="detail-readonly-val mono-val" style={{ color: "var(--accent-cyan)", fontWeight: 600 }}>
                      {formatCurrencyInr(selectedProduct.sellingPriceCents)}
                    </div>
                  )}
                </div>

                {/* Current Stock (ALWAYS READ-ONLY LOCKED) */}
                <div className="detail-field">
                  <label>Current Stock (Locked)</label>
                  <div className="detail-readonly-val locked-stock-val">
                    {formatCatalogStockValue(
                      selectedProduct.currentStockMillie,
                      selectedProduct.productType,
                      selectedProduct.unit
                    )}{" "}
                    🔒
                  </div>
                </div>

                {/* Minimum Stock Level */}
                <div className="detail-field">
                  <label>Minimum Stock Level</label>
                  {isEditingProduct ? (
                    <input
                      type="number"
                      step={selectedProduct.productType === "LOOSE" ? "0.001" : "1"}
                      min="0"
                      className="form-input mono-input"
                      value={editForm.minStockLevel}
                      onChange={(e) => setEditForm({ ...editForm, minStockLevel: e.target.value })}
                      disabled={savingProductEdit}
                    />
                  ) : (
                    <div className="detail-readonly-val mono-val">
                      {formatCatalogStockValue(
                        selectedProduct.minStockLevelMillie,
                        selectedProduct.productType,
                        selectedProduct.unit
                      )}
                    </div>
                  )}
                </div>
              </div>
            </div>

            <div className="modal-footer" style={{ marginTop: "1rem" }}>
              {isEditingProduct ? (
                <>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={() => setIsEditingProduct(false)}
                    disabled={savingProductEdit}
                  >
                    Cancel Edit
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={() => void handleSaveProductEdit()}
                    disabled={savingProductEdit}
                  >
                    {savingProductEdit ? "Saving..." : "Save Product"}
                  </button>
                </>
              ) : (
                <>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={() => setSelectedProduct(null)}
                  >
                    Close
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={() => {
                      setEditForm({
                        name: selectedProduct.name,
                        unit: selectedProduct.unit,
                        barcode: selectedProduct.barcode || "",
                        costPriceRupees: (selectedProduct.costPriceCents / 100).toFixed(2),
                        sellingPriceRupees: (selectedProduct.sellingPriceCents / 100).toFixed(2),
                        minStockLevel: (selectedProduct.minStockLevelMillie / 1000).toString(),
                      });
                      setIsEditingProduct(true);
                    }}
                  >
                    Edit Product
                  </button>
                </>
              )}
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 8. MODALS: ADD EMPLOYEE */}
      {/* ======================================================================================== */}
      {showAddEmployeeModal && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "440px" }}>
            <div className="modal-header">
              <h3 className="modal-title">Register Employee Account</h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => setShowAddEmployeeModal(false)}
              >
                &times;
              </button>
            </div>

            <form onSubmit={handleAddEmployeeSubmit}>
              <div className="modal-body" style={{ display: "flex", flexDirection: "column", gap: "0.85rem" }}>
                {addEmployeeError && (
                  <div className="onboarding-error-alert" style={{ margin: 0, padding: "0.6rem 0.8rem", fontSize: "0.8rem" }}>
                    <span>⚠️</span>
                    <span>{addEmployeeError}</span>
                  </div>
                )}
                <div className="form-group">
                  <label className="field-label">Username *</label>
                  <input
                    type="text"
                    required
                    placeholder="e.g. cashier_rahul"
                    value={newEmployeeUsername}
                    onChange={(e) => setNewEmployeeUsername(e.target.value)}
                    className="input-field"
                    autoFocus
                  />
                  <span style={{ fontSize: "0.7rem", color: "var(--text-muted)", marginTop: "0.2rem", display: "block" }}>
                    Unique login username for staff sign-in.
                  </span>
                </div>
                <div className="form-group">
                  <label className="field-label">Password *</label>
                  <input
                    type="password"
                    required
                    placeholder="Minimum 6 characters"
                    value={newEmployeePassword}
                    onChange={(e) => setNewEmployeePassword(e.target.value)}
                    className="input-field"
                  />
                </div>
                <div className="form-group">
                  <label className="field-label">Confirm Password *</label>
                  <input
                    type="password"
                    required
                    placeholder="Repeat password"
                    value={newEmployeeConfirmPassword}
                    onChange={(e) => setNewEmployeeConfirmPassword(e.target.value)}
                    className="input-field"
                  />
                </div>
              </div>

              <div className="modal-footer" style={{ display: "flex", justifyContent: "flex-end", gap: "0.6rem" }}>
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => setShowAddEmployeeModal(false)}
                  disabled={addEmployeeLoading}
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  className="btn btn-primary"
                  disabled={addEmployeeLoading}
                >
                  {addEmployeeLoading ? "Registering..." : "Create Employee"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* 9. MODALS: CONFIRM DISABLE EMPLOYEE */}
      {/* ======================================================================================== */}
      {deactivatingEmployee && (
        <div className="modal-backdrop">
          <div className="modal-card" style={{ maxWidth: "440px" }}>
            <div className="modal-header">
              <h3 className="modal-title" style={{ color: "#DC2626" }}>
                Suspend Employee Access?
              </h3>
              <button
                type="button"
                className="modal-close"
                onClick={() => setDeactivatingEmployee(null)}
              >
                &times;
              </button>
            </div>

            <div className="modal-body">
              <p style={{ margin: "0 0 0.75rem 0", fontSize: "0.85rem", color: "var(--text-primary)", lineHeight: 1.4 }}>
                Are you sure you want to disable <strong>{deactivatingEmployee.username}</strong>?
              </p>
              <div
                style={{
                  background: "rgba(239, 68, 68, 0.08)",
                  border: "1px solid rgba(239, 68, 68, 0.25)",
                  borderRadius: "0.4rem",
                  padding: "0.75rem",
                  fontSize: "0.78rem",
                  color: "var(--text-secondary)",
                }}
              >
                ⚠️ The user will immediately be prevented from signing in. All historical audit logs and past sales remain preserved. You can re-enable this account at any time.
              </div>
            </div>

            <div className="modal-footer" style={{ display: "flex", justifyContent: "flex-end", gap: "0.6rem" }}>
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setDeactivatingEmployee(null)}
                disabled={deactivateLoading}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn"
                style={{
                  background: "rgba(239, 68, 68, 0.9)",
                  color: "#fff",
                  fontWeight: 600,
                  border: "none",
                }}
                disabled={deactivateLoading}
                onClick={() => void handleConfirmDeactivate()}
              >
                {deactivateLoading ? "Suspending..." : "Yes, Disable Account"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ======================================================================================== */}
      {/* PACKAGE C / FEATURE 3: 11 PM DAILY REPORT MODAL */}
      {/* ======================================================================================== */}
      {showDailyReportModal && (() => {
        const todayKey = toLocalDateKey(new Date());
        const prevDayKey = shiftLocalDateKey(todayKey, -1);
        const formatMoney = (cents: number | null | undefined) =>
          `₹${((cents ?? 0) / 100).toLocaleString("en-IN", {
            minimumFractionDigits: 2,
            maximumFractionDigits: 2,
          })}`;
        const completedSalesCount = dailyReportData?.completedSalesCount ?? 0;
        const customerReturnsCount = dailyReportData?.customerReturnsCount ?? 0;
        const customerReturnsCents = dailyReportData?.customerReturnsCents ?? 0;
        const customerRefundsCents = dailyReportData?.customerRefundsCents ?? 0;
        const netSalesCents =
          dailyReportData?.netSalesCents ??
          (dailyReportData ? dailyReportData.totalSellingCents - customerReturnsCents : 0);
        const cashReceivedCents = dailyReportData?.cashReceivedCents ?? 0;
        const upiReceivedCents = dailyReportData?.upiReceivedCents ?? 0;
        const bankCardReceivedCents = dailyReportData?.bankCardReceivedCents ?? 0;
        const otherPaymentsCents = dailyReportData?.otherPaymentsCents ?? 0;
        const totalCollectedCents =
          dailyReportData?.totalCollectedCents ?? dailyReportData?.paidAmountCents ?? 0;
        const creditSettlementsCollectedCents = dailyReportData?.creditSettlementsCollectedCents ?? 0;
        const isEmptyDay =
          dailyReportData != null && completedSalesCount === 0 && customerReturnsCount === 0;

        return (
          <div className="modal-backdrop daily-summary-backdrop" id="daily-report-modal-backdrop">
            <div className="modal-dialog daily-summary-modal" id="daily-report-modal">
              {/* Modal Header */}
              <div className="daily-summary-header">
                <div className="daily-summary-header-title">
                  <div style={{ fontSize: "1.45rem", lineHeight: 1 }}>📊</div>
                  <div>
                    <h3 className="modal-title" style={{ margin: 0 }}>
                      Daily Sales Summary
                    </h3>
                    <p className="daily-summary-header-sub">
                      Confirmed Local SQLite Sales, Payments &amp; Returns • Read-Only
                    </p>
                  </div>
                </div>
                <button
                  id="close-daily-report-btn"
                  type="button"
                  className="btn-modal-close"
                  aria-label="Close Daily Sales Summary"
                  onClick={() => {
                    dailyReportRequestRef.current += 1;
                    setLoadingDailyReport(false);
                    setShowDailyReportModal(false);
                  }}
                >
                  &times;
                </button>
              </div>

              {/* Date Selection Bar */}
              <div className="daily-summary-toolbar">
                <div className="daily-summary-date-controls">
                  <label htmlFor="daily-report-date-input" className="daily-summary-date-label">
                    Business Date:
                  </label>
                  <button
                    id="daily-report-today-btn"
                    type="button"
                    className={`btn btn-secondary daily-summary-btn${dailyReportDate === todayKey ? " is-active" : ""}`}
                    disabled={loadingDailyReport}
                    onClick={() => navigateDailyReportDate(todayKey)}
                  >
                    Today
                  </button>
                  <button
                    id="daily-report-prev-day-btn"
                    type="button"
                    className={`btn btn-secondary daily-summary-btn${dailyReportDate === prevDayKey ? " is-active" : ""}`}
                    disabled={loadingDailyReport}
                    onClick={() => navigateDailyReportDate(prevDayKey)}
                  >
                    Previous Day
                  </button>
                  <button
                    id="daily-report-step-prev-btn"
                    type="button"
                    className="btn btn-secondary daily-summary-btn"
                    disabled={loadingDailyReport || !dailyReportDate}
                    title="Step 1 day backward"
                    onClick={() => navigateDailyReportDate(shiftLocalDateKey(dailyReportDate, -1))}
                  >
                    ◀
                  </button>
                  <input
                    id="daily-report-date-input"
                    type="date"
                    className="daily-summary-date-input"
                    value={dailyReportDate}
                    onChange={(e) => navigateDailyReportDate(e.target.value)}
                  />
                  <button
                    id="daily-report-step-next-btn"
                    type="button"
                    className="btn btn-secondary daily-summary-btn"
                    disabled={loadingDailyReport || !dailyReportDate}
                    title="Step 1 day forward"
                    onClick={() => navigateDailyReportDate(shiftLocalDateKey(dailyReportDate, 1))}
                  >
                    ▶
                  </button>
                  <button
                    type="button"
                    className="btn btn-secondary daily-summary-btn"
                    disabled={loadingDailyReport}
                    onClick={() => void fetchDailyReport(dailyReportDate)}
                  >
                    <span className={loadingDailyReport ? "spinner-inline" : ""}>↻</span> Refresh
                  </button>
                </div>
                <div className="daily-summary-badges">
                  <span className="build-badge">OFFLINE LOCAL SQLITE</span>
                  <span className="status-pill status-pill-sqlite">CONFIRMED ONLY</span>
                </div>
              </div>

              {/* Modal Body */}
              <div className="modal-body daily-summary-body">
                {dailyReportError && (
                  <div
                    className="onboarding-error-alert"
                    id="daily-report-error"
                    style={{
                      margin: 0,
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: "0.75rem",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: "0.5rem" }}>
                      <span>⚠️</span>
                      <span>{dailyReportError}</span>
                    </div>
                    <button
                      type="button"
                      className="btn btn-secondary daily-summary-btn"
                      onClick={() => void fetchDailyReport(dailyReportDate)}
                    >
                      Retry
                    </button>
                  </div>
                )}

                {loadingDailyReport && !dailyReportData && (
                  <div style={{ textAlign: "center", padding: "3rem 1rem", color: "var(--text-secondary)" }}>
                    <div className="spinner-inline" style={{ width: "24px", height: "24px", margin: "0 auto 1rem" }} />
                    Generating daily sales summary...
                  </div>
                )}

                {dailyReportData && (
                  <>
                    {isEmptyDay && (
                      <div className="daily-summary-empty-banner" id="daily-report-empty-banner">
                        <span>
                          No completed sales or customer returns recorded for <strong>{dailyReportData.reportDate}</strong>.
                        </span>
                        <span style={{ fontSize: "0.76rem", color: "var(--text-muted)" }}>
                          All counters below reflect zero activity for this date.
                        </span>
                      </div>
                    )}

                    {/* Section A: Sales Overview KPI Grid */}
                    <div className="daily-summary-kpi-grid">
                      <div className="daily-summary-kpi-card is-emerald" id="metric-selling-value">
                        <div className="daily-summary-kpi-top">
                          <span className="kpi-title">GROSS SALES</span>
                          <div className="kpi-icon-pill icon-emerald">💰</div>
                        </div>
                        <div className="daily-summary-kpi-val is-emerald">
                          {formatMoney(dailyReportData.totalSellingCents)}
                        </div>
                        <div className="daily-summary-kpi-meta">
                          {completedSalesCount} sale{completedSalesCount === 1 ? "" : "s"} • Avg bill{" "}
                          {formatMoney(dailyReportData.averageTransactionValueCents)}
                        </div>
                      </div>

                      <div className="daily-summary-kpi-card is-blue" id="metric-net-sales">
                        <div className="daily-summary-kpi-top">
                          <span className="kpi-title">NET SALES</span>
                          <div className="kpi-icon-pill icon-blue">🧾</div>
                        </div>
                        <div className="daily-summary-kpi-val">
                          {formatMoney(netSalesCents)}
                        </div>
                        <div className="daily-summary-kpi-meta">
                          Returns: {formatMoney(customerReturnsCents)} ({customerReturnsCount})
                        </div>
                      </div>

                      <div className="daily-summary-kpi-card is-slate" id="metric-items-sold">
                        <div className="daily-summary-kpi-top">
                          <span className="kpi-title">TOTAL QUANTITY SOLD</span>
                          <div className="kpi-icon-pill icon-emerald">📦</div>
                        </div>
                        <div className="daily-summary-kpi-val">
                          {dailyReportData.soldQuantitiesByUnit && dailyReportData.soldQuantitiesByUnit.length > 0
                            ? dailyReportData.soldQuantitiesByUnit
                                .map((u) => `${formatStockQuantity(u.quantityMillie)} ${u.unit}`)
                                .join(" • ")
                            : "0"}
                        </div>
                        <div className="daily-summary-kpi-meta">
                          Across {completedSalesCount} bill{completedSalesCount === 1 ? "" : "s"}
                        </div>
                      </div>

                      <div className="daily-summary-kpi-card is-blue" id="metric-gross-margin">
                        <div className="daily-summary-kpi-top">
                          <span className="kpi-title">GROSS MARGIN %</span>
                          <div className="kpi-icon-pill icon-blue">📈</div>
                        </div>
                        <div className="daily-summary-kpi-val is-blue">
                          {dailyReportData.hasReliableCost && dailyReportData.grossMarginPercentage != null
                            ? `${dailyReportData.grossMarginPercentage.toFixed(2)}%`
                            : "Unavailable"}
                        </div>
                        <div className="daily-summary-kpi-meta">
                          {dailyReportData.hasReliableCost
                            ? `Cost: ${formatMoney(dailyReportData.totalCostCents)} • Markup ${dailyReportData.markupPercentage.toFixed(1)}%`
                            : completedSalesCount === 0
                              ? "No sales for cost/margin"
                              : "Historical item cost unavailable"}
                        </div>
                      </div>
                    </div>

                    {/* Section B & C: Payment Overview + Returns & Net Sales */}
                    <div className="daily-summary-two-col">
                      {/* Payment Overview */}
                      <div className="daily-summary-card" id="daily-payment-overview">
                        <div className="daily-summary-card-header">
                          <h4 className="daily-summary-card-title">Payment Overview</h4>
                          <span style={{ fontSize: "0.78rem", fontWeight: 700, color: "var(--accent-emerald)", fontFamily: "var(--font-mono)" }}>
                            Collected: {formatMoney(totalCollectedCents)}
                          </span>
                        </div>
                        <div className="daily-summary-payment-grid">
                          <div className="daily-summary-stat-tile">
                            <div className="daily-summary-stat-label">Cash Received</div>
                            <div className="daily-summary-stat-value">{formatMoney(cashReceivedCents)}</div>
                          </div>
                          <div className="daily-summary-stat-tile">
                            <div className="daily-summary-stat-label">UPI Received</div>
                            <div className="daily-summary-stat-value">{formatMoney(upiReceivedCents)}</div>
                          </div>
                          <div className="daily-summary-stat-tile">
                            <div className="daily-summary-stat-label">Bank / Card Received</div>
                            <div className="daily-summary-stat-value">{formatMoney(bankCardReceivedCents)}</div>
                          </div>
                          <div className="daily-summary-stat-tile">
                            <div className="daily-summary-stat-label">Credit Sales (Khata)</div>
                            <div className="daily-summary-stat-value is-amber">
                              {formatMoney(dailyReportData.creditAmountCents)}
                            </div>
                          </div>
                        </div>
                        {otherPaymentsCents > 0 && (
                          <div className="daily-summary-note">
                            Other / Recorded Sale Payments:{" "}
                            <strong style={{ fontFamily: "var(--font-mono)" }}>{formatMoney(otherPaymentsCents)}</strong>
                          </div>
                        )}
                        {creditSettlementsCollectedCents > 0 && (
                          <div className="daily-summary-note">
                            Khata Settlements Collected Today:{" "}
                            <strong style={{ fontFamily: "var(--font-mono)" }}>
                              {formatMoney(creditSettlementsCollectedCents)}
                            </strong>{" "}
                            (tracked separately from day&apos;s sales)
                          </div>
                        )}
                      </div>

                      {/* Returns & Net Sales */}
                      <div className="daily-summary-card" id="daily-returns-overview">
                        <div className="daily-summary-card-header">
                          <h4 className="daily-summary-card-title">Returns &amp; Net Sales</h4>
                          <span style={{ fontSize: "0.72rem", color: "var(--text-muted)" }}>
                            Customer returns only
                          </span>
                        </div>
                        <div style={{ display: "flex", flexDirection: "column", gap: "0.5rem" }}>
                          <div className="daily-summary-stat-row">
                            <span style={{ color: "var(--text-secondary)" }}>
                              Customer Returns ({customerReturnsCount})
                            </span>
                            <strong style={{ fontFamily: "var(--font-mono)" }}>{formatMoney(customerReturnsCents)}</strong>
                          </div>
                          <div className="daily-summary-stat-row">
                            <span style={{ color: "var(--text-secondary)" }}>Refund Payouts Issued</span>
                            <strong style={{ fontFamily: "var(--font-mono)" }}>{formatMoney(customerRefundsCents)}</strong>
                          </div>
                          <div className="daily-summary-stat-row is-net">
                            <span style={{ fontWeight: 700, color: "var(--text-primary)" }}>Net Sales (Gross - Returns)</span>
                            <strong style={{ fontFamily: "var(--font-mono)", color: "var(--accent-emerald)" }}>
                              {formatMoney(netSalesCents)}
                            </strong>
                          </div>
                        </div>
                      </div>
                    </div>

                    {/* Accounting Invariant Validation Alert */}
                    <div
                      id="daily-report-invariant-badge"
                      className={`daily-summary-invariant ${dailyReportData.paidAmountCents + dailyReportData.creditAmountCents ===
                        dailyReportData.totalSellingCents
                        ? "is-ok"
                        : "is-warn"
                        }`}
                    >
                      <div style={{ display: "flex", alignItems: "center", gap: "0.5rem" }}>
                        <span>
                          {dailyReportData.paidAmountCents + dailyReportData.creditAmountCents ===
                            dailyReportData.totalSellingCents
                            ? "✓"
                            : "⚠️"}
                        </span>
                        <span style={{ fontWeight: 600 }}>
                          {dailyReportData.paidAmountCents + dailyReportData.creditAmountCents ===
                            dailyReportData.totalSellingCents
                            ? "Sales & Payment Split Balanced"
                            : "Accounting Invariant Discrepancy Detected"}
                        </span>
                      </div>
                      <div style={{ fontFamily: "var(--font-mono)", fontSize: "0.78rem" }}>
                        {formatMoney(dailyReportData.paidAmountCents)} + {formatMoney(dailyReportData.creditAmountCents)} =={" "}
                        {formatMoney(dailyReportData.totalSellingCents)}
                      </div>
                    </div>

                    {/* Section D: Top 5 Sold Products */}
                    <div className="daily-summary-card">
                      <div className="daily-summary-card-header">
                        <div>
                          <h4 className="daily-summary-card-title">
                            Top 5 Selling Products (Ranked by Quantity)
                          </h4>
                          <p className="daily-summary-card-sub">
                            Confirmed sales only • Margin = (Revenue - Cost) / Revenue
                          </p>
                        </div>
                        <span
                          className="tab-badge"
                          style={{ background: "#EFF6FF", color: "#1D4ED8", border: "1px solid #BFDBFE" }}
                        >
                          {dailyReportData.topSoldProducts.length} product
                          {dailyReportData.topSoldProducts.length === 1 ? "" : "s"}
                        </span>
                      </div>

                      {dailyReportData.topSoldProducts.length === 0 ? (
                        <div
                          style={{
                            textAlign: "center",
                            padding: "1.25rem",
                            color: "var(--text-secondary)",
                            fontSize: "0.85rem",
                          }}
                        >
                          No products were sold on {dailyReportData.reportDate}.
                        </div>
                      ) : (
                        <div className="daily-summary-table-wrap">
                          <table className="items-table daily-summary-table" id="daily-top-products-table">
                            <thead>
                              <tr>
                                <th className="center" style={{ width: "56px" }}>Rank</th>
                                <th>Product</th>
                                <th className="num">Qty Sold</th>
                                <th className="num">Selling Price</th>
                                <th className="num">Selling Value</th>
                                <th className="num">Margin %</th>
                              </tr>
                            </thead>
                            <tbody>
                              {dailyReportData.topSoldProducts.map((p, idx) => (
                                <tr key={p.productId}>
                                  <td
                                    className="center"
                                    style={{
                                      fontWeight: 700,
                                      color: idx === 0 ? "#D97706" : "var(--text-secondary)",
                                    }}
                                  >
                                    #{idx + 1}
                                  </td>
                                  <td className="product-name">{p.productName}</td>
                                  <td
                                    className="num"
                                    style={{
                                      fontFamily: "var(--font-mono)",
                                      fontWeight: 700,
                                      color: "var(--accent-blue)",
                                    }}
                                  >
                                    {formatStockWithUnit(p.quantitySoldMillie, p.unit)}
                                  </td>
                                  <td
                                    className="num"
                                    style={{
                                      fontFamily: "var(--font-mono)",
                                      color: "var(--text-secondary)",
                                    }}
                                  >
                                    {p.unitSellingPriceCents != null
                                      ? formatUnitPriceLabel(p.unitSellingPriceCents, p.unit)
                                      : "—"}
                                  </td>
                                  <td
                                    className="num"
                                    style={{
                                      fontFamily: "var(--font-mono)",
                                      fontWeight: 600,
                                    }}
                                  >
                                    {formatMoney(p.totalSellingCents)}
                                  </td>
                                  <td
                                    className="num"
                                    style={{
                                      fontFamily: "var(--font-mono)",
                                      fontWeight: 600,
                                      color:
                                        p.hasReliableCost && p.marginPercentage != null
                                          ? "var(--accent-emerald)"
                                          : "var(--text-muted)",
                                    }}
                                  >
                                    {p.hasReliableCost && p.marginPercentage != null
                                      ? `${p.marginPercentage.toFixed(1)}%`
                                      : "Unavailable"}
                                  </td>
                                </tr>
                              ))}
                            </tbody>
                          </table>
                        </div>
                      )}
                    </div>

                    {/* Credit Transactions Summary & Detail Inspection */}
                    <div className="daily-summary-card">
                      <div className="daily-summary-card-header">
                        <div>
                          <h4 className="daily-summary-card-title">
                            Credit Transactions ({dailyReportData.creditTransactionCount})
                          </h4>
                          <p className="daily-summary-card-sub">
                            Confirmed sales with credit balance • Total {formatMoney(dailyReportData.creditAmountCents)}
                          </p>
                        </div>
                        <button
                          id="toggle-credit-details-btn"
                          type="button"
                          className="btn btn-secondary daily-summary-btn"
                          onClick={() => setShowCreditDetailsView(!showCreditDetailsView)}
                        >
                          {showCreditDetailsView ? "Hide Details" : "View Details"}
                        </button>
                      </div>

                      {showCreditDetailsView && (
                        <div style={{ paddingTop: "0.35rem", borderTop: "1px solid var(--border-subtle)" }}>
                          {dailyReportData.creditTransactions.length === 0 ? (
                            <div
                              style={{
                                textAlign: "center",
                                padding: "1.1rem",
                                color: "var(--text-secondary)",
                                fontSize: "0.85rem",
                              }}
                            >
                              No credit transactions recorded on {dailyReportData.reportDate}.
                            </div>
                          ) : (
                            <div className="daily-summary-table-wrap">
                              <table className="items-table daily-summary-table" id="daily-credit-details-table">
                                <thead>
                                  <tr>
                                    <th>Sale #</th>
                                    <th>Customer</th>
                                    <th>Time</th>
                                    <th className="num">Credit Amount</th>
                                    <th className="num">Total Amount</th>
                                  </tr>
                                </thead>
                                <tbody>
                                  {dailyReportData.creditTransactions.map((tx) => (
                                    <tr key={tx.saleId}>
                                      <td style={{ fontFamily: "var(--font-mono)", fontWeight: 600, whiteSpace: "nowrap" }}>
                                        {tx.saleNumber}
                                      </td>
                                      <td className="product-name">{tx.customerName}</td>
                                      <td style={{ fontSize: "0.78rem", color: "var(--text-secondary)", whiteSpace: "nowrap" }}>
                                        {formatHistoryDateTime(tx.timestamp)}
                                      </td>
                                      <td
                                        className="num"
                                        style={{
                                          fontFamily: "var(--font-mono)",
                                          fontWeight: 700,
                                          color: "var(--accent-amber)",
                                        }}
                                      >
                                        {formatMoney(tx.creditAmountCents)}
                                      </td>
                                      <td
                                        className="num"
                                        style={{
                                          fontFamily: "var(--font-mono)",
                                          fontWeight: 600,
                                        }}
                                      >
                                        {formatMoney(tx.totalAmountCents)}
                                      </td>
                                    </tr>
                                  ))}
                                </tbody>
                              </table>
                            </div>
                          )}
                        </div>
                      )}
                    </div>
                  </>
                )}
              </div>

              {/* Modal Footer */}
              <div className="daily-summary-footer">
                <div style={{ fontSize: "0.75rem", color: "var(--text-muted)" }}>
                  Summary calculated on-demand from local SQLite transactions.
                </div>
                <button
                  type="button"
                  className="btn btn-secondary daily-summary-btn"
                  onClick={() => {
                    dailyReportRequestRef.current += 1;
                    setLoadingDailyReport(false);
                    setShowDailyReportModal(false);
                  }}
                >
                  Close
                </button>
              </div>
            </div>
          </div>
        );
      })()}
      {/* ======================================================================================== */}
      {/* 10. MODALS: WHATSAPP ORDERING HUB */}
      {/* ======================================================================================== */}
      <WhatsAppOrderingModal
        isOpen={isWhatsAppModalOpen}
        onClose={() => setIsWhatsAppModalOpen(false)}
        products={ordersFormData?.products || []}
        customers={ordersFormData?.customers || []}
        onOrderCreated={(orderId) => {
          setSelectedOrderId(orderId);
          void loadCustomerOrders();
          void loadOrderDetail(orderId);
          void loadNotifications();
        }}
        showNotification={showNotification}
        isAdmin={currentUser?.role === "ADMIN"}
      />

      {/* ======================================================================================== */}
      {/* 11. MODALS: ORDER NOTIFICATION CENTER (TASK 4) */}
      {/* ======================================================================================== */}
      <NotificationCenterModal
        isOpen={isNotificationCenterOpen}
        onClose={() => setIsNotificationCenterOpen(false)}
        notifications={orderNotifications}
        unreadCount={unreadNotificationsCount}
        onRefresh={loadNotifications}
        onNavigateToOrder={(orderId) => {
          setActiveTab("orders");
          setSelectedOrderId(orderId);
          void loadCustomerOrders();
          void loadOrderDetail(orderId);
        }}
        showNotification={showNotification}
      />
    </div>
  );
}

