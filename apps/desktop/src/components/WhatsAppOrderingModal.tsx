import React, { useState, useEffect } from "react";
import type {
  ProductForSale,
  CustomerSummary,
  WhatsAppConfigDto,
  WhatsAppOrderingLinkResponse,
  WhatsAppOrderParseResult,
  WhatsAppOrderItemInput,
} from "@merchant-os/shared";
import { whatsappService } from "../services";
import { formatCurrencyInr, formatLineTotalInr } from "../utils/currency-display";
import { formatStockBadgeInStock, formatStockWithUnit } from "../utils/stock-display";

interface WhatsAppOrderingModalProps {
  isOpen: boolean;
  onClose: () => void;
  products: ProductForSale[];
  customers: CustomerSummary[];
  onOrderCreated: (orderId: string) => void;
  showNotification: (msg: string, type: "success" | "error" | "info") => void;
  isAdmin: boolean;
}

export const WhatsAppOrderingModal: React.FC<WhatsAppOrderingModalProps> = ({
  isOpen,
  onClose,
  products,
  customers,
  onOrderCreated,
  showNotification,
  isAdmin,
}) => {
  const [activeTab, setActiveTab] = useState<"link" | "intake" | "settings">("link");
  const [config, setConfig] = useState<WhatsAppConfigDto | null>(null);
  const [loadingConfig, setLoadingConfig] = useState(false);

  // Mode A: Shareable Link state
  const [linkCustomerPhone, setLinkCustomerPhone] = useState("");
  const [linkCustomerName, setLinkCustomerName] = useState("");
  const [selectedProductId, setSelectedProductId] = useState("");
  const [selectedQty, setSelectedQty] = useState(1);
  const [linkItems, setLinkItems] = useState<WhatsAppOrderItemInput[]>([]);
  const [linkNotes, setLinkNotes] = useState("");
  const [generatedLink, setGeneratedLink] = useState<WhatsAppOrderingLinkResponse | null>(null);
  const [isGeneratingLink, setIsGeneratingLink] = useState(false);

  // Mode B: Message Intake state
  const [rawMessage, setRawMessage] = useState("");
  const [intakePhone, setIntakePhone] = useState("");
  const [intakeName, setIntakeName] = useState("");
  const [parseResult, setParseResult] = useState<WhatsAppOrderParseResult | null>(null);
  const [isParsing, setIsParsing] = useState(false);
  const [isCreatingOrder, setIsCreatingOrder] = useState(false);

  // Settings state
  const [settingsEnabled, setSettingsEnabled] = useState(true);
  const [settingsPhone, setSettingsPhone] = useState("");
  const [settingsDisplayName, setSettingsDisplayName] = useState("");
  const [settingsWelcome, setSettingsWelcome] = useState("");
  const [settingsVerifyToken, setSettingsVerifyToken] = useState("");
  const [settingsAppSecret, setSettingsAppSecret] = useState("");
  const [isSavingSettings, setIsSavingSettings] = useState(false);

  // Load config on modal open
  useEffect(() => {
    if (isOpen) {
      void loadConfig();
    }
  }, [isOpen]);

  const loadConfig = async () => {
    setLoadingConfig(true);
    try {
      const cfg = await whatsappService.getWhatsAppConfig();
      setConfig(cfg);
      setSettingsEnabled(cfg.enabled);
      setSettingsPhone(cfg.businessPhone || "");
      setSettingsDisplayName(cfg.displayName || "");
      setSettingsWelcome(cfg.welcomeMessage || "");
      setSettingsVerifyToken(cfg.webhookVerifyToken || "");
    } catch (err) {
      console.error("Failed to load WhatsApp config:", err);
    } finally {
      setLoadingConfig(false);
    }
  };

  if (!isOpen) return null;

  // Link Generator Actions
  const handleAddItemToLink = () => {
    if (!selectedProductId) return;
    const prod = products.find((p) => p.id === selectedProductId);
    if (!prod) return;

    const existingIdx = linkItems.findIndex((it) => it.productId === prod.id);
    if (existingIdx >= 0) {
      const updated = [...linkItems];
      const existingItem = updated[existingIdx];
      if (existingItem) {
        existingItem.quantity += selectedQty * 1000;
        setLinkItems(updated);
      }
    } else {
      setLinkItems([
        ...linkItems,
        {
          productId: prod.id,
          productName: prod.name,
          quantity: selectedQty * 1000,
        },
      ]);
    }
    setSelectedProductId("");
    setSelectedQty(1);
    setGeneratedLink(null);
  };

  const handleRemoveLinkItem = (index: number) => {
    setLinkItems(linkItems.filter((_, i) => i !== index));
    setGeneratedLink(null);
  };

  const handleGenerateLink = async () => {
    setIsGeneratingLink(true);
    try {
      const res = await whatsappService.generateWhatsAppOrderingLink({
        customerPhone: linkCustomerPhone.trim() || null,
        customerName: linkCustomerName.trim() || null,
        items: linkItems,
        notes: linkNotes.trim() || null,
      });
      setGeneratedLink(res);
      showNotification("WhatsApp ordering link generated successfully!", "success");
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to generate link", "error");
    } finally {
      setIsGeneratingLink(false);
    }
  };

  const handleCopyLink = () => {
    if (!generatedLink) return;
    navigator.clipboard.writeText(generatedLink.url);
    showNotification("Copied WhatsApp link to clipboard!", "success");
  };

  // Intake Actions
  const handleParseMessage = async () => {
    if (!rawMessage.trim()) {
      showNotification("Please paste a WhatsApp message to parse", "error");
      return;
    }
    setIsParsing(true);
    try {
      const result = await whatsappService.parseWhatsAppMessage({
        messageText: rawMessage,
        senderPhone: intakePhone.trim() || null,
        senderName: intakeName.trim() || null,
      });
      setParseResult(result);
      if (result.customerPhone && !intakePhone) {
        setIntakePhone(result.customerPhone);
      }
      if (result.customerName && !intakeName) {
        setIntakeName(result.customerName);
      }
      if (result.items.length === 0) {
        showNotification("No matching products found in the message.", "info");
      } else {
        showNotification(`Matched ${result.items.length} product(s) from message!`, "success");
      }
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to parse message", "error");
    } finally {
      setIsParsing(false);
    }
  };

  const handleCreateOrderFromIntake = async () => {
    if (!parseResult || parseResult.items.length === 0) {
      showNotification("No valid items to create order", "error");
      return;
    }
    const phone = (intakePhone || parseResult.customerPhone || "").trim();
    if (!phone) {
      showNotification("Customer phone number is required to create WhatsApp order", "error");
      return;
    }

    setIsCreatingOrder(true);
    try {
      const order = await whatsappService.createOrderFromWhatsApp({
        messageText: rawMessage,
        customerPhone: phone,
        customerName: (intakeName || parseResult.customerName || "").trim() || null,
        items: parseResult.items.map((it) => ({
          productId: it.productId,
          productName: it.productName,
          quantity: it.quantity,
        })),
        notes: parseResult.notes,
      });

      showNotification(`Order ${order.orderNumber} created as DRAFT!`, "success");
      onOrderCreated(order.id);
      onClose();
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to create order from WhatsApp", "error");
    } finally {
      setIsCreatingOrder(false);
    }
  };

  // Settings Actions
  const handleSaveSettings = async () => {
    if (!isAdmin) {
      showNotification("Only administrators can update WhatsApp settings", "error");
      return;
    }
    setIsSavingSettings(true);
    try {
      const updated = await whatsappService.saveWhatsAppConfig({
        enabled: settingsEnabled,
        businessPhone: settingsPhone,
        displayName: settingsDisplayName || null,
        welcomeMessage: settingsWelcome || null,
        webhookVerifyToken: settingsVerifyToken || null,
        appSecret: settingsAppSecret.trim() ? settingsAppSecret.trim() : null,
      });
      setConfig(updated);
      showNotification("WhatsApp settings saved successfully!", "success");
    } catch (err: any) {
      showNotification(err?.toString() || "Failed to save settings", "error");
    } finally {
      setIsSavingSettings(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-container"
        style={{ maxWidth: "760px", width: "95%" }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="modal-header">
          <div style={{ display: "flex", alignItems: "center", gap: "0.6rem" }}>
            <span style={{ fontSize: "1.5rem" }}>💬</span>
            <div>
              <h2 className="modal-title" style={{ margin: 0 }}>WhatsApp Ordering Hub</h2>
              <p className="modal-subtitle">
                Zero-credential sovereign ordering links &amp; message intake for advance customer orders.
              </p>
            </div>
          </div>
          <button type="button" className="modal-close-btn" aria-label="Close modal" onClick={onClose}>
            &times;
          </button>
        </div>

        {/* Tab Switcher */}
        <div style={{ display: "flex", gap: "0.5rem", flexWrap: "wrap", borderBottom: "1px solid var(--border-subtle)", padding: "0.75rem 1.5rem 0", flexShrink: 0, background: "#FFFFFF" }}>
          <button
            type="button"
            className={`filter-pill-btn ${activeTab === "link" ? "active" : ""}`}
            onClick={() => setActiveTab("link")}
          >
            🔗 Shareable Link & Catalog
          </button>
          <button
            type="button"
            className={`filter-pill-btn ${activeTab === "intake" ? "active" : ""}`}
            onClick={() => setActiveTab("intake")}
          >
            📥 WhatsApp Message Intake
          </button>
          <button
            type="button"
            className={`filter-pill-btn ${activeTab === "settings" ? "active" : ""}`}
            onClick={() => setActiveTab("settings")}
          >
            ⚙️ Settings & Webhook
          </button>
        </div>

        {/* Modal Body */}
        <div className="modal-body">
          {/* TAB 1: SHAREABLE LINK */}
          {activeTab === "link" && (
            <div style={{ display: "flex", flexDirection: "column", gap: "1rem" }}>
              <div style={{ background: "var(--bg-card-hover)", padding: "0.75rem 1rem", borderRadius: "0.5rem", border: "1px solid var(--border-subtle)", fontSize: "0.85rem", color: "var(--text-secondary)" }}>
                💡 <strong>Mode A (100% Offline):</strong> Generate a prefilled WhatsApp link (<code>wa.me</code>) containing your store items and authoritative prices. Share this link with customers via WhatsApp, QR code, or SMS with zero API credentials.
              </div>

              {/* Customer selection (optional) */}
              <div className="whatsapp-grid-3" style={{ display: "grid", gridTemplateColumns: "1fr 1fr 1fr", gap: "0.75rem" }}>
                <div>
                  <label className="form-label">Customer Phone (Optional):</label>
                  <input
                    type="text"
                    className="input-field"
                    placeholder="e.g. 9876543210"
                    value={linkCustomerPhone}
                    onChange={(e) => setLinkCustomerPhone(e.target.value)}
                  />
                </div>
                <div>
                  <label className="form-label">Customer Name (Optional):</label>
                  <input
                    type="text"
                    className="input-field"
                    placeholder="e.g. Ramesh Kumar"
                    value={linkCustomerName}
                    onChange={(e) => setLinkCustomerName(e.target.value)}
                  />
                </div>
                <div>
                  <label className="form-label">Select from Khata:</label>
                  <select
                    className="input-field"
                    onChange={(e) => {
                      const c = customers.find((cust) => cust.id === e.target.value);
                      if (c) {
                        setLinkCustomerPhone(c.phone || "");
                        setLinkCustomerName(c.name);
                      }
                    }}
                  >
                    <option value="">-- Choose Customer --</option>
                    {customers.map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.name} {c.phone ? `(${c.phone})` : ""}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              {/* Product Selector */}
              <div>
                <label className="form-label">Add Catalog Products to Order Link:</label>
                <div style={{ display: "flex", gap: "0.5rem", flexWrap: "wrap" }}>
                  <select
                    className="input-field"
                    style={{ flex: "1 1 200px", minWidth: 0 }}
                    value={selectedProductId}
                    onChange={(e) => setSelectedProductId(e.target.value)}
                  >
                    <option value="">-- Choose Product from Catalog --</option>
                    {products.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name} — {formatCurrencyInr(p.sellingPriceCents)} ({formatStockBadgeInStock(p.currentQuantity, p.unit)})
                      </option>
                    ))}
                  </select>
                  <input
                    type="number"
                    min="1"
                    className="input-field"
                    style={{ width: "90px" }}
                    placeholder="Qty"
                    value={selectedQty}
                    onChange={(e) => setSelectedQty(Math.max(1, parseInt(e.target.value, 10) || 1))}
                  />
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={handleAddItemToLink}
                    disabled={!selectedProductId}
                  >
                    + Add
                  </button>
                </div>
              </div>

              {/* Selected Items Table */}
              {linkItems.length > 0 && (
                <div style={{ border: "1px solid var(--border-subtle)", borderRadius: "0.5rem", overflowX: "auto" }}>
                  <table style={{ width: "100%", borderCollapse: "collapse", fontSize: "0.85rem" }}>
                    <thead>
                      <tr style={{ background: "var(--bg-card-hover)", borderBottom: "1px solid var(--border-subtle)", textAlign: "left" }}>
                        <th style={{ padding: "0.5rem 0.75rem" }}>Product</th>
                        <th style={{ padding: "0.5rem 0.75rem", width: "90px" }}>Quantity</th>
                        <th style={{ padding: "0.5rem 0.75rem", width: "100px", textAlign: "right" }}>Price</th>
                        <th style={{ padding: "0.5rem 0.75rem", width: "60px", textAlign: "center" }}>Action</th>
                      </tr>
                    </thead>
                    <tbody>
                      {linkItems.map((item, idx) => {
                        const prod = products.find((p) => p.id === item.productId);
                        const unitPrice = prod ? prod.sellingPriceCents : 0;
                        return (
                          <tr key={idx} style={{ borderBottom: "1px solid var(--border-subtle)" }}>
                            <td style={{ padding: "0.5rem 0.75rem" }}>{item.productName || prod?.name}</td>
                            <td style={{ padding: "0.5rem 0.75rem" }}>{formatStockWithUnit(item.quantity, prod?.unit)}</td>
                            <td style={{ padding: "0.5rem 0.75rem", textAlign: "right" }}>{formatLineTotalInr(item.quantity, unitPrice)}</td>
                            <td style={{ padding: "0.5rem 0.75rem", textAlign: "center" }}>
                              <button
                                type="button"
                                style={{ background: "none", border: "none", color: "var(--accent-red)", cursor: "pointer" }}
                                onClick={() => handleRemoveLinkItem(idx)}
                              >
                                &times;
                              </button>
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              )}

              {/* Notes */}
              <div>
                <label className="form-label">Order Instructions / Notes (Optional):</label>
                <input
                  type="text"
                  className="input-field"
                  placeholder="e.g. Please keep ready by 5 PM"
                  value={linkNotes}
                  onChange={(e) => setLinkNotes(e.target.value)}
                />
              </div>

              {/* Generate Button */}
              <button
                type="button"
                className="btn btn-whatsapp"
                onClick={handleGenerateLink}
                disabled={linkItems.length === 0 || isGeneratingLink}
                style={{ width: "100%", justifyContent: "center", padding: "0.65rem" }}
              >
                {isGeneratingLink ? "Generating..." : "⚡ Generate WhatsApp Ordering Link"}
              </button>

              {/* Generated Result */}
              {generatedLink && (
                <div style={{ marginTop: "0.5rem", padding: "1rem", background: "var(--bg-card-hover)", borderRadius: "0.5rem", border: "1px solid #86EFAC" }}>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "0.5rem" }}>
                    <span style={{ fontWeight: 600, color: "var(--accent-green)", fontSize: "0.9rem" }}>
                      &check; WhatsApp Link Ready
                    </span>
                    <span style={{ fontSize: "0.85rem", fontWeight: 600 }}>
                      Total: {formatCurrencyInr(generatedLink.estimatedTotalCents)}
                    </span>
                  </div>
                  <div style={{ background: "var(--bg-app)", padding: "0.6rem", borderRadius: "0.35rem", fontSize: "0.78rem", wordBreak: "break-all", fontFamily: "monospace", marginBottom: "0.75rem" }}>
                    {generatedLink.url}
                  </div>
                  <div style={{ display: "flex", gap: "0.5rem" }}>
                    <button type="button" className="btn btn-secondary" style={{ flex: 1 }} onClick={handleCopyLink}>
                      📋 Copy Link
                    </button>
                    <a
                      href={generatedLink.url}
                      target="_blank"
                      rel="noopener noreferrer"
                      className="btn btn-whatsapp"
                      style={{ flex: 1, textDecoration: "none", textAlign: "center", justifyContent: "center" }}
                    >
                      💬 Open in WhatsApp
                    </a>
                  </div>
                </div>
              )}
            </div>
          )}

          {/* TAB 2: MESSAGE INTAKE */}
          {activeTab === "intake" && (
            <div style={{ display: "flex", flexDirection: "column", gap: "1rem" }}>
              <div style={{ background: "var(--bg-card-hover)", padding: "0.75rem 1rem", borderRadius: "0.5rem", border: "1px solid var(--border-subtle)", fontSize: "0.85rem", color: "var(--text-secondary)" }}>
                📥 <strong>Message Intake Parser:</strong> Paste any message received from a customer on WhatsApp. The engine extracts products, validates them against your authoritative SQLite catalog, and creates an advance <strong>DRAFT</strong> order. Stock is never deducted until you confirm the sale!
              </div>

              {/* Message Input */}
              <div>
                <label className="form-label">Paste WhatsApp Message Text:</label>
                <textarea
                  className="input-field"
                  rows={5}
                  placeholder={`Example message:\n*ORDER REQUEST*\n• 2 x Parle-G [ID: prod_1]\n• 1 x Tata Salt\nPlease pack for evening pickup.`}
                  value={rawMessage}
                  onChange={(e) => setRawMessage(e.target.value)}
                  style={{ fontFamily: "monospace", fontSize: "0.85rem", resize: "vertical" }}
                />
              </div>

              {/* Optional Phone & Name */}
              <div className="whatsapp-grid-2" style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "0.75rem" }}>
                <div>
                  <label className="form-label">Sender / Customer Phone (*):</label>
                  <input
                    type="text"
                    className="input-field"
                    placeholder="e.g. 9876543210"
                    value={intakePhone}
                    onChange={(e) => setIntakePhone(e.target.value)}
                  />
                </div>
                <div>
                  <label className="form-label">Customer Name (Optional):</label>
                  <input
                    type="text"
                    className="input-field"
                    placeholder="e.g. Sunita Devi"
                    value={intakeName}
                    onChange={(e) => setIntakeName(e.target.value)}
                  />
                </div>
              </div>

              {/* Parse Button */}
              <button
                type="button"
                className="btn btn-secondary"
                onClick={handleParseMessage}
                disabled={!rawMessage.trim() || isParsing}
                style={{ width: "100%", justifyContent: "center" }}
              >
                {isParsing ? "Parsing Catalog Matches..." : "🔍 Parse & Match Catalog Products"}
              </button>

              {/* Parsed Result Preview */}
              {parseResult && (
                <div style={{ border: "1px solid var(--border-subtle)", borderRadius: "0.5rem", padding: "1rem", background: "var(--bg-card-hover)" }}>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "0.75rem" }}>
                    <span style={{ fontWeight: 600, fontSize: "0.95rem" }}>
                      Matched Products ({parseResult.items.length})
                    </span>
                    <span style={{ fontWeight: 700, color: "var(--accent-blue)", fontSize: "1rem" }}>
                      Authoritative Total: {formatCurrencyInr(parseResult.estimatedTotalCents)}
                    </span>
                  </div>

                  {parseResult.items.length === 0 ? (
                    <div style={{ color: "var(--accent-red)", fontSize: "0.85rem" }}>
                      No recognized products matched in the message. Check product names or IDs.
                    </div>
                  ) : (
                    <div style={{ overflowX: "auto", marginBottom: "0.75rem" }}>
                    <table style={{ width: "100%", borderCollapse: "collapse", fontSize: "0.85rem" }}>
                      <thead>
                        <tr style={{ borderBottom: "1px solid var(--border-subtle)", textAlign: "left" }}>
                          <th style={{ padding: "0.4rem" }}>Product</th>
                          <th style={{ padding: "0.4rem" }}>Qty</th>
                          <th style={{ padding: "0.4rem", textAlign: "right" }}>Catalog Unit Price</th>
                          <th style={{ padding: "0.4rem", textAlign: "right" }}>Total</th>
                          <th style={{ padding: "0.4rem", textAlign: "center" }}>Stock</th>
                        </tr>
                      </thead>
                      <tbody>
                        {parseResult.items.map((it, idx) => (
                          <tr key={idx} style={{ borderBottom: "1px solid var(--border-subtle)" }}>
                            <td style={{ padding: "0.4rem", fontWeight: 500 }}>{it.productName}</td>
                            <td style={{ padding: "0.4rem" }}>{formatStockWithUnit(it.quantity, it.unit)}</td>
                            <td style={{ padding: "0.4rem", textAlign: "right" }}>{formatCurrencyInr(it.unitPriceCents)}</td>
                            <td style={{ padding: "0.4rem", textAlign: "right", fontWeight: 600 }}>{formatCurrencyInr(it.lineTotalCents)}</td>
                            <td style={{ padding: "0.4rem", textAlign: "center", color: it.availableStock >= it.quantity ? "var(--accent-green)" : "var(--accent-red)" }}>
                              {formatStockWithUnit(it.availableStock, it.unit)}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                    </div>
                  )}

                  {/* Unmatched Lines Warning */}
                  {parseResult.unmatchedLines.length > 0 && (
                    <div style={{ background: "#FEF3C7", color: "#92400E", padding: "0.5rem 0.75rem", borderRadius: "0.35rem", fontSize: "0.78rem", marginBottom: "0.75rem" }}>
                      ⚠️ <strong>Unmatched lines from customer:</strong>
                      <ul style={{ margin: "0.25rem 0 0 1rem", padding: 0 }}>
                        {parseResult.unmatchedLines.map((l, i) => (
                          <li key={i}>{l}</li>
                        ))}
                      </ul>
                    </div>
                  )}

                  {/* Create Order Button */}
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={handleCreateOrderFromIntake}
                    disabled={parseResult.items.length === 0 || isCreatingOrder}
                    style={{ width: "100%", justifyContent: "center", padding: "0.65rem" }}
                  >
                    {isCreatingOrder ? "Creating Draft Order..." : "📋 Create Advance Customer Order (DRAFT)"}
                  </button>
                </div>
              )}
            </div>
          )}

          {/* TAB 3: SETTINGS */}
          {activeTab === "settings" && (
            <div style={{ display: "flex", flexDirection: "column", gap: "1rem" }}>
              {loadingConfig && (
                <div style={{ fontSize: "0.8rem", color: "var(--text-muted)" }}>Loading settings...</div>
              )}
              <div style={{ display: "flex", alignItems: "center", gap: "0.5rem" }}>
                <input
                  type="checkbox"
                  id="wa-enabled"
                  checked={settingsEnabled}
                  onChange={(e) => setSettingsEnabled(e.target.checked)}
                />
                <label htmlFor="wa-enabled" style={{ fontWeight: 600, fontSize: "0.9rem", cursor: "pointer" }}>
                  Enable WhatsApp Ordering Integration
                </label>
              </div>

              <div>
                <label className="form-label">Merchant WhatsApp Business Phone Number (*):</label>
                <input
                  type="text"
                  className="input-field"
                  placeholder="e.g. +91 98765 43210"
                  value={settingsPhone}
                  onChange={(e) => setSettingsPhone(e.target.value)}
                />
                <span style={{ fontSize: "0.75rem", color: "var(--text-muted)" }}>
                  Used to generate wa.me ordering links and identify customer order dispatches.
                </span>
              </div>

              <div>
                <label className="form-label">Store / Display Name:</label>
                <input
                  type="text"
                  className="input-field"
                  placeholder="e.g. Gupta General Store"
                  value={settingsDisplayName}
                  onChange={(e) => setSettingsDisplayName(e.target.value)}
                />
              </div>

              <div>
                <label className="form-label">Welcome / Greeting Message:</label>
                <textarea
                  className="input-field"
                  rows={2}
                  placeholder="Welcome to our store! Please review available products and submit your order."
                  value={settingsWelcome}
                  onChange={(e) => setSettingsWelcome(e.target.value)}
                />
              </div>

              {/* Mode B: Automated Webhook Configuration */}
              <div style={{ borderTop: "1px solid var(--border-subtle)", paddingTop: "0.75rem" }}>
                <h4 style={{ margin: "0 0 0.5rem 0", fontSize: "0.9rem" }}>Mode B: Meta WhatsApp Cloud API (Automated Webhook)</h4>
                <div style={{ background: "var(--bg-card-hover)", padding: "0.6rem 0.8rem", borderRadius: "0.35rem", fontSize: "0.8rem", marginBottom: "0.75rem" }}>
                  Webhook Endpoint: <code>/api/v1/whatsapp/webhook</code>
                </div>

                <div className="whatsapp-grid-2" style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "0.75rem" }}>
                  <div>
                    <label className="form-label">Webhook Verify Token:</label>
                    <input
                      type="text"
                      className="input-field"
                      placeholder="merchant_os_wa_webhook"
                      value={settingsVerifyToken}
                      onChange={(e) => setSettingsVerifyToken(e.target.value)}
                    />
                  </div>
                  <div>
                    <label className="form-label">Meta App Secret (HMAC-SHA256):</label>
                    <input
                      type="password"
                      className="input-field"
                      placeholder={config?.hasAppSecret ? "(Configured - leave blank to keep)" : "Meta App Secret"}
                      value={settingsAppSecret}
                      onChange={(e) => setSettingsAppSecret(e.target.value)}
                    />
                  </div>
                </div>
              </div>

              {/* Save Button */}
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleSaveSettings}
                disabled={isSavingSettings || !isAdmin}
                style={{ width: "100%", justifyContent: "center", marginTop: "0.5rem" }}
              >
                {isSavingSettings ? "Saving Settings..." : isAdmin ? "💾 Save WhatsApp Configuration" : "🔒 Admin Privileges Required"}
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
