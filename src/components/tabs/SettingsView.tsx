import { useEffect, useState } from 'react'
import { ChevronLeft, Monitor, RotateCcw } from 'lucide-react'
import { command } from '../../lib/tauriBridge'
import { useLookItStore } from '../../store/useLookItStore'
import { CopyButton } from '../common/CopyButton'
import { TelemetryIndicator } from '../common/TelemetryIndicator'

const agentNames: Record<string, string> = {
  claude: 'Claude',
  cursor: 'Cursor',
  codex: 'Codex',
  antigravity: 'Antigravity',
}

function Switch({ label, value, change }: { label: string; value: boolean; change: () => void }) {
  return (
    <button className="switch-row" role="switch" aria-checked={value} onClick={change}>
      {label}
      <span className="toggle">
        <i />
      </span>
    </button>
  )
}

export function SettingsView() {
  const {
    settings: s,
    updateSettings,
    resetDemo,
    toggleSettings,
    telemetryStatus,
  } = useLookItStore()
  const [monitors, setMonitors] = useState<string[]>([])
  const [confirm, setConfirm] = useState(false)
  const [offset, setOffset] = useState(String(s.offsetY))
  useEffect(() => {
    void command<string[]>('list_monitors', {}, () => [])
      .then(setMonitors)
      .catch(console.error)
  }, [])
  useEffect(() => {
    setOffset(String(s.offsetY))
  }, [s.offsetY])
  return (
    <div className="tab-content settings" data-keyboard>
      <div className="section-head">
        <h2>设置</h2>
        <button className="text-btn" onClick={toggleSettings}>
          <ChevronLeft />
          返回面板
        </button>
      </div>
      <div className="settings-group">
        <label className="setting-stack">
          触发方式
          <select
            value={s.triggerMode}
            onChange={(e) =>
              void updateSettings({
                triggerMode: e.target.value === 'click' ? 'click' : 'hover-peek',
              })
            }
          >
            <option value="hover-peek">悬浮 180ms 轻预览 + 点击展开</option>
            <option value="click">仅点击 / 快捷键展开</option>
          </select>
        </label>
        <div className="setting-line">
          <span>顶部位置</span>
          <div className="filters">
            {(['left', 'center', 'right'] as const).map((anchor, i) => (
              <button
                key={anchor}
                aria-pressed={s.anchor === anchor}
                onClick={() => void updateSettings({ anchor })}
              >
                {['左侧', '居中', '右侧'][i]}
              </button>
            ))}
          </div>
        </div>
        <label className="setting-line">
          <span className="line">
            <Monitor size={14} />
            显示器
          </span>
          <select
            value={s.monitor}
            onChange={(e) => void updateSettings({ monitor: e.target.value })}
          >
            <option value="primary">主显示器</option>
            {monitors.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
        </label>
        <label className="setting-line">
          垂直偏移（px）
          <input
            type="number"
            min="0"
            max="200"
            value={offset}
            onChange={(e) => setOffset(e.target.value)}
            onBlur={() => {
              const n = Math.max(0, Math.min(200, Math.round(Number(offset) || 0)))
              setOffset(String(n))
              if (n !== s.offsetY) void updateSettings({ offsetY: n })
            }}
          />
        </label>
      </div>
      <div className="settings-group">
        <div className="setting-line">
          <span>外观主题</span>
          <div className="filters">
            {(['dark', 'light'] as const).map((theme, i) => (
              <button
                key={theme}
                aria-pressed={s.theme === theme}
                onClick={() => void updateSettings({ theme })}
              >
                {['深色', '浅色'][i]}
              </button>
            ))}
          </div>
        </div>
        <Switch
          label="隐私模式"
          value={s.privacyMode}
          change={() => void updateSettings({ privacyMode: !s.privacyMode })}
        />
        <Switch
          label="全屏时自动隐藏"
          value={s.fullscreenAutoHide}
          change={() => void updateSettings({ fullscreenAutoHide: !s.fullscreenAutoHide })}
        />
      </div>
      <div className="settings-group">
        <div className="setting-line">
          全局快捷键<kbd>Alt + L</kbd>
        </div>
        <Switch
          label="自动检测本地 Agent 活动"
          value={s.localScannerEnabled}
          change={() => void updateSettings({ localScannerEnabled: !s.localScannerEnabled })}
        />
        <div className="setting-line">
          本机环境
          <span className="agent-pills">
            {telemetryStatus.detectedAgents.length ? (
              telemetryStatus.detectedAgents.map((id) => (
                <small className="plan-tag" key={id}>
                  {agentNames[id] ?? id}
                </small>
              ))
            ) : (
              <small>{telemetryStatus.lastScanAt ? '未发现' : '尚未扫描'}</small>
            )}
          </span>
        </div>
        <div className="setting-line">
          本地遥测
          <TelemetryIndicator />
        </div>
        <div className="setting-line">
          本地认证令牌
          <CopyButton text={s.authToken} label="复制认证令牌" />
        </div>
      </div>
      {confirm ? (
        <div className="confirm-line">
          用初始示例替换当前任务、订阅与设置？
          <div className="actions">
            <button onClick={() => setConfirm(false)}>取消</button>
            <button
              className="danger-btn"
              onClick={async () => {
                if (await resetDemo()) {
                  setConfirm(false)
                  toggleSettings()
                }
              }}
            >
              确认重置
            </button>
          </div>
        </div>
      ) : (
        <button className="text-btn" onClick={() => setConfirm(true)}>
          <RotateCcw />
          重置演示数据
        </button>
      )}
    </div>
  )
}
