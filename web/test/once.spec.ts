import { afterEach, describe, expect, it, vi } from 'vitest'

import { call } from '../app/utils/call'
import { Presses, confirmedText, saved } from '../app/utils/once'

/** A browser's storage, as far as the page uses it. */
function memory(): Storage {
  const m = new Map<string, string>()
  return {
    getItem: k => m.get(k) ?? null, setItem: (k, v) => void m.set(k, v), removeItem: k => void m.delete(k),
    key: i => [...m.keys()][i] ?? null, clear: () => m.clear(), get length() { return m.size },
  }
}

describe('the number of a press', () => {
  it('lasts over a reload, as the typed words do, and for a week', () => {
    vi.useFakeTimers()
    const store = memory()
    const first = new Presses(store).number('/messages', 'yes', true)
    expect(new Presses(store).number('/messages', 'yes', true)).toBe(first)
    vi.advanceTimersByTime(8 * 24 * 60 * 60 * 1000)
    const later = new Presses(store).number('/messages', 'yes', true)
    expect(later).not.toBe(first)
    new Presses(store).done(later)
    expect(new Presses(store).number('/messages', 'yes', true)).not.toBe(later)
    vi.useRealTimers()
  })
  it('works in a browser that keeps nothing', () => {
    const no = () => { throw new Error('not allowed') }
    const p = new Presses({ getItem: no, setItem: no })
    expect(p.number('/messages', 'yes', true)).toBe(p.number('/messages', 'yes', true))
  })
  it('stays for the same words in the same place until the desk has answered', () => {
    const p = new Presses()
    const first = p.number('/messages', 'yes', true)
    expect(first).toMatch(/^[0-9a-f]{32}$/)
    expect(p.number('/messages', 'yes', true)).toBe(first)
    p.done(first)
    expect(p.number('/messages', 'yes', true)).not.toBe(first)
  })
  it('is kept past other messages, so the one nobody knows about is still not doubled', () => {
    const p = new Presses()
    const yes = p.number('/messages', 'yes', true)
    p.done(p.number('/messages', 'ok', true))
    expect(p.number('/messages', 'yes', true)).toBe(yes)
    expect(p.number('/other', 'yes', true)).not.toBe(yes)
  })
  it('is new when another answer came between: A, then B, then A again is a new A', () => {
    const p = new Presses()
    const a = p.number('/choose', 'A', false)
    const b = p.number('/choose', 'B', false)
    expect(p.number('/choose', 'A', false)).not.toBe(a)
    p.done(b)
    expect(p.number('/choose', 'A', false)).not.toBe(b)
  })
})

it('says when the desk had it already', () => {
  expect(saved({}, 'Sent.')).toBe('Sent.')
  expect(saved({ again: true }, 'Sent.')).toContain('recorded once')
})

it('says how many were confirmed before this press, and never "0 items"', () => {
  const three = ['R-1', 'R-2', 'R-3']
  expect(confirmedText(['R-1'], 1)).toBe('Confirmed R-1.')
  expect(confirmedText(['R-1'], 0)).toBe('Confirmed R-1.')
  expect(confirmedText(three, 3)).toBe('Confirmed 3 items.')
  expect(confirmedText(three, 2)).toBe('All 3 are confirmed. 1 of them already was before this press.')
  expect(confirmedText(three, 1)).toBe('All 3 are confirmed. 2 of them already were before this press.')
  expect(confirmedText(three, 0)).toBe('All 3 are confirmed. They already were before this press.')
})

describe('a request that is never answered', () => {
  afterEach(() => vi.unstubAllGlobals())
  const never = (signal: AbortSignal) => new Promise<never>((_, no) => signal.addEventListener('abort', () => no(signal.reason)))
  it('ends at its limit, in words', async () => {
    vi.stubGlobal('fetch', (_: string, init: RequestInit) => never(init.signal!))
    await expect(call('/api/x', {}, 30)).rejects.toMatchObject({ kind: 'unreachable', message: 'The desk did not answer within 0.03 seconds' })
  })
  it('ends too when only the start of the answer came', async () => {
    vi.stubGlobal('fetch', async (_: string, init: RequestInit) => ({ ok: true, status: 200, text: () => never(init.signal!) }))
    await expect(call('/api/x', {}, 30)).rejects.toMatchObject({ kind: 'unreachable' })
  })
})
