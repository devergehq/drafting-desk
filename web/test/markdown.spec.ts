import { describe, expect, it } from 'vitest'
import { plainText, renderChat, renderChatInline, renderMarkdown } from '../app/utils/markdown'

// happy-dom quirk: DOMPurify under happy-dom walks only <body>, unwrapping the first
// top-level element and sanitising nothing below it. So these tests hold the parser's half
// (no raw HTML, only safe schemes, target and rel); the e2e test holds the sanitiser's in a
// real browser. So where a test is about block structure,
// the source opens with a throwaway first line.
const LEAD = 'Lead.\n\n'
const dom = (html: string) => { const d = document.createElement('div'); d.innerHTML = html; return d }

describe('the chat renderer', () => {
  it('renders bold, italic and inline code', () => {
    const d = dom(renderChat('The **day stamp** is the _safe_ reading: `number` restarts.'))
    expect(d.querySelector('strong')?.textContent).toBe('day stamp')
    expect(d.querySelector('em')?.textContent).toBe('safe')
    expect(d.querySelector('code')?.textContent).toBe('number')
  })

  it('renders a bullet list and a numbered list', () => {
    const d = dom(renderChat('Two things:\n\n- one\n- two\n\n1. first\n2. second'))
    expect([...d.querySelectorAll('ul li')].map(x => x.textContent)).toEqual(['one', 'two'])
    expect([...d.querySelectorAll('ol li')].map(x => x.textContent)).toEqual(['first', 'second'])
  })

  it('renders an http link that opens in a new tab with noopener noreferrer', () => {
    const a = dom(renderChat(`${LEAD}See [the notes](https://example.com/notes).`)).querySelector('a')!
    expect(a.getAttribute('href')).toBe('https://example.com/notes')
    expect(a.getAttribute('target')).toBe('_blank')
    expect(a.getAttribute('rel')).toBe('noopener noreferrer')
  })

  it('makes a mailto link clickable', () => {
    expect(dom(renderChat('[mail](mailto:someone@example.com)')).querySelector('a')?.getAttribute('href')).toBe('mailto:someone@example.com')
  })

  it('linkifies a bare URL, with the same target and rel', () => {
    const a = dom(renderChat(`${LEAD}Logged at https://example.com/run/42 earlier`)).querySelector('a')!
    expect(a.getAttribute('href')).toBe('https://example.com/run/42')
    expect(a.getAttribute('target')).toBe('_blank')
    expect(a.getAttribute('rel')).toBe('noopener noreferrer')
  })

  it('never turns javascript:, data: or file: into a link, and shows them as text', () => {
    for (const url of ['javascript:alert(1)', 'data:text/html;base64,PHNjcmlwdD4=', 'file:///etc/passwd', 'JaVaScRiPt:alert(1)']) {
      const d = dom(renderChat(`[click](${url})`))
      expect(d.querySelector('a')).toBeNull()
      expect(d.textContent).toContain('click')
    }
  })

  it('shows a script tag as text and never as an element', () => {
    const d = dom(renderChat('Before <script>alert(1)</script> <img src=x onerror=alert(1)> after'))
    expect(d.querySelector('script')).toBeNull()
    expect(d.querySelector('img')).toBeNull()
    expect(d.textContent).toContain('<script>alert(1)</script>')
  })

  it('turns a single newline into a line break, as plain text did', () => {
    const d = dom(renderChat(`${LEAD}line one\nline two`))
    expect(d.querySelectorAll('br')).toHaveLength(1)
    expect(d.querySelectorAll('p')).toHaveLength(1) // the lead's paragraph is the one unwrapped
  })

  it('reads a heading as a bold line at body size, never a large heading', () => {
    const d = dom(renderChat(`${LEAD}# Where it stands\nbody`))
    expect(d.querySelector('h1, h2, h3, h4, h5, h6')).toBeNull()
    expect(d.querySelector('p > strong')?.textContent).toBe('Where it stands')
  })

  it('leaves tables and images off, as text', () => {
    const d = dom(renderChat('| a | b |\n|---|---|\n| 1 | 2 |\n\n![chart](https://example.com/x.png)'))
    expect(d.querySelector('table')).toBeNull()
    expect(d.querySelector('img')).toBeNull()
    expect(d.textContent).toContain('| a | b |')
  })

  it('keeps a code block as a pre the panel can scroll', () => {
    const d = dom(renderChat(`${LEAD}\`\`\`\nfn main() {}\n\`\`\``))
    expect(d.querySelector('pre code')?.textContent).toBe('fn main() {}\n')
  })
})

describe('the sheet renderer', () => {
  it('still renders headings and tables, and adds no target to its links', () => {
    const d = dom(renderMarkdown(`${LEAD}# Title\n\n| a |\n|---|\n| 1 |\n\n[x](https://example.com)`))
    expect(d.querySelector('h1')?.textContent).toBe('Title')
    expect(d.querySelector('table')).not.toBeNull()
    expect(d.querySelector('a')?.hasAttribute('target')).toBe(false)
  })

  it('does not break a single newline', () => {
    expect(dom(renderMarkdown('one\ntwo')).querySelector('br')).toBeNull()
  })
})

describe('the inline renderer, for one line in a tight layout', () => {
  it('renders bold, italic, inline code and a link with no paragraph around them', () => {
    const d = dom(renderChatInline('Lead **bold** and _soft_ with `code` and [a link](https://example.com/x)'))
    expect(d.querySelector('strong')?.textContent).toBe('bold')
    expect(d.querySelector('em')?.textContent).toBe('soft')
    expect(d.querySelector('code')?.textContent).toBe('code')
    expect(d.querySelector('a')?.getAttribute('href')).toBe('https://example.com/x')
    expect(d.querySelector('p, ul, ol, h1, h2, h3')).toBeNull()
  })

  it('leaves a list marker or a heading marker as the words it is', () => {
    expect(dom(renderChatInline('- not a list')).textContent).toBe('- not a list')
    expect(dom(renderChatInline('# not a heading')).textContent).toBe('# not a heading')
  })

  it('keeps a javascript link as text', () => {
    const d = dom(renderChatInline('Lead [click](javascript:alert(1))'))
    expect(d.querySelector('a')).toBeNull()
    expect(d.textContent).toContain('[click](javascript:alert(1))')
  })
})

describe('plain text, for a title that must not show its markers', () => {
  it('drops bold, italic and code markers and keeps the words', () => {
    expect(plainText('Where the **snooze** lives, _for now_, in `status`')).toBe('Where the snooze lives, for now, in status')
  })

  it('keeps a link\'s words and drops its address', () => {
    expect(plainText('See [the round notes](https://example.com/rounds/7)')).toBe('See the round notes')
  })

  it('reads a heading or a list item as its words, on one line', () => {
    expect(plainText('## Pick one\n\n- first\n- second')).toBe('Pick one first second')
  })

  it('leaves text with no markdown exactly as it was', () => {
    expect(plainText('Accept / Decline path: 2 options')).toBe('Accept / Decline path: 2 options')
    expect(plainText('a_b_c and 3 * 4 = 12')).toBe('a_b_c and 3 * 4 = 12')
  })

  it('reads raw HTML as text, never as markup', () => {
    expect(plainText('<b>raw</b>')).toBe('<b>raw</b>')
  })

  it('is empty for empty, null or undefined', () => {
    expect(plainText('')).toBe('')
    expect(plainText(null)).toBe('')
    expect(plainText(undefined)).toBe('')
  })
})
