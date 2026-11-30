import { useState } from 'react'
import { Check, ChevronDown, FolderClosed, Terminal, Timer, X } from 'lucide-react'
import { useLookItStore } from '../../store/useLookItStore'
import { useCountdownTick } from '../../hooks/useCountdownTick'
import { duration, statusInfo, workspaceName } from '../../lib/quota'
import { ProviderIcon } from '../common/ProviderIcon'
import { QuotaBar } from '../common/QuotaBar'
import { CopyButton } from '../common/CopyButton'

const endpoint = 'http://127.0.0.1:19820/v1/tasks/report'
const example = JSON.stringify({
  id: 'test-run',
  agentId: 'codex',
  agentName: 'Codex CLI',
  workspace: 'lookit',
  title: 'Run tests',
  currentStep: 'Checking models',
  status: 'running',
  progress: 0.5,
})

export function TasksTab() {
  const { tasks, privacyMode, acknowledgeTask, dismissTask } = useLookItStore()
  const now = useCountdownTick()
  const [filter, setFilter] = useState('全部')
  const filtered = tasks.filter(
    (t) =>
      filter === '全部' ||
      (filter === '需处理' && ['needs_approval', 'failed'].includes(t.status)) ||
      (filter === '运行中' && t.status === 'running') ||
      (filter === '已完成' && t.status === 'completed'),
  )
  const snippet =
    "Invoke-RestMethod -Method Post -Uri '" +
    endpoint +
    "' -ContentType 'application/json' -Body '" +
    example +
    "'"
  return (
    <div className="tab-content">
      <div className="filters" aria-label="任务状态">
        {['全部', '需处理', '运行中', '已完成'].map((f) => (
          <button key={f} aria-pressed={filter === f} onClick={() => setFilter(f)}>
            {f}
          </button>
        ))}
      </div>
      <div className="card-list">
        {filtered.map((t) => (
          <article className="tonal-card task-card" key={t.id}>
            <div className="line">
              <ProviderIcon id={t.agentId} size={24} />
              <strong>{t.agentName}</strong>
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
                {t.step}/{t.totalSteps}
              </small>
            </div>
            <QuotaBar
              value={t.progress === null ? null : t.progress * 100}
              tone={statusInfo[t.status][1]}
              label="任务进度"
            />
            <div className="task-footer">
              <span className="workspace">
                <FolderClosed size={12} />
                {privacyMode ? '私密工作区' : workspaceName(t.workspace)}
              </span>
              {!privacyMode && <CopyButton text={t.workspace} label="复制工作区路径" />}
              <small className="line push num">
                <Timer size={12} />
                {duration(
                  (t.finishedAt ? Date.parse(t.finishedAt) : now) - Date.parse(t.startedAt),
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
          <small>本地接入协议 · 服务将在后续阶段启用</small>
          <div className="line">
            <code>{endpoint}</code>
            <CopyButton text={endpoint} label="复制接入地址" />
          </div>
          <div className="line">
            <small>PowerShell 示例</small>
            <CopyButton text={snippet} label="复制 Hook 示例" />
          </div>
          <pre>{snippet}</pre>
        </div>
      </details>
    </div>
  )
}
