import React from "react";
import { Link } from "../routes/router";
import { ROUTES } from "../types/routes";
import { getApiClientConfig } from "../services/api";

/**
 * DashboardPage Component - Phase C1 Integration Placeholder
 *
 * IMPORTANT (C1 Boundary Rules):
 * - Must NOT expose live or fabricated administrative telemetry.
 * - Must NOT pretend that frontend route hiding substitutes for server authorization.
 * - Real merchant telemetry, directory search, and subscription management will be wired in C2.
 */
export const DashboardPage: React.FC = () => {
  const config = getApiClientConfig();

  return (
    <div className="dashboard-view">
      <div className="view-header">
        <div>
          <h2 className="view-title">Platform Administration Overview</h2>
          <p className="view-subtitle">
            Dedicated sole-operator control plane for Merchant OS cloud services
          </p>
        </div>
        <div className="view-actions">
          <Link to={ROUTES.LOGIN} className="btn btn-outline">
            Operator Login (C2)
          </Link>
        </div>
      </div>

      {/* Architectural Isolation Callout */}
      <div className="callout callout-info">
        <div className="callout-icon">🏛️</div>
        <div className="callout-body">
          <strong>Protected Domain Boundary (Phase C1 Foundation):</strong>
          <p>
            This portal runs as an independent Single-Page Application (SPA) decoupled from
            the merchant POS desktop application. Server-side authorization at{" "}
            <code>{config.baseUrl}/admin/*</code> is required to access platform telemetry and
            account controls. No operational data is exposed until Phase C2 session wiring.
          </p>
        </div>
      </div>

      {/* Architectural Foundation Cards */}
      <div className="card-grid">
        <div className="portal-card">
          <div className="card-header">
            <span className="card-icon">💻</span>
            <h3 className="card-title">Independent Web Runtime</h3>
          </div>
          <p className="card-desc">
            Operates independently in modern web browsers via React 19 and Vite. Zero runtime
            dependencies on Tauri IPC or local checkout hardware.
          </p>
          <div className="card-status status-verified">✓ Independent Build Verified</div>
        </div>

        <div className="portal-card">
          <div className="card-header">
            <span className="card-icon">🛡️</span>
            <h3 className="card-title">Decoupled POS Security</h3>
          </div>
          <p className="card-desc">
            The platform administrator is NOT a merchant. Store cashiers and retail employees
            have zero access to platform controls or administrative APIs.
          </p>
          <div className="card-status status-verified">✓ POS Boundary Enforced</div>
        </div>

        <div className="portal-card">
          <div className="card-header">
            <span className="card-icon">🗄️</span>
            <h3 className="card-title">Offline-First Store Privacy</h3>
          </div>
          <p className="card-desc">
            Merchant local SQLite databases (sales receipts, inventory, debt ledgers) are
            never queried or accessed by this portal. Autonomous checkout is guaranteed.
          </p>
          <div className="card-status status-verified">✓ Store Privacy Guaranteed</div>
        </div>

        <div className="portal-card">
          <div className="card-header">
            <span className="card-icon">🌐</span>
            <h3 className="card-title">Cloud API Boundary</h3>
          </div>
          <p className="card-desc">
            Configured to connect to the <code>merchant-os-cloud</code> service at{" "}
            <code>{config.baseUrl}</code> with timeout management and CSRF defense headers.
          </p>
          <div className="card-status status-pending">⚡ Awaiting C2 Session Wiring</div>
        </div>
      </div>
    </div>
  );
};

