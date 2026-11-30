import { useSyncExternalStore } from 'react'

let now = Date.now()
let timer: number | undefined
const listeners = new Set<() => void>()
function tick() {
  now = Date.now()
  listeners.forEach((notify) => notify())
  timer = window.setTimeout(tick, 1000 - (Date.now() % 1000))
}
function subscribe(notify: () => void) {
  listeners.add(notify)
  if (listeners.size === 1) tick()
  return () => {
    listeners.delete(notify)
    if (!listeners.size) window.clearTimeout(timer)
  }
}
export const useCountdownTick = () => useSyncExternalStore(subscribe, () => now)
