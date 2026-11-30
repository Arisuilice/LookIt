import { useState } from 'react'
import { Check, ChevronDown, FolderClosed, ScanLine, Send, Terminal, Timer, X } from 'lucide-react'
import { useLookItStore } from '../../store/useLookItStore'
import { useCountdownTick } from '../../hooks/useCountdownTick'
import { duration, statusInfo, workspaceName } from '../../lib/quota'
import { ProviderIcon } from '../common/ProviderIcon'
import { QuotaBar } from '../common/QuotaBar'
import { CopyButton } from '../common/CopyButton'
import { TelemetryIndicator } from '../common/TelemetryIndicator'
import { isDesktop } from '../../lib/tauriBridge'

const endpoint = 'http://127.0.0.1:19820/v1/tasks/report'
const clients = ['PowerShell', 'Claude Code', 'Codex'] as const
type Client = (typeof clients)[number]
function example(client: Client, token: string) {
  const post = `Invoke-RestMethod -Method Post -Uri '${endpoint}' -Headers @{ Authorization = 'Bearer ${token}' } -ContentType 'application/json'`
  if (client === 'PowerShell') return post + ` -Body '{"title":"Run tests","status":"running"}'`
  const agent = client === 'Codex' ? 'codex' : 'claude'
  const body = `@{ id = ('${agent}-' + ([Console]::In.ReadToEnd() | ConvertFrom-Json).session_id); agentId = '${agent}'; title = '${client} turn completed'; status = 'completed'; progress = 1 }`
  const command = `powershell.exe -NoProfile -NonInteractive -Command "${post} -TimeoutSec 3 -Body (ConvertTo-Json -Compress -InputObject ${body}) | Out-Null"`
  return JSON.stringify({ hooks: { Stop: [{ hooks: [{ type: 'command', command }] }] } }, null, 2)
}

export function TasksTab() {
  const {
    tasks,
    privacyMode,
    acknowledgeTask,
    dismissTask,
    scanLocalNow,
    telemetryStatus,
    sendTestTelemetryTask,
    settings,
  } = useLookItStore()
  const now = useCountdownTick()
  const [filter, setFilter] = useState('全部')
  const [client, setClient] = useState<Client>('PowerShell')
  const [scanning, setScanning] = useState(false)
  const [sending, setSending] = useState(false)
  const [feedback, setFeedback] = useState('')
  const filtered = tasks.filter(
    (t) =>
      filter === '全部' ||
      (filter === '需处理' && ['needs_approval', 'failed'].includes(t.status)) ||
      (filter === '运行中' && t.status === 'running') ||
      (filter === '已完成' && t.status === 'completed'),
  ).sort((a, b) => Date.parse(b.updatedAt ?? b.startedAt) - Date.parse(a.updatedAt ?? a.startedAt))
  return (
    <div className="tab-content">
      <div className="filters" aria-label="任务状态">
        {['全部', '需处理', '运行中', '已完成'].map((f) => (
          <button key={f} aria-pressed={filter === f} onClick={() => setFilter(f)}>
            {f}
          </button>
        ))}
        <button
          className="icon-btn scan-btn push"
          disabled={!isDesktop || scanning}
          aria-label="立即扫描本地 Agent"
          title={isDesktop ? '立即扫描本地 Agent' : '本地扫描需要桌面版'}
          onClick={async () => {
            setScanning(true)
            await scanLocalNow()
            setScanning(false)
          }}
        >
          <ScanLine />
        </button>
      </div>
      <div className="card-list">
        {filtered.map((t) => (
          <article className="tonal-card task-card" key={t.id}>
            <div className="line">
              <ProviderIcon id={t.agentId} size={24} />
              <strong className="ellipsis">{t.agentName}</strong>
              <small className="plan-tag">{t.origin === 'local' ? '本地检测' : 'Hook'}</small>
              <span className={'state-label push tone-' + statusInfo[t.status][1]}>
                <i className="status-dot" />
                {statusInfo[t.status][0]}
              </span>
              <button
                className="icon-btn small-btn"
                title="移除任务"
                aria-label="移除任务"
                onClick={() => void dismissTask(t.id)}
              >
                <X />
              </button>
            </div>
            <h3>{privacyMode ? '私密任务' : t.title}</h3>
            <div className="line">
              <small className="ellipsis">{privacyMode ? '步骤已隐藏' : t.currentStep}</small>
              <small className="num push">
                {t.totalSteps ? `${t.step}/${t.totalSteps}` : t.step ? `${t.step} 步` : null}
              </small>
            </div>
            <QuotaBar
              value={t.progress === null ? null : t.progress * 100}
              tone={statusInfo[t.status][1]}
              label="任务进度"
            />
            <div className="task-footer">
              {t.workspace && (
                <span className="workspace">
                  <FolderClosed size={12} />
                  {privacyMode ? '私密工作区' : workspaceName(t.workspace)}
                </span>
              )}
              {t.workspace && !privacyMode && (
                <CopyButton text={t.workspace} label="复制工作区路径" />
              )}
              <small className="line push num">
                <Timer size={12} />
                {duration(
                  (t.finishedAt ? Date.parse(t.finishedAt) : t.status === 'idle' && t.updatedAt ? Date.parse(t.updatedAt) : now) - Date.parse(t.startedAt),
                )}
              </small>
              {['needs_approval', 'failed'].includes(t.status) && (
                <button className="chip tone-warning" onClick={() => void acknowledgeTask(t.id)}>
                  <Check size={12} />
                  标记解决
                </button>
              )}
            </div>
          </article>
        ))}
        {!filtered.length && <p className="empty">当前没有{filter === '全部' ? '' : filter}任务</p>}
      </div>
      <details className="telemetry">
        <summary>
          <Terminal size={14} />
          Local Telemetry Hook
          <ChevronDown size={14} className="push" />
        </summary>
        <div>
          <div className="line">
            <TelemetryIndicator />
            <button
              className="text-btn push"
              disabled={sending || !telemetryStatus.listening}
              onClick={async () => {
                setSending(true)
                setFeedback('')
                if (await sendTestTelemetryTask()) setFeedback('测试任务已送达')
                setSending(false)
              }}
            >
              <Send size={12} />
              发送测试任务
            </button>
          </div>
          <span role="status">{feedback}</span>
          <div className="line hook-example">
            <select
              aria-label="接入示例"
              value={client}
              onChange={(e) => setClient(e.target.value as Client)}
            >
              {clients.map((name) => (
                <option key={name}>{name}</option>
              ))}
            </select>
            {client !== 'PowerShell' && (
              <code>
                {client === 'Codex' ? '~/.codex/hooks.json' : '.claude/settings.local.json'}
              </code>
            )}
            <span className="push">
              <CopyButton
                text={example(client, settings.authToken)}
                label={`复制 ${client} 示例（含令牌）`}
              />
            </span>
          </div>
          <pre>{example(client, '••••')}</pre>
        </div>
      </details>
    </div>
  )
}
