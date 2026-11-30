import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

export const isDesktop = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

export async function command<T>(
  name: string,
  args: Record<string, unknown>,
  preview: () => T,
): Promise<T> {
  return isDesktop ? invoke<T>(name, args) : preview()
}

export function nativeEvent<T>(
  name: string,
  handler: (payload: T) => void,
  ready?: () => void,
): () => void {
  let disposed = false
  let stop: UnlistenFn | undefined
  if (isDesktop) {
    void listen<T>('lookit://' + name, (event) => {
      if (!disposed) handler(event.payload)
    })
      .then((unlisten) => {
        if (disposed) unlisten()
        else {
          stop = unlisten
          ready?.()
        }
      })
      .catch((error) => {
        console.error('LookIt event subscription', name, error)
        if (!disposed) ready?.()
      })
  } else ready?.()
  return () => {
    disposed = true
    stop?.()
  }
}
