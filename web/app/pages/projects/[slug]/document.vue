<script setup lang="ts">
import { plainText, renderMarkdown } from '~/utils/markdown'
import { anchorHeadings, keepTokensWhole, docLink, draftLine, exportCommand, fileGroups, fileOpen, fileTitle, gate } from '~/utils/projectView'

// The document as `project export` would write it now: every file with how many of its
// items are confirmed, a preview of any file, and the gate between the record and a
// confirmed export. The export itself stays on the CLI.
const route = useRoute()
const router = useRouter()
const slug = computed(() => String(route.params.slug))
const { view: v, files, error, loadPreview } = useProject(slug, { preview: true })

const groups = computed(() => files.value ? fileGroups(files.value) : [])
const selected = computed(() => files.value?.find(f => f.path === route.query.file) ?? files.value?.[0] ?? null)
const mode = ref<'rendered' | 'markdown'>('rendered')
const html = computed(() => selected.value ? keepTokensWhole(anchorHeadings(renderMarkdown(selected.value.markdown))) : '')
const lines = computed(() => v.value ? gate(v.value, files.value, `/projects/${slug.value}`) : [])
const blocking = computed(() => lines.value.filter(l => l.blocks && !l.ok))
const ready = computed(() => files.value?.filter(f => f.ready).length ?? 0)
const cmd = computed(() => exportCommand(slug.value))
const copied = ref(false)
async function copy() {
  await navigator.clipboard?.writeText(cmd.value).catch(() => {})
  copied.value = true
  setTimeout(() => { copied.value = false }, 2000)
}
/** A link between export files opens that file here, at its anchor, not a broken route. */
function follow(e: MouseEvent) {
  const a = (e.target as HTMLElement | null)?.closest('a')
  if (!a || !selected.value) return
  const to = docLink(selected.value.path, a.getAttribute('href') ?? '')
  if (!to) return
  e.preventDefault()
  router.replace({ query: { ...route.query, file: to.path } }).then(() => nextTick(() => {
    if (to.anchor) document.getElementById(to.anchor)?.scrollIntoView({ block: 'start' })
    else document.querySelector('[data-test="preview"]')?.scrollIntoView({ block: 'start' })
  }))
}
const pct = (a: number, b: number) => b ? `${Math.min(100, (100 * a) / b)}%` : '100%'
</script>

<template>
  <TopBar ticket="Project" :title="v ? plainText(v.project.title) : undefined" />
  <main class="page">
    <p v-if="error" class="state error panel" data-test="page-error">{{ error }}</p>
    <p v-if="!error && !v" class="state panel">Loading the project…</p>
    <template v-else-if="v">
      <section class="head">
        <span class="eyebrow">Project · {{ v.project.slug }}</span>
        <h1>The design document, as it would export now</h1>
        <p class="muted">Written to <span class="mono">docs/solution/{{ v.project.slug }}/</span> by the CLI. A file is ready when every item it shows is confirmed and no question of its area is open.</p>
      </section>
      <ProjectTabs :slug="slug" active="document" :ready="files?.length ? `${ready}/${files.length}` : undefined" />

      <p v-if="files === null" class="state panel">Rendering the document…</p>
      <p v-else-if="!files.length" class="state panel">This desk can't preview the document: it needs Drafting Desk 0.7.1 or later. <code>{{ cmd }}</code> still writes it.</p>
      <div v-else class="doc">
        <!-- A box of their own: the list stays in view beside the preview, and never over the gate below. -->
        <div class="files">
        <nav class="panel outline" aria-label="Files" data-test="outline">
          <header class="ph">
            <h2>{{ ready }} of {{ files.length }} files ready</h2>
            <button class="btn quiet small" @click="loadPreview">Refresh</button>
          </header>
          <div v-for="g in groups" :key="g.label" class="group">
            <h3 class="eyebrow">{{ g.label }}</h3>
            <button
              v-for="f in g.files" :key="f.path" class="file" :class="{ on: selected?.path === f.path, ready: f.ready }" :data-file="f.path"
              @click="router.replace({ query: { file: f.path } })"
            >
              <span class="fname">{{ fileTitle(f.path) }}</span>
              <span class="mono fcount">{{ f.items_total ? `${f.items_confirmed}/${f.items_total}` : '' }}<template v-if="f.ready"> ✓</template></span>
              <span v-if="fileOpen(f)" class="fopen" data-test="file-open">{{ fileOpen(f) }}</span>
              <span v-if="f.items_total" class="bar"><span :style="{ width: pct(f.items_confirmed, f.items_total) }" /></span>
            </button>
          </div>
          <p class="faint small pad">Readiness counts confirmed design items and open questions. Ticket states don't count towards it: they are on each area's page.</p>
        </nav>

        <article v-if="selected" class="panel preview" data-test="preview">
          <header class="ph">
            <h2><span class="mono">{{ selected.path }}</span></h2>
            <span class="seg" role="tablist" aria-label="Show as">
              <button role="tab" :aria-selected="mode === 'rendered'" @click="mode = 'rendered'">Rendered</button>
              <button role="tab" :aria-selected="mode === 'markdown'" @click="mode = 'markdown'">Markdown</button>
            </span>
          </header>
          <p v-if="!selected.ready" class="draft">{{ draftLine(selected) }}</p>
          <!-- eslint-disable-next-line vue/no-v-html -- renderMarkdown, as for a sheet body: raw HTML off in the parser, then DOMPurify -->
          <div v-if="mode === 'rendered'" class="md" @click="follow" v-html="html" />
          <pre v-else class="raw">{{ selected.markdown }}</pre>
        </article>
        </div>

        <aside class="panel gate" data-test="gate">
          <h2>Export gate</h2>
          <p class="small" :class="blocking.length ? 'muted' : 'okline'">{{ blocking.length ? `${blocking.length} thing${blocking.length === 1 ? '' : 's'} stand${blocking.length === 1 ? 's' : ''} between the record and a confirmed export.` : 'Everything is confirmed and the check is clean.' }}</p>
          <ul>
            <li v-for="l in lines" :key="l.label" :class="l.ok ? 'ok' : l.blocks ? 'bad' : 'info'" :data-gate="l.label">
              <span class="mark" aria-hidden="true">{{ l.blocks ? (l.ok ? '✓' : '✕') : (l.ok ? 'i' : '!') }}</span>
              <span class="gl">{{ l.label }}<span class="faint small sub">{{ l.detail }}</span></span>
              <NuxtLink v-if="l.to && !l.ok" :to="l.to" class="alink small">{{ l.blocks ? 'fix' : 'see' }}</NuxtLink>
            </li>
          </ul>
          <div class="cmd">
            <h3>Export from the CLI</h3>
            <p class="faint small">Run it in the repo. Before the gate is green the export still writes, marked UNCONFIRMED, so others can read the draft.</p>
            <code class="mono" data-test="export-command">{{ cmd }}</code>
            <button class="btn small" @click="copy">{{ copied ? 'Copied' : 'Copy the command' }}</button>
          </div>
        </aside>
      </div>
    </template>
  </main>
</template>

<style scoped>
.page { margin: 0; padding: 28px 20px 64px; display: grid; gap: 14px }
.head { display: grid; gap: 6px }
.head h1, .head p { margin: 0 }
.state { padding: 24px; margin: 0 }
.state.error { color: var(--gap) }
.doc { display: grid; grid-template-columns: minmax(0, 1fr) 320px; gap: 12px; align-items: start }
.files { display: grid; grid-template-columns: 280px minmax(0, 1fr); gap: 12px; align-items: start; min-width: 0 }
.ph { display: flex; justify-content: space-between; align-items: center; gap: 8px; padding: 12px 14px 6px; flex-wrap: wrap }
.ph h2 { font-size: 14px; margin: 0 }
.small { font-size: 12px }
.pad { padding: 8px 14px 12px; margin: 0 }
.outline { position: sticky; top: calc(var(--top) + 12px); max-height: calc(100vh - var(--top) - 24px); overflow: auto }
.group { display: grid; gap: 2px; padding: 4px 8px }
.group h3 { margin: 8px 6px 4px }
.file { display: grid; grid-template-columns: 1fr auto; gap: 2px 8px; text-align: left; background: transparent; border: 1px solid transparent; border-radius: 7px; padding: 6px 8px; cursor: pointer; font: 13px var(--body); color: var(--ink) }
.file:hover { border-color: var(--line) }
.file.on { background: var(--panel-2); border-color: var(--line-strong) }
.fcount { font-size: 11.5px; color: var(--faint) }
.file.ready .fcount { color: var(--accept) }
.fopen { grid-column: 1 / -1; font-size: 11.5px; color: var(--open) }
.bar { grid-column: 1 / -1; height: 4px; border-radius: 2px; background: var(--panel-2); overflow: hidden }
.bar span { display: block; height: 100%; background: var(--accept) }
.preview { min-height: 400px; min-width: 0; overflow: hidden }
.md :deep(pre) { overflow-x: auto; max-width: 100%; background: var(--panel-2); padding: 8px 10px; border-radius: 6px }
.md :deep(img), .md :deep(svg) { max-width: 100% }
.seg { display: inline-flex; background: var(--panel-2); border: 1px solid var(--line); border-radius: 8px; padding: 2px }
.seg button { font: 500 12px var(--body); border: 0; background: transparent; color: var(--muted); padding: 4px 10px; border-radius: 6px; cursor: pointer }
.seg button[aria-selected="true"] { background: var(--panel); color: var(--ink) }
.draft { margin: 4px 14px; padding: 8px 12px; border-radius: 8px; background: var(--open-soft); color: var(--open); font-size: 13px }
.md { padding: 6px 26px 32px; overflow-wrap: break-word; word-break: normal; hyphens: auto; font-size: 14.5px; line-height: 1.65 }
.md :deep(h1) { margin: 8px 0 14px; line-height: 1.25 }
.md :deep(h2) { margin: 36px 0 12px; padding-top: 18px; border-top: 1px solid var(--line); font-size: 19px; line-height: 1.3 }
.md :deep(h3) { margin: 28px 0 10px; font-size: 16px; line-height: 1.35 }
.md :deep(h4) { margin: 22px 0 8px; font-size: 14.5px }
.md :deep(h2:first-child), .md :deep(h3:first-child) { margin-top: 8px; border-top: 0; padding-top: 0 }
.md :deep(p) { margin: 10px 0 }
.md :deep(ul), .md :deep(ol) { margin: 10px 0 14px; padding-left: 22px }
.md :deep(li) { margin: 5px 0 }
.md :deep(blockquote) { margin: 14px 0; padding: 8px 14px; border-left: 3px solid var(--line); background: var(--panel-2); border-radius: 4px }
.md :deep(table) { border-collapse: collapse; display: block; overflow-x: auto; font-size: 13px; line-height: 1.5; margin: 14px 0 24px }
.md :deep(th), .md :deep(td) { border: 1px solid var(--line); padding: 8px 12px; text-align: left; vertical-align: top; hyphens: manual }
.md :deep(td) { min-width: 9ch }
.md :deep(.nw) { white-space: nowrap }
.md :deep(td:first-child) { white-space: nowrap }
.md :deep(code) { font-family: var(--mono); font-size: 12.5px }
.raw { margin: 0; padding: 12px 18px 18px; font: 12.5px/1.5 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere }
.gate { padding: 14px; display: grid; gap: 8px; position: sticky; top: calc(var(--top) + 12px) }
.gate h2 { margin: 0; font-size: 15px }
.gate p { margin: 0 }
.okline { color: var(--accept) }
.gate ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; font-size: 13px }
.gate li { display: grid; grid-template-columns: 18px 1fr auto; gap: 6px; align-items: start }
.mark { font-weight: 700 }
.ok .mark { color: var(--accept) }
.bad .mark { color: var(--gap) }
.info .mark { color: var(--agent) }
.sub { display: block }
.cmd { border-top: 1px solid var(--line); padding-top: 10px; display: grid; gap: 6px }
.cmd h3 { margin: 0; font-size: 13px }
.cmd code { background: var(--panel-2); padding: 6px 8px; border-radius: 6px; font-size: 12px; overflow-wrap: anywhere }
.cmd .btn { justify-self: start }
.alink { color: var(--agent); text-decoration: none }
@media (max-width: 1440px) { .doc { grid-template-columns: minmax(0, 1fr) } .files { grid-template-columns: 240px minmax(0, 1fr) } .gate { position: static } }
@media (max-width: 760px) { .files { grid-template-columns: minmax(0, 1fr) } .outline { position: static; max-height: none } }
</style>
