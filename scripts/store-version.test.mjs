import test from 'node:test';
import assert from 'node:assert/strict';
import { storeVersion } from './store-version.mjs';

test('orders beta, stable and subsequent patch releases', () => {
  assert.equal(storeVersion('0.2.0-beta.6'), '1.2.6.0');
  assert.equal(storeVersion('0.2.0-beta.7'), '1.2.7.0');
  assert.equal(storeVersion('0.2.0'), '1.2.999.0');
  assert.equal(storeVersion('0.2.1-beta.1'), '1.2.1001.0');
  assert.equal(storeVersion('1.0.0'), '2.0.999.0');
});

test('rejects unsupported or overflowing versions', () => {
  for (const version of ['0.2.0-alpha.1', '0.2.0-beta.999', '0.2.0-beta.0', '0.2.66', '65535.0.0', 'invalid']) {
    assert.throws(() => storeVersion(version));
  }
});
