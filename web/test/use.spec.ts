import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { REPORT_EVERY, signInFrom, UseReporter } from '../app/utils/use'

describe('reporting use', () => {
  let sent: boolean[]
  let r: UseReporter
  beforeEach(() => {
    vi.useFakeTimers()
    sent = []
    r = new UseReporter(u => sent.push(u))
  })
  afterEach(() => vi.useRealTimers())

  it('says nothing by itself, however long the page is open', () => {
    vi.advanceTimersByTime(REPORT_EVERY * 100)
    expect(sent).toEqual([])
  })

  it('reports typing and clicking at most once a minute', () => {
    for (let s = 0; s < 150; s++) {
      r.used(false)
      vi.advanceTimersByTime(1000)
    }
    expect(sent).toEqual([false, false, false])
  })

  it('reports text begun inside the minute when the minute is over, once', () => {
    r.used(false)
    vi.advanceTimersByTime(10_000)
    r.used(true)
    r.used(true)
    expect(sent).toEqual([false])
    vi.advanceTimersByTime(REPORT_EVERY)
    expect(sent).toEqual([false, true])
    vi.advanceTimersByTime(REPORT_EVERY * 10)
    expect(sent).toEqual([false, true])
  })

  it('reports at once when the text is sent or cleared, and drops the late report', () => {
    r.used(true)
    vi.advanceTimersByTime(5000)
    r.cleared()
    expect(sent).toEqual([true, false])
    vi.advanceTimersByTime(5000)
    r.used(true)
    r.cleared()
    vi.advanceTimersByTime(REPORT_EVERY * 2)
    expect(sent).toEqual([true, false, false])
  })
})

it('says where the sign-in comes from', () => {
  expect(signInFrom(true)).toContain('Millryte')
  expect(signInFrom(false)).toContain('`drafting-desk serve`')
})
