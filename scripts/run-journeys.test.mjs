import assert from 'node:assert/strict';
import test from 'node:test';
import { classify, compare, scenarios } from './run-journeys.mjs';

test('zero testes, ignorados e erro de compilação não aprovam cenário', () => {
  for (const stdout of ['running 0 tests', 'test gate ... ignored', 'test other ... ok']) {
    assert.equal(classify({ status: 0, stdout }, 'gate'), 'infrastructure_error');
  }
  assert.equal(classify({ status: 101, stderr: 'compilation failed' }, 'gate'), 'infrastructure_error');
  assert.equal(classify({ status: 101, stdout: 'test gate ... FAILED', stderr: 'kind: PermissionDenied, message: "Operation not permitted"' }, 'gate'), 'infrastructure_error');
  assert.equal(classify({ status: 0, stdout: 'test gate ... ok', signal: 'SIGTERM' }, 'gate'), 'infrastructure_error');
  assert.equal(classify({ status: 101, stdout: 'test gate ... FAILED' }, 'gate'), 'failed');
  assert.equal(classify({ status: 0, stdout: 'test gate ... ok' }, 'gate'), 'passed');
});

test('comparação distingue regressão de cenário novo ou alterado', () => {
  const item = { id: 'gate', target: 'lib', test: 'gate', status: 'passed', testDurationMs: 10 };
  const baseline = { schemaVersion: 1, results: [item] };
  const result = compare({ results: [{ ...item, status: 'failed', testDurationMs: 20 }] }, baseline);
  assert.equal(result[0].regression, true);
  assert.equal(result[0].testDurationDeltaMs, 10);
  assert.equal(compare({ results: [{ ...item, test: 'changed' }] }, baseline)[0].previous, null);
  assert.equal(new Set(scenarios.map(item => item.id)).size, scenarios.length);
});
