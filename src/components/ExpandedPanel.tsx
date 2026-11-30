import { Eye, EyeOff, Pin, Settings, X } from 'lucide-react'
import { useLayoutEffect, useRef } from 'react'
import { useLookItStore } from '../store/useLookItStore'
import { SegmentedTabs } from './SegmentedTabs'
import { OverviewTab } from './tabs/OverviewTab'
import { TasksTab } from './tabs/TasksTab'
import { QuotasTab } from './tabs/QuotasTab'
import { SettingsView } from './tabs/SettingsView'
import type { QuotaRefill } from '../lib/quota'
import { RefillNotice } from './PeekBar'

export function ExpandedPanel({ refill }: { refill?: QuotaRefill }) {
  const s = useLookItStore()
  const body = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    if (body.current) body.current.scrollTop = 0
    if (s.activeTab === 'quotas' && !s.showSettings && s.selectedProviderId) {
      const item = document.getElementById('quota-' + s.selectedProviderId)
      if (item && body.current) body.current.scrollTop = item.offsetTop - 8
    }
  }, [s.activeTab, s.showSettings, s.selectedProviderId])
  return (
    <section className="panel" aria-label="LookIt 面板">
      <header className="panel-header">
        <div className="brand">
          <svg viewBox="0 0 20 18" width="19" height="18" aria-hidden="true">
            <path
              d="m3 11 3.5-6M11 13l3.5-6"
              stroke="currentColor"
              strokeWidth="3.6"
              strokeLinecap="round"
            />
          </svg>
          LookIt
        </div>
        <SegmentedTabs />
        <div className="toolbar">
          <button
            className="icon-btn"
            title="隐私模式"
            aria-label="隐私模式"
            aria-pressed={s.privacyMode}
            onClick={() => void s.updateSettings({ privacyMode: !s.privacyMode })}
          >
            {s.privacyMode ? <EyeOff /> : <Eye />}
          </button>
          <button
            className="icon-btn"
            title="固定面板"
            aria-label="固定面板"
            aria-pressed={s.pinned}
            onClick={s.togglePin}
          >
            <Pin />
          </button>
          <button
            className="icon-btn"
            title="设置"
            aria-label="设置"
            aria-pressed={s.showSettings}
            onClick={s.toggleSettings}
          >
            <Settings />
          </button>
        </div>
      </header>
      {refill && <RefillNotice refill={refill} />}
      {s.error && (
        <div className="error-line" role="alert">
          {s.error}
          <button className="icon-btn" onClick={s.clearError} aria-label="关闭提示">
            <X />
          </button>
        </div>
      )}
      <div className="panel-scroll" ref={body}>
        {s.showSettings ? (
          <SettingsView />
        ) : s.activeTab === 'overview' ? (
          <OverviewTab />
        ) : s.activeTab === 'tasks' ? (
          <TasksTab />
        ) : (
          <QuotasTab />
        )}
      </div>
    </section>
  )
}
