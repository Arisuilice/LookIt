import { ChevronDown } from 'lucide-react'
import { useLookItStore } from '../store/useLookItStore'
import { useCountdownTick } from '../hooks/useCountdownTick'
import { attentionQueue, countdown, quotaSignals, statusInfo } from '../lib/quota'
import { ProviderIcon } from './common/ProviderIcon'
import { QuotaBar } from './common/QuotaBar'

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
              {task.step}/{task.totalSteps}
            </small>
          )}
        </span>
        <span className="line peek-bottom">
          <QuotaBar
            value={
              task
                ? task.progress === null
                  ? null
                  : task.progress * 100
                : (tightest?.remaining ?? 0)
            }
            tone={task ? statusInfo[task.status][1] : undefined}
            label={task ? '任务进度' : '剩余额度'}
          />
          <small className="num">{countdown(soonest?.resetsAt, now)}</small>
          <small>点击展开</small>
          <ChevronDown size={12} />
        </span>
      </span>
    </button>
  )
}
