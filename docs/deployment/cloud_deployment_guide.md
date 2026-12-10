# Merchant OS 2.0 — Cloud Service Deployment Guide
**BUILD 07: Production Cloud & Merchant Account Infrastructure**

## 1. Architectural Boundaries

Merchant OS enforces a strict architectural division between its offline-first desktop application and its cloud account/synchronization backend:

```
+-------------------------------------------------------+
|           Desktop Application (Client Side)           |
|  - React UI & Local Offline Operations                |
|  - Authoritative Local SQLite Store (merchant_os.db)  |
|  - Transactional Outbox (sync_outbox)                 |
|  - Sync Worker (sync/worker.rs)                       |
+-------------------------------------------------------+
                            |
                   (Internet / HTTPS)
                            |
                            v
+-------------------------------------------------------+
|             Cloud Service (Server Side)               |
|  - Standalone Daemon (merchant-os-cloud)              |
|  - REST & Synchronization Endpoints (/api/v1/*)       |
|  - Control Center Management Endpoints (/api/v1/admin)|
|  - Multi-Tenant Isolation & Device Authorization     |
|  - Dedicated Cloud SQLite Database (cloud.db)         |
+-------------------------------------------------------+
```

### Invariants:
1. **Offline Autonomy**: Desktop operations (sales POS, purchases, inventory, customer ledger) operate 100% offline using local SQLite. Cloud availability is never a prerequisite for local checkout.
2. **Storage Isolation**: The cloud service uses a dedicated cloud database (`MERCHANT_OS_CLOUD_DB_PATH`). It never accesses, locks, or shares a desktop user's local database file.
3. **Multi-Tenant Security**: Every cloud query strictly scopes by `merchant_account_id`.
4. **Credential Safety**: Plaintext passwords and tokens are never persisted in the database. Production secrets are never embedded in desktop client code.

---

## 2. Configuration System & Environment Variables

The cloud service supports three validated environment modes (`development`, `test`, `production`), configured via environment variables:

| Variable | Description | Default (Dev) | Production Requirement |
| :--- | :--- | :--- | :--- |
| `MERCHANT_OS_ENV` | Environment profile | `development` | Set to `production` |
| `MERCHANT_OS_CLOUD_HOST` | Host bind address | `127.0.0.1` | `0.0.0.0` (in container/cloud) |
| `MERCHANT_OS_CLOUD_PORT` | HTTP bind port | `8080` | Required valid port |
| `MERCHANT_OS_CLOUD_DB_PATH` | Path to cloud database | `data/cloud_dev.db` | **Mandatory**; cannot be `:memory:` or desktop db |
| `MERCHANT_OS_SERVER_SECRET` | Master cryptographic secret | Dev fallback with warning | **Mandatory**; min 32 chars, cannot be placeholder |
| `MERCHANT_OS_ALLOWED_ORIGINS` | Permitted CORS web origins | `http://localhost:5173,...` | **Mandatory**; explicit HTTPS origins, no `*` |
| `MERCHANT_OS_MAX_BODY_SIZE_BYTES` | Request body payload cap | `2097152` (2MB) | Optional (default: 2MB) |
| `MERCHANT_OS_REQUEST_TIMEOUT_MS` | Read/write socket timeout | `15000` (15s) | Optional (default: 15s) |
| `MERCHANT_OS_LOG_LEVEL` | Logging level | `info` | `info` or `warn` |
| `MERCHANT_OS_TRUSTED_PROXIES` | Upstream reverse proxy IPs | `127.0.0.1,::1` | Configure for reverse proxy |

---

## 3. Operational Endpoints

The service provides standard operational endpoints for container orchestrators, load balancers, and monitoring systems:

### Liveness Probe
- **Endpoint**: `GET /health/live` (alias: `GET /healthz`)
- **Status**: `200 OK`
- **Payload**:
  ```json
  {
    "status": "LIVE",
    "uptimeSeconds": 1420,
    "environment": "production",
    "timestamp": "1728551234567_epoch_ms"
  }
  ```

### Readiness Probe
- **Endpoint**: `GET /health/ready`
- **Behavior**: Executes an active `SELECT 1` query against the cloud database.
- **Status When Healthy**: `200 OK`
  ```json
  {
    "status": "READY",
    "database": "CONNECTED",
    "uptimeSeconds": 1420,
    "timestamp": "1728551234567_epoch_ms"
  }
  ```
- **Status When Database Disconnected**: `503 Service Unavailable`
  ```json
  {
    "status": "NOT_READY",
    "database": "DISCONNECTED",
    "error": "Database connectivity failed",
    "uptimeSeconds": 1420,
    "timestamp": "1728551234567_epoch_ms"
  }
  ```

### Service Version Information
- **Endpoint**: `GET /api/v1/health`
- **Status**: `200 OK`
- **Payload**:
  ```json
  {
    "status": "HEALTHY",
    "service": "merchant-os-cloud",
    "version": "0.1.0",
    "build": "BUILD_07",
    "environment": "production",
    "uptimeSeconds": 1420
  }
  ```

---

## 4. Deployment Instructions

### Option A: Bare-Metal / Virtual Machine
1. **Build Release Binary**:
   ```bash
   cargo build --release --manifest-path apps/desktop/src-tauri/Cargo.toml --bin merchant-os-cloud
   ```
2. **Configure Environment**:
   Copy `.env.cloud.example` to `.env.cloud` and provide production secrets.
3. **Execute Migrations & Start**:
   ```bash
   # Validate configuration
   ./target/release/merchant-os-cloud --validate

   # Run migrations
   ./target/release/merchant-os-cloud --migrate

   # Start daemon
   ./target/release/merchant-os-cloud
   ```

### Option B: Docker Container Deployment
1. **Build Image**:
   ```bash
   docker build -f Dockerfile.cloud -t merchant-os-cloud:v0.1.0 .
   ```
2. **Run Container with Persistent Volume**:
   ```bash
   docker run -d \
     --name merchant-os-cloud \
     -p 8080:8080 \
     -v merchant_cloud_data:/data \
     --env-file .env.cloud \
     merchant-os-cloud:v0.1.0
   ```
3. **Docker Compose**:
   ```bash
   docker compose -f docker-compose.cloud.yml up -d
   ```

---

## 5. Reverse Proxy & TLS Termination (Nginx Example)

```nginx
server {
    listen 443 ssl http2;
    server_name api.merchantos.example.com;

    ssl_certificate /etc/letsencrypt/live/api.merchantos.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/api.merchantos.example.com/privkey.pem;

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

## 6. Cloud Database Backup & Disaster Recovery Procedure

Because the cloud SQLite database operates with Write-Ahead Logging (`WAL`), ordinary filesystem copying (`cp` or file upload) while the server is running can produce a corrupt snapshot or miss committed transactions currently in `cloud.db-wal`.

### 1. Online Consistent Backup Procedure
Use the built-in online backup utility, which leverages SQLite's online backup API to take a transactional, WAL-consistent point-in-time snapshot without pausing or locking out active clients:

```bash
# Using the standalone binary:
./target/release/merchant-os-cloud --backup /backups/cloud_backup_$(date +%Y%m%d_%H%M%S).db

# In Docker / Container environments:
docker exec -t merchant-os-cloud-service /usr/local/bin/merchant-os-cloud --backup /data/backup_$(date +%Y%m%d_%H%M%S).db
```

Alternatively, standard SQLite CLI tools may be used against the live database:
```bash
sqlite3 /data/cloud.db ".backup /backups/cloud_snapshot.db"
# or
sqlite3 /data/cloud.db "VACUUM INTO '/backups/cloud_snapshot.db'"
```

### 2. Disaster Recovery & Database Restoration Procedure
To restore from a backup:
1. Stop the cloud service daemon:
   ```bash
   systemctl stop merchant-os-cloud
   # or
   docker compose -f docker-compose.cloud.yml stop
   ```
2. Archive the existing database file and WAL artifacts:
   ```bash
   mv /data/cloud.db /data/cloud.db.corrupt_backup
   rm -f /data/cloud.db-wal /data/cloud.db-shm
   ```
3. Copy the verified backup into the configured database location:
   ```bash
   cp /backups/cloud_snapshot.db /data/cloud.db
   chmod 600 /data/cloud.db
   chown merchantos:merchantos /data/cloud.db
   ```
4. Verify migration state and integrity:
   ```bash
   ./target/release/merchant-os-cloud --validate
   ./target/release/merchant-os-cloud --migrate
   ```
5. Restart the service daemon:
   ```bash
   systemctl start merchant-os-cloud
   # or
   docker compose -f docker-compose.cloud.yml start
   ```
6. Probe readiness:
   ```bash
   curl -i http://127.0.0.1:8080/health/ready
   # Expected response: 200 OK {"status": "READY", "database": "CONNECTED"}
   ```

