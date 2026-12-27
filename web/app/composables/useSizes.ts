/** Calls `changed` when one of the elements has another size, in the next frame and at most once in
 *  it. What it sets may change the same elements again: done at once, the browser would note a
 *  "ResizeObserver loop" (DEV-1940). */
export function useSizes(elements: () => (HTMLElement | null | undefined)[], changed: () => void) {
  let frame = 0
  let observer: ResizeObserver | undefined
  onMounted(() => {
    observer = new ResizeObserver(() => { frame ||= requestAnimationFrame(() => { frame = 0; changed() }) })
    watch(elements, (now) => {
      observer!.disconnect()
      for (const e of now) if (e) observer!.observe(e)
      changed()
    }, { immediate: true, flush: 'post' })
  })
  onUnmounted(() => {
    observer?.disconnect()
    cancelAnimationFrame(frame)
  })
}
