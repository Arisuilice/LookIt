import { useEffect, useLayoutEffect } from 'react'
import { IslandShell } from './components/IslandShell'
import { nativeEvent } from './lib/tauriBridge'
import { useLookItStore } from './store/useLookItStore'
import { useCountdownTick } from './hooks/useCountdownTick'

export function App() {
  const theme = useLookItStore((s) => s.settings.theme)
  const now = useCountdownTick()
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme
  }, [theme])
  useEffect(() => {
    useLookItStore.getState().autoRollover(now)
  }, [now])
  useEffect(() => {
    const state = useLookItStore.getState
    const clean = [
      state().subscribeTelemetry(),
      nativeEvent('toggle-expand', () =>
        state().setMode(state().islandMode === 'expanded' ? 'compact' : 'expanded'),
      ),
      nativeEvent('toggle-privacy', () => {
        void state().updateSettings({ privacyMode: !state().privacyMode })
      }),
      nativeEvent('reset-position', () => {
        void state().resetPosition()
      }),
      nativeEvent<boolean>('fullscreen-changed', (fullscreen) => {
        useLookItStore.setState({ fullscreen })
        if (fullscreen) state().setMode('compact')
      }),
    ]
    return () => clean.forEach((stop) => stop())
  }, [])
  return <IslandShell />
}
