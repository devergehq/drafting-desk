import { describe, expect, it } from 'vitest'

import { heardDraft, KEEP_MS, readDrafts, writeDraft } from '../app/utils/drafts'

function memory(): Storage {
  const m = new Map<string, string>()
  return {
    getItem: k => m.get(k) ?? null, setItem: (k, v) => void m.set(k, v), removeItem: k => void m.delete(k),
    key: i => [...m.keys()][i] ?? null, clear: () => m.clear(), get length() { return m.size },
  }
}

describe('words that were not sent', () => {
  it('are there for the next page, each under its own key', () => {
    const store = memory()
    writeDraft(store, 'a', 'One', 1000)
    writeDraft(store, 'b', 'Two\nlines', 1000)
    expect(readDrafts(store, 2000)).toEqual({ a: 'One', b: 'Two\nlines' })
    writeDraft(store, 'a', '', 2000)
    expect(readDrafts(store, 2000)).toEqual({ b: 'Two\nlines' })
  })
  it('leaves alone what is not a draft, and drops one that is broken or very old', () => {
    const store = memory()
    store.setItem('dd:seen:x', '5')
    store.setItem('dd:draft:broken', '{')
    writeDraft(store, 'old', 'Old', 0)
    writeDraft(store, 'new', 'New', KEEP_MS)
    expect(readDrafts(store, KEEP_MS + 1)).toEqual({ new: 'New' })
    expect(store.getItem('dd:seen:x')).toBe('5')
    expect(store.length).toBe(2)
  })
  it('come from another tab too, and go when that tab has sent them', () => {
    expect(heardDraft('dd:draft:a', '{"text":"Hi","at":1}')).toEqual({ key: 'a', text: 'Hi' })
    expect(heardDraft('dd:draft:a', null)).toEqual({ key: 'a', text: '' })
    expect(heardDraft('dd:seen:x', '5')).toBeNull()
    expect(heardDraft(null, null)).toBeNull()
  })
  it('do no harm where the browser keeps nothing', () => {
    expect(readDrafts(null, 0)).toEqual({})
    expect(() => writeDraft(null, 'a', 'One', 0)).not.toThrow()
  })
})
