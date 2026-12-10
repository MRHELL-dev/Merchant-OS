import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

const desktopSrcDir = path.resolve(import.meta.dirname, "../src");

test("ErrorBoundary component exists, catches render errors, and avoids exposing raw stack traces", () => {
  const ebSource = fs.readFileSync(path.join(desktopSrcDir, "components/ErrorBoundary.tsx"), "utf8");
  assert.match(ebSource, /class ErrorBoundary extends Component/);
  assert.match(ebSource, /static getDerivedStateFromError/);
  assert.match(ebSource, /componentDidCatch/);
  assert.match(ebSource, /haveResetKeysChanged/);
  assert.match(ebSource, /onReturnToSafeWorkspace/);
  assert.match(ebSource, /workspace-error-boundary/);
  assert.equal(ebSource.includes("error.stack"), false, "ErrorBoundary UI must not print raw error.stack");
});

test("App.tsx and main.tsx wrap shell, workspaces, SyncDashboard, and ControlCenter in ErrorBoundary", () => {
  const appSource = fs.readFileSync(path.join(desktopSrcDir, "App.tsx"), "utf8");
  const mainSource = fs.readFileSync(path.join(desktopSrcDir, "main.tsx"), "utf8");

  assert.match(mainSource, /<ErrorBoundary scopeLabel="Application">/);
  assert.match(appSource, /scopeLabel="Platform Control Center"/);
  assert.match(appSource, /scopeLabel="Sync Dashboard"/);
  assert.match(appSource, /scopeLabel="Store Workspace"/);
  assert.match(appSource, /resetKeys=\{\[activeTab\]\}/);
});

test("Wave 1 CSS token & Employees/Devices/Subscription restoration rules exist cleanly", () => {
  const appSource = fs.readFileSync(path.join(desktopSrcDir, "App.tsx"), "utf8");
  const cssSource = fs.readFileSync(path.join(desktopSrcDir, "index.css"), "utf8");

  assert.equal(
    appSource.includes("--border-color"),
    false,
    "Undefined --border-color token must not remain in App.tsx"
  );
  assert.equal(
    cssSource.includes("--border-color"),
    false,
    "Undefined --border-color token must not remain in index.css"
  );
  assert.match(cssSource, /\.product-kpi-card\b/);
  assert.match(cssSource, /\.product-filter-bar\b/);
  assert.match(cssSource, /\.product-table\b/);
  assert.match(cssSource, /\.btn-danger\b/);
  assert.match(cssSource, /\.workspace-error-boundary\b/);
  assert.match(cssSource, /\.dashboard-header-bar\s*\{[^}]*flex-wrap:\s*wrap/s);
  assert.match(cssSource, /\.dashboard-actions-bar\s*\{[^}]*flex-wrap:\s*wrap/s);
});
