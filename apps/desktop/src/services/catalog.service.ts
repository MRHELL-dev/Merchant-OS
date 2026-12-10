/**
 * Product Catalog & Inventory IPC Service
 * 
 * Provides typed operations for retrieving, creating, and updating products
 * in the local Merchant OS product catalog via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  ProductCatalogItemDto,
  CreateProductsBatchInput,
  CreateProductDraftInput,
  UpdateProductCatalogInput,
} from "@merchant-os/shared";

/**
 * Retrieves all active products in the catalog with current stock levels,
 * min stock thresholds, and stock status.
 * 
 * Maps to Tauri command: `get_catalog_products`
 */
export async function getCatalogProducts(): Promise<ProductCatalogItemDto[]> {
  return invoke<ProductCatalogItemDto[]>("get_catalog_products");
}

/**
 * Retrieves a single catalog product by its unique product ID.
 * 
 * Maps to Tauri command: `get_catalog_product`
 */
export async function getCatalogProduct(productId: string): Promise<ProductCatalogItemDto> {
  return invoke<ProductCatalogItemDto>("get_catalog_product", { productId });
}

/**
 * Creates one or more new product catalog items in an atomic batch.
 * 
 * Maps to Tauri command: `create_product_batch`
 */
export async function createProductBatch(input: CreateProductsBatchInput): Promise<ProductCatalogItemDto[]> {
  return invoke<ProductCatalogItemDto[]>("create_product_batch", { input });
}

/**
 * Updates an existing catalog product's metadata, prices, unit, barcode,
 * or min stock level.
 * 
 * Maps to Tauri command: `update_product_catalog`
 */
export async function updateProductCatalog(input: UpdateProductCatalogInput): Promise<ProductCatalogItemDto> {
  return invoke<ProductCatalogItemDto>("update_product_catalog", { input });
}

/**
 * Convenience helper to create a single product via `create_product_batch`.
 */
export async function createProduct(input: CreateProductDraftInput): Promise<ProductCatalogItemDto> {
  const [created] = await createProductBatch({ products: [input] });
  if (!created) {
    throw new Error("Failed to create product: empty response from backend");
  }
  return created;
}

// Aliases matching domain vocabulary
export const listProducts = getCatalogProducts;
export const updateProduct = updateProductCatalog;

export const catalogService = {
  getCatalogProducts,
  getCatalogProduct,
  createProductBatch,
  updateProductCatalog,
  createProduct,
  listProducts,
  updateProduct,
};

