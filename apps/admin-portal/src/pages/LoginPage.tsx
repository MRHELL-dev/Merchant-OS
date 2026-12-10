import React from "react";
import { Link } from "../routes/router";
import { ROUTES } from "../types/routes";

/**
 * LoginPage Component - Phase C1 Integration Boundary Placeholder
 *
 * IMPORTANT (C1 Boundary Rules):
 * - Must NOT pretend to authenticate users.
 * - Must NOT contain hardcoded administrator credentials.
 * - Must NOT mock fake login success or issue client-side session tokens.
 * - Actual WebAuthn, TOTP, and Argon2id credential verification belongs strictly to Phase C2.
 */
export const LoginPage: React.FC = () => {
  return (
    <div className="page-card login-placeholder-card">
      <div className="login-header">
        <div className="login-badge-c2">PHASE C2 BOUNDARY</div>
        <h2 className="login-title">Administrator Authentication</h2>
        <p className="login-subtitle">
          Sole-Operator Multi-Factor Authentication Entry
        </p>
      </div>

      <div className="callout callout-warning">
        <div className="callout-icon">ℹ️</div>
        <div className="callout-body">
          <strong>Phase C1 Milestone Boundary:</strong>
          <p>
            Authentication forms, WebAuthn ceremony bindings, TOTP validation, and session
            creation are strictly scoped to <strong>Phase C2</strong>. In compliance with the
            Merchant OS Development Safety Protocol, this placeholder does not accept credentials,
            mock authentication, or issue client-side tokens.
          </p>
        </div>
      </div>

      <div className="spec-grid">
        <div className="spec-item">
          <h4>Primary Factor</h4>
          <p>Argon2id Password Verification against dedicated cloud database</p>
        </div>
        <div className="spec-item">
          <h4>Preferred MFA</h4>
          <p>W3C WebAuthn / FIDO2 Hardware Passkeys (Cryptographic Origin Binding)</p>
        </div>
        <div className="spec-item">
          <h4>Fallback MFA</h4>
          <p>RFC 6238 Time-based One-Time Passwords (AES-256-GCM encrypted secret)</p>
        </div>
        <div className="spec-item">
          <h4>Session Security</h4>
          <p>RFC 6265bis __Host- HttpOnly, Secure, SameSite=Strict cookies</p>
        </div>
      </div>

      <div className="login-actions">
        <Link to={ROUTES.DASHBOARD} className="btn btn-secondary">
          Return to Portal Dashboard
        </Link>
      </div>
    </div>
  );
};

