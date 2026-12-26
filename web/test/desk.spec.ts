import { describe, expect, it } from 'vitest'

import { canConfirm, coverageText, deviations, safeMermaid, sessionState, takeAuthToken, traceMatrix } from '../app/utils/desk'
import { renderMarkdown } from '../app/utils/markdown'
import type { Package } from '../app/utils/types'

function pkg(): Package {
  return {
    session: { slug: 'dev-1290', title: 'Snooze', source_kind: 'ticket', source_ref: 'DEV-1290', source_text: '', tier: 'full', state: 'open', created_at: '', updated_at: '', closed: null, pr_url: null },
    requirements: [
      { ref: 'R-1', kind: 'story', origin: 'ticket', source_quote: null, text: 'Only the reviewer can snooze', revision: 2, withdrawn_reason: null, status: 'confirmed', original_text: 'The author or reviewer can snooze', amendments: [{ revision: 2, previous_text: 'The author or reviewer can snooze', new_text: 'Only the reviewer can snooze', reason: 'Authors hide findings', at: '' }], content_hash: 'r1', last_confirmed_at: null, changed: [] },
      { ref: 'R-2', kind: 'criterion', origin: 'agent', source_quote: null, text: 'Snooze is in history', revision: 1, withdrawn_reason: null, status: 'proposed', original_text: null, amendments: [], content_hash: 'r2', last_confirmed_at: null, changed: [] },
      { ref: 'R-3', kind: 'criterion', origin: 'ticket', source_quote: null, text: 'Gone', revision: 1, withdrawn_reason: 'out of scope', status: 'withdrawn', original_text: null, amendments: [], content_hash: 'r3', last_confirmed_at: null, changed: [] },
    ],
    sheets: [
      { ref: 'S-1', kind: 'state', title: 'Lifecycle', body: '', mermaid: '', revision: 1, author: 'agent', supersedes: null, superseded_by: null, withdrawn_reason: null, status: 'proposed', content_hash: 'h', confirmed_at: null, last_confirmed_at: null, changed: [], links: [{ requirement: 'R-1', role: 'satisfies', rationale: '', requirement_revision: 2 }, { requirement: 'R-2', role: 'illustrates', rationale: '', requirement_revision: 1 }] },
      { ref: 'S-2', kind: 'erd', title: 'Old', body: '', mermaid: '', revision: 1, author: 'agent', supersedes: null, superseded_by: 'S-1', withdrawn_reason: null, status: 'superseded', content_hash: 'h', confirmed_at: null, last_confirmed_at: null, changed: [], links: [{ requirement: 'R-1', role: 'satisfies', rationale: '', requirement_revision: 2 }] },
    ],
    decisions: [
      { ref: 'D-1', title: 'Storage', context: '', chosen: { label: 'Column', summary: '', rejected_reason: null }, rejected: [], created_at: '', supersedes: null, superseded_by: null, withdrawn_reason: null, status: 'proposed', content_hash: 'h', confirmed_at: null, last_confirmed_at: null, changed: [], links: [{ requirement: 'R-2', role: 'satisfies', rationale: '', requirement_revision: 1 }] },
    ],
    coverage: { total: 2, covered: 2, gaps: [], proposed: 3, needs_reconfirm: 0 },
  }
}

describe('traceMatrix', () => {
  it('puts live requirements against live sheets and decisions only', () => {
    const m = traceMatrix(pkg())
    expect(m.columns.map(c => c.ref)).toEqual(['S-1', 'D-1'])
    expect(m.rows.map(r => r.requirement.ref)).toEqual(['R-1', 'R-2'])
    expect(m.rows[0]!.cells).toEqual(['satisfies', ''])
    expect(m.rows[1]!.cells).toEqual(['illustrates', 'satisfies'])
  })

  it('marks gap rows', () => {
    const p = pkg()
    p.coverage.gaps = ['R-2']
    expect(traceMatrix(p).rows[1]!.gap).toBe(true)
  })
})

describe('canConfirm', () => {
  it('holds back an answer until its question is confirmed', () => {
    const p = pkg()
    expect(canConfirm(p, p.decisions[0]!)).toEqual({ ok: false, waitingOn: ['R-2'] })
    expect(canConfirm(p, p.requirements[1]!)).toEqual({ ok: true, waitingOn: [] })
  })

  it('never offers to confirm what is already confirmed or superseded', () => {
    const p = pkg()
    expect(canConfirm(p, p.requirements[0]!).ok).toBe(false)
    expect(canConfirm(p, p.sheets[1]!).ok).toBe(false)
  })
})

describe('deviations', () => {
  it('lists amendments, withdrawals and supersessions', () => {
    expect(deviations(pkg())).toEqual([
      'R-1 amended: "The author or reviewer can snooze" → "Only the reviewer can snooze" (Authors hide findings)',
      'R-3 withdrawn (out of scope)',
      'S-2 superseded by S-1',
    ])
  })
})

describe('session state', () => {
  it('names the most urgent thing first', () => {
    const p = pkg()
    expect(sessionState({ state: 'open', coverage: { ...p.coverage, gaps: ['R-2'] } })).toEqual({ label: '1 gap', tone: 'gap' })
    expect(sessionState({ state: 'open', coverage: p.coverage })).toEqual({ label: '3 need you', tone: 'proposed' })
    expect(sessionState({ state: 'exported', coverage: { ...p.coverage, proposed: 0 } }).label).toBe('Package written')
    expect(sessionState({ state: 'open', coverage: { ...p.coverage, proposed: 0 } }).label).toBe('Ready to export')
  })

  it('formats coverage', () => {
    expect(coverageText({ total: 9, covered: 7, gaps: [], proposed: 0, needs_reconfirm: 0 })).toEqual({ label: '7 / 9', fraction: 7 / 9, complete: false })
    expect(coverageText({ total: 0, covered: 0, gaps: [], proposed: 0, needs_reconfirm: 0 }).fraction).toBe(0)
  })
})

describe('untrusted content', () => {
  it('drops raw HTML and script from sheet markdown', () => {
    const html = renderMarkdown('Hello <img src=x onerror=alert(1)> **bold** <script>alert(2)</script> [x](javascript:alert(3))')
    expect(html).toContain('<strong>bold</strong>')
    // Escaped text is fine; what matters is that no element or handler survives.
    const doc = document.createElement('div')
    doc.innerHTML = html
    expect(doc.querySelectorAll('img, script').length).toBe(0)
    expect([...doc.querySelectorAll('*')].some(el => el.hasAttribute('onerror'))).toBe(false)
    expect(doc.querySelector('a[href^="javascript:"]')).toBeNull()
  })

  it('strips mermaid init directives and click handlers', () => {
    const src = '%%{init: {"securityLevel": "loose"}}%%\nflowchart LR\n  A --> B\n  click A callback "x"'
    expect(safeMermaid(src)).toBe('flowchart LR\n  A --> B')
  })
})

describe('sign-in link', () => {
  it('reads only a well-formed token from the fragment', () => {
    expect(takeAuthToken({ hash: '#auth=0123456789abcdef0123' })).toBe('0123456789abcdef0123')
    expect(takeAuthToken({ hash: '#auth=<script>' })).toBeNull()
    expect(takeAuthToken({ hash: '' })).toBeNull()
  })
})
