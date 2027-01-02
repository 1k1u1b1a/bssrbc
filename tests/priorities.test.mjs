import assert from 'node:assert/strict';
import test from 'node:test';
import { movePriority, priorityOrder, setPriority, uniquePriorities } from '../src/priorities.ts';
import quests from '../src/questPriorities.json' with { type: 'json' };

function check(scores) {
  const values = Object.values(scores);
  assert.equal(new Set(values).size, values.length);
  assert.ok(values.every((v) => Number.isInteger(v) && v >= 0 && v <= 100));
}

test('quest defaults are unique for both orderings', () => {
  for (const profile of ['red', 'blue']) {
    check(Object.fromEntries(quests.map((q) => [q.id, q[profile]])));
  }
});

test('dropping below a tile takes one less and shifts collisions, including hidden rows', () => {
  const scores = { a: 90, b: 80, hidden: 79, c: 78, d: 10 };
  assert.deepEqual(movePriority(scores, 'd', 'b', true), {
    a: 90, b: 80, d: 79, hidden: 78, c: 77,
  });
  assert.deepEqual(movePriority(scores, 'a', 'c', true), {
    b: 80, hidden: 79, c: 78, a: 77, d: 10,
  });
  assert.equal(movePriority(scores, 'b', 'a', true), scores);
});

test('moving past the top and bottom preserves order within the score limits', () => {
  const scores = { a: 100, b: 99, c: 1, d: 0 };
  assert.deepEqual(movePriority(scores, 'c', 'a', false), { c: 100, a: 99, b: 98, d: 0 });
  assert.deepEqual(movePriority(scores, 'b', 'd', true), { a: 100, c: 2, d: 1, b: 0 });
});

test('legacy ties and manual edits preserve distinct scores and the other rows’ order', () => {
  const scores = uniquePriorities({ a: 100, b: 100, c: 0, d: 0 });
  assert.deepEqual(scores, { a: 100, b: 99, c: 1, d: 0 });
  for (const id of Object.keys(scores)) {
    for (let value = 0; value <= 100; value++) {
      const edited = setPriority(scores, id, value);
      check(edited);
      assert.equal(edited[id], value);
      assert.deepEqual(priorityOrder(edited).filter((key) => key !== id),
        priorityOrder(scores).filter((key) => key !== id));
    }
  }
});
