import { test } from 'node:test';
import assert from 'node:assert/strict';
import { pairPreview, sourcePreview } from './joinLensSelectionPreview.ts';

test('unmatched RIGHT displays its actual source values', () => {
  const data = sourcePreview('right',
    [{ name: 'erp_id', type: 'VARCHAR' }, { name: 'name', type: 'VARCHAR' }],
    ['E-NH3', 'Ammonia anh.'], ['erp_id']);
  assert.equal(data.kind, 'source');
  assert.deepEqual(data.columns.map(c => c.name), ['RIGHT.erp_id', 'RIGHT.name']);
  assert.deepEqual(data.rows, [['E-NH3', 'Ammonia anh.']]);
  assert.deepEqual(data.highlightKeys, ['RIGHT.erp_id']);
});

test('selected LEFT and RIGHT show exactly one hypothetical pair despite no actual JOIN row', () => {
  const left = [{ name: 'crm_id', type: 'VARCHAR' }, { name: 'name', type: 'VARCHAR' }];
  const right = [{ name: 'erp_id', type: 'VARCHAR' }, { name: 'name', type: 'VARCHAR' }];
  const data = pairPreview(left, ['C-300', 'Ammonia anhydrous'], ['crm_id'],
    right, ['E-NH3', 'Ammonia anh.'], ['erp_id']);
  assert.deepEqual(data.columns.map(c => c.name),
    ['LEFT.crm_id', 'LEFT.name', 'RIGHT.erp_id', 'RIGHT.name']);
  assert.deepEqual(data.rows, [['C-300', 'Ammonia anhydrous', 'E-NH3', 'Ammonia anh.']]);
  assert.deepEqual(data.origins, ['left', 'left', 'right', 'right']);
  assert.deepEqual(data.highlightKeys, ['LEFT.crm_id', 'RIGHT.erp_id']);
});

test('nulls and typed values are preserved, no fabricated equality', () => {
  const left = [{ name: 'region', type: 'VARCHAR' }, { name: 'code', type: 'INTEGER' }];
  const right = [{ name: 'region', type: 'VARCHAR' }, { name: 'code', type: 'VARCHAR' }];
  const data = pairPreview(left, [null, 0], ['region', 'code'], right, ['US', '0'], ['region', 'code']);
  assert.deepEqual(data.rows, [[null, 0, 'US', '0']]);
  assert.equal(data.columns[1].type, 'INTEGER');
  assert.equal(data.columns[3].type, 'VARCHAR');
});
