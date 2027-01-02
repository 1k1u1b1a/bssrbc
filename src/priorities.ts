export type Priorities = Record<string, number>;

export function priorityOrder(scores: Priorities) {
  return Object.keys(scores).sort((a, b) => scores[b] - scores[a]);
}

export function uniquePriorities(scores: Priorities): Priorities {
  const ids = priorityOrder(scores);
  let ceiling = 100;
  const result: Priorities = {};
  ids.forEach((id, i) => {
    result[id] = Math.max(ids.length - i - 1, Math.min(ceiling, scores[id]));
    ceiling = result[id] - 1;
  });
  return result;
}

function insert(scores: Priorities, others: string[], id: string, index: number, value: number) {
  const next = { ...scores, [id]: value };
  for (let i = index - 1; i >= 0; i--) {
    next[others[i]] = Math.max(scores[others[i]], value + index - i);
  }
  for (let i = index; i < others.length; i++) {
    next[others[i]] = Math.min(scores[others[i]], value - 1 - (i - index));
  }
  return next;
}

export function setPriority(scores: Priorities, id: string, value: number) {
  const others = priorityOrder(scores).filter((key) => key !== id);
  const above = others.filter((key) => scores[key] > value).length;
  const index = Math.max(others.length - value, Math.min(above, 100 - value));
  return insert(scores, others, id, index, value);
}

export function movePriority(scores: Priorities, id: string, target: string, after: boolean) {
  const order = priorityOrder(scores);
  const others = order.filter((key) => key !== id);
  const index = others.indexOf(target) + Number(after);
  if (id === target || order.indexOf(id) === index) return scores;
  const wanted = index === 0 ? scores[others[0]] + 1 : scores[others[index - 1]] - 1;
  const value = Math.max(others.length - index, Math.min(wanted, 100 - index));
  return insert(scores, others, id, index, value);
}
