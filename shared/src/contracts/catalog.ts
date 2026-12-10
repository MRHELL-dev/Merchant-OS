/**
 * Merchant OS - Product Catalog, Inventory Results, & Barcode Contracts
 */

import type { ProductType, StockStatus, BarcodeType } from "./common.js";

// --- BUILD 05: Products + Inventory Commands & Results ---

export interface CreateProductCommand {
  productId?: string | null;
  businessId: string;
  name: string;
  productType: ProductType;
  unit: string;
  barcode?: string | null;
  costPriceCents: number;
  sellingPriceCents: number;
  initialStock: number; // millie-units (scale 1000)
  minStockLevel: number; // millie-units (scale 1000)
}

export interface UpdateProductCommand {
  productId: string;
  businessId: string;
  name?: string | null;
  unit?: string | null;
  barcode?: string | null;
  costPriceCents?: number | null;
  sellingPriceCents?: number | null;
  minStockLevel?: number | null;
}

export interface BatchCreateProductCommand {
  businessId: string;
  products: CreateProductCommand[];
}

export interface RemapBarcodeCommand {
  businessId: string;
  barcode: string;
  newProductId: string;
}

export interface ProductResult {
  id: string;
  businessId: string;
  name: string;
  productType: ProductType;
  unit: string;
  costPriceCents: number;
  sellingPriceCents: number;
  minStockLevel: number;
  isActive: number;
  createdAt: string;
  updatedAt: string;
}

export interface InventoryResult {
  productId: string;
  currentQuantity: number;
  minStockLevel: number;
  stockStatus: StockStatus;
  lastUpdatedAt: string;
}

export interface ProductStockStatusResult {
  productId: string;
  productName: string;
  currentQuantity: number;
  minStockLevel: number;
  stockStatus: StockStatus;
}

export interface WeighingScaleMetadata {
  rawPayload: string;
  embeddedWeightMillieUnits?: number | null;
  embeddedPriceCents?: number | null;
}

export interface BarcodeResolutionResult {
  barcode: string;
  barcodeType: BarcodeType;
  productId: string;
  productName: string;
  productType: ProductType;
  unit: string;
  costPriceCents: number;
  sellingPriceCents: number;
  currentQuantity: number;
  weighingMetadata?: WeighingScaleMetadata | null;
}


// --- FEATURE 2: PRODUCT CATALOG CONTRACTS ---

export interface ProductCatalogItemDto {
  id: string;
  businessId: string;
  name: string;
  productType: ProductType;
  unit: string;
  costPriceCents: number;
  sellingPriceCents: number;
  currentStockMillie: number;
  minStockLevelMillie: number;
  stockStatus: StockStatus;
  barcode: string | null;
  barcodeType: BarcodeType | null;
  isActive: number;
  createdAt: string;
  updatedAt: string;
}

export interface CreateProductDraftInput {
  name: string;
  productType: ProductType;
  unit: string;
  barcode?: string | null;
  barcodeType?: BarcodeType | null;
  costPriceCents: number;
  sellingPriceCents: number;
  initialStockMillie: number;
  minStockLevelMillie: number;
}

export interface CreateProductsBatchInput {
  products: CreateProductDraftInput[];
}

export interface UpdateProductCatalogInput {
  productId: string;
  name?: string | null;
  unit?: string | null;
  barcode?: string | null;
  barcodeType?: BarcodeType | null;
  costPriceCents?: number | null;
  sellingPriceCents?: number | null;
  minStockLevelMillie?: number | null;
}

