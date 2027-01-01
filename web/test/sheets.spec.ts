import { describe, expect, it } from 'vitest'

import { renderBlock, renderChat } from '../app/utils/markdown'
import { beginsOpen, inForceFirst, pageOf, sheetCount } from '../app/utils/sheets'
import type { Status } from '../app/utils/types'

const sheets = (...all: Status[]) => all.map((status, n) => ({ ref: `S-${n + 1}`, status }))

describe('the sheets of a page', () => {
  it('names the page a sheet lives on, in the words of the workbook', () => {
    expect(pageOf({ section: 'delivery' })).toEqual({ key: 'delivery', label: 'Delivery' })
    expect(pageOf({ section: null }).label).toBe('Decisions')
  })
  it('puts what was withdrawn or replaced last', () => {
    expect(inForceFirst(sheets('withdrawn', 'proposed', 'superseded', 'confirmed')).map(s => s.ref)).toEqual(['S-2', 'S-4', 'S-1', 'S-3'])
  })
  it('begins with a list when there are many, and never with one that is out of force open', () => {
    expect(beginsOpen({ status: 'proposed' }, 3)).toBe(true)
    expect(beginsOpen({ status: 'proposed' }, 4)).toBe(false)
    expect(beginsOpen({ status: 'withdrawn' }, 1)).toBe(false)
    expect(beginsOpen({ status: 'superseded' }, 1)).toBe(false)
  })
  it('counts them', () => {
    expect(sheetCount(sheets('proposed'))).toBe('1 sheet')
    expect(sheetCount(sheets('proposed', 'confirmed', 'withdrawn'))).toBe('2 sheets, and 1 withdrawn or replaced')
  })
})

describe('agent prose on a page', () => {
  const table = '| A | B |\n|---|---|\n| **1** | 2 |'
  it('draws a table, which the narrow chat does not', () => {
    expect(renderBlock(table)).toContain('<th>A</th>')
    expect(renderChat(table)).not.toContain('<th>A</th>')
  })
  it('is as careful as the chat with what is in it', () => {
    expect(renderBlock('<img src=x onerror=alert(1)> [x](javascript:alert(1)) ![p](https://example.com/p.png)')).not.toMatch(/<img|href="javascript/)
  })
})
