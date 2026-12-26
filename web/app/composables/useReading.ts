type Query = Record<string, string | undefined>

/** The reader and the item in front of them, for the pages that show one item at a time and
 *  confirm it. There is one item: the one `chosen`. It is what the page shows, marks in its list
 *  and confirms, and the address is written from it. A click, a key or a link chooses it at once.
 *  When it leaves the list and the page shows another, that one is the chosen item from then on:
 *  an agent who brings the first one back does not put it on the screen again.
 *
 *  The page waits for the desk after each action and an agent writes meanwhile, so what the page
 *  does late must not undo a move the reader made since (`mark`), and one press confirms one item,
 *  which was there when the press began (`takes`, and `v-signs` on the button).
 *
 *  `arrived`: a link, or Back, brought another address to this page. */
export function useReading(arrived: (query: Query) => void = () => {}) {
  const router = useRouter()
  const route = useRoute()
  const asks = (q: typeof route.query): Query => Object.fromEntries(Object.entries(q).map(([k, x]) => [k, x ? String(x) : undefined]))
  const chosen = ref<string | null>(asks(route.query).item ?? null)
  let moves = 0
  // On the way to another address: ours is not written over it.
  const leaving = ref(false)
  let own: string | null = null
  const stops = [
    router.beforeEach((to) => { if (to.fullPath !== own) leaving.value = true }),
    router.afterEach((to, _from, failure) => {
      if (to.fullPath === own) {
        own = null
        return
      }
      leaving.value = false
      if (failure || to.path !== route.path) return
      moves++
      chosen.value = asks(to.query).item ?? null
      arrived(asks(to.query))
    }),
    router.onError(() => { leaving.value = false }),
  ]
  onUnmounted(() => stops.forEach(stop => stop()))
  let appeared = 0
  // The last other key. In the middle of a word a C is a letter, whatever has the focus. A C
  // itself does not count, so that pressing it again after one that came too soon works.
  let other = -SETTLE_MS
  const presses = usePresses()
  const onKey = (e: KeyboardEvent) => { if (!/^(c|Shift|CapsLock)$/i.test(e.key)) other = e.timeStamp }
  onMounted(() => window.addEventListener('keydown', onKey, true))
  onUnmounted(() => window.removeEventListener('keydown', onKey, true))

  return {
    /** The item asked for, by its ref. */
    chosen: readonly(chosen),
    /** The reader, or the page for them, goes to another item. */
    choose(item: string | null) {
      moves++
      chosen.value = item
    },
    /** Before waiting: returns whether the reader is still where they were. */
    mark(): () => boolean {
      const n = moves
      return () => moves === n
    },
    /** Follow what is on the screen. `text` changes when what it says changes. `address` is the
     *  query that names it, or null while the page is still loading. */
    follow(shown: () => { ref: string, text: string } | null, address: () => Query | null) {
      watchEffect(() => { if (address()) chosen.value = shown()?.ref ?? null })
      watch([address, () => router.currentRoute.value, leaving], ([want, at]) => {
        if (!want || leaving.value || at.path !== route.path) return
        const now = asks(at.query)
        if (Object.keys(want).every(k => want[k] === now[k])) return
        const to = { query: { ...at.query, ...want }, hash: at.hash }
        own = router.resolve(to).fullPath
        router.replace(to)
      }, { flush: 'post', immediate: true })
      watch(() => { const x = shown(); return x && `${x.ref} ${x.text}` }, () => {
        appeared = performance.now()
      }, { flush: 'post', immediate: true })
    },
    /** Whether this C confirms the item shown; one that does is used up. It counts once the item
     *  has been there to read, and not on the heels of another key. A click on its button is judged
     *  by the button (`v-signs`). Whether a key is one for the page at all: see useShortcuts. */
    /** The page was busy when C was pressed. Holding it down until it is not confirms nothing either. */
    refuse: (e: KeyboardEvent) => presses.refuse(e),
    takes: (e: KeyboardEvent) => presses.of(e).since - other >= SETTLE_MS && presses.takes(e, appeared),
  }
}
