# Platform Administration Portal Architecture & Implementation Blueprint
## Merchant OS 2.0 — Dedicated Sole-Operator Administration Platform

**Status:** APPROVED FOR IMPLEMENTATION  
**Author:** Merchant OS Core Architecture Team  
**Milestone:** Merchant OS 2.0 — Phase 2 Architecture Blueprint  
**Target Audience:** Platform Operator, Infrastructure Engineers, Core Backend Engineers  
**Frozen Release Tag Baseline:** `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`)

---

## 1. Executive Summary & Problem Statement

### 1.1 Context
In Merchant OS 2.0 (Phase 1, Task 7), foundational backend services for platform administration were established, including `platform_admins`, `platform_admin_sessions`, and administrative endpoints on the `merchant-os-cloud` daemon. However, two architectural limitations were identified in the Task 7 audit:
1. **Desktop Bootstrap Vulnerability:** On fresh desktop installations, the initial administrator bootstrap was exposed as a local Tauri IPC command (`control_center_bootstrap_admin`), allowing any local user of the merchant's checkout terminal to claim the platform administrator identity before an administrator was provisioned.
2. **Monolithic Surface Coupling:** The administrative UI was embedded directly into the merchant's POS application (`ControlCenterWorkspace.tsx` in `apps/desktop`) under `surfaceView === "control_center"`. This exposed platform management buttons to retail store employees and coupled administrative workflows to the merchant desktop runtime.

### 1.2 Core Architectural Mandate
This architecture decouples platform administration from merchant retail operations:
* **The Platform Administrator is NOT a merchant.** The administrator is not a store owner, cashier, manager, or member of any merchant's role hierarchy. The administrator is the singular operator and vendor of the entire Merchant OS platform.
* **Sole Administrator Constraint:** For the initial release, the system must enforce exactly **one** authorized platform administrator (the project owner).
* **Dedicated Administrative Web Portal:** Platform administration is extracted into a standalone browser-based web application (`apps/admin-portal`), deployed on an independent administrative domain (e.g., `admin.merchantos.example.com`).
* **Desktop POS Hardening:** All administrative UI elements and IPC commands will be permanently removed from the merchant desktop application, leaving the desktop app as a 100% focused, offline-first retail POS system.
* **Offline-First Store Autonomy:** The administrative portal is completely decoupled from retail store operations; an outage or compromise of the portal has zero effect on store checkout, inventory management, or local billing.

---

## 2. High-Level Architecture & Domain Boundaries

```mermaid
flowchart TD
    subgraph PlatformOperator [Platform Operator Realm]
        Browser["Operator Web Browser\n(HTTPS / Modern WebAuthn)"]
        CLI["Infrastructure Operator Shell\n(SSH / Direct Host Console)"]
    end

    subgraph AdministrativeBoundary [Dedicated Administrative Domain: admin.merchantos.com]
        AdminPortal["Platform Admin Portal SPA\n(apps/admin-portal)\nStatic Hosting / CDN"]
        AdminProxy["Reverse Proxy / WAF\n(TLS 1.3, Rate Limiting, IP Allowlist)"]
    end

    subgraph CloudBackend [Merchant OS Cloud Infrastructure: api.merchantos.com]
        Daemon["merchant-os-cloud Daemon\n(Rust / Axum or Hyper HTTP Engine)"]
        
        subgraph AdminEngine [Administrative API Subsystem]
            AdminAuth["Admin Auth Middleware\n(WebAuthn / Argon2id + TOTP)"]
            AdminRouter["Admin Router\n(/api/v1/admin/*)"]
            AdminService["ControlCenterService"]
            AdminDB[("Platform Store\ncloud.db\nplatform_admins\nplatform_admin_sessions\nplatform_admin_audit_log")]
        end

        subgraph MerchantEngine [Merchant Cloud Subsystem]
            MerchantRouter["Merchant Router\n(/api/v1/cloud/*, /api/v1/sync/*)"]
            MerchantService["CloudSyncService / CloudAuthService"]
            MerchantDB[("Merchant Cloud Store\ncloud_merchant_accounts\ncloud_subscriptions\ncloud_sync_events")]
        end
    end

    subgraph MerchantShop [Independent Retail Shop Realm]
        POS["Merchant Desktop / Mobile POS\n(apps/desktop, Android Native)"]
        LocalDB[("Local SQLite\nmerchant_os.db\n100% Autonomous Offline POS")]
    end

    %% Administrative Data Flows
    Browser -->|HTTPS / Strict CSP| AdminPortal
    AdminPortal -->|HTTPS /admin/api| AdminProxy
    AdminProxy -->|Strict Origin & Headers| Daemon
    Daemon --> AdminAuth
    AdminAuth --> AdminRouter
    AdminRouter --> AdminService
    AdminService --> AdminDB
    AdminService -.->|Read-Only Directory & Status Overrides| MerchantDB

    CLI -->|Local Server Stdin / High-Entropy Setup Key| Daemon

    %% Merchant Data Flows
    POS <--> LocalDB
    POS -.->|HTTPS /api/v1/sync (Background Sync Only)| MerchantRouter
    MerchantRouter --> MerchantService
    MerchantService --> MerchantDB

    %% Boundary Violations (Explicitly Blocked)
    POS x-.-x|403 FORBIDDEN: Merchant tokens blocked| AdminRouter
    AdminPortal x-.-x|BLOCKED: Zero access to store SQLite| LocalDB
```

### Domain Boundary Rules:
1. **Administrative Surface Independence:** The administrative portal is served from an isolated domain (`admin.merchantos.example.com`) and communicates exclusively with `/api/v1/admin/*`.
2. **Merchant Surface Sanitization:** The merchant POS client (`apps/desktop`) has zero knowledge of `control_center_*` commands. The `surfaceView === "control_center"` route is deleted.
3. **Storage Segregation:** Platform administrator identities, sessions, and audit records reside in dedicated tables (`platform_admins`, `platform_admin_sessions`, `platform_admin_audit_log`).
4. **Read-Only Operational Privacy:** Platform administrators have metadata oversight over merchant accounts, shops, hardware fleets, and subscription entitlements. Platform administrators **cannot** access or mutate merchant retail transactions, retail pricing, supplier wholesale costs, cash drawer balances, or customer private debt records.

---

## 3. Sole Administrator Identity Model

### 3.1 Architectural Principles
* **Non-Merchant Identity:** The platform administrator record exists strictly in `platform_admins`. It has no foreign keys to `merchant_accounts`, `businesses`, or `cloud_business_users`.
* **Zero Shop Association:** The administrator cannot own, join, or operate a store within their administrative identity context.
* **Strict Single-Admin Invariant:** The database schema and service layer enforce a hard cardinality constraint: $\text{count}(\text{platform\_admins}) \le 1$.
* **No Public Registration:** There is no public registration API, invitation link, or self-serve onboarding.

### 3.2 Data Schema

```sql
-- Enforces the sole-administrator invariant at the database engine level
CREATE TABLE IF NOT EXISTS platform_admins (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password_hash TEXT NOT NULL,
    totp_secret_enc TEXT,                -- AES-256-GCM encrypted TOTP secret
    totp_enabled INTEGER NOT NULL DEFAULT 0 CHECK(totp_enabled IN (0, 1)),
    webauthn_credential_id BLOB,         -- FIDO2 / WebAuthn Public Key Credential ID
    webauthn_public_key BLOB,            -- FIDO2 Public Key for Passkeys
    webauthn_counter INTEGER NOT NULL DEFAULT 0,
    full_name TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role = 'PLATFORM_ADMIN'),
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK(status IN ('ACTIVE', 'SUSPENDED')),
    failed_login_attempts INTEGER NOT NULL DEFAULT 0,
    locked_until TEXT,                  -- ISO 8601 UTC lockout timestamp
    recovery_code_hash TEXT,             -- Argon2id hash of one-time emergency recovery code
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- Database-level trigger enforcing single-administrator constraint
CREATE TRIGGER IF NOT EXISTS trg_platform_admins_single_operator
BEFORE INSERT ON platform_admins
BEGIN
    SELECT CASE
        WHEN (SELECT COUNT(*) FROM platform_admins) >= 1
        THEN RAISE(ABORT, 'CONFLICT: Merchant OS permits exactly one platform administrator')
    END;
END;
```

---

## 4. Secure First-Administrator Provisioning

### 4.1 Threat Model for Initial Provisioning
In the prior implementation, `control_center_bootstrap_admin` was accessible over local IPC without authentication. An attacker at a newly installed terminal could bootstrap themselves.
In the new architecture:
* **Desktop IPC Bootstrap is REMOVED.** The Tauri command is deleted.
* **HTTP Bootstrap is REMOVED.** No unauthenticated network endpoint can create an administrator.
* **Server-Controlled Out-of-Band Provisioning Only.**

### 4.2 Provisioning Mechanism Across Environments

First-administrator provisioning is strictly restricted to an out-of-band, server-side CLI operation on the cloud backend host.
* **No Public HTTP Endpoint:** There is no HTTP endpoint for initial administrator creation.
* **No Tauri IPC Command:** No unauthenticated desktop IPC command exists for administrator creation.
* **No Merchant/Employee Access:** Merchant and cashier endpoints cannot trigger administrator creation.
* **High-Entropy One-Time Setup Secret:** Provisioning requires a cryptographically secure, high-entropy one-time setup secret entered via secure standard input (`--setup-secret-stdin`) or masked interactive terminal prompt. Environment-variable setup-secret acceptance is strictly prohibited. The setup secret is never logged, never included in errors, and never committed.
* **Permanent Sealing:** Initial provisioning is permanently closed upon successful creation of the first administrator.

```mermaid
sequenceDiagram
    autonumber
    actor Operator as Platform Owner (Host Console / SSH)
    participant Host as Host Operating System
    participant Binary as merchant-os-cloud CLI
    participant DB as cloud.db (Platform SQLite)

    Operator->>Binary: merchant-os-cloud --bootstrap-admin "admin_owner"
    Binary->>DB: Check if platform administrator already exists
    alt Administrator already exists
        Binary-->>Operator: FATAL: Platform administrator already exists (409 Conflict). Provisioning permanently closed.
    else No administrator exists
        Binary->>Operator: Prompt via secure stdin: "Enter One-Time Setup Secret:"
        Operator->>Binary: Supply high-entropy setup secret via stdin (no echo / scrubbed immediately)
        Binary->>Binary: Validate setup secret (constant-time check, min 32 chars, not empty)
        Binary->>Operator: Interactive Terminal Prompt: "Enter Administrator Password (min 14 chars):"
        Operator->>Binary: Enter password
        Binary->>Binary: Enforce password complexity (min 14 chars, upper, lower, digit, symbol)
        Binary->>Binary: Hash password using Argon2id (m=19456, t=2, p=1)
        Binary->>Binary: Generate 10 cryptographically secure one-time recovery codes (MOS-RC-XXXX-XXXX-XXXX-XXXX, 80 bits entropy)
        Binary->>Binary: Compute SHA-256 / Argon2id hashes of recovery codes
        Binary->>DB: BEGIN IMMEDIATE
        Binary->>DB: Re-verify COUNT(platform_admins) == 0 under exclusive lock
        Binary->>DB: INSERT INTO platform_admins (...)
        Binary->>DB: INSERT INTO platform_admin_recovery_codes (admin_id, code_hash, is_used) VALUES (...)
        Binary->>DB: INSERT INTO platform_admin_audit_log (action = 'ROOT_ADMIN_PROVISIONED')
        Binary->>DB: COMMIT
        Binary-->>Operator: Display: 10 Emergency Recovery Codes (ONE-TIME VIEW ONLY)
        Binary-->>Operator: SUCCESS: Administrator provisioned. Setup path permanently sealed.
    end
```

### 4.3 Environment-Specific Bootstrap Policies

| Environment | Bootstrap Procedure | Security Guarantees |
| :--- | :--- | :--- |
| **Production** | Interactive CLI command `merchant-os-cloud --bootstrap-admin <USER>`. Prompts for one-time setup secret via secure standard input (`--setup-secret-stdin`) or masked interactive terminal prompt. Generates 10 single-use emergency recovery codes (MOS-RC-XXXX-XXXX-XXXX-XXXX, 80 bits entropy). Permanent seal via SQLite trigger and transactional count check. | Zero network exposure. No environment-variable acceptance. Secret scrubbed from memory immediately after execution. Plaintext recovery codes displayed once only. |
| **Staging / Test** | Automated CLI invocation with `--password-stdin` and ephemeral setup key during container provisioning in secure CI/CD runners. | Deterministic, non-interactive testing without human presence. |
| **Development** | CLI helper `npm run cloud:bootstrap-dev` executing the Rust binary directly on local developer workstation. | Developer autonomy without exposing IPC or web endpoints. |

### 4.4 Interrupted Bootstrap Recovery
If the CLI process is terminated mid-execution:
* The entire transaction is rolled back by SQLite.
* `COUNT(platform_admins)` remains 0.
* The operator simply re-runs the CLI command.
* If successful, the database trigger `trg_platform_admins_single_operator` permanently blocks any second execution.

### 4.5 Administrator Recovery Architecture
The recovery strategy restores access to the sole administrator without introducing a second administrator, a backdoor, or a merchant-controlled mechanism:
1. **One-Time Recovery Codes:** Generated exclusively during initial provisioning.
2. **Hash-Only Persistence:** The database stores only secure hashes in `platform_admin_recovery_codes`. Plaintext codes are never stored, logged, or serialized.
3. **Single-Use Enforcement:** Each code is marked `is_used = 1` immediately upon consumption and cannot be replayed.
4. **Identity Preservation:** Recovery strictly re-authenticates the existing administrator identity (`platform_admins.id`); it never provisions a second administrator.
5. **Phase A vs Phase B Scope:** Phase A implements the generation, hashing, and single-use storage of recovery codes during CLI bootstrap. Web-based recovery authentication belongs to Phase B.

---

## 5. Authentication, MFA & Account Security

### 5.1 Authentication Strategy & MFA
* **Preferred Method:** WebAuthn / FIDO2 Passkeys or hardware security keys (e.g. YubiKey) providing cryptographic origin binding immune to phishing.
* **Universal Fallback:** RFC 6238 Time-based One-Time Password (TOTP) with AES-256-GCM encrypted secret storage and strict $\pm 1$ step drift windows.
* **Device Redundancy Requirement:** For production deployments, the sole administrator must register at least two independent authentication devices (e.g., primary hardware key + backup hardware key, or primary biometric passkey + mobile TOTP authenticator).
* **Scope Boundary:** Phase A establishes the identity schema, single-admin database constraints, and CLI provisioning. Full WebAuthn and TOTP login implementation belongs to Phase B. MFA is not claimed as active until Phase B verification is complete.

```mermaid
sequenceDiagram
    autonumber
    actor Admin as Platform Owner
    participant Portal as Admin Portal SPA (admin.merchantos.com)
    participant API as Admin API Router (/api/v1/admin/auth)
    participant Engine as Admin AuthService (Argon2id + WebAuthn)
    participant DB as cloud.db

    Admin->>Portal: Enter Username & Password
    Portal->>API: POST /api/v1/admin/auth/login (TLS 1.3)
    API->>Engine: Validate Username, Check Lockout Status
    Engine->>DB: Verify Argon2id Password Hash
    alt Password Invalid
        Engine->>DB: Increment failed_login_attempts
        alt Failed attempts >= 5
            Engine->>DB: Set locked_until = now + 30 minutes
        end
        Engine-->>Portal: 401 Unauthorized ("Invalid credentials")
    else Password Valid
        Engine->>Engine: Generate Short-Lived Pre-Auth Challenge Token (TTL: 5 min)
        Engine-->>Portal: 200 OK (status: "MFA_REQUIRED", challenge_token, allowed_methods: ["webauthn", "totp"])
    end

    alt Preferred: FIDO2 / WebAuthn Passkey
        Portal->>Admin: Trigger Navigator Credentials API (Hardware Key / Biometric)
        Admin->>Portal: User Gesture (Touch Key / Fingerprint)
        Portal->>API: POST /api/v1/admin/auth/mfa/webauthn (challenge_token, assertion_signature)
        API->>Engine: Verify Ed25519/ECDSA Signature against webauthn_public_key & counter
    else Fallback: RFC 6238 TOTP
        Admin->>Portal: Enter 6-digit TOTP from Authenticator App
        Portal->>API: POST /api/v1/admin/auth/mfa/totp (challenge_token, totp_code)
        API->>Engine: Decrypt totp_secret_enc and verify code with +/- 1 step drift window
    end

    Engine->>DB: Reset failed_login_attempts = 0
    Engine->>Engine: Generate 256-bit cryptographically secure session token
    Engine->>DB: INSERT INTO platform_admin_sessions (status = 'ACTIVE', expires_at = now + 12h, last_active_at = now)
    Engine->>DB: INSERT INTO platform_admin_audit_log (action = 'ADMIN_LOGIN_SUCCESS')
    Engine-->>Portal: 200 OK (Set-Cookie: __Host-cc_admin_session=...; HttpOnly; Secure; SameSite=Strict; Path=/)
    Portal->>Admin: Render Platform Administration Dashboard
```

### 5.2 Session Invariants & Secure Cookie Specifications
1. **RFC 6265bis `__Host-` Cookie Requirements:**
   In compliance with browser cookie security standards, any cookie using the `__Host-` prefix MUST meet all of the following:
   * `Secure`: Sent strictly over encrypted HTTPS connections.
   * `HttpOnly`: Inaccessible to JavaScript (mitigating direct credential theft via XSS).
   * `Path=/`: Set strictly to the root path (`/`). RFC 6265bis forbids path-restricted `__Host-` cookies.
   * **No `Domain` Attribute:** Omitting `Domain` locks the cookie strictly to the host that set it, preventing subdomains or superdomains from accessing it.
2. **CSRF & XSS Defense-in-Depth:**
   * *HttpOnly Limitation:* HttpOnly prevents JavaScript from reading the cookie value, but it does **not** prevent malicious script from issuing authenticated HTTP requests if an XSS vulnerability exists.
   * *Mitigations:*
     * Strict origin checking: The backend strictly validates `Origin` and `Referer` headers against the allowed administrative origin.
     * Custom header enforcement: All state-changing administrative requests require a custom header (e.g., `X-Requested-With: MerchantOS-Admin-Portal` or anti-CSRF token).
     * Strict Content Security Policy (CSP): Prevents inline script execution and unauthorized script sources.
     * `SameSite=Strict`: Prevents cross-site requests from sending the administrative session cookie.
3. **Dual-Tier Expiration:**
   * **Idle Timeout:** 30 minutes of inactivity invalidates the session.
   * **Absolute Lifetime:** 12 hours maximum lifetime, requiring fresh MFA.
4. **Emergency Account Recovery:**
   * In the event of lost hardware keys or authenticator apps, the platform operator can invoke a CLI recovery command (`merchant-os-cloud --recover-admin`) or supply a hashed emergency recovery code directly on the host console. Recovery never creates a second administrator.

---

## 6. Data Management, Monitoring & Isolation Matrix

### 6.1 Database Isolation & Data Access Boundaries
* **Server-Side Authorization Enforcement:** Table prefixes and database triggers alone do not establish security. Authorization must be strictly enforced on the server by verifying that the caller holds an active `PlatformAdmin` session context.
* **Dedicated Platform Repository:** Platform administration operations run through dedicated repository methods (`ControlCenterRepository`). Platform services are not granted general operational database access.
* **Separation from Merchant Operational Queries:** Platform administration queries are logically and structurally separate from merchant operational queries (`sales`, `purchases`, `customers`, `inventory`).
* **Zero Association with Merchant Identities:** Platform administrator identities have no foreign keys, shared identity assumptions, or links to merchant accounts.
* **Security-Sensitive Event Recording:** All administrative provisioning, status adjustments, and recovery events are recorded in `platform_admin_audit_log`.

The platform administrator operates the SaaS/licensing platform, not individual retail shops. The data access boundary is strictly defined:

| Data Domain | Platform Administrator Access | Merchant Shop Owner Access | Technical Enforcement |
| :--- | :---: | :---: | :--- |
| **Merchant Account Metadata** (Legal Name, Store Address, Registration Date) | **READ-ONLY** | **FULL** | Sourced from `cloud_merchant_accounts` & `cloud_businesses`. |
| **Contact Phone Numbers** | **PRIVACY-MASKED** (`+91******3210`) | **FULL** | Masked at repository layer via `mask_phone_number`. Plaintext restricted. |
| **Subscription Entitlements** (Tier, Expiration, Trial Status) | **READ + OVERRIDE** (Audit Reason Required) | **READ-ONLY** | Sourced from `cloud_subscriptions`. Mutations require mandatory audit justification. |
| **Device Fleet Status** (Paired IDs, Hardware Platform, Last Seen) | **READ-ONLY** | **FULL** (Can pair/revoke devices) | Sourced from `cloud_devices`. Platform admin can monitor seat limits. |
| **Platform Telemetry** (Total Stores, Active Seats, Sync Lag) | **FULL** | **NONE** | Aggregate SQL queries against cloud tables. |
| **Merchant Operational Data** (POS Receipts, Sales, Cart Details) | **ZERO ACCESS** | **FULL** | Operational tables exist **only** on merchant local SQLite (`merchant_os.db`). Never synced to platform DB. |
| **Customer Private Ledger** (Customer Debt, Credit Balances) | **ZERO ACCESS** | **FULL** | Kept in merchant local database. |
| **Product Inventory & Supplier Cost** (Wholesale Costs, Stock) | **ZERO ACCESS** | **FULL** | Kept in merchant local database. |
| **User & Device Password Hashes / Private Keys** | **ZERO ACCESS** | **ZERO ACCESS** | `#[serde(skip_serializing)]` on backend; private keys stored only in local hardware keystore. |

### 6.2 Administrative Operations with Mandatory Audit Trails

Every consequential administrative change requires:
1. **Explicit Reason Payload:** The API payload requires `reason: string` (minimum 10 characters).
2. **Atomic Audit Logging:** The operation and its audit record are executed within an `IMMEDIATE` database transaction.
3. **Structured Context:** Stored with IP address, user agent, before-and-after state JSON, and exact UTC timestamp.

```rust
// Contract requirement for administrative overrides
pub struct UpdateSubscriptionOverrideInput {
    pub plan_code: String,
    pub extends_days: Option<u32>,
    pub status: CloudSubscriptionStatus,
    pub mandatory_reason: String, // Minimum 10 chars, strictly enforced
}
```

---

## 7. Security Architecture & Threat Model

### 7.1 Threat Matrix & Mitigations

| Threat Vector | Attack Scenario | Architectural Defense |
| :--- | :--- | :--- |
| **T1: Retail Cashier Privilege Escalation** | A cashier at a store counter attempts to open the admin portal or execute admin IPC commands. | **Elimination of Surface:** The admin UI and IPC commands are completely stripped from `apps/desktop`. The admin portal is on an external domain inaccessible via local app controls. |
| **T2: Merchant Token Injection** | An attacker steals a merchant bearer token (`tok_...` or `tok_cloud_...`) and sends it to `/api/v1/admin/*`. | **Strict Token Rejection:** `ControlCenterService::validate_session` checks token prefixes and hashes against `platform_admin_sessions`. Merchant tokens return `403 Forbidden`. |
| **T3: First-Admin Race Condition** | Two concurrent requests attempt to bootstrap the first administrator simultaneously. | **SQLite Immediate Lock:** `conn.transaction_with_behavior(Immediate)` serializes bootstrap. The second attempt hits `COUNT >= 1` and trigger `trg_platform_admins_single_operator`, failing with `409 Conflict`. |
| **T4: Admin Session Hijacking** | An attacker intercepts or snoops an administrative session cookie on an untrusted network. | **Defense in Depth:** TLS 1.3 encryption in transit, `__Host-` cookie prefixes, `HttpOnly`, `SameSite=Strict`, 30-minute idle timeouts, and IP/User-Agent binding. |
| **T5: Brute-Force Password Guessing** | An automated bot attempts high-velocity password guessing against the admin login endpoint. | **Progressive Backoff & Lockout:** Rate limited by IP (max 5 requests/min). After 5 failed attempts, the single account is locked for 30 minutes. Failed attempts audited. |
| **T6: Phishing & Credential Interception** | An operator is tricked into entering credentials on a spoofed domain. | **FIDO2 / WebAuthn:** Cryptographic challenge-response signed by the authentic hardware key is bound to the origin `admin.merchantos.example.com`, rendering phishing credentials useless. |
| **T7: Accidental Account Suspension** | Operator clicks "Suspend Merchant" by mistake, halting a business. | **Two-Factor UI Confirmation:** Modal requiring typing the merchant name and providing an explicit reason before the action button is enabled. |
| **T8: Database SQL Injection** | Malicious input passed to merchant directory search terms. | **Parameterized Prepared Statements:** All queries in `ControlCenterRepository` use parameterized queries with typed parameter vectors. Zero dynamic SQL string concatenation. |

---

## 8. Deployment Architecture & Remote Web Access

### 8.1 Production Deployment Topology

```mermaid
flowchart LR
    subgraph ClientLayer [Client Tier]
        AdminBrowser["Admin Web Browser\n(macOS / Windows / Linux)"]
    end

    subgraph EdgeLayer [Edge & Security Tier]
        DNS["Authoritative DNS\n(Cloudflare / Route53)"]
        WAF["WAF & Reverse Proxy\n(Nginx / Caddy / Cloudflare Edge)\n- Strict HTTPS (TLS 1.3)\n- IP Allowlist / Geo-fencing\n- Rate Limiting\n- Security Headers (HSTS, CSP)"]
    end

    subgraph ServiceLayer [Platform Application Tier]
        StaticHost["Admin Portal Static Host\n(apps/admin-portal SPA)\nVite Production Build"]
        CloudServer["merchant-os-cloud Daemon\nPort 8080 (Loopback Only)\n- REST API (/api/v1/*)\n- Admin API (/api/v1/admin/*)\n- Health Checks (/health/*)"]
    end

    subgraph DataLayer [Persistent Storage Tier]
        CloudDB[("/data/cloud.db\nSQLite WAL Mode\nPeriodic Automated Encrypted Backups")]
    end

    AdminBrowser -->|HTTPS admin.merchantos.com| DNS
    DNS --> WAF
    WAF -->|Static Assets| StaticHost
    WAF -->|API Proxy: /api/v1/admin/*| CloudServer
    CloudServer --> CloudDB
```

### 8.2 Security Headers Specification
The reverse proxy must inject strict security headers for all administration portal responses:
```http
Strict-Transport-Security: max-age=63072000; includeSubDomains; preload
X-Frame-Options: DENY
X-Content-Type-Options: nosniff
Referrer-Policy: strict-origin-when-cross-origin
Content-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self' https://admin.merchantos.example.com; frame-ancestors 'none';
Permissions-Policy: geolocation=(), microphone=(), camera=(), payment=()
```

---

## 9. Existing Task 7 Component Classification & Reuse Strategy

Every module developed in Phase 1, Task 7 was inspected to prevent waste and maximize stability:

```
Existing Task 7 Implementation
├── apps/desktop/src-tauri/src/control_center/
│   ├── models.rs            ───> [REUSE AS-IS] (DTOs, Roles, Status Enums)
│   ├── repository.rs        ───> [REUSE AS-IS] (Directory search, phone masking, metrics)
│   ├── service.rs           ───> [REUSE WITH SECURITY IMPROVEMENTS] (Add TOTP/WebAuthn, single-admin trigger)
│   └── commands.rs          ───> [REPLACE / REMOVE FROM DESKTOP] (Strip IPC from POS app)
├── apps/desktop/src/
│   ├── workspaces/
│   │   └── ControlCenterWorkspace.tsx ──> [ADAPT INTO SEPARATE WEB APP] (Port to apps/admin-portal)
│   └── services/
│       └── control-center.service.ts  ──> [ADAPT] (Convert from invoke() to fetch())
└── apps/desktop/src-tauri/src/bin/
    └── cloud_server.rs      ───> [REUSE WITH IMPROVEMENTS] (Add setup key validation)
```

### Detailed Component Inventory:

1. **Reuse As-Is (No modifications needed):**
   * [`ControlCenterRepository`](file:///C:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs): Parameterized queries for merchant directory pagination, sorting, search, phone number privacy masking (`mask_phone_number`), and aggregate telemetry metrics.
   * Administrative Models & DTOs in [`models.rs`](file:///C:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/models.rs): `MerchantDirectoryItemDto`, `PlatformShopInfoDto`, `ControlCenterDashboardDto`, `PlatformAdminSession`.
   * Serialization Redaction annotations: `#[serde(skip_serializing)]` on password hashes.
   * Database Migration `0008_build06b_control_center.sql`: Core schema for `platform_admins`, `platform_admin_sessions`, and `platform_admin_audit_log`.

2. **Reuse with Security Improvements:**
   * [`ControlCenterService`](file:///C:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs): Add single-administrator database enforcement, TOTP validation, and WebAuthn challenge verification.
   * [`cloud_server.rs`](file:///C:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs): Require `MERCHANT_OS_BOOTSTRAP_SETUP_KEY` during CLI execution to eliminate accidental or local unauthorized bootstrap.

3. **Adapt for the Separate Portal:**
   * UI Views in [`ControlCenterWorkspace.tsx`](file:///C:/Users/adity/Merchant%20OS/apps/desktop/src/workspaces/ControlCenterWorkspace.tsx): Extract into a dedicated package `apps/admin-portal`.
   * Client Service [`control-center.service.ts`](file:///C:/Users/adity/Merchant%20OS/apps/desktop/src/services/control-center.service.ts): Replace `@tauri-apps/api/core` `invoke(...)` calls with standard browser `fetch(...)` targeting `https://admin.merchantos.example.com/api/v1/admin/*` with HTTP-only credentials.

4. **Replace / Remove from Desktop Client:**
   * Tauri Commands [`commands.rs`](file:///C:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/commands.rs): Remove `control_center_*` commands from `lib.rs` and the desktop build.
   * Desktop Navigation in [`App.tsx`](file:///C:/Users/adity/Merchant%20OS/apps/desktop/src/App.tsx): Remove `surfaceView === "control_center"` and all administrative buttons from the POS client.

---

## 10. Offline-First Preservation & Storefront Autonomy

The architecture guarantees 100% independence for retail stores:
1. **Local Operational Authority:** All retail checkout, receipt printing, loose/packaged barcode scanning, customer returns, cash ledger adjustments, and supplier purchases run on local SQLite (`merchant_os.db`).
2. **Zero Runtime Dependency:** A complete outage, denial of service, or maintenance window of the Platform Administration Portal has **zero impact** on merchant store operations.
3. **Deterministic Sync Worker:** The background sync worker (`sync/worker.rs`) queues events in `sync_outbox` and syncs with `api.merchantos.com/api/v1/sync` when connectivity exists, independent of whether an administrator is logged into the portal.

---

## 11. Phased Implementation Plan

```mermaid
gantt
    title Merchant OS 2.0 — Platform Admin Portal Implementation Roadmap
    dateFormat  YYYY-MM-DD
    section Phase A: Backend Security
    Single-Admin Trigger & Setup Key      :a1, 2026-11-05, 2d
    Two-Stage MFA (TOTP & WebAuthn)       :a2, after a1, 3d
    section Phase B: API Hardening
    Cookie Auth & CSRF Protection         :b1, after a2, 2d
    Rate Limiting & Lockout Engine        :b2, after b1, 2d
    section Phase C: Admin Portal App
    Scaffold apps/admin-portal Vite App    :c1, after b2, 2d
    Port Directory & Dashboard UI         :c2, after c1, 3d
    section Phase D: Desktop Hardening
    Strip Admin Surface from Desktop POS  :d1, after c2, 1d
    Verify Zero Desktop Admin Exposure    :d2, after d1, 1d
    section Phase E: Production Readiness
    End-to-End Security Audit & Verification:e1, after d2, 3d
```

### Phase A: Sole Administrator Identity & Secure CLI Provisioning
* **Objective:** Enforce the single-administrator constraint and secure the CLI bootstrap mechanism.
* **Components Affected:** `control_center/service.rs`, `bin/cloud_server.rs`, `database/migrations/`.
* **Database Changes:** Add additive migration `0016_platform_admin_security_hardening.sql` adding `totp_secret_enc`, `webauthn_*`, `locked_until`, and trigger `trg_platform_admins_single_operator`.
* **Security Requirements:** CLI bootstrap requires `MERCHANT_OS_BOOTSTRAP_SETUP_KEY`. Rejects any second administrator creation.
* **Tests Required:** Test single-admin trigger enforcement, setup key validation, and secret scrubbing.
* **Acceptance Criteria:** Exactly one administrator can be created; second creation fails at the database level.

### Phase B: Dedicated Administrative API Boundary & Two-Stage MFA
* **Objective:** Establish the separate `/api/v1/admin/*` HTTP authentication boundary with MFA support.
* **Components Affected:** `cloud/api.rs`, `control_center/service.rs`, `cloud/server.rs`.
* **Database Changes:** None (schema created in Phase A).
* **Security Requirements:** Support TOTP verification (RFC 6238) and WebAuthn assertion validation. Issue `__Host-` session cookies. Account lockout after 5 consecutive failures.
* **Tests Required:** Unit tests for TOTP verification, drift window (+/- 1 step), lockout timer, and cookie validation.
* **Acceptance Criteria:** Login without MFA cannot access administrative endpoints.

### Phase C: Dedicated Web Portal Application (`apps/admin-portal`)
* **Objective:** Create the standalone web application for the platform operator.
* **Components Affected:** New workspace `apps/admin-portal` in `package.json`.
* **Dependencies:** React 19, TypeScript 5.8, Vite 6, `@merchant-os/shared`.
* **Security Requirements:** Web application communicates strictly via HTTPS with credentials; zero local IPC dependencies; strict CSP headers.
* **Tests Required:** Frontend contract verification tests and end-to-end authentication tests.
* **Acceptance Criteria:** Standalone portal runs independently of the desktop app; provides dashboard, directory, and subscription views.

### Phase D: Desktop Application Hardening
* **Objective:** Remove all administrative attack surfaces from the retail merchant POS desktop app.
* **Components Affected:** `apps/desktop/src/App.tsx`, `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src-tauri/src/commands.rs`.
* **Actions:**
  1. Remove `control_center_*` commands from Tauri `invoke_handler!`.
  2. Delete `surfaceView === "control_center"` and the "Platform Control Center" button from `App.tsx`.
  3. Remove `ControlCenterWorkspace.tsx` from `apps/desktop/src/workspaces/`.
* **Security Requirements:** POS binary must contain zero administrative entry points.
* **Tests Required:** Desktop regression suite, architecture tests confirming zero admin commands in desktop binary.
* **Acceptance Criteria:** Cashiers and store owners cannot access or trigger any platform administration operations.

### Phase E: Enhanced Subscription & Account Governance
* **Objective:** Implement mandatory audit reasons for all administrative overrides.
* **Components Affected:** `control_center/service.rs`, `control_center/repository.rs`, `apps/admin-portal`.
* **Database Changes:** Ensure `platform_admin_audit_log` records before/after state and mandatory reason text.
* **Security Requirements:** Any manual subscription extension or account suspension without a reason >= 10 characters is rejected by the backend.
* **Tests Required:** Verification tests for audit logging of status overrides.
* **Acceptance Criteria:** Every administrative state mutation is traceable to the operator with recorded justification.

### Phase F: Security Verification, Build & Deployment Runbook
* **Objective:** Full regression verification, automated builds, and deployment readiness.
* **Components Affected:** CI/CD workflows, Docker container definitions, deployment guides.
* **Security Requirements:** OWASP Top 10 compliance audit; automated secrets scanning; zero warnings on `cargo clippy` and `npm run typecheck`.
* **Tests Required:** Full suite (301+ Rust backend tests, 43+ TypeScript contract tests, production bundle verification).
* **Acceptance Criteria:** Clean builds for both `apps/admin-portal` and `merchant-os-cloud`.

---

## 12. Risk Management & Unresolved Design Decisions

| Risk / Decision | Impact | Recommended Resolution |
| :--- | :--- | :--- |
| **WebAuthn Browser Availability** | In headless test environments or legacy browsers, WebAuthn may not be available. | Implement RFC 6238 TOTP (Google Authenticator / 1Password) as the standard, universally supported baseline, with WebAuthn as the enhanced preferred option. |
| **Domain Separation Strategy** | Deploying on a path (`api.merchantos.com/admin`) vs subdomain (`admin.merchantos.com`). | Subdomain separation (`admin.merchantos.com`) is strongly recommended to isolate cookies, localStorage, and origin permissions from merchant cloud traffic. |
| **Database Colocation Trade-off** | Should the platform tables reside in `cloud.db` or a separate `platform.db`? | Colocating in `cloud.db` using table prefixing (`platform_*`) is recommended for Phase 2. The database trigger `trg_platform_admins_single_operator` and role isolation provide complete security without the operational complexity of managing two distributed SQLite connections in `merchant-os-cloud`. |

---

## 13. Baseline Integrity Confirmation

* **No Application Code Modified:** Zero changes to Rust, TypeScript, or SQL code were made during this architecture-design phase.
* **No Database Migrations Run:** Database schemas remain 100% identical to the accepted Phase 1, Task 7 baseline.
* **Tag Preservation:** Frozen release tag `v0.1.0` remains locked at commit `e247206cfbd306db1614848388d47b7140509bc4`.
* **Git Status:** Clean repository state with zero commits, pushes, or deployments.

