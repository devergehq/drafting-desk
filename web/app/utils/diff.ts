// A word-level diff, so a change of a few words reads as those words and not a struck-out
// paragraph. Pure, for the unit tests.

export type DiffPart = { op: 'same' | 'del' | 'add', text: string }

/** Words, punctuation and the spaces between them, kept, so joining gives the text back.
 *  Punctuation stands alone so "state," still matches "state". */
function tokens(s: string): string[] {
  return s.match(/\s+|[\p{L}\p{N}_'’-]+|[^\s\p{L}\p{N}_'’-]/gu) ?? []
}

const isSpace = (t: string) => /^\s+$/.test(t)

/** Longest common subsequence over tokens; runs of one kind merged. */
export function wordDiff(before: string, after: string): DiffPart[] {
  const a = tokens(before)
  const b = tokens(after)
  const n = a.length
  const m = b.length
  // lcs[i][j]: common length of a[i..] and b[j..].
  const lcs: number[][] = Array.from({ length: n + 1 }, () => new Array<number>(m + 1).fill(0))
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      lcs[i]![j] = a[i] === b[j] ? lcs[i + 1]![j + 1]! + 1 : Math.max(lcs[i + 1]![j]!, lcs[i]![j + 1]!)
    }
  }
  const out: DiffPart[] = []
  const push = (op: DiffPart['op'], text: string) => {
    const last = out[out.length - 1]
    if (last && last.op === op) last.text += text
    else out.push({ op, text })
  }
  let i = 0
  let j = 0
  while (i < n && j < m) {
    if (a[i] === b[j]) { push('same', a[i]!); i++; j++ }
    else if (lcs[i + 1]![j]! >= lcs[i]![j + 1]!) push('del', a[i++]!)
    else push('add', b[j++]!)
  }
  while (i < n) push('del', a[i++]!)
  while (j < m) push('add', b[j++]!)
  // Changes separated only by spaces read as one change: everything removed, then
  // everything added. The spaces belong to both sides.
  const merged: DiffPart[] = []
  let k = 0
  while (k < out.length) {
    const p = out[k]!
    if (p.op === 'same') { merged.push(p); k++; continue }
    let del = ''
    let add = ''
    while (k < out.length) {
      const q = out[k]!
      if (q.op === 'del') del += q.text
      else if (q.op === 'add') add += q.text
      else if (isSpace(q.text) && out[k + 1] && out[k + 1]!.op !== 'same') { del += q.text; add += q.text }
      else break
      k++
    }
    if (del) merged.push({ op: 'del', text: del })
    if (add) merged.push({ op: 'add', text: add })
  }
  return merged
}
