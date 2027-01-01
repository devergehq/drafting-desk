import { describe, expect, it } from 'vitest'

import type { Said, WhatChanged } from '../app/utils/types'
import { drawings, reasons, shorten, sinceLine, sinceShort, spots, theirWords } from '../app/utils/whatChanged'

const what = (over: Partial<WhatChanged> = {}): WhatChanged => ({
  since: { kind: 'never' }, from: 'S-4', was: null, steps: [], causes: [], refs: [], whole: true, reply: null, ...over,
})
const sheet = (body: string, mermaid = ''): Said => ({ kind: 'sheet', title: 'T', body, mermaid })
const text = (parts: { op: string, text: string }[], but: string) => parts.filter(p => p.op !== but).map(p => p.text).join('')

describe('what an item is compared with', () => {
  const back = { kind: 'wrote' as const, at: '2026-12-31T23:18:40Z', words: 'Sent back from review: S-4. Rewrite it and record the change; it comes back to me to confirm.\n\nWhy this call?' }
  it('says what they did last, and gives their own words back', () => {
    expect(sinceLine('S-4', what({ since: back }))).toMatch(/^Changed since you sent it back on \d/)
    expect(sinceShort('S-4', what({ since: back }))).toBe('changed since you sent it back')
    expect(theirWords(what({ since: back }))).toBe('Why this call?')
    expect(sinceShort('S-4', what({ since: { ...back, words: 'Hm.' } }))).toBe('changed since you wrote about it')
    expect(theirWords(what({ since: { ...back, words: 'Hm.' } }))).toBe('Hm.')
  })
  it('names the item it took the place of, and those between', () => {
    const steps = [{ at: '', replaced: 'D-12', reason: 'No GST.' }, { at: '', replaced: 'D-14', reason: 'No GST.' }]
    expect(sinceLine('D-16', what({ from: 'D-12', steps: steps.slice(0, 1) }))).toBe('Takes the place of D-12, which you had not confirmed')
    expect(sinceLine('D-16', what({ from: 'D-12', steps }))).toBe('Takes the place of D-12, by way of D-14, which you had not confirmed')
    expect(reasons(what({ steps }))).toEqual(['No GST.'])
  })
  it('has no reason to show when none was recorded', () => {
    expect(reasons(what({ steps: [{ at: '', replaced: null, reason: '' }] }))).toEqual([])
  })
})

describe('the two texts', () => {
  it('marks a few changed words in one text, and cuts what is far from them', () => {
    const long = 'word '.repeat(200)
    const [s, ...more] = spots(sheet(`${long}six ${long}`), sheet(`${long}five ${long}`))
    expect(more).toEqual([])
    expect(s!.how).toBe('inline')
    expect(s!.parts.filter(p => p.op !== 'same')).toEqual([{ op: 'del', text: 'six' }, { op: 'add', text: 'five' }])
    expect(s!.parts.map(p => p.text).join('').length).toBeLessThan(220)
  })
  it('puts them beside each other, whole, when most of it is new', () => {
    const [was, now] = ['Portal owns the agreement and makes it.', 'When somebody signs, we keep the exact file.']
    const [s] = spots(sheet(was), sheet(now))
    expect(s!.how).toBe('beside')
    expect([text(s!.parts, 'add'), text(s!.parts, 'del')]).toEqual([was, now])
  })
  it('loses nothing of a long text that changed in the middle', () => {
    const lines = (x: string) => ['a', 'b', x, 'c', ''].join('\n')
    const [s] = spots(sheet(lines('one')), sheet(lines('two')))
    expect([text(s!.parts, 'add'), text(s!.parts, 'del')]).toEqual([lines('one'), lines('two')])
  })
  it('does not stop the page on two very long texts', () => {
    const start = performance.now()
    const [s] = spots(sheet(Array.from({ length: 9000 }, (_, i) => `a${i}`).join(' ')), sheet(Array.from({ length: 9000 }, (_, i) => `b${i}`).join(' ')))
    expect(s!.parts.map(p => p.op)).toEqual(['del', 'add'])
    expect(performance.now() - start).toBeLessThan(1000)
  })
  it('keeps every changed word when it cuts', () => {
    expect(shorten([{ op: 'del', text: 'x'.repeat(900) }, { op: 'same', text: 'short' }])).toEqual([{ op: 'del', text: 'x'.repeat(900) }, { op: 'same', text: 'short' }])
  })
  it('shows both drawings only when they differ', () => {
    expect(drawings(sheet('', 'a'), sheet('', 'b'))).toEqual({ was: 'a', now: 'b' })
    expect(drawings(sheet('x', 'a'), sheet('y', 'a'))).toBeNull()
  })
})
