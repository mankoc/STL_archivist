// Counted nouns: "1 model", "3 models", "1,204 archive pairs".

/** `n` and the noun, plural unless `n` is 1 (`many` for irregular plurals). */
export function count(n: number, one: string, many = `${one}s`): string {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}
