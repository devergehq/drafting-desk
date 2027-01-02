// The one place that loads Mermaid, so no diagram gets past the limit on its length.

import { safeMermaid } from './desk'
import { isTooLongToDraw } from './diagramLimit'

let mermaidReady: Promise<typeof import('mermaid').default> | null = null
function loadMermaid() {
  mermaidReady ??= import('mermaid').then((m) => {
    // Strict: no script in labels, no click handlers, no init directives from the source.
    m.default.initialize({ startOnLoad: false, securityLevel: 'strict', theme: 'neutral', secure: ['securityLevel', 'theme', 'startOnLoad'] })
    return m.default
  })
  return mermaidReady
}

/** The drawing as SVG. `null` if the text is too long to draw: then Mermaid never gets it. */
export async function drawDiagram(id: string, source: string): Promise<string | null> {
  if (isTooLongToDraw(source)) return null
  const mermaid = await loadMermaid()
  return (await mermaid.render(id, safeMermaid(source))).svg
}
