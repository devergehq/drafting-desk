// Pan and zoom for the full-screen diagram. Pure, so the unit tests can hold the maths.

/** Where the drawing sits: its top-left corner in the stage, and its scale. */
export interface View { x: number, y: number, scale: number }

export const MIN_SCALE = 0.1
export const MAX_SCALE = 8
/** One press of + or −. */
export const STEP = 1.25

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n))

/** The whole drawing in the stage, centred, never enlarged past twice its size. */
export function fit(content: { w: number, h: number }, stage: { w: number, h: number }, pad = 32): View {
  if (content.w <= 0 || content.h <= 0) return { x: 0, y: 0, scale: 1 }
  const scale = clamp(Math.min((stage.w - 2 * pad) / content.w, (stage.h - 2 * pad) / content.h), MIN_SCALE, 2)
  return { scale, x: (stage.w - content.w * scale) / 2, y: (stage.h - content.h * scale) / 2 }
}

/** Zoom by `factor`, keeping the point under (px, py) where it is. */
export function zoomAt(v: View, factor: number, px: number, py: number): View {
  const scale = clamp(v.scale * factor, MIN_SCALE, MAX_SCALE)
  const k = scale / v.scale
  return { scale, x: px - (px - v.x) * k, y: py - (py - v.y) * k }
}

export function pan(v: View, dx: number, dy: number): View {
  return { ...v, x: v.x + dx, y: v.y + dy }
}

/** A wheel turn as a zoom factor. A trackpad pinch arrives as a wheel with ctrlKey and small deltas. */
export function wheelFactor(deltaY: number, pinch: boolean): number {
  return Math.exp(-deltaY * (pinch ? 0.01 : 0.0015))
}

/** The drawing's own size, from its viewBox, else its width and height attributes. */
export function svgSize(svg: SVGSVGElement): { w: number, h: number } {
  const vb = svg.viewBox?.baseVal
  if (vb && vb.width > 0 && vb.height > 0) return { w: vb.width, h: vb.height }
  const w = Number.parseFloat(svg.getAttribute('width') ?? '')
  const h = Number.parseFloat(svg.getAttribute('height') ?? '')
  return { w: Number.isFinite(w) ? w : 800, h: Number.isFinite(h) ? h : 600 }
}
