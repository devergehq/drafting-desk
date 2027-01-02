import { readdirSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

import { beforeEach, describe, expect, it, vi } from 'vitest'

import { DIAGRAM_LIMIT, tooLongNote } from '../app/utils/diagramLimit'
import { drawDiagram } from '../app/utils/drawing'

const mermaid = vi.hoisted(() => ({ initialize: vi.fn(), render: vi.fn(async () => ({ svg: '<svg/>' })) }))
vi.mock('mermaid', () => ({ default: mermaid }))

// What is measured is that Mermaid is not called, not what a long text does to it.
const ofLength = (length: number, start = 'flowchart LR\n  A --> B\n%% ') => start + 'x'.repeat(length - start.length)

describe('a diagram that is too long to draw', () => {
  beforeEach(() => vi.clearAllMocks())

  it('never reaches Mermaid', async () => {
    expect(await drawDiagram('a', ofLength(DIAGRAM_LIMIT + 1))).toBeNull()
    expect(mermaid.render).not.toHaveBeenCalled()
  })

  it('never reaches Mermaid when the length is in the front matter', async () => {
    const source = `${ofLength(DIAGRAM_LIMIT, '---\ntitle: ')}\n---\nflowchart LR\n  A --> B`
    expect(await drawDiagram('a', source)).toBeNull()
    expect(mermaid.render).not.toHaveBeenCalled()
  })

  it('reaches Mermaid at exactly the limit, front matter and all', async () => {
    const source = ofLength(DIAGRAM_LIMIT, '---\ntitle: Bread\n---\nflowchart LR\n  A --> B\n%% ')
    expect(await drawDiagram('a', source)).toBe('<svg/>')
    expect(mermaid.render).toHaveBeenCalledExactlyOnceWith('a', source)
  })

  it('has a note with both numbers', () => {
    expect(tooLongNote('x'.repeat(60_000))).toBe('This diagram is too long to draw. Its text has 60,000 characters, and this page draws up to 50,000. The text is below.')
  })

  it('has no way round the limit: one file loads Mermaid', () => {
    const app = resolve(import.meta.dirname, '../app')
    const loads = readdirSync(app, { recursive: true, encoding: 'utf8' })
      .filter(f => /\.(ts|vue)$/.test(f))
      .filter(f => /(from|import|import\()\s*['"]mermaid['"]/.test(readFileSync(join(app, f), 'utf8')))
    expect(loads).toEqual(['utils/drawing.ts'])
  })
})
