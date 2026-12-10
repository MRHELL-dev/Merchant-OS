import { useState, useRef, useEffect } from "react";
import { aiService } from "../services";
import {
  AIResponseDto,
  DemandRecommendationDto,
  StructuredIntent,
  AuthenticatedIdentity,
} from "@merchant-os/shared";
import { formatCurrencyInr } from "../utils/currency-display";
import { formatStockWithUnit } from "../utils/stock-display";

export interface ChatMessage {
  id: string;
  sender: "user" | "assistant";
  text: string;
  timestamp: string;
  response?: AIResponseDto;
  isError?: boolean;
}

interface AiAssistantWorkspaceProps {
  currentUser: AuthenticatedIdentity | null;
  onNavigateTab?: (tab: string) => void;
}

const SAMPLE_PROMPT_CHIPS = [
  { label: "📦 Basmati Rice Stock", query: "How much Basmati Rice do I have?" },
  { label: "⚠️ Low Stock Items", query: "Low stock items" },
  { label: "📊 Today's Sales", query: "Sales today" },
  { label: "👥 Customer Khata", query: "Credit of Ramesh Kumar" },
  { label: "💡 Reorder Suggestions", query: "Reorder recommendations" },
  { label: "📝 Prepare Cash Sale", query: "Sold 2 packets of Basmati Rice for cash" },
];

export default function AiAssistantWorkspace({
  currentUser,
  onNavigateTab,
}: AiAssistantWorkspaceProps) {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [inputText, setInputText] = useState("");
  const [isLoading, setIsLoading] = useState(false);
  const messagesEndRef = useRef<HTMLDivElement>(null);

  // Auto-scroll to bottom on new messages
  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages, isLoading]);

  const handleSendMessage = async (textToSend?: string) => {
    const query = (textToSend !== undefined ? textToSend : inputText).trim();
    if (!query || isLoading) return;

    const timeStr = new Date().toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit",
    });

    const userMessage: ChatMessage = {
      id: `msg_user_${Date.now()}_${Math.random().toString(36).substring(2, 6)}`,
      sender: "user",
      text: query,
      timestamp: timeStr,
    };

    setMessages((prev) => [...prev, userMessage]);
    setInputText("");
    setIsLoading(true);

    try {
      // Invokes backend command "query_ai" via typed aiService
      const res = await aiService.queryAi({
        query,
        language: null,
        isVoiceTranscript: false,
      });

      const isErr = res.mode === "ERROR";
      const assistantMessage: ChatMessage = {
        id: `msg_ai_${Date.now()}_${Math.random().toString(36).substring(2, 6)}`,
        sender: "assistant",
        text: res.explanation || "Query processed.",
        timestamp: new Date().toLocaleTimeString([], {
          hour: "2-digit",
          minute: "2-digit",
        }),
        response: res,
        isError: isErr,
      };

      setMessages((prev) => [...prev, assistantMessage]);
    } catch (err: any) {
      const errorMsg =
        typeof err === "string"
          ? err
          : err?.message || "Failed to communicate with AI Assistant service.";

      const assistantErrorMessage: ChatMessage = {
        id: `msg_ai_err_${Date.now()}`,
        sender: "assistant",
        text: errorMsg,
        timestamp: new Date().toLocaleTimeString([], {
          hour: "2-digit",
          minute: "2-digit",
        }),
        isError: true,
        response: {
          mode: "ERROR",
          intentType: "GENERAL_QUERY",
          explanation: errorMsg,
          preparedAction: null,
          recommendations: [],
          ambiguityOptions: [],
          offlineMode: true,
          providerName: "DeterministicLocalInterpreter",
        },
      };

      setMessages((prev) => [...prev, assistantErrorMessage]);
    } finally {
      setIsLoading(false);
    }
  };

  const handleClearConversation = () => {
    setMessages([]);
  };

  // Helper to render PreparedAction review-only card
  const renderPreparedActionCard = (intent: StructuredIntent) => {
    return (
      <div className="ai-prepared-action-card" id="ai-prepared-action-review-card">
        <div className="ai-prepared-action-header">
          <div className="ai-prepared-action-title">
            <span className="ai-icon">📝</span>
            <span>PREPARED ACTION (REVIEW-ONLY)</span>
          </div>
          <span className="ai-badge-review">UNPRIVILEGED PROPOSAL</span>
        </div>

        <div className="ai-prepared-action-warning">
          <span>🔒</span>
          <span>
            AI can understand and recommend, but cannot execute transactions or modify the database directly.
            Please review the proposed parameters below.
          </span>
        </div>

        <div className="ai-prepared-action-details">
          {intent.intentType === "CREATE_SALE" && (
            <div className="ai-action-fields">
              <div className="ai-action-field">
                <span className="field-label">Action:</span>
                <span className="field-val">Create Sale</span>
              </div>
              <div className="ai-action-field">
                <span className="field-label">Customer:</span>
                <span className="field-val">{intent.customerReference || "Walk-in Customer"}</span>
              </div>
              <div className="ai-action-field">
                <span className="field-label">Payment Method:</span>
                <span className="field-val">{intent.paymentMethod}</span>
              </div>
              <div className="ai-action-field">
                <span className="field-label">Settlement Mode:</span>
                <span className="field-val">{intent.settlementMode}</span>
              </div>

              <div className="ai-action-items-section">
                <span className="field-label">Proposed Items:</span>
                <table className="ai-action-table">
                  <thead>
                    <tr>
                      <th>Product</th>
                      <th>Quantity</th>
                      <th>Unit Price</th>
                    </tr>
                  </thead>
                  <tbody>
                    {intent.items.map((item, idx) => (
                      <tr key={idx}>
                        <td>{item.productName || item.productReference}</td>
                        <td>{item.quantityDisplay || (item.quantityMillie / 1000).toString()}</td>
                        <td>
                          {item.unitPriceCents !== null && item.unitPriceCents !== undefined
                            ? formatCurrencyInr(item.unitPriceCents)
                            : "Standard Price"}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {intent.intentType === "CREATE_PURCHASE" && (
            <div className="ai-action-fields">
              <div className="ai-action-field">
                <span className="field-label">Action:</span>
                <span className="field-val">Create Purchase</span>
              </div>
              <div className="ai-action-field">
                <span className="field-label">Supplier:</span>
                <span className="field-val">{intent.supplierReference}</span>
              </div>
              <div className="ai-action-field">
                <span className="field-label">Payment Method:</span>
                <span className="field-val">{intent.paymentMethod}</span>
              </div>

              <div className="ai-action-items-section">
                <span className="field-label">Proposed Items:</span>
                <table className="ai-action-table">
                  <thead>
                    <tr>
                      <th>Product</th>
                      <th>Quantity</th>
                      <th>Unit Cost</th>
                    </tr>
                  </thead>
                  <tbody>
                    {intent.items.map((item, idx) => (
                      <tr key={idx}>
                        <td>{item.productName || item.productReference}</td>
                        <td>{item.quantityDisplay || (item.quantityMillie / 1000).toString()}</td>
                        <td>
                          {item.unitCostCents !== null && item.unitCostCents !== undefined
                            ? formatCurrencyInr(item.unitCostCents)
                            : "Historical Cost"}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {intent.intentType === "CREATE_CUSTOMER_ORDER" && (
            <div className="ai-action-fields">
              <div className="ai-action-field">
                <span className="field-label">Action:</span>
                <span className="field-val">Create Customer Order</span>
              </div>
              <div className="ai-action-field">
                <span className="field-label">Customer:</span>
                <span className="field-val">{intent.customerReference || "Customer"}</span>
              </div>
              {intent.notes && (
                <div className="ai-action-field">
                  <span className="field-label">Notes:</span>
                  <span className="field-val">{intent.notes}</span>
                </div>
              )}

              <div className="ai-action-items-section">
                <span className="field-label">Proposed Items:</span>
                <table className="ai-action-table">
                  <thead>
                    <tr>
                      <th>Product</th>
                      <th>Quantity</th>
                    </tr>
                  </thead>
                  <tbody>
                    {intent.items.map((item, idx) => (
                      <tr key={idx}>
                        <td>{item.productName || item.productReference}</td>
                        <td>{item.quantityDisplay || (item.quantityMillie / 1000).toString()}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {intent.intentType !== "CREATE_SALE" &&
            intent.intentType !== "CREATE_PURCHASE" &&
            intent.intentType !== "CREATE_CUSTOMER_ORDER" && (
              <div className="ai-action-fields">
                <div className="ai-action-field">
                  <span className="field-label">Intent:</span>
                  <span className="field-val">{intent.intentType}</span>
                </div>
              </div>
            )}
        </div>

        <div className="ai-prepared-action-footer">
          <span className="ai-notice-text">
            To confirm and execute this action, open the authorized workspace (POS, Purchases, or Orders) and complete via standard merchant verification.
          </span>
          {onNavigateTab && (
            <div className="ai-quick-links">
              {intent.intentType === "CREATE_SALE" && (
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={() => onNavigateTab("pos")}
                >
                  Go to POS ➔
                </button>
              )}
              {intent.intentType === "CREATE_PURCHASE" && (
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={() => onNavigateTab("purchases")}
                >
                  Go to Purchases ➔
                </button>
              )}
              {intent.intentType === "CREATE_CUSTOMER_ORDER" && (
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={() => onNavigateTab("orders")}
                >
                  Go to Orders ➔
                </button>
              )}
            </div>
          )}
        </div>
      </div>
    );
  };

  // Helper to render Recommendations list
  const renderRecommendationsList = (recs: DemandRecommendationDto[]) => {
    if (!recs || recs.length === 0) {
      return (
        <div className="ai-recs-empty">
          <span>✓ All inventory items are currently above their minimum stock thresholds.</span>
        </div>
      );
    }

    return (
      <div className="ai-recs-grid" id="ai-recs-grid">
        {recs.map((rec) => (
          <div key={rec.productId} className="ai-rec-card">
            <div className="ai-rec-header">
              <span className="ai-rec-product-name">{rec.productName}</span>
              <span className="ai-badge-reorder">
                Reorder: {formatStockWithUnit(rec.recommendedReorderMillie, rec.unit)}
              </span>
            </div>

            <div className="ai-rec-stats">
              <div className="stat-col">
                <span className="stat-label">Current Stock</span>
                <span className="stat-val alert">
                  {formatStockWithUnit(rec.currentStockMillie, rec.unit)}
                </span>
              </div>
              <div className="stat-col">
                <span className="stat-label">Min Threshold</span>
                <span className="stat-val">
                  {formatStockWithUnit(rec.minStockLevelMillie, rec.unit)}
                </span>
              </div>
              <div className="stat-col">
                <span className="stat-label">Supplier</span>
                <span className="stat-val highlight">
                  {rec.suggestedSupplierName || "No prior supplier"}
                </span>
              </div>
            </div>

            <div className="ai-rec-reason">
              <span>Reason: {rec.reason}</span>
              <span className="ai-rec-conf">Confidence: {Math.round(rec.confidence * 100)}%</span>
            </div>
          </div>
        ))}
      </div>
    );
  };

  return (
    <div className="ai-workspace" id="ai-assistant-workspace">
      {/* Workspace Header */}
      <div className="ai-header-bar" id="ai-assistant-header">
        <div className="ai-header-left">
          <div className="ai-title-row">
            <span className="ai-header-icon">🤖</span>
            <h1 className="ai-title">AI Assistant</h1>
            <span className="ai-badge-status">LOCAL DETERMINISTIC ENGINE</span>
          </div>
          <p className="ai-subtitle">
            Natural language business intelligence. Ask questions about inventory, sales, customer balances, or prepare actions for merchant review.
          </p>
        </div>

        <div className="ai-header-actions">
          <button
            type="button"
            id="ai-clear-btn"
            className="btn btn-secondary btn-sm"
            onClick={handleClearConversation}
            disabled={messages.length === 0}
            title="Clear all messages in the current conversation"
          >
            <span>🗑️ Clear Conversation</span>
          </button>
        </div>
      </div>

      {/* Conversation Scroll Area */}
      <div className="ai-conversation-area" id="ai-conversation-area">
        {messages.length === 0 ? (
          /* Empty State */
          <div className="ai-empty-state" id="ai-empty-state">
            <div className="ai-empty-card">
              <div className="ai-empty-icon-wrap">
                <span className="ai-empty-hero-icon">🤖</span>
              </div>
              <h2 className="ai-empty-title">Merchant OS AI Assistant Ready</h2>
              <p className="ai-empty-desc">
                Sovereign, offline-capable local intelligence. Ask questions about your business in English, Hindi, or Hinglish, or prepare actions for confirmation.
              </p>

              <div className="ai-empty-capabilities">
                <div className="cap-pill">
                  <span className="cap-icon">📦</span>
                  <span>Stock & Inventory</span>
                </div>
                <div className="cap-pill">
                  <span className="cap-icon">👥</span>
                  <span>Customer Khata</span>
                </div>
                <div className="cap-pill">
                  <span className="cap-icon">📊</span>
                  <span>Sales & History</span>
                </div>
                <div className="cap-pill">
                  <span className="cap-icon">⚡</span>
                  <span>Prepared Actions</span>
                </div>
              </div>

              <div className="ai-prompt-chips-section">
                <span className="chips-title">Try asking:</span>
                <div className="ai-chips-list">
                  {SAMPLE_PROMPT_CHIPS.map((chip, idx) => (
                    <button
                      key={idx}
                      type="button"
                      id={`ai-chip-${idx}`}
                      className="ai-prompt-chip"
                      onClick={() => void handleSendMessage(chip.query)}
                    >
                      <span className="chip-label">{chip.label}</span>
                      <span className="chip-query">"{chip.query}"</span>
                    </button>
                  ))}
                </div>
              </div>
            </div>
          </div>
        ) : (
          /* Message List */
          <div className="ai-message-list">
            {messages.map((msg) => (
              <div
                key={msg.id}
                className={`ai-message-row ${
                  msg.sender === "user" ? "user-row" : "assistant-row"
                }`}
              >
                {msg.sender === "assistant" && (
                  <div className="ai-avatar assistant-avatar" title="Merchant OS AI">
                    🤖
                  </div>
                )}

                <div
                  className={`ai-message-bubble ${
                    msg.sender === "user"
                      ? "ai-message-user"
                      : msg.isError
                      ? "ai-message-assistant ai-response-error"
                      : "ai-message-assistant"
                  }`}
                >
                  <div className="ai-message-header">
                    <span className="ai-message-sender">
                      {msg.sender === "user" ? currentUser?.username || "You" : "Merchant OS AI"}
                    </span>
                    <span className="ai-message-time">{msg.timestamp}</span>
                    {msg.response && (
                      <span className={`ai-mode-pill mode-${msg.response.mode.toLowerCase()}`}>
                        {msg.response.mode}
                      </span>
                    )}
                  </div>

                  {/* Message Body Content */}
                  <div className="ai-message-body">
                    {/* Error State */}
                    {msg.isError ? (
                      <div className="ai-error-box">
                        <span className="error-icon">⚠️</span>
                        <span className="error-text">{msg.text}</span>
                      </div>
                    ) : (
                      <>
                        {/* Explanation Text */}
                        <p className="ai-explanation-text">{msg.text}</p>

                        {/* Mode Specific Rendering */}
                        {msg.response && (
                          <div className="ai-response-details">
                            {/* RECOMMENDATIONS */}
                            {msg.response.mode === "RECOMMENDATION" &&
                              renderRecommendationsList(msg.response.recommendations)}

                            {/* PREPARED ACTION (REVIEW-ONLY) */}
                            {msg.response.mode === "PREPARED_ACTION" &&
                              msg.response.preparedAction &&
                              renderPreparedActionCard(msg.response.preparedAction)}

                            {/* AMBIGUOUS */}
                            {msg.response.mode === "AMBIGUOUS" &&
                              msg.response.ambiguityOptions &&
                              msg.response.ambiguityOptions.length > 0 && (
                                <div className="ai-ambiguity-section" id="ai-ambiguity-section">
                                  <span className="ambiguity-title">Matching options:</span>
                                  <div className="ai-ambiguity-options">
                                    {msg.response.ambiguityOptions.map((opt, i) => (
                                      <button
                                        key={i}
                                        type="button"
                                        className="ai-ambiguity-btn"
                                        onClick={() => void handleSendMessage(opt)}
                                      >
                                        <span>👉 {opt}</span>
                                      </button>
                                    ))}
                                  </div>
                                </div>
                              )}
                          </div>
                        )}
                      </>
                    )}
                  </div>
                </div>

                {msg.sender === "user" && (
                  <div className="ai-avatar user-avatar" title="User">
                    👤
                  </div>
                )}
              </div>
            ))}

            {/* In-Flight Thinking Indicator */}
            {isLoading && (
              <div className="ai-message-row assistant-row" id="ai-loading-indicator">
                <div className="ai-avatar assistant-avatar">🤖</div>
                <div className="ai-message-bubble ai-message-assistant ai-thinking-bubble">
                  <div className="ai-thinking-content">
                    <span className="ai-spinner-inline" />
                    <span>Analyzing query with deterministic local engine...</span>
                  </div>
                </div>
              </div>
            )}

            <div ref={messagesEndRef} />
          </div>
        )}
      </div>

      {/* Input Bar */}
      <div className="ai-input-bar" id="ai-input-bar">
        <form
          className="ai-input-form"
          onSubmit={(e) => {
            e.preventDefault();
            void handleSendMessage();
          }}
        >
          <input
            type="text"
            id="ai-query-input"
            className="ai-input-field"
            placeholder="Ask a question or describe an action (e.g. 'How much rice in stock?', 'Sales today')..."
            value={inputText}
            onChange={(e) => setInputText(e.target.value)}
            disabled={isLoading}
            autoFocus
          />
          <button
            type="submit"
            id="ai-send-btn"
            className="btn btn-primary ai-send-btn"
            disabled={isLoading || !inputText.trim()}
          >
            {isLoading ? <span>Thinking...</span> : <span>Send ↵</span>}
          </button>
        </form>
      </div>
    </div>
  );
}
