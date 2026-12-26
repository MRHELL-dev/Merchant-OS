use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::TransactionBehavior;
use serde::{Deserialize, Serialize};

use crate::auth::{AuthorizationService, PermissionKey};
use crate::commands::{AuthSession, DailyCreditDetailDto};
use crate::db::math::calculate_line_total;
use crate::db::time::{
    days_to_ymd, format_timestamp_to_iso, parse_and_validate_ymd, timestamp_to_local_date,
    ymd_to_days,
};
use crate::db::DatabaseManager;

const MAX_REPORT_RANGE_DAYS: i64 = 3660;
const SQL_CHUNK_SIZE: usize = 400;
const MAX_EXPENSE_DRILLDOWN_ROWS: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitQuantitySummaryDto {
    pub unit: String,
    pub quantity_millie: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsSalesSummaryDto {
    pub completed_sales_count: i64,
    pub gross_sales_cents: i64,
    pub paid_at_sale_cents: i64,
    pub credit_extended_cents: i64,
    pub credit_sales_count: i64,
    pub average_bill_value_cents: i64,
    /// Legacy aggregate preserved for compatibility only; do not display mixed units as a single total.
    pub total_items_sold_millie: i64,
    /// Authoritative unit-grouped sold quantities.
    pub sold_quantities_by_unit: Vec<UnitQuantitySummaryDto>,
    pub customer_returns_count: i64,
    pub linked_customer_returns_count: i64,
    pub standalone_customer_returns_count: i64,
    pub customer_returns_cents: i64,
    pub customer_return_debt_reduction_cents: i64,
    pub customer_return_refunds_cents: i64,
    pub net_sales_cents: i64,
    pub sales_split_balanced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsCollectionsSummaryDto {
    pub sale_payments_cash_cents: i64,
    pub sale_payments_upi_cents: i64,
    pub sale_payments_card_bank_cents: i64,
    pub sale_payments_other_cents: i64,
    pub total_sale_payments_cents: i64,
    pub credit_settlements_count: i64,
    pub credit_settlements_cash_cents: i64,
    pub credit_settlements_upi_cents: i64,
    pub credit_settlements_card_bank_cents: i64,
    pub credit_settlements_other_cents: i64,
    pub total_credit_settlements_cents: i64,
    pub total_inflows_cents: i64,
    pub cash_inflows_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsPurchasesSummaryDto {
    pub purchases_count: i64,
    pub fully_paid_purchases_count: i64,
    pub partially_paid_purchases_count: i64,
    pub credit_purchases_count: i64,
    pub total_purchases_cents: i64,
    pub paid_at_purchase_cents: i64,
    pub credit_at_purchase_cents: i64,
    pub supplier_returns_count: i64,
    pub linked_supplier_returns_count: i64,
    pub standalone_supplier_returns_count: i64,
    pub supplier_returns_cents: i64,
    pub supplier_return_payable_reduction_cents: i64,
    pub supplier_refunds_received_cents: i64,
    pub net_purchases_cents: i64,
    pub supplier_settlements_count: i64,
    pub supplier_settlements_cents: i64,
    pub purchase_outflows_cash_cents: i64,
    pub purchase_outflows_upi_cents: i64,
    pub purchase_outflows_card_bank_cents: i64,
    pub purchase_outflows_other_cents: i64,
    pub total_purchase_outflows_cents: i64,
    pub purchases_split_balanced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseCategoryBreakdownDto {
    pub category: String,
    pub count: i64,
    pub total_cents: i64,
    pub share_percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsExpensesSummaryDto {
    pub expenses_count: i64,
    pub total_expenses_cents: i64,
    pub category_breakdown: Vec<ExpenseCategoryBreakdownDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportExpenseDetailItemDto {
    pub id: String,
    pub expense_name: String,
    pub category: String,
    pub amount_cents: i64,
    pub expense_date: String,
    pub expense_time: Option<String>,
    pub notes: Option<String>,
    pub user_id: String,
    pub user_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportExpenseDetailsResponseDto {
    pub start_date: String,
    pub end_date: String,
    pub category: Option<String>,
    pub total_count: i64,
    pub total_amount_cents: i64,
    pub truncated: bool,
    pub items: Vec<ReportExpenseDetailItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsProfitabilitySummaryDto {
    pub gross_cogs_cents: Option<i64>,
    pub returned_cogs_cents: Option<i64>,
    pub net_cogs_cents: Option<i64>,
    pub gross_profit_cents: Option<i64>,
    pub gross_margin_percentage: Option<f64>,
    pub markup_percentage: Option<f64>,
    pub operating_profit_cents: Option<i64>,
    pub has_reliable_cost: bool,
    pub missing_cost_items_count: i64,
    pub incomplete_records_count: i64,
    pub unreliability_reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsCashMovementDto {
    pub inflows_from_sales_cents: i64,
    pub inflows_from_credit_settlements_cents: i64,
    pub total_inflows_cents: i64,
    pub outflows_for_purchases_cents: i64,
    pub outflows_for_supplier_settlements_cents: i64,
    pub outflows_for_customer_refunds_cents: i64,
    pub outflows_for_expenses_cents: i64,
    pub total_outflows_cents: i64,
    pub net_cash_movement_cents: i64,
    /// Confirmed physical cash only (excludes unknown/other methods and expenses without a payment channel).
    pub cash_only_net_movement_cents: i64,
    pub confirmed_cash_inflows_cents: i64,
    pub confirmed_cash_outflows_cents: i64,
    pub confirmed_non_cash_inflows_cents: i64,
    pub confirmed_non_cash_outflows_cents: i64,
    pub unclassified_inflows_cents: i64,
    pub unclassified_outflows_cents: i64,
    pub is_cash_classification_complete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsOutstandingSnapshotDto {
    pub customer_receivables_cents: i64,
    pub supplier_payables_cents: i64,
    pub net_working_receivable_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportProductPerformanceDto {
    pub product_id: String,
    pub product_name: String,
    pub unit: String,
    pub current_stock_millie: i64,
    pub gross_quantity_sold_millie: i64,
    pub returned_quantity_millie: i64,
    pub net_quantity_sold_millie: i64,
    pub gross_revenue_cents: i64,
    pub returned_revenue_cents: i64,
    pub net_revenue_cents: i64,
    pub total_cost_cents: Option<i64>,
    pub gross_profit_cents: Option<i64>,
    pub margin_percentage: Option<f64>,
    pub has_reliable_cost: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsProductPerformanceSectionDto {
    pub top_by_quantity: Vec<ReportProductPerformanceDto>,
    pub top_by_revenue: Vec<ReportProductPerformanceDto>,
    pub top_by_gross_profit: Vec<ReportProductPerformanceDto>,
    pub low_velocity_products: Vec<ReportProductPerformanceDto>,
    pub unreliable_cost_products_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportDailyTrendPointDto {
    pub date: String,
    pub gross_sales_cents: i64,
    pub net_sales_cents: i64,
    pub expenses_cents: i64,
    pub net_cash_movement_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsPeriodComparisonDto {
    pub prev_start_date: String,
    pub prev_end_date: String,
    pub prev_gross_sales_cents: i64,
    pub prev_net_sales_cents: i64,
    pub prev_expenses_cents: i64,
    pub prev_net_cash_movement_cents: i64,
    pub prev_operating_profit_cents: Option<i64>,
    pub gross_sales_delta_cents: i64,
    pub net_sales_delta_cents: i64,
    pub expenses_delta_cents: i64,
    pub net_cash_movement_delta_cents: i64,
    pub operating_profit_delta_cents: Option<i64>,
    pub gross_sales_delta_pct: Option<f64>,
    pub net_sales_delta_pct: Option<f64>,
    pub expenses_delta_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportsAnalyticsDto {
    pub start_date: String,
    pub end_date: String,
    pub day_count: i64,
    pub sales: ReportsSalesSummaryDto,
    pub collections: ReportsCollectionsSummaryDto,
    pub purchases_and_payables: ReportsPurchasesSummaryDto,
    pub expenses: ReportsExpensesSummaryDto,
    pub profitability: ReportsProfitabilitySummaryDto,
    pub cash_movement: ReportsCashMovementDto,
    pub outstanding_snapshot: ReportsOutstandingSnapshotDto,
    pub product_performance: ReportsProductPerformanceSectionDto,
    pub credit_sales_details: Vec<DailyCreditDetailDto>,
    pub daily_trend: Vec<ReportDailyTrendPointDto>,
    pub comparison: Option<ReportsPeriodComparisonDto>,
}

#[derive(Clone, Copy, Default)]
struct MethodBuckets {
    cash_cents: i64,
    upi_cents: i64,
    card_bank_cents: i64,
    other_cents: i64,
}

impl MethodBuckets {
    fn add(&mut self, method: &str, amount_cents: i64) -> Result<(), String> {
        match method.trim().to_ascii_uppercase().as_str() {
            "CASH" => self.cash_cents = checked_add_i64(self.cash_cents, amount_cents, "cash bucket")?,
            "UPI" => self.upi_cents = checked_add_i64(self.upi_cents, amount_cents, "upi bucket")?,
            "CARD" | "BANK" | "BANK_TRANSFER" | "NEFT" | "RTGS" | "IMPS" | "CHEQUE" => {
                self.card_bank_cents =
                    checked_add_i64(self.card_bank_cents, amount_cents, "card/bank bucket")?
            }
            _ => self.other_cents = checked_add_i64(self.other_cents, amount_cents, "other bucket")?,
        }
        Ok(())
    }

    fn non_cash_confirmed(&self) -> Result<i64, String> {
        checked_add_i64(self.upi_cents, self.card_bank_cents, "confirmed non-cash")
    }

    fn total(&self) -> Result<i64, String> {
        let ab = checked_add_i64(self.cash_cents, self.upi_cents, "method total")?;
        let abc = checked_add_i64(ab, self.card_bank_cents, "method total")?;
        checked_add_i64(abc, self.other_cents, "method total")
    }
}

#[derive(Default)]
struct ProductAggregate {
    name: String,
    unit: String,
    current_stock_millie: i64,
    gross_qty_millie: i64,
    returned_qty_millie: i64,
    gross_rev_cents: i64,
    returned_rev_cents: i64,
    gross_cost_cents: i64,
    returned_cost_cents: i64,
    has_reliable_cost: bool,
}

#[derive(Default)]
struct DailyTrendBucket {
    gross_sales_cents: i64,
    customer_returns_cents: i64,
    inflows_cents: i64,
    outflows_cents: i64,
    expenses_cents: i64,
}

/// Canonical historical sale-item cost pool for a `(sale_id, product_id)`.
enum SaleProductCostPool {
    /// All lines share a single authoritative positive historical unit cost.
    /// `total_recognized_cost_cents` is the exact sum of individually rounded original sale-line costs.
    Uniform {
        unit_cost_cents: i64,
        total_qty_millie: i64,
        total_recognized_cost_cents: i64,
    },
    /// Multiple lines exist with conflicting unit costs, or a line has missing/zero cost.
    AmbiguousOrMissing,
}

/// Pure integer (i128) cumulative round-half-up allocation of originally recognized COGS.
/// Guarantees telescoping partial returns sum identically to `total_recognized_cost_cents`
/// with zero cumulative rounding drift and zero reliance on floating-point math.
fn allocate_cumulative_cost(
    cum_qty_millie: i64,
    total_qty_millie: i64,
    total_recognized_cost_cents: i64,
) -> Result<i64, String> {
    if total_qty_millie <= 0 {
        return Err("Invalid original quantity for cost allocation".to_string());
    }
    if cum_qty_millie <= 0 {
        return Ok(0);
    }
    if cum_qty_millie == total_qty_millie {
        return Ok(total_recognized_cost_cents);
    }
    let num = (cum_qty_millie as i128)
        .checked_mul(total_recognized_cost_cents as i128)
        .ok_or_else(|| "Arithmetic overflow in cumulative cost allocation".to_string())?;
    let den = total_qty_millie as i128;
    let rounded = num
        .checked_add(den / 2)
        .ok_or_else(|| "Arithmetic overflow in cumulative cost rounding".to_string())?
        / den;
    i64::try_from(rounded).map_err(|_| "Cumulative cost allocation exceeds i64 bounds".to_string())
}

fn checked_add_i64(a: i64, b: i64, label: &str) -> Result<i64, String> {
    a.checked_add(b)
        .ok_or_else(|| format!("Arithmetic overflow while summing {}", label))
}

fn checked_sub_i64(a: i64, b: i64, label: &str) -> Result<i64, String> {
    a.checked_sub(b)
        .ok_or_else(|| format!("Arithmetic overflow while subtracting {}", label))
}

fn in_placeholders(count: usize) -> String {
    vec!["?"; count].join(", ")
}

fn format_days(days: i64) -> String {
    let (y, m, d) = days_to_ymd(days);
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn date_in_range(date_str: Option<&str>, start_date: &str, end_date: &str) -> bool {
    match date_str {
        Some(d) => d >= start_date && d <= end_date,
        None => false,
    }
}

/// Normalizes unit strings for grouping compatible physical quantities.
/// Bare numeric pack sizes (e.g. "150", "500g") are grouped as "units" rather than leaking raw numbers.
pub fn normalize_report_unit(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
        return "units".to_string();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "kg" | "kgs" | "kilogram" | "kilograms" => "kg".to_string(),
        "g" | "gm" | "gms" | "gram" | "grams" => "g".to_string(),
        "l" | "ltr" | "ltrs" | "litre" | "litres" | "liter" | "liters" => "litre".to_string(),
        "ml" | "millilitre" | "milliliter" => "ml".to_string(),
        "pc" | "pcs" | "piece" | "pieces" => "pcs".to_string(),
        "pack" | "packs" | "packet" | "packets" | "pkt" => "packet".to_string(),
        other => other.to_string(),
    }
}

fn resolve_sale_or_purchase_date(
    biz_date: &str,
    created_at: &str,
    tz_offset_minutes: i32,
) -> Option<String> {
    timestamp_to_local_date(biz_date, tz_offset_minutes)
        .or_else(|| timestamp_to_local_date(created_at, tz_offset_minutes))
}

fn resolve_expense_local_date(
    expense_date: &str,
    created_at: &str,
    tz_offset_minutes: i32,
) -> Option<String> {
    let trimmed = expense_date.trim();
    if trimmed.len() >= 10 && trimmed.as_bytes()[4] == b'-' && trimmed.as_bytes()[7] == b'-' {
        let is_plain_local = trimmed.len() == 10
            || (trimmed.as_bytes()[10] == b' '
                && !trimmed.contains('T')
                && !trimmed.contains('Z')
                && !trimmed[11..].contains('+')
                && !trimmed[11..].contains('-'));
        if is_plain_local {
            return Some(trimmed[0..10].to_string());
        }
    }
    timestamp_to_local_date(trimmed, tz_offset_minutes)
        .or_else(|| timestamp_to_local_date(created_at, tz_offset_minutes))
}

fn delta_pct(current: i64, previous: i64) -> Option<f64> {
    if previous == 0 {
        None
    } else {
        Some(((current as i128 - previous as i128) as f64 / (previous.unsigned_abs() as f64)) * 100.0)
    }
}

fn add_reason(reasons: &mut Vec<String>, msg: String) {
    if !reasons.contains(&msg) && reasons.len() < 10 {
        reasons.push(msg);
    }
}

fn compute_period_analytics(
    conn: &rusqlite::Connection,
    start_date: &str,
    end_date: &str,
    day_count: i64,
    tz_offset_minutes: i32,
    include_details: bool,
) -> Result<ReportsAnalyticsDto, String> {
    let start_days = {
        let (y, m, d) = parse_and_validate_ymd(start_date, 1900, 2100)?;
        ymd_to_days(y, m, d)
    };

    let mut trend_map: HashMap<String, DailyTrendBucket> = HashMap::new();
    if include_details {
        for offset in 0..day_count {
            trend_map.insert(format_days(start_days + offset), DailyTrendBucket::default());
        }
    }

    // Track cost/data reliability explicitly
    let mut has_reliable_cost = true;
    let mut missing_cost_items_count: i64 = 0;
    let mut incomplete_records_count: i64 = 0;
    let mut unreliability_reasons: Vec<String> = Vec::new();

    // 1. Sales in range
    let mut target_sale_ids: Vec<String> = Vec::new();
    let mut sale_date_by_id: HashMap<String, String> = HashMap::new();
    let mut sale_total_by_id: HashMap<String, i64> = HashMap::new();
    let mut sale_paid_by_id: HashMap<String, i64> = HashMap::new();
    let mut completed_sales_count: i64 = 0;
    let mut gross_sales_cents: i64 = 0;
    let mut paid_at_sale_cents: i64 = 0;
    let mut credit_extended_cents: i64 = 0;
    let mut credit_sales_count: i64 = 0;
    let mut credit_sales_details: Vec<DailyCreditDetailDto> = Vec::new();

    {
        let mut stmt = conn
            .prepare(
                "SELECT s.id, s.sale_number, s.customer_id, c.name, s.total_amount_cents, s.paid_amount_cents, s.credit_amount_cents, s.sale_date, s.created_at
                 FROM sales s
                 LEFT JOIN customers c ON s.customer_id = c.id
                 ORDER BY s.created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let s_id: String = row.get(0).map_err(|e| e.to_string())?;
            let s_num: String = row.get(1).map_err(|e| e.to_string())?;
            let c_id: Option<String> = row.get(2).map_err(|e| e.to_string())?;
            let c_name: Option<String> = row.get(3).map_err(|e| e.to_string())?;
            let total: i64 = row.get(4).map_err(|e| e.to_string())?;
            let paid: i64 = row.get(5).map_err(|e| e.to_string())?;
            let credit: i64 = row.get(6).map_err(|e| e.to_string())?;
            let s_date: String = row.get(7).map_err(|e| e.to_string())?;
            let c_at: String = row.get(8).map_err(|e| e.to_string())?;

            if let Some(local_d) = resolve_sale_or_purchase_date(&s_date, &c_at, tz_offset_minutes) {
                if date_in_range(Some(&local_d), start_date, end_date) {
                    target_sale_ids.push(s_id.clone());
                    sale_date_by_id.insert(s_id.clone(), local_d.clone());
                    sale_total_by_id.insert(s_id.clone(), total);
                    sale_paid_by_id.insert(s_id.clone(), paid);
                    completed_sales_count += 1;
                    gross_sales_cents = checked_add_i64(gross_sales_cents, total, "gross sales")?;
                    paid_at_sale_cents = checked_add_i64(paid_at_sale_cents, paid, "paid at sale")?;
                    credit_extended_cents =
                        checked_add_i64(credit_extended_cents, credit, "credit extended")?;

                    if let Some(bucket) = trend_map.get_mut(&local_d) {
                        bucket.gross_sales_cents =
                            checked_add_i64(bucket.gross_sales_cents, total, "trend gross sales")?;
                    }

                    if credit > 0 {
                        credit_sales_count += 1;
                        if include_details {
                            let formatted_ts = format_timestamp_to_iso(&s_date);
                            credit_sales_details.push(DailyCreditDetailDto {
                                sale_id: s_id,
                                sale_number: s_num,
                                customer_id: c_id,
                                customer_name: c_name.unwrap_or_else(|| "Walk-in Customer".to_string()),
                                credit_amount_cents: credit,
                                total_amount_cents: total,
                                timestamp: if !formatted_ts.is_empty() {
                                    formatted_ts
                                } else {
                                    s_date
                                },
                            });
                        }
                    }
                }
            }
        }
    }

    let average_bill_value_cents = if completed_sales_count > 0 {
        ((gross_sales_cents as i128 + (completed_sales_count as i128 / 2))
            / completed_sales_count as i128) as i64
    } else {
        0
    };

    // 2. Sale items -> Gross COGS, Product sales & Completeness Validation (F02, F03, F07)
    let mut total_items_sold_millie: i64 = 0;
    let mut sold_qty_by_unit_map: BTreeMap<String, i64> = BTreeMap::new();
    let mut gross_cogs_accum: i64 = 0;
    let mut sale_item_count_by_sale: HashMap<String, i64> = HashMap::new();
    let mut sale_item_total_by_sale: HashMap<String, i64> = HashMap::new();
    let mut product_map: HashMap<String, ProductAggregate> = HashMap::new();

    if include_details {
        let mut prod_stmt = conn
            .prepare(
                "SELECT p.id, p.name, p.unit, COALESCE(i.current_quantity, 0)
                 FROM products p
                 LEFT JOIN inventory i ON i.product_id = p.id
                 WHERE p.is_active = 1",
            )
            .map_err(|e| e.to_string())?;
        let mut prod_rows = prod_stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(row) = prod_rows.next().map_err(|e| e.to_string())? {
            let id: String = row.get(0).map_err(|e| e.to_string())?;
            let name: String = row.get(1).map_err(|e| e.to_string())?;
            let unit: String = row.get(2).map_err(|e| e.to_string())?;
            let stock: i64 = row.get(3).map_err(|e| e.to_string())?;
            product_map.insert(
                id,
                ProductAggregate {
                    name,
                    unit,
                    current_stock_millie: stock,
                    has_reliable_cost: true,
                    ..Default::default()
                },
            );
        }
    }

    // Use LEFT JOIN products so historical items are never silently dropped if a product row is absent.
    for chunk in target_sale_ids.chunks(SQL_CHUNK_SIZE) {
        let sql = format!(
            "SELECT si.sale_id, si.product_id, COALESCE(p.name, 'Product ' || si.product_id), COALESCE(p.unit, ''), COALESCE(i.current_quantity, 0), si.quantity, si.cost_price_cents, si.total_cents
             FROM sale_items si
             LEFT JOIN products p ON si.product_id = p.id
             LEFT JOIN inventory i ON i.product_id = si.product_id
             WHERE si.sale_id IN ({})",
            in_placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let params_vec: Vec<&dyn rusqlite::ToSql> =
            chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt
            .query(rusqlite::params_from_iter(params_vec))
            .map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let sale_id: String = row.get(0).map_err(|e| e.to_string())?;
            let prod_id: String = row.get(1).map_err(|e| e.to_string())?;
            let prod_name: String = row.get(2).map_err(|e| e.to_string())?;
            let unit: String = row.get(3).map_err(|e| e.to_string())?;
            let stock: i64 = row.get(4).map_err(|e| e.to_string())?;
            let qty: i64 = row.get(5).map_err(|e| e.to_string())?;
            let cost_price_cents: i64 = row.get(6).map_err(|e| e.to_string())?;
            let total_cents: i64 = row.get(7).map_err(|e| e.to_string())?;

            *sale_item_count_by_sale.entry(sale_id.clone()).or_insert(0) += 1;
            let prev_sale_item_sum = sale_item_total_by_sale.get(&sale_id).copied().unwrap_or(0);
            sale_item_total_by_sale.insert(
                sale_id,
                checked_add_i64(prev_sale_item_sum, total_cents, "sale item totals")?,
            );

            total_items_sold_millie =
                checked_add_i64(total_items_sold_millie, qty, "total items sold")?;
            let unit_key = normalize_report_unit(&unit);
            let prev_unit_qty = sold_qty_by_unit_map.get(&unit_key).copied().unwrap_or(0);
            sold_qty_by_unit_map.insert(
                unit_key,
                checked_add_i64(prev_unit_qty, qty, "unit quantity")?,
            );

            let item_cost_ok = cost_price_cents > 0;
            let line_cost = if item_cost_ok {
                calculate_line_total(qty, cost_price_cents).map_err(|e| e.to_string())?
            } else {
                has_reliable_cost = false;
                missing_cost_items_count += 1;
                add_reason(
                    &mut unreliability_reasons,
                    "One or more sold line items lack a positive historical cost snapshot.".to_string(),
                );
                0
            };
            gross_cogs_accum = checked_add_i64(gross_cogs_accum, line_cost, "gross COGS")?;

            if include_details {
                let entry = product_map.entry(prod_id).or_insert_with(|| ProductAggregate {
                    name: prod_name,
                    unit,
                    current_stock_millie: stock,
                    has_reliable_cost: true,
                    ..Default::default()
                });
                entry.gross_qty_millie =
                    checked_add_i64(entry.gross_qty_millie, qty, "product gross qty")?;
                entry.gross_rev_cents =
                    checked_add_i64(entry.gross_rev_cents, total_cents, "product gross rev")?;
                entry.gross_cost_cents =
                    checked_add_i64(entry.gross_cost_cents, line_cost, "product gross cost")?;
                if !item_cost_ok {
                    entry.has_reliable_cost = false;
                }
            }
        }
    }

    // F03: Check every sale header for missing line items or mismatched line totals.
    for (sale_id, &header_total) in &sale_total_by_id {
        let item_count = sale_item_count_by_sale.get(sale_id).copied().unwrap_or(0);
        if header_total > 0 && item_count == 0 {
            has_reliable_cost = false;
            incomplete_records_count += 1;
            add_reason(
                &mut unreliability_reasons,
                "One or more sales have no historical line-item rows.".to_string(),
            );
        } else if item_count > 0 {
            let line_sum = sale_item_total_by_sale.get(sale_id).copied().unwrap_or(0);
            if line_sum != header_total {
                has_reliable_cost = false;
                incomplete_records_count += 1;
                add_reason(
                    &mut unreliability_reasons,
                    "One or more sales have line-item totals that do not reconcile to the sale header.".to_string(),
                );
            }
        }
    }

    // 3. Sale payments breakdown (F20: event-date recognition for actual money movement!)
    let mut sale_payment_buckets = MethodBuckets::default();

    // 3a. Actual CUSTOMER_SALE payment events whose created_at falls within [start_date, end_date]
    {
        let mut stmt = conn
            .prepare(
                "SELECT payment_method, amount_cents, created_at
                 FROM payments
                 WHERE payment_type = 'CUSTOMER_SALE'
                   AND related_entity_type = 'SALE'",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let method: String = row.get(0).map_err(|e| e.to_string())?;
            let amt: i64 = row.get(1).map_err(|e| e.to_string())?;
            let p_created_at: String = row.get(2).map_err(|e| e.to_string())?;
            if let Some(pay_date) = timestamp_to_local_date(&p_created_at, tz_offset_minutes) {
                if date_in_range(Some(&pay_date), start_date, end_date) {
                    sale_payment_buckets.add(&method, amt)?;
                    if let Some(bucket) = trend_map.get_mut(&pay_date) {
                        bucket.inflows_cents =
                            checked_add_i64(bucket.inflows_cents, amt, "trend inflows")?;
                    }
                }
            }
        }
    }

    // 3b. Legacy fallback ONLY for sales in range whose paid_amount_cents exceeds ALL-TIME recorded payments
    let mut all_time_recorded_paid_by_sale: HashMap<String, i64> = HashMap::new();
    for chunk in target_sale_ids.chunks(SQL_CHUNK_SIZE) {
        let sql = format!(
            "SELECT related_entity_id, COALESCE(SUM(amount_cents), 0)
             FROM payments
             WHERE payment_type = 'CUSTOMER_SALE'
               AND related_entity_type = 'SALE'
               AND related_entity_id IN ({})
             GROUP BY related_entity_id",
            in_placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let params_vec: Vec<&dyn rusqlite::ToSql> =
            chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt
            .query(rusqlite::params_from_iter(params_vec))
            .map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let sale_id: String = row.get(0).map_err(|e| e.to_string())?;
            let recorded_sum: i64 = row.get(1).map_err(|e| e.to_string())?;
            all_time_recorded_paid_by_sale.insert(sale_id, recorded_sum);
        }
    }

    for (sale_id, paid) in &sale_paid_by_id {
        let recorded = all_time_recorded_paid_by_sale.get(sale_id).copied().unwrap_or(0);
        if *paid > recorded {
            let diff = checked_sub_i64(*paid, recorded, "unrecorded sale payment")?;
            // Method is unknown for unrecorded legacy fallback -> goes to "other" (unclassified)
            sale_payment_buckets.other_cents =
                checked_add_i64(sale_payment_buckets.other_cents, diff, "other sale payments")?;
            if let Some(d) = sale_date_by_id.get(sale_id) {
                if let Some(bucket) = trend_map.get_mut(d) {
                    bucket.inflows_cents =
                        checked_add_i64(bucket.inflows_cents, diff, "trend inflows fallback")?;
                }
            }
        }
    }

    // 4. Customer Credit Settlements (inflows) & Supplier Dues Settlements (outflows)
    let mut credit_settlements_count: i64 = 0;
    let mut credit_settlement_buckets = MethodBuckets::default();
    let mut supplier_settlements_count: i64 = 0;
    let mut supplier_settlement_buckets = MethodBuckets::default();

    {
        let mut stmt = conn
            .prepare(
                "SELECT payment_type, payment_method, amount_cents, created_at
                 FROM payments
                 WHERE payment_type IN ('CUSTOMER_CREDIT_SETTLEMENT', 'SUPPLIER_DUES_SETTLEMENT')",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let p_type: String = row.get(0).map_err(|e| e.to_string())?;
            let method: String = row.get(1).map_err(|e| e.to_string())?;
            let amt: i64 = row.get(2).map_err(|e| e.to_string())?;
            let c_at: String = row.get(3).map_err(|e| e.to_string())?;

            if let Some(local_d) = timestamp_to_local_date(&c_at, tz_offset_minutes) {
                if date_in_range(Some(&local_d), start_date, end_date) {
                    if p_type == "CUSTOMER_CREDIT_SETTLEMENT" {
                        credit_settlements_count += 1;
                        credit_settlement_buckets.add(&method, amt)?;
                        if let Some(bucket) = trend_map.get_mut(&local_d) {
                            bucket.inflows_cents =
                                checked_add_i64(bucket.inflows_cents, amt, "trend khata inflow")?;
                        }
                    } else if p_type == "SUPPLIER_DUES_SETTLEMENT" {
                        supplier_settlements_count += 1;
                        supplier_settlement_buckets.add(&method, amt)?;
                        if let Some(bucket) = trend_map.get_mut(&local_d) {
                            bucket.outflows_cents =
                                checked_add_i64(bucket.outflows_cents, amt, "trend supplier outflow")?;
                        }
                    }
                }
            }
        }
    }

    // 5. Purchases in range (F11 payment status breakdown)
    let mut target_purchase_ids: Vec<String> = Vec::new();
    let mut purchase_date_by_id: HashMap<String, String> = HashMap::new();
    let mut purchase_paid_info_by_id: HashMap<String, (i64, Option<String>)> = HashMap::new();
    let mut purchases_count: i64 = 0;
    let mut fully_paid_purchases_count: i64 = 0;
    let mut partially_paid_purchases_count: i64 = 0;
    let mut credit_purchases_count: i64 = 0;
    let mut total_purchases_cents: i64 = 0;
    let mut paid_at_purchase_cents: i64 = 0;
    let mut credit_at_purchase_cents: i64 = 0;

    {
        let mut stmt = conn
            .prepare(
                "SELECT id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method, purchase_date, created_at
                 FROM purchases",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let p_id: String = row.get(0).map_err(|e| e.to_string())?;
            let total: i64 = row.get(1).map_err(|e| e.to_string())?;
            let paid: i64 = row.get(2).map_err(|e| e.to_string())?;
            let credit: i64 = row.get(3).map_err(|e| e.to_string())?;
            let method: Option<String> = row.get(4).map_err(|e| e.to_string())?;
            let p_date: String = row.get(5).map_err(|e| e.to_string())?;
            let c_at: String = row.get(6).map_err(|e| e.to_string())?;

            if let Some(local_d) = resolve_sale_or_purchase_date(&p_date, &c_at, tz_offset_minutes) {
                if date_in_range(Some(&local_d), start_date, end_date) {
                    target_purchase_ids.push(p_id.clone());
                    purchase_date_by_id.insert(p_id.clone(), local_d);
                    purchase_paid_info_by_id.insert(p_id, (paid, method));
                    purchases_count += 1;
                    if credit == 0 && paid >= total {
                        fully_paid_purchases_count += 1;
                    } else if paid == 0 {
                        credit_purchases_count += 1;
                    } else {
                        partially_paid_purchases_count += 1;
                    }
                    total_purchases_cents =
                        checked_add_i64(total_purchases_cents, total, "total purchases")?;
                    paid_at_purchase_cents =
                        checked_add_i64(paid_at_purchase_cents, paid, "paid at purchase")?;
                    credit_at_purchase_cents =
                        checked_add_i64(credit_at_purchase_cents, credit, "credit at purchase")?;
                }
            }
        }
    }

    // F20: Purchase payments recognized strictly by payment event date
    let mut purchase_payment_buckets = MethodBuckets::default();
    {
        let mut stmt = conn
            .prepare(
                "SELECT payment_method, amount_cents, created_at
                 FROM payments
                 WHERE payment_type = 'PURCHASE_PAYMENT'
                   AND related_entity_type = 'PURCHASE'",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let method: String = row.get(0).map_err(|e| e.to_string())?;
            let amt: i64 = row.get(1).map_err(|e| e.to_string())?;
            let p_created_at: String = row.get(2).map_err(|e| e.to_string())?;
            if let Some(pay_date) = timestamp_to_local_date(&p_created_at, tz_offset_minutes) {
                if date_in_range(Some(&pay_date), start_date, end_date) {
                    purchase_payment_buckets.add(&method, amt)?;
                    if let Some(bucket) = trend_map.get_mut(&pay_date) {
                        bucket.outflows_cents =
                            checked_add_i64(bucket.outflows_cents, amt, "trend purchase outflow")?;
                    }
                }
            }
        }
    }

    // Legacy fallback ONLY for purchases in range whose paid_amount_cents exceeds ALL-TIME recorded payments
    let mut all_time_recorded_paid_by_purchase: HashMap<String, i64> = HashMap::new();
    for chunk in target_purchase_ids.chunks(SQL_CHUNK_SIZE) {
        let sql = format!(
            "SELECT related_entity_id, COALESCE(SUM(amount_cents), 0)
             FROM payments
             WHERE payment_type = 'PURCHASE_PAYMENT'
               AND related_entity_type = 'PURCHASE'
               AND related_entity_id IN ({})
             GROUP BY related_entity_id",
            in_placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let params_vec: Vec<&dyn rusqlite::ToSql> =
            chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt
            .query(rusqlite::params_from_iter(params_vec))
            .map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let p_id: String = row.get(0).map_err(|e| e.to_string())?;
            let recorded_sum: i64 = row.get(1).map_err(|e| e.to_string())?;
            all_time_recorded_paid_by_purchase.insert(p_id, recorded_sum);
        }
    }

    for (p_id, (paid, method_opt)) in &purchase_paid_info_by_id {
        let recorded = all_time_recorded_paid_by_purchase.get(p_id).copied().unwrap_or(0);
        if *paid > recorded {
            let diff = checked_sub_i64(*paid, recorded, "unrecorded purchase payment")?;
            purchase_payment_buckets.add(method_opt.as_deref().unwrap_or("OTHER"), diff)?;
            if let Some(d) = purchase_date_by_id.get(p_id) {
                if let Some(bucket) = trend_map.get_mut(d) {
                    bucket.outflows_cents =
                        checked_add_i64(bucket.outflows_cents, diff, "trend purchase fallback")?;
                }
            }
        }
    }

    let combined_purchase_outflows = MethodBuckets {
        cash_cents: checked_add_i64(
            purchase_payment_buckets.cash_cents,
            supplier_settlement_buckets.cash_cents,
            "combined purchase cash",
        )?,
        upi_cents: checked_add_i64(
            purchase_payment_buckets.upi_cents,
            supplier_settlement_buckets.upi_cents,
            "combined purchase upi",
        )?,
        card_bank_cents: checked_add_i64(
            purchase_payment_buckets.card_bank_cents,
            supplier_settlement_buckets.card_bank_cents,
            "combined purchase card/bank",
        )?,
        other_cents: checked_add_i64(
            purchase_payment_buckets.other_cents,
            supplier_settlement_buckets.other_cents,
            "combined purchase other",
        )?,
    };

    // 6. Customer Returns & Supplier Returns in range (F01, F03, F10)
    let mut target_cust_return_ids: Vec<String> = Vec::new();
    let mut target_supp_return_ids: Vec<String> = Vec::new();
    let mut cust_return_ref_by_id: HashMap<String, Option<String>> = HashMap::new();
    let mut cust_return_date_by_id: HashMap<String, String> = HashMap::new();
    let mut cust_return_total_by_id: HashMap<String, i64> = HashMap::new();
    let mut customer_returns_count: i64 = 0;
    let mut linked_customer_returns_count: i64 = 0;
    let mut standalone_customer_returns_count: i64 = 0;
    let mut customer_returns_cents: i64 = 0;

    let mut supplier_returns_count: i64 = 0;
    let mut linked_supplier_returns_count: i64 = 0;
    let mut standalone_supplier_returns_count: i64 = 0;
    let mut supplier_returns_cents: i64 = 0;

    {
        let mut stmt = conn
            .prepare(
                "SELECT id, return_type, reference_id, total_amount_cents, created_at
                 FROM returns",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let r_id: String = row.get(0).map_err(|e| e.to_string())?;
            let r_type: String = row.get(1).map_err(|e| e.to_string())?;
            let ref_id: Option<String> = row.get(2).map_err(|e| e.to_string())?;
            let total: i64 = row.get(3).map_err(|e| e.to_string())?;
            let c_at: String = row.get(4).map_err(|e| e.to_string())?;

            if let Some(local_d) = timestamp_to_local_date(&c_at, tz_offset_minutes) {
                if date_in_range(Some(&local_d), start_date, end_date) {
                    let is_linked = ref_id.as_deref().is_some_and(|s| !s.trim().is_empty());
                    if r_type == "CUSTOMER_RETURN" {
                        customer_returns_count += 1;
                        if is_linked {
                            linked_customer_returns_count += 1;
                        } else {
                            standalone_customer_returns_count += 1;
                        }
                        customer_returns_cents =
                            checked_add_i64(customer_returns_cents, total, "customer returns")?;
                        target_cust_return_ids.push(r_id.clone());
                        cust_return_ref_by_id.insert(r_id.clone(), ref_id);
                        cust_return_date_by_id.insert(r_id.clone(), local_d.clone());
                        cust_return_total_by_id.insert(r_id, total);
                        if let Some(bucket) = trend_map.get_mut(&local_d) {
                            bucket.customer_returns_cents = checked_add_i64(
                                bucket.customer_returns_cents,
                                total,
                                "trend customer returns",
                            )?;
                        }
                    } else if r_type == "SUPPLIER_RETURN" {
                        supplier_returns_count += 1;
                        if is_linked {
                            linked_supplier_returns_count += 1;
                        } else {
                            standalone_supplier_returns_count += 1;
                        }
                        supplier_returns_cents =
                            checked_add_i64(supplier_returns_cents, total, "supplier returns")?;
                        target_supp_return_ids.push(r_id);
                    }
                }
            }
        }
    }

    // F10: Authoritative supplier payable reduction from supplier_ledger RETURN_DEBIT entries
    let mut supplier_return_payable_reduction_cents: i64 = 0;
    for chunk in target_supp_return_ids.chunks(SQL_CHUNK_SIZE) {
        let leg_sql = format!(
            "SELECT COALESCE(SUM(amount_cents), 0)
             FROM supplier_ledger
             WHERE entry_type = 'RETURN_DEBIT'
               AND reference_type = 'RETURN'
               AND reference_id IN ({})",
            in_placeholders(chunk.len())
        );
        let mut leg_stmt = conn.prepare(&leg_sql).map_err(|e| e.to_string())?;
        let params_vec: Vec<&dyn rusqlite::ToSql> =
            chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
        let debit_sum: i64 = leg_stmt
            .query_row(rusqlite::params_from_iter(params_vec), |r| r.get(0))
            .map_err(|e| e.to_string())?;
        supplier_return_payable_reduction_cents = checked_add_i64(
            supplier_return_payable_reduction_cents,
            debit_sum,
            "supplier return payable reduction",
        )?;
    }

    // Customer return refunds (F20: event-date recognition!) & debt reductions for returns in range
    let mut customer_refund_buckets = MethodBuckets::default();
    let mut customer_return_debt_reduction_cents: i64 = 0;

    {
        let mut pay_stmt = conn
            .prepare(
                "SELECT payment_method, amount_cents, created_at
                 FROM payments
                 WHERE payment_type = 'CUSTOMER_RETURN_REFUND'
                   AND related_entity_type = 'RETURN'",
            )
            .map_err(|e| e.to_string())?;
        let mut pay_rows = pay_stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(row) = pay_rows.next().map_err(|e| e.to_string())? {
            let method: String = row.get(0).map_err(|e| e.to_string())?;
            let amt: i64 = row.get(1).map_err(|e| e.to_string())?;
            let p_created_at: String = row.get(2).map_err(|e| e.to_string())?;
            if let Some(pay_date) = timestamp_to_local_date(&p_created_at, tz_offset_minutes) {
                if date_in_range(Some(&pay_date), start_date, end_date) {
                    customer_refund_buckets.add(&method, amt)?;
                    if let Some(bucket) = trend_map.get_mut(&pay_date) {
                        bucket.outflows_cents =
                            checked_add_i64(bucket.outflows_cents, amt, "trend refund outflow")?;
                    }
                }
            }
        }
    }

    for chunk in target_cust_return_ids.chunks(SQL_CHUNK_SIZE) {
        let leg_sql = format!(
            "SELECT COALESCE(SUM(amount_cents), 0)
             FROM customer_ledger
             WHERE entry_type = 'RETURN_CREDIT'
               AND reference_type = 'RETURN'
               AND reference_id IN ({})",
            in_placeholders(chunk.len())
        );
        let mut leg_stmt = conn.prepare(&leg_sql).map_err(|e| e.to_string())?;
        let params_vec2: Vec<&dyn rusqlite::ToSql> =
            chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
        let debt_red: i64 = leg_stmt
            .query_row(rusqlite::params_from_iter(params_vec2), |r| r.get(0))
            .map_err(|e| e.to_string())?;
        customer_return_debt_reduction_cents = checked_add_i64(
            customer_return_debt_reduction_cents,
            debt_red,
            "customer return debt reduction",
        )?;
    }

    let customer_return_refunds_cents = customer_refund_buckets.total()?;

    // F01 & F02 & F13: Batch-load authoritative original sale-item costs & cumulative prior returns
    // for all referenced sale IDs. NEVER fall back to mutable products.cost_price_cents!
    let referenced_sale_ids: Vec<String> = {
        let mut set: HashSet<String> = HashSet::new();
        for ref_opt in cust_return_ref_by_id.values() {
            if let Some(sid) = ref_opt.as_deref() {
                let trimmed = sid.trim();
                if !trimmed.is_empty() {
                    set.insert(trimmed.to_string());
                }
            }
        }
        let mut v: Vec<String> = set.into_iter().collect();
        v.sort();
        v
    };

    let mut valid_referenced_sales: HashSet<String> = HashSet::new();
    let mut sale_cost_pools: HashMap<(String, String), SaleProductCostPool> = HashMap::new();
    // F22: Keyed by unique return_item_id (`ri.id`) so duplicate product lines within one return
    // never overwrite one another or get double-counted!
    let mut return_cumulative_qty_by_item: HashMap<String, (i64, i64)> = HashMap::new();

    for chunk in referenced_sale_ids.chunks(SQL_CHUNK_SIZE) {
        let sales_sql = format!(
            "SELECT id FROM sales WHERE id IN ({})",
            in_placeholders(chunk.len())
        );
        let mut s_stmt = conn.prepare(&sales_sql).map_err(|e| e.to_string())?;
        let params_vec: Vec<&dyn rusqlite::ToSql> =
            chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
        let mut s_rows = s_stmt
            .query(rusqlite::params_from_iter(params_vec))
            .map_err(|e| e.to_string())?;
        while let Some(row) = s_rows.next().map_err(|e| e.to_string())? {
            let sid: String = row.get(0).map_err(|e| e.to_string())?;
            valid_referenced_sales.insert(sid);
        }

        let items_sql = format!(
            "SELECT sale_id, product_id, quantity, cost_price_cents
             FROM sale_items
             WHERE sale_id IN ({})",
            in_placeholders(chunk.len())
        );
        let mut i_stmt = conn.prepare(&items_sql).map_err(|e| e.to_string())?;
        let params_vec2: Vec<&dyn rusqlite::ToSql> =
            chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
        let mut i_rows = i_stmt
            .query(rusqlite::params_from_iter(params_vec2))
            .map_err(|e| e.to_string())?;
        while let Some(row) = i_rows.next().map_err(|e| e.to_string())? {
            let sid: String = row.get(0).map_err(|e| e.to_string())?;
            let pid: String = row.get(1).map_err(|e| e.to_string())?;
            let qty: i64 = row.get(2).map_err(|e| e.to_string())?;
            let cost: i64 = row.get(3).map_err(|e| e.to_string())?;

            let key = (sid, pid);
            match sale_cost_pools.get_mut(&key) {
                None => {
                    if cost > 0 && qty > 0 {
                        let line_cost =
                            calculate_line_total(qty, cost).map_err(|e| e.to_string())?;
                        sale_cost_pools.insert(
                            key,
                            SaleProductCostPool::Uniform {
                                unit_cost_cents: cost,
                                total_qty_millie: qty,
                                total_recognized_cost_cents: line_cost,
                            },
                        );
                    } else {
                        sale_cost_pools.insert(key, SaleProductCostPool::AmbiguousOrMissing);
                    }
                }
                Some(SaleProductCostPool::Uniform {
                    unit_cost_cents,
                    total_qty_millie,
                    total_recognized_cost_cents,
                }) => {
                    if cost <= 0 || qty <= 0 || *unit_cost_cents != cost {
                        *sale_cost_pools.get_mut(&key).unwrap() =
                            SaleProductCostPool::AmbiguousOrMissing;
                    } else {
                        let line_cost =
                            calculate_line_total(qty, cost).map_err(|e| e.to_string())?;
                        *total_qty_millie =
                            checked_add_i64(*total_qty_millie, qty, "sale cost pool qty")?;
                        *total_recognized_cost_cents = checked_add_i64(
                            *total_recognized_cost_cents,
                            line_cost,
                            "sale cost pool recognized cost",
                        )?;
                    }
                }
                Some(SaleProductCostPool::AmbiguousOrMissing) => {}
            }
        }

        // Batch-load ALL customer returns referencing these sales in deterministic order for cumulative rounding
        let hist_ret_sql = format!(
            "SELECT r.reference_id, ri.id, ri.product_id, ri.quantity
             FROM returns r
             JOIN return_items ri ON ri.return_id = r.id
             WHERE r.return_type = 'CUSTOMER_RETURN'
               AND r.reference_id IN ({})
             ORDER BY r.created_at ASC, r.id ASC, ri.id ASC",
            in_placeholders(chunk.len())
        );
        let mut r_stmt = conn.prepare(&hist_ret_sql).map_err(|e| e.to_string())?;
        let params_vec3: Vec<&dyn rusqlite::ToSql> =
            chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
        let mut r_rows = r_stmt
            .query(rusqlite::params_from_iter(params_vec3))
            .map_err(|e| e.to_string())?;
        let mut running_returned_qty: HashMap<(String, String), i64> = HashMap::new();
        while let Some(row) = r_rows.next().map_err(|e| e.to_string())? {
            let sid: String = row.get(0).map_err(|e| e.to_string())?;
            let ri_id: String = row.get(1).map_err(|e| e.to_string())?;
            let pid: String = row.get(2).map_err(|e| e.to_string())?;
            let qty: i64 = row.get(3).map_err(|e| e.to_string())?;
            let run_key = (sid, pid);
            let before = running_returned_qty.get(&run_key).copied().unwrap_or(0);
            let after = checked_add_i64(before, qty, "cumulative returned qty")?;
            running_returned_qty.insert(run_key, after);
            return_cumulative_qty_by_item.insert(ri_id, (before, after));
        }
    }

    // Returned COGS & Product Return Aggregations (using LEFT JOIN products)
    let mut returned_cogs_accum: i64 = 0;
    let mut return_item_count_by_ret: HashMap<String, i64> = HashMap::new();
    let mut return_item_total_by_ret: HashMap<String, i64> = HashMap::new();

    for chunk in target_cust_return_ids.chunks(SQL_CHUNK_SIZE) {
        let sql = format!(
            "SELECT ri.id, ri.return_id, ri.product_id, COALESCE(p.name, 'Product ' || ri.product_id), COALESCE(p.unit, ''), COALESCE(i.current_quantity, 0), ri.quantity, ri.total_cents
             FROM return_items ri
             LEFT JOIN products p ON ri.product_id = p.id
             LEFT JOIN inventory i ON i.product_id = ri.product_id
             WHERE ri.return_id IN ({})
             ORDER BY ri.return_id ASC, ri.id ASC",
            in_placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let params_vec: Vec<&dyn rusqlite::ToSql> =
            chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt
            .query(rusqlite::params_from_iter(params_vec))
            .map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let ri_id: String = row.get(0).map_err(|e| e.to_string())?;
            let ret_id: String = row.get(1).map_err(|e| e.to_string())?;
            let prod_id: String = row.get(2).map_err(|e| e.to_string())?;
            let prod_name: String = row.get(3).map_err(|e| e.to_string())?;
            let unit: String = row.get(4).map_err(|e| e.to_string())?;
            let stock: i64 = row.get(5).map_err(|e| e.to_string())?;
            let qty: i64 = row.get(6).map_err(|e| e.to_string())?;
            let total_cents: i64 = row.get(7).map_err(|e| e.to_string())?;

            *return_item_count_by_ret.entry(ret_id.clone()).or_insert(0) += 1;
            let prev_ret_sum = return_item_total_by_ret.get(&ret_id).copied().unwrap_or(0);
            return_item_total_by_ret.insert(
                ret_id.clone(),
                checked_add_i64(prev_ret_sum, total_cents, "return item totals")?,
            );

            let ref_sale_id = cust_return_ref_by_id
                .get(&ret_id)
                .and_then(|opt| opt.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty());

            // Resolve historical return COGS strictly from original sale snapshot (never current catalog cost!)
            let resolved_cost: Option<i64> = match ref_sale_id {
                None => {
                    add_reason(
                        &mut unreliability_reasons,
                        "One or more standalone customer returns lack historical cost provenance.".to_string(),
                    );
                    None
                }
                Some(sale_id) if !valid_referenced_sales.contains(sale_id) => {
                    add_reason(
                        &mut unreliability_reasons,
                        "A linked customer return references a missing or invalid original sale.".to_string(),
                    );
                    None
                }
                Some(sale_id) => match sale_cost_pools.get(&(sale_id.to_string(), prod_id.clone())) {
                    Some(SaleProductCostPool::Uniform {
                        total_qty_millie,
                        total_recognized_cost_cents,
                        ..
                    }) => match return_cumulative_qty_by_item.get(&ri_id) {
                        Some(&(cum_before, cum_after)) if cum_after <= *total_qty_millie => {
                            let c_before = allocate_cumulative_cost(
                                cum_before,
                                *total_qty_millie,
                                *total_recognized_cost_cents,
                            )?;
                            let c_after = allocate_cumulative_cost(
                                cum_after,
                                *total_qty_millie,
                                *total_recognized_cost_cents,
                            )?;
                            Some(checked_sub_i64(c_after, c_before, "cumulative return COGS")?)
                        }
                        _ => {
                            add_reason(
                                &mut unreliability_reasons,
                                "Cumulative returned quantity exceeds the original sold quantity.".to_string(),
                            );
                            None
                        }
                    },
                    Some(SaleProductCostPool::AmbiguousOrMissing) => {
                        add_reason(
                            &mut unreliability_reasons,
                            "Original sale has missing or conflicting historical unit costs for a returned product.".to_string(),
                        );
                        None
                    }
                    None => {
                        add_reason(
                            &mut unreliability_reasons,
                            "A linked customer return item could not be matched to an original sale line.".to_string(),
                        );
                        None
                    }
                },
            };

            let item_cost_ok = resolved_cost.is_some();
            let ret_line_cost = match resolved_cost {
                Some(c) => c,
                None => {
                    has_reliable_cost = false;
                    missing_cost_items_count += 1;
                    0
                }
            };
            returned_cogs_accum =
                checked_add_i64(returned_cogs_accum, ret_line_cost, "returned COGS")?;

            if include_details {
                let entry = product_map.entry(prod_id).or_insert_with(|| ProductAggregate {
                    name: prod_name,
                    unit,
                    current_stock_millie: stock,
                    has_reliable_cost: true,
                    ..Default::default()
                });
                entry.returned_qty_millie =
                    checked_add_i64(entry.returned_qty_millie, qty, "product returned qty")?;
                entry.returned_rev_cents =
                    checked_add_i64(entry.returned_rev_cents, total_cents, "product returned rev")?;
                entry.returned_cost_cents = checked_add_i64(
                    entry.returned_cost_cents,
                    ret_line_cost,
                    "product returned cost",
                )?;
                if !item_cost_ok {
                    entry.has_reliable_cost = false;
                }
            }
        }
    }

    // F03 & F21: Check every customer return header for missing items or mismatched line-item totals
    for (ret_id, &header_total) in &cust_return_total_by_id {
        let item_count = return_item_count_by_ret.get(ret_id).copied().unwrap_or(0);
        if header_total > 0 && item_count == 0 {
            has_reliable_cost = false;
            incomplete_records_count += 1;
            add_reason(
                &mut unreliability_reasons,
                "One or more customer returns have no historical line-item rows.".to_string(),
            );
        } else if item_count > 0 {
            let line_sum = return_item_total_by_ret.get(ret_id).copied().unwrap_or(0);
            if line_sum != header_total {
                has_reliable_cost = false;
                incomplete_records_count += 1;
                add_reason(
                    &mut unreliability_reasons,
                    "One or more customer returns have line-item totals that do not reconcile to the return header.".to_string(),
                );
            }
        }
    }

    // 7. Operating Expenses in range (Phase 7.7)
    let mut expenses_count: i64 = 0;
    let mut total_expenses_cents: i64 = 0;
    let mut expense_cat_map: HashMap<String, (i64, i64)> = HashMap::new();

    {
        let mut stmt = conn
            .prepare(
                "SELECT amount_cents, category, expense_date, created_at
                 FROM expenses",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let amt: i64 = row.get(0).map_err(|e| e.to_string())?;
            let cat: String = row.get(1).map_err(|e| e.to_string())?;
            let exp_date: String = row.get(2).map_err(|e| e.to_string())?;
            let c_at: String = row.get(3).map_err(|e| e.to_string())?;

            if let Some(local_d) = resolve_expense_local_date(&exp_date, &c_at, tz_offset_minutes) {
                if date_in_range(Some(&local_d), start_date, end_date) {
                    expenses_count += 1;
                    total_expenses_cents =
                        checked_add_i64(total_expenses_cents, amt, "total expenses")?;
                    let entry = expense_cat_map.entry(cat).or_insert((0, 0));
                    entry.0 += 1;
                    entry.1 = checked_add_i64(entry.1, amt, "expense category total")?;
                    if let Some(bucket) = trend_map.get_mut(&local_d) {
                        bucket.expenses_cents =
                            checked_add_i64(bucket.expenses_cents, amt, "trend expenses")?;
                        bucket.outflows_cents =
                            checked_add_i64(bucket.outflows_cents, amt, "trend expense outflow")?;
                    }
                }
            }
        }
    }

    let mut category_breakdown: Vec<ExpenseCategoryBreakdownDto> = expense_cat_map
        .into_iter()
        .map(|(category, (count, total_cents))| {
            let share_percentage = if total_expenses_cents > 0 {
                (total_cents as f64 / total_expenses_cents as f64) * 100.0
            } else {
                0.0
            };
            ExpenseCategoryBreakdownDto {
                category,
                count,
                total_cents,
                share_percentage,
            }
        })
        .collect();
    category_breakdown.sort_by(|a, b| {
        b.total_cents
            .cmp(&a.total_cents)
            .then_with(|| a.category.cmp(&b.category))
    });

    // 8. Reconciled Totals & Profitability
    let net_sales_cents = checked_sub_i64(gross_sales_cents, customer_returns_cents, "net sales")?;
    let net_purchases_cents =
        checked_sub_i64(total_purchases_cents, supplier_returns_cents, "net purchases")?;

    let (
        gross_cogs_cents,
        returned_cogs_cents,
        net_cogs_cents,
        gross_profit_cents,
        gross_margin_percentage,
        markup_percentage,
        operating_profit_cents,
    ) = if has_reliable_cost {
        let net_cogs = checked_sub_i64(gross_cogs_accum, returned_cogs_accum, "net COGS")?;
        let gp = checked_sub_i64(net_sales_cents, net_cogs, "gross profit")?;
        let gm_pct = if net_sales_cents > 0 {
            Some((gp as f64 / net_sales_cents as f64) * 100.0)
        } else {
            None
        };
        let mk_pct = if net_cogs > 0 {
            Some((gp as f64 / net_cogs as f64) * 100.0)
        } else {
            None
        };
        let op = checked_sub_i64(gp, total_expenses_cents, "operating profit")?;
        (
            Some(gross_cogs_accum),
            Some(returned_cogs_accum),
            Some(net_cogs),
            Some(gp),
            gm_pct,
            mk_pct,
            Some(op),
        )
    } else {
        (None, None, None, None, None, None, None)
    };

    // 9. Honest Cash Movement Reconciliation (F04)
    let inflows_from_sales_cents = sale_payment_buckets.total()?;
    let inflows_from_credit_settlements_cents = credit_settlement_buckets.total()?;
    let total_inflows_cents = checked_add_i64(
        inflows_from_sales_cents,
        inflows_from_credit_settlements_cents,
        "total inflows",
    )?;
    let confirmed_cash_inflows_cents = checked_add_i64(
        sale_payment_buckets.cash_cents,
        credit_settlement_buckets.cash_cents,
        "confirmed cash inflows",
    )?;
    let confirmed_non_cash_inflows_cents = checked_add_i64(
        sale_payment_buckets.non_cash_confirmed()?,
        credit_settlement_buckets.non_cash_confirmed()?,
        "confirmed non-cash inflows",
    )?;
    let unclassified_inflows_cents = checked_add_i64(
        sale_payment_buckets.other_cents,
        credit_settlement_buckets.other_cents,
        "unclassified inflows",
    )?;

    let outflows_for_purchases_cents = purchase_payment_buckets.total()?;
    let outflows_for_supplier_settlements_cents = supplier_settlement_buckets.total()?;
    let outflows_for_customer_refunds_cents = customer_return_refunds_cents;
    let outflows_for_expenses_cents = total_expenses_cents;
    let total_outflows_cents = checked_add_i64(
        checked_add_i64(
            outflows_for_purchases_cents,
            outflows_for_supplier_settlements_cents,
            "purchase outflows",
        )?,
        checked_add_i64(
            outflows_for_customer_refunds_cents,
            outflows_for_expenses_cents,
            "refund+expense outflows",
        )?,
        "total outflows",
    )?;

    let net_cash_movement_cents =
        checked_sub_i64(total_inflows_cents, total_outflows_cents, "net cash movement")?;

    // Confirmed physical cash outflows strictly exclude expenses (which have no stored payment channel)
    // and any OTHER/unclassified payment methods.
    let confirmed_cash_outflows_cents = checked_add_i64(
        checked_add_i64(
            purchase_payment_buckets.cash_cents,
            supplier_settlement_buckets.cash_cents,
            "confirmed cash purchase+supplier outflows",
        )?,
        customer_refund_buckets.cash_cents,
        "confirmed cash outflows",
    )?;
    let confirmed_non_cash_outflows_cents = checked_add_i64(
        checked_add_i64(
            purchase_payment_buckets.non_cash_confirmed()?,
            supplier_settlement_buckets.non_cash_confirmed()?,
            "confirmed non-cash purchase+supplier outflows",
        )?,
        customer_refund_buckets.non_cash_confirmed()?,
        "confirmed non-cash outflows",
    )?;
    let unclassified_outflows_cents = checked_add_i64(
        checked_add_i64(
            purchase_payment_buckets.other_cents,
            supplier_settlement_buckets.other_cents,
            "unclassified purchase+supplier outflows",
        )?,
        checked_add_i64(
            customer_refund_buckets.other_cents,
            total_expenses_cents,
            "unclassified refund+expense outflows",
        )?,
        "unclassified outflows",
    )?;

    let cash_only_net_movement_cents = checked_sub_i64(
        confirmed_cash_inflows_cents,
        confirmed_cash_outflows_cents,
        "cash only net movement",
    )?;
    let is_cash_classification_complete =
        unclassified_inflows_cents == 0 && unclassified_outflows_cents == 0;

    // 10. Current Live Receivables & Payables Snapshot (no silent .unwrap_or(0)!)
    let (customer_receivables_cents, supplier_payables_cents) = if include_details {
        let cust_due: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(current_credit_cents), 0) FROM customers WHERE is_active = 1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| format!("Failed to load customer receivables snapshot: {}", e))?;
        let supp_due: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(current_outstanding_cents), 0) FROM suppliers WHERE is_active = 1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| format!("Failed to load supplier payables snapshot: {}", e))?;
        (cust_due, supp_due)
    } else {
        (0, 0)
    };

    // 11. Product Performance Lists (including F08 Top by Gross Profit)
    let product_performance = if include_details {
        let all_perf: Vec<ReportProductPerformanceDto> = product_map
            .into_iter()
            .map(|(product_id, acc)| {
                let net_qty = acc.gross_qty_millie - acc.returned_qty_millie;
                let net_rev = acc.gross_rev_cents - acc.returned_rev_cents;
                let net_cost = acc.gross_cost_cents - acc.returned_cost_cents;
                let reliable =
                    acc.has_reliable_cost && (acc.gross_qty_millie > 0 || acc.returned_qty_millie > 0);
                let (total_cost_cents, gross_profit_cents, margin_percentage) = if reliable {
                    let gp = net_rev - net_cost;
                    let m = if net_rev > 0 {
                        Some((gp as f64 / net_rev as f64) * 100.0)
                    } else {
                        None
                    };
                    (Some(net_cost), Some(gp), m)
                } else {
                    (None, None, None)
                };
                ReportProductPerformanceDto {
                    product_id,
                    product_name: acc.name,
                    unit: acc.unit,
                    current_stock_millie: acc.current_stock_millie,
                    gross_quantity_sold_millie: acc.gross_qty_millie,
                    returned_quantity_millie: acc.returned_qty_millie,
                    net_quantity_sold_millie: net_qty,
                    gross_revenue_cents: acc.gross_rev_cents,
                    returned_revenue_cents: acc.returned_rev_cents,
                    net_revenue_cents: net_rev,
                    total_cost_cents,
                    gross_profit_cents,
                    margin_percentage,
                    has_reliable_cost: reliable,
                }
            })
            .collect();

        let unreliable_cost_products_count = all_perf
            .iter()
            .filter(|p| {
                (p.gross_quantity_sold_millie > 0 || p.returned_quantity_millie > 0)
                    && !p.has_reliable_cost
            })
            .count() as i64;

        let mut top_by_quantity: Vec<ReportProductPerformanceDto> = all_perf
            .iter()
            .filter(|p| p.gross_quantity_sold_millie > 0)
            .cloned()
            .collect();
        top_by_quantity.sort_by(|a, b| {
            b.net_quantity_sold_millie
                .cmp(&a.net_quantity_sold_millie)
                .then_with(|| b.net_revenue_cents.cmp(&a.net_revenue_cents))
                .then_with(|| a.product_id.cmp(&b.product_id))
        });
        top_by_quantity.truncate(10);

        let mut top_by_revenue: Vec<ReportProductPerformanceDto> = all_perf
            .iter()
            .filter(|p| p.gross_quantity_sold_millie > 0 || p.returned_quantity_millie > 0)
            .cloned()
            .collect();
        top_by_revenue.sort_by(|a, b| {
            b.net_revenue_cents
                .cmp(&a.net_revenue_cents)
                .then_with(|| b.net_quantity_sold_millie.cmp(&a.net_quantity_sold_millie))
                .then_with(|| a.product_id.cmp(&b.product_id))
        });
        top_by_revenue.truncate(10);

        let mut top_by_gross_profit: Vec<ReportProductPerformanceDto> = all_perf
            .iter()
            .filter(|p| p.has_reliable_cost && p.gross_profit_cents.is_some())
            .cloned()
            .collect();
        top_by_gross_profit.sort_by(|a, b| {
            b.gross_profit_cents
                .unwrap_or(i64::MIN)
                .cmp(&a.gross_profit_cents.unwrap_or(i64::MIN))
                .then_with(|| b.net_revenue_cents.cmp(&a.net_revenue_cents))
                .then_with(|| a.product_id.cmp(&b.product_id))
        });
        top_by_gross_profit.truncate(10);

        let mut low_velocity_products = all_perf;
        low_velocity_products.sort_by(|a, b| {
            a.net_quantity_sold_millie
                .cmp(&b.net_quantity_sold_millie)
                .then_with(|| a.net_revenue_cents.cmp(&b.net_revenue_cents))
                .then_with(|| a.product_name.cmp(&b.product_name))
        });
        low_velocity_products.truncate(10);

        ReportsProductPerformanceSectionDto {
            top_by_quantity,
            top_by_revenue,
            top_by_gross_profit,
            low_velocity_products,
            unreliable_cost_products_count,
        }
    } else {
        ReportsProductPerformanceSectionDto {
            top_by_quantity: Vec::new(),
            top_by_revenue: Vec::new(),
            top_by_gross_profit: Vec::new(),
            low_velocity_products: Vec::new(),
            unreliable_cost_products_count: 0,
        }
    };

    let sold_quantities_by_unit: Vec<UnitQuantitySummaryDto> = sold_qty_by_unit_map
        .into_iter()
        .map(|(unit, quantity_millie)| UnitQuantitySummaryDto {
            unit,
            quantity_millie,
        })
        .collect();

    let mut daily_trend: Vec<ReportDailyTrendPointDto> = if include_details {
        trend_map
            .into_iter()
            .map(|(date, b)| ReportDailyTrendPointDto {
                date,
                gross_sales_cents: b.gross_sales_cents,
                net_sales_cents: b.gross_sales_cents - b.customer_returns_cents,
                expenses_cents: b.expenses_cents,
                net_cash_movement_cents: b.inflows_cents - b.outflows_cents,
            })
            .collect()
    } else {
        Vec::new()
    };
    daily_trend.sort_by(|a, b| a.date.cmp(&b.date));

    Ok(ReportsAnalyticsDto {
        start_date: start_date.to_string(),
        end_date: end_date.to_string(),
        day_count,
        sales: ReportsSalesSummaryDto {
            completed_sales_count,
            gross_sales_cents,
            paid_at_sale_cents,
            credit_extended_cents,
            credit_sales_count,
            average_bill_value_cents,
            total_items_sold_millie,
            sold_quantities_by_unit,
            customer_returns_count,
            linked_customer_returns_count,
            standalone_customer_returns_count,
            customer_returns_cents,
            customer_return_debt_reduction_cents,
            customer_return_refunds_cents,
            net_sales_cents,
            sales_split_balanced: checked_add_i64(paid_at_sale_cents, credit_extended_cents, "sales split")?
                == gross_sales_cents,
        },
        collections: ReportsCollectionsSummaryDto {
            sale_payments_cash_cents: sale_payment_buckets.cash_cents,
            sale_payments_upi_cents: sale_payment_buckets.upi_cents,
            sale_payments_card_bank_cents: sale_payment_buckets.card_bank_cents,
            sale_payments_other_cents: sale_payment_buckets.other_cents,
            total_sale_payments_cents: inflows_from_sales_cents,
            credit_settlements_count,
            credit_settlements_cash_cents: credit_settlement_buckets.cash_cents,
            credit_settlements_upi_cents: credit_settlement_buckets.upi_cents,
            credit_settlements_card_bank_cents: credit_settlement_buckets.card_bank_cents,
            credit_settlements_other_cents: credit_settlement_buckets.other_cents,
            total_credit_settlements_cents: inflows_from_credit_settlements_cents,
            total_inflows_cents,
            cash_inflows_cents: confirmed_cash_inflows_cents,
        },
        purchases_and_payables: ReportsPurchasesSummaryDto {
            purchases_count,
            fully_paid_purchases_count,
            partially_paid_purchases_count,
            credit_purchases_count,
            total_purchases_cents,
            paid_at_purchase_cents,
            credit_at_purchase_cents,
            supplier_returns_count,
            linked_supplier_returns_count,
            standalone_supplier_returns_count,
            supplier_returns_cents,
            supplier_return_payable_reduction_cents,
            supplier_refunds_received_cents: 0,
            net_purchases_cents,
            supplier_settlements_count,
            supplier_settlements_cents: outflows_for_supplier_settlements_cents,
            purchase_outflows_cash_cents: combined_purchase_outflows.cash_cents,
            purchase_outflows_upi_cents: combined_purchase_outflows.upi_cents,
            purchase_outflows_card_bank_cents: combined_purchase_outflows.card_bank_cents,
            purchase_outflows_other_cents: combined_purchase_outflows.other_cents,
            total_purchase_outflows_cents: combined_purchase_outflows.total()?,
            purchases_split_balanced: checked_add_i64(
                paid_at_purchase_cents,
                credit_at_purchase_cents,
                "purchases split",
            )? == total_purchases_cents,
        },
        expenses: ReportsExpensesSummaryDto {
            expenses_count,
            total_expenses_cents,
            category_breakdown,
        },
        profitability: ReportsProfitabilitySummaryDto {
            gross_cogs_cents,
            returned_cogs_cents,
            net_cogs_cents,
            gross_profit_cents,
            gross_margin_percentage,
            markup_percentage,
            operating_profit_cents,
            has_reliable_cost,
            missing_cost_items_count,
            incomplete_records_count,
            unreliability_reasons,
        },
        cash_movement: ReportsCashMovementDto {
            inflows_from_sales_cents,
            inflows_from_credit_settlements_cents,
            total_inflows_cents,
            outflows_for_purchases_cents,
            outflows_for_supplier_settlements_cents,
            outflows_for_customer_refunds_cents,
            outflows_for_expenses_cents,
            total_outflows_cents,
            net_cash_movement_cents,
            cash_only_net_movement_cents,
            confirmed_cash_inflows_cents,
            confirmed_cash_outflows_cents,
            confirmed_non_cash_inflows_cents,
            confirmed_non_cash_outflows_cents,
            unclassified_inflows_cents,
            unclassified_outflows_cents,
            is_cash_classification_complete,
        },
        outstanding_snapshot: ReportsOutstandingSnapshotDto {
            customer_receivables_cents,
            supplier_payables_cents,
            net_working_receivable_cents: checked_sub_i64(
                customer_receivables_cents,
                supplier_payables_cents,
                "net working receivable",
            )?,
        },
        product_performance,
        credit_sales_details,
        daily_trend,
        comparison: None,
    })
}

pub fn get_reports_analytics_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    start_date: String,
    end_date: String,
    compare_previous: Option<bool>,
) -> Result<ReportsAnalyticsDto, String> {
    get_reports_analytics_with_tz_inner(db, session, start_date, end_date, compare_previous, None)
}

pub fn get_reports_analytics_with_tz_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    start_date: String,
    end_date: String,
    compare_previous: Option<bool>,
    tz_offset_minutes: Option<i32>,
) -> Result<ReportsAnalyticsDto, String> {
    let trimmed_start = start_date.trim().to_string();
    let trimmed_end = end_date.trim().to_string();

    let (sy, sm, sd) = parse_and_validate_ymd(&trimmed_start, 2000, 2100)?;
    let (ey, em, ed) = parse_and_validate_ymd(&trimmed_end, 2000, 2100)?;
    let start_days = ymd_to_days(sy, sm, sd);
    let end_days = ymd_to_days(ey, em, ed);

    if start_days > end_days {
        return Err("Start date must be on or before end date".to_string());
    }

    let day_count = end_days - start_days + 1;
    if day_count > MAX_REPORT_RANGE_DAYS {
        return Err(format!(
            "Report range cannot exceed {} days",
            MAX_REPORT_RANGE_DAYS
        ));
    }

    let effective_tz = tz_offset_minutes.unwrap_or(0);
    let identity = session.get_identity()?;
    let should_compare = compare_previous.unwrap_or(false);

    db.with_connection(|conn| {
        AuthorizationService::authorize(conn, &identity, PermissionKey::Reports.as_str())?;

        // Consistent read snapshot across all tables (zero mutations).
        let tx = conn.transaction_with_behavior(TransactionBehavior::Deferred)?;

        let mut report = compute_period_analytics(
            &tx,
            &trimmed_start,
            &trimmed_end,
            day_count,
            effective_tz,
            true,
        )
        .map_err(crate::engine::EngineError::DatabaseError)?;

        if should_compare {
            let prev_end_days = start_days - 1;
            let prev_start_days = start_days - day_count;
            let prev_start = format_days(prev_start_days);
            let prev_end = format_days(prev_end_days);
            let prev = compute_period_analytics(
                &tx,
                &prev_start,
                &prev_end,
                day_count,
                effective_tz,
                false,
            )
            .map_err(crate::engine::EngineError::DatabaseError)?;

            let operating_profit_delta_cents = match (
                report.profitability.operating_profit_cents,
                prev.profitability.operating_profit_cents,
            ) {
                (Some(cur), Some(prv)) => Some(
                    checked_sub_i64(cur, prv, "operating profit delta")
                        .map_err(crate::engine::EngineError::DatabaseError)?,
                ),
                _ => None,
            };

            report.comparison = Some(ReportsPeriodComparisonDto {
                prev_start_date: prev_start,
                prev_end_date: prev_end,
                prev_gross_sales_cents: prev.sales.gross_sales_cents,
                prev_net_sales_cents: prev.sales.net_sales_cents,
                prev_expenses_cents: prev.expenses.total_expenses_cents,
                prev_net_cash_movement_cents: prev.cash_movement.net_cash_movement_cents,
                prev_operating_profit_cents: prev.profitability.operating_profit_cents,
                gross_sales_delta_cents: checked_sub_i64(
                    report.sales.gross_sales_cents,
                    prev.sales.gross_sales_cents,
                    "gross sales delta",
                )
                .map_err(crate::engine::EngineError::DatabaseError)?,
                net_sales_delta_cents: checked_sub_i64(
                    report.sales.net_sales_cents,
                    prev.sales.net_sales_cents,
                    "net sales delta",
                )
                .map_err(crate::engine::EngineError::DatabaseError)?,
                expenses_delta_cents: checked_sub_i64(
                    report.expenses.total_expenses_cents,
                    prev.expenses.total_expenses_cents,
                    "expenses delta",
                )
                .map_err(crate::engine::EngineError::DatabaseError)?,
                net_cash_movement_delta_cents: checked_sub_i64(
                    report.cash_movement.net_cash_movement_cents,
                    prev.cash_movement.net_cash_movement_cents,
                    "net cash movement delta",
                )
                .map_err(crate::engine::EngineError::DatabaseError)?,
                operating_profit_delta_cents,
                gross_sales_delta_pct: delta_pct(
                    report.sales.gross_sales_cents,
                    prev.sales.gross_sales_cents,
                ),
                net_sales_delta_pct: delta_pct(
                    report.sales.net_sales_cents,
                    prev.sales.net_sales_cents,
                ),
                expenses_delta_pct: delta_pct(
                    report.expenses.total_expenses_cents,
                    prev.expenses.total_expenses_cents,
                ),
            });
        }

        tx.rollback()?;
        Ok(report)
    })
    .map_err(|e| e.to_string())
}

/// F12: Authorized expense drill-down for a report date range and optional category.
/// Requires BOTH `REPORTS` AND `EXPENSES` permissions.
pub fn get_report_expense_details_with_tz_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    start_date: String,
    end_date: String,
    category: Option<String>,
    tz_offset_minutes: Option<i32>,
) -> Result<ReportExpenseDetailsResponseDto, String> {
    let trimmed_start = start_date.trim().to_string();
    let trimmed_end = end_date.trim().to_string();
    let (sy, sm, sd) = parse_and_validate_ymd(&trimmed_start, 2000, 2100)?;
    let (ey, em, ed) = parse_and_validate_ymd(&trimmed_end, 2000, 2100)?;
    if ymd_to_days(sy, sm, sd) > ymd_to_days(ey, em, ed) {
        return Err("Start date must be on or before end date".to_string());
    }

    let filter_cat = category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"))
        .map(|s| s.to_ascii_uppercase());

    let effective_tz = tz_offset_minutes.unwrap_or(0);
    let identity = session.get_identity()?;

    db.with_connection(|conn| {
        AuthorizationService::authorize(conn, &identity, PermissionKey::Reports.as_str())?;
        AuthorizationService::authorize(conn, &identity, PermissionKey::Expenses.as_str())?;

        let mut stmt = conn.prepare(
            "SELECT e.id, e.expense_name, e.category, e.amount_cents, e.expense_date, e.notes, e.user_id, u.username, e.created_at
             FROM expenses e
             LEFT JOIN users u ON e.user_id = u.id
             ORDER BY e.expense_date DESC, e.created_at DESC, e.id DESC",
        )?;

        let mut items = Vec::new();
        let mut total_count: i64 = 0;
        let mut total_amount_cents: i64 = 0;
        let mut truncated = false;

        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let expense_name: String = row.get(1)?;
            let cat: String = row.get(2)?;
            let amount_cents: i64 = row.get(3)?;
            let raw_date: String = row.get(4)?;
            let notes: Option<String> = row.get(5)?;
            let user_id: String = row.get(6)?;
            let user_name: Option<String> = row.get(7)?;
            let created_at: String = row.get(8)?;

            if let Some(ref wanted) = filter_cat {
                if !cat.eq_ignore_ascii_case(wanted) {
                    continue;
                }
            }

            if let Some(local_d) = resolve_expense_local_date(&raw_date, &created_at, effective_tz) {
                if date_in_range(Some(&local_d), &trimmed_start, &trimmed_end) {
                    total_count += 1;
                    total_amount_cents = checked_add_i64(total_amount_cents, amount_cents, "expense drilldown total")
                        .map_err(crate::engine::EngineError::DatabaseError)?;
                    if items.len() < MAX_EXPENSE_DRILLDOWN_ROWS {
                        let expense_time = raw_date
                            .split_once(' ')
                            .map(|(_, t)| t.trim().to_string())
                            .filter(|t| !t.is_empty());
                        items.push(ReportExpenseDetailItemDto {
                            id,
                            expense_name,
                            category: cat,
                            amount_cents,
                            expense_date: local_d,
                            expense_time,
                            notes,
                            user_id,
                            user_name,
                        });
                    } else {
                        truncated = true;
                    }
                }
            }
        }

        Ok(ReportExpenseDetailsResponseDto {
            start_date: trimmed_start,
            end_date: trimmed_end,
            category: filter_cat,
            total_count,
            total_amount_cents,
            truncated,
            items,
        })
    })
    .map_err(|e| e.to_string())
}
