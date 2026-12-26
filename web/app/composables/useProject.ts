import type { PreviewFile, ProjectView } from '~/utils/types'

/**
 * One project's view, kept fresh while the area agents fill it (every 4 s), and, when
 * asked, the export preview (every 30 s: it renders the whole document).
 */
export function useProject(slug: Ref<string>, opts: { preview?: boolean } = {}) {
  const { project, preview, signIn } = useDesk()
  const view = ref<ProjectView | null>(null)
  const files = ref<PreviewFile[] | null>(null)
  const error = ref<string | null>(null)

  async function load() {
    try {
      view.value = await project(slug.value)
      error.value = null
    }
    catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    }
  }
  async function loadPreview() {
    // A binary from before 0.7.1 has no preview: the screens then say so.
    files.value = await preview(slug.value).catch(() => files.value ?? [])
  }
  let a: ReturnType<typeof setInterval> | undefined
  let b: ReturnType<typeof setInterval> | undefined
  onMounted(async () => {
    await signIn()
    load()
    a = setInterval(load, 4000)
    if (opts.preview) {
      loadPreview()
      b = setInterval(loadPreview, 30000)
    }
  })
  onUnmounted(() => {
    clearInterval(a)
    clearInterval(b)
  })
  return { view, files, error, load, loadPreview }
}
