import { describe, expect, it } from 'vitest'

import { OnScreen, Shown, changedText, sinceText } from '../app/utils/shown'

const item = (hash: string, id = 'a') => ({ id, label: id.toUpperCase(), hash })
const names = (items: { label: string }[]) => items.map(i => i.label)

describe('what the reader was shown', () => {
  it('counts as changed once its words change in front of them, until they were told', () => {
    const s = new Shown()
    const button = {}
    s.show(button, [item('1')])
    expect(s.changed([item('1')])).toEqual([])
    s.show(button, [item('2')])
    expect(names(s.changed([item('2')]))).toEqual(['A'])
    s.told([item('2')])
    expect(s.changed([item('2')])).toEqual([])
    s.show(button, [item('3')])
    expect(names(s.changed([item('3')]))).toEqual(['A'])
  })
  it('counts as changed too when they were at another item, and after they moved on and came back', () => {
    const s = new Shown()
    const button = {}
    s.show(button, [item('1')])
    s.show(button, [item('1', 'b')])
    s.show(button, [item('2')])
    s.show(button, [item('1', 'b')])
    s.show(button, [item('2')])
    expect(s.text(s.changed([item('2')]), 'confirm')).toBe('A was changed since you last looked at it. Read it again, then confirm.')
    s.told([item('2')])
    expect(s.changed([item('2')])).toEqual([])
    s.show(button, [item('3')])
    s.show(button, [item('1', 'b')])
    s.show(button, [item('3')])
    expect(s.text(s.changed([item('3')]), 'confirm')).toBe('A was changed while you were looking at it. Read it again, then confirm.')
  })
  it('knows a change that came while they were elsewhere once all of it was on the screen', () => {
    const s = new Shown()
    const button = {}
    s.know([{ ...item('1'), rests: ['r'] }, item('1', 'r')])
    s.show(button, [item('1')])
    s.show(button, [item('1', 'b')])
    s.know([{ ...item('2'), rests: ['r'] }, item('2', 'r')])
    s.show(button, [item('2')])
    expect(names(s.changed([item('2')]))).toEqual(['A', 'R'])
    // The panel did not name the requirement that changed as well: that one is still to be told.
    s.sawChange(item('2'), [])
    expect(names(s.changed([item('2')]))).toEqual(['R'])
    s.sawChange(item('2'), ['r'])
    expect(s.changed([item('2')])).toEqual([])
  })
  it('still asks for a press after a change in front of them, or one that is not on the page yet', () => {
    const s = new Shown()
    const button = {}
    s.show(button, [item('1')])
    s.show(button, [item('2')])
    s.sawChange(item('2'), [])
    expect(names(s.changed([item('2')]))).toEqual(['A'])
    const t = new Shown()
    t.show(button, [item('1')])
    t.show(button, [item('1', 'b')])
    t.show(button, [item('2')])
    t.know([item('3')])
    t.sawChange(item('2'), [])
    expect(names(t.changed([item('2')]))).toEqual(['A'])
  })
  it('counts for a list that stays as it was opened, as soon as the desk says otherwise', () => {
    const s = new Shown()
    const [dialog, behind] = [{}, {}]
    s.know([item('1'), item('1', 'b')])
    s.show(behind, [item('1')])
    s.show(dialog, [item('1'), item('1', 'b')])
    s.know([item('2'), item('2', 'b')])
    s.show(behind, [item('2')])
    expect(names(s.changed([item('1'), item('1', 'b')]))).toEqual(['A', 'B'])
    // One that is not among those pressed for does not count.
    expect(names(s.changed([item('1', 'b')]))).toEqual(['B'])
    s.told([item('1'), item('1', 'b')])
    s.show(dialog, [item('2'), item('2', 'b')])
    expect(s.changed([item('2'), item('2', 'b')])).toEqual([])
  })
  it('stays known when the controls that showed it go', () => {
    const s = new Shown()
    const [one, two] = [{}, {}]
    s.show(one, [item('1')])
    s.show(two, [item('1')])
    s.show(one, [item('2')])
    s.hide(two)
    expect(names(s.changed([item('2')]))).toEqual(['A'])
    s.hide(one)
    expect(names(s.changed([item('2')]))).toEqual(['A'])
    s.forget('a')
    expect(s.changed([item('2')])).toEqual([])
  })
  it('counts for what an item rests on, and for one that had no button when it was shown', () => {
    const s = new Shown()
    const page = {}
    const know = (d: string, r: string) => s.know([{ ...item(d, 'd'), rests: ['r'] }, item(r, 'r')])
    know('1', '1')
    s.show(page, [item('1', 'd')])
    know('1', '2')
    s.show(page, [item('1', 'd')])
    expect(names(s.changed([item('1', 'd')]))).toEqual(['R'])
    // A button that signs both names it once.
    expect(names(s.changed([item('2', 'r'), item('1', 'd')]))).toEqual(['R'])
    s.told(s.changed([item('1', 'd')]))
    expect(s.changed([item('1', 'd')])).toEqual([])
  })
  it('counts the notes beside a decision only while it waits: they go with the yes', () => {
    const s = new Shown()
    const page = {}
    const know = (hash: string, waits: boolean) => { s.know([{ ...item(hash), waits }]); s.show(page, [item(hash)]) }
    know('1+n', true)
    know('1', false)
    // Also for a list that stays as it was opened.
    for (const h of ['1', '1+n']) expect(s.changed([item(h)])).toEqual([])
    know('2', false)
    expect(names(s.changed([item('2')]))).toEqual(['A'])
    s.told([item('2')])
    // While it waits, a note that came, went or says something else is a change.
    for (const h of ['2+n', '2+m', '2']) {
      know(h, true)
      expect(names(s.changed([item(h)]))).toEqual(['A'])
      s.told([item(h)])
    }
  })
  it('is told once, also when the press was for the old words and the desk refused it', () => {
    const s = new Shown()
    const page = {}
    s.show(page, [item('1')])
    s.show(page, [item('2')])
    s.told(s.changed([item('1')]))
    s.show(page, [item('2')])
    expect(s.changed([item('2')])).toEqual([])
  })
  it('says how many', () => {
    expect(changedText([item('1')], 'confirm')).toBe('A was changed while you were looking at it. Read it again, then confirm.')
    expect(changedText([item('1'), item('1', 'b')], 'answer')).toBe('2 of these were changed while you were looking at them. Read them again, then answer.')
    expect(sinceText([item('1'), item('1', 'b')], 'confirm')).toBe('2 of these were changed since you last looked at them. Read them again, then confirm.')
  })
})

describe('something that has its own way to say that it changed', () => {
  it('says it so', () => {
    const edit = { id: 'a', label: 'The question about R-1', hash: '1', changed: 'The agent changed this edit' }
    expect(changedText([edit], 'answer')).toBe('The agent changed this edit while you were looking at it. Read it again, then answer.')
    expect(sinceText([edit], 'answer')).toBe('The agent changed this edit since you last looked at it. Read it again, then answer.')
  })
})

describe('what was on the screen', () => {
  /** Looks every 100 ms, from `at` on, with the same pixels on the screen. */
  const looks = (s: OnScreen, key: string, height: number, from: number, to: number, at: number, ms: number) => {
    let all = false
    for (let t = at; t <= at + ms; t += 100) all = s.look(key, height, from, to, t)
    return all
  }
  it('counts after half a second, and not before', () => {
    const s = new OnScreen()
    expect(looks(s, 'a', 100, 0, 600, 0, 400)).toBe(false)
    expect(s.has('a')).toBe(false)
    expect(s.look('a', 100, 0, 600, 500)).toBe(true)
    expect(s.has('a')).toBe(true)
  })
  it('does not count while a line of it is cut off, nor when it only flew past', () => {
    const s = new OnScreen()
    expect(looks(s, 'a', 100, 0, 90, 0, 2000)).toBe(false)
    expect(looks(s, 'b', 100, 10, 600, 0, 2000)).toBe(false)
    // More than half a second altogether, but never in one go.
    for (let t = 0; t < 2000; t += 200) {
      s.look('c', 100, 0, 600, t)
      s.look('c', 100, 700, 1300, t + 100)
    }
    expect(s.has('c')).toBe(false)
  })
  it('does not count a break: a hidden tab, or a page that stood still', () => {
    const s = new OnScreen()
    looks(s, 'a', 100, 0, 600, 0, 200)
    expect(s.look('a', 100, 0, 600, 3_600_000)).toBe(false)
    expect(looks(s, 'a', 100, 0, 600, 3_600_100, 300)).toBe(false)
    expect(s.look('a', 100, 0, 600, 3_600_500)).toBe(true)
    // What was shown long enough before the break stays shown.
    looks(s, 'b', 1000, 0, 600, 0, 500)
    expect(looks(s, 'b', 1000, 500, 1000, 9000, 500)).toBe(true)
  })
  it('takes a row taller than the screen in parts, and misses none in the middle', () => {
    const s = new OnScreen()
    expect(looks(s, 'a', 2000, 0, 600, 0, 600)).toBe(false)
    expect(looks(s, 'a', 2000, 1400, 2000, 1000, 600)).toBe(false)
    expect(looks(s, 'a', 2000, 580, 1180, 2000, 600)).toBe(false)
    expect(looks(s, 'a', 2000, 1000, 1600, 3000, 600)).toBe(true)
  })
  it('starts again when the row is laid out anew, and knows nothing of other words', () => {
    const s = new OnScreen()
    looks(s, 'a', 2000, 0, 1500, 0, 600)
    expect(looks(s, 'a', 2400, 1400, 2400, 1000, 600)).toBe(false)
    looks(s, 'b', 100, 0, 600, 0, 600)
    expect(s.has('b, changed')).toBe(false)
    expect(s.look('empty', 0, 0, 600, 0)).toBe(false)
  })
})
