import { useEffect, useRef } from 'react'
import { motion, useReducedMotion } from 'motion/react'
import { command, isDesktop, nativeEvent } from '../lib/tauriBridge'
import { useLookItStore } from '../store/useLookItStore'
import { useIslandBoundsSync } from '../hooks/useIslandBoundsSync'
import { CompactPill } from './CompactPill'
import { PeekBar } from './PeekBar'
import { ExpandedPanel } from './ExpandedPanel'

export function IslandShell() {
  const { islandMode, tasks, settings, fullscreen } = useLookItStore()
  const shell = useRef<HTMLDivElement>(null)
  const alertTask = useRef<string | null>(null)
  const hoverTimer = useRef(0),
    leaveTimer = useRef(0),
    alertTimer = useRef(0)
  const motionReduced = useReducedMotion()
  const state = useLookItStore.getState
  const hidden = fullscreen && settings.fullscreenAutoHide
  useIslandBoundsSync(shell, islandMode, hidden)

  const enter = () => {
    clearTimeout(leaveTimer.current)
    clearTimeout(alertTimer.current)
    clearTimeout(hoverTimer.current)
    if (state().islandMode !== 'compact' || state().settings.triggerMode !== 'hover-peek') return
    hoverTimer.current = window.setTimeout(() => {
      if (state().islandMode === 'compact' && !state().fullscreen) state().setMode('peek')
    }, 180)
  }
  const leave = () => {
    clearTimeout(hoverTimer.current)
    clearTimeout(leaveTimer.current)
    leaveTimer.current = window.setTimeout(() => {
      if (state().islandMode === 'peek') state().setMode('compact')
    }, 220)
  }
  useEffect(() => {
    const dismiss = () => {
      clearTimeout(hoverTimer.current)
      if (!state().pinned) state().setMode('compact')
    }
    const outside = (event: PointerEvent) => {
      if (!shell.current?.contains(event.target as Node)) dismiss()
    }
    const key = (event: KeyboardEvent) => {
      if (event.key === 'Escape') dismiss()
      if (!isDesktop && event.altKey && event.code === 'KeyL' && !event.repeat) {
        event.preventDefault()
        state().setMode(state().islandMode === 'expanded' ? 'compact' : 'expanded')
      }
    }
    const unlisten = [nativeEvent('dismiss-panel', dismiss), nativeEvent('pointer-left', leave)]
    document.addEventListener('pointerdown', outside)
    window.addEventListener('keydown', key)
    window.addEventListener('blur', dismiss)
    return () => {
      clearTimeout(hoverTimer.current)
      clearTimeout(leaveTimer.current)
      clearTimeout(alertTimer.current)
      unlisten.forEach((fn) => fn())
      document.removeEventListener('pointerdown', outside)
      window.removeEventListener('keydown', key)
      window.removeEventListener('blur', dismiss)
    }
  }, [])

  useEffect(() => {
    // Transient alerts are based on a status change, never on the initial demo snapshot.
    return useLookItStore.subscribe((next, prev) => {
      if (next.islandMode !== 'peek') alertTask.current = null
      if (
        !prev.hydrated ||
        next.tasks === prev.tasks ||
        next.islandMode === 'expanded' ||
        next.fullscreen
      )
        return
      const changed = next.tasks.find((t) => {
        const before = prev.tasks.find((p) => p.id === t.id)
        return (
          before?.status !== t.status && (t.status === 'needs_approval' || t.status === 'completed')
        )
      })
      if (changed) {
        alertTask.current = changed.id
        clearTimeout(leaveTimer.current)
        next.setMode('peek')
        clearTimeout(alertTimer.current)
        alertTimer.current = window.setTimeout(() => {
          if (state().islandMode === 'peek') state().setMode('compact')
        }, 3200)
      }
    })
  }, [])
  useEffect(() => {
    if (!isDesktop || !shell.current) return
    const el = shell.current
    let focusable = false
    const sync = () => {
      const next = Boolean(el.querySelector('[data-keyboard]')) && !el.hidden
      if (next === focusable) return
      focusable = next
      void command('set_window_focusable', { focusable }, () => undefined).catch((error) =>
        console.error('Window focusability', error),
      )
    }
    const observer = new MutationObserver(sync)
    observer.observe(el, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ['hidden', 'data-keyboard'],
    })
    sync()
    return () => {
      observer.disconnect()
      if (focusable) void command('set_window_focusable', { focusable: false }, () => undefined)
    }
  }, [])

  const attention = tasks.some((t) => t.status === 'needs_approval')
  const previewStyle = isDesktop
    ? undefined
    : {
        justifyContent: { left: 'flex-start', center: 'center', right: 'flex-end' }[
          settings.anchor
        ],
        paddingTop: settings.offsetY + 4,
      }
  return (
    <main className="island-stage" style={previewStyle}>
      <div className="window-canvas">
        <div
          ref={shell}
          className={'island-shell mode-' + islandMode + (attention ? ' has-attention' : '')}
          hidden={hidden}
          onPointerEnter={enter}
          onPointerLeave={leave}
        >
          <motion.div
            key={islandMode}
            className="island-face"
            initial={{ opacity: motionReduced ? 1 : 0.5 }}
            animate={{ opacity: 1 }}
            transition={{ duration: motionReduced ? 0 : 0.22 }}
          >
            {islandMode === 'expanded' ? (
              <ExpandedPanel />
            ) : islandMode === 'peek' ? (
              <PeekBar alertTaskId={alertTask.current} />
            ) : (
              <CompactPill />
            )}
          </motion.div>
        </div>
      </div>
    </main>
  )
}
