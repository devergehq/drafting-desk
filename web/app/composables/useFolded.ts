// Which cards the reader opened or closed, by session and item. Kept while the page is open, so
// going to another section and back changes nothing.
const folded = reactive(new Map<string, boolean>())
export const useFolded = () => folded
