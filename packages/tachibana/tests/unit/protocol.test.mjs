import assert from "node:assert/strict";
import test from "node:test";

import { TachibanaError, isSerializedError } from "../../dist/error.js";
import { prepareFollowerArgs } from "../../dist/coordinator.js";
import { IDEMPOTENT_READ_METHODS, MUTATION_CHANGE_REASON } from "../../dist/protocol.js";

test("TachibanaError round-trips ContractError with bigint request_id and InstallConflict", () => {
  const conflict = {
    dictionary_id: "dict-1",
    title: "JMdict",
    revision: "2026-01-01",
    archive_title: "JMdict",
    archive_revision: "2026-02-01",
  };
  const err = TachibanaError.fromUnknown({
    code: "AlreadyInstalled",
    message: "JMdict is already installed",
    request_id: 42n,
    conflict,
  });

  assert.equal(err.name, "TachibanaError");
  assert.equal(err.code, "AlreadyInstalled");
  assert.equal(err.requestId, 42n);
  assert.deepEqual(err.conflict, conflict);

  const payload = err.toPayload();
  assert.equal(isSerializedError(payload), true);
  assert.equal(payload.request_id, 42n);
  assert.deepEqual(payload.conflict, conflict);

  const restored = TachibanaError.fromUnknown(payload);
  assert.equal(restored.code, "AlreadyInstalled");
  assert.equal(restored.requestId, 42n);
  assert.deepEqual(restored.conflict, conflict);
});

test("prepareFollowerArgs wraps binary payloads as Blob and stringifies URLs", () => {
  const bytes = new Uint8Array([1, 2, 3, 4]);
  const [wrapped] = prepareFollowerArgs("install", [bytes, { replace: "id-1" }]);
  assert.ok(wrapped instanceof Blob);
  assert.equal(wrapped.size, 4);

  const [urlStr] = prepareFollowerArgs("installSudachi", [
    new URL("https://example.com/system.dic.gz"),
    { decompression: "auto" },
  ]);
  assert.equal(urlStr, "https://example.com/system.dic.gz");

  const readArgs = [{ text: "食べる", position: 0 }];
  assert.equal(prepareFollowerArgs("lookupReaderCards", readArgs), readArgs);
});

test("IDEMPOTENT_READ_METHODS and MUTATION_CHANGE_REASON are strictly disjoint", () => {
  for (const method of Object.keys(MUTATION_CHANGE_REASON)) {
    assert.equal(
      IDEMPOTENT_READ_METHODS.has(method),
      false,
      `mutating method ${method} must not be marked idempotent`,
    );
  }
});
