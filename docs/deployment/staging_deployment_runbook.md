# Merchant OS 2.0 — Staging Deployment Runbook
**BUILD 09: Controlled Staging Deployment & Operational Runbook**

---

## 1. Overview & Purpose

This runbook defines the exact procedure for conducting a controlled, secure staging deployment of the standalone **Merchant OS Cloud Service** (`merchant-os-cloud`).

### Key Invariants:
1. **Never Expose Directly to the Public Internet**: Service binds strictly to loopback (`127.0.0.1`). Public or staging network access must pass through a dedicated, TLS-terminating reverse proxy.
2. **Synthetic Data Only**: Real merchant, grocery, customer, or payment data is strictly prohibited in staging.
3. **Customer Synchronization Boundary**: Customer records remain the **only** cloud-synchronized business domain.
4. **Offline Autonomy Preservation**: Cloud availability is never a dependency for local retail/grocery operations.
5. **No Secret Leakage**: Credentials and tokens must never appear in logs, shell history, error payloads, or version control.

---

## 2. Prerequisites & Host Requirements

Before initiating a staging deployment, verify the target host meets these prerequisites:

| Requirement | Minimum Specification | Verification Command |
| :--- | :--- | :--- |
| **Operating System** | Linux (Debian 11+, Ubuntu 22.04+, or RHEL 9+) | `uname -srm` |
| **Runtime User** | Dedicated non-root service account (`merchantos`) | `id merchantos` |
| **Binary Daemon** | Compiled release binary (`merchant-os-cloud`) | `merchant-os-cloud --version` |
| **Container Engine** | Docker 24+ & Docker Compose v2 (if running in Docker) | `docker --version && docker compose version` |
| **Cryptography Tool** | OpenSSL 1.1+ (for cryptographically random secrets) | `openssl version` |
| **HTTP Inspection** | `curl` and `jq` | `curl --version && jq --version` |
| **Reverse Proxy** | Nginx 1.20+ or Caddy 2.7+ (with valid TLS certificate) | `nginx -v` or `caddy version` |
| **Storage** | Dedicated persistent directory `/data` or `/var/lib/merchantos` | `df -h /var/lib/merchantos` |

---

## 3. Environment Configuration & Secret Generation

### 3.1. Generate Production-Grade Cryptographic Secret
Generate a unique, cryptographically random secret of at least 32 bytes (64 hex characters):

```bash
# Generate secret and save temporarily to an operator-restricted file
openssl rand -hex 32 > /tmp/merchant_os_staging.secret
chmod 600 /tmp/merchant_os_staging.secret
```

### 3.2. Staging Configuration (`.env.cloud.staging`)
Create `/etc/merchantos/staging.env` (accessible only by the `merchantos` user):

```ini
# Runtime Environment Profile
MERCHANT_OS_ENV=production

# Network Binding (Loopback Only)
MERCHANT_OS_CLOUD_HOST=127.0.0.1
MERCHANT_OS_CLOUD_PORT=8080

# Authoritative Cloud Database File
# MUST be isolated from any desktop user operational database (e.g., merchant_os.db)
MERCHANT_OS_CLOUD_DB_PATH=/var/lib/merchantos/staging_cloud.db

# Cryptographic Master Secret (generated above)
MERCHANT_OS_SERVER_SECRET=7f8a9b1c2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a

# Allowed CORS Web Origins (Strict HTTPS required in production mode)
MERCHANT_OS_ALLOWED_ORIGINS=https://staging-control.merchantos.example.com

# Request Constraints
MERCHANT_OS_MAX_BODY_SIZE_BYTES=2097152
MERCHANT_OS_REQUEST_TIMEOUT_MS=15000
MERCHANT_OS_LOG_LEVEL=info

# Upstream Reverse Proxy Addresses
MERCHANT_OS_TRUSTED_PROXIES=127.0.0.1,::1
```

```bash
chmod 600 /etc/merchantos/staging.env
chown merchantos:merchantos /etc/merchantos/staging.env
```

---

## 4. Staging Reverse Proxy & TLS Configuration

### 4.1. Architecture
```
[Client / Browser / Desktop App]
             |
             | (HTTPS / Port 443 with TLS 1.3)
             v
[Reverse Proxy: Nginx / Caddy]
  - Terminates TLS
  - Injects X-Forwarded-For, X-Forwarded-Proto, X-Request-ID
  - Connects via Loopback
             |
             | (HTTP / Port 8080 on 127.0.0.1)
             v
[merchant-os-cloud Daemon]
```

### 4.2. Example Nginx Configuration (`/etc/nginx/sites-available/staging-cloud`)
```nginx
server {
    listen 443 ssl http2;
    server_name staging-control.merchantos.example.com;

    # Valid TLS Certificates (Let's Encrypt or Internal Staging CA)
    ssl_certificate /etc/letsencrypt/live/staging-control.merchantos.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/staging-control.merchantos.example.com/privkey.pem;
    ssl_protocols TLSv1.2 TLSv1.3;
    ssl_ciphers HIGH:!aNULL:!MD5;

    # Enforce request body size limit at proxy
    client_max_body_size 2M;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;

        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header X-Request-ID $request_id;

        proxy_connect_timeout 5s;
        proxy_read_timeout 15s;
        proxy_send_timeout 15s;
    }
}
```

---

## 5. Deployment Step-by-Step Execution

### Step 5.1: Configuration Pre-flight Validation
Execute `--validate` to verify environment settings fail-closed without starting a listener:

```bash
set -a
source /etc/merchantos/staging.env
set +a

/usr/local/bin/merchant-os-cloud --validate
```
*Expected Output:*
```
[CloudServer] Configuration validated successfully.
[CloudServer] Configuration valid: Environment: production, Host: 127.0.0.1, Port: 8080, ...
```

### Step 5.2: Execute Cloud Database Migrations
Run idempotent database migrations:

```bash
/usr/local/bin/merchant-os-cloud --migrate
```
*Expected Output:*
```
[CloudServer] Initializing cloud database at: /var/lib/merchantos/staging_cloud.db
[CloudServer] Cloud database initialized and migrations verified.
[CloudServer] Database migrations applied successfully. Exiting.
```

### Step 5.3: Start Service Daemon

#### Option A: Systemd Service (Bare Metal / VM)
```bash
sudo systemctl enable merchant-os-cloud
sudo systemctl start merchant-os-cloud
sudo systemctl status merchant-os-cloud
```

#### Option B: Docker Compose
```bash
docker compose -f docker-compose.cloud.yml up -d
docker compose -f docker-compose.cloud.yml ps
```

---

## 6. Post-Deployment Verification & Health Probes

Verify operational endpoints immediately following startup:

```bash
# 1. Liveness Probe (Should return HTTP 200 and LIVE status)
curl -i http://127.0.0.1:8080/health/live

# 2. Readiness Probe (Must verify live database connectivity)
curl -i http://127.0.0.1:8080/health/ready

# 3. Service Version Probe
curl -i http://127.0.0.1:8080/api/v1/health

# 4. HTTPS Reverse-Proxy Verification
curl -i https://staging-control.merchantos.example.com/health/ready
```

---

## 7. Staging Security & Operational Test Cases

Execute these verification checks using synthetic data:

### 7.1. Authentication & Session Lifecycle
```bash
# 1. Attempt unauthenticated request (Must return HTTP 401)
curl -i http://127.0.0.1:8080/api/v1/me

# 2. Attempt invalid token (Must return HTTP 401)
curl -i -H "Authorization: Bearer invalid_token_xyz" http://127.0.0.1:8080/api/v1/me
```

### 7.2. Multi-Tenant Account Isolation
Verify account separation using two synthetic accounts (`macct_staging_01` and `macct_staging_02`):
1. Obtain authenticated token for `macct_staging_01`.
2. Attempt to query users, businesses, or sync events of `macct_staging_02`.
3. Verify server returns `401 Unauthorized` or `403 Forbidden`.

### 7.3. Sync Subscription & Device Entitlements
1. Create device with `REVOKED` status.
2. Attempt sync push: server must reject with `403 Forbidden`.
3. Set subscription to `EXPIRED`: server must reject with `403 Forbidden`.

### 7.4. Customer-Only Sync Domain Boundary
Attempt pushing an entity other than `customer` (e.g. `product`, `sale`, `ledger`):
* Server router must reject mutation (`400 Bad Request` or domain mutation rejection).

---

## 8. Database Persistence, Backup & Disaster Recovery

### 8.1. Create Live Online Backup
Use the standalone backup utility to create a WAL-consistent snapshot:

```bash
/usr/local/bin/merchant-os-cloud --backup /var/backups/merchantos/staging_$(date +%Y%m%d_%H%M%S).db
```

### 8.2. Verify Disaster Recovery Restoration
1. Stop the staging daemon:
   ```bash
   sudo systemctl stop merchant-os-cloud
   ```
2. Move active database to backup:
   ```bash
   mv /var/lib/merchantos/staging_cloud.db /var/lib/merchantos/staging_cloud.db.bak
   rm -f /var/lib/merchantos/staging_cloud.db-wal /var/lib/merchantos/staging_cloud.db-shm
   ```
3. Restore from verified snapshot:
   ```bash
   cp /var/backups/merchantos/staging_snapshot.db /var/lib/merchantos/staging_cloud.db
   chmod 600 /var/lib/merchantos/staging_cloud.db
   chown merchantos:merchantos /var/lib/merchantos/staging_cloud.db
   ```
4. Start daemon and probe readiness:
   ```bash
   sudo systemctl start merchant-os-cloud
   curl -i http://127.0.0.1:8080/health/ready
   ```

---

## 9. Offline-First Desktop Integrity Verification

While the staging cloud server is running, perform the following desktop client tests:
1. Start desktop application with valid cloud sync configuration.
2. Sever network connection (disable WiFi or block port 8080).
3. Perform sales POS checkout and inventory deductions.
4. Create a new local customer and verify `sync_outbox` atomic creation.
5. Reconnect network: verify background sync worker resumes and pushes customer without errors.

---

## 10. Shutdown, Cleanup & Rollback Procedures

### 10.1. Graceful Staging Teardown
```bash
# Systemd mode:
sudo systemctl stop merchant-os-cloud

# Docker mode:
docker compose -f docker-compose.cloud.yml down
```

### 10.2. Safe Cleanup (Preserving User Operational Data)
To reset staging data without touching desktop files:
```bash
# Only remove the explicitly configured staging cloud database
rm -f /var/lib/merchantos/staging_cloud.db*
# NEVER delete desktop application database 'merchant_os.db'
```

### 10.3. Rollback Procedure
If staging validation detects a fatal regression:
1. Stop the cloud service.
2. Revert the binary to the previously validated build.
3. Restore the cloud database from the pre-deployment backup.
4. Restart the service and verify `/health/ready`.

---

## 11. Troubleshooting Common Issues

| Symptom | Probable Cause | Corrective Action |
| :--- | :--- | :--- |
| **Startup aborts: `server_secret` error** | Secret missing or contains `dev_insecure` | Generate fresh 32-byte secret with `openssl rand -hex 32` |
| **Startup aborts: `database_path` error** | Path points to desktop `merchant_os.db` | Configure dedicated path `/var/lib/merchantos/staging_cloud.db` |
| **`403 Forbidden` on CORS preflight** | Origin not in `MERCHANT_OS_ALLOWED_ORIGINS` | Add exact HTTPS web origin to configuration |
| **`503 Service Unavailable` on `/health/ready`** | Database file locked or unwriteable | Check directory write permissions and ownership |
| **Bind error: `Address already in use`** | Lingering previous process on port 8080 | Check with `ss -tulpn \| grep 8080` and stop previous daemon |
