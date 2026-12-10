import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { getApiClientConfig, ApiClientError } from "../services/api.js";
import { ROUTES } from "../types/routes.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
// In compiled output: dist-test/__tests__/ -> portal root is ../..
const portalRoot = path.resolve(__dirname, "../..");
const srcDir = path.resolve(portalRoot, "src");

// Test Suite: Merchant OS Phase C1 — Platform Administration Portal Foundation

test("C1-01: API client resolves default configuration safely without crashing", () => {
  const config = getApiClientConfig();
  assert.ok(config, "Config should be defined");
  assert.ok(typeof config.baseUrl === "string", "baseUrl must be a string");
  assert.ok(config.baseUrl.length > 0, "baseUrl must not be empty");
  assert.ok(!config.baseUrl.endsWith("/"), "baseUrl must not have a trailing slash");
  assert.ok(typeof config.timeoutMs === "number", "timeoutMs must be a number");
  assert.ok(config.timeoutMs > 0, "timeoutMs must be positive");
  assert.ok(typeof config.appEnv === "string", "appEnv must be a string");
});

test("C1-02: ApiClientError instantiates with structured fields and prototype chain", () => {
  const err = new ApiClientError(401, "Invalid session credentials", "UNAUTHORIZED", { reason: "expired" });
  assert.strictEqual(err.status, 401);
  assert.strictEqual(err.code, "UNAUTHORIZED");
  assert.strictEqual(err.message, "Invalid session credentials");
  assert.deepStrictEqual(err.details, { reason: "expired" });
  assert.ok(err instanceof Error, "Must inherit from Error");
  assert.ok(err instanceof ApiClientError, "Must be instance of ApiClientError");
});

test("C1-03: Route constants define required foundation routes", () => {
  assert.strictEqual(ROUTES.HOME, "/");
  assert.strictEqual(ROUTES.LOGIN, "/login");
  assert.strictEqual(ROUTES.DASHBOARD, "/dashboard");
  assert.strictEqual(ROUTES.NOT_FOUND, "/404");
});

test("C1-04: Architecture Rule - Portal never imports Tauri desktop runtime", () => {
  assert.ok(fs.existsSync(srcDir), `Admin portal src directory must exist at ${srcDir}`);

  function scanDir(dir: string): string[] {
    const results: string[] = [];
    const list = fs.readdirSync(dir);
    for (const file of list) {
      if (file === "__tests__" || file.endsWith(".test.ts") || file.endsWith(".test.tsx")) {
        continue;
      }
      const fullPath = path.join(dir, file);
      const stat = fs.statSync(fullPath);
      if (stat.isDirectory()) {
        results.push(...scanDir(fullPath));
      } else if (file.endsWith(".ts") || file.endsWith(".tsx")) {
        results.push(fullPath);
      }
    }
    return results;
  }

  const files = scanDir(srcDir);
  assert.ok(files.length > 0, "Must have scanned portal files");

  for (const file of files) {
    const content = fs.readFileSync(file, "utf8");
    assert.ok(
      !content.includes("@tauri-apps/api"),
      `File ${file} must NOT import @tauri-apps/api (Tauri desktop runtime)`
    );
    assert.ok(
      !content.includes("@tauri-apps/plugin"),
      `File ${file} must NOT import @tauri-apps/plugin`
    );
  }
});

test("C1-05: Architecture Rule - Portal never imports local SQLite or merchant database", () => {
  assert.ok(fs.existsSync(srcDir), `Admin portal src directory must exist at ${srcDir}`);

  function scanDir(dir: string): string[] {
    const results: string[] = [];
    const list = fs.readdirSync(dir);
    for (const file of list) {
      if (file === "__tests__" || file.endsWith(".test.ts") || file.endsWith(".test.tsx")) {
        continue;
      }
      const fullPath = path.join(dir, file);
      const stat = fs.statSync(fullPath);
      if (stat.isDirectory()) {
        results.push(...scanDir(fullPath));
      } else if (file.endsWith(".ts") || file.endsWith(".tsx")) {
        results.push(fullPath);
      }
    }
    return results;
  }

  const files = scanDir(srcDir);
  for (const file of files) {
    const content = fs.readFileSync(file, "utf8");
    assert.ok(
      !content.includes("@merchant-os/database"),
      `File ${file} must NOT import @merchant-os/database`
    );
    assert.ok(
      !content.includes("better-sqlite3"),
      `File ${file} must NOT import better-sqlite3`
    );
    assert.ok(
      !content.includes("sqlite3"),
      `File ${file} must NOT import sqlite3`
    );
    assert.ok(
      !content.includes("drizzle-orm"),
      `File ${file} must NOT import drizzle-orm`
    );
  }
});

test("C1-06: Architecture Rule - Portal package.json dependencies are pure web stack", () => {
  const pkgPath = path.resolve(portalRoot, "package.json");
  const pkg = JSON.parse(fs.readFileSync(pkgPath, "utf8"));

  assert.strictEqual(pkg.name, "@merchant-os/admin-portal");
  assert.ok(pkg.dependencies["react"], "Must depend on React");
  assert.ok(pkg.dependencies["react-dom"], "Must depend on ReactDOM");
  assert.ok(pkg.dependencies["@merchant-os/shared"], "Must depend on @merchant-os/shared");

  assert.ok(
    !pkg.dependencies["@tauri-apps/api"],
    "Must NOT depend on @tauri-apps/api"
  );
  assert.ok(
    !pkg.dependencies["@merchant-os/database"],
    "Must NOT depend on @merchant-os/database"
  );
  assert.ok(
    !pkg.dependencies["sqlite3"],
    "Must NOT depend on sqlite3"
  );
});

test("C1-07: Login page placeholder enforces C2 boundary without fake credentials", () => {
  const loginPath = path.resolve(srcDir, "pages/LoginPage.tsx");
  assert.ok(fs.existsSync(loginPath), "LoginPage.tsx must exist");
  const content = fs.readFileSync(loginPath, "utf8");

  assert.ok(
    content.includes("PHASE C2 BOUNDARY"),
    "LoginPage must explicitly display C2 milestone boundary"
  );
  assert.ok(
    !content.includes("admin123") && !content.includes("password123"),
    "LoginPage must not contain hardcoded credentials"
  );
  assert.ok(
    !content.includes("localStorage.setItem") && !content.includes("sessionStorage.setItem"),
    "LoginPage must not mock token storage"
  );
});

test("C1-08: Dashboard page placeholder enforces data boundary without exposing fake operational data", () => {
  const dashPath = path.resolve(srcDir, "pages/DashboardPage.tsx");
  assert.ok(fs.existsSync(dashPath), "DashboardPage.tsx must exist");
  const content = fs.readFileSync(dashPath, "utf8");

  assert.ok(
    content.includes("Platform Administration Overview"),
    "DashboardPage must display platform overview"
  );
  assert.ok(
    content.includes("Protected Domain Boundary"),
    "DashboardPage must explicitly declare protected boundary"
  );
  assert.ok(
    !content.includes("mockMerchants") && !content.includes("fakeRevenue"),
    "DashboardPage must not fabricate operational merchant records"
  );
});

test("C1-09: Environment template .env.example contains safe placeholders with zero secrets", () => {
  const envPath = path.resolve(portalRoot, ".env.example");
  assert.ok(fs.existsSync(envPath), ".env.example must exist");
  const content = fs.readFileSync(envPath, "utf8");

  assert.ok(content.includes("VITE_API_BASE_URL"), "Must include VITE_API_BASE_URL");
  assert.ok(content.includes("VITE_API_TIMEOUT_MS"), "Must include VITE_API_TIMEOUT_MS");
  assert.ok(content.includes("VITE_APP_ENV"), "Must include VITE_APP_ENV");
  assert.ok(!content.includes("SECRET_KEY="), "Must not have hardcoded secret key");
  assert.ok(!content.includes("PASSWORD="), "Must not have hardcoded password");
});

test("C1-10: ErrorBoundary component exists and defines error handling behavior", () => {
  const ebPath = path.resolve(srcDir, "components/ErrorBoundary.tsx");
  assert.ok(fs.existsSync(ebPath), "ErrorBoundary.tsx must exist");
  const content = fs.readFileSync(ebPath, "utf8");

  assert.ok(content.includes("getDerivedStateFromError"), "Must implement getDerivedStateFromError");
  assert.ok(content.includes("componentDidCatch"), "Must implement componentDidCatch");
  assert.ok(content.includes("Portal Application Error"), "Must display user-facing error message");
});
