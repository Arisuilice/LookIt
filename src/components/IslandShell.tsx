import { useEffect, useRef, useState } from 'react'
import { motion, useReducedMotion } from 'motion/react'
import { command, isDesktop, nativeEvent } from '../lib/tauriBridge'
import { useLookItStore } from '../store/useLookItStore'
import { useIslandBoundsSync } from '../hooks/useIslandBoundsSync'
import { CompactPill } from './CompactPill'
import { PeekBar, RefillNotice } from './PeekBar'
import { quotaRefills, type QuotaRefill } from '../lib/quota'
import { ExpandedPanel } from './ExpandedPanel'

type Notice = QuotaRefill | { kind: 'task'; id: string }

export function IslandShell() {
  const { islandMode, tasks, settings, fullscreen } = useLookItStore()
  const shell = useRef<HTMLDivElement>(null)
  const [notice, setNotice] = useState<Notice | null>(null)
  const hovering = useRef(false)
  const hoverTimer = useRef(0),
    leaveTimer = useRef(0),
    alertTimer = useRef(0)
  const motionReduced = useReducedMotion()
  const state = useLookItStore.getState
  const hidden = fullscreen && settings.fullscreenAutoHide
  useIslandBoundsSync(shell, islandMode, hidden)

  const enter = () => {
    hovering.current = true
    clearTimeout(leaveTimer.current)
    clearTimeout(hoverTimer.current)
    if (state().islandMode !== 'compact' || state().settings.triggerMode !== 'hover-peek') return
    hoverTimer.current = window.setTimeout(() => {
      if (state().islandMode === 'compact' && !state().fullscreen) state().setMode('peek')
    }, 180)
  }
  const leave = () => {
    hovering.current = false
    clearTimeout(hoverTimer.current)
    clearTimeout(leaveTimer.current)
    if (alertTimer.current) return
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
    const pending: Notice[] = []
    const clear = () => {
      pending.length = 0
      clearTimeout(alertTimer.current)
      alertTimer.current = 0
      setNotice(null)
    }
    const showNext = () => {
      const item = pending.shift()
      if (!item) {
        clear()
        if (!hovering.current && state().islandMode === 'peek') state().setMode('compact')
        return
      }
      setNotice(item)
      clearTimeout(leaveTimer.current)
      alertTimer.current = window.setTimeout(showNext, 3200)
      if (state().islandMode === 'compact') state().setMode('peek')
    }
    return useLookItStore.subscribe((next, prev) => {
      if ((next.islandMode === 'compact' && prev.islandMode !== 'compact') || (next.fullscreen && !prev.fullscreen)) clear()
      if (!prev.hydrated || next.fullscreen || (next.tasks === prev.tasks && next.quotas === prev.quotas)) return
      if (next.quotas !== prev.quotas) pending.push(...quotaRefills(prev.quotas, next.quotas))
      const previous = new Map(prev.tasks.map((t) => [t.id, t.status]))
      const changed = next.tasks !== prev.tasks && next.islandMode !== 'expanded' && next.tasks
        .filter((t) => {
          if (previous.get(t.id) === t.status) return false
          if (t.status === 'needs_approval') return true
          if (t.status !== 'completed') return false
          // A reconciliation scan may discover yesterday's terminal records on startup.
          return t.origin !== 'local' || Date.parse(t.finishedAt ?? t.updatedAt ?? t.startedAt) >= Date.now() - 30_000
        })
        .sort((a, b) => Number(b.status === 'needs_approval') - Number(a.status === 'needs_approval') ||
          Date.parse(b.updatedAt ?? b.startedAt) - Date.parse(a.updatedAt ?? a.startedAt))[0]
      if (changed) {
        pending.unshift({ kind: 'task', id: changed.id })
      }
      if (pending.length && !alertTimer.current) showNext()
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
              <ExpandedPanel refill={notice?.kind === 'quota' ? notice : undefined} />
            ) : islandMode === 'peek' ? (
              notice?.kind === 'quota' ? <RefillNotice refill={notice} /> :
                <PeekBar alertTaskId={notice?.kind === 'task' ? notice.id : null} />
            ) : (
              <CompactPill />
            )}
          </motion.div>
        </div>
      </div>
    </main>
  )
}
