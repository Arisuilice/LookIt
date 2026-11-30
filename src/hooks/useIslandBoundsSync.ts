import { useLayoutEffect, type RefObject } from 'react'
import { command, isDesktop } from '../lib/tauriBridge'
import type { HitRect, IslandMode } from '../types/lookit'

export function useIslandBoundsSync(
  ref: RefObject<HTMLElement | null>,
  mode: IslandMode,
  hidden: boolean,
) {
  useLayoutEffect(() => {
    const el = ref.current
    if (!el || !isDesktop) return
    let frame = 0,
      last = ''
    const publish = () => {
      const { x, y, width, height } = el.getBoundingClientRect()
      const rect: HitRect = hidden ? { x: 0, y: 0, width: 0, height: 0 } : { x, y, width, height }
      const key = JSON.stringify(rect)
      if (key === last) return
      last = key
      void command(
        'set_island_hit_rect',
        { rect, expanded: mode === 'expanded' && !hidden },
        () => undefined,
      ).catch((error) => console.error('Island hit rectangle', error))
    }
    const queue = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(publish)
    }
    // ResizeObserver runs throughout the size transition, including dynamic form changes.
    const observer = new ResizeObserver(queue)
    observer.observe(el)
    window.addEventListener('resize', queue)
    publish()
    return () => {
      observer.disconnect()
      window.removeEventListener('resize', queue)
      cancelAnimationFrame(frame)
    }
  }, [ref, mode, hidden])
}
