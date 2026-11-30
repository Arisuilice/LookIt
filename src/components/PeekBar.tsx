import { ChevronDown } from 'lucide-react'
import { useLookItStore } from '../store/useLookItStore'
import { useCountdownTick } from '../hooks/useCountdownTick'
import { attentionQueue, countdown, quotaSignals, statusInfo } from '../lib/quota'
import type { QuotaRefill } from '../lib/quota'
import { ProviderIcon } from './common/ProviderIcon'
import { QuotaBar } from './common/QuotaBar'

export function RefillNotice({ refill }: { refill: QuotaRefill }) {
  const { setMode, selectProvider } = useLookItStore()
  const windows = refill.windows.join('、')
  return (
    <button className="peek-face" onClick={() => {
      selectProvider(refill.providerId)
      setMode('expanded')
    }} aria-label={`查看 ${refill.name} 额度，${windows}已恢复至 100%`}>
      <ProviderIcon id={refill.providerId} size={30} />
      <span className="peek-content" role="status">
        <span className="line"><strong className="ellipsis">{refill.name} 额度已恢复</strong>
          <strong className="num push">100%</strong></span>
        <span className="line"><span className="ellipsis" title={windows}>{windows}</span>
          <ChevronDown className="push" size={12} /></span>
      </span>
    </button>
  )
}

export function PeekBar({ alertTaskId }: { alertTaskId: string | null }) {
  const { tasks, quotas, privacyMode, setMode } = useLookItStore()
  const now = useCountdownTick()
  const task = tasks.find((t) => t.id === alertTaskId) ?? attentionQueue(tasks)[0]
  const { tightest, soonest } = quotaSignals(quotas)
  const quota = tightest && quotas.find((q) => q.windows.includes(tightest))
  return (
    <button className="peek-face" onClick={() => setMode('expanded')} aria-label="展开 LookIt">
      <ProviderIcon id={task?.agentId ?? quota?.providerId ?? 'custom-local'} size={30} />
      <span className="peek-content">
        <span className="line">
          <strong className="ellipsis">
            {task ? (privacyMode ? '私密任务' : task.title) : (quota?.name ?? '暂无额度')}
          </strong>
          <small className={'push tone-' + (task ? statusInfo[task.status][1] : 'secondary')}>
            {task ? statusInfo[task.status][0] : tightest ? tightest.remaining + '%' : '—'}
          </small>
          {task && (
            <small className="num">
              {task.totalSteps ? `${task.step}/${task.totalSteps}` : task.step ? `${task.step} 步` : null}
            </small>
          )}
        </span>
        <span className="line peek-bottom">
          {task || tightest ? (
            <QuotaBar
              value={
                task
                  ? task.progress === null
                    ? null
                    : task.progress * 100
                  : (tightest?.remaining ?? null)
              }
              tone={task ? statusInfo[task.status][1] : undefined}
              label={task ? '任务进度' : '剩余额度'}
            />
          ) : (
            <small className="quota-unsynced">未同步额度</small>
          )}
          <small className="num">{countdown(soonest?.resetsAt, now)}</small>
          <small>点击展开</small>
          <ChevronDown size={12} />
        </span>
      </span>
    </button>
  )
}
