# Phase 7.7 · Expenses Management

Reviewed against `a1fe1da` on Windows. The Android target was the dedicated `MerchantOS77_QA` API 37 emulator. All transactions used disposable test data. No production migration or merchant database changed.

## Findings and fixes

| Priority | Finding | Change and verification |
|---|---|---|
| High | The registered logout command dropped the identity without clearing prepared quotes. The old tests called feature-specific helpers. | Identity replacement now clears the old user's pending entries. All eight caches participate through the same preparation guard. Tests call the production logout path and exercise multiple caches, same-user re-login and account changes. |
| High | Review cancellation dismissed the UI but left a confirmable quote. | The typed `cancel_expense` command removes the current user's quote. A cancelled token fails confirmation without writing an expense. |
| High | Decimal input passed through floating-point rounding. | The UI validates decimal digits and Indian grouping before conversion. Rust rejects amounts outside the safe integer range and checks the combined total in the transaction. |
| Medium | A delayed summary could show zero while loading. Previous-session responses could repopulate the screen. | Loading and unavailable states are explicit. Logout clears forms, filters, receipts and history. Request counters discard obsolete responses. |
| Medium | Narrow layouts and the keyboard reduced access to the review footer. | The ledger scrolls within the workspace. Short dialogs scroll as a unit. The receipt shows the recorded actor. |

## Transaction integrity

Rust checks expense permission on preparation and confirmation. A session guard serializes identity changes with insertion and consumption of prepared quotes. A confirmation already in progress finishes before logout completes. Two concurrent confirmations of one token yield one committed expense. An injected audit failure rolls the transaction back. The expense suite uses temporary databases, including one reopened from disk.

The expense isolation test guards 15 unrelated tables against inserts, updates and deletes. It also compares stock and outstanding balances. No changes were made to the accounting model or report formulas.

## Verification

| Check | Result |
|---|---|
| Shared build, desktop and workspace type checks, production workspace build | Passed |
| Workspace tests | 36 passed across portal, contracts and currency parsing |
| Rust expense suite | 17 passed |
| Rust full suite | 1,040 passed, 0 failed, 0 ignored. The additional write guards were also verified in a focused run. |
| Windows Cargo check and Android ARM64 library check | Passed |
| Windows Tauri | Isolated SQLite and WebView2 profile at 900 × 651. Tested onboarding, cancellation, recording, receipt, refresh, sign-out, re-login and a Unicode voucher. |
| Android ARM64 debug APK | Built, installed and launched. Exercised the Tauri WebView offline with mobile data and Wi-Fi disabled. |
| Physical Android device | Pending |

The emulator showed a decimal keyboard at 360dp. The review action remained reachable with the keyboard visible. Review and receipt fit portrait widths of 360 and 392dp. At 734 × 312 the dialog scrolled vertically. Search by actor, category filtering, cancellation and sign-out during review were exercised. The first ₹1,234.56 voucher appeared once in history and reduced net cash flow by ₹1,234.56. After a cold restart the final APK showed both that voucher and a ₹0.29 voucher titled चाय. Cancelling a further review left the total at ₹1,234.85.

The initial emulator launch stalled at database initialization once. Subsequent launches and cold-start persistence checks succeeded. The cause was not established. Recheck first launch on physical hardware before distribution. Windows resizing and a complete keyboard-only walkthrough were not independently verified.

The first broad run exposed stale schema and date fixtures. The test-only change `4921af8` checks the notifications table, four migration versions and a relative expiration date. Sales and purchase isolation tests now keep two live sessions separate so changing identity does not invalidate the original session during the test. The MinGW linker emitted a manifest warning and Vite reported a large bundle. Both builds completed.

## Debug artifact

- Local path `apps/desktop/src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`
- Built 2026-12-23 at 19:28:03 local time
- Size 363,273,278 bytes
- SHA-256 `E32700CC20974371C9A3F5478298520CB4D722F4E08FC13DE2EAC7B607F90842`

The APK is excluded from Git. Phase 7.8 covers Reports & Analytics, including reconciliation of expense totals against the ledger.
