import test from "node:test";
import assert from "node:assert/strict";
import { formatDatabaseStatusDisplay } from "../src/utils/header-status.ts";

test("formatDatabaseStatusDisplay maps SQLite connected state to Local Database — Ready", () => {
  const display = formatDatabaseStatusDisplay("SQLite — Connected");
  assert.equal(display.label, "Local Database — Ready");
  assert.equal(display.isReady, true);
  assert.match(display.tooltip, /local database/i);
  assert.match(display.tooltip, /offline/i);
});

test("formatDatabaseStatusDisplay preserves unavailable/disconnected warning state", () => {
  const disconnected = formatDatabaseStatusDisplay("SQLite — Disconnected");
  assert.equal(disconnected.label, "Local Database — Unavailable");
  assert.equal(disconnected.isReady, false);

  const error = formatDatabaseStatusDisplay("Database Error");
  assert.equal(error.label, "Local Database — Unavailable");
  assert.equal(error.isReady, false);
});

test("formatDatabaseStatusDisplay handles empty status gracefully", () => {
  const empty = formatDatabaseStatusDisplay("");
  assert.equal(empty.label, "Local Database — Checking");
  assert.equal(empty.isReady, false);
});
