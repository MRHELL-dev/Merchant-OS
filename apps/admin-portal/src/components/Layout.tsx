import React from "react";
import { Link, useRouter } from "../routes/router";
import { ROUTES } from "../types/routes";
import { getApiClientConfig } from "../services/api";

interface LayoutProps {
  children: React.ReactNode;
}

export const Layout: React.FC<LayoutProps> = ({ children }) => {
  const { currentPath } = useRouter();
  const config = getApiClientConfig();

  const isCurrent = (path: string) => {
    if (path === ROUTES.HOME || path === ROUTES.DASHBOARD) {
      return currentPath === ROUTES.HOME || currentPath === ROUTES.DASHBOARD;
    }
    return currentPath === path;
  };

  return (
    <div className="admin-app-root">
      {/* Top Administrative Header */}
      <header className="admin-header">
        <div className="header-brand">
          <div className="brand-logo-shield">🛡️</div>
          <div className="brand-titles">
            <h1 className="brand-name">Merchant OS</h1>
            <span className="brand-subtitle">Platform Administration</span>
          </div>
        </div>

        <nav className="header-nav">
          <Link
            to={ROUTES.DASHBOARD}
            className={`nav-link ${isCurrent(ROUTES.DASHBOARD) ? "active" : ""}`}
          >
            Dashboard
          </Link>
          <Link
            to={ROUTES.LOGIN}
            className={`nav-link ${isCurrent(ROUTES.LOGIN) ? "active" : ""}`}
          >
            Login <span className="badge-c2">C2</span>
          </Link>
        </nav>

        <div className="header-meta">
          <span className="env-badge" title="Environment Identifier">
            {config.appEnv.toUpperCase()}
          </span>
          <span className="status-pill status-ready">
            <span className="status-dot"></span>
            Portal C1 Ready
          </span>
        </div>
      </header>

      {/* Security Architecture Notice Banner */}
      <div className="security-banner">
        <span className="security-banner-icon">🔒</span>
        <span className="security-banner-text">
          <strong>Security Architecture Isolation:</strong> This administration portal operates on a dedicated domain
          independent of merchant desktop terminals. Zero access to merchant SQLite databases or local POS hardware.
        </span>
      </div>

      {/* Main Content Area */}
      <main className="admin-main">
        <div className="admin-container">{children}</div>
      </main>

      {/* Footer */}
      <footer className="admin-footer">
        <div className="footer-content">
          <span>Merchant OS 2.0 — Phase C1 Foundation</span>
          <span>Baseline Release v0.1.0 Preserved</span>
          <span>Sole Platform Administrator Operator Realm</span>
        </div>
      </footer>
    </div>
  );
};

