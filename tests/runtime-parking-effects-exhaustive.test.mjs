import test from 'node:test';
import assert from 'node:assert/strict';
import {inferParking, parkingPolicy} from '../src/runtime-parking-effects.mjs';

// Same finite domain as the Cranelift three-callable qualification.
// Reachability is independent of the production reverse-edge worklist.
test('exhaustive three-callable parking effect closure and policy', () => {
  let checked = 0, oneHopCounterexamples = 0;
  for (let graph = 0; graph < 512; graph++) {
    const calls = Array.from({length: 3}, (_, i) =>
      [0, 1, 2].filter(j => graph & (1 << (3 * i + j))));
    const reach = calls.map((edges, i) => [0, 1, 2].map(j => i === j || edges.includes(j)));
    for (let k = 0; k < 3; k++) {
      for (let i = 0; i < 3; i++) {
        for (let j = 0; j < 3; j++) reach[i][j] ||= reach[i][k] && reach[k][j];
      }
    }
    for (let labels = 0; labels < 512; labels++) {
      const local = [labels & 7, (labels >> 3) & 7, (labels >> 6) & 7];
      const actual = inferParking(calls.map((edges, i) => ({direct: local[i], calls: edges})));
      for (let i = 0; i < 3; i++) {
        const expected = local.reduce((bits, value, j) => reach[i][j] ? bits | value : bits, 0);
        const oneHop = calls[i].reduce((bits, j) => bits | local[j], local[i]);
        assert.equal(actual[i], expected, `graph=${graph} labels=${labels} root=${i}`);
        assert.deepEqual(parkingPolicy(actual[i]), {
          requiresResumableFrame: expected !== 0,
          requiresSuspendAnnotation: !!(expected & 1),
          safeWithExclusiveLoan: expected === 0
        });
        oneHopCounterexamples += Number(oneHop !== expected);
        checked++;
      }
    }
    for (let external = 0; external < 8; external++) {
      const actual = inferParking(calls.map((edges, i) => ({direct: 0,
        calls: external & (1 << i) ? [...edges, null] : edges})));
      for (let i = 0; i < 3; i++) {
        const expected = reach[i].some((value, j) => value && (external & (1 << j))) ? 4 : 0;
        assert.equal(actual[i], expected, `graph=${graph} external=${external} root=${i}`);
        checked++;
      }
    }
  }
  assert.equal(checked, 798720);
  assert.ok(oneHopCounterexamples > 0, 'oracle must reject one-hop inference');
  console.log(JSON.stringify({checked, oneHopCounterexamples}));
});
