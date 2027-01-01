// The regression guard for 0.6.1: no component prints agent-written text in a bare `{{ }}`.
// Agent text goes through <BlockText> or <InlineText> (formatted), or plainText() (a title,
// with its markers gone). What a bare `{{ }}` may still print on purpose is listed below,
// each with the reason; a new field printed bare fails this test until it is treated or
// listed.

import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'

import { describe, expect, it } from 'vitest'

const APP = join(import.meta.dirname, '../app')

/** The fields an agent writes through the CLI, as they are read in a template. */
const AGENT_FIELD = /\.(title|question|context|summary|cost|undo|caption|note|text|body|detail|intro|heading|rejected_reason|withdrawn_reason|reason|source_text|source_quote|rationale|new_text|previous_text|original_text)\b/

/** `file: expression` printed bare on purpose, and why. */
export const PLAIN_ON_PURPOSE: Record<string, string> = {
  'components/KeptWords.vue: w.text': 'the reader\'s own words, as they typed them',
  'components/CauseDiff.vue: p.text': 'the word diff stays a literal diff',
  'components/ItemChange.vue: p.text': 'the text before and after an edit, literal, with the words that differ marked',
  'components/WhatChanged.vue: p.text': 'the same, for what changed since they last acted on the item',
  'components/EditsList.vue: result.text': 'the dashboard\'s own result line, with refs and the server\'s plain error',
  'components/CauseDiff.vue: cause.previous_text': 'the full text under the diff is the literal text that was confirmed',
  'components/CauseDiff.vue: cause.new_text': 'the full text under the diff is the literal text that changed',
  'components/RequirementsTable.vue: r.original_text': 'the ticket\'s own words, struck through: quoted, not agent prose',
  'components/MessageList.vue: r.body': 'the developer\'s own reply stays plain',
  'components/MessageList.vue: m.body': 'a choice or reply the developer wrote stays plain',
  'components/ActivityStrip.vue: a.on.text': 'read from the inbox: the developer\'s message, plain (the agent\'s own line is InlineText)',
  'components/ActivityStrip.vue: q.text': 'the queue is the developer\'s messages',
  'components/TrailCard.vue: st.detail': 'the trail\'s own words; option titles in it are stripped in utils/trail.ts',
  'components/TrailCard.vue: st.title': 'the trail\'s own words',
  'components/DecisionsPage.vue: e.title': 'the history\'s own words',
  'components/DecisionsPage.vue: e.detail': 'the history\'s own words; a superseding title is stripped in utils/decisions.ts',
  'components/DecisionsPage.vue: g.title': 'a group heading the dashboard writes',
  'components/DecisionsPage.vue: r.sub': 'a row\'s status the dashboard writes',
  'components/SectionList.vue: r.stat.text': 'a nav count the dashboard writes',
  'components/PinnedColumn.vue: t.text': 'a tally the dashboard writes',
  'components/PinnedColumn.vue: r.sub': 'a row\'s status the dashboard writes',
  'components/BoardTile.vue: b.text': 'a badge count the dashboard writes',
  'pages/index.vue: s.closed!.note': 'the developer\'s close-out note',
  'components/JourneyRail.vue: s.note': 'a stage\'s count line the dashboard writes',
  'pages/projects/[slug]/areas/[area].vue: c.text': 'a check line the dashboard writes, naming refs and aliases only',
  'pages/projects/[slug]/areas/[area].vue: status.text': 'the dashboard\'s own result line, with a ref and the server\'s plain error',
  'pages/projects/[slug]/blockers.vue: status.text': 'the dashboard\'s own result line, with a ref and the server\'s plain error',
  'pages/projects/[slug]/document.vue: l.detail': 'a gate line\'s count the dashboard writes',
  'pages/projects/[slug]/index.vue: next.reason': 'the reason the dashboard gives for the next area, from counts',
}

function vueFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap(e =>
    e.isDirectory() ? vueFiles(join(dir, e.name)) : e.name.endsWith('.vue') ? [join(dir, e.name)] : [])
}

/** Every `{{ … }}` in a component's template, with the file it is in. */
export function mustaches(): { file: string, expr: string }[] {
  const out: { file: string, expr: string }[] = []
  for (const f of [...vueFiles(join(APP, 'components')), ...vueFiles(join(APP, 'pages'))]) {
    const src = readFileSync(f, 'utf8')
    const tpl = src.slice(src.indexOf('<template>'), src.lastIndexOf('</template>'))
    for (const m of tpl.matchAll(/\{\{([\s\S]*?)\}\}/g)) out.push({ file: relative(APP, f), expr: m[1]!.trim() })
  }
  return out
}

describe('agent-written text in the templates', () => {
  it('is never printed in a bare mustache unless it is plain on purpose', () => {
    const bare = mustaches()
      .filter(m => AGENT_FIELD.test(m.expr) && !m.expr.includes('plainText('))
      .map(m => `${m.file}: ${m.expr}`)
      .filter(k => !(k in PLAIN_ON_PURPOSE))
    expect(bare).toEqual([])
  })

  it('lists nothing plain on purpose that no template prints any more', () => {
    const printed = new Set(mustaches().map(m => `${m.file}: ${m.expr}`))
    expect(Object.keys(PLAIN_ON_PURPOSE).filter(k => !printed.has(k))).toEqual([])
  })

  it('catches a field printed bare, so the guard is not vacuous', () => {
    expect(AGENT_FIELD.test('current.context')).toBe(true)
    expect(AGENT_FIELD.test('o.cost')).toBe(true)
    expect(AGENT_FIELD.test('decision.chosen.summary')).toBe(true)
    expect(AGENT_FIELD.test('counts.needs_you')).toBe(false)
    expect(mustaches().length).toBeGreaterThan(100)
  })

  it('puts no v-html anywhere but the two text components, the sheets, the diagram and the document preview', () => {
    const uses = [...vueFiles(join(APP, 'components')), ...vueFiles(join(APP, 'pages'))]
      .filter(f => /v-html=/.test(readFileSync(f, 'utf8')))
      .map(f => relative(APP, f)).sort()
    expect(uses).toEqual(['components/BlockText.vue', 'components/DiagramOverlay.vue', 'components/InlineText.vue', 'components/MessageList.vue', 'components/SheetBody.vue', 'pages/projects/[slug]/document.vue'])
  })
})
