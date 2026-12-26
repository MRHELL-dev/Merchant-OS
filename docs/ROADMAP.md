# Merchant OS — Development Roadmap

## Platform Priorities

1. **Android APK** (Primary target)
2. **Windows Desktop** (Maintained without regression)
3. **iOS** (Planned after Android and Windows stabilization)

---

## Phase Status

| Phase | Feature / Milestone | Status |
|---|---|---|
| 7.1 | Android Compatibility Assessment | **Complete** |
| 7.2A | Android Development Environment Setup | **Complete** |
| 7.2B–7.2E | Android Scaffold, Edge-to-Edge UI, Session Fixes, Responsive Catalog | **Complete** |
| 7.5A | Product Management (Creation & Editing) | **Complete** |
| 7.5B | Inventory Management & Stock Adjustments | **Complete** |
| 7.5C | Sales & Checkout (POS) | **Complete** |
| 7.5D | Purchase Management & Supplier Payments | **Complete** |
| 7.5E | Customer Credits (Khata) | **Complete** |
| 7.6 (+ Follow-up) | Returns Management & Original Sale/Purchase Linking | **Complete** |
| 7.7 | [Expenses Management](reviews/PHASE-7.7-EXPENSES-VERIFICATION.md) | **Complete** |
| 7.8 | [Reports & Analytics](reviews/PHASE-7.8.4-INTERACTIVE-ACCEPTANCE-QA.md) | **Verified (Emulator + Windows)** |
| 7.9 | [Backup & Restore](reviews/PHASE-7.9.2-RECOVERY-DURABILITY-VERIFICATION.md) | **Verified (Emulator + Windows + SAF + Durability)** |

---

## Upcoming Milestones (After Phase 7.9)

- Physical Android device verification via ADB (Phases 7.5–7.7 were verified on emulators).
- Hardware integrations: Android camera barcode scanning and receipt printing.
- Android release signing configuration (Play Store / distribution keystore).
- iOS target initialization and verification.
