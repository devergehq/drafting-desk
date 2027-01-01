import DOMPurify from 'dompurify'
import MarkdownIt from 'markdown-it'

// Sheet bodies are written by agents and may quote ticket text, so they are untrusted:
// raw HTML is off in the parser, and the output is sanitised again before it is shown.
const md = new MarkdownIt({ html: false, linkify: true, breaks: false })

export function renderMarkdown(src: string): string {
  return DOMPurify.sanitize(md.render(src ?? ''), { USE_PROFILES: { html: true } })
}

// The chat's own renderer: basic markdown for a narrow panel. Links, bold, italic, inline
// code, lists, paragraphs and short code blocks. A single newline still breaks the line, as
// plain text did. Headings read as bold lines at body size; tables and images are off.
// Agent text may quote ticket or client text, so it is untrusted like a sheet's.

/** Only these schemes become links; anything else (javascript:, data:, file:) stays text. */
const SAFE_LINK = /^(?:https?:|mailto:)/i

function chatLike(off: string[]) {
  const it = new MarkdownIt({ html: false, linkify: true, breaks: true }).disable(off)
  it.validateLink = (url: string) => SAFE_LINK.test(url.trim())
  it.renderer.rules.link_open = (tokens, i, opts, _env, self) => {
    tokens[i]!.attrSet('target', '_blank')
    tokens[i]!.attrSet('rel', 'noopener noreferrer')
    return self.renderToken(tokens, i, opts)
  }
  it.renderer.rules.heading_open = () => '<p><strong>'
  it.renderer.rules.heading_close = () => '</strong></p>\n'
  return it
}
const chat = chatLike(['table', 'image'])
/** The same on the page itself, where there is room for a table. */
const block = chatLike(['image'])

// Its own DOMPurify, so the hook that opens links in a new tab never touches the sheets.
// The parser sets target and rel, but the sanitiser drops `target`, so the hook sets both
// again on every link left. (Under happy-dom DOMPurify walks only <body>, so the unit tests
// hold the parser's half; the e2e test, in a real browser, holds the sanitiser's.)
let purifier: ReturnType<typeof DOMPurify> | null = null
function chatPurifier(): ReturnType<typeof DOMPurify> {
  if (purifier) return purifier
  purifier = DOMPurify(window)
  purifier.addHook('afterSanitizeAttributes', (node) => {
    if (node.nodeName.toUpperCase() !== 'A') return
    if (!SAFE_LINK.test(node.getAttribute('href') ?? '')) { node.removeAttribute('href'); return }
    node.setAttribute('target', '_blank')
    node.setAttribute('rel', 'noopener noreferrer')
  })
  return purifier
}

export function renderChat(src: string): string {
  return chatPurifier().sanitize(chat.render(src ?? ''), { USE_PROFILES: { html: true }, ALLOWED_URI_REGEXP: SAFE_LINK })
}

/** Agent prose on a page: as in the chat, and with tables. */
export function renderBlock(src: string): string {
  return chatPurifier().sanitize(block.render(src ?? ''), { USE_PROFILES: { html: true }, ALLOWED_URI_REGEXP: SAFE_LINK })
}

/**
 * One line of agent text, inline only: a note, an entry, a states row. The chat's rules
 * (links open in a new tab; only http, https and mailto), but no paragraphs or lists, so
 * the line keeps its place in whatever layout holds it. With `links: false` a link keeps its
 * words and loses its anchor: for a line inside a button (a Board tile, a review row), where a
 * link could not be clicked without the button taking the click.
 */
export function renderChatInline(src: string, opts: { links?: boolean } = {}): string {
  return chatPurifier().sanitize(chat.renderInline(src ?? ''), {
    USE_PROFILES: { html: true },
    ALLOWED_URI_REGEXP: SAFE_LINK,
    ...(opts.links === false ? { FORBID_TAGS: ['a'] } : {}),
  })
}

/**
 * Agent text where it must stay plain: a title, a heading, a label. The words as they would
 * read once formatted, with the markers gone, so a title never shows `**`. Link text stays
 * and the URL goes; nothing is rendered, so this is safe in a bare `{{ }}`.
 */
export function plainText(src: string | null | undefined): string {
  if (!src) return ''
  let out = ''
  for (const block of chat.parse(src, {})) {
    if (block.type !== 'inline') continue
    if (out) out += ' '
    for (const t of block.children ?? []) {
      if (t.type === 'text' || t.type === 'code_inline') out += t.content
      else if (t.type === 'softbreak' || t.type === 'hardbreak') out += ' '
    }
  }
  return out.replace(/\s+/g, ' ').trim()
}
